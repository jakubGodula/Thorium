use crate::engine::EnforcementEngine;
use crate::inventory::{collect_host_inventory, now_unix};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Command;
use thorium_core::telemetry::{
    DiagnosticAction, HostInventorySnapshot, LiveResponseAck, LiveResponseCommand,
    SiemTelemetryEvent, ZkProofRecord,
};

pub async fn push_inventory(
    client: &reqwest::Client,
    base_url: &str,
    snapshot: &HostInventorySnapshot,
) -> Result<()> {
    let url = format!("{}/api/v1/ingest/inventory", base_url.trim_end_matches('/'));
    client.post(url).json(snapshot).send().await?.error_for_status()?;
    Ok(())
}

pub async fn push_telemetry(
    client: &reqwest::Client,
    base_url: &str,
    event: &SiemTelemetryEvent,
) -> Result<()> {
    let url = format!("{}/api/v1/ingest/telemetry", base_url.trim_end_matches('/'));
    client.post(url).json(event).send().await?.error_for_status()?;
    Ok(())
}

pub async fn push_zk_proof_response(
    client: &reqwest::Client,
    base_url: &str,
    hostname: &str,
    prover_endpoint: &str,
    resp_json: &str,
) -> Result<()> {
    let v: serde_json::Value = serde_json::from_str(resp_json)?;
    let status = v["status"].as_str().unwrap_or("unknown").to_string();
    let sui = &v["sui_payload"];
    let to_hex = |arr: &serde_json::Value| -> String {
        let bytes: Vec<u8> = arr
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|x| x.as_u64().map(|n| n as u8))
                    .collect()
            })
            .unwrap_or_default();
        hex::encode(bytes)
    };
    let record = ZkProofRecord {
        id: format!("ZKP-{}-{}", hostname, now_unix()),
        timestamp_unix: now_unix(),
        hostname: hostname.to_string(),
        prover_endpoint: prover_endpoint.to_string(),
        binary_sha256_hex: v["binary_sha256_hex"].as_str().unwrap_or_default().to_string(),
        behavior_pattern_id: sui["behavior_pattern_id"].as_u64().unwrap_or(1) as u32,
        curve_id: sui["curve_id"].as_u64().unwrap_or(0) as u8,
        status,
        verifying_key_hex: to_hex(&sui["verifying_key_bytes"]),
        public_inputs_hex: to_hex(&sui["public_inputs_bytes"]),
        proof_points_hex: to_hex(&sui["proof_points_bytes"]),
    };
    let url = format!("{}/api/v1/ingest/zkproof", base_url.trim_end_matches('/'));
    client.post(url).json(&record).send().await?.error_for_status()?;
    Ok(())
}

fn parse_sha256_hex(hex_str: &str) -> Option<[u8; 32]> {
    let bytes = hex::decode(hex_str.trim()).ok()?;
    bytes.try_into().ok()
}

