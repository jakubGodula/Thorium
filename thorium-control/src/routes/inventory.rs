use crate::util::path_param;
use crate::routes::{AccessScope, RequestCtx};
use crate::store::{self, Store};
use crate::{json_ok, parse_json};
use std::collections::HashMap;
use std::sync::Arc;
use thorium_core::telemetry::{HostInventorySnapshot, LiveResponseAck, LiveResponseCommand};
use tokio::sync::Mutex;

pub fn handle(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &mut Store) -> Option<(u16, String)> {
    match (ctx.method, ctx.path) {
        ("GET", "/api/v1/inventory/endpoints") => Some(list_endpoints(ctx.org_id, scope, st)),
        ("GET", "/api/v1/inventory/software") => Some(list_software(ctx.org_id, scope, st)),
        ("GET", "/api/v1/compliance") => Some(list_compliance(ctx.org_id, scope, st)),
        _ if ctx.method == "POST"
            && path_param(ctx.path, "/api/v1/endpoints/", "/command").is_some() =>
        {
            let host = path_param(ctx.path, "/api/v1/endpoints/", "/command")?;
            Some(queue_endpoint_command(host, ctx, scope, st))
        }
        _ if ctx.method == "GET"
            && path_param(ctx.path, "/api/v1/endpoints/", "/acks").is_some() =>
        {
            let host = path_param(ctx.path, "/api/v1/endpoints/", "/acks")?;
            let acks: Vec<&LiveResponseAck> = st
                .state
                .command_acks
                .iter()
                .filter(|a| a.hostname == host)
                .take(30)
                .collect();
            Some(json_ok!(acks))
        }
        _ if ctx.method == "GET"
            && path_param(ctx.path, "/api/v1/agent/", "/commands").is_some() =>
        {
            let host = path_param(ctx.path, "/api/v1/agent/", "/commands")?;
            let cmds = st.drain_commands(host).unwrap_or_default();
            Some(json_ok!(cmds))
        }
        _ if ctx.method == "POST"
            && path_param(ctx.path, "/api/v1/agent/", "/ack").is_some() =>
        {
            Some(record_agent_ack(ctx.body, st))
        }
        _ => None,
    }
}

fn record_agent_ack(body: &[u8], st: &mut Store) -> (u16, String) {
    let ack = parse_json!(body, LiveResponseAck);
    let _ = st.record_ack(ack);
    (200, r#"{"ok":true}"#.to_string())
}

fn list_endpoints(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.anon_only || (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0) {
        return (
            403,
            r#"{"error":"inventory hidden by group policy"}"#.to_string(),
        );
    }
    let list: Vec<&HostInventorySnapshot> = st
        .state
        .endpoints
        .values()
        .filter(|e| !scope.scoped || st.host_belongs_to_org(&e.hostname, org_id))
        .collect();
    json_ok!(list)
}

fn list_software(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.anon_only || (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0) {
        return (
            403,
            r#"{"error":"inventory hidden by group policy"}"#.to_string(),
        );
    }
    let mut map: HashMap<(String, String, String), usize> = HashMap::new();
    for ep in st.state.endpoints.values() {
        if scope.scoped && !st.host_belongs_to_org(&ep.hostname, org_id) {
            continue;
        }
        for pkg in &ep.packages {
            *map.entry((pkg.name.clone(), pkg.version.clone(), pkg.manager.clone()))
                .or_insert(0) += 1;
        }
    }
    let out: Vec<serde_json::Value> = map
        .into_iter()
        .map(|((name, version, manager), hosts)| {
            let cache_key = format!("{name}@{version}");
            let (cve_id, cve_severity) =
                if let Some((id, sev)) = st.state.cve_cache.get(&cache_key) {
                    (id.as_str(), sev.as_str())
                } else {
                    match_cve(&name, &version)
                };
            serde_json::json!({
                "name": name,
                "version": version,
                "manager": manager,
                "hosts": hosts,
                "cve_id": cve_id,
                "cve_severity": cve_severity
            })
        })
        .collect();
    json_ok!(out)
}

fn list_compliance(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.anon_only || (scope.perm_mask & store::PERM_VIEW_TELEMETRY) == 0) {
        return (
            403,
            r#"{"error":"compliance hidden by group policy"}"#.to_string(),
        );
    }
    let mut agg: HashMap<String, (String, usize, usize)> = HashMap::new();
    for ep in st.state.endpoints.values() {
        if scope.scoped && !st.host_belongs_to_org(&ep.hostname, org_id) {
            continue;
        }
        for chk in &ep.posture_checks {
            let entry = agg
                .entry(chk.name.clone())
                .or_insert_with(|| (chk.framework.clone(), 0, 0));
            entry.2 += 1;
            if chk.passed {
                entry.1 += 1;
            }
        }
    }
    let out: Vec<serde_json::Value> = agg
        .into_iter()
        .map(|(control, (framework, passing, total))| {
            serde_json::json!({
                "control": control,
                "framework": framework,
                "passing": passing,
                "total": total
            })
        })
        .collect();
    json_ok!(out)
}

