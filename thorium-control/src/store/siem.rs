use super::{AuditEntry, CaseLogEntry, ProcessNode, Store};
use crate::scorer::{infer_event_capability_bitmask, warning_from_report, BaselineThreatScorer};
use crate::util::unix_now;
use anyhow::Result;
use std::fs::{self, OpenOptions};
use std::io::Write;
use thorium_core::{
    evaluate_event, AlertStatus, LiveResponseAck, LiveResponseCommand, PreIncidentWarning,
    Severity, SiemTelemetryEvent, ThreatScoreInput, ThreatScorer, XdrAlertRecord, ZkProofRecord,
};

impl Store {
    fn check_bruteforce_correlation(
        &self,
        event: &SiemTelemetryEvent,
        source_ip: &str,
    ) -> Option<XdrAlertRecord> {
        if event.action != "auth_failed" {
            return None;
        }
        let cutoff = event.timestamp_unix.saturating_sub(120);
        let recent_fails = self
            .events
            .iter()
            .filter(|e| {
                e.hostname == event.hostname
                    && e.action == "auth_failed"
                    && e.timestamp_unix >= cutoff
            })
            .count()
            + 1;
        if recent_fails < 3 {
            return None;
        }
        Some(XdrAlertRecord {
            id: format!(
                "ALT-CORR-BRUTE-{}-{}",
                event.hostname,
                event.timestamp_unix / 120
            ),
            rule_id: "CORR-BRUTEFORCE".to_string(),
            timestamp_unix: event.timestamp_unix,
            title: format!("Correlated Brute Force ({recent_fails} failures in 120s)"),
            mitre: "T1110".to_string(),
            hostname: event.hostname.clone(),
            source_ip: source_ip.to_string(),
            binary_sha256: String::new(),
            binary_path: "/usr/sbin/sshd".to_string(),
            pid: event.pid,
            severity: Severity::High,
            action: "correlated_alert".to_string(),
            zk_status: "Pending".to_string(),
            status: AlertStatus::Open,
        })
    }

    pub fn ingest_telemetry(&mut self, event: SiemTelemetryEvent) -> Result<Vec<XdrAlertRecord>> {
        let ews_timer = std::time::Instant::now();
        let source_ip = self
            .state
            .endpoints
            .get(&event.hostname)
            .map(|e| e.ip.clone())
            .unwrap_or_else(|| "0.0.0.0".to_string());

        let mut all_generated = evaluate_event(&event, &self.state.rules, &source_ip);
        if let Some(corr) = self.check_bruteforce_correlation(&event, &source_ip) {
            all_generated.push(corr);
        }

        let has_critical = all_generated
            .iter()
            .any(|a| a.severity == Severity::Critical);
        for alert in &all_generated {
            if !self.state.alerts.iter().any(|a| a.id == alert.id) {
                self.state.alerts.insert(0, alert.clone());
                self.state
                    .case_logs
                    .entry(alert.id.clone())
                    .or_default()
                    .push(CaseLogEntry {
                        timestamp_unix: event.timestamp_unix,
                        actor: event.actor.clone(),
                        kind: "detection".to_string(),
                        message: format!(
                            "Rule {} triggered on {} ({}) [pid={}] — {}",
                            alert.rule_id,
                            alert.hostname,
                            event.binary_path,
                            event.pid,
                            event.summary
                        ),
                    });
            }
        }
        if self.state.alerts.len() > 500 {
            self.state.alerts.truncate(500);
        }

        if has_critical && self.state.playbooks.iter().any(|p| p.enabled && p.auto_isolate) {
            let cmd = LiveResponseCommand::IsolateHost {
                command_id: format!("AUTO-PB01-{}", event.id),
                isolate: true,
            };
            let _ = self.queue_command(&event.hostname, cmd);
        }

        if event.action == "process_scan" {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&event.raw_json) {
                if let Ok(procs) = serde_json::from_value::<Vec<ProcessNode>>(v["data"].clone()) {
                    if !procs.is_empty() {
                        self.state
                            .latest_processes
                            .insert(event.hostname.clone(), procs);
                    }
                }
            }
        }

        let _ = self.db.insert_event(&event);
        let events_path = self.data_dir.join("events.jsonl");
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(events_path)?;
        writeln!(f, "{}", serde_json::to_string(&event)?)?;

        self.evaluate_pre_incident(&event);

        self.events.insert(0, event);
        if self.events.len() > 2000 {
            self.events.truncate(2000);
        }

        if !all_generated.is_empty() {
            let _ = self.correlate_ews_from_alerts(&all_generated, ews_timer);
        }
        if let Some(host) = self.events.first().map(|e| e.hostname.clone()) {
            let _ = self.evaluate_zta_enforcement(&host);
        }

