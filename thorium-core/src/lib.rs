#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

#[cfg(feature = "pqc")]
pub mod pqc;
pub mod rules;
pub mod scoring;
pub mod telemetry;
pub mod zta;

pub use rules::{default_detection_rules, evaluate_event};
pub use scoring::{
    severity_from_score, PreIncidentWarning, ThreatScoreFactor, ThreatScoreInput,
    ThreatScoreReport, ThreatScorer,
};
pub use zta::{
    zta_action_for_score, HostTrustScore, TwinPredictedImpact, TwinSimulationRequest,
    TwinSimulationResult, ZtaPolicyAction,
};
pub use telemetry::{
    AlertStatus, DetectionRule, DiagnosticAction, EarlyWarningAdvisory, EwsResponseTier,
    EwsStatus, HostInventorySnapshot, ListeningPort, LiveResponseAck, LiveResponseCommand,
    PostureCheck, Severity, SiemCategory, SiemTelemetryEvent, SoftwarePackage, TlpLevel,
    XdrAlertRecord, ZkProofRecord,
};

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Supported zero-knowledge proof systems.
/// v1 uses `Sp1Groth16`; `WinterfellStark` is reserved for Project 2 (PQC migration).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProofSystem {
    Sp1Groth16,
    WinterfellStark,
    MockGroth16,
}

/// A rule from the on-chain Behavior / Blocking Rules Registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BehaviorRule {
    pub pattern_id: u32,
    pub name: String,
    /// Required behavior flags/tags that must be present in the evidence to trigger this rule.
    pub required_syscalls: Vec<String>,
    /// Optional known-malicious binary hash (if matching by binary hash directly).
    pub expected_binary_sha256: Option<[u8; 32]>,
}

/// Sensitive host-side behavioral evidence collected by `thorium-agent`.
/// Private fields (e.g., `hostname`, `username`, `binary_path`, `remote_ips`) are
/// hashed into `evidence_commitment` inside the zkVM and NEVER published on-chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BehavioralEvidence {
    pub binary_sha256: [u8; 32],
    pub behavior_pattern_id: u32,
    pub observed_syscalls: Vec<String>,
    pub timestamp_unix: u64,
    /// Sensitive operational metadata kept private inside the zk proof.
    pub hostname: String,
    pub binary_path: String,
    pub remote_ips: Vec<String>,
    /// Agent identity & Ed25519 signature over the evidence payload.
    pub agent_pubkey: [u8; 32],
    pub signature: Vec<u8>,
}

/// Public outputs committed by the zk proof and verified on Sui.
/// Contains zero sensitive operational details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicAttestation {
    pub binary_sha256: [u8; 32],
    pub behavior_pattern_id: u32,
    /// SHA-256 commitment over the full private evidence (prevents tampering without leaking data).
    pub evidence_commitment: [u8; 32],
    /// Deterministic nullifier derived from (binary_sha256, behavior_pattern_id, agent_pubkey)
    /// to prevent replay while preserving agent anonymity on-chain.
    pub nullifier: [u8; 32],
    /// Bitmask of anonymized behavioral capabilities (PROC_EXEC, NET_EGRESS, MEM_INJECT, FILE_ACCESS, KMOD_LOAD).
    pub capability_bitmask: u32,
    /// Coarse 24-hour UTC day bucket (`timestamp_unix / 86400`) to prevent timing correlation.
    pub epoch_day: u32,
}

/// Complete anonymized threat-intel report produced alongside `PublicAttestation`
/// (safe for public sharing: contains no hostname, path, private IPs, or raw syscall args).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnonymizedThreatReport {
    pub attestation: PublicAttestation,
    pub anonymized_syscalls: Vec<String>,
    pub public_actor_ips: Vec<String>,
}

