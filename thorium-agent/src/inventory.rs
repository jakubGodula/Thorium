use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use thorium_core::telemetry::{
    HostInventorySnapshot, ListeningPort, PostureCheck, SoftwarePackage,
};

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn collect_hostname() -> String {
    if let Some(name) = Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        return name;
    }
    if let Ok(name) = fs::read_to_string("/etc/hostname") {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown-host".to_string())
}

fn collect_distro() -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(content) = fs::read_to_string("/etc/os-release") {
            for line in content.lines() {
                if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
                    return rest.trim_matches('"').to_string();
                }
            }
        }
        "Linux".to_string()
    }
    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        let name = Command::new("sw_vers")
            .arg("-productName")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_else(|| "macOS".to_string());
        let ver = Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_default();
        format!("{} {}", name.trim(), ver.trim()).trim().to_string()
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_OperatingSystem).Caption",
            ])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Windows".to_string())
    }
    #[cfg(any(
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        if let Ok(out) = Command::new("freebsd-version").arg("-u").output() {
            if out.status.success() {
                return format!("FreeBSD {}", String::from_utf8_lossy(&out.stdout).trim());
            }
        }
        Command::new("uname")
            .args(["-sr"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| std::env::consts::OS.to_string())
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
        std::env::consts::OS.to_string()
    }
}

fn collect_kernel() -> String {
    #[cfg(unix)]
    {
        Command::new("uname")
            .arg("-r")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".to_string())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "[System.Environment]::OSVersion.Version.ToString()",
            ])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".to_string())
    }
}

#[cfg(target_os = "linux")]
fn collect_primary_ip() -> String {
    Command::new("hostname")
        .arg("-I")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

#[cfg(target_os = "macos")]
fn collect_primary_ip() -> String {
    for iface in ["en0", "en1"] {
        let ip = Command::new("ipconfig")
            .args(["getifaddr", iface])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(found) = ip {
            return found;
        }
    }
    "127.0.0.1".to_string()
}

#[cfg(target_os = "windows")]
fn collect_primary_ip() -> String {
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Get-NetIPAddress -AddressFamily IPv4 | Where-Object {$_.IPAddress -ne '127.0.0.1'} | Select-Object -First 1).IPAddress",
        ])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn collect_primary_ip() -> String {
    Command::new("ifconfig")
        .output()
        .ok()
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| l.trim().strip_prefix("inet "))
                .filter_map(|rest| rest.split_whitespace().next())
                .find(|ip| *ip != "127.0.0.1" && !ip.starts_with("127."))
                .map(str::to_string)
        })
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

fn collect_cpu_count() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1)
}

#[cfg(target_os = "linux")]
fn collect_memory_mb() -> u64 {
    fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|meminfo| {
            meminfo
                .lines()
                .find_map(|line| line.strip_prefix("MemTotal:"))
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|kb| kb.parse::<u64>().ok())
        })
        .map(|kb| kb / 1024)
        .unwrap_or(0)
}

#[cfg(target_os = "macos")]
fn collect_memory_mb() -> u64 {
    Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|bytes| bytes / (1024 * 1024))
        .unwrap_or(0)
}

#[cfg(target_os = "windows")]
fn collect_memory_mb() -> u64 {
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "[math]::Floor((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1MB)",
        ])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn collect_memory_mb() -> u64 {
    Command::new("sysctl")
        .args(["-n", "hw.physmem"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|bytes| bytes / (1024 * 1024))
        .unwrap_or(0)
}

fn collect_disk_gb() -> (u64, u64) {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = Command::new("df").args(["-BG", "--output=size,avail", "/"]).output() {
            if let Ok(text) = String::from_utf8(out.stdout) {
                if let Some(line) = text.lines().nth(1) {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 2 {
                        let total = parts[0].trim_end_matches('G').parse::<u64>().unwrap_or(0);
                        let free = parts[1].trim_end_matches('G').parse::<u64>().unwrap_or(0);
                        return (total, free);
                    }
                }
            }
        }
        (0, 0)
    }
    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        if let Ok(out) = Command::new("df").args(["-g", "/"]).output() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = text.lines().nth(1) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 4 {
                    let total = parts[1].parse::<u64>().unwrap_or(0);
                    let free = parts[3].parse::<u64>().unwrap_or(0);
                    return (total, free);
                }
            }
        }
        (0, 0)
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(out) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "$d = Get-PSDrive C; \"$(([math]::Floor(($d.Used+$d.Free)/1GB))) $([math]::Floor($d.Free/1GB))\"",
            ])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            let parts: Vec<&str> = text.split_whitespace().collect();
            if parts.len() >= 2 {
                let total = parts[0].parse::<u64>().unwrap_or(0);
                let free = parts[1].parse::<u64>().unwrap_or(0);
                return (total, free);
            }
        }
        (0, 0)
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
        (0, 0)
    }
}

