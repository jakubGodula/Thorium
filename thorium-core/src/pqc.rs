//! Pure-Rust Post-Quantum Cryptography (NIST FIPS 203 ML-KEM-768 & NIST FIPS 204 ML-DSA-65).
//!
//! Zero C FFI / zero OpenSSL / zero liboqs. Provides:
//! - **ML-DSA-65 (FIPS 204, NIST Security Level 3)** quantum-resistant digital signatures for
//!   `BehavioralEvidence` and federated Early Warning Advisories.
//! - **ML-KEM-768 (FIPS 203, NIST Security Level 3)** quantum-resistant Key Encapsulation
//!   Mechanism (KEM) for enclave-to-enclave and agent-to-prover session key establishment.

use alloc::vec::Vec;
use anyhow::{anyhow, Result};
use fips203::ml_kem_768;
use fips203::traits::{Decaps, Encaps, KeyGen, SerDes as KemSerDes};
use fips204::ml_dsa_65;
use fips204::traits::{SerDes as DsaSerDes, Signer, Verifier};

use crate::{evidence_signing_payload, BehavioralEvidence};

/// Domain-separation context string for Thorium ML-DSA-65 signatures (FIPS 204 §5.2).
const THORIUM_ML_DSA_CONTEXT: &[u8] = b"thorium-pqc-v1";

/// Serialized ML-DSA-65 keypair (NIST FIPS 204, Security Level 3).
#[derive(Debug, Clone)]
pub struct MlDsa65Keypair {
    pub public_key: Vec<u8>,
    pub secret_key: Vec<u8>,
}

/// Serialized ML-KEM-768 keypair (NIST FIPS 203, Security Level 3).
#[derive(Debug, Clone)]
pub struct MlKem768Keypair {
    pub encapsulation_key: Vec<u8>,
    pub decapsulation_key: Vec<u8>,
}

/// Generates a fresh NIST FIPS 204 ML-DSA-65 signing keypair.
pub fn ml_dsa_65_keygen() -> Result<MlDsa65Keypair> {
    let (pk, sk) = ml_dsa_65::try_keygen().map_err(|e| anyhow!("ML-DSA-65 keygen failed: {e}"))?;
    Ok(MlDsa65Keypair {
        public_key: pk.into_bytes().to_vec(),
        secret_key: sk.into_bytes().to_vec(),
    })
}

/// Signs an arbitrary message using NIST FIPS 204 ML-DSA-65.
pub fn ml_dsa_65_sign(secret_key: &[u8], message: &[u8]) -> Result<Vec<u8>> {
    let sk_arr: [u8; ml_dsa_65::SK_LEN] = secret_key
        .try_into()
        .map_err(|_| anyhow!("invalid ML-DSA-65 secret key length: {}", secret_key.len()))?;
    let sk = ml_dsa_65::PrivateKey::try_from_bytes(sk_arr)
        .map_err(|e| anyhow!("invalid ML-DSA-65 secret key: {e}"))?;
    let sig = sk
        .try_sign(message, THORIUM_ML_DSA_CONTEXT)
        .map_err(|e| anyhow!("ML-DSA-65 sign failed: {e}"))?;
    Ok(sig.to_vec())
}

/// Verifies a NIST FIPS 204 ML-DSA-65 signature over `message`.
pub fn ml_dsa_65_verify(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let Ok(pk_arr): Result<[u8; ml_dsa_65::PK_LEN], _> = public_key.try_into() else {
        return false;
    };
    let Ok(sig_arr): Result<[u8; ml_dsa_65::SIG_LEN], _> = signature.try_into() else {
        return false;
    };
    let Ok(pk) = ml_dsa_65::PublicKey::try_from_bytes(pk_arr) else {
        return false;
    };
    pk.verify(message, &sig_arr, THORIUM_ML_DSA_CONTEXT)
}

/// Signs canonical `BehavioralEvidence` payload with ML-DSA-65.
pub fn sign_evidence_pqc(evidence: &BehavioralEvidence, secret_key: &[u8]) -> Result<Vec<u8>> {
    let payload = evidence_signing_payload(evidence);
    ml_dsa_65_sign(secret_key, &payload)
}

/// Verifies a `BehavioralEvidence` ML-DSA-65 signature against `public_key`.
pub fn verify_evidence_pqc(
    evidence: &BehavioralEvidence,
    public_key: &[u8],
    signature: &[u8],
) -> bool {
    let payload = evidence_signing_payload(evidence);
    ml_dsa_65_verify(public_key, &payload, signature)
}

