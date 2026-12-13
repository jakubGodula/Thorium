use serde::{Deserialize, Serialize};
use std::time::Duration;
use thorium_core::{
    severity_from_score, PreIncidentWarning, SiemCategory, SiemTelemetryEvent, ThreatScoreFactor,
    ThreatScoreInput, ThreatScoreReport, ThreatScorer,
};
use thorium_ml::LogisticThreatScorer;

pub const PRE_INCIDENT_THRESHOLD: u8 = 45;

/// Zero-dependency statistical & behavioral baseline scorer (FR-EWS-04, FR-ITDS-01).
pub struct BaselineThreatScorer;

const SUSPICIOUS_PARENTS: &[&str] = &[
    "nginx", "apache2", "httpd", "sshd", "postgres", "mysqld", "java", "node", "php-fpm",
];

const SHELL_OR_STAGE_BINS: &[&str] = &["sh", "bash", "dash", "zsh", "curl", "wget", "nc", "python"];

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

const CAPABILITY_KEYWORDS: &[(u32, &[&str])] = &[
    (1 << 0, &["exec", "block"]),
    (1 << 1, &["connect", "socket", "outbound"]),
    (1 << 2, &["ptrace"]),
    (1 << 3, &["module", "kmod"]),
    (1 << 5, &["sudo", "setuid", "shadow"]),
];

/// Derives a behavioral capability bitmask from a telemetry event's action, path, and summary.
pub fn infer_event_capability_bitmask(ev: &SiemTelemetryEvent) -> u32 {
    let mut mask = if matches!(ev.category, SiemCategory::Network) {
        1 << 1
    } else {
        0
    };
    if ev.binary_path.starts_with("/tmp/") || ev.binary_path.starts_with("/dev/shm/") {
        mask |= 1 << 4;
    }
    let haystack = format!("{} {}", ev.action, ev.summary).to_lowercase();
    for &(bit, needles) in CAPABILITY_KEYWORDS {
        if needles.iter().any(|n| haystack.contains(n)) {
            mask |= bit;
        }
    }
    mask
}

fn score_lineage(input: &ThreatScoreInput<'_>) -> Option<ThreatScoreFactor> {
    let bin = basename(&input.event.binary_path).to_lowercase();
    let parent = input.parent_name.unwrap_or("").to_lowercase();
    let suspicious_parent = SUSPICIOUS_PARENTS.iter().any(|p| parent.contains(p));
    let stage_bin = SHELL_OR_STAGE_BINS.iter().any(|b| bin == *b)
        || input.event.binary_path.starts_with("/tmp/")
        || input.event.binary_path.starts_with("/dev/shm/");

    if suspicious_parent && stage_bin {
        return Some(ThreatScoreFactor {
            code: "LINEAGE_SUSPICIOUS_SPAWN".into(),
            weight: 35,
            summary: format!("Service parent `{parent}` spawned staging/shell binary `{bin}`"),
        });
    }
    if input.is_rare_lineage {
        return Some(ThreatScoreFactor {
            code: "LINEAGE_RARE".into(),
            weight: 20,
            summary: format!(
                "Rare ppid→pid transition (`{}` → `{bin}`) unseen in host baseline",
                if parent.is_empty() { "unknown" } else { &parent }
            ),
        });
    }
    None
}

fn score_capabilities(mask: u32) -> Option<ThreatScoreFactor> {
    let bits = mask.count_ones();
    let high_risk = (mask & ((1 << 2) | (1 << 3) | (1 << 4) | (1 << 5))) != 0;
    if high_risk && bits >= 2 {
        return Some(ThreatScoreFactor {
            code: "CAP_BITMASK_SPIKE".into(),
            weight: 35,
            summary: format!(
                "High-risk capability spike (bitmask=0x{mask:02x}, {bits} active signals)"
            ),
        });
    }
    if high_risk {
        return Some(ThreatScoreFactor {
            code: "CAP_SENSITIVE_OP".into(),
            weight: 20,
            summary: format!("Sensitive behavioral capability observed (bitmask=0x{mask:02x})"),
        });
    }
    None
}

fn score_exposure(input: &ThreatScoreInput<'_>) -> Option<ThreatScoreFactor> {
    let has_net = matches!(input.event.category, SiemCategory::Network)
        || (input.capability_bitmask & (1 << 1)) != 0;
    if input.critical_cve_count > 0 && (input.exposed_port_count > 0 || has_net) {
        return Some(ThreatScoreFactor {
            code: "EXPOSURE_CVE_PORT".into(),
            weight: 25,
            summary: format!(
                "Host exposes {} listening port(s) with {} Critical/High CVE(s) during active event",
                input.exposed_port_count, input.critical_cve_count
            ),
        });
    }
    if input.critical_cve_count > 0 {
        return Some(ThreatScoreFactor {
            code: "EXPOSURE_UNPATCHED_CVE".into(),
            weight: 10,
            summary: format!(
                "Host carries {} unpatched Critical/High CVE(s)",
                input.critical_cve_count
            ),
        });
    }
    None
}

impl ThreatScorer for BaselineThreatScorer {
    fn name(&self) -> &str {
        "statistical-baseline-v1"
    }

    fn score(&self, input: &ThreatScoreInput<'_>) -> ThreatScoreReport {
        let mut factors = Vec::new();
        if let Some(f) = score_lineage(input) {
            factors.push(f);
        }
        if let Some(f) = score_capabilities(input.capability_bitmask) {
            factors.push(f);
        }
        if let Some(f) = score_exposure(input) {
            factors.push(f);
        }

        let total: u16 = factors.iter().map(|f| u16::from(f.weight)).sum();
        let score = total.min(100) as u8;
        ThreatScoreReport {
            score,
            severity: severity_from_score(score),
            model: self.name().to_string(),
            factors,
        }
    }
}

