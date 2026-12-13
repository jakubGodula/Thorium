use super::Store;
use crate::util::unix_now;
use std::collections::HashSet;
use thorium_core::{
    evaluate_event, zta_action_for_score, AlertStatus, HostInventorySnapshot, HostTrustScore,
    LiveResponseCommand, TwinPredictedImpact, TwinSimulationRequest, TwinSimulationResult,
    ZtaPolicyAction,
};

fn is_system_binary(path: &str) -> bool {
    path.starts_with("/usr/bin/")
        || path.starts_with("/bin/")
        || path.starts_with("/usr/sbin/")
        || path.starts_with("/sbin/")
}

impl Store {
    fn count_host_critical_cves(&self, ep: &HostInventorySnapshot) -> usize {
        ep.packages
            .iter()
            .filter(|p| {
                let key = format!("{}@{}", p.name, p.version);
                self.state
                    .cve_cache
                    .get(&key)
                    .map(|(_, sev)| matches!(sev.as_str(), "Critical" | "High"))
                    .unwrap_or(false)
            })
            .count()
    }

    pub fn compute_host_trust(&self, hostname: &str, threshold: u8) -> Option<HostTrustScore> {
        let ep = self.state.endpoints.get(hostname)?;
        let mut score: i32 = 100;
        let mut factors = Vec::new();

        if !ep.ebpf_active {
            score -= 20;
            factors.push("eBPF LSM inactive (-20)".into());
        }

        let total_checks = ep.posture_checks.len();
        let passed_checks = ep.posture_checks.iter().filter(|c| c.passed).count();
        let posture_pass_pct = if total_checks == 0 {
            100
        } else {
            ((passed_checks * 100) / total_checks) as u8
        };
        if total_checks > 0 && posture_pass_pct < 100 {
            let penalty = (((100 - posture_pass_pct) as i32) / 4).min(25);
            score -= penalty;
            factors.push(format!("Posture {posture_pass_pct}% (-{penalty})"));
        }

        let critical_cves = self.count_host_critical_cves(ep);
        if critical_cves > 0 {
            let penalty = ((critical_cves * 10) as i32).min(30);
            score -= penalty;
            factors.push(format!("{critical_cves} Critical/High CVE(s) (-{penalty})"));
        }

        let open_alerts = self
            .state
            .alerts
            .iter()
            .filter(|a| a.hostname == hostname && a.status != AlertStatus::Resolved)
            .count();
        if open_alerts > 0 {
            let penalty = ((open_alerts * 15) as i32).min(45);
            score -= penalty;
            factors.push(format!("{open_alerts} open XDR alert(s) (-{penalty})"));
        }

        let open_warnings = self
            .state
            .pre_incident_warnings
            .iter()
            .filter(|w| w.hostname == hostname && w.score >= 50)
            .count();
        if open_warnings > 0 {
            let penalty = ((open_warnings * 10) as i32).min(20);
            score -= penalty;
            factors.push(format!("{open_warnings} pre-incident warning(s) (-{penalty})"));
        }

        let final_score = score.clamp(0, 100) as u8;
        let org_id = self
            .state
            .enrolled_hosts
            .get(hostname)
            .cloned()
            .or_else(|| ep.org_id.clone())
            .unwrap_or_else(|| "default-org".to_string());

        Some(HostTrustScore {
            hostname: hostname.to_string(),
            org_id,
            score: final_score,
            threshold,
            action: zta_action_for_score(final_score, threshold),
            ebpf_active: ep.ebpf_active,
            posture_pass_pct,
            critical_cves,
            open_alerts,
            open_warnings,
            factors,
            updated_unix: unix_now(),
        })
    }

    pub fn compute_all_trust_scores(&self) -> Vec<HostTrustScore> {
        let mut out: Vec<HostTrustScore> = self
            .state
            .endpoints
            .keys()
            .filter_map(|h| self.compute_host_trust(h, self.state.zta_trust_threshold))
            .collect();
        out.sort_by_key(|t| t.score);
        out
    }

