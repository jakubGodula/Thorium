use super::Store;
use anyhow::Result;
use std::collections::HashSet;
use thorium_core::telemetry::{
    EarlyWarningAdvisory, EwsResponseTier, EwsStatus, LiveResponseCommand, Severity, TlpLevel,
    XdrAlertRecord, ZkProofRecord,
};

struct EwsBurstStats {
    host_count: u32,
    org_count: u32,
    rule_ids: Vec<String>,
    zk_verified: bool,
}

struct EwsAdvisoryDraft<'a> {
    sha: &'a str,
    epoch_day: u32,
    now_unix: u64,
    title: String,
    summary: String,
    mitre: &'a str,
    severity: Severity,
    tlp: TlpLevel,
    confidence: u8,
    zk_verified: bool,
    host_count: u32,
    org_count: u32,
    rule_ids: Vec<String>,
    latency_ms: u64,
}

impl Store {
    fn resolve_host_org(&self, hostname: &str) -> String {
        if let Some(oid) = self.state.enrolled_hosts.get(hostname) {
            return oid.clone();
        }
        if let Some(oid) = self
            .state
            .endpoints
            .get(hostname)
            .and_then(|ep| ep.org_id.as_deref())
            .filter(|s| !s.is_empty())
        {
            return oid.to_string();
        }
        "default-org".to_string()
    }

    fn collect_burst_window(&self, sha: &str, cutoff: u64) -> EwsBurstStats {
        let mut hosts = HashSet::new();
        let mut orgs = HashSet::new();
        let mut rule_ids = Vec::new();
        for a in &self.state.alerts {
            if a.binary_sha256 == sha && a.timestamp_unix >= cutoff {
                hosts.insert(a.hostname.clone());
                orgs.insert(self.resolve_host_org(&a.hostname));
                if !rule_ids.contains(&a.rule_id) {
                    rule_ids.push(a.rule_id.clone());
                }
            }
        }
        let zk_verified = self
            .state
            .zk_proofs
            .iter()
            .any(|z| z.binary_sha256_hex.eq_ignore_ascii_case(sha));
        EwsBurstStats {
            host_count: hosts.len() as u32,
            org_count: orgs.len() as u32,
            rule_ids,
            zk_verified,
        }
    }

    fn evaluate_alert_for_ews(
        &mut self,
        alert: &XdrAlertRecord,
        started: std::time::Instant,
    ) -> Option<String> {
        let sha = alert.binary_sha256.trim();
        if sha.is_empty() {
            return None;
        }
        let stats = self.collect_burst_window(sha, alert.timestamp_unix.saturating_sub(300));
        if stats.host_count < 2 && stats.org_count < 2 && !stats.zk_verified {
            return None;
        }

        let epoch_day = (alert.timestamp_unix / 86_400) as u32;
        let confidence = (60u16
            + ((stats.host_count.saturating_sub(1)) as u16) * 10
            + ((stats.org_count.saturating_sub(1)) as u16) * 15
            + if stats.zk_verified { 20 } else { 0 })
        .min(99) as u8;
        let tlp = if stats.org_count >= 2 || alert.severity == Severity::Critical {
            TlpLevel::Amber
        } else {
            TlpLevel::Green
        };

        let adv_id = self.upsert_ews_advisory(EwsAdvisoryDraft {
            sha,
            epoch_day,
            now_unix: alert.timestamp_unix,
            title: format!("EWS Burst: {}", alert.title),
            summary: format!(
                "Observed across {} host(s) in {} org(s) within 300s (zk_verified={}).",
                stats.host_count, stats.org_count, stats.zk_verified
            ),
            mitre: &alert.mitre,
            severity: alert.severity,
            tlp,
            confidence,
            zk_verified: stats.zk_verified,
            host_count: stats.host_count,
            org_count: stats.org_count,
            rule_ids: stats.rule_ids,
            latency_ms: started.elapsed().as_millis().max(1) as u64,
        });

        let should_auto_block = self.state.ews_response_tier == EwsResponseTier::AutoBlockVerified
            && sha.len() == 64
            && (stats.zk_verified || stats.org_count >= 2);
        if should_auto_block {
            let _ = self.broadcast_ews_immunization(&adv_id);
        }
        Some(adv_id)
    }

    /// Correlates newly generated alerts across hosts and organizations within a 300s window
    /// to emit GDPR-safe Early Warning Advisories and optionally trigger pre-emptive fleet immunization.
    pub fn correlate_ews_from_alerts(
        &mut self,
        newly_generated: &[XdrAlertRecord],
        started: std::time::Instant,
    ) -> Result<Vec<String>> {
        let emitted_ids = newly_generated
            .iter()
            .filter_map(|alert| self.evaluate_alert_for_ews(alert, started))
            .collect();
        Ok(emitted_ids)
    }

