use alloc::string::String;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

use crate::telemetry::{Severity, SiemTelemetryEvent};

/// A single explainable signal contributing to a pre-incident threat score.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreatScoreFactor {
    pub code: String,
    pub weight: u8,
    pub summary: String,
}

/// Normalized host + event context passed to any [`ThreatScorer`] implementation.
#[derive(Debug, Clone)]
pub struct ThreatScoreInput<'a> {
    pub event: &'a SiemTelemetryEvent,
    pub parent_name: Option<&'a str>,
    pub is_rare_lineage: bool,
    pub capability_bitmask: u32,
    pub critical_cve_count: usize,
    pub exposed_port_count: usize,
}

/// Output produced by a [`ThreatScorer`] for a single event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreatScoreReport {
    pub score: u8,
    pub severity: Severity,
    pub model: String,
    pub factors: Vec<ThreatScoreFactor>,
}

/// Actionable pre-incident warning surfaced in the control plane and SOC Console.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreIncidentWarning {
    pub id: String,
    pub timestamp_unix: u64,
    pub hostname: String,
    pub binary_path: String,
    pub binary_sha256: String,
    pub pid: u32,
    pub ppid: u32,
    pub score: u8,
    pub severity: Severity,
    pub model: String,
    pub summary: String,
    pub factors: Vec<ThreatScoreFactor>,
}

/// Pluggable threat scoring interface (FR-ITDS-01) supporting both zero-dependency
/// statistical baselines and external ML/AI sidecars.
pub trait ThreatScorer: Send + Sync {
    fn name(&self) -> &str;
    fn score(&self, input: &ThreatScoreInput<'_>) -> ThreatScoreReport;
}

/// Maps a 0–100 anomaly score to a canonical [`Severity`].
pub fn severity_from_score(score: u8) -> Severity {
    match score {
        80..=100 => Severity::Critical,
        60..=79 => Severity::High,
        40..=59 => Severity::Medium,
        20..=39 => Severity::Low,
        _ => Severity::Info,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_from_score_maps_expected_bands() {
        assert_eq!(severity_from_score(0), Severity::Info);
        assert_eq!(severity_from_score(25), Severity::Low);
        assert_eq!(severity_from_score(45), Severity::Medium);
        assert_eq!(severity_from_score(65), Severity::High);
        assert_eq!(severity_from_score(85), Severity::Critical);
    }
}
