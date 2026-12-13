use crate::util::{extract_query_param, path_param};
use crate::routes::{AccessScope, RequestCtx};
use crate::store::{self, Store};
use crate::{json_ok, parse_json};
use serde::Deserialize;
use std::collections::HashMap;
use thorium_core::telemetry::{AlertStatus, SiemTelemetryEvent, XdrAlertRecord};

#[derive(Deserialize)]
struct StatusUpdateReq {
    status: AlertStatus,
}

pub fn handle(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &mut Store) -> Option<(u16, String)> {
    match (ctx.method, ctx.path) {
        ("GET", "/api/v1/alerts") => Some(list_alerts(ctx.org_id, scope, st)),
        ("GET", "/api/v1/incidents") => Some(list_incidents(ctx.org_id, scope, st)),
        ("GET", "/api/v1/siem/events") => Some(list_siem_events(ctx, scope, st)),
        ("GET", "/api/v1/siem/histogram") => Some(siem_histogram(st)),
        ("POST", "/api/v1/siem/compact") => Some(compact_events(st)),
        ("GET", "/api/v1/detectors") => Some(json_ok!(st.state.rules)),
        ("GET", "/api/v1/playbooks") => Some(json_ok!(st.state.playbooks)),
        _ if ctx.method == "POST" && path_param(ctx.path, "/api/v1/alerts/", "/status").is_some() => {
            let id = path_param(ctx.path, "/api/v1/alerts/", "/status")?;
            Some(update_alert_status(id, ctx.body, scope, st))
        }
        _ if ctx.method == "POST"
            && path_param(ctx.path, "/api/v1/detectors/", "/toggle").is_some() =>
        {
            let id = path_param(ctx.path, "/api/v1/detectors/", "/toggle")?;
            let enabled = st.toggle_rule(id).unwrap_or(None);
            Some((
                200,
                serde_json::json!({ "ok": enabled.is_some(), "enabled": enabled }).to_string(),
            ))
        }
        _ if ctx.method == "POST"
            && path_param(ctx.path, "/api/v1/playbooks/", "/toggle").is_some() =>
        {
            let id = path_param(ctx.path, "/api/v1/playbooks/", "/toggle")?;
            let enabled = st.toggle_playbook(id).unwrap_or(None);
            Some((
                200,
                serde_json::json!({ "ok": enabled.is_some(), "enabled": enabled }).to_string(),
            ))
        }
        _ => None,
    }
}

fn list_alerts(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0 {
        return (403, r#"{"error":"forbidden by group policy"}"#.to_string());
    }
    let alerts: Vec<XdrAlertRecord> = st
        .state
        .alerts
        .iter()
        .filter(|a| !scope.scoped || st.host_belongs_to_org(&a.hostname, org_id))
        .map(|a| {
            if scope.scoped && scope.anon_only {
                st.redact_alert(org_id, a)
            } else {
                a.clone()
            }
        })
        .collect();
    json_ok!(alerts)
}

fn list_incidents(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0 {
        return (403, r#"{"error":"forbidden by group policy"}"#.to_string());
    }
    let mut by_host: HashMap<String, Vec<XdrAlertRecord>> = HashMap::new();
    for a in &st.state.alerts {
        if scope.scoped && !st.host_belongs_to_org(&a.hostname, org_id) {
            continue;
        }
        let item = if scope.scoped && scope.anon_only {
            st.redact_alert(org_id, a)
        } else {
            a.clone()
        };
        by_host.entry(item.hostname.clone()).or_default().push(item);
    }
    let out: Vec<serde_json::Value> = by_host
        .into_iter()
        .map(|(hostname, alerts)| {
            let open_count = alerts
                .iter()
                .filter(|a| a.status != AlertStatus::Resolved)
                .count();
            let alert_ids: Vec<&str> = alerts.iter().map(|a| a.id.as_str()).collect();
            serde_json::json!({
                "hostname": hostname,
                "total_alerts": alerts.len(),
                "open_alerts": open_count,
                "alert_ids": alert_ids,
            })
        })
        .collect();
    json_ok!(out)
}

fn list_siem_events(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0 {
        return (403, r#"{"error":"forbidden by group policy"}"#.to_string());
    }
    let q = extract_query_param(ctx.query_str, "q");
    let raw_events: Vec<&SiemTelemetryEvent> = if q.is_empty() {
        st.events.iter().collect()
    } else {
        st.query_siem_events(&q)
    };
    let filtered: Vec<SiemTelemetryEvent> = raw_events
        .into_iter()
        .filter(|e| !scope.scoped || st.host_belongs_to_org(&e.hostname, ctx.org_id))
        .map(|e| {
            if scope.scoped && scope.anon_only {
                st.redact_siem_event(ctx.org_id, e)
            } else {
                e.clone()
            }
        })
        .collect();
    json_ok!(filtered)
}

fn siem_histogram(st: &Store) -> (u16, String) {
    let buckets: Vec<serde_json::Value> = st
        .siem_histogram()
        .into_iter()
        .map(|(ts, count)| serde_json::json!({ "ts": ts, "count": count }))
        .collect();
    json_ok!(buckets)
}

fn compact_events(st: &mut Store) -> (u16, String) {
    let removed = st.compact_events(30 * 86_400).unwrap_or(0);
    (
        200,
        serde_json::json!({ "ok": true, "removed": removed }).to_string(),
    )
}

fn update_alert_status(
    id: &str,
    body: &[u8],
    scope: &AccessScope,
    st: &mut Store,
) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_TRIAGE_CASES) == 0 {
        return (
            403,
            r#"{"error":"triage not permitted by group policy"}"#.to_string(),
        );
    }
    let req = parse_json!(body, StatusUpdateReq);
    let updated = st.set_alert_status(id, req.status).unwrap_or(false);
    (200, serde_json::json!({ "ok": updated }).to_string())
}