    /// Evaluates host trust and, when `zta_auto_enforce` is enabled, queues eBPF host isolation
    /// if the host drops below `zta_trust_threshold`.
    pub fn evaluate_zta_enforcement(&mut self, hostname: &str) -> Option<HostTrustScore> {
        let trust = self.compute_host_trust(hostname, self.state.zta_trust_threshold)?;
        if !self.state.zta_auto_enforce || trust.action == ZtaPolicyAction::Allow {
            return Some(trust);
        }
        let already_isolated = self
            .state
            .endpoints
            .get(hostname)
            .map(|e| e.isolated)
            .unwrap_or(false);
        if already_isolated {
            return Some(trust);
        }
        let cmd = LiveResponseCommand::IsolateHost {
            command_id: format!("ZTA-AUTO-{}-{}", hostname, trust.updated_unix),
            isolate: true,
        };
        let _ = self.queue_command(hostname, cmd);
        let detail = format!(
            "Trust score {} fell below ZTA threshold {}; queued dynamic isolation",
            trust.score, trust.threshold
        );
        self.record_audit(&trust.org_id, "zta-engine", "zta.enforce", hostname, &detail);
        Some(trust)
    }

    fn evaluate_twin_event(
        ev: &thorium_core::SiemTelemetryEvent,
        ban_set: &HashSet<String>,
        candidate_rules: &[thorium_core::DetectionRule],
        impacts: &mut Vec<TwinPredictedImpact>,
    ) -> (usize, usize, usize) {
        let mut alerts = 0usize;
        let mut blocks = 0usize;
        let mut fps = 0usize;
        let sha = ev.binary_sha256.trim().to_lowercase();
        if !sha.is_empty() && ban_set.contains(&sha) {
            blocks += 1;
            if is_system_binary(&ev.binary_path) {
                fps += 1;
            }
            if impacts.len() < 50 {
                impacts.push(TwinPredictedImpact {
                    hostname: ev.hostname.clone(),
                    binary_path: ev.binary_path.clone(),
                    reason: format!("Matched candidate hash {}...", &sha[..sha.len().min(12)]),
                    predicted_action: "ebpf_block".into(),
                });
            }
        }
        if !candidate_rules.is_empty() {
            let hits = evaluate_event(ev, candidate_rules, "0.0.0.0");
            alerts += hits.len();
            for hit in hits {
                if is_system_binary(&ev.binary_path) {
                    fps += 1;
                }
                if impacts.len() < 50 {
                    impacts.push(TwinPredictedImpact {
                        hostname: ev.hostname.clone(),
                        binary_path: ev.binary_path.clone(),
                        reason: format!("Candidate rule {}", hit.rule_id),
                        predicted_action: "alert".into(),
                    });
                }
            }
        }
        (alerts, blocks, fps)
    }

    fn evaluate_twin_zta(&self, cand_threshold: u8, impacts: &mut Vec<TwinPredictedImpact>) -> usize {
        let mut isolations = 0usize;
        for host in self.state.endpoints.keys() {
            let Some(trust) = self.compute_host_trust(host, cand_threshold) else {
                continue;
            };
            if trust.action == ZtaPolicyAction::Allow {
                continue;
            }
            isolations += 1;
            if impacts.len() < 50 {
                impacts.push(TwinPredictedImpact {
                    hostname: host.clone(),
                    binary_path: "*".into(),
                    reason: format!(
                        "Trust score {} < candidate ZTA threshold {}",
                        trust.score, cand_threshold
                    ),
                    predicted_action: "zta_isolate".into(),
                });
            }
        }
        isolations
    }

