pub mod cases;
pub mod ews;
pub mod ingest;
pub mod inventory;
pub mod org;
pub mod siem;
pub mod standards;
pub mod zta;

use crate::store::Store;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};

pub struct RequestCtx<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query_str: &'a str,
    pub org_id: &'a str,
    pub account: &'a str,
    pub body: &'a [u8],
    pub store: &'a Arc<Mutex<Store>>,
    pub webhook_url: &'a Arc<Option<String>>,
    pub ml_scorer_url: &'a Arc<Option<String>>,
    pub federation_peers: &'a [String],
    pub ws_tx: &'a broadcast::Sender<String>,
}

pub struct AccessScope {
    pub scoped: bool,
    pub perm_mask: u32,
    pub anon_only: bool,
}

#[macro_export]
macro_rules! parse_json {
    ($body:expr, $ty:ty) => {
        match serde_json::from_slice::<$ty>($body) {
            Ok(val) => val,
            Err(e) => return (400, serde_json::json!({ "error": e.to_string() }).to_string()),
        }
    };
}

#[macro_export]
macro_rules! json_ok {
    ($val:expr) => {
        (
            200,
            serde_json::to_string(&$val).unwrap_or_else(|_| "[]".into()),
        )
    };
}

fn check_unscoped_read_guard(method: &str, path: &str, scoped: bool, has_orgs: bool) -> Option<(u16, String)> {
    if scoped || method != "GET" || !has_orgs {
        return None;
    }
    const DATA_PREFIXES: [&str; 8] = [
        "/api/v1/alerts",
        "/api/v1/incidents",
        "/api/v1/siem/",
        "/api/v1/zkproofs",
        "/api/v1/inventory/",
        "/api/v1/compliance",
        "/api/v1/cases/",
        "/api/v1/endpoints/",
    ];
    if DATA_PREFIXES.iter().any(|p| path.starts_with(p)) {
        return Some((
            403,
            r#"{"error":"organization context required: select an organization"}"#.to_string(),
        ));
    }
    None
}

pub async fn dispatch(ctx: &RequestCtx<'_>) -> (u16, String) {
    // Async network-I/O routes (release lock before outbound HTTP requests).
    if ctx.method == "POST" && ctx.path == "/api/v1/inventory/cve-sync" {
        return inventory::handle_cve_sync(ctx.store).await;
    }
    if ctx.method == "POST" && ctx.path == "/api/v1/federation/push" {
        return standards::handle_federation_push(ctx.store, ctx.federation_peers).await;
    }

    let mut st = ctx.store.lock().await;
    let scoped = !ctx.org_id.is_empty();
    let (perm_mask, anon_only, _) = if scoped {
        st.resolve_access(ctx.org_id, ctx.account)
    } else {
        (0xFF, false, "Legacy".to_string())
    };

    if let Some(err) = check_unscoped_read_guard(ctx.method, ctx.path, scoped, !st.state.orgs.is_empty()) {
        return err;
    }

    let scope = AccessScope {
        scoped,
        perm_mask,
        anon_only,
    };

    if let Some(resp) = ingest::handle(ctx, &scope, &mut st) {
        return resp;
    }
    if let Some(resp) = siem::handle(ctx, &scope, &mut st) {
        return resp;
    }
    if let Some(resp) = cases::handle(ctx, &scope, &mut st) {
        return resp;
    }
    if let Some(resp) = inventory::handle(ctx, &scope, &mut st) {
        return resp;
    }
    if let Some(resp) = org::handle(ctx, &scope, &mut st) {
        return resp;
    }
    if let Some(resp) = ews::handle(ctx, &scope, &mut st) {
        return resp;
    }
    if let Some(resp) = zta::handle(ctx, &scope, &mut st) {
        return resp;
    }
    if let Some(resp) = standards::handle(ctx, &scope, &mut st) {
        return resp;
    }

    (404, r#"{"error":"not found"}"#.to_string())
}