impl PublicAttestation {
    /// Serializes the public inputs into a fixed 108-byte canonical buffer
    /// (32 + 4 + 32 + 32 + 4 + 4 bytes, big-endian u32) for zkVM `commit_slice` and Sui `sui::groth16`.
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(108);
        out.extend_from_slice(&self.binary_sha256);
        out.extend_from_slice(&self.behavior_pattern_id.to_be_bytes());
        out.extend_from_slice(&self.evidence_commitment);
        out.extend_from_slice(&self.nullifier);
        out.extend_from_slice(&self.capability_bitmask.to_be_bytes());
        out.extend_from_slice(&self.epoch_day.to_be_bytes());
        out
    }

    /// Parses a 108-byte canonical buffer back into `PublicAttestation`.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, AttestationError> {
        if bytes.len() != 108 {
            return Err(AttestationError::InvalidPublicInputsLength(bytes.len()));
        }
        let mut binary_sha256 = [0u8; 32];
        binary_sha256.copy_from_slice(&bytes[0..32]);

        let behavior_pattern_id = u32::from_be_bytes([bytes[32], bytes[33], bytes[34], bytes[35]]);

        let mut evidence_commitment = [0u8; 32];
        evidence_commitment.copy_from_slice(&bytes[36..68]);

        let mut nullifier = [0u8; 32];
        nullifier.copy_from_slice(&bytes[68..100]);

        let capability_bitmask = u32::from_be_bytes([bytes[100], bytes[101], bytes[102], bytes[103]]);
        let epoch_day = u32::from_be_bytes([bytes[104], bytes[105], bytes[106], bytes[107]]);

        Ok(Self {
            binary_sha256,
            behavior_pattern_id,
            evidence_commitment,
            nullifier,
            capability_bitmask,
            epoch_day,
        })
    }
}

/// Complete proof artifact produced by a `ProofBackend`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofBundle {
    pub system: ProofSystem,
    pub attestation: PublicAttestation,
    pub proof_bytes: Vec<u8>,
    pub vk_bytes: Vec<u8>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AttestationError {
    #[error("pattern_id mismatch: evidence has {evidence}, rule has {rule}")]
    PatternIdMismatch { evidence: u32, rule: u32 },
    #[error("binary hash does not match rule expectation")]
    BinaryHashMismatch,
    #[error("required syscall `{0}` not observed in evidence")]
    MissingRequiredSyscall(String),
    #[error("invalid public inputs length: expected 108 bytes, got {0}")]
    InvalidPublicInputsLength(usize),
}

/// Modular trait for zk proof generation and verification.
/// Allows swapping SP1 Groth16 (v1) for Winterfell STARKs (Project 2) without
/// changing evidence collection, fleet management, or prover orchestration.
pub trait ProofBackend: Send + Sync {
    fn system(&self) -> ProofSystem;
    fn verifying_key(&self) -> anyhow::Result<Vec<u8>>;
    fn prove(&self, evidence: &BehavioralEvidence, rule: &BehaviorRule) -> anyhow::Result<ProofBundle>;
    fn verify(&self, bundle: &ProofBundle) -> anyhow::Result<bool>;
}

/// Computes a 32-bit capability bitmask from anonymized syscalls.
pub fn capability_bitmask(syscalls: &[String]) -> u32 {
    let mut mask = 0u32;
    for tag in behavior_tags(syscalls) {
        match tag {
            "PROC_EXEC" => mask |= 1 << 0,
            "NET_EGRESS" => mask |= 1 << 1,
            "MEM_INJECT" => mask |= 1 << 2,
            "FILE_ACCESS" => mask |= 1 << 3,
            "KMOD_LOAD" => mask |= 1 << 4,
            _ => {}
        }
    }
    mask
}

