use anyhow::{bail, Result};
use sha2::{Digest, Sha256};
use thorium_core::{
    evaluate_and_attest, BehaviorRule, BehavioralEvidence, ProofBackend, ProofBundle, ProofSystem,
};

/// Deterministic offline mock backend that exercises the full `ProofBackend` trait
/// and canonical `PublicAttestation` pipeline without requiring SP1 Docker/network.
pub struct MockGroth16Backend {
    vk_bytes: Vec<u8>,
}

impl Default for MockGroth16Backend {
    fn default() -> Self {
        Self::new()
    }
}

impl MockGroth16Backend {
    pub fn new() -> Self {
        let mut h = Sha256::new();
        h.update(b"THORIUM_MOCK_GROTH16_VK_V1");
        Self {
            vk_bytes: h.finalize().to_vec(),
        }
    }
}

impl ProofBackend for MockGroth16Backend {
    fn system(&self) -> ProofSystem {
        ProofSystem::MockGroth16
    }

    fn verifying_key(&self) -> Result<Vec<u8>> {
        Ok(self.vk_bytes.clone())
    }

    fn prove(&self, evidence: &BehavioralEvidence, rule: &BehaviorRule) -> Result<ProofBundle> {
        let attestation = evaluate_and_attest(evidence, rule)?;
        let mut h = Sha256::new();
        h.update(b"THORIUM_MOCK_PROOF_V1");
        h.update(&self.vk_bytes);
        h.update(attestation.to_canonical_bytes());
        let proof_bytes = h.finalize().to_vec();

        Ok(ProofBundle {
            system: ProofSystem::MockGroth16,
            attestation,
            proof_bytes,
            vk_bytes: self.vk_bytes.clone(),
        })
    }

    fn verify(&self, bundle: &ProofBundle) -> Result<bool> {
        if bundle.system != ProofSystem::MockGroth16 || bundle.vk_bytes != self.vk_bytes {
            return Ok(false);
        }
        let mut h = Sha256::new();
        h.update(b"THORIUM_MOCK_PROOF_V1");
        h.update(&self.vk_bytes);
        h.update(bundle.attestation.to_canonical_bytes());
        let expected: Vec<u8> = h.finalize().to_vec();
        Ok(bundle.proof_bytes == expected)
    }
}

/// Placeholder backend for Project 2 (post-quantum Winterfell STARK migration).
pub struct WinterfellStubBackend;

impl ProofBackend for WinterfellStubBackend {
    fn system(&self) -> ProofSystem {
        ProofSystem::WinterfellStark
    }

    fn verifying_key(&self) -> Result<Vec<u8>> {
        bail!("Winterfell PQC STARK backend is deferred to Project 2 (post-grant)")
    }

    fn prove(&self, _evidence: &BehavioralEvidence, _rule: &BehaviorRule) -> Result<ProofBundle> {
        bail!("Winterfell PQC STARK backend is deferred to Project 2 (post-grant)")
    }

    fn verify(&self, _bundle: &ProofBundle) -> Result<bool> {
        bail!("Winterfell PQC STARK backend is deferred to Project 2 (post-grant)")
    }
}
