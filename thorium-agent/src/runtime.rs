use crate::config::AgentConfig;
use crate::control_client;
use crate::engine::{EnforcementEngine, KernelExecEvent};
use crate::identity::AgentIdentity;
use crate::inventory;
use crate::prover_client;
use crate::ws_server;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use thorium_core::{
    evidence_signing_payload, BehaviorRule, BehavioralEvidence, Severity, SiemCategory,
    SiemTelemetryEvent,
};
use tokio::sync::broadcast;

#[derive(Serialize, Deserialize, Debug)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

#[cfg(target_os = "linux")]
pub fn read_proc_ppid(proc_dir: &Path) -> u32 {
    std::fs::read_to_string(proc_dir.join("status"))
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("PPid:"))
                .and_then(|rest| rest.trim().parse::<u32>().ok())
        })
        .unwrap_or(0)
}

pub fn resolve_key_path(cfg: &AgentConfig) -> PathBuf {
    let preferred = PathBuf::from(&cfg.key_path);
    let writable = preferred
        .parent()
        .map(|p| std::fs::create_dir_all(p).is_ok())
        .unwrap_or(false);
    if writable {
        return preferred;
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home).join(".thorium/agent.key")
}

pub fn maybe_start_wss_server(
    cfg: &AgentConfig,
    ws_tx: &broadcast::Sender<String>,
) -> Result<()> {
    let cert_p = PathBuf::from(&cfg.tls_cert_path);
    let key_p = PathBuf::from(&cfg.tls_key_path);
    if !cert_p.exists() || !key_p.exists() {
        println!("[wss] TLS cert/key not found; skipping wss:// listener");
        return Ok(());
    }
    let ca_p = cfg.tls_client_ca_path.as_ref().map(PathBuf::from);
    let tls_cfg = ws_server::build_tls13_server_config_with_mtls(
        &cert_p,
        &key_p,
        ca_p.as_deref(),
        cfg.tls_require_mtls,
    )?;
    let addr = cfg.ws_listen_addr.clone();
    let tx_clone = ws_tx.clone();
    println!(
        "[wss] Certificate validated (mTLS: {})",
        if ca_p.is_some() { "enabled" } else { "disabled" }
    );
    tokio::spawn(async move {
        if let Err(e) = ws_server::run_wss_server(&addr, tls_cfg, tx_clone).await {
            eprintln!("[wss] Server error: {e:#}");
        }
    });
    Ok(())
}

pub async fn maybe_enroll_endpoint(
    http_client: &reqwest::Client,
    cp_url: Option<&str>,
    token: Option<&str>,
    hostname: &str,
    sui_address: &str,
) {
    let (Some(cp_url), Some(token)) = (cp_url, token) else {
        return;
    };
    let redeem_url = format!("{}/api/v1/orgs/invites/redeem", cp_url.trim_end_matches('/'));
    let payload = serde_json::json!({
        "token": token,
        "hostname": hostname,
        "sui_address": sui_address,
    });
    match http_client.post(&redeem_url).json(&payload).send().await {
        Ok(resp) if resp.status().is_success() => {
            println!("[enroll] Enrolled endpoint {hostname} ({sui_address}) with organization invite");
        }
        Ok(resp) => {
            let status = resp.status();
            let err_txt = resp.text().await.unwrap_or_default();
            eprintln!("[enroll] Invite redemption rejected ({status}): {err_txt}");
        }
        Err(e) => eprintln!("[enroll] Could not reach control plane at {redeem_url}: {e}"),
    }
}

pub fn compute_process_delta(
    all_procs: Vec<ProcessInfo>,
    is_baseline: bool,
    seen_procs: &mut HashMap<u32, (u32, String)>,
) -> Vec<ProcessInfo> {
    if is_baseline {
        for p in &all_procs {
            seen_procs.insert(p.pid, (p.ppid, p.name.clone()));
        }
        return all_procs;
    }
    let mut spawned = Vec::new();
    for p in all_procs {
        let changed = seen_procs
            .get(&p.pid)
            .map(|(ppid, name)| *ppid != p.ppid || *name != p.name)
            .unwrap_or(true);
        if changed {
            seen_procs.insert(p.pid, (p.ppid, p.name.clone()));
            spawned.push(p);
        }
    }
    spawned
}

