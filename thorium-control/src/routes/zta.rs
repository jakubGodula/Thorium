use crate::routes::{AccessScope, RequestCtx};
use crate::store::{self, Store};
use crate::{json_ok, parse_json};
use serde::Deserialize;
use thorium_core::{HostTrustScore, TwinSimulationRequest};

pub fn handle(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &mut Store) -> Option<(u16, String)> {
    match (ctx.method, ctx.path) {
        ("GET", "/api/v1/zta/trust") => Some(list_trust(ctx.org_id, scope, st)),
        ("POST", "/api/v1/zta/policy") => Some(update_zta_policy(ctx.body, scope, st)),
        ("POST", "/api/v1/twin/simulate") => Some(run_twin_simulation(ctx.org_id, ctx.body, scope, st)),
        _ => None,
    }
}

fn list_trust(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0 {
        return (403, r#"{"error":"forbidden by group policy"}"#.to_string());
    }
    let hosts: Vec<HostTrustScore> = st
        .compute_all_trust_scores()
        .into_iter()
        .filter(|h| !scope.scoped || st.host_belongs_to_org(&h.hostname, org_id))
        .map(|mut h| {
            if scope.scoped && scope.anon_only {
                h.hostname = st.pseudonym(org_id, "node", &h.hostname);
            }
            h
        })
        .collect();
    (
        200,
        serde_json::json!({
            "threshold": st.state.zta_trust_threshold,
            "auto_enforce": st.state.zta_auto_enforce,
            "hosts": hosts,
        })
        .to_string(),
    )
}

fn update_zta_policy(body: &[u8], scope: &AccessScope, st: &mut Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_MANAGE_DETECTION) == 0 {
        return (
            403,
            r#"{"error":"MANAGE_DETECTION permission required"}"#.to_string(),
        );
    }
    #[derive(Deserialize)]
    struct ZtaPolicyReq {
        threshold: Option<u8>,
        auto_enforce: Option<bool>,
    }
    let req = parse_json!(body, ZtaPolicyReq);
    if let Some(t) = req.threshold {
        st.state.zta_trust_threshold = t.clamp(10, 95);
    }
    if let Some(auto) = req.auto_enforce {
        st.state.zta_auto_enforce = auto;
    }
    let _ = st.save_state();
    (
        200,
        serde_json::json!({
            "ok": true,
            "threshold": st.state.zta_trust_threshold,
            "auto_enforce": st.state.zta_auto_enforce,
        })
        .to_string(),
    )
}

fn run_twin_simulation(org_id: &str, body: &[u8], scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0 {
        return (403, r#"{"error":"forbidden by group policy"}"#.to_string());
    }
    let req = parse_json!(body, TwinSimulationRequest);
    let mut res = st.simulate_digital_twin(&req);
    if scope.scoped && scope.anon_only {
        for imp in &mut res.impacts {
            imp.hostname = st.pseudonym(org_id, "node", &imp.hostname);
        }
    }
    json_ok!(res)
}
