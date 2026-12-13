use serde::{Deserialize, Serialize};
use thorium_core::{ProofBundle, PublicAttestation};

/// Sui `sui::groth16` BN254 curve identifier (`0` = BN254, `1` = BLS12-381).
pub const SUI_CURVE_BN254: u8 = 0;

/// Formatted Groth16 payload ready for submission to `thorium::verifier` on Sui.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuiGroth16Payload {
    /// `0` for BN254 (SP1 Groth16).
    pub curve_id: u8,
    /// Arkworks-serialized verifying key bytes stored in `thorium::verifier`.
    pub verifying_key_bytes: Vec<u8>,
    /// 100-byte canonical `PublicAttestation` committed by the zkVM.
    pub public_inputs_bytes: Vec<u8>,
    /// Arkworks-serialized Groth16 proof points (A, B, C).
    pub proof_points_bytes: Vec<u8>,
    /// Binary SHA-256 hex for convenient indexing / pre-flight duplicate check.
    pub binary_sha256_hex: String,
    pub behavior_pattern_id: u32,
}

impl SuiGroth16Payload {
    pub fn from_bundle(bundle: &ProofBundle) -> Self {
        Self {
            curve_id: SUI_CURVE_BN254,
            verifying_key_bytes: bundle.vk_bytes.clone(),
            public_inputs_bytes: bundle.attestation.to_canonical_bytes(),
            proof_points_bytes: bundle.proof_bytes.clone(),
            binary_sha256_hex: hex::encode(bundle.attestation.binary_sha256),
            behavior_pattern_id: bundle.attestation.behavior_pattern_id,
        }
    }

    pub fn decode_attestation(&self) -> anyhow::Result<PublicAttestation> {
        Ok(PublicAttestation::from_canonical_bytes(&self.public_inputs_bytes)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thorium_core::ProofSystem;

    #[test]
    fn formats_bn254_payload_with_canonical_public_inputs() {
        let attestation = PublicAttestation {
            binary_sha256: [0xDE; 32],
            behavior_pattern_id: 42,
            evidence_commitment: [0xAD; 32],
            nullifier: [0xBE; 32],
            capability_bitmask: 0b11,
            epoch_day: 20400,
        };
        let bundle = ProofBundle {
            system: ProofSystem::Sp1Groth16,
            attestation: attestation.clone(),
            proof_bytes: vec![1, 2, 3, 4],
            vk_bytes: vec![5, 6, 7, 8],
        };

        let payload = SuiGroth16Payload::from_bundle(&bundle);
        assert_eq!(payload.curve_id, SUI_CURVE_BN254);
        assert_eq!(payload.public_inputs_bytes.len(), 108);
        assert_eq!(payload.behavior_pattern_id, 42);
        assert_eq!(payload.decode_attestation().unwrap(), attestation);
    }
}