        self.save_state()?;
        Ok(all_generated)
    }

    pub fn host_scoring_context(&self, event: &SiemTelemetryEvent) -> (Option<String>, u32, usize, usize) {
        let parent_name = self
            .state
            .latest_processes
            .get(&event.hostname)
            .and_then(|procs| procs.iter().find(|p| p.pid == event.ppid))
            .map(|p| p.name.clone());
        let cap_mask = infer_event_capability_bitmask(event);
        let (critical_cve_count, exposed_port_count) = self
            .state
            .endpoints
            .get(&event.hostname)
            .map(|ep| {
                let cves = ep
                    .packages
                    .iter()
                    .filter(|p| {
                        let key = format!("{}@{}", p.name, p.version);
                        self.state
                            .cve_cache
                            .get(&key)
                            .map(|(_, sev)| matches!(sev.as_str(), "Critical" | "High"))
                            .unwrap_or(false)
                    })
                    .count();
                (cves, ep.listening_ports.len())
            })
            .unwrap_or((0, 0));
        (parent_name, cap_mask, critical_cve_count, exposed_port_count)
    }

    fn evaluate_pre_incident(&mut self, event: &SiemTelemetryEvent) {
        if event.action == "process_scan" {
            return;
        }
        let (parent_name, cap_mask, critical_cve_count, exposed_port_count) =
            self.host_scoring_context(event);
        let bin = event
            .binary_path
            .rsplit('/')
            .next()
            .unwrap_or(&event.binary_path);
        let pair_key = format!("{}->{}", parent_name.as_deref().unwrap_or("unknown"), bin);
        let baseline = self
            .state
            .lineage_baselines
            .entry(event.hostname.clone())
            .or_default();
        let is_rare_lineage = baseline.len() >= 3 && !baseline.contains(&pair_key);
        if !baseline.contains(&pair_key) {
            baseline.push(pair_key);
            if baseline.len() > 256 {
                baseline.remove(0);
            }
        }
        let report = BaselineThreatScorer.score(&ThreatScoreInput {
            event,
            parent_name: parent_name.as_deref(),
            is_rare_lineage,
            capability_bitmask: cap_mask,
            critical_cve_count,
            exposed_port_count,
        });
        if let Some(warning) = warning_from_report(event, report) {
            self.record_pre_incident_warning(warning);
        }
    }

    pub fn record_pre_incident_warning(&mut self, warning: PreIncidentWarning) {
        if let Some(existing) = self
            .state
            .pre_incident_warnings
            .iter_mut()
            .find(|w| w.id == warning.id)
        {
            if warning.score >= existing.score {
                *existing = warning;
            }
            return;
        }
        self.state.pre_incident_warnings.insert(0, warning);
        if self.state.pre_incident_warnings.len() > 200 {
            self.state.pre_incident_warnings.truncate(200);
        }
    }

    /// Structured SIEM search supporting `host:...`, `category:...`, `severity:...`, `action:...`, and free text.
    pub fn query_siem_events(&self, query: &str) -> Vec<&SiemTelemetryEvent> {
        let tokens: Vec<&str> = query.split_whitespace().filter(|t| !t.is_empty()).collect();
        self.events
            .iter()
            .filter(|ev| {
                tokens.iter().all(|tok| {
                    let t = tok.to_lowercase();
                    if let Some(v) = t.strip_prefix("host:") {
                        return ev.hostname.to_lowercase().contains(v);
                    }
                    if let Some(v) = t.strip_prefix("action:") {
                        return ev.action.to_lowercase().contains(v);
                    }
                    if let Some(v) = t.strip_prefix("severity:") {
                        let sev = serde_json::to_string(&ev.severity)
                            .unwrap_or_default()
                            .to_lowercase();
                        return sev.contains(v);
                    }
                    if let Some(v) = t.strip_prefix("category:") {
                        let cat = serde_json::to_string(&ev.category)
                            .unwrap_or_default()
                            .to_lowercase();
                        return cat.contains(v);
                    }
                    ev.hostname.to_lowercase().contains(&t)
                        || ev.action.to_lowercase().contains(&t)
                        || ev.summary.to_lowercase().contains(&t)
                        || ev.binary_path.to_lowercase().contains(&t)
                })
            })
            .take(200)
            .collect()
    }

    /// Appends an immutable audit entry (newest first, capped at 1000 entries).
    pub fn record_audit(
        &mut self,
        org_id: &str,
        actor: &str,
        action: &str,
        target: &str,
        detail: &str,
    ) {
        let now = unix_now();
        let id = format!("AUD-{}-{}", now, self.state.audit_log.len() + 1);
        self.state.audit_log.insert(
            0,
            AuditEntry {
                id,
                timestamp_unix: now,
                org_id: org_id.to_string(),
                actor: actor.to_string(),
                action: action.to_string(),
                target: target.to_string(),
                detail: detail.to_string(),
            },
        );
        self.state.audit_log.truncate(1000);
    }

    /// Aggregates SIEM event counts into 12 chronological buckets for timeline visualization.
    pub fn siem_histogram(&self) -> Vec<(u64, usize)> {
        if self.events.is_empty() {
            return Vec::new();
        }
        let min_ts = self.events.iter().map(|e| e.timestamp_unix).min().unwrap_or(0);
        let max_ts = self
            .events
            .iter()
            .map(|e| e.timestamp_unix)
            .max()
            .unwrap_or(min_ts);
        let span = (max_ts - min_ts).max(12);
        let step = (span / 12).max(1);
        let mut counts = vec![0usize; 12];
        for ev in &self.events {
            let idx = (((ev.timestamp_unix - min_ts) / step) as usize).min(11);
            counts[idx] += 1;
        }
        counts
            .into_iter()
            .enumerate()
            .map(|(i, c)| (min_ts + (i as u64) * step, c))
            .collect()
    }

    /// Prunes SIEM events older than `max_age_secs` from SQLite WAL and rewrites `events.jsonl`.
    pub fn compact_events(&mut self, max_age_secs: u64) -> Result<usize> {
        let cutoff = unix_now().saturating_sub(max_age_secs);
        let _ = self.db.prune_events_before(cutoff);
        let before = self.events.len();
        self.events.retain(|e| e.timestamp_unix >= cutoff);
        let removed = before.saturating_sub(self.events.len());

        let events_path = self.data_dir.join("events.jsonl");
        let tmp_path = self.data_dir.join("events.jsonl.tmp");
        let mut out = String::new();
        for ev in self.events.iter().rev() {
            if let Ok(line) = serde_json::to_string(ev) {
                out.push_str(&line);
                out.push('\n');
            }
        }
        fs::write(&tmp_path, out)?;
        fs::rename(tmp_path, events_path)?;
        Ok(removed)
    }

    pub fn toggle_rule(&mut self, rule_id: &str) -> Result<Option<bool>> {
        if let Some(r) = self.state.rules.iter_mut().find(|r| r.id == rule_id) {
            r.enabled = !r.enabled;
            let enabled = r.enabled;
            self.save_state()?;
            return Ok(Some(enabled));
        }
        Ok(None)
    }

    pub fn toggle_playbook(&mut self, pb_id: &str) -> Result<Option<bool>> {
        if let Some(p) = self.state.playbooks.iter_mut().find(|p| p.id == pb_id) {
            p.enabled = !p.enabled;
            let enabled = p.enabled;
            self.save_state()?;
            return Ok(Some(enabled));
        }
        Ok(None)
    }

    pub fn queue_command(&mut self, hostname: &str, cmd: LiveResponseCommand) -> Result<()> {
        if let LiveResponseCommand::IsolateHost { isolate, .. } = &cmd {
            if let Some(ep) = self.state.endpoints.get_mut(hostname) {
                ep.isolated = *isolate;
            }
        }
        self.state
            .pending_commands
            .entry(hostname.to_string())
            .or_default()
            .push(cmd);
        self.save_state()
    }

    pub fn drain_commands(&mut self, hostname: &str) -> Result<Vec<LiveResponseCommand>> {
        let cmds = self
            .state
            .pending_commands
            .remove(hostname)
            .unwrap_or_default();
        if !cmds.is_empty() {
            self.save_state()?;
        }
        Ok(cmds)
    }

    pub fn record_ack(&mut self, ack: LiveResponseAck) -> Result<()> {
        self.state.command_acks.insert(0, ack);
        if self.state.command_acks.len() > 200 {
            self.state.command_acks.truncate(200);
        }
        self.save_state()
    }

    pub fn record_zk_proof(&mut self, proof: ZkProofRecord) -> Result<()> {
        let ews_timer = std::time::Instant::now();
        for a in &mut self.state.alerts {
            if a.hostname == proof.hostname && a.zk_status == "Pending" {
                a.zk_status = "Verified on Sui".to_string();
            }
        }
        let proof_clone = proof.clone();
        self.state.zk_proofs.insert(0, proof);
        if self.state.zk_proofs.len() > 200 {
            self.state.zk_proofs.truncate(200);
        }
        let _ = self.correlate_ews_from_zk_proof(&proof_clone, ews_timer);
        self.save_state()
    }
}
