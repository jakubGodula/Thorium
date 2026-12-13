use alloc::string::String;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

use crate::telemetry::DetectionRule;

/// Dynamic enforcement posture recommended by continuous ZTA trust scoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZtaPolicyAction {
    Allow,
    RestrictEgress,
    IsolateHost,
}

/// Continuous endpoint trust score (0–100) computed from identity, eBPF, posture, CVEs, and alerts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostTrustScore {
    pub hostname: String,
    pub org_id: String,
    pub score: u8,
    pub threshold: u8,
    pub action: ZtaPolicyAction,
    pub ebpf_active: bool,
    pub posture_pass_pct: u8,
    pub critical_cves: usize,
    pub open_alerts: usize,
    pub open_warnings: usize,
    pub factors: Vec<String>,
    pub updated_unix: u64,
}

/// Candidate policy bundle submitted to the Digital Twin containment dry-run engine.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TwinSimulationRequest {
    #[serde(default)]
    pub candidate_ban_hashes: Vec<String>,
    #[serde(default)]
    pub candidate_rules: Vec<DetectionRule>,
    pub candidate_zta_threshold: Option<u8>,
    pub max_events: Option<usize>,
}

/// A single predicted containment impact from replaying historical telemetry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TwinPredictedImpact {
    pub hostname: String,
    pub binary_path: String,
    pub reason: String,
    pub predicted_action: String,
}

/// Dry-run output returned by `POST /api/v1/twin/simulate` before live rollout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TwinSimulationResult {
    pub events_replayed: usize,
    pub hosts_evaluated: usize,
    pub predicted_alerts: usize,
    pub predicted_blocks: usize,
    pub predicted_isolations: usize,
    pub estimated_false_positives: usize,
    pub replay_duration_ms: u64,
    pub impacts: Vec<TwinPredictedImpact>,
}

/// Determines the ZTA enforcement action for a score against an org threshold.
pub fn zta_action_for_score(score: u8, threshold: u8) -> ZtaPolicyAction {
    if score < threshold.saturating_sub(15) {
        ZtaPolicyAction::IsolateHost
    } else if score < threshold {
        ZtaPolicyAction::RestrictEgress
    } else {
        ZtaPolicyAction::Allow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zta_action_respects_threshold_bands() {
        assert_eq!(zta_action_for_score(80, 50), ZtaPolicyAction::Allow);
        assert_eq!(zta_action_for_score(45, 50), ZtaPolicyAction::RestrictEgress);
        assert_eq!(zta_action_for_score(30, 50), ZtaPolicyAction::IsolateHost);
    }
}
