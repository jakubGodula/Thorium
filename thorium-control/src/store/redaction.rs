use super::Store;
use sha2::{Digest, Sha256};
use thorium_core::{PreIncidentWarning, SiemTelemetryEvent, XdrAlertRecord};

fn is_private_ip_str(s: &str) -> bool {
    s.starts_with("10.")
        || s.starts_with("192.168.")
        || s.starts_with("127.")
        || s == "0.0.0.0"
        || s == "localhost"
        || (s.starts_with("172.")
            && s.split('.')
                .nth(1)
                .and_then(|o| o.parse::<u8>().ok())
                .map(|o| (16..=31).contains(&o))
                .unwrap_or(false))
}

fn redact_basename(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    if path.starts_with("pid:") || !path.contains('/') {
        return path.to_string();
    }
    let base = path.rsplit('/').next().unwrap_or("binary");
    format!("[redacted]/{base}")
}

impl Store {
    /// Enforces invite-only enrollment once at least one organization or invite has been created.
    pub fn is_host_allowed(&self, hostname: &str) -> bool {
        if self.state.org_invites.is_empty() && self.state.orgs.is_empty() {
            return true;
        }
        self.state.enrolled_hosts.contains_key(hostname)
    }

    pub fn host_belongs_to_org(&self, hostname: &str, org_id: &str) -> bool {
        if self
            .state
            .enrolled_hosts
            .get(hostname)
            .map(|o| o == org_id)
            .unwrap_or(false)
        {
            return true;
        }
        self.state
            .endpoints
            .get(hostname)
            .and_then(|e| e.org_id.as_deref())
            == Some(org_id)
    }

    /// Resolves `(permissions_bitmask, anonymized_only, role_name)` for `(org_id, account)`.
    pub fn resolve_access(&self, org_id: &str, account: &str) -> (u32, bool, String) {
        let acct = account.trim().to_lowercase();
        if acct.is_empty() {
            return (0, true, "Unauthenticated".into());
        }
        let Some(org) = self.state.orgs.get(org_id) else {
            return (0, true, "Unknown Org".into());
        };
        if org.owner.to_lowercase() == acct {
            return (0xFF, false, "Owner".into());
        }
        if org.admins.iter().any(|a| a.to_lowercase() == acct) {
            return (0x7F, false, "Org Admin".into());
        }
        if let Some(mem) = org.members.iter().find(|m| m.account.to_lowercase() == acct) {
            if let Some(gp) = org.groups.iter().find(|g| g.group_id == mem.group_id) {
                let mask = if gp.anonymized_only {
                    gp.permissions_bitmask & 0x07
                } else {
                    gp.permissions_bitmask
                };
                return (mask, gp.anonymized_only, gp.name.clone());
            }
        }
        (0, true, "Unauthorized".into())
    }

    pub fn pseudonym(&self, org_id: &str, prefix: &str, raw: &str) -> String {
        let salt = self
            .state
            .orgs
            .get(org_id)
            .map(|o| o.salt_hex.as_str())
            .unwrap_or("thorium-default-salt");
        let mut h = Sha256::new();
        h.update(salt.as_bytes());
        h.update(b":");
        h.update(prefix.as_bytes());
        h.update(b":");
        h.update(raw.as_bytes());
        let hex_out = hex::encode(h.finalize());
        format!("{prefix}-{}", &hex_out[..6])
    }

    pub fn redact_text(&self, org_id: &str, text: &str, raw_host: &str) -> String {
        let host_pseudo = self.pseudonym(org_id, "node", raw_host);
        let mut out = if !raw_host.is_empty() {
            text.replace(raw_host, &host_pseudo)
        } else {
            text.to_string()
        };
        if let Some(idx) = out.find("/home/") {
            let rest = &out[idx + 6..];
            if let Some(end_u) = rest.find(['/', ' ', ')', '"', ',']) {
                let user = &rest[..end_u];
                if !user.is_empty() {
                    out = out.replace(&format!("/home/{user}"), "/home/[redacted]");
                }
            }
        }
        let tokens: Vec<String> = out
            .split(' ')
            .map(|tok| {
                let clean = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.');
                if is_private_ip_str(clean) && clean.contains('.') {
                    tok.replace(clean, "[internal-ip]")
                } else {
                    tok.to_string()
                }
            })
            .collect();
        tokens.join(" ")
    }

