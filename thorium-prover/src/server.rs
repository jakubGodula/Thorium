use crate::config::{ProverConfig, ProverMode};
use crate::sui_format::SuiGroth16Payload;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use thorium_core::{verify_evidence_signature, BehaviorRule, BehavioralEvidence, ProofBackend};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
#[cfg(unix)]
use tokio::net::UnixListener;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceSubmission {
    pub evidence: BehavioralEvidence,
    pub rule: BehaviorRule,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmissionResponse {
    pub status: String,
    pub binary_sha256_hex: String,
    pub sui_payload: Option<SuiGroth16Payload>,
    pub error: Option<String>,
}

/// Processes a single `EvidenceSubmission`:
/// 1. Verifies the agent's Ed25519 signature.
/// 2. Generates the zk proof via the configured `ProofBackend`.
/// 3. Formats the `SuiGroth16Payload` for `thorium::verifier::submit_proof_and_register`.
pub fn process_submission(
    backend: &dyn ProofBackend,
    sub: &EvidenceSubmission,
) -> SubmissionResponse {
    let bin_hex = hex::encode(sub.evidence.binary_sha256);

    if !verify_evidence_signature(&sub.evidence) {
        return SubmissionResponse {
            status: "rejected".into(),
            binary_sha256_hex: bin_hex,
            sui_payload: None,
            error: Some("invalid Ed25519 evidence signature".into()),
        };
    }

    match backend.prove(&sub.evidence, &sub.rule) {
        Ok(bundle) => {
            let payload = SuiGroth16Payload::from_bundle(&bundle);
            SubmissionResponse {
                status: "proved".into(),
                binary_sha256_hex: bin_hex,
                sui_payload: Some(payload),
                error: None,
            }
        }
        Err(e) => SubmissionResponse {
            status: "error".into(),
            binary_sha256_hex: bin_hex,
            sui_payload: None,
            error: Some(e.to_string()),
        },
    }
}

async fn handle_client<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    backend: Arc<dyn ProofBackend>,
) {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let resp = match serde_json::from_str::<EvidenceSubmission>(&line) {
            Ok(sub) => process_submission(backend.as_ref(), &sub),
            Err(e) => SubmissionResponse {
                status: "bad_request".into(),
                binary_sha256_hex: String::new(),
                sui_payload: None,
                error: Some(e.to_string()),
            },
        };
        if let Ok(mut out) = serde_json::to_string(&resp) {
            out.push('\n');
            let _ = writer.write_all(out.as_bytes()).await;
        }
    }
}

async fn serve_tcp(addr: &str, label: &str, backend: Arc<dyn ProofBackend>) -> Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    println!("[prover] {label} listening on tcp://{addr}");
    loop {
        let (stream, _peer) = listener.accept().await?;
        let b = Arc::clone(&backend);
        tokio::spawn(handle_client(stream, b));
    }
}

#[cfg(unix)]
async fn serve_unix(socket_path: &str, backend: Arc<dyn ProofBackend>) -> Result<()> {
    let sock = Path::new(socket_path);
    if let Some(parent) = sock.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if sock.exists() {
        std::fs::remove_file(sock)?;
    }
    let listener = UnixListener::bind(sock)
        .with_context(|| format!("failed to bind Unix socket {}", sock.display()))?;
    println!("[prover] Co-located mode listening on unix://{}", sock.display());
    loop {
        let (stream, _) = listener.accept().await?;
        let b = Arc::clone(&backend);
        tokio::spawn(handle_client(stream, b));
    }
}

/// Starts the prover daemon in either `Colocated` (Unix domain socket) or `Remote` (TCP) mode.
pub async fn serve(cfg: ProverConfig, backend: Arc<dyn ProofBackend>) -> Result<()> {
    match cfg.mode {
        #[cfg(unix)]
        ProverMode::Colocated => serve_unix(&cfg.socket_path, backend).await,
        #[cfg(not(unix))]
        ProverMode::Colocated => serve_tcp("127.0.0.1:8443", "Co-located mode (Windows)", backend).await,
        ProverMode::Remote => serve_tcp(&cfg.listen_addr, "Remote mode", backend).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::MockGroth16Backend;
    use ed25519_dalek::{Signer, SigningKey};
    use thorium_core::evidence_signing_payload;

    #[test]
    fn process_submission_verifies_signature_and_proves() {
        let backend = MockGroth16Backend::new();
        let sk = SigningKey::from_bytes(&[0x55; 32]);
        let mut ev = BehavioralEvidence {
            binary_sha256: [0x77; 32],
            behavior_pattern_id: 1,
            observed_syscalls: vec!["execve".into()],
            timestamp_unix: 1_763_000_500,
            hostname: "node-a".into(),
            binary_path: "/tmp/bad".into(),
            remote_ips: vec!["198.51.100.7".into()],
            agent_pubkey: sk.verifying_key().to_bytes(),
            signature: vec![],
        };
        ev.signature = sk.sign(&evidence_signing_payload(&ev)).to_bytes().to_vec();

        let sub = EvidenceSubmission {
            evidence: ev,
            rule: BehaviorRule {
                pattern_id: 1,
                name: "Test Rule".into(),
                required_syscalls: vec!["execve".into()],
                expected_binary_sha256: None,
            },
        };

        let resp = process_submission(&backend, &sub);
        assert_eq!(resp.status, "proved");
        assert!(resp.sui_payload.is_some());

        // Tampered signature must be rejected before proving
        let mut bad_sub = sub.clone();
        bad_sub.evidence.signature[0] ^= 0xFF;
        let bad_resp = process_submission(&backend, &bad_sub);
        assert_eq!(bad_resp.status, "rejected");
        assert!(bad_resp.sui_payload.is_none());
    }
}
