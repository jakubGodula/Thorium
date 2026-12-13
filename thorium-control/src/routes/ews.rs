use crate::routes::{AccessScope, RequestCtx};
use crate::store::{self, Store};
use crate::util::{path_param, unix_now};
use crate::{json_ok, parse_json};
use serde::Deserialize;
use thorium_core::{EwsResponseTier, PreIncidentWarning};

pub fn handle(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &mut Store) -> Option<(u16, String)> {
    match (ctx.method, ctx.path) {
        ("GET", "/api/v1/ews/advisories") => Some(list_advisories(scope, st)),
        ("GET", "/api/v1/ews/warnings") => Some(list_warnings(ctx.org_id, scope, st)),
        ("GET", "/api/v1/ews/blocklist") => Some(get_blocklist(st)),
        ("POST", "/api/v1/ews/policy") => Some(update_policy(ctx.body, scope, st)),
        _ if ctx.method == "GET"
            && path_param(ctx.path, "/api/v1/ews/advisories/", "/stix").is_some() =>
        {
            let id = path_param(ctx.path, "/api/v1/ews/advisories/", "/stix")?;
            Some(export_stix(id, st))
        }
        _ if ctx.method == "POST"
            && path_param(ctx.path, "/api/v1/ews/advisories/", "/broadcast").is_some() =>
        {
            let id = path_param(ctx.path, "/api/v1/ews/advisories/", "/broadcast")?;
            Some(broadcast_advisory(id, scope, st))
        }
        _ => None,
    }
}

fn list_advisories(scope: &AccessScope, st: &Store) -> (u16, String) {
    let mut advisories = st.state.ews_advisories.clone();
    if scope.anon_only {
        for a in &mut advisories {
            a.immunized_hosts.clear();
        }
    }
    let active_hashes = st.get_ews_active_hashes();
    (
        200,
        serde_json::json!({
            "advisories": advisories,
            "response_tier": st.state.ews_response_tier,
            "active_hash_count": active_hashes.len(),
        })
        .to_string(),
    )
}

fn list_warnings(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0 {
        return (403, r#"{"error":"forbidden by group policy"}"#.to_string());
    }
    let warnings: Vec<PreIncidentWarning> = st
        .state
        .pre_incident_warnings
        .iter()
        .filter(|w| !scope.scoped || st.host_belongs_to_org(&w.hostname, org_id))
        .map(|w| {
            if scope.scoped && scope.anon_only {
                st.redact_warning(org_id, w)
            } else {
                w.clone()
            }
        })
        .collect();
    json_ok!(warnings)
}

fn get_blocklist(st: &Store) -> (u16, String) {
    let hashes = st.get_ews_active_hashes();
    (
        200,
        serde_json::json!({
            "hashes": hashes,
            "advisory_count": st.state.ews_advisories.len(),
            "updated_unix": unix_now(),
        })
        .to_string(),
    )
}

fn update_policy(body: &[u8], scope: &AccessScope, st: &mut Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_MANAGE_DETECTION) == 0 {
        return (
            403,
            r#"{"error":"MANAGE_DETECTION permission required"}"#.to_string(),
        );
    }
    #[derive(Deserialize)]
    struct EwsPolicyReq {
        response_tier: EwsResponseTier,
    }
    let req = parse_json!(body, EwsPolicyReq);
    st.state.ews_response_tier = req.response_tier;
    let _ = st.save_state();
    (
        200,
        serde_json::json!({ "ok": true, "response_tier": st.state.ews_response_tier }).to_string(),
    )
}

fn export_stix(id: &str, st: &Store) -> (u16, String) {
    match st.state.ews_advisories.iter().find(|a| a.id == id) {
        Some(adv) => (200, adv.to_stix_bundle_json()),
        None => (404, r#"{"error":"advisory not found"}"#.to_string()),
    }
}

fn broadcast_advisory(id: &str, scope: &AccessScope, st: &mut Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_LIVE_RESPONSE) == 0 {
        return (
            403,
            r#"{"error":"LIVE_RESPONSE permission required"}"#.to_string(),
        );
    }
    match st.broadcast_ews_immunization(id) {
        Ok(hosts) => (
            200,
            serde_json::json!({
                "ok": true,
                "advisory_id": id,
                "immunized_hosts": hosts,
                "count": hosts.len(),
            })
            .to_string(),
        ),
        Err(e) => (500, serde_json::json!({ "error": e.to_string() }).to_string()),
    }
}
