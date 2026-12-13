#[macro_use]
mod cfg_macros;
cfg_bsd! {
    mod bsd;
}
mod config;
mod control_client;
#[cfg(target_os = "linux")]
mod ebpf;
mod engine;
mod identity;
mod inventory;
#[cfg(target_os = "macos")]
mod macos;
mod prover_client;
mod runtime;
mod sui_sync;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
mod windows_etw;
mod ws_server;

use anyhow::Result;
use clap::Parser;
use config::AgentConfig;
use engine::create_engine;
use identity::AgentIdentity;
use runtime::ProcessInfo;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;
use thorium_core::{Severity, SiemCategory, SiemTelemetryEvent};
use tokio::sync::broadcast;
use tokio::time::sleep;

#[derive(Parser)]
#[command(name = "thorium-agent", about = "Thorium eBPF XDR Agent")]
struct Cli {
    #[arg(long)]
    config: Option<PathBuf>,
    /// One-time organization invite token to enroll this endpoint
    #[arg(long)]
    enroll: Option<String>,
    /// Optional control-plane URL override during enrollment
    #[arg(long)]
    control_plane_url: Option<String>,
    /// Optional organization object ID override
    #[arg(long)]
    org_id: Option<String>,
    /// Run a single telemetry/sync cycle and exit (useful for smoke tests)
    #[arg(long)]
    once: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct TelemetryEvent {
    agent_id: String,
    hostname: String,
    timestamp: String,
    event_type: String,
    ebpf_active: bool,
    data: serde_json::Value,
    signature: String,
}

fn scan_proc_fallback(limit: usize) -> Vec<ProcessInfo> {
    #[cfg(target_os = "linux")]
    {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return out;
        };
        for entry in entries.flatten() {
            if out.len() >= limit {
                break;
            }
            let fname = entry.file_name();
            let Some(pid) = fname.to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let ppid = runtime::read_proc_ppid(&entry.path());
            if pid == 2 || ppid == 2 {
                continue;
            }
            if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) {
                out.push(ProcessInfo {
                    pid,
                    ppid,
                    name: comm.trim().to_string(),
                });
            }
        }
        out
    }

    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let Ok(output) = std::process::Command::new("ps")
            .args(["-axo", "pid=,ppid=,comm="])
            .output()
        else {
            return Vec::new();
        };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let pid = parts.next()?.parse::<u32>().ok()?;
                let ppid = parts.next()?.parse::<u32>().ok()?;
                let name = parts.next()?.to_string();
                Some(ProcessInfo { pid, ppid, name })
            })
            .take(limit)
            .collect()
    }

    #[cfg(target_os = "windows")]
    {
        let Ok(output) = std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .output()
        else {
            return Vec::new();
        };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let cols: Vec<&str> = line.split("\",\"").collect();
                let name = cols.first()?.trim_matches('"').to_string();
                let pid = cols.get(1)?.trim_matches('"').parse::<u32>().ok()?;
                Some(ProcessInfo { pid, ppid: 0, name })
            })
            .take(limit)
            .collect()
    }

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = limit;
        Vec::new()
    }
}

fn load_effective_config(cli: &Cli) -> Result<AgentConfig> {
    let mut cfg = match &cli.config {
        Some(p) => AgentConfig::from_toml_file(p)?,
        None => AgentConfig::default(),
    };
    if let Some(url) = &cli.control_plane_url {
        cfg.control_plane_url = Some(url.clone());
    }
    if let Some(oid) = &cli.org_id {
        cfg.org_id = Some(oid.clone());
    }
    Ok(cfg)
}