    /// Emits or upgrades an Early Warning Advisory immediately when a zkVM behavioral proof arrives.
    pub fn correlate_ews_from_zk_proof(
        &mut self,
        proof: &ZkProofRecord,
        started: std::time::Instant,
    ) -> Result<Option<String>> {
        let sha = proof.binary_sha256_hex.trim();
        if sha.len() != 64 {
            return Ok(None);
        }
        let mut hosts = HashSet::new();
        let mut orgs = HashSet::new();
        hosts.insert(proof.hostname.clone());
        orgs.insert(self.resolve_host_org(&proof.hostname));
        for a in &self.state.alerts {
            if a.binary_sha256.eq_ignore_ascii_case(sha) {
                hosts.insert(a.hostname.clone());
                orgs.insert(self.resolve_host_org(&a.hostname));
            }
        }
        let host_count = hosts.len() as u32;
        let org_count = orgs.len() as u32;
        let epoch_day = (proof.timestamp_unix / 86_400) as u32;
        let confidence = (80u16 + ((org_count.saturating_sub(1)) as u16) * 15).min(99) as u8;
        let adv_id = self.upsert_ews_advisory(EwsAdvisoryDraft {
            sha,
            epoch_day,
            now_unix: proof.timestamp_unix,
            title: format!(
                "zkVM-Verified Threat Attestation (pattern #{})",
                proof.behavior_pattern_id
            ),
            summary: format!(
                "Cryptographically verified 108-byte zkVM proof from {} org(s), {} host(s). Ready for pre-emptive fleet block.",
                org_count, host_count
            ),
            mitre: "T1059",
            severity: Severity::Critical,
            tlp: TlpLevel::Amber,
            confidence,
            zk_verified: true,
            host_count,
            org_count,
            rule_ids: vec![format!("ZKP-PAT-{}", proof.behavior_pattern_id)],
            latency_ms: started.elapsed().as_millis().max(1) as u64,
        });
        if self.state.ews_response_tier == EwsResponseTier::AutoBlockVerified {
            let _ = self.broadcast_ews_immunization(&adv_id);
        }
        Ok(Some(adv_id))
    }

    fn upsert_ews_advisory(&mut self, draft: EwsAdvisoryDraft<'_>) -> String {
        if let Some(existing) = self.state.ews_advisories.iter_mut().find(|e| {
            e.binary_sha256.eq_ignore_ascii_case(draft.sha) && e.epoch_day == draft.epoch_day
        }) {
            existing.updated_unix = draft.now_unix;
            existing.summary = draft.summary;
            existing.confidence = existing.confidence.max(draft.confidence);
            existing.zk_verified = existing.zk_verified || draft.zk_verified;
            existing.affected_host_count = existing.affected_host_count.max(draft.host_count);
            existing.affected_org_count = existing.affected_org_count.max(draft.org_count);
            for r in draft.rule_ids {
                if !existing.trigger_rule_ids.contains(&r) {
                    existing.trigger_rule_ids.push(r);
                }
            }
            return existing.id.clone();
        }

        let short_hash: String = draft.sha.chars().take(8).collect();
        let adv_id = format!("EWS-{}-{short_hash}", draft.epoch_day);
        let cves: Vec<String> = self
            .state
            .cve_cache
            .values()
            .map(|(cve_id, _)| cve_id.clone())
            .take(3)
            .collect();
        let adv = EarlyWarningAdvisory {
            id: adv_id.clone(),
            created_unix: draft.now_unix,
            updated_unix: draft.now_unix,
            epoch_day: draft.epoch_day,
            title: draft.title,
            summary: draft.summary,
            binary_sha256: draft.sha.to_string(),
            mitre: draft.mitre.to_string(),
            severity: draft.severity,
            tlp: draft.tlp,
            confidence: draft.confidence,
            response_tier: self.state.ews_response_tier,
            status: EwsStatus::Active,
            zk_verified: draft.zk_verified,
            affected_host_count: draft.host_count,
            affected_org_count: draft.org_count,
            trigger_rule_ids: draft.rule_ids,
            affected_cves: cves,
            recommended_action: "ban_hash".to_string(),
            immunized_hosts: Vec::new(),
            detection_to_advisory_ms: draft.latency_ms,
        };
        self.state.ews_advisories.insert(0, adv);
        if self.state.ews_advisories.len() > 200 {
            self.state.ews_advisories.truncate(200);
        }
        adv_id
    }

    /// Broadcasts a pre-emptive `BanHash` command to all known endpoints not yet immunized for this advisory.
    pub fn broadcast_ews_immunization(&mut self, advisory_id: &str) -> Result<Vec<String>> {
        let Some(idx) = self
            .state
            .ews_advisories
            .iter()
            .position(|a| a.id == advisory_id)
        else {
            return Ok(Vec::new());
        };
        let sha = self.state.ews_advisories[idx].binary_sha256.clone();
        if sha.len() != 64 {
            return Ok(Vec::new());
        }
        let already = self.state.ews_advisories[idx].immunized_hosts.clone();
        let target_hosts: Vec<String> = self
            .state
            .endpoints
            .keys()
            .filter(|h| !already.contains(h))
            .cloned()
            .collect();

        for host in &target_hosts {
            let cmd = LiveResponseCommand::BanHash {
                command_id: format!("EWS-IMM-{advisory_id}-{host}"),
                sha256_hex: sha.clone(),
            };
            self.state
                .pending_commands
                .entry(host.clone())
                .or_default()
                .push(cmd);
        }

        let adv = &mut self.state.ews_advisories[idx];
        for h in &target_hosts {
            if !adv.immunized_hosts.contains(h) {
                adv.immunized_hosts.push(h.clone());
            }
        }
        adv.status = EwsStatus::Broadcasted;
        let detail = format!(
            "Pre-emptive BanHash ({}...) queued for {} endpoint(s)",
            &sha[..12],
            target_hosts.len()
        );
        self.record_audit("ews-global", "ews-correlator", "ews_broadcast", advisory_id, &detail);
        self.save_state()?;
        Ok(target_hosts)
    }

    /// Returns all active/broadcasted EWS SHA-256 hashes for pre-emptive agent eBPF synchronization.
    pub fn get_ews_active_hashes(&self) -> Vec<String> {
        let mut hashes: Vec<String> = self
            .state
            .ews_advisories
            .iter()
            .filter(|a| {
                matches!(a.status, EwsStatus::Active | EwsStatus::Broadcasted)
                    && a.binary_sha256.len() == 64
            })
            .map(|a| a.binary_sha256.clone())
            .collect();
        hashes.sort();
        hashes.dedup();
        hashes
    }
}