/// Generates a fresh NIST FIPS 203 ML-KEM-768 key-encapsulation keypair.
pub fn ml_kem_768_keygen() -> Result<MlKem768Keypair> {
    let (ek, dk) = ml_kem_768::KG::try_keygen().map_err(|e| anyhow!("ML-KEM-768 keygen failed: {e}"))?;
    Ok(MlKem768Keypair {
        encapsulation_key: ek.into_bytes().to_vec(),
        decapsulation_key: dk.into_bytes().to_vec(),
    })
}

/// Encapsulates a 32-byte post-quantum shared secret to `encapsulation_key`, returning `(shared_secret, ciphertext)`.
pub fn ml_kem_768_encapsulate(encapsulation_key: &[u8]) -> Result<([u8; 32], Vec<u8>)> {
    let ek_arr: [u8; ml_kem_768::EK_LEN] = encapsulation_key.try_into().map_err(|_| {
        anyhow!(
            "invalid ML-KEM-768 encapsulation key length: {}",
            encapsulation_key.len()
        )
    })?;
    let ek = ml_kem_768::EncapsKey::try_from_bytes(ek_arr)
        .map_err(|e| anyhow!("invalid ML-KEM-768 encapsulation key: {e}"))?;
    let (ssk, ct) = ek
        .try_encaps()
        .map_err(|e| anyhow!("ML-KEM-768 encaps failed: {e}"))?;
    Ok((ssk.into_bytes(), ct.into_bytes().to_vec()))
}

/// Decapsulates `ciphertext` using `decapsulation_key` to recover the 32-byte shared secret.
pub fn ml_kem_768_decapsulate(decapsulation_key: &[u8], ciphertext: &[u8]) -> Result<[u8; 32]> {
    let dk_arr: [u8; ml_kem_768::DK_LEN] = decapsulation_key.try_into().map_err(|_| {
        anyhow!(
            "invalid ML-KEM-768 decapsulation key length: {}",
            decapsulation_key.len()
        )
    })?;
    let ct_arr: [u8; ml_kem_768::CT_LEN] = ciphertext
        .try_into()
        .map_err(|_| anyhow!("invalid ML-KEM-768 ciphertext length: {}", ciphertext.len()))?;
    let dk = ml_kem_768::DecapsKey::try_from_bytes(dk_arr)
        .map_err(|e| anyhow!("invalid ML-KEM-768 decapsulation key: {e}"))?;
    let ct = ml_kem_768::CipherText::try_from_bytes(ct_arr)
        .map_err(|e| anyhow!("invalid ML-KEM-768 ciphertext: {e}"))?;
    let ssk = dk
        .try_decaps(&ct)
        .map_err(|e| anyhow!("ML-KEM-768 decaps failed: {e}"))?;
    Ok(ssk.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ml_dsa_65_signs_and_verifies_evidence_and_rejects_tampering() {
        let kp = ml_dsa_65_keygen().expect("ML-DSA-65 keygen");
        assert_eq!(kp.public_key.len(), 1952); // FIPS 204 ML-DSA-65 pk size

        let mut ev = BehavioralEvidence {
            binary_sha256: [0x5a; 32],
            behavior_pattern_id: 7,
            observed_syscalls: vec!["execve".into(), "connect".into()],
            timestamp_unix: 1_796_860_800,
            hostname: "pqc-node-01".into(),
            binary_path: "/tmp/pqc-test".into(),
            remote_ips: vec!["203.0.113.42".into()],
            agent_pubkey: [0x33; 32],
            signature: vec![],
        };

        let sig = sign_evidence_pqc(&ev, &kp.secret_key).expect("ML-DSA-65 sign");
        assert_eq!(sig.len(), 3309); // FIPS 204 ML-DSA-65 signature size
        assert!(verify_evidence_pqc(&ev, &kp.public_key, &sig));

        // Tampered evidence must fail PQC verification
        ev.behavior_pattern_id += 1;
        assert!(!verify_evidence_pqc(&ev, &kp.public_key, &sig));
    }

    #[test]
    fn ml_kem_768_establishes_matching_shared_secret() {
        let kp = ml_kem_768_keygen().expect("ML-KEM-768 keygen");
        assert_eq!(kp.encapsulation_key.len(), 1184); // FIPS 203 ML-KEM-768 ek size

        let (ss_sender, ct) = ml_kem_768_encapsulate(&kp.encapsulation_key).expect("encaps");
        assert_eq!(ct.len(), 1088); // FIPS 203 ML-KEM-768 ciphertext size

        let ss_receiver = ml_kem_768_decapsulate(&kp.decapsulation_key, &ct).expect("decaps");
        assert_eq!(ss_sender, ss_receiver);
    }
}