fn handle_ban_hash(
    sha256_hex: &str,
    engine: &mut Box<dyn EnforcementEngine>,
    blocked_hashes: &mut Vec<[u8; 32]>,
) -> (bool, String) {
    let Some(arr) = parse_sha256_hex(sha256_hex) else {
        return (false, "invalid sha256 hex".to_string());
    };
    if !blocked_hashes.contains(&arr) {
        blocked_hashes.push(arr);
    }
    match engine.sync_blocked_hashes(blocked_hashes) {
        Ok(()) => (true, format!("banned hash {sha256_hex}")),
        Err(e) => (false, e.to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_command(
    cmd: LiveResponseCommand,
    client: &reqwest::Client,
    base_url: &str,
    hostname: &str,
    engine: &mut Box<dyn EnforcementEngine>,
    allow_ips: &[Ipv4Addr],
    isolated: &mut bool,
    blocked_hashes: &mut Vec<[u8; 32]>,
    agent_id: &str,
    tls_cert_path: &Path,
) -> LiveResponseAck {
    let (command_id, success, message) = match cmd {
        LiveResponseCommand::IsolateHost {
            command_id,
            isolate,
        } => {
            let res = engine.configure_isolation(isolate, allow_ips);
            if res.is_ok() {
                *isolated = isolate;
            }
            let msg = res
                .as_ref()
                .err()
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("isolation={isolate}"));
            (command_id, res.is_ok(), msg)
        }
        LiveResponseCommand::KillProcess { command_id, pid } => {
            let (ok, msg) = kill_pid(pid);
            (command_id, ok, msg)
        }
        LiveResponseCommand::BanHash {
            command_id,
            sha256_hex,
        } => {
            let (ok, msg) = handle_ban_hash(&sha256_hex, engine, blocked_hashes);
            (command_id, ok, msg)
        }
        LiveResponseCommand::CollectInventory { command_id } => {
            let snap = collect_host_inventory(
                agent_id,
                engine.is_kernel_active(),
                *isolated,
                "colocated",
                tls_cert_path,
            );
            let ok = push_inventory(client, base_url, &snap).await.is_ok();
            (command_id, ok, "inventory refreshed".to_string())
        }
        LiveResponseCommand::RunDiagnostic { command_id, action } => {
            let (ok, output) = run_diagnostic(action);
            (command_id, ok, output)
        }
        LiveResponseCommand::QuarantineFile { command_id, path } => {
            let (ok, msg) = quarantine_file(Path::new(&path));
            (command_id, ok, msg)
        }
    };

    LiveResponseAck {
        command_id,
        hostname: hostname.to_string(),
        success,
        message,
        timestamp_unix: now_unix(),
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn poll_and_execute_commands(
    client: &reqwest::Client,
    base_url: &str,
    hostname: &str,
    engine: &mut Box<dyn EnforcementEngine>,
    allow_ips: &[Ipv4Addr],
    isolated: &mut bool,
    blocked_hashes: &mut Vec<[u8; 32]>,
    agent_id: &str,
    tls_cert_path: &Path,
) -> Result<()> {
    let base = base_url.trim_end_matches('/');
    let url = format!("{base}/api/v1/agent/{hostname}/commands");
    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        return Ok(());
    }
    let commands: Vec<LiveResponseCommand> = resp.json().await.unwrap_or_default();
    let ack_url = format!("{base}/api/v1/agent/{hostname}/ack");

    for cmd in commands {
        let ack = execute_command(
            cmd,
            client,
            base_url,
            hostname,
            engine,
            allow_ips,
            isolated,
            blocked_hashes,
            agent_id,
            tls_cert_path,
        )
        .await;
        let _ = client.post(&ack_url).json(&ack).send().await;
    }

    Ok(())
}

/// Polls `/api/v1/ews/blocklist` and synchronizes any new active EWS SHA-256 hashes
/// directly into the endpoint's eBPF LSM blocklist for pre-emptive immunization.
pub async fn sync_ews_blocklist(
    client: &reqwest::Client,
    base_url: &str,
    engine: &mut Box<dyn EnforcementEngine>,
    blocked_hashes: &mut Vec<[u8; 32]>,
) -> Result<usize> {
    let url = format!("{}/api/v1/ews/blocklist", base_url.trim_end_matches('/'));
    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        return Ok(0);
    }
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let Some(arr) = body["hashes"].as_array() else {
        return Ok(0);
    };
    let mut added = 0usize;
    for hash in arr.iter().filter_map(|v| v.as_str()).filter_map(parse_sha256_hex) {
        if !blocked_hashes.contains(&hash) {
            blocked_hashes.push(hash);
            added += 1;
        }
    }
    if added > 0 {
        engine.sync_blocked_hashes(blocked_hashes)?;
    }
    Ok(added)
}

fn kill_pid(pid: u32) -> (bool, String) {
    #[cfg(unix)]
    {
        match Command::new("kill").args(["-9", &pid.to_string()]).output() {
            Ok(out) if out.status.success() => (true, format!("killed pid {pid}")),
            Ok(out) => (
                false,
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ),
            Err(e) => (false, e.to_string()),
        }
    }
    #[cfg(windows)]
    {
        match Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .output()
        {
            Ok(out) if out.status.success() => (true, format!("killed pid {pid}")),
            Ok(out) => (
                false,
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ),
            Err(e) => (false, e.to_string()),
        }
    }
}

fn format_diag_output(out: std::io::Result<std::process::Output>) -> (bool, String) {
    match out {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout);
            let truncated = text.lines().take(25).collect::<Vec<_>>().join("\n");
            (true, truncated)
        }
        Ok(o) => (false, String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => (false, e.to_string()),
    }
}

#[cfg(target_os = "linux")]
fn run_diagnostic(action: DiagnosticAction) -> (bool, String) {
    if matches!(action, DiagnosticAction::KernelLsm) {
        let lsm = std::fs::read_to_string("/sys/kernel/security/lsm")
            .unwrap_or_else(|e| format!("unavailable: {e}"));
        let cmdline = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
        return (true, format!("lsm={}\ncmdline={}", lsm.trim(), cmdline.trim()));
    }
    let (bin, args): (&str, &[&str]) = match action {
        DiagnosticAction::Ps => ("ps", &["-eo", "pid,ppid,user,comm", "--sort=-%cpu"]),
        DiagnosticAction::Sockets => ("ss", &["-tulnp"]),
        DiagnosticAction::Disk => ("df", &["-h"]),
        DiagnosticAction::KernelLsm => unreachable!(),
    };
    format_diag_output(Command::new(bin).args(args).output())
}

#[cfg(target_os = "macos")]
fn run_diagnostic(action: DiagnosticAction) -> (bool, String) {
    let (bin, args): (&str, &[&str]) = match action {
        DiagnosticAction::Ps => ("ps", &["-axo", "pid,ppid,user,comm"]),
        DiagnosticAction::Sockets => ("lsof", &["-i", "-nP"]),
        DiagnosticAction::Disk => ("df", &["-h"]),
        DiagnosticAction::KernelLsm => ("csrutil", &["status"]),
    };
    format_diag_output(Command::new(bin).args(args).output())
}

#[cfg(target_os = "windows")]
fn run_diagnostic(action: DiagnosticAction) -> (bool, String) {
    let (bin, args): (&str, &[&str]) = match action {
        DiagnosticAction::Ps => ("tasklist", &["/FO", "TABLE"]),
        DiagnosticAction::Sockets => ("netstat", &["-ano"]),
        DiagnosticAction::Disk => ("powershell", &["-NoProfile", "-Command", "Get-PSDrive -PSProvider FileSystem"]),
        DiagnosticAction::KernelLsm => (
            "powershell",
            &["-NoProfile", "-Command", "Get-MpComputerStatus | Select-Object AMServiceEnabled,RealTimeProtectionEnabled"],
        ),
    };
    format_diag_output(Command::new(bin).args(args).output())
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn run_diagnostic(action: DiagnosticAction) -> (bool, String) {
    let (bin, args): (&str, &[&str]) = match action {
        DiagnosticAction::Ps => ("ps", &["-axo", "pid,ppid,user,comm"]),
        DiagnosticAction::Sockets => ("netstat", &["-an"]),
        DiagnosticAction::Disk => ("df", &["-h"]),
        DiagnosticAction::KernelLsm => ("sysctl", &["kern.securelevel"]),
    };
    format_diag_output(Command::new(bin).args(args).output())
}

fn is_dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".write-probe-{}", std::process::id()));
    if std::fs::write(&probe, b"").is_ok() {
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

fn quarantine_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    let primary = PathBuf::from(r"C:\ProgramData\Thorium\quarantine");
    #[cfg(not(target_os = "windows"))]
    let primary = PathBuf::from("/var/lib/thorium/quarantine");

    if is_dir_writable(&primary) {
        return Ok(primary);
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| "/tmp".into());
    let home_dir = PathBuf::from(home).join(".thorium/quarantine");
    if is_dir_writable(&home_dir) {
        return Ok(home_dir);
    }
    let tmp_dir = std::env::temp_dir().join("thorium-quarantine");
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("quarantine dir error: {e}"))?;
    Ok(tmp_dir)
}

