use crate::util::unix_now;
use crate::store::Store;
use crate::ws::format_ws_event;
use anyhow::Result;
use std::sync::Arc;
use thorium_core::telemetry::{Severity, SiemCategory, SiemTelemetryEvent};
use tokio::sync::{broadcast, Mutex};

pub fn parse_syslog_line(raw: &str, peer_ip: &str) -> SiemTelemetryEvent {
    let trimmed = raw.trim();
    let body = trimmed
        .find('>')
        .map(|idx| trimmed[idx + 1..].trim())
        .unwrap_or(trimmed);
    let lower = body.to_lowercase();
    let (category, severity, action) =
        if lower.contains("failed password") || lower.contains("authentication failure") {
            (SiemCategory::Auth, Severity::Medium, "auth_failed")
        } else if lower.contains("drop") || lower.contains("deny") || lower.contains("blocked") {
            (SiemCategory::Network, Severity::High, "network_drop")
        } else {
            (SiemCategory::Process, Severity::Info, "syslog_event")
        };
    let now = unix_now();
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let hostname = if tokens.len() >= 4 && tokens[2].contains(':') {
        tokens[3].to_string()
    } else {
        peer_ip.to_string()
    };
    SiemTelemetryEvent {
        id: format!("SYSLOG-{now}-{}", body.len()),
        timestamp_unix: now,
        hostname,
        category,
        severity,
        action: action.to_string(),
        actor: "syslog".to_string(),
        binary_path: "/usr/sbin/rsyslogd".to_string(),
        binary_sha256: String::new(),
        pid: 0,
        ppid: 1,
        summary: body.to_string(),
        raw_json: serde_json::json!({ "syslog": trimmed, "peer": peer_ip }).to_string(),
    }
}

pub async fn run_syslog_udp(
    addr: &str,
    store: Arc<Mutex<Store>>,
    ws_tx: broadcast::Sender<String>,
) -> Result<()> {
    let sock = tokio::net::UdpSocket::bind(addr).await?;
    println!("[syslog] UDP collector listening on {addr}");
    let mut buf = vec![0u8; 4096];
    loop {
        let (len, peer) = sock.recv_from(&mut buf).await?;
        let raw = String::from_utf8_lossy(&buf[..len]);
        let ev = parse_syslog_line(&raw, &peer.ip().to_string());
        let ws_payload = format_ws_event(&ev);
        let mut st = store.lock().await;
        if st.ingest_telemetry(ev).is_ok() {
            let _ = ws_tx.send(ws_payload);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_syslog_line;

    #[test]
    fn parse_syslog_classifies_failed_ssh_as_auth_failed() {
        let ev = parse_syslog_line(
            "<38>Nov 20 21:00:00 fw-edge sshd[12]: Failed password for admin from 45.12.33.2",
            "192.168.122.10",
        );
        assert_eq!(ev.hostname, "fw-edge");
        assert_eq!(ev.action, "auth_failed");
    }
}
