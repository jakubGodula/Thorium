use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiemCategory {
    Process,
    Network,
    Auth,
    File,
    EbpfBlock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertStatus {
    Open,
    Investigating,
    Resolved,
    Suppressed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftwarePackage {
    pub name: String,
    pub version: String,
    pub manager: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListeningPort {
    pub protocol: String,
    pub local_addr: String,
    pub port: u16,
    pub process_name: String,
    pub pid: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostureCheck {
    pub id: String,
    pub name: String,
    pub framework: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostInventorySnapshot {
    pub hostname: String,
    pub agent_id: String,
    #[serde(default)]
    pub sui_address: String,
    #[serde(default)]
    pub org_id: Option<String>,
    pub os: String,
    pub distro: String,
    pub kernel: String,
    pub arch: String,
    pub ip: String,
    pub cpu_count: u32,
    pub memory_mb: u64,
    pub disk_total_gb: u64,
    pub disk_free_gb: u64,
    pub engine: String,
    pub ebpf_active: bool,
    pub isolated: bool,
    pub agent_version: String,
    pub prover_mode: String,
    pub packages: Vec<SoftwarePackage>,
    pub listening_ports: Vec<ListeningPort>,
    pub posture_checks: Vec<PostureCheck>,
    pub timestamp_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiemTelemetryEvent {
    pub id: String,
    pub timestamp_unix: u64,
    pub hostname: String,
    pub category: SiemCategory,
    pub severity: Severity,
    pub action: String,
    pub actor: String,
    pub binary_path: String,
    pub binary_sha256: String,
    pub pid: u32,
    pub ppid: u32,
    pub summary: String,
    pub raw_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectionRule {
    pub id: String,
    pub name: String,
    pub description: String,
    pub mitre: String,
    pub engine: String,
    pub severity: Severity,
    pub category: Option<SiemCategory>,
    pub path_contains: Option<String>,
    pub action_equals: Option<String>,
    pub summary_contains: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XdrAlertRecord {
    pub id: String,
    pub rule_id: String,
    pub timestamp_unix: u64,
    pub title: String,
    pub mitre: String,
    pub hostname: String,
    pub source_ip: String,
    pub binary_sha256: String,
    pub binary_path: String,
    pub pid: u32,
    pub severity: Severity,
    pub action: String,
    pub zk_status: String,
    pub status: AlertStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticAction {
    Ps,
    Sockets,
    Disk,
    KernelLsm,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveResponseCommand {
    IsolateHost { command_id: String, isolate: bool },
    KillProcess { command_id: String, pid: u32 },
    BanHash { command_id: String, sha256_hex: String },
    CollectInventory { command_id: String },
    RunDiagnostic { command_id: String, action: DiagnosticAction },
    QuarantineFile { command_id: String, path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveResponseAck {
    pub command_id: String,
    pub hostname: String,
    pub success: bool,
    pub message: String,
    pub timestamp_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZkProofRecord {
    pub id: String,
    pub timestamp_unix: u64,
    pub hostname: String,
    pub prover_endpoint: String,
    pub binary_sha256_hex: String,
    pub behavior_pattern_id: u32,
    pub curve_id: u8,
    pub status: String,
    pub verifying_key_hex: String,
    pub public_inputs_hex: String,
    pub proof_points_hex: String,
}

/// Traffic Light Protocol (TLP 2.0) classification for dual-use threat sharing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlpLevel {
    Clear,
    Green,
    Amber,
    AmberStrict,
    Red,
}

impl TlpLevel {
    pub fn as_label(&self) -> &'static str {
        match self {
            TlpLevel::Clear => "TLP:CLEAR",
            TlpLevel::Green => "TLP:GREEN",
            TlpLevel::Amber => "TLP:AMBER",
            TlpLevel::AmberStrict => "TLP:AMBER+STRICT",
            TlpLevel::Red => "TLP:RED",
        }
    }

    pub fn stix_marking_id(&self) -> &'static str {
        match self {
            TlpLevel::Clear => "marking-definition--94868c89-83c2-464b-929b-a1a8aa3c8487",
            TlpLevel::Green => "marking-definition--bab4a63c-aed9-4cf5-a766-dfca5abac2bb",
            TlpLevel::Amber => "marking-definition--55d920b0-5e8b-4f79-9ee9-91f868d9b421",
            TlpLevel::AmberStrict => "marking-definition--939a9414-2ddd-4d32-a0cd-375ea402b003",
            TlpLevel::Red => "marking-definition--e828b379-4e03-4974-9ac4-e53a884c97c8",
        }
    }
}

/// Per-organization EWS automation policy tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EwsResponseTier {
    MonitorOnly,
    QuarantineOnConfirm,
    AutoBlockVerified,
}

/// Lifecycle state of an Early Warning Advisory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EwsStatus {
    Active,
    Broadcasted,
    Mitigated,
    Dismissed,
}

/// Cross-host / cross-organization Early Warning Advisory emitted by the EWS correlator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EarlyWarningAdvisory {
    pub id: String,
    pub created_unix: u64,
    pub updated_unix: u64,
    pub epoch_day: u32,
    pub title: String,
    pub summary: String,
    pub binary_sha256: String,
    pub mitre: String,
    pub severity: Severity,
    pub tlp: TlpLevel,
    pub confidence: u8,
    pub response_tier: EwsResponseTier,
    pub status: EwsStatus,
    pub zk_verified: bool,
    pub affected_host_count: u32,
    pub affected_org_count: u32,
    pub trigger_rule_ids: Vec<String>,
    pub affected_cves: Vec<String>,
    pub recommended_action: String,
    pub immunized_hosts: Vec<String>,
    pub detection_to_advisory_ms: u64,
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

impl EarlyWarningAdvisory {
    /// Serializes this advisory into a STIX 2.1 Bundle JSON document with TLP 2.0 marking
    /// and a `x-thorium-ews-advisory` extension block (GDPR-safe: contains no hostnames or PII).
    pub fn to_stix_bundle_json(&self) -> String {
        let slug: String = self
            .id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let pattern = if self.binary_sha256.len() == 64 {
            format!("[file:hashes.'SHA-256' = '{}']", self.binary_sha256)
        } else {
            format!("[x-thorium-rule:mitre_id = '{}']", json_escape(&self.mitre))
        };
        let rules_json: Vec<String> = self
            .trigger_rule_ids
            .iter()
            .map(|r| format!("\"{}\"", json_escape(r)))
            .collect();
        let cves_json: Vec<String> = self
            .affected_cves
            .iter()
            .map(|c| format!("\"{}\"", json_escape(c)))
            .collect();
        format!(
            concat!(
                "{{\"type\":\"bundle\",\"id\":\"bundle--thorium-{slug}\",\"spec_version\":\"2.1\",",
                "\"objects\":[",
                "{{\"type\":\"indicator\",\"spec_version\":\"2.1\",\"id\":\"indicator--thorium-{slug}\",",
                "\"created_unix\":{created},\"modified_unix\":{updated},",
                "\"name\":\"{title}\",\"description\":\"{summary}\",",
                "\"indicator_types\":[\"malicious-activity\",\"anomalous-activity\"],",
                "\"pattern\":\"{pattern}\",\"pattern_type\":\"stix\",",
                "\"confidence\":{confidence},",
                "\"object_marking_refs\":[\"{tlp_ref}\"],",
                "\"labels\":[\"{tlp_label}\",\"mitre:{mitre}\"],",
                "\"x_thorium_ews\":{{",
                "\"advisory_id\":\"{id}\",",
                "\"epoch_day\":{epoch_day},",
                "\"zk_verified\":{zk_verified},",
                "\"affected_host_count\":{hosts},",
                "\"affected_org_count\":{orgs},",
                "\"immunized_host_count\":{immunized},",
                "\"detection_to_advisory_ms\":{latency_ms},",
                "\"recommended_action\":\"{action}\",",
                "\"trigger_rule_ids\":[{rules}],",
                "\"affected_cves\":[{cves}]",
                "}}}}]}}"
            ),
            slug = slug,
            created = self.created_unix,
            updated = self.updated_unix,
            title = json_escape(&self.title),
            summary = json_escape(&self.summary),
            pattern = json_escape(&pattern),
            confidence = self.confidence,
            tlp_ref = self.tlp.stix_marking_id(),
            tlp_label = self.tlp.as_label(),
            mitre = json_escape(&self.mitre),
            id = json_escape(&self.id),
            epoch_day = self.epoch_day,
            zk_verified = self.zk_verified,
            hosts = self.affected_host_count,
            orgs = self.affected_org_count,
            immunized = self.immunized_hosts.len(),
            latency_ms = self.detection_to_advisory_ms,
            action = json_escape(&self.recommended_action),
            rules = rules_json.join(","),
            cves = cves_json.join(","),
        )
    }
}

#[cfg(test)]
mod ews_tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn stix_bundle_contains_hash_pattern_and_tlp_without_pii() {
        let adv = EarlyWarningAdvisory {
            id: "EWS-20261210-deadbeef".into(),
            created_unix: 1_796_860_800,
            updated_unix: 1_796_860_802,
            epoch_day: 20797,
            title: "Cross-Org Malicious Binary Burst".into(),
            summary: "Observed across 2 organizations within 300s".into(),
            binary_sha256: "a".repeat(64),
            mitre: "T1059".into(),
            severity: Severity::Critical,
            tlp: TlpLevel::Amber,
            confidence: 92,
            response_tier: EwsResponseTier::AutoBlockVerified,
            status: EwsStatus::Broadcasted,
            zk_verified: true,
            affected_host_count: 3,
            affected_org_count: 2,
            trigger_rule_ids: vec!["THOR-001".into()],
            affected_cves: vec!["CVE-2026-0001".into()],
            recommended_action: "ban_hash".into(),
            immunized_hosts: vec!["org-b-node-01".into()],
            detection_to_advisory_ms: 14,
        };
        let stix = adv.to_stix_bundle_json();
        assert!(stix.contains("\"spec_version\":\"2.1\""));
        assert!(stix.contains("file:hashes.'SHA-256'"));
        assert!(stix.contains("TLP:AMBER"));
        assert!(stix.contains("\"zk_verified\":true"));
        assert!(!stix.contains("org-b-node-01"));
    }
}

