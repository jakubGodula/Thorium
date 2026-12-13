use crate::federation::{ingest_federated_batch, push_to_peers, FederationBatch};
use crate::routes::{AccessScope, RequestCtx};
use crate::standards::{build_cyclonedx_sbom, build_nis2_early_warning, import_stix_bundle};
use crate::store::{self, Store};
use crate::util::{extract_query_param, path_param};
use crate::{json_ok, parse_json};
use std::sync::Arc;
use thorium_core::HostInventorySnapshot;
use tokio::sync::Mutex;

pub fn handle(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &mut Store) -> Option<(u16, String)> {
    match (ctx.method, ctx.path) {
        ("POST", "/api/v1/stix/import") => Some(stix_import(ctx.body, scope, st)),
        ("GET", "/api/v1/inventory/sbom") => Some(export_sbom(ctx, scope, st)),
        ("GET", "/api/v1/federation/peers") => Some(json_ok!(ctx.federation_peers)),
        ("POST", "/api/v1/federation/ingest") => Some(federation_ingest(ctx.body, st)),
        _ if ctx.method == "GET"
            && path_param(ctx.path, "/api/v1/ews/advisories/", "/nis2").is_some() =>
        {
            let id = path_param(ctx.path, "/api/v1/ews/advisories/", "/nis2")?;
            Some(export_nis2(id, st))
        }
        _ => None,
    }
}

fn stix_import(body: &[u8], scope: &AccessScope, st: &mut Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_MANAGE_DETECTION) == 0 {
        return (
            403,
            r#"{"error":"MANAGE_DETECTION permission required"}"#.to_string(),
        );
    }
    let bundle = parse_json!(body, serde_json::Value);
    match import_stix_bundle(st, &bundle) {
        Ok(ids) => (
            200,
            serde_json::json!({ "ok": true, "imported": ids.len(), "advisory_ids": ids })
                .to_string(),
        ),
        Err(msg) => (400, serde_json::json!({ "error": msg }).to_string()),
    }
}

fn export_sbom(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.anon_only || (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0) {
        return (
            403,
            r#"{"error":"inventory hidden by group policy"}"#.to_string(),
        );
    }
    let host_filter = extract_query_param(ctx.query_str, "host");
    let endpoints: Vec<&HostInventorySnapshot> = st
        .state
        .endpoints
        .values()
        .filter(|ep| {
            (!scope.scoped || st.host_belongs_to_org(&ep.hostname, ctx.org_id))
                && (host_filter.is_empty() || ep.hostname == host_filter)
        })
        .collect();
    let bom = build_cyclonedx_sbom(&endpoints, &st.state.cve_cache);
    (200, bom.to_string())
}

fn export_nis2(id: &str, st: &Store) -> (u16, String) {
    match st.state.ews_advisories.iter().find(|a| a.id == id) {
        Some(adv) => (200, build_nis2_early_warning(adv).to_string()),
        None => (404, r#"{"error":"advisory not found"}"#.to_string()),
    }
}

fn federation_ingest(body: &[u8], st: &mut Store) -> (u16, String) {
    let batch = parse_json!(body, FederationBatch);
    let accepted = ingest_federated_batch(st, batch);
    (
        200,
        serde_json::json!({ "ok": true, "accepted": accepted.len(), "advisory_ids": accepted })
            .to_string(),
    )
}

pub async fn handle_federation_push(
    store: &Arc<Mutex<Store>>,
    peers: &[String],
) -> (u16, String) {
    let advisories = {
        let st = store.lock().await;
        st.state.ews_advisories.clone()
    };
    let outcomes = push_to_peers(peers, "thorium-local-enclave", advisories).await;
    (
        200,
        serde_json::json!({ "ok": true, "peers": outcomes }).to_string(),
    )
}
