use anyhow::Result;
use std::net::Ipv4Addr;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct KernelExecEvent {
    pub pid: u32,
    pub uid: u32,
    pub binary_sha256: [u8; 32],
    pub comm: String,
    pub hook_id: u8,
    pub blocked: bool,
}

/// Platform-agnostic kernel enforcement & network isolation interface.
/// Implemented by:
/// - Linux: `aya` eBPF (`lsm/bprm_check_security` + `cgroup_skb`)
/// - macOS: Endpoint Security (`ES_EVENT_TYPE_AUTH_EXEC`) + `pfctl`
/// - Windows: WDAC + WFP (`FwpmEngineOpen0`)
/// - BSD: `pfctl` + MAC
pub trait EnforcementEngine: Send {
    fn is_kernel_active(&self) -> bool;
    fn sync_blocked_hashes(&mut self, hashes: &[[u8; 32]]) -> Result<()>;
    fn configure_isolation(&mut self, isolate: bool, allow_ips: &[Ipv4Addr]) -> Result<()>;
    fn drain_exec_events(&mut self) -> Vec<KernelExecEvent> {
        Vec::new()
    }
}

/// Fallback / stub engine for exotic targets (e.g. Solaris/illumos) without a dedicated kernel driver.
#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
pub struct StubEngine;

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
impl EnforcementEngine for StubEngine {
    fn is_kernel_active(&self) -> bool {
        false
    }

    fn sync_blocked_hashes(&mut self, _hashes: &[[u8; 32]]) -> Result<()> {
        Ok(())
    }

    fn configure_isolation(&mut self, _isolate: bool, _allow_ips: &[Ipv4Addr]) -> Result<()> {
        Ok(())
    }
}

pub fn create_engine(ebpf_elf_path: &Path) -> Box<dyn EnforcementEngine> {
    #[cfg(target_os = "linux")]
    {
        Box::new(crate::ebpf::EbpfController::try_load(ebpf_elf_path, None))
    }
    #[cfg(target_os = "macos")]
    {
        let _ = ebpf_elf_path;
        Box::new(crate::macos::MacOsEngine::new())
    }
    #[cfg(target_os = "windows")]
    {
        let _ = ebpf_elf_path;
        Box::new(crate::windows::WindowsEngine::new())
    }
    #[cfg(any(
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        let _ = ebpf_elf_path;
        Box::new(crate::bsd::BsdEngine::new())
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )))]
    {
        let _ = ebpf_elf_path;
        Box::new(StubEngine)
    }
}

