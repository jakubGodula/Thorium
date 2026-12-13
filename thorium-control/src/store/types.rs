use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thorium_core::{
    default_detection_rules, DetectionRule, EarlyWarningAdvisory, EwsResponseTier,
    HostInventorySnapshot, LiveResponseAck, LiveResponseCommand, PreIncidentWarning,
    XdrAlertRecord, ZkProofRecord,
};

pub const PERM_VIEW_TELEMETRY: u32 = 0x01;
pub const PERM_ADD_NOTES: u32 = 0x02;
pub const PERM_TRIAGE_CASES: u32 = 0x04;
pub const PERM_LIVE_RESPONSE: u32 = 0x08;
pub const PERM_MANAGE_DETECTION: u32 = 0x10;
pub const PERM_MANAGE_FLEET: u32 = 0x20;
pub const PERM_MANAGE_USERS: u32 = 0x40;
pub const PERM_MANAGE_ADMINS: u32 = 0x80;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgGroupPolicy {
    pub group_id: u64,
    pub name: String,
    pub anonymized_only: bool,
    pub permissions_bitmask: u32,
    pub is_system: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgMember {
    pub account: String,
    #[serde(default)]
    pub alias: String,
    pub group_id: u64,
    pub added_by: String,
    pub joined_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgMemberInvite {
    pub token: String,
    pub invite_hash_hex: String,
    pub org_id: String,
    pub org_name: String,
    pub group_id: u64,
    pub group_name: String,
    pub anonymized_only: bool,
    pub created_unix: u64,
    pub expires_unix: u64,
    pub redeemed_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgRecord {
    pub org_id: String,
    pub name: String,
    pub owner: String,
    #[serde(default)]
    pub admins: Vec<String>,
    #[serde(default = "default_org_groups")]
    pub groups: Vec<OrgGroupPolicy>,
    #[serde(default)]
    pub members: Vec<OrgMember>,
    pub salt_hex: String,
    pub created_unix: u64,
}

pub fn default_org_groups() -> Vec<OrgGroupPolicy> {
    vec![
        OrgGroupPolicy {
            group_id: 1,
            name: "Org Admins".into(),
            anonymized_only: false,
            permissions_bitmask: 0x7F,
            is_system: true,
        },
        OrgGroupPolicy {
            group_id: 2,
            name: "SOC Responders".into(),
            anonymized_only: false,
            permissions_bitmask: 0x1F,
            is_system: true,
        },
        OrgGroupPolicy {
            group_id: 3,
            name: "Internal Analysts".into(),
            anonymized_only: false,
            permissions_bitmask: 0x07,
            is_system: true,
        },
        OrgGroupPolicy {
            group_id: 4,
            name: "Community Investigators".into(),
            anonymized_only: true,
            permissions_bitmask: 0x03,
            is_system: true,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybookRule {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub action_summary: String,
    pub auto_isolate: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseLogEntry {
    pub timestamp_unix: u64,
    pub actor: String,
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessNode {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrgInviteToken {
    pub token: String,
    #[serde(default)]
    pub invite_hash_hex: String,
    pub org_id: String,
    pub org_name: String,
    pub owner_address: String,
    pub package_id: String,
    pub created_unix: u64,
    pub expires_unix: u64,
    pub redeemed_by_host: Option<String>,
    pub redeemed_sui_address: Option<String>,
    pub bonded_on_chain: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: String,
    pub timestamp_unix: u64,
    pub org_id: String,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlPlaneState {
    pub endpoints: HashMap<String, HostInventorySnapshot>,
    pub alerts: Vec<XdrAlertRecord>,
    pub rules: Vec<DetectionRule>,
    #[serde(default = "default_playbooks")]
    pub playbooks: Vec<PlaybookRule>,
    pub pending_commands: HashMap<String, Vec<LiveResponseCommand>>,
    pub command_acks: Vec<LiveResponseAck>,
    #[serde(default)]
    pub zk_proofs: Vec<ZkProofRecord>,
    #[serde(default)]
    pub case_logs: HashMap<String, Vec<CaseLogEntry>>,
    #[serde(default)]
    pub latest_processes: HashMap<String, Vec<ProcessNode>>,
    #[serde(default)]
    pub cve_cache: HashMap<String, (String, String)>,
    #[serde(default)]
    pub org_invites: Vec<OrgInviteToken>,
    #[serde(default)]
    pub enrolled_hosts: HashMap<String, String>,
    #[serde(default)]
    pub orgs: HashMap<String, OrgRecord>,
    #[serde(default)]
    pub member_invites: Vec<OrgMemberInvite>,
    #[serde(default)]
    pub audit_log: Vec<AuditEntry>,
    #[serde(default)]
    pub ews_advisories: Vec<EarlyWarningAdvisory>,
    #[serde(default = "default_ews_response_tier")]
    pub ews_response_tier: EwsResponseTier,
    #[serde(default)]
    pub pre_incident_warnings: Vec<PreIncidentWarning>,
    #[serde(default)]
    pub lineage_baselines: HashMap<String, Vec<String>>,
    #[serde(default = "default_zta_threshold")]
    pub zta_trust_threshold: u8,
    #[serde(default)]
    pub zta_auto_enforce: bool,
    #[serde(skip)]
    pub auth_challenges: HashMap<String, (String, u64)>,
    #[serde(skip)]
    pub auth_sessions: HashMap<String, (String, u64)>,
}

fn default_ews_response_tier() -> EwsResponseTier {
    EwsResponseTier::AutoBlockVerified
}

fn default_zta_threshold() -> u8 {
    50
}

fn default_playbooks() -> Vec<PlaybookRule> {
    vec![
        PlaybookRule {
            id: "PB-01".to_string(),
            name: "Auto-Isolate Critical eBPF Block".to_string(),
            trigger: "severity == critical".to_string(),
            action_summary: "Isolate Host (eBPF/WFP/PF)".to_string(),
            auto_isolate: true,
            enabled: false,
        },
        PlaybookRule {
            id: "PB-02".to_string(),
            name: "Notify SOC on High/Critical Alert".to_string(),
            trigger: "severity >= high".to_string(),
            action_summary: "Log Audit + Flag Incident".to_string(),
            auto_isolate: false,
            enabled: true,
        },
    ]
}

impl Default for ControlPlaneState {
    fn default() -> Self {
        Self {
            endpoints: HashMap::new(),
            alerts: Vec::new(),
            rules: default_detection_rules(),
            playbooks: default_playbooks(),
            pending_commands: HashMap::new(),
            command_acks: Vec::new(),
            zk_proofs: Vec::new(),
            case_logs: HashMap::new(),
            latest_processes: HashMap::new(),
            cve_cache: HashMap::new(),
            org_invites: Vec::new(),
            enrolled_hosts: HashMap::new(),
            orgs: HashMap::new(),
            member_invites: Vec::new(),
            audit_log: Vec::new(),
            ews_advisories: Vec::new(),
            ews_response_tier: default_ews_response_tier(),
            pre_incident_warnings: Vec::new(),
            lineage_baselines: HashMap::new(),
            zta_trust_threshold: default_zta_threshold(),
            zta_auto_enforce: false,
            auth_challenges: HashMap::new(),
            auth_sessions: HashMap::new(),
        }
    }
}