/// Deterministic, `no_std`-compatible verification, anonymization, and attestation.
/// Runs identically inside the SP1 RISC-V guest circuit and in native unit tests.
pub fn attest_and_anonymize(
    evidence: &BehavioralEvidence,
    rule: &BehaviorRule,
) -> Result<AnonymizedThreatReport, AttestationError> {
    if evidence.behavior_pattern_id != rule.pattern_id {
        return Err(AttestationError::PatternIdMismatch {
            evidence: evidence.behavior_pattern_id,
            rule: rule.pattern_id,
        });
    }

    if let Some(expected_hash) = rule.expected_binary_sha256 {
        if evidence.binary_sha256 != expected_hash {
            return Err(AttestationError::BinaryHashMismatch);
        }
    }

    let anonymized_syscalls = anonymize_syscalls(&evidence.observed_syscalls);
    for req in &rule.required_syscalls {
        let req_norm = req.split(['(', ':', ' ', '\t']).next().unwrap_or(req).trim().to_ascii_lowercase();
        if !anonymized_syscalls.iter().any(|s| s == &req_norm) {
            return Err(AttestationError::MissingRequiredSyscall(req.clone()));
        }
    }

    let public_actor_ips = filter_public_remote_ips(&evidence.remote_ips);
    let capability_bitmask = capability_bitmask(&evidence.observed_syscalls);
    let epoch_day = (evidence.timestamp_unix / 86_400) as u32;

    // Commitment over private operational details + binary + timestamp
    let mut commit_hasher = Sha256::new();
    commit_hasher.update(b"THORIUM_EVIDENCE_COMMIT_V2");
    commit_hasher.update(evidence.binary_sha256);
    commit_hasher.update(evidence.behavior_pattern_id.to_be_bytes());
    commit_hasher.update(evidence.timestamp_unix.to_be_bytes());
    commit_hasher.update(evidence.hostname.as_bytes());
    commit_hasher.update(b"|");
    commit_hasher.update(evidence.binary_path.as_bytes());
    for ip in &evidence.remote_ips {
        commit_hasher.update(b"|");
        commit_hasher.update(ip.as_bytes());
    }
    let evidence_commitment: [u8; 32] = commit_hasher.finalize().into();

    // Anonymous nullifier (does not expose agent_pubkey directly on-chain)
    let mut nullifier_hasher = Sha256::new();
    nullifier_hasher.update(b"THORIUM_NULLIFIER_V1");
    nullifier_hasher.update(evidence.binary_sha256);
    nullifier_hasher.update(evidence.behavior_pattern_id.to_be_bytes());
    nullifier_hasher.update(evidence.agent_pubkey);
    let nullifier: [u8; 32] = nullifier_hasher.finalize().into();

    Ok(AnonymizedThreatReport {
        attestation: PublicAttestation {
            binary_sha256: evidence.binary_sha256,
            behavior_pattern_id: evidence.behavior_pattern_id,
            evidence_commitment,
            nullifier,
            capability_bitmask,
            epoch_day,
        },
        anonymized_syscalls,
        public_actor_ips,
    })
}

pub fn evaluate_and_attest(
    evidence: &BehavioralEvidence,
    rule: &BehaviorRule,
) -> Result<PublicAttestation, AttestationError> {
    attest_and_anonymize(evidence, rule).map(|r| r.attestation)
}

/// Canonical signing payload for `BehavioralEvidence` Ed25519 verification.
pub fn evidence_signing_payload(evidence: &BehavioralEvidence) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(b"THORIUM_SIG_V1");
    hasher.update(evidence.binary_sha256);
    hasher.update(evidence.behavior_pattern_id.to_be_bytes());
    hasher.update(evidence.timestamp_unix.to_be_bytes());
    hasher.update(evidence.agent_pubkey);
    hasher.finalize().to_vec()
}

#[cfg(all(feature = "std", feature = "ed25519-dalek"))]
pub fn verify_evidence_signature(evidence: &BehavioralEvidence) -> bool {
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};

    let Ok(vk) = VerifyingKey::from_bytes(&evidence.agent_pubkey) else {
        return false;
    };
    let Ok(sig_bytes): Result<[u8; 64], _> = evidence.signature.as_slice().try_into() else {
        return false;
    };
    let sig = Signature::from_bytes(&sig_bytes);
    let payload = evidence_signing_payload(evidence);
    vk.verify(&payload, &sig).is_ok()
}

