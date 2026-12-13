use crate::routes::{AccessScope, RequestCtx};
use crate::scorer::{query_ml_sidecar, warning_from_report};
use crate::store::{self, Store};
use crate::ws::format_ws_event;
use crate::{json_ok, parse_json};
use thorium_core::{HostInventorySnapshot, SiemTelemetryEvent, ZkProofRecord};

pub fn handle(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &mut Store) -> Option<(u16, String)> {
    match (ctx.method, ctx.path) {
        ("GET", "/api/v1/health") => Some(health(st)),
        ("POST", "/api/v1/ingest/inventory") => Some(ingest_inventory(ctx.body, st)),
        ("POST", "/api/v1/ingest/telemetry") => Some(ingest_telemetry(ctx, st)),
        ("POST", "/api/v1/ingest/zkproof") => Some(ingest_zkproof(ctx.body, st)),
        ("GET", "/api/v1/zkproofs") => Some(list_zkproofs(ctx.org_id, scope, st)),
        _ => None,
    }
}

fn health(st: &Store) -> (u16, String) {
    let payload = serde_json::json!({
        "status": "ok",
        "endpoints": st.state.endpoints.len(),
        "alerts": st.state.alerts.len(),
        "events": st.events.len(),
        "rules": st.state.rules.len(),
    });
    (200, payload.to_string())
}

fn ingest_inventory(body: &[u8], st: &mut Store) -> (u16, String) {
    let mut snap = parse_json!(body, HostInventorySnapshot);
    if !st.is_host_allowed(&snap.hostname) {
        return (
            403,
            r#"{"error":"endpoint not enrolled: redeem a valid organization invite token first"}"#
                .to_string(),
        );
    }
    if snap.org_id.is_none() {
        snap.org_id = st.state.enrolled_hosts.get(&snap.hostname).cloned();
    }
    let _ = st.upsert_inventory(snap);
    (200, r#"{"ok":true}"#.to_string())
}

fn ingest_telemetry(ctx: &RequestCtx<'_>, st: &mut Store) -> (u16, String) {
    let ev = parse_json!(ctx.body, SiemTelemetryEvent);
    if !st.is_host_allowed(&ev.hostname) {
        return (
            403,
            r#"{"error":"endpoint not enrolled: redeem a valid organization invite token first"}"#
                .to_string(),
        );
    }
    let ws_payload = format_ws_event(&ev);
    let sidecar_ctx = ctx
        .ml_scorer_url
        .as_deref()
        .map(|url| (url.to_string(), ev.clone(), st.host_scoring_context(&ev)));
    match st.ingest_telemetry(ev) {
        Ok(alerts) => {
            let _ = ctx.ws_tx.send(ws_payload);
            if let Some((url, ev_clone, (parent, cap_mask, cves, ports))) = sidecar_ctx {
                let store_arc = ctx.store.clone();
                tokio::spawn(async move {
                    if let Some(report) =
                        query_ml_sidecar(&url, &ev_clone, parent.as_deref(), cap_mask, cves, ports)
                            .await
                    {
                        if let Some(warn) = warning_from_report(&ev_clone, report) {
                            let mut st = store_arc.lock().await;
                            st.record_pre_incident_warning(warn);
                            let _ = st.save_state();
                        }
                    }
                });
            }
            if !alerts.is_empty() {
                if let Some(url) = ctx.webhook_url.as_ref() {
                    if st.state.playbooks.iter().any(|p| p.id == "PB-02" && p.enabled) {
                        let url = url.clone();
                        let payload = serde_json::json!({ "alerts": alerts });
                        tokio::spawn(async move {
                            let _ = reqwest::Client::new().post(url).json(&payload).send().await;
                        });
                    }
                }
            }
            (
                200,
                serde_json::json!({ "ok": true, "alerts_generated": alerts.len() }).to_string(),
            )
        }
        Err(e) => (500, serde_json::json!({ "error": e.to_string() }).to_string()),
    }
}

fn ingest_zkproof(body: &[u8], st: &mut Store) -> (u16, String) {
    let proof = parse_json!(body, ZkProofRecord);
    let _ = st.record_zk_proof(proof);
    (200, r#"{"ok":true}"#.to_string())
}

fn list_zkproofs(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0 {
        return (403, r#"{"error":"forbidden by group policy"}"#.to_string());
    }
    let proofs: Vec<ZkProofRecord> = st
        .state
        .zk_proofs
        .iter()
        .filter(|z| !scope.scoped || st.host_belongs_to_org(&z.hostname, org_id))
        .map(|z| {
            let mut z = z.clone();
            if scope.scoped && scope.anon_only {
                z.hostname = st.pseudonym(org_id, "node", &z.hostname);
                z.prover_endpoint = "[redacted]".to_string();
            }
            z
        })
        .collect();
    json_ok!(proofs)
}
