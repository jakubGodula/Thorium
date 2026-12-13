use super::{CaseLogEntry, ProcessNode, Store};
use crate::util::unix_now;
use anyhow::Result;
use std::collections::HashMap;
use thorium_core::telemetry::AlertStatus;

impl Store {
    pub fn set_alert_status(&mut self, alert_id: &str, status: AlertStatus) -> Result<bool> {
        let Some(a) = self.state.alerts.iter_mut().find(|a| a.id == alert_id) else {
            return Ok(false);
        };
        a.status = status;
        self.state
            .case_logs
            .entry(alert_id.to_string())
            .or_default()
            .push(CaseLogEntry {
                timestamp_unix: unix_now(),
                actor: "soc-analyst".to_string(),
                kind: "status_change".to_string(),
                message: format!("Case status changed to {status:?}"),
            });
        self.save_state()?;
        Ok(true)
    }

    pub fn add_case_note(&mut self, alert_id: &str, actor: &str, message: &str) -> Result<bool> {
        if !self.state.alerts.iter().any(|a| a.id == alert_id) {
            return Ok(false);
        }
        self.state
            .case_logs
            .entry(alert_id.to_string())
            .or_default()
            .push(CaseLogEntry {
                timestamp_unix: unix_now(),
                actor: actor.to_string(),
                kind: "analyst_note".to_string(),
                message: message.to_string(),
            });
        self.save_state()?;
        Ok(true)
    }

    pub fn get_case_trace(&self, alert_id: &str) -> Vec<CaseLogEntry> {
        let mut entries = self
            .state
            .case_logs
            .get(alert_id)
            .cloned()
            .unwrap_or_default();

        if let Some(alert) = self.state.alerts.iter().find(|a| a.id == alert_id) {
            for ev in self
                .events
                .iter()
                .filter(|e| e.hostname == alert.hostname)
                .take(10)
            {
                entries.push(CaseLogEntry {
                    timestamp_unix: ev.timestamp_unix,
                    actor: ev.actor.clone(),
                    kind: "telemetry".to_string(),
                    message: format!("[{}] {} — {}", ev.action, ev.binary_path, ev.summary),
                });
            }
            for zk in self
                .state
                .zk_proofs
                .iter()
                .filter(|z| z.hostname == alert.hostname)
                .take(5)
            {
                let short_sha: String = zk.binary_sha256_hex.chars().take(16).collect();
                entries.push(CaseLogEntry {
                    timestamp_unix: zk.timestamp_unix,
                    actor: zk.prover_endpoint.clone(),
                    kind: "zk_proof".to_string(),
                    message: format!(
                        "zkVM proof {} (curve={}, sha256={}...)",
                        zk.status, zk.curve_id, short_sha
                    ),
                });
            }
            for ack in self
                .state
                .command_acks
                .iter()
                .filter(|c| c.hostname == alert.hostname)
                .take(5)
            {
                entries.push(CaseLogEntry {
                    timestamp_unix: ack.timestamp_unix,
                    actor: ack.hostname.clone(),
                    kind: "response".to_string(),
                    message: format!(
                        "LiveResponse {} (success={}): {}",
                        ack.command_id, ack.success, ack.message
                    ),
                });
            }
        }
        entries.sort_by_key(|e| e.timestamp_unix);
        entries
    }

    /// Walks `ppid` links from the alert's `pid` up to PID 1 using the host's latest `process_scan`.
    pub fn get_case_lineage(&self, alert_id: &str) -> Vec<ProcessNode> {
        let Some(alert) = self.state.alerts.iter().find(|a| a.id == alert_id) else {
            return Vec::new();
        };
        let procs = self
            .state
            .latest_processes
            .get(&alert.hostname)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        let by_pid: HashMap<u32, &ProcessNode> = procs.iter().map(|p| (p.pid, p)).collect();
        let mut chain = Vec::new();
        let mut cur_pid = alert.pid;

        for _ in 0..16 {
            if cur_pid == 0 {
                break;
            }
            if let Some(node) = by_pid.get(&cur_pid) {
                chain.push((*node).clone());
                if node.ppid == cur_pid || node.ppid == 0 {
                    break;
                }
                cur_pid = node.ppid;
            } else {
                if chain.is_empty() {
                    chain.push(ProcessNode {
                        pid: alert.pid,
                        ppid: 1,
                        name: alert.binary_path.clone(),
                    });
                }
                break;
            }
        }
        chain.reverse();
        chain
    }
}