/// Anonymizes observed syscalls for safe public/on-chain threat-intel sharing:
/// 1. Strips any arguments, paths, or IPs (`"connect(10.0.0.5:4444)"` -> `"connect"`).
/// 2. Normalizes to lowercase ASCII identifiers, deduplicates, and sorts alphabetically
///    to remove temporal/order fingerprinting.
pub fn anonymize_syscalls(syscalls: &[String]) -> Vec<String> {
    let mut out: Vec<String> = syscalls
        .iter()
        .filter_map(|s| {
            let base = s.split(['(', ':', ' ', '\t']).next()?.trim();
            if base.is_empty() {
                return None;
            }
            Some(base.to_ascii_lowercase())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Maps anonymized syscalls to coarse MITRE-aligned behavioral capability tags.
pub fn behavior_tags(syscalls: &[String]) -> Vec<&'static str> {
    let anon = anonymize_syscalls(syscalls);
    let mut tags = Vec::new();
    let has = |name: &str| anon.iter().any(|s| s == name);

    if has("execve") || has("execveat") {
        tags.push("PROC_EXEC");
    }
    if has("connect") || has("socket") || has("sendto") {
        tags.push("NET_EGRESS");
    }
    if has("ptrace") || has("process_vm_writev") {
        tags.push("MEM_INJECT");
    }
    if has("openat") || has("open") || has("write") || has("unlink") {
        tags.push("FILE_ACCESS");
    }
    if has("init_module") || has("finit_module") {
        tags.push("KMOD_LOAD");
    }
    tags
}

/// Filters `remote_ips` to only public, globally routable actor IPs safe for
/// threat-intelligence sharing (stripping RFC1918, loopback, link-local, CGNAT, and IPv6 ULA).
pub fn filter_public_remote_ips(ips: &[String]) -> Vec<String> {
    use core::net::IpAddr;
    let mut out: Vec<String> = ips
        .iter()
        .filter_map(|raw| {
            let trimmed = raw.trim();
            let ip: IpAddr = trimmed.parse().ok()?;
            let is_private_or_local = match ip {
                IpAddr::V4(v4) => {
                    let [a, b, ..] = v4.octets();
                    v4.is_private()
                        || v4.is_loopback()
                        || v4.is_link_local()
                        || v4.is_unspecified()
                        || v4.is_broadcast()
                        || (a == 100 && (64..=127).contains(&b)) // CGNAT 100.64.0.0/10
                }
                IpAddr::V6(v6) => {
                    v6.is_loopback()
                        || v6.is_unspecified()
                        || (v6.segments()[0] & 0xfe00) == 0xfc00 // ULA fc00::/7
                        || (v6.segments()[0] & 0xffc0) == 0xfe80 // Link-local fe80::/10
                }
            };
            if is_private_or_local {
                None
            } else {
                Some(ip.to_string())
            }
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_evidence() -> BehavioralEvidence {
        BehavioralEvidence {
            binary_sha256: [0xAA; 32],
            behavior_pattern_id: 7,
            observed_syscalls: alloc::vec!["execve".into(), "connect".into(), "ptrace".into()],
            timestamp_unix: 1_763_000_000,
            hostname: "prod-web-01".into(),
            binary_path: "/tmp/.hidden/dropper".into(),
            remote_ips: alloc::vec!["198.51.100.42".into()],
            agent_pubkey: [0x11; 32],
            signature: alloc::vec![0u8; 64],
        }
    }

    fn sample_rule() -> BehaviorRule {
        BehaviorRule {
            pattern_id: 7,
            name: "Hidden Dropper + Ptrace".into(),
            required_syscalls: alloc::vec!["execve".into(), "ptrace".into()],
            expected_binary_sha256: None,
        }
    }

    #[test]
    fn attestation_succeeds_and_roundtrips_canonical_bytes() {
        let ev = sample_evidence();
        let rule = sample_rule();
        let att = evaluate_and_attest(&ev, &rule).expect("should attest");
        assert_eq!(att.binary_sha256, [0xAA; 32]);
        assert_eq!(att.behavior_pattern_id, 7);

        let bytes = att.to_canonical_bytes();
        assert_eq!(bytes.len(), 108);
        let decoded = PublicAttestation::from_canonical_bytes(&bytes).expect("roundtrip");
        assert_eq!(att, decoded);
        assert!(att.capability_bitmask != 0);
        assert_eq!(att.epoch_day, (1_763_000_000 / 86_400) as u32);
    }

    #[test]
    fn missing_syscall_is_rejected() {
        let mut ev = sample_evidence();
        ev.observed_syscalls = alloc::vec!["execve".into()];
        let err = evaluate_and_attest(&ev, &sample_rule()).unwrap_err();
        assert_eq!(err, AttestationError::MissingRequiredSyscall("ptrace".into()));
    }

    #[test]
    fn binary_hash_mismatch_is_rejected() {
        let ev = sample_evidence();
        let mut rule = sample_rule();
        rule.expected_binary_sha256 = Some([0xBB; 32]);
        let err = evaluate_and_attest(&ev, &rule).unwrap_err();
        assert_eq!(err, AttestationError::BinaryHashMismatch);
    }

    #[test]
    fn ed25519_evidence_signature_roundtrip() {
        use ed25519_dalek::{Signer, SigningKey};

        let signing_key = SigningKey::from_bytes(&[0x33; 32]);
        let mut ev = sample_evidence();
        ev.agent_pubkey = signing_key.verifying_key().to_bytes();
        let payload = evidence_signing_payload(&ev);
        ev.signature = signing_key.sign(&payload).to_bytes().to_vec();

        assert!(verify_evidence_signature(&ev));

        // Tamper with timestamp
        ev.timestamp_unix += 1;
        assert!(!verify_evidence_signature(&ev));
    }

    #[test]
    fn anonymize_syscalls_strips_arguments_sorts_and_dedups() {
        let raw = alloc::vec![
            "connect(10.0.1.5:4444)".into(),
            "openat(/home/alice/secret.key)".into(),
            "execve /tmp/dropper".into(),
            "connect(198.51.100.2:80)".into(),
            "ptrace".into(),
        ];
        let anon = anonymize_syscalls(&raw);
        assert_eq!(anon, alloc::vec!["connect", "execve", "openat", "ptrace"]);
        let tags = behavior_tags(&raw);
        assert_eq!(tags, alloc::vec!["PROC_EXEC", "NET_EGRESS", "MEM_INJECT", "FILE_ACCESS"]);
    }

    #[test]
    fn filter_public_remote_ips_keeps_external_and_drops_internal() {
        let ips = alloc::vec![
            "10.0.1.5".into(),
            "192.168.122.31".into(),
            "172.16.0.10".into(),
            "127.0.0.1".into(),
            "100.64.1.2".into(),
            "198.51.100.42".into(),
            "45.12.33.2".into(),
            "198.51.100.42".into(),
        ];
        assert_eq!(
            filter_public_remote_ips(&ips),
            alloc::vec!["198.51.100.42", "45.12.33.2"]
        );
    }

    #[test]
    fn attest_and_anonymize_redacts_private_ips_and_syscall_args() {
        let mut ev = sample_evidence();
        ev.observed_syscalls = alloc::vec![
            "execve /tmp/.hidden/dropper".into(),
            "connect(10.0.1.5:4444)".into(),
            "ptrace".into(),
        ];
        ev.remote_ips = alloc::vec!["192.168.122.31".into(), "198.51.100.42".into()];

        let report = attest_and_anonymize(&ev, &sample_rule()).expect("should anonymize and attest");
        assert_eq!(report.anonymized_syscalls, alloc::vec!["connect", "execve", "ptrace"]);
        assert_eq!(report.public_actor_ips, alloc::vec!["198.51.100.42"]);
        assert_eq!(report.attestation.to_canonical_bytes().len(), 108);
    }

    #[test]
    fn canonical_bytes_rejects_wrong_lengths_and_pattern_mismatch() {
        assert_eq!(
            PublicAttestation::from_canonical_bytes(&[0u8; 100]).unwrap_err(),
            AttestationError::InvalidPublicInputsLength(100)
        );
        assert_eq!(
            PublicAttestation::from_canonical_bytes(&[0u8; 120]).unwrap_err(),
            AttestationError::InvalidPublicInputsLength(120)
        );
        let ev = sample_evidence();
        let mut rule = sample_rule();
        rule.pattern_id = 99;
        assert_eq!(
            evaluate_and_attest(&ev, &rule).unwrap_err(),
            AttestationError::PatternIdMismatch { evidence: 7, rule: 99 }
        );
    }
}
