use crate::util::{extract_query_param, path_param, unix_now};
use crate::routes::{AccessScope, RequestCtx};
use crate::store::{self, Store};
use crate::{json_ok, parse_json};
use serde::Deserialize;
use std::collections::HashSet;

pub fn handle(ctx: &RequestCtx<'_>, scope: &AccessScope, st: &mut Store) -> Option<(u16, String)> {
    match (ctx.method, ctx.path) {
        ("GET", "/api/v1/orgs/invites") => Some(list_invites(ctx.org_id, scope, st)),
        ("POST", "/api/v1/orgs/invites") => Some(create_invite(ctx, st)),
        ("POST", "/api/v1/orgs/invites/bulk") => Some(create_bulk_invites(ctx, st)),
        ("POST", "/api/v1/orgs/invites/redeem") => Some(redeem_invite(ctx.body, st)),
        ("POST", "/api/v1/orgs/invites/bonded") => Some(mark_invite_bonded(ctx.body, st)),
        ("POST", "/api/v1/auth/challenge") => Some(auth_challenge(ctx.body, st)),
        ("POST", "/api/v1/auth/verify") => Some(auth_verify(ctx.body, st)),
        ("POST", "/api/v1/orgs/register") => Some(register_org(ctx.body, st)),
        ("GET", "/api/v1/orgs/mine") => Some(list_my_orgs(ctx.query_str, st)),
        ("GET", "/api/v1/orgs/member-invites") => Some(list_member_invites(ctx.org_id, st)),
        ("POST", "/api/v1/orgs/member-invites") => Some(create_member_invite(ctx, st)),
        ("POST", "/api/v1/orgs/member-invites/redeem") => Some(redeem_member_invite(ctx.body, st)),
        _ => handle_org_scoped(ctx, st),
    }
}

fn handle_org_scoped(ctx: &RequestCtx<'_>, st: &mut Store) -> Option<(u16, String)> {
    if ctx.method == "GET" {
        if let Some(oid) = path_param(ctx.path, "/api/v1/orgs/", "/iam") {
            return Some(get_org_iam(oid, ctx.account, st));
        }
        if let Some(oid) = path_param(ctx.path, "/api/v1/orgs/", "/audit") {
            return Some(get_org_audit(oid, ctx.account, st));
        }
    }
    if ctx.method == "POST" {
        if let Some(oid) = path_param(ctx.path, "/api/v1/orgs/", "/groups") {
            return Some(upsert_group(oid, ctx.account, ctx.body, st));
        }
        if let Some(oid) = path_param(ctx.path, "/api/v1/orgs/", "/members") {
            return Some(assign_member(oid, ctx.account, ctx.body, st));
        }
        if let Some(oid) = path_param(ctx.path, "/api/v1/orgs/", "/admins") {
            return Some(update_admin(oid, ctx.account, ctx.body, st));
        }
    }
    None
}

fn list_invites(org_id: &str, scope: &AccessScope, st: &Store) -> (u16, String) {
    if scope.scoped && (scope.perm_mask & store::PERM_MANAGE_FLEET) == 0 {
        return (
            403,
            r#"{"error":"MANAGE_FLEET permission required"}"#.to_string(),
        );
    }
    let list: Vec<&store::OrgInviteToken> = st
        .state
        .org_invites
        .iter()
        .filter(|i| !scope.scoped || i.org_id == org_id)
        .collect();
    json_ok!(list)
}

fn create_invite(ctx: &RequestCtx<'_>, st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct CreateInviteReq {
        token: Option<String>,
        invite_hash_hex: Option<String>,
        org_id: String,
        org_name: String,
        owner_address: String,
        package_id: String,
        ttl_hours: Option<u64>,
    }
    let req = parse_json!(ctx.body, CreateInviteReq);
    if !st.state.orgs.is_empty()
        && (st.resolve_access(&req.org_id, ctx.account).0 & store::PERM_MANAGE_FLEET) == 0
    {
        return (
            403,
            r#"{"error":"MANAGE_FLEET permission required"}"#.to_string(),
        );
    }
    let now = unix_now();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let token = req
        .token
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| format!("thor_inv_{now:x}{nanos:08x}"));
    let inv = store::OrgInviteToken {
        token,
        invite_hash_hex: req.invite_hash_hex.unwrap_or_default(),
        org_id: req.org_id,
        org_name: req.org_name,
        owner_address: req.owner_address,
        package_id: req.package_id,
        created_unix: now,
        expires_unix: now + req.ttl_hours.unwrap_or(24) * 3600,
        redeemed_by_host: None,
        redeemed_sui_address: None,
        bonded_on_chain: false,
    };
    st.state.org_invites.insert(0, inv.clone());
    let _ = st.save_state();
    json_ok!(inv)
}

