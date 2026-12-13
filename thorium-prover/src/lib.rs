pub mod backend;
pub mod config;
pub mod server;
pub mod sui_format;

pub use config::{BackendKind, ProverConfig, ProverMode};
pub use server::{process_submission, serve, EvidenceSubmission, SubmissionResponse};
pub use sui_format::SuiGroth16Payload;

use crate::backend::MockGroth16Backend;
use anyhow::Result;
#[cfg(not(feature = "sp1"))]
use anyhow::bail;
use thorium_core::ProofBackend;

pub fn build_backend(cfg: &ProverConfig) -> Result<Box<dyn ProofBackend>> {
    match cfg.backend {
        BackendKind::Mock => Ok(Box::new(MockGroth16Backend::new())),
        BackendKind::ArkGroth16 => Ok(Box::new(
            thorium_zk_gpu::ArkGroth16Backend::setup_deterministic()?,
        )),
        BackendKind::Winterfell => Ok(Box::new(thorium_zk_gpu::pq_stark::PqStarkBackend::new())),
        BackendKind::Sp1Local | BackendKind::Sp1Cuda | BackendKind::Sp1Network => {
            #[cfg(feature = "sp1")]
            {
                let mode = match cfg.backend {
                    BackendKind::Sp1Cuda => thorium_prover_sp1::Sp1ProverTarget::Cuda,
                    BackendKind::Sp1Network => thorium_prover_sp1::Sp1ProverTarget::Network,
                    _ => thorium_prover_sp1::Sp1ProverTarget::Cpu,
                };
                let backend = thorium_prover_sp1::Sp1Groth16Backend::from_elf_path(
                    std::path::Path::new(&cfg.elf_path),
                    mode,
                )?;
                Ok(Box::new(backend))
            }
            #[cfg(not(feature = "sp1"))]
            {
                bail!(
                    "SP1 backend ({:?}) requires building `thorium-prover` with `--features sp1` (or `--features sp1-cuda` for GPU)",
                    cfg.backend
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sui_format::SuiGroth16Payload;
    use thorium_core::{BehaviorRule, BehavioralEvidence};

    #[test]
    fn mock_backend_end_to_end_prove_verify_and_format() {
        let cfg = ProverConfig::default();
        let backend = build_backend(&cfg).unwrap();

        let evidence = BehavioralEvidence {
            binary_sha256: [0x42; 32],
            behavior_pattern_id: 1,
            observed_syscalls: vec!["execve".into(), "connect".into()],
            timestamp_unix: 1_763_000_123,
            hostname: "secret-host".into(),
            binary_path: "/opt/malware".into(),
            remote_ips: vec!["203.0.113.9".into()],
            agent_pubkey: [0x99; 32],
            signature: vec![0u8; 64],
        };
        let rule = BehaviorRule {
            pattern_id: 1,
            name: "Unauthorized Outbound Exec".into(),
            required_syscalls: vec!["execve".into(), "connect".into()],
            expected_binary_sha256: None,
        };

        let bundle = backend.prove(&evidence, &rule).unwrap();
        assert!(backend.verify(&bundle).unwrap());

        let sui_payload = SuiGroth16Payload::from_bundle(&bundle);
        assert_eq!(sui_payload.public_inputs_bytes.len(), 108);
        assert_eq!(sui_payload.binary_sha256_hex, hex::encode([0x42; 32]));
    }

    #[test]
    fn ark_groth16_backend_proves_and_verifies_in_process() {
        let mut cfg = ProverConfig::default();
        cfg.backend = BackendKind::ArkGroth16;
        let backend = build_backend(&cfg).unwrap();

        let evidence = BehavioralEvidence {
            binary_sha256: [0x24; 32],
            behavior_pattern_id: 2,
            observed_syscalls: vec!["execve".into(), "connect".into()],
            timestamp_unix: 1_763_000_555,
            hostname: "enclave-node".into(),
            binary_path: "/tmp/dropper".into(),
            remote_ips: vec!["198.51.100.7".into()],
            agent_pubkey: [0x11; 32],
            signature: vec![0u8; 64],
        };
        let rule = BehaviorRule {
            pattern_id: 2,
            name: "Pure-Rust Groth16 Test".into(),
            required_syscalls: vec!["execve".into(), "connect".into()],
            expected_binary_sha256: None,
        };

        let bundle = backend.prove(&evidence, &rule).unwrap();
        assert!(backend.verify(&bundle).unwrap());
        let sui_payload = SuiGroth16Payload::from_bundle(&bundle);
        assert_eq!(sui_payload.public_inputs_bytes.len(), 108);
    }

    #[test]
    fn pq_stark_winterfell_backend_proves_and_verifies() {
        let mut cfg = ProverConfig::default();
        cfg.backend = BackendKind::Winterfell;
        let backend = build_backend(&cfg).unwrap();

        let evidence = BehavioralEvidence {
            binary_sha256: [0x55; 32],
            behavior_pattern_id: 4,
            observed_syscalls: vec!["execve".into(), "connect".into()],
            timestamp_unix: 1_796_860_800,
            hostname: "pq-node".into(),
            binary_path: "/tmp/pq-sample".into(),
            remote_ips: vec!["198.51.100.88".into()],
            agent_pubkey: [0x22; 32],
            signature: vec![0u8; 64],
        };
        let rule = BehaviorRule {
            pattern_id: 4,
            name: "PQ STARK Rule".into(),
            required_syscalls: vec!["execve".into(), "connect".into()],
            expected_binary_sha256: None,
        };

        let bundle = backend.prove(&evidence, &rule).unwrap();
        assert_eq!(bundle.system, thorium_core::ProofSystem::WinterfellStark);
        assert!(backend.verify(&bundle).unwrap());
    }
}