fn queue_endpoint_command(
    host: &str,
    ctx: &RequestCtx<'_>,
    scope: &AccessScope,
    st: &mut Store,
) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_LIVE_RESPONSE) == 0 {
        return (
            403,
            r#"{"error":"live response not permitted by group policy"}"#.to_string(),
        );
    }
    if scope.scoped && !st.host_belongs_to_org(host, ctx.org_id) {
        return (
            403,
            r#"{"error":"endpoint not in organization"}"#.to_string(),
        );
    }
    let cmd = parse_json!(ctx.body, LiveResponseCommand);
    let _ = st.queue_command(host, cmd);
    (200, r#"{"ok":true,"queued":true}"#.to_string())
}

pub async fn handle_cve_sync(store: &Arc<Mutex<Store>>) -> (u16, String) {
    let (keys, queries) = {
        let st = store.lock().await;
        let mut queries = Vec::new();
        let mut keys = Vec::new();
        for ep in st.state.endpoints.values() {
            for pkg in ep.packages.iter().take(25) {
                let eco = match pkg.manager.as_str() {
                    "rpm" => "AlmaLinux",
                    "dpkg" => "Ubuntu",
                    "pacman" => "Arch Linux",
                    _ => continue,
                };
                keys.push(format!("{}@{}", pkg.name, pkg.version));
                queries.push(serde_json::json!({
                    "package": { "name": pkg.name, "ecosystem": eco },
                    "version": pkg.version
                }));
            }
        }
        (keys, queries)
    };

    if queries.is_empty() {
        return (200, r#"{"ok":true,"synced":0}"#.to_string());
    }

    let body_json = serde_json::json!({ "queries": queries });
    let mut synced = 0usize;
    let Ok(resp) = reqwest::Client::new()
        .post("https://api.osv.dev/v1/querybatch")
        .json(&body_json)
        .send()
        .await
    else {
        return (200, r#"{"ok":true,"synced":0}"#.to_string());
    };
    let Ok(val) = resp.json::<serde_json::Value>().await else {
        return (200, r#"{"ok":true,"synced":0}"#.to_string());
    };
    let Some(results) = val["results"].as_array() else {
        return (200, r#"{"ok":true,"synced":0}"#.to_string());
    };

    let mut st = store.lock().await;
    for (idx, res) in results.iter().enumerate() {
        let Some(first) = res["vulns"].as_array().and_then(|v| v.first()) else {
            continue;
        };
        if let (Some(key), Some(id)) = (keys.get(idx), first["id"].as_str()) {
            st.state
                .cve_cache
                .insert(key.clone(), (id.to_string(), "High".to_string()));
            synced += 1;
        }
    }
    let _ = st.save_state();
    (
        200,
        serde_json::json!({ "ok": true, "synced": synced }).to_string(),
    )
}

struct CveSignature {
    packages: &'static [&'static str],
    version_prefixes: &'static [&'static str],
    cve_id: &'static str,
    severity: &'static str,
}

const KNOWN_CVES: &[CveSignature] = &[
    CveSignature {
        packages: &["openssl", "openssl-libs"],
        version_prefixes: &["3.0.", "3.2.0", "3.2.1"],
        cve_id: "CVE-2024-5535",
        severity: "Medium",
    },
    CveSignature {
        packages: &["openssh", "openssh-server"],
        version_prefixes: &["8.", "9.0", "9.6", "9.7"],
        cve_id: "CVE-2024-6387",
        severity: "Critical",
    },
    CveSignature {
        packages: &["curl", "libcurl"],
        version_prefixes: &["8.5.", "7."],
        cve_id: "CVE-2024-7264",
        severity: "Low",
    },
    CveSignature {
        packages: &["sudo"],
        version_prefixes: &["1.9.14"],
        cve_id: "CVE-2023-42465",
        severity: "High",
    },
];

pub fn match_cve(name: &str, version: &str) -> (&'static str, &'static str) {
    let lower = name.to_lowercase();
    for sig in KNOWN_CVES {
        let pkg_match = sig.packages.iter().any(|p| *p == lower);
        let ver_match = sig.version_prefixes.iter().any(|v| version.starts_with(v));
        if pkg_match && ver_match {
            return (sig.cve_id, sig.severity);
        }
    }
    ("None", "Clean")
}

#[cfg(test)]
mod tests {
    use super::match_cve;

    #[test]
    fn match_cve_identifies_vulnerable_and_clean_packages() {
        assert_eq!(match_cve("openssl", "3.2.1-1.el10"), ("CVE-2024-5535", "Medium"));
        assert_eq!(match_cve("openssh-server", "9.6p1-1"), ("CVE-2024-6387", "Critical"));
        assert_eq!(match_cve("curl", "8.5.0-2ubuntu10"), ("CVE-2024-7264", "Low"));
        assert_eq!(match_cve("sudo", "1.9.14p2"), ("CVE-2023-42465", "High"));
        assert_eq!(match_cve("systemd", "256.4-1"), ("None", "Clean"));
    }
}