pub fn warning_from_report(
    ev: &SiemTelemetryEvent,
    report: ThreatScoreReport,
) -> Option<PreIncidentWarning> {
    if report.score < PRE_INCIDENT_THRESHOLD || report.factors.is_empty() {
        return None;
    }
    let summary = report
        .factors
        .iter()
        .map(|f| f.summary.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    Some(PreIncidentWarning {
        id: format!("PIW-{}-{}", ev.hostname, ev.id),
        timestamp_unix: ev.timestamp_unix,
        hostname: ev.hostname.clone(),
        binary_path: ev.binary_path.clone(),
        binary_sha256: ev.binary_sha256.clone(),
        pid: ev.pid,
        ppid: ev.ppid,
        score: report.score,
        severity: report.severity,
        model: report.model,
        summary,
        factors: report.factors,
    })
}

#[derive(Serialize)]
struct SidecarScoreReq<'a> {
    hostname: &'a str,
    action: &'a str,
    binary_path: &'a str,
    summary: &'a str,
    parent_name: Option<&'a str>,
    capability_bitmask: u32,
    critical_cve_count: usize,
    exposed_port_count: usize,
}

#[derive(Deserialize)]
struct SidecarScoreResp {
    score: u8,
    model: Option<String>,
    #[serde(default)]
    factors: Vec<ThreatScoreFactor>,
}

/// Optional async HTTP sidecar adapter for external ML/ONNX models.
/// Fails open cleanly on timeout or connection error so ingestion is never blocked.
pub async fn query_ml_sidecar(
    endpoint_url: &str,
    ev: &SiemTelemetryEvent,
    parent_name: Option<&str>,
    capability_bitmask: u32,
    critical_cve_count: usize,
    exposed_port_count: usize,
) -> Option<ThreatScoreReport> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(250))
        .build()
        .ok()?;
    let req = SidecarScoreReq {
        hostname: &ev.hostname,
        action: &ev.action,
        binary_path: &ev.binary_path,
        summary: &ev.summary,
        parent_name,
        capability_bitmask,
        critical_cve_count,
        exposed_port_count,
    };
    let resp = client.post(endpoint_url).json(&req).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let parsed = resp.json::<SidecarScoreResp>().await.ok()?;
    let score = parsed.score.min(100);
    Some(ThreatScoreReport {
        score,
        severity: severity_from_score(score),
        model: parsed.model.unwrap_or_else(|| "ml-sidecar".to_string()),
        factors: parsed.factors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use thorium_core::Severity;

    fn sample_event(path: &str, action: &str, summary: &str) -> SiemTelemetryEvent {
        SiemTelemetryEvent {
            id: "ev-1".into(),
            timestamp_unix: 1_796_860_900,
            hostname: "web-01".into(),
            category: SiemCategory::Process,
            severity: Severity::Info,
            action: action.into(),
            actor: "www-data".into(),
            binary_path: path.into(),
            binary_sha256: "ab".repeat(32),
            pid: 9001,
            ppid: 120,
            summary: summary.into(),
            raw_json: "{}".into(),
        }
    }

    #[test]
    fn benign_event_scores_below_warning_threshold() {
        let ev = sample_event("/usr/bin/ls", "exec_trace", "listed /var/log");
        let mask = infer_event_capability_bitmask(&ev);
        let report = BaselineThreatScorer.score(&ThreatScoreInput {
            event: &ev,
            parent_name: Some("bash"),
            is_rare_lineage: false,
            capability_bitmask: mask,
            critical_cve_count: 0,
            exposed_port_count: 0,
        });
        assert!(report.score < PRE_INCIDENT_THRESHOLD);
        assert!(warning_from_report(&ev, report).is_none());
    }

    #[test]
    fn recon_staging_chain_emits_explainable_pre_incident_warning() {
        let ev = sample_event(
            "/tmp/stage.sh",
            "exec_trace",
            "outbound connect and ptrace check",
        );
        let mask = infer_event_capability_bitmask(&ev);
        let report = BaselineThreatScorer.score(&ThreatScoreInput {
            event: &ev,
            parent_name: Some("nginx"),
            is_rare_lineage: true,
            capability_bitmask: mask,
            critical_cve_count: 2,
            exposed_port_count: 1,
        });
        assert!(report.score >= 80);
        assert_eq!(report.severity, Severity::Critical);
        assert_eq!(report.factors.len(), 3);
        let warn = warning_from_report(&ev, report).expect("warning should be emitted");
        assert!(warn.summary.contains("nginx"));
    }

    #[tokio::test]
    async fn ml_sidecar_fails_open_when_unreachable() {
        let ev = sample_event("/tmp/x", "exec_trace", "test");
        let res = query_ml_sidecar("http://127.0.0.1:1/score", &ev, None, 0, 0, 0).await;
        assert!(res.is_none());
    }

    #[test]
    fn in_process_pure_rust_ml_scorer_evaluates_suspicious_event() {
        let ev = sample_event("/tmp/stage.sh", "exec_trace", "outbound connect and ptrace");
        let mask = infer_event_capability_bitmask(&ev);
        let report = LogisticThreatScorer::default().score(&ThreatScoreInput {
            event: &ev,
            parent_name: Some("nginx"),
            is_rare_lineage: true,
            capability_bitmask: mask,
            critical_cve_count: 2,
            exposed_port_count: 1,
        });
        assert!(report.score >= PRE_INCIDENT_THRESHOLD);
        assert_eq!(report.model, "thorium-ml-rust-logistic-v1");
    }
}
