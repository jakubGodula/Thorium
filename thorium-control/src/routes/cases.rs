use crate::util::path_param;
use crate::routes::{AccessScope, RequestCtx};
use crate::store::{self, Store};
use crate::{json_ok, parse_json};
use serde::Deserialize;

#[derive(Deserialize)]
struct CaseNoteReq {
    actor: Option<String>,
    message: String,
}

pub fn handle(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &mut Store) -> Option<(u16, String)> {
    if ctx.method == "GET" {
        if let Some(id) = path_param(ctx.path, "/api/v1/cases/", "/trace") {
            return Some(json_ok!(st.get_case_trace(id)));
        }
        if let Some(id) = path_param(ctx.path, "/api/v1/cases/", "/lineage") {
            return Some(json_ok!(st.get_case_lineage(id)));
        }
    }
    if ctx.method == "POST" {
        if let Some(id) = path_param(ctx.path, "/api/v1/cases/", "/notes") {
            return Some(add_note(id, ctx.body, scope, st));
        }
    }
    None
}

fn add_note(id: &str, body: &[u8], scope: &AccessScope, st: &mut Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_ADD_NOTES) == 0 {
        return (
            403,
            r#"{"error":"notes not permitted by group policy"}"#.to_string(),
        );
    }
    let req = parse_json!(body, CaseNoteReq);
    let ok = st
        .add_case_note(
            id,
            req.actor.as_deref().unwrap_or("soc-analyst"),
            &req.message,
        )
        .unwrap_or(false);
    (200, serde_json::json!({ "ok": ok }).to_string())
}