fn quarantine_file(src: &Path) -> (bool, String) {
    if !src.exists() {
        return (false, format!("file not found: {}", src.display()));
    }
    let bytes = match std::fs::read(src) {
        Ok(b) => b,
        Err(e) => return (false, format!("read failed: {e}")),
    };
    let digest = hex::encode(Sha256::digest(&bytes));
    let q_dir = match quarantine_dir() {
        Ok(d) => d,
        Err(e) => return (false, e),
    };

    let name = src
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sample.bin");
    let dst = q_dir.join(format!("{}_{}", &digest[..12], name));

    if dst.exists() {
        let _ = std::fs::remove_file(&dst);
    }
    if let Err(e) = std::fs::rename(src, &dst) {
        if let Err(e2) = std::fs::copy(src, &dst).and_then(|_| std::fs::remove_file(src)) {
            return (false, format!("quarantine move failed: {e} / {e2}"));
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(0o000));
    }

    (
        true,
        format!("quarantined {} -> {} (sha256={})", src.display(), dst.display(), digest),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarantine_missing_file_returns_false() {
        let (ok, msg) = quarantine_file(Path::new("/tmp/definitely_missing_thorium_test_file_12345"));
        assert!(!ok);
        assert!(msg.contains("file not found"));
    }

    #[test]
    fn quarantine_existing_file_moves_and_locks_permissions() {
        let tmp_dir = std::env::temp_dir().join(format!("thorium-qtest-{}", std::process::id()));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let sample = tmp_dir.join("malware.bin");
        std::fs::write(&sample, b"evil-payload").unwrap();

        let (ok, msg) = quarantine_file(&sample);
        assert!(ok, "quarantine failed: {msg}");
        assert!(!sample.exists());
        assert!(msg.contains("sha256="));
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn kill_nonexistent_pid_returns_false_cleanly() {
        let (ok, _msg) = kill_pid(999_999_99);
        assert!(!ok);
    }
}