fn collect_pkg_cmd(
    cmd: &str,
    args: &[&str],
    sep: char,
    manager: &str,
    limit: usize,
) -> Option<Vec<SoftwarePackage>> {
    let out = Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .take(limit)
            .filter_map(|line| {
                let (name, ver) = line.split_once(sep)?;
                Some(SoftwarePackage {
                    name: name.trim().to_string(),
                    version: ver.trim().to_string(),
                    manager: manager.to_string(),
                })
            })
            .collect(),
    )
}

fn collect_packages(limit: usize) -> Vec<SoftwarePackage> {
    #[cfg(target_os = "linux")]
    {
        if let Some(pkgs) = collect_pkg_cmd("rpm", &["-qa", "--qf", "%{NAME}\t%{VERSION}-%{RELEASE}\n"], '\t', "rpm", limit) {
            return pkgs;
        }
        if let Some(pkgs) = collect_pkg_cmd("dpkg-query", &["-W", "-f=${Package}\t${Version}\n"], '\t', "dpkg", limit) {
            return pkgs;
        }
        if let Some(pkgs) = collect_pkg_cmd("pacman", &["-Q"], ' ', "pacman", limit) {
            return pkgs;
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(pkgs) = collect_pkg_cmd("brew", &["list", "--versions"], ' ', "brew", limit) {
            return pkgs;
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(pkgs) = collect_pkg_cmd(
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                "Get-Package | Select-Object -First 100 | ForEach-Object { \"$($_.Name)`t$($_.Version)\" }",
            ],
            '\t',
            "windows",
            limit,
        ) {
            return pkgs;
        }
    }

    #[cfg(any(
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        if let Some(pkgs) = collect_pkg_cmd("pkg", &["query", "%n\t%v"], '\t', "pkg", limit) {
            return pkgs;
        }
    }

    let _ = limit;
    Vec::new()
}

fn collect_listening_ports(limit: usize) -> Vec<ListeningPort> {
    #[cfg(target_os = "linux")]
    {
        let Ok(out) = Command::new("ss").args(["-tulnH"]).output() else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .take(limit)
            .filter_map(|line| {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() < 5 {
                    return None;
                }
                let (addr, port_str) = cols[4].rsplit_once(':')?;
                let port = port_str.parse::<u16>().ok()?;
                Some(ListeningPort {
                    protocol: cols[0].to_string(),
                    local_addr: addr.trim_matches(|c| c == '[' || c == ']').to_string(),
                    port,
                    process_name: String::new(),
                    pid: 0,
                })
            })
            .collect();
    }

    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        let Ok(out) = Command::new("lsof").args(["-iTCP", "-sTCP:LISTEN", "-nP"]).output() else {
            return Vec::new();
        };
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .skip(1)
            .take(limit)
            .filter_map(|line| {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() < 9 {
                    return None;
                }
                let pid = cols[1].parse::<u32>().unwrap_or(0);
                let (addr, port_str) = cols[8].rsplit_once(':')?;
                let port = port_str.parse::<u16>().ok()?;
                Some(ListeningPort {
                    protocol: "tcp".to_string(),
                    local_addr: addr.to_string(),
                    port,
                    process_name: cols[0].to_string(),
                    pid,
                })
            })
            .collect();
    }

    #[cfg(target_os = "windows")]
    {
        let Ok(out) = Command::new("netstat").args(["-ano", "-p", "TCP"]).output() else {
            return Vec::new();
        };
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| l.contains("LISTENING"))
            .take(limit)
            .filter_map(|line| {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() < 5 {
                    return None;
                }
                let (addr, port_str) = cols[1].rsplit_once(':')?;
                let port = port_str.parse::<u16>().ok()?;
                let pid = cols[4].parse::<u32>().unwrap_or(0);
                Some(ListeningPort {
                    protocol: "tcp".to_string(),
                    local_addr: addr.to_string(),
                    port,
                    process_name: String::new(),
                    pid,
                })
            })
            .collect();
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
        let _ = limit;
        Vec::new()
    }
}