#[allow(clippy::too_many_arguments)]
async fn sync_control_plane_cycle(
    cp_url: &str,
    idx: u64,
    is_baseline: bool,
    delta_count: usize,
    json_line: String,
    hostname: &str,
    identity: &AgentIdentity,
    cert_p: &std::path::Path,
    http_client: &reqwest::Client,
    engine: &mut Box<dyn engine::EnforcementEngine>,
    allow_ips: &[Ipv4Addr],
    isolated: &mut bool,
    blocked_hashes: &mut Vec<[u8; 32]>,
    ws_tx: &broadcast::Sender<String>,
    seen_sockets: &mut HashSet<String>,
    seen_journal: &mut HashSet<String>,
) {
    if idx % 10 == 0 {
        let snap = inventory::collect_host_inventory(
            &identity.agent_id,
            engine.is_kernel_active(),
            *isolated,
            "colocated",
            cert_p,
        );
        if let Err(e) = control_client::push_inventory(http_client, cp_url, &snap).await {
            eprintln!("[control-plane] Inventory push skipped (offline): {e}");
        }
    }
    if delta_count > 0 {
        let siem_ev = SiemTelemetryEvent {
            id: format!("EVT-{}-{}", inventory::now_unix(), idx),
            timestamp_unix: inventory::now_unix(),
            hostname: hostname.to_string(),
            category: SiemCategory::Process,
            severity: Severity::Info,
            action: if is_baseline {
                "process_baseline".to_string()
            } else {
                "process_spawn".to_string()
            },
            actor: "thorium-agent".to_string(),
            binary_path: "/opt/thorium/bin/thorium-agent".to_string(),
            binary_sha256: String::new(),
            pid: std::process::id(),
            ppid: 1,
            summary: if is_baseline {
                format!("Userspace process baseline ({delta_count} processes)")
            } else {
                format!("Spawned {delta_count} new process(es)")
            },
            raw_json: json_line,
        };
        let _ = control_client::push_telemetry(http_client, cp_url, &siem_ev).await;
    }

    runtime::forward_kernel_events(engine, http_client, cp_url, hostname, idx, ws_tx).await;

    #[cfg(target_os = "linux")]
    {
        runtime::collect_linux_socket_events(http_client, cp_url, hostname, seen_sockets).await;
        runtime::collect_linux_journal_events(http_client, cp_url, hostname, seen_journal).await;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (seen_sockets, seen_journal);

    let _ = control_client::poll_and_execute_commands(
        http_client,
        cp_url,
        hostname,
        engine,
        allow_ips,
        isolated,
        blocked_hashes,
        &identity.agent_id,
        cert_p,
    )
    .await;

    if let Ok(added) =
        control_client::sync_ews_blocklist(http_client, cp_url, engine, blocked_hashes).await
    {
        if added > 0 {
            println!("[ews] Pre-emptively immunized endpoint with {added} EWS hash(es)");
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = load_effective_config(&cli)?;
    let identity = AgentIdentity::load_or_create(&runtime::resolve_key_path(&cfg))?;
    println!("--- Thorium XDR Agent Starting ---");
    println!(
        "Agent Identity: {} (pubkey={})",
        identity.agent_id,
        hex::encode(identity.pubkey_bytes)
    );

    let mut engine = create_engine(&PathBuf::from(&cfg.ebpf_elf_path));
    let allow_ips: Vec<Ipv4Addr> = cfg
        .allowed_egress_ips
        .iter()
        .filter_map(|s| s.parse().ok())
        .collect();
    let _ = engine.configure_isolation(cfg.network_isolation, &allow_ips);

    let (ws_tx, _) = broadcast::channel::<String>(256);
    runtime::maybe_start_wss_server(&cfg, &ws_tx)?;

    let mut blocked_hashes: Vec<[u8; 32]> = Vec::new();
    match sui_sync::sync_from_sui_rpc(&cfg.sui_rpc_url, &cfg.global_registry_id).await {
        Ok(state) => {
            println!(
                "[sui] Synced GlobalRegistry: verified_binaries={}, next_rule_id={}",
                state.verified_binary_count, state.next_rule_id
            );
            blocked_hashes = state.blocked_hashes;
            let _ = engine.sync_blocked_hashes(&blocked_hashes);
        }
        Err(e) => eprintln!("[sui] Sync skipped/failed: {e:#}"),
    }

    let http_client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()?;
    let mut isolated = cfg.network_isolation;
    let hostname = inventory::collect_hostname();
    let cert_p = PathBuf::from(&cfg.tls_cert_path);
    let invite_token = cli.enroll.as_deref().or(cfg.invite_token.as_deref());
    runtime::maybe_enroll_endpoint(
        &http_client,
        cfg.control_plane_url.as_deref(),
        invite_token,
        &hostname,
        &identity.sui_address,
    )
    .await;

    let mut seen_procs: HashMap<u32, (u32, String)> = HashMap::new();
    let mut seen_sockets: HashSet<String> = HashSet::new();
    let mut seen_journal: HashSet<String> = HashSet::new();
    let mut idx: u64 = 0;

    loop {
        let is_baseline = idx % 15 == 0;
        let delta_procs =
            runtime::compute_process_delta(scan_proc_fallback(512), is_baseline, &mut seen_procs);
        let timestamp = chrono::Utc::now().to_rfc3339();
        let data = serde_json::to_value(&delta_procs)?;
        let payload = format!("{}:{}:{}", identity.agent_id, timestamp, data);
        let event = TelemetryEvent {
            agent_id: identity.agent_id.clone(),
            hostname: hostname.clone(),
            timestamp,
            event_type: if is_baseline {
                "PROCESS_BASELINE".to_string()
            } else {
                "PROCESS_SPAWN".to_string()
            },
            ebpf_active: engine.is_kernel_active(),
            data,
            signature: hex::encode(identity.sign(payload.as_bytes())),
        };
        let json_line = serde_json::to_string(&event)?;
        if !delta_procs.is_empty() {
            let _ = ws_tx.send(json_line.clone());
        }

        if let Some(ref cp_url) = cfg.control_plane_url {
            sync_control_plane_cycle(
                cp_url,
                idx,
                is_baseline,
                delta_procs.len(),
                json_line,
                &hostname,
                &identity,
                &cert_p,
                &http_client,
                &mut engine,
                &allow_ips,
                &mut isolated,
                &mut blocked_hashes,
                &ws_tx,
                &mut seen_sockets,
                &mut seen_journal,
            )
            .await;
        }

        println!(
            "[{}] {} (ebpf_active={}) sig={}...",
            event.timestamp,
            event.event_type,
            event.ebpf_active,
            &event.signature[..16]
        );

        if cli.once || idx % 10 == 0 {
            runtime::ship_sample_evidence(&cfg, &identity, &http_client, &hostname).await;
        }
        if cli.once {
            break;
        }
        idx += 1;
        sleep(Duration::from_secs(3)).await;
    }

    Ok(())
}
