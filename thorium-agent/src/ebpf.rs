use crate::engine::{EnforcementEngine, KernelExecEvent};
use anyhow::{Context, Result};
use aya::maps::{HashMap, RingBuf};
use aya::programs::{CgroupAttachMode, CgroupSkb, CgroupSkbAttachType, Lsm};
use aya::{Btf, Ebpf};
use std::net::Ipv4Addr;
use std::path::Path;

/// Userspace controller for the `thorium-ebpf` kernel programs and maps.
pub struct EbpfController {
    bpf: Option<Ebpf>,
}

impl EbpfController {
    /// Loads the compiled eBPF ELF and attaches `lsm/bprm_check_security` + cgroup egress isolation.
    /// If the ELF is missing or the process lacks `CAP_BPF` (e.g. non-root dev), returns a
    /// userspace-only controller so the agent can still run telemetry & WebSocket streaming.
    pub fn try_load(elf_path: &Path, cgroup_path: Option<&Path>) -> Self {
        if !elf_path.exists() {
            eprintln!(
                "[ebpf] ELF not found at {}; running in userspace telemetry fallback",
                elf_path.display()
            );
            return Self { bpf: None };
        }

        match Self::load_inner(elf_path, cgroup_path) {
            Ok(bpf) => Self { bpf: Some(bpf) },
            Err(err) => {
                eprintln!("[ebpf] Failed to load/attach eBPF ({err:#}); falling back to userspace");
                Self { bpf: None }
            }
        }
    }

    fn load_inner(elf_path: &Path, cgroup_path: Option<&Path>) -> Result<Ebpf> {
        let mut bpf = Ebpf::load_file(elf_path)
            .with_context(|| format!("failed to load eBPF ELF {}", elf_path.display()))?;
        let btf = Btf::from_sys_fs().context("BTF (/sys/kernel/btf/vmlinux) unavailable")?;

        let lsm_prog: &mut Lsm = bpf
            .program_mut("bprm_check_security")
            .context("missing bprm_check_security program")?
            .try_into()?;
        lsm_prog.load("bprm_check_security", &btf)?;
        lsm_prog.attach()?;

        for hook in [
            "file_open",
            "ptrace_access_check",
            "socket_connect",
            "kernel_module_request",
        ] {
            if let Some(prog) = bpf.program_mut(hook) {
                if let Ok(lsm) = <&mut Lsm>::try_from(prog) {
                    if let Err(e) = lsm.load(hook, &btf).and_then(|_| Ok(lsm.attach()?)) {
                        eprintln!("[ebpf] Optional hook '{hook}' skipped: {e:#}");
                    }
                }
            }
        }

        if let Some(cg_path) = cgroup_path {
            let cg_file = std::fs::File::open(cg_path)?;
            let skb: &mut CgroupSkb = bpf
                .program_mut("thorium_egress_isolation")
                .context("missing thorium_egress_isolation program")?
                .try_into()?;
            skb.load()?;
            skb.attach(cg_file, CgroupSkbAttachType::Egress, CgroupAttachMode::Single)?;
        }

        Ok(bpf)
    }

    pub fn is_kernel_active(&self) -> bool {
        self.bpf.is_some()
    }

    /// Updates `BLOCKED_HASHES` eBPF map with SHA-256 hashes synced from Sui.
    pub fn sync_blocked_hashes(&mut self, hashes: &[[u8; 32]]) -> Result<()> {
        let Some(bpf) = self.bpf.as_mut() else {
            return Ok(());
        };
        let mut map: HashMap<_, [u8; 32], u8> =
            HashMap::try_from(bpf.map_mut("BLOCKED_HASHES").context("missing BLOCKED_HASHES")?)?;
        for h in hashes {
            map.insert(*h, 1u8, 0)?;
        }
        Ok(())
    }

    /// Toggles network isolation and populates `ALLOWED_EGRESS_IPS` (Sui RPC, Prover, UI).
    pub fn configure_isolation(&mut self, isolate: bool, allow_ips: &[Ipv4Addr]) -> Result<()> {
        let Some(bpf) = self.bpf.as_mut() else {
            return Ok(());
        };
        let mut allow_map: HashMap<_, u32, u8> = HashMap::try_from(
            bpf.map_mut("ALLOWED_EGRESS_IPS")
                .context("missing ALLOWED_EGRESS_IPS")?,
        )?;
        for ip in allow_ips {
            // Network byte order u32
            allow_map.insert(u32::from(*ip).to_be(), 1u8, 0)?;
        }

        let mut iso_map: HashMap<_, u32, u8> = HashMap::try_from(
            bpf.map_mut("ISOLATION_STATE")
                .context("missing ISOLATION_STATE")?,
        )?;
        iso_map.insert(0u32, if isolate { 1u8 } else { 0u8 }, 0)?;
        Ok(())
    }
}

impl EnforcementEngine for EbpfController {
    fn is_kernel_active(&self) -> bool {
        self.is_kernel_active()
    }

    fn sync_blocked_hashes(&mut self, hashes: &[[u8; 32]]) -> Result<()> {
        self.sync_blocked_hashes(hashes)
    }

    fn configure_isolation(&mut self, isolate: bool, allow_ips: &[Ipv4Addr]) -> Result<()> {
        self.configure_isolation(isolate, allow_ips)
    }

    fn drain_exec_events(&mut self) -> Vec<KernelExecEvent> {
        let Some(bpf) = self.bpf.as_mut() else {
            return Vec::new();
        };
        let Some(map) = bpf.map_mut("TELEMETRY_EVENTS") else {
            return Vec::new();
        };
        let Ok(mut ring) = RingBuf::try_from(map) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while let Some(item) = ring.next() {
            let bytes = &*item;
            if bytes.len() >= 58 {
                let pid = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                let uid = u32::from_ne_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                let mut binary_sha256 = [0u8; 32];
                binary_sha256.copy_from_slice(&bytes[8..40]);
                let raw_comm = &bytes[40..56];
                let nul_pos = raw_comm.iter().position(|&b| b == 0).unwrap_or(16);
                let comm = String::from_utf8_lossy(&raw_comm[..nul_pos]).trim().to_string();
                let hook_id = bytes[56];
                let blocked = bytes[57] != 0;
                out.push(KernelExecEvent {
                    pid,
                    uid,
                    binary_sha256,
                    comm,
                    hook_id,
                    blocked,
                });
            } else if bytes.len() >= 41 {
                let pid = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                let uid = u32::from_ne_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                let mut binary_sha256 = [0u8; 32];
                binary_sha256.copy_from_slice(&bytes[8..40]);
                let blocked = bytes[40] != 0;
                out.push(KernelExecEvent {
                    pid,
                    uid,
                    binary_sha256,
                    comm: String::new(),
                    hook_id: 1,
                    blocked,
                });
            }
            if out.len() >= 64 {
                break;
            }
        }
        out
    }
}