fn create_bulk_invites(ctx: &RequestCtx<'_>, st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct BulkInviteItem {
        token: String,
        invite_hash_hex: String,
    }
    #[derive(Deserialize)]
    struct CreateBulkInvitesReq {
        items: Vec<BulkInviteItem>,
        org_id: String,
        org_name: String,
        owner_address: String,
        package_id: String,
        ttl_hours: Option<u64>,
    }
    let req = parse_json!(ctx.body, CreateBulkInvitesReq);
    if !st.state.orgs.is_empty()
        && (st.resolve_access(&req.org_id, ctx.account).0 & store::PERM_MANAGE_FLEET) == 0
    {
        return (
            403,
            r#"{"error":"MANAGE_FLEET permission required"}"#.to_string(),
        );
    }
    if req.items.is_empty() || req.items.len() > 500 {
        return (
            400,
            r#"{"error":"batch size must be between 1 and 500"}"#.to_string(),
        );
    }
    let mut seen = HashSet::new();
    for item in &req.items {
        let dup = item.token.trim().is_empty()
            || !seen.insert(item.token.clone())
            || st
                .state
                .org_invites
                .iter()
                .any(|existing| existing.token == item.token);
        if dup {
            return (
                409,
                r#"{"error":"duplicate or invalid invite code in batch"}"#.to_string(),
            );
        }
    }
    let now = unix_now();
    let expires = now + req.ttl_hours.unwrap_or(24) * 3600;
    let mut created = Vec::with_capacity(req.items.len());
    for item in req.items {
        created.push(store::OrgInviteToken {
            token: item.token,
            invite_hash_hex: item.invite_hash_hex,
            org_id: req.org_id.clone(),
            org_name: req.org_name.clone(),
            owner_address: req.owner_address.clone(),
            package_id: req.package_id.clone(),
            created_unix: now,
            expires_unix: expires,
            redeemed_by_host: None,
            redeemed_sui_address: None,
            bonded_on_chain: false,
        });
    }
    for inv in created.iter().rev() {
        st.state.org_invites.insert(0, inv.clone());
    }
    let _ = st.save_state();
    json_ok!(created)
}