const LEGACY_PTRACE: [u8; 32] = [0xA1; 32];
const LEGACY_SOCKET: [u8; 32] = [0xA2; 32];
const LEGACY_KMOD: [u8; 32] = [0xA3; 32];

#[cfg(target_os = "linux")]
fn resolve_kernel_event_meta(k_ev: &KernelExecEvent) -> (u32, String, String, String) {
    let proc_dir = PathBuf::from(format!("/proc/{}", k_ev.pid));
    let ppid = read_proc_ppid(&proc_dir).max(1);
    let proc_comm = std::fs::read_to_string(proc_dir.join("comm"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let comm = if !proc_comm.is_empty() {
        proc_comm
    } else {
        k_ev.comm.clone()
    };
    let exe_path = std::fs::read_link(proc_dir.join("exe"))
        .ok()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let is_legacy_marker = matches!(
        k_ev.binary_sha256,
        LEGACY_PTRACE | LEGACY_SOCKET | LEGACY_KMOD
    );
    let resolved_sha = if k_ev.binary_sha256 != [0u8; 32] && !is_legacy_marker {
        hex::encode(k_ev.binary_sha256)
    } else if !exe_path.is_empty() && k_ev.hook_id <= 2 {
        std::fs::read(&exe_path)
            .ok()
            .map(|bytes| hex::encode(Sha256::digest(&bytes)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let display_path = if !exe_path.is_empty() {
        exe_path
    } else if !comm.is_empty() {
        comm.clone()
    } else {
        format!("pid:{}", k_ev.pid)
    };
    let display_comm = if !comm.is_empty() {
        comm
    } else {
        display_path
            .rsplit('/')
            .next()
            .unwrap_or(&display_path)
            .to_string()
    };
    (ppid, display_comm, display_path, resolved_sha)
}

#[cfg(not(target_os = "linux"))]
fn resolve_kernel_event_meta(k_ev: &KernelExecEvent) -> (u32, String, String, String) {
    let sha = if k_ev.binary_sha256 != [0u8; 32] {
        hex::encode(k_ev.binary_sha256)
    } else {
        String::new()
    };
    let c = if !k_ev.comm.is_empty() {
        k_ev.comm.clone()
    } else {
        format!("pid:{}", k_ev.pid)
    };
    (1u32, c.clone(), c, sha)
}

fn classify_kernel_hook(k_ev: &KernelExecEvent) -> (SiemCategory, Severity, &'static str, &'static str) {
    let effective_hook = match k_ev.binary_sha256 {
        LEGACY_PTRACE => 3,
        LEGACY_SOCKET => 4,
        LEGACY_KMOD => 5,
        _ => k_ev.hook_id,
    };
    if k_ev.blocked {
        let act = if effective_hook == 2 {
            "file_open_blocked"
        } else {
            "exec_blocked"
        };
        return (SiemCategory::EbpfBlock, Severity::Critical, act, "BLOCKED (-EPERM)");
    }
    match effective_hook {
        3 => (SiemCategory::Process, Severity::High, "ptrace_check", "ptrace_access_check"),
        4 => (SiemCategory::Network, Severity::Info, "socket_connect", "socket_connect"),
        5 => (SiemCategory::Process, Severity::Medium, "kmod_request", "kernel_module_request"),
        _ => (SiemCategory::Process, Severity::Info, "exec_trace", "traced exec"),
    }
}

pub async fn forward_kernel_events(
    engine: &mut Box<dyn EnforcementEngine>,
    http_client: &reqwest::Client,
    cp_url: &str,
    hostname: &str,
    idx: u64,
    ws_tx: &broadcast::Sender<String>,
) {
    for (ev_i, k_ev) in engine.drain_exec_events().into_iter().enumerate() {
        let (ppid, comm, binary_path, sha_hex) = resolve_kernel_event_meta(&k_ev);
        let (category, severity, action, hook_label) = classify_kernel_hook(&k_ev);
        let sha_suffix = if sha_hex.len() >= 16 {
            format!(", sha256={}...", &sha_hex[..16])
        } else {
            String::new()
        };
        let summary = format!(
            "Kernel eBPF LSM {}: {} (pid={}, ppid={}, uid={}{})",
            hook_label, binary_path, k_ev.pid, ppid, k_ev.uid, sha_suffix
        );
        let kern_siem = SiemTelemetryEvent {
            id: format!("EBPF-{}-{}-{}-{}", k_ev.pid, inventory::now_unix(), idx, ev_i),
            timestamp_unix: inventory::now_unix(),
            hostname: hostname.to_string(),
            category,
            severity,
            action: action.to_string(),
            actor: format!("uid:{}", k_ev.uid),
            binary_path: binary_path.clone(),
            binary_sha256: sha_hex.clone(),
            pid: k_ev.pid,
            ppid,
            summary: summary.clone(),
            raw_json: serde_json::json!({
                "pid": k_ev.pid,
                "ppid": ppid,
                "uid": k_ev.uid,
                "comm": comm,
                "binary_path": binary_path,
                "binary_sha256": sha_hex,
                "blocked": k_ev.blocked,
                "summary": summary,
            })
            .to_string(),
        };
        let _ = ws_tx.send(kern_siem.raw_json.clone());
        let _ = control_client::push_telemetry(http_client, cp_url, &kern_siem).await;
    }
}

#[cfg(target_os = "linux")]
pub async fn collect_linux_socket_events(
    http_client: &reqwest::Client,
    cp_url: &str,
    hostname: &str,
    seen_sockets: &mut HashSet<String>,
) {
    let Ok(ss_out) = std::process::Command::new("ss").args(["-tunpH"]).output() else {
        return;
    };
    for (s_i, line) in String::from_utf8_lossy(&ss_out.stdout)
        .lines()
        .take(20)
        .enumerate()
    {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        let (proto, state, local_addr, peer_addr) = (cols[0], cols[1], cols[4], cols[5]);
        let sig_key = format!("{proto}:{state}:{local_addr}:{peer_addr}");
        if !seen_sockets.insert(sig_key) {
            continue;
        }
        let proc_col = cols.get(6).copied().unwrap_or("");
        let pid = proc_col
            .split("pid=")
            .nth(1)
            .and_then(|s| s.split([',', ')']).next())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        let comm = proc_col
            .split("((\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .unwrap_or(proto)
            .to_string();
        let ppid = read_proc_ppid(Path::new(&format!("/proc/{pid}"))).max(1);
        let remote_ip = peer_addr.rsplit_once(':').map(|(h, _)| h).unwrap_or(peer_addr);
        let summary = format!(
            "{} {} {} -> {} ({}, pid={}, ppid={})",
            proto.to_uppercase(),
            state,
            local_addr,
            peer_addr,
            comm,
            pid,
            ppid
        );
        let net_ev = SiemTelemetryEvent {
            id: format!("NET-{}-{}-{}", pid, inventory::now_unix(), s_i),
            timestamp_unix: inventory::now_unix(),
            hostname: hostname.to_string(),
            category: SiemCategory::Network,
            severity: Severity::Info,
            action: format!("{proto}_socket"),
            actor: comm.clone(),
            binary_path: comm.clone(),
            binary_sha256: String::new(),
            pid,
            ppid,
            summary: summary.clone(),
            raw_json: serde_json::json!({
                "pid": pid,
                "ppid": ppid,
                "comm": comm,
                "local_addr": local_addr,
                "remote_ip": remote_ip,
                "peer_addr": peer_addr,
                "summary": summary,
            })
            .to_string(),
        };
        let _ = control_client::push_telemetry(http_client, cp_url, &net_ev).await;
    }
    if seen_sockets.len() > 1024 {
        seen_sockets.clear();
    }
}

#[cfg(target_os = "linux")]
fn classify_journal_entry(ident: &str, msg: &str) -> (SiemCategory, Severity, &'static str) {
    let lower_id = ident.to_lowercase();
    let lower_msg = msg.to_lowercase();
    const AUTH_IDENTS: &[&str] = &["ssh", "sudo", "pam", "polkit", "login"];
    const NET_IDENTS: &[&str] = &["network", "firewall", "nft", "resolved", "dhclient"];

    if lower_id == "su" || AUTH_IDENTS.iter().any(|k| lower_id.contains(k)) {
        let failed = lower_msg.contains("fail") || lower_msg.contains("invalid");
        return (
            SiemCategory::Auth,
            if failed { Severity::Medium } else { Severity::Info },
            if failed { "auth_failed" } else { "auth_session" },
        );
    }
    if NET_IDENTS.iter().any(|k| lower_id.contains(k)) {
        return (SiemCategory::Network, Severity::Info, "net_service");
    }
    (SiemCategory::Process, Severity::Info, "service_log")
}

#[cfg(target_os = "linux")]
pub async fn collect_linux_journal_events(
    http_client: &reqwest::Client,
    cp_url: &str,
    hostname: &str,
    seen_journal: &mut HashSet<String>,
) {
    let Ok(j_out) = std::process::Command::new("journalctl")
        .args(["-o", "json", "-n", "12", "--no-pager"])
        .output()
    else {
        return;
    };
    for (j_i, line) in String::from_utf8_lossy(&j_out.stdout).lines().enumerate() {
        let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let cursor = val.get("__CURSOR").and_then(|v| v.as_str()).unwrap_or("");
        if cursor.is_empty() || !seen_journal.insert(cursor.to_string()) {
            continue;
        }
        let msg = val
            .get("MESSAGE")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if msg.is_empty() || msg.contains("thorium-agent") {
            continue;
        }
        let ident = val
            .get("SYSLOG_IDENTIFIER")
            .or_else(|| val.get("_COMM"))
            .and_then(|v| v.as_str())
            .unwrap_or("systemd")
            .to_string();
        let pid = val
            .get("_PID")
            .or_else(|| val.get("SYSLOG_PID"))
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        let exe = val
            .get("_EXE")
            .and_then(|v| v.as_str())
            .unwrap_or(&ident)
            .to_string();
        let ppid = read_proc_ppid(Path::new(&format!("/proc/{pid}"))).max(1);
        let (cat, sev, act) = classify_journal_entry(&ident, msg);
        let summary = format!("[{ident}] {msg}");
        let j_ev = SiemTelemetryEvent {
            id: format!("JRN-{}-{}-{}", pid, inventory::now_unix(), j_i),
            timestamp_unix: inventory::now_unix(),
            hostname: hostname.to_string(),
            category: cat,
            severity: sev,
            action: act.to_string(),
            actor: ident.clone(),
            binary_path: exe.clone(),
            binary_sha256: String::new(),
            pid,
            ppid,
            summary: summary.clone(),
            raw_json: serde_json::json!({
                "pid": pid,
                "ppid": ppid,
                "comm": ident,
                "binary_path": exe,
                "summary": summary,
            })
            .to_string(),
        };
        let _ = control_client::push_telemetry(http_client, cp_url, &j_ev).await;
    }
    if seen_journal.len() > 2048 {
        seen_journal.clear();
    }
}

pub async fn ship_sample_evidence(
    cfg: &AgentConfig,
    identity: &AgentIdentity,
    http_client: &reqwest::Client,
    hostname: &str,
) {
    let mut ev = BehavioralEvidence {
        binary_sha256: Sha256::digest(b"sample").into(),
        behavior_pattern_id: 1,
        observed_syscalls: vec!["execve".into()],
        timestamp_unix: chrono::Utc::now().timestamp() as u64,
        hostname: "localhost".into(),
        binary_path: "/usr/bin/sample".into(),
        remote_ips: vec![],
        agent_pubkey: identity.pubkey_bytes,
        signature: Vec::new(),
    };
    ev.signature = identity.sign(&evidence_signing_payload(&ev));
    let rule = BehaviorRule {
        pattern_id: 1,
        name: "Unauthorized Outbound Exec".into(),
        required_syscalls: vec!["execve".into()],
        expected_binary_sha256: None,
    };
    match prover_client::ship_evidence(&cfg.prover_endpoint, ev, rule).await {
        Ok(resp) => {
            println!("[prover] Proof response: {}", resp.trim());
            if let Some(ref cp_url) = cfg.control_plane_url {
                let _ = control_client::push_zk_proof_response(
                    http_client,
                    cp_url,
                    hostname,
                    &cfg.prover_endpoint,
                    &resp,
                )
                .await;
            }
        }
        Err(e) => eprintln!("[prover] Shipping skipped (prover offline): {e:#}"),
    }
}
