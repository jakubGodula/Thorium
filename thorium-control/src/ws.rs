use crate::util::{extract_query_param, write_http};
use crate::store::{self, Store};
use anyhow::Result;
use std::sync::Arc;
use thorium_core::telemetry::{Severity, SiemCategory, SiemTelemetryEvent};
use tokio::io::AsyncWriteExt;
use tokio::sync::{broadcast, Mutex};
use tungstenite::handshake::derive_accept_key;

fn category_label(cat: &SiemCategory) -> &'static str {
    match cat {
        SiemCategory::EbpfBlock => "eBPF Block",
        SiemCategory::Network => "Network",
        SiemCategory::Auth => "Auth",
        SiemCategory::Process => "Process",
        _ => "Process",
    }
}

fn severity_label(sev: &Severity) -> &'static str {
    match sev {
        Severity::Critical => "Critical",
        Severity::High => "High",
        Severity::Medium => "Medium",
        _ => "Low",
    }
}

fn enrich_event_data(ev: &SiemTelemetryEvent) -> serde_json::Value {
    let mut data = serde_json::from_str::<serde_json::Value>(&ev.raw_json).unwrap_or_else(|_| {
        serde_json::json!({
            "pid": ev.pid,
            "ppid": ev.ppid,
            "binary_path": ev.binary_path,
            "binary_sha256": ev.binary_sha256,
            "summary": ev.summary,
        })
    });
    let Some(obj) = data.as_object_mut() else {
        return data;
    };
    if !obj.contains_key("summary") && !ev.summary.is_empty() {
        obj.insert("summary".into(), serde_json::Value::String(ev.summary.clone()));
    }
    if !obj.contains_key("ppid") && ev.ppid > 0 {
        obj.insert("ppid".into(), serde_json::json!(ev.ppid));
    }
    if !obj.contains_key("binary_path") && !ev.binary_path.is_empty() {
        obj.insert(
            "binary_path".into(),
            serde_json::Value::String(ev.binary_path.clone()),
        );
    }
    data
}

pub fn format_ws_event(ev: &SiemTelemetryEvent) -> String {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&ev.raw_json) {
        if val.get("event_type").is_some() && val.get("data").is_some() {
            return ev.raw_json.clone();
        }
    }
    let ts = chrono::DateTime::from_timestamp(ev.timestamp_unix as i64, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
    serde_json::json!({
        "agent_id": ev.actor,
        "hostname": ev.hostname,
        "timestamp": ts,
        "event_type": ev.action,
        "category": category_label(&ev.category),
        "severity": severity_label(&ev.severity),
        "ebpf_active": matches!(ev.category, SiemCategory::EbpfBlock),
        "data": enrich_event_data(ev),
        "signature": "",
    })
    .to_string()
}

pub async fn write_ws_text_frame<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    payload: &[u8],
) -> std::io::Result<()> {
    let mut header = Vec::with_capacity(10);
    header.push(0x81);
    let len = payload.len();
    if len <= 125 {
        header.push(len as u8);
    } else if len <= 65535 {
        header.push(126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    writer.write_all(&header).await?;
    writer.write_all(payload).await?;
    writer.flush().await
}

async fn resolve_ws_scope(
    store: &Arc<Mutex<Store>>,
    ws_org: &str,
    ws_acct: &str,
) -> Result<bool, (u16, &'static str)> {
    if ws_org.is_empty() {
        return Ok(false);
    }
    let st = store.lock().await;
    let (mask, anon, _) = st.resolve_access(ws_org, ws_acct);
    if (mask & store::PERM_VIEW_TELEMETRY) == 0 {
        return Err((403, r#"{"error":"forbidden"}"#));
    }
    Ok(anon)
}

async fn collect_ws_snapshot(
    store: &Arc<Mutex<Store>>,
    ws_org: &str,
    host_filter: &str,
    ws_anon: bool,
) -> Vec<String> {
    let st = store.lock().await;
    let mut snapshot: Vec<String> = st
        .events
        .iter()
        .rev()
        .filter(|ev| {
            (ws_org.is_empty() || st.host_belongs_to_org(&ev.hostname, ws_org))
                && (host_filter.is_empty() || ev.hostname == host_filter)
        })
        .take(25)
        .map(|ev| {
            if ws_anon && !ws_org.is_empty() {
                format_ws_event(&st.redact_siem_event(ws_org, ev))
            } else {
                format_ws_event(ev)
            }
        })
        .collect();
    snapshot.reverse();
    snapshot
}

async fn filter_and_redact_live_msg(
    msg: String,
    store: &Arc<Mutex<Store>>,
    ws_org: &str,
    host_filter: &str,
    ws_anon: bool,
) -> Option<String> {
    let parsed = serde_json::from_str::<serde_json::Value>(&msg).ok();
    let ev_host = parsed
        .as_ref()
        .and_then(|v| v.get("hostname").and_then(|h| h.as_str()))
        .unwrap_or("")
        .to_string();
    if !host_filter.is_empty() && ev_host != host_filter {
        return None;
    }
    if ws_org.is_empty() {
        return Some(msg);
    }
    let st = store.lock().await;
    if !st.host_belongs_to_org(&ev_host, ws_org) {
        return None;
    }
    if !ws_anon {
        return Some(msg);
    }
    let mut val = parsed?;
    if let Some(obj) = val.as_object_mut() {
        let pseudo = st.pseudonym(ws_org, "node", &ev_host);
        obj.insert("hostname".into(), serde_json::json!(pseudo));
        obj.insert("agent_id".into(), serde_json::json!("redacted"));
    }
    Some(val.to_string())
}

pub async fn serve_ws_stream<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    sec_ws_key: &str,
    query_str: &str,
    store: &Arc<Mutex<Store>>,
    ws_tx: &broadcast::Sender<String>,
) -> Result<()> {
    let host_filter = extract_query_param(query_str, "host");
    let ws_org = extract_query_param(query_str, "org_id");
    let ws_acct = extract_query_param(query_str, "account");

    let ws_anon = match resolve_ws_scope(store, &ws_org, &ws_acct).await {
        Ok(anon) => anon,
        Err((status, body)) => return write_http(writer, status, body).await,
    };

    let accept = derive_accept_key(sec_ws_key.as_bytes());
    let upgrade_resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    writer.write_all(upgrade_resp.as_bytes()).await?;
    writer.flush().await?;

    let mut ws_rx = ws_tx.subscribe();
    for msg in collect_ws_snapshot(store, &ws_org, &host_filter, ws_anon).await {
        if write_ws_text_frame(writer, msg.as_bytes()).await.is_err() {
            return Ok(());
        }
    }
    while let Ok(msg) = ws_rx.recv().await {
        let Some(out) =
            filter_and_redact_live_msg(msg, store, &ws_org, &host_filter, ws_anon).await
        else {
            continue;
        };
        if write_ws_text_frame(writer, out.as_bytes()).await.is_err() {
            break;
        }
    }
    Ok(())
}