fn collect_posture_checks(ebpf_active: bool, tls_cert_path: &Path) -> Vec<PostureCheck> {
    let has_tls = tls_cert_path.exists();
    let mut checks = Vec::new();

    #[cfg(target_os = "linux")]
    {
        let lsm = fs::read_to_string("/sys/kernel/security/lsm").unwrap_or_default();
        let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
        let has_bpf_lsm = lsm.split(',').any(|m| m.trim() == "bpf");
        let has_ima = cmdline.contains("ima_policy=tcb");
        checks.push(PostureCheck {
            id: "POST-01".to_string(),
            name: "Linux eBPF LSM + IMA Active".to_string(),
            framework: "CIS / Thorium Hardening".to_string(),
            passed: ebpf_active && has_bpf_lsm,
            detail: format!("ebpf_active={ebpf_active}, lsm={}", lsm.trim()),
        });
        checks.push(PostureCheck {
            id: "POST-02".to_string(),
            name: "IMA Measurement Policy (tcb)".to_string(),
            framework: "Kernel Integrity".to_string(),
            passed: has_ima,
            detail: if has_ima {
                "ima_policy=tcb present".to_string()
            } else {
                "ima_policy=tcb missing from /proc/cmdline".to_string()
            },
        });
    }

    #[cfg(target_os = "macos")]
    {
        let sip = Command::new("csrutil")
            .arg("status")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("enabled"))
            .unwrap_or(false);
        checks.push(PostureCheck {
            id: "POST-01".to_string(),
            name: "macOS Endpoint Security & SIP".to_string(),
            framework: "CIS macOS / Thorium".to_string(),
            passed: ebpf_active && sip,
            detail: format!("esf_active={ebpf_active}, sip_enabled={sip}"),
        });
    }

    #[cfg(any(
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        let pf_ok = Command::new("pfctl")
            .args(["-s", "info"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        checks.push(PostureCheck {
            id: "POST-01".to_string(),
            name: "BSD Packet Filter (pf) Active".to_string(),
            framework: "CIS BSD / Thorium".to_string(),
            passed: ebpf_active || pf_ok,
            detail: format!("pf_active={pf_ok}"),
        });
    }

    #[cfg(target_os = "windows")]
    {
        let defender = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-MpComputerStatus).RealTimeProtectionEnabled",
            ])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        checks.push(PostureCheck {
            id: "POST-01".to_string(),
            name: "Windows Defender & WFP Active".to_string(),
            framework: "CIS Windows / Thorium".to_string(),
            passed: ebpf_active || defender,
            detail: format!("wfp_active={ebpf_active}, defender_rtp={defender}"),
        });
    }

    checks.push(PostureCheck {
        id: "POST-03".to_string(),
        name: "TLS 1.3 Agent Transport Certificate".to_string(),
        framework: "SOC 2 / NIS2".to_string(),
        passed: has_tls,
        detail: tls_cert_path.display().to_string(),
    });
    checks
}

fn engine_label(kernel_active: bool) -> String {
    #[cfg(target_os = "linux")]
    {
        if kernel_active {
            "eBPF LSM + IMA".to_string()
        } else {
            "Linux Userspace".to_string()
        }
    }
    #[cfg(target_os = "macos")]
    {
        if kernel_active {
            "macOS ESF + pfctl".to_string()
        } else {
            "macOS Userspace".to_string()
        }
    }
    #[cfg(any(
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        if kernel_active {
            "BSD pfctl + MAC".to_string()
        } else {
            "BSD Userspace".to_string()
        }
    }
    #[cfg(target_os = "windows")]
    {
        if kernel_active {
            "Windows WDAC + WFP".to_string()
        } else {
            "Windows Userspace".to_string()
        }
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
        let _ = kernel_active;
        "Unix / Generic".to_string()
    }
}

pub fn collect_host_inventory(
    agent_id: &str,
    ebpf_active: bool,
    isolated: bool,
    prover_mode: &str,
    tls_cert_path: &Path,
) -> HostInventorySnapshot {
    let (disk_total_gb, disk_free_gb) = collect_disk_gb();
    HostInventorySnapshot {
        hostname: collect_hostname(),
        agent_id: agent_id.to_string(),
        sui_address: String::new(),
        org_id: None,
        os: std::env::consts::OS.to_string(),
        distro: collect_distro(),
        kernel: collect_kernel(),
        arch: std::env::consts::ARCH.to_string(),
        ip: collect_primary_ip(),
        cpu_count: collect_cpu_count(),
        memory_mb: collect_memory_mb(),
        disk_total_gb,
        disk_free_gb,
        engine: engine_label(ebpf_active),
        ebpf_active,
        isolated,
        agent_version: env!("CARGO_PKG_VERSION").to_string(),
        prover_mode: prover_mode.to_string(),
        packages: collect_packages(200),
        listening_ports: collect_listening_ports(100),
        posture_checks: collect_posture_checks(ebpf_active, tls_cert_path),
        timestamp_unix: now_unix(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_pkg_cmd_handles_missing_binary_and_echo_output() {
        assert!(collect_pkg_cmd("definitely-nonexistent-pkg-mgr", &[], '\t', "none", 10).is_none());
        let parsed = collect_pkg_cmd("printf", &["openssl\\t3.2.2\\ncurl\\t8.5.0\\n"], '\t', "test", 10).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "openssl");
        assert_eq!(parsed[0].manager, "test");
    }

    #[test]
    fn collect_host_inventory_populates_core_fields() {
        let snap = collect_host_inventory("agent-1", false, false, "colocated", Path::new("/tmp/missing.pem"));
        assert!(!snap.hostname.is_empty());
        assert!(snap.cpu_count >= 1);
        assert!(!snap.posture_checks.is_empty());
    }
}
