use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use thorium_core::{BehaviorRule, BehavioralEvidence};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[cfg(unix)]
use tokio::net::UnixStream;
use tokio::net::TcpStream;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceSubmission {
    pub evidence: BehavioralEvidence,
    pub rule: BehaviorRule,
}

/// Ships signed `BehavioralEvidence` to the configured prover endpoint:
/// - `unix:///path/to.sock` (co-located mode)
/// - `tcp://host:port` (remote mode)
pub async fn ship_evidence(
    endpoint: &str,
    evidence: BehavioralEvidence,
    rule: BehaviorRule,
) -> Result<String> {
    let payload = serde_json::to_string(&EvidenceSubmission { evidence, rule })?;
    let line = format!("{payload}\n");

    if let Some(sock_path) = endpoint.strip_prefix("unix://") {
        #[cfg(unix)]
        {
            let stream = UnixStream::connect(sock_path)
                .await
                .with_context(|| format!("failed to connect to co-located prover at {sock_path}"))?;
            let (reader, mut writer) = stream.into_split();
            writer.write_all(line.as_bytes()).await?;
            let mut resp = String::new();
            BufReader::new(reader).read_line(&mut resp).await?;
            Ok(resp)
        }
        #[cfg(not(unix))]
        {
            let _ = sock_path;
            anyhow::bail!("unix:// prover_endpoint is not supported on Windows; use tcp://127.0.0.1:8443")
        }
    } else if let Some(addr) = endpoint.strip_prefix("tcp://") {
        let stream = TcpStream::connect(addr)
            .await
            .with_context(|| format!("failed to connect to remote prover at {addr}"))?;
        let (reader, mut writer) = stream.into_split();
        writer.write_all(line.as_bytes()).await?;
        let mut resp = String::new();
        BufReader::new(reader).read_line(&mut resp).await?;
        Ok(resp)
    } else {
        anyhow::bail!("unsupported prover_endpoint `{endpoint}`; expected `unix://...` or `tcp://...`")
    }
}