    pub fn redact_siem_event(&self, org_id: &str, ev: &SiemTelemetryEvent) -> SiemTelemetryEvent {
        let host_pseudo = self.pseudonym(org_id, "node", &ev.hostname);
        let actor_pseudo = self.pseudonym(org_id, "subject", &ev.actor);
        let bin_redacted = redact_basename(&ev.binary_path);
        let summary_redacted = self.redact_text(org_id, &ev.summary, &ev.hostname);
        let raw_redacted = serde_json::from_str::<serde_json::Value>(&ev.raw_json)
            .ok()
            .map(|mut v| {
                if let Some(obj) = v.as_object_mut() {
                    if obj.contains_key("hostname") {
                        obj.insert("hostname".into(), serde_json::json!(host_pseudo));
                    }
                    if obj.contains_key("binary_path") {
                        obj.insert("binary_path".into(), serde_json::json!(bin_redacted));
                    }
                    if obj.contains_key("summary") {
                        obj.insert("summary".into(), serde_json::json!(summary_redacted));
                    }
                    if let Some(rip) = obj
                        .get("remote_ip")
                        .and_then(|x| x.as_str())
                        .map(String::from)
                    {
                        if is_private_ip_str(&rip) {
                            obj.insert("remote_ip".into(), serde_json::json!("[internal-ip]"));
                        }
                    }
                    obj.remove("local_addr");
                    obj.remove("peer_addr");
                }
                v.to_string()
            })
            .unwrap_or_else(|| "{}".to_string());

        SiemTelemetryEvent {
            id: ev.id.clone(),
            timestamp_unix: ev.timestamp_unix,
            hostname: host_pseudo,
            category: ev.category,
            severity: ev.severity,
            action: ev.action.clone(),
            actor: actor_pseudo,
            binary_path: bin_redacted,
            binary_sha256: ev.binary_sha256.clone(),
            pid: ev.pid,
            ppid: ev.ppid,
            summary: summary_redacted,
            raw_json: raw_redacted,
        }
    }

    pub fn redact_alert(&self, org_id: &str, a: &XdrAlertRecord) -> XdrAlertRecord {
        let host_pseudo = self.pseudonym(org_id, "node", &a.hostname);
        let ip_out = if is_private_ip_str(&a.source_ip) {
            "[internal-ip-redacted]".to_string()
        } else {
            a.source_ip.clone()
        };
        XdrAlertRecord {
            id: a.id.clone(),
            rule_id: a.rule_id.clone(),
            timestamp_unix: a.timestamp_unix,
            title: self.redact_text(org_id, &a.title, &a.hostname),
            mitre: a.mitre.clone(),
            hostname: host_pseudo,
            source_ip: ip_out,
            binary_sha256: a.binary_sha256.clone(),
            binary_path: redact_basename(&a.binary_path),
            pid: a.pid,
            severity: a.severity,
            action: a.action.clone(),
            zk_status: a.zk_status.clone(),
            status: a.status,
        }
    }

    pub fn redact_warning(&self, org_id: &str, w: &PreIncidentWarning) -> PreIncidentWarning {
        PreIncidentWarning {
            id: w.id.clone(),
            timestamp_unix: w.timestamp_unix,
            hostname: self.pseudonym(org_id, "node", &w.hostname),
            binary_path: redact_basename(&w.binary_path),
            binary_sha256: w.binary_sha256.clone(),
            pid: w.pid,
            ppid: w.ppid,
            score: w.score,
            severity: w.severity,
            model: w.model.clone(),
            summary: self.redact_text(org_id, &w.summary, &w.hostname),
            factors: w.factors.clone(),
        }
    }
}
