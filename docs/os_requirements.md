# OS & Kernel Requirements: Thorium Platform

This artifact tracks the operating system, Linux kernel configuration, privilege, and runtime requirements for running the Thorium eBPF agent (`thorium-agent`) and zk proof generator (`thorium-prover`).

---

## 1. Monitored Endpoint (`thorium-agent`)

### 1.1 Operating System & Kernel Version
| Requirement | Minimum / Target | Purpose |
|---|---|---|
| **OS** | Linux (x86_64 or aarch64) | `aya` eBPF target platform |
| **Kernel Version** | **Linux 5.18+** (recommended **6.1 LTS+** / **6.6 LTS+**) | Required for `bpf_ima_file_hash` (5.18+), `CONFIG_BPF_LSM` (5.7+), and `bpf_ringbuf` (5.8+) |
| **Cgroup Version** | **cgroup v2** (unified hierarchy) | Required for `cgroup_skb` / egress network isolation hooks |

### 1.2 Required Kernel Config Flags (`Kconfig`)
| Kernel Config | Required Value | Purpose |
|---|---|---|
| `CONFIG_BPF` | `y` | Core eBPF subsystem |
| `CONFIG_BPF_SYSCALL` | `y` | `bpf()` syscall for loading programs & maps |
| `CONFIG_BPF_JIT` | `y` | JIT compilation of eBPF bytecode |
| `CONFIG_DEBUG_INFO_BTF` | `y` | CO-RE (Compile Once – Run Everywhere) BTF type info (`/sys/kernel/btf/vmlinux`) |
| `CONFIG_BPF_LSM` | `y` | **Option A enforcement:** enables `lsm/bprm_check_security` to block malicious binaries pre-execution (`-EPERM`) |
| `CONFIG_IMA` | `y` | Enables `bpf_ima_file_hash` in-kernel binary hashing inside `lsm/bprm_check_security` |
| `CONFIG_SECURITY` | `y` | Linux Security Modules framework |
| `CONFIG_CGROUP_BPF` | `y` | Attach eBPF socket/egress filters to cgroups for network isolation |
| `CONFIG_FTRACE` / `CONFIG_TRACEPOINTS` | `y` | `sched_process_exec` and syscall tracepoints for behavioral telemetry |

### 1.3 Kernel Boot & Runtime Settings
* **Active LSM list:** `bpf` must be present in `/sys/kernel/security/lsm`.
  * If missing on a host with `CONFIG_BPF_LSM=y`, add `lsm=...,bpf` to the kernel boot parameters (`GRUB_CMDLINE_LINUX`).
* **Active IMA policy:** An IMA measurement policy must be active (e.g., `ima_policy=tcb` in kernel boot parameters or custom policy loaded via `/sys/kernel/security/ima/policy`) so `bpf_ima_file_hash` returns valid SHA-256 digests instead of `-EOPNOTSUPP`.
* **Unprivileged BPF:** Not required (agent runs with explicit capabilities); `kernel.unprivileged_bpf_disabled=1` is safe to keep enabled.
* **Filesystem:** `bpffs` mounted at `/sys/fs/bpf` (needed if pinning maps/links across agent restarts) and `debugfs`/`tracefs` mounted for tracepoints.
* **TLS 1.3 / Persistent Key:** Agent requires read access to `/etc/thorium/agent.key` (`0600`) and TLS 1.3 cert/key pair for the `wss://` WebSocket server.

### 1.4 Process Capabilities & Privileges
`thorium-agent` should run as a dedicated systemd service with minimal Linux capabilities (or root during early dev):
* `CAP_BPF` — load eBPF programs and manage maps (kernel 5.8+)
* `CAP_PERFMON` — attach tracepoints / perf / ringbufs (kernel 5.8+)
* `CAP_NET_ADMIN` — attach cgroup/TC/XDP network isolation filters
* `CAP_SYS_ADMIN` — required on kernels < 5.8 or for certain LSM/cgroup operations if `CAP_BPF` alone is insufficient
* `CAP_DAC_READ_SEARCH` (or read access) — read target binaries on disk to compute SHA-256 hashes

---

## 2. Host Readiness Verification Commands

Operators can verify a Linux host meets all `thorium-agent` requirements with:

```bash
# 1. Check kernel version (must be >= 5.18 for bpf_ima_file_hash)
uname -r

# 2. Check BTF availability
ls -l /sys/kernel/btf/vmlinux

# 3. Check BPF LSM is active
cat /sys/kernel/security/lsm | grep -w bpf

# 4. Check IMA is active
ls -l /sys/kernel/security/ima/policy

# 5. Check cgroup v2 unified hierarchy
stat -fc %T /sys/fs/cgroup/   # expected: cgroup2fs

# 6. Check kernel config flags (path may be /proc/config.gz or /boot/config-$(uname -r))
grep -E "CONFIG_(BPF|BPF_SYSCALL|BPF_LSM|IMA|DEBUG_INFO_BTF|CGROUP_BPF)=" /boot/config-$(uname -r)
```

---

## 3. Prover Node (`thorium-prover` with SP1)

| Mode | OS / Hardware Requirements |
|---|---|
| **Co-located Mode** | Same Linux host as `thorium-agent`; high-spec workstation recommended (16+ GB RAM, multi-core x86_64/aarch64 CPU for SP1 Groth16 proving). |
| **Remote Mode** | Dedicated Linux server (no eBPF/kernel LSM requirements); 16–32+ GB RAM recommended for SP1 proving; outbound HTTPS access to Sui `devnet` RPC; inbound TLS port for agent evidence shipping. |
| **Toolchain (Build)** | Rust nightly/stable toolchain, `cargo-prove` / SP1 toolchain (`sp1up`), Docker (if using SP1 Groth16 prover container). |

---

## 4. Decentralized Web UI (`src/`)

* **OS:** Platform-independent (modern browser with WebSocket support + Sui Wallet extension).
* **Network:** Direct access to Sui `devnet` fullnode RPC and direct `ws://` / `wss://` access to monitored `thorium-agent` hosts.

---

## 5. Local Demo VM Profiles (`demo/vms/`)

* **NixOS (`demo/vms/nixos/configuration.nix`):** Pins `linuxPackages_6_6`, `lsm=...,bpf`, `ima_policy=tcb`, `bpffs`, TLS 1.3 cert init, and systemd units for `thorium-prover` and `thorium-agent`.
* **AlmaLinux (`demo/vms/alma/provision.sh`, `cloud-init.yaml`):** Supports **AlmaLinux 10** (6.12+ native) and **AlmaLinux 9** (automatically upgrades 5.14 → ELRepo `kernel-ml` to satisfy `>= 5.18` for `bpf_ima_file_hash` and configures GRUB for `bpf` LSM + `ima_policy=tcb`).
* **Ubuntu (`demo/vms/ubuntu/provision.sh`, `cloud-init.yaml`):** Supports **Ubuntu 24.04 LTS** (6.8+ native) and **Ubuntu 22.04 LTS** (upgrades 5.15 → `linux-generic-hwe-22.04` if needed and configures GRUB for `apparmor,bpf` LSM + `ima_policy=tcb`).