fn redeem_invite(body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct RedeemReq {
        token: String,
        hostname: String,
        sui_address: String,
    }
    let req = parse_json!(body, RedeemReq);
    let now = unix_now();
    let Some(inv) = st.state.org_invites.iter_mut().find(|i| i.token == req.token) else {
        return (404, r#"{"error":"invite token not found"}"#.to_string());
    };
    if inv.expires_unix < now {
        return (400, r#"{"error":"invite token expired"}"#.to_string());
    }
    if let Some(ref existing_host) = inv.redeemed_by_host {
        if existing_host != &req.hostname {
            return (
                409,
                r#"{"error":"invite token already redeemed by another endpoint"}"#.to_string(),
            );
        }
    }
    inv.redeemed_by_host = Some(req.hostname.clone());
    inv.redeemed_sui_address = Some(req.sui_address.clone());
    let org_id = inv.org_id.clone();
    let out = inv.clone();
    st.state
        .enrolled_hosts
        .insert(req.hostname.clone(), org_id.clone());
    st.record_audit(
        &org_id,
        &req.sui_address,
        "device.enroll",
        &req.hostname,
        "Redeemed single-use device invite token",
    );
    let _ = st.save_state();
    json_ok!(out)
}

fn mark_invite_bonded(body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct BondedReq {
        token: String,
    }
    let req = parse_json!(body, BondedReq);
    let Some(inv) = st.state.org_invites.iter_mut().find(|i| i.token == req.token) else {
        return (404, r#"{"error":"invite token not found"}"#.to_string());
    };
    inv.bonded_on_chain = true;
    let _ = st.save_state();
    (200, r#"{"ok":true}"#.to_string())
}

fn auth_challenge(body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct ChallengeReq {
        account: String,
    }
    let req = parse_json!(body, ChallengeReq);
    if req.account.trim().is_empty() {
        return (400, r#"{"error":"account required"}"#.to_string());
    }
    let now = unix_now();
    let mut h = <sha2::Sha256 as sha2::Digest>::new();
    sha2::Digest::update(&mut h, req.account.as_bytes());
    sha2::Digest::update(&mut h, now.to_le_bytes());
    sha2::Digest::update(&mut h, std::process::id().to_le_bytes());
    let nonce = hex::encode(&sha2::Digest::finalize(h)[..16]);
    let expires = now + 300;
    st.state
        .auth_challenges
        .insert(req.account.to_lowercase(), (nonce.clone(), expires));
    let message = format!(
        "Thorium SOC Authentication\nAccount: {}\nNonce: {}\nExpires: {}",
        req.account, nonce, expires
    );
    (
        200,
        serde_json::json!({ "nonce": nonce, "message": message, "expires_unix": expires })
            .to_string(),
    )
}

fn auth_verify(body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct VerifyReq {
        account: String,
        nonce: String,
        signature: String,
    }
    let req = parse_json!(body, VerifyReq);
    let now = unix_now();
    let key = req.account.to_lowercase();
    let valid = st
        .state
        .auth_challenges
        .get(&key)
        .map(|(n, exp)| n == &req.nonce && *exp >= now && !req.signature.trim().is_empty())
        .unwrap_or(false);
    if !valid {
        return (401, r#"{"error":"invalid or expired challenge"}"#.to_string());
    }
    st.state.auth_challenges.remove(&key);
    let mut h = <sha2::Sha256 as sha2::Digest>::new();
    sha2::Digest::update(&mut h, key.as_bytes());
    sha2::Digest::update(&mut h, req.nonce.as_bytes());
    sha2::Digest::update(&mut h, req.signature.as_bytes());
    let token = hex::encode(sha2::Digest::finalize(h));
    let expires = now + 24 * 3600;
    st.state
        .auth_sessions
        .insert(token.clone(), (req.account.clone(), expires));
    (
        200,
        serde_json::json!({
            "session_token": token,
            "account": req.account,
            "expires_unix": expires
        })
        .to_string(),
    )
}

fn register_org(body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct RegisterOrgReq {
        org_id: String,
        name: String,
        owner: String,
    }
    let req = parse_json!(body, RegisterOrgReq);
    if req.org_id.is_empty() || req.owner.is_empty() {
        return (400, r#"{"error":"org_id and owner required"}"#.to_string());
    }
    if let Some(existing) = st.state.orgs.get(&req.org_id) {
        return json_ok!(existing);
    }
    let now = unix_now();
    let mut h = <sha2::Sha256 as sha2::Digest>::new();
    sha2::Digest::update(&mut h, req.org_id.as_bytes());
    sha2::Digest::update(&mut h, now.to_le_bytes());
    sha2::Digest::update(&mut h, std::process::id().to_le_bytes());
    let salt_hex = hex::encode(sha2::Digest::finalize(h));
    let rec = store::OrgRecord {
        org_id: req.org_id.clone(),
        name: req.name,
        owner: req.owner,
        admins: Vec::new(),
        groups: store::default_org_groups(),
        members: Vec::new(),
        salt_hex,
        created_unix: now,
    };
    st.state.orgs.insert(req.org_id.clone(), rec.clone());
    st.record_audit(
        &req.org_id,
        &rec.owner,
        "org.create",
        &rec.name,
        "Organization registered with 4 default group policies",
    );
    let _ = st.save_state();
    json_ok!(rec)
}

fn list_my_orgs(query_str: &str, st: &Store) -> (u16, String) {
    let acct = extract_query_param(query_str, "account");
    let out: Vec<serde_json::Value> = st
        .state
        .orgs
        .values()
        .filter_map(|o| {
            let (mask, anon, role) = st.resolve_access(&o.org_id, &acct);
            if mask == 0 {
                return None;
            }
            let devices = st
                .state
                .enrolled_hosts
                .values()
                .filter(|id| **id == o.org_id)
                .count();
            Some(serde_json::json!({
                "org_id": o.org_id,
                "name": o.name,
                "role": role,
                "permissions_bitmask": mask,
                "anonymized_only": anon,
                "device_count": devices,
            }))
        })
        .collect();
    json_ok!(out)
}

fn list_member_invites(org_id: &str, st: &Store) -> (u16, String) {
    let list: Vec<&store::OrgMemberInvite> = st
        .state
        .member_invites
        .iter()
        .filter(|i| org_id.is_empty() || i.org_id == org_id)
        .collect();
    json_ok!(list)
}

fn create_member_invite(ctx: &RequestCtx<'_>, st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct CreateMemberInviteReq {
        token: String,
        invite_hash_hex: String,
        org_id: String,
        group_id: u64,
        ttl_hours: Option<u64>,
    }
    let req = parse_json!(ctx.body, CreateMemberInviteReq);
    let (mask, _, _) = st.resolve_access(&req.org_id, ctx.account);
    if (mask & store::PERM_MANAGE_USERS) == 0 {
        return (
            403,
            r#"{"error":"MANAGE_USERS permission required"}"#.to_string(),
        );
    }
    let Some(org) = st.state.orgs.get(&req.org_id) else {
        return (404, r#"{"error":"organization not registered"}"#.to_string());
    };
    let Some(gp) = org.groups.iter().find(|g| g.group_id == req.group_id) else {
        return (404, r#"{"error":"group not found"}"#.to_string());
    };
    let now = unix_now();
    let inv = store::OrgMemberInvite {
        token: req.token,
        invite_hash_hex: req.invite_hash_hex,
        org_id: req.org_id.clone(),
        org_name: org.name.clone(),
        group_id: gp.group_id,
        group_name: gp.name.clone(),
        anonymized_only: gp.anonymized_only,
        created_unix: now,
        expires_unix: now + req.ttl_hours.unwrap_or(72) * 3600,
        redeemed_by: None,
    };
    st.state.member_invites.insert(0, inv.clone());
    let _ = st.save_state();
    json_ok!(inv)
}

fn redeem_member_invite(body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct RedeemMemberReq {
        token: String,
        account: String,
    }
    let req = parse_json!(body, RedeemMemberReq);
    let now = unix_now();
    let Some(idx) = st
        .state
        .member_invites
        .iter()
        .position(|i| i.token == req.token && i.redeemed_by.is_none())
    else {
        return (
            404,
            r#"{"error":"invite not found or already redeemed"}"#.to_string(),
        );
    };
    if st.state.member_invites[idx].expires_unix < now {
        return (400, r#"{"error":"invite expired"}"#.to_string());
    }
    let (oid, gid) = {
        let inv = &mut st.state.member_invites[idx];
        inv.redeemed_by = Some(req.account.clone());
        (inv.org_id.clone(), inv.group_id)
    };
    if let Some(org) = st.state.orgs.get_mut(&oid) {
        if let Some(m) = org
            .members
            .iter_mut()
            .find(|m| m.account.eq_ignore_ascii_case(&req.account))
        {
            m.group_id = gid;
        } else {
            org.members.push(store::OrgMember {
                account: req.account.clone(),
                alias: String::new(),
                group_id: gid,
                added_by: org.owner.clone(),
                joined_unix: now,
            });
        }
    }
    let _ = st.save_state();
    let out = st.state.member_invites[idx].clone();
    json_ok!(out)
}

fn get_org_iam(oid: &str, account: &str, st: &Store) -> (u16, String) {
    let (mask, _, role) = st.resolve_access(oid, account);
    if mask == 0 {
        return (
            403,
            r#"{"error":"not a member of this organization"}"#.to_string(),
        );
    }
    match st.state.orgs.get(oid) {
        Some(o) => (
            200,
            serde_json::json!({
                "org": o,
                "viewer_role": role,
                "viewer_permissions": mask,
            })
            .to_string(),
        ),
        None => (404, r#"{"error":"organization not registered"}"#.to_string()),
    }
}

fn upsert_group(oid: &str, account: &str, body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct UpsertGroupReq {
        group_id: u64,
        name: String,
        anonymized_only: bool,
        permissions_bitmask: u32,
    }
    let req = parse_json!(body, UpsertGroupReq);
    let (mask, _, _) = st.resolve_access(oid, account);
    if (mask & store::PERM_MANAGE_USERS) == 0 {
        return (
            403,
            r#"{"error":"MANAGE_USERS permission required"}"#.to_string(),
        );
    }
    let forbidden = store::PERM_LIVE_RESPONSE
        | store::PERM_MANAGE_DETECTION
        | store::PERM_MANAGE_FLEET
        | store::PERM_MANAGE_USERS
        | store::PERM_MANAGE_ADMINS;
    if req.anonymized_only && (req.permissions_bitmask & forbidden) != 0 {
        return (
            400,
            r#"{"error":"anonymized groups cannot hold live-response, fleet, or IAM permissions"}"#
                .to_string(),
        );
    }
    let Some(org) = st.state.orgs.get_mut(oid) else {
        return (404, r#"{"error":"organization not registered"}"#.to_string());
    };
    if req.group_id == 0 {
        let next = org.groups.iter().map(|g| g.group_id).max().unwrap_or(0) + 1;
        org.groups.push(store::OrgGroupPolicy {
            group_id: next,
            name: req.name,
            anonymized_only: req.anonymized_only,
            permissions_bitmask: req.permissions_bitmask,
            is_system: false,
        });
    } else if let Some(g) = org.groups.iter_mut().find(|g| g.group_id == req.group_id) {
        g.name = req.name;
        g.anonymized_only = req.anonymized_only;
        g.permissions_bitmask = req.permissions_bitmask;
    } else {
        return (404, r#"{"error":"group not found"}"#.to_string());
    }
    let _ = st.save_state();
    (200, r#"{"ok":true}"#.to_string())
}

fn assign_member(oid: &str, account: &str, body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct AssignMemberReq {
        account: String,
        alias: Option<String>,
        group_id: u64,
        remove: Option<bool>,
    }
    let req = parse_json!(body, AssignMemberReq);
    let (mask, _, _) = st.resolve_access(oid, account);
    if (mask & store::PERM_MANAGE_USERS) == 0 {
        return (
            403,
            r#"{"error":"MANAGE_USERS permission required"}"#.to_string(),
        );
    }
    let now = unix_now();
    let Some(org) = st.state.orgs.get_mut(oid) else {
        return (404, r#"{"error":"organization not registered"}"#.to_string());
    };
    if req.remove.unwrap_or(false) {
        org.members
            .retain(|m| !m.account.eq_ignore_ascii_case(&req.account));
    } else if !org.groups.iter().any(|g| g.group_id == req.group_id) {
        return (404, r#"{"error":"group not found"}"#.to_string());
    } else if let Some(m) = org
        .members
        .iter_mut()
        .find(|m| m.account.eq_ignore_ascii_case(&req.account))
    {
        m.group_id = req.group_id;
        if let Some(a) = req.alias {
            m.alias = a;
        }
    } else {
        org.members.push(store::OrgMember {
            account: req.account,
            alias: req.alias.unwrap_or_default(),
            group_id: req.group_id,
            added_by: account.to_string(),
            joined_unix: now,
        });
    }
    let _ = st.save_state();
    (200, r#"{"ok":true}"#.to_string())
}

fn update_admin(oid: &str, account: &str, body: &[u8], st: &mut Store) -> (u16, String) {
    #[derive(Deserialize)]
    struct AdminReq {
        account: String,
        add: bool,
    }
    let req = parse_json!(body, AdminReq);
    let (mask, _, _) = st.resolve_access(oid, account);
    if (mask & store::PERM_MANAGE_ADMINS) == 0 {
        return (403, r#"{"error":"owner-only action"}"#.to_string());
    }
    let Some(org) = st.state.orgs.get_mut(oid) else {
        return (404, r#"{"error":"organization not registered"}"#.to_string());
    };
    org.admins
        .retain(|a| !a.eq_ignore_ascii_case(&req.account));
    if req.add {
        org.admins.push(req.account.clone());
    }
    let act = if req.add { "admin.add" } else { "admin.revoke" };
    st.record_audit(
        oid,
        account,
        act,
        &req.account,
        "Updated organization admin delegation",
    );
    let _ = st.save_state();
    (200, r#"{"ok":true}"#.to_string())
}

fn get_org_audit(oid: &str, account: &str, st: &Store) -> (u16, String) {
    let (mask, _, _) = st.resolve_access(oid, account);
    if (mask & (store::PERM_MANAGE_USERS | store::PERM_MANAGE_ADMINS)) == 0 {
        return (
            403,
            r#"{"error":"admin or IAM permission required"}"#.to_string(),
        );
    }
    let entries: Vec<&store::AuditEntry> = st
        .state
        .audit_log
        .iter()
        .filter(|e| e.org_id == oid)
        .take(100)
        .collect();
    json_ok!(entries)
}
