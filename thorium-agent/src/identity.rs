use anyhow::{Context, Result};
use ed25519_dalek::{Signer, SigningKey};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::path::Path;

pub struct AgentIdentity {
    pub signing_key: SigningKey,
    pub agent_id: String,
    pub sui_address: String,
    pub pubkey_bytes: [u8; 32],
}

impl AgentIdentity {
    /// Loads a persistent 32-byte Ed25519 seed from `path`, or generates and saves one
    /// with `0600` permissions on Unix if it does not yet exist.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        let key_bytes: [u8; 32] = if path.exists() {
            let raw = std::fs::read(path)
                .with_context(|| format!("failed to read agent key from {}", path.display()))?;
            let decoded = hex::decode(raw.trim_ascii())
                .with_context(|| format!("invalid hex in agent key {}", path.display()))?;
            decoded
                .try_into()
                .map_err(|_| anyhow::anyhow!("agent key must be 32 bytes"))?
        } else {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut bytes = [0u8; 32];
            OsRng.fill_bytes(&mut bytes);
            std::fs::write(path, hex::encode(bytes))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            }
            bytes
        };

        let signing_key = SigningKey::from_bytes(&key_bytes);
        let pubkey_bytes = signing_key.verifying_key().to_bytes();
        let agent_id = format!("thor-{}", &hex::encode(pubkey_bytes)[..8]);
        let mut hasher = Sha256::new();
        hasher.update([0x00u8]);
        hasher.update(pubkey_bytes);
        let sui_address = format!("0x{}", hex::encode(hasher.finalize()));

        Ok(Self {
            signing_key,
            agent_id,
            sui_address,
            pubkey_bytes,
        })
    }

    pub fn sign(&self, payload: &[u8]) -> Vec<u8> {
        self.signing_key.sign(payload).to_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_persists_across_reloads() {
        let dir = std::env::temp_dir().join(format!("thorium-id-test-{}", std::process::id()));
        let key_path = dir.join("agent.key");
        let _ = std::fs::remove_dir_all(&dir);

        let id1 = AgentIdentity::load_or_create(&key_path).unwrap();
        let id2 = AgentIdentity::load_or_create(&key_path).unwrap();

        assert_eq!(id1.agent_id, id2.agent_id);
        assert_eq!(id1.pubkey_bytes, id2.pubkey_bytes);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