    /// Dry-run Digital Twin containment replay (FR-TWIN-02) over recorded telemetry without
    /// mutating live state.
    pub fn simulate_digital_twin(&self, req: &TwinSimulationRequest) -> TwinSimulationResult {
        let started = std::time::Instant::now();
        let limit = req.max_events.unwrap_or(10_000).min(10_000);
        let ban_set: HashSet<String> = req
            .candidate_ban_hashes
            .iter()
            .map(|h| h.trim().to_lowercase())
            .filter(|h| !h.is_empty())
            .collect();

        let mut events_replayed = 0usize;
        let mut predicted_alerts = 0usize;
        let mut predicted_blocks = 0usize;
        let mut estimated_false_positives = 0usize;
        let mut impacts = Vec::new();

        for ev in self.events.iter().take(limit) {
            events_replayed += 1;
            let (a, b, f) = Self::evaluate_twin_event(ev, &ban_set, &req.candidate_rules, &mut impacts);
            predicted_alerts += a;
            predicted_blocks += b;
            estimated_false_positives += f;
        }

        let cand_threshold = req
            .candidate_zta_threshold
            .unwrap_or(self.state.zta_trust_threshold);
        let predicted_isolations = self.evaluate_twin_zta(cand_threshold, &mut impacts);

        TwinSimulationResult {
            events_replayed,
            hosts_evaluated: self.state.endpoints.len(),
            predicted_alerts,
            predicted_blocks,
            predicted_isolations,
            estimated_false_positives,
            replay_duration_ms: started.elapsed().as_millis().max(1) as u64,
            impacts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use thorium_core::{Severity, SiemCategory, SiemTelemetryEvent};

    #[test]
    fn zta_trust_scoring_and_digital_twin_replay_work() {
        let tmp = std::env::temp_dir().join(format!("thorium-cp-zta-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mut store = Store::open(&tmp).unwrap();
        store.state.zta_auto_enforce = true;
        store.state.zta_trust_threshold = 70;

        let snap = HostInventorySnapshot {
            hostname: "edge-01".into(),
            agent_id: "a1".into(),
            sui_address: "0x1".into(),
            org_id: Some("org-1".into()),
            os: "linux".into(),
            distro: "ubuntu".into(),
            kernel: "6.8.0".into(),
            arch: "x86_64".into(),
            ip: "10.0.0.5".into(),
            cpu_count: 2,
            memory_mb: 4096,
            disk_total_gb: 50,
            disk_free_gb: 25,
            engine: "ebpf".into(),
            ebpf_active: false,
            isolated: false,
            agent_version: "0.1.0".into(),
            prover_mode: "colocated".into(),
            packages: vec![],
            listening_ports: vec![],
            posture_checks: vec![],
            timestamp_unix: 1_796_860_800,
        };
        store.upsert_inventory(snap).unwrap();

        let bad_hash = "cc".repeat(32);
        let ev = SiemTelemetryEvent {
            id: "ev-zta-1".into(),
            timestamp_unix: 1_796_860_810,
            hostname: "edge-01".into(),
            category: SiemCategory::EbpfBlock,
            severity: Severity::Critical,
            action: "exec_blocked".into(),
            actor: "root".into(),
            binary_path: "/tmp/dropper".into(),
            binary_sha256: bad_hash.clone(),
            pid: 55,
            ppid: 1,
            summary: "blocked".into(),
            raw_json: "{}".into(),
        };
        store.ingest_telemetry(ev).unwrap();

        let trust = store.evaluate_zta_enforcement("edge-01").unwrap();
        assert!(trust.score < 70);
        assert_ne!(trust.action, ZtaPolicyAction::Allow);
        let cmds = store.drain_commands("edge-01").unwrap();
        assert!(cmds
            .iter()
            .any(|c| matches!(c, LiveResponseCommand::IsolateHost { isolate: true, .. })));

        let sim = store.simulate_digital_twin(&TwinSimulationRequest {
            candidate_ban_hashes: vec![bad_hash],
            candidate_rules: vec![],
            candidate_zta_threshold: Some(70),
            max_events: Some(100),
        });
        assert_eq!(sim.events_replayed, 1);
        assert_eq!(sim.predicted_blocks, 1);
        assert_eq!(sim.predicted_isolations, 1);
        assert_eq!(sim.estimated_false_positives, 0);

        let _ = fs::remove_dir_all(&tmp);
    }
}
