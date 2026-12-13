use anyhow::{Context, Result};
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader as TokioBufReader};
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio_rustls::TlsAcceptor;
use tungstenite::handshake::derive_accept_key;

/// Builds a strict **TLS 1.3** `rustls::ServerConfig` for `wss://` UI streaming.
#[allow(dead_code)]
pub fn build_tls13_server_config(cert_path: &Path, key_path: &Path) -> Result<Arc<ServerConfig>> {
    build_tls13_server_config_with_mtls(cert_path, key_path, None, false)
}

/// Validates private key file permissions (must not be group/world readable on Unix)
/// and builds a strict **TLS 1.3** `rustls::ServerConfig`, optionally enforcing **mTLS**
/// against an Organization Root CA bundle.
pub fn build_tls13_server_config_with_mtls(
    cert_path: &Path,
    key_path: &Path,
    client_ca_path: Option<&Path>,
    require_mtls: bool,
) -> Result<Arc<ServerConfig>> {
    validate_key_permissions(key_path)?;

    let cert_file = File::open(cert_path)
        .with_context(|| format!("failed to open TLS cert {}", cert_path.display()))?;
    let mut cert_reader = BufReader::new(cert_file);
    let certs: Vec<CertificateDer<'static>> = certs_from_pem(&mut cert_reader)?;

    let key_file = File::open(key_path)
        .with_context(|| format!("failed to open TLS key {}", key_path.display()))?;
    let mut key_reader = BufReader::new(key_file);
    let key = private_key_from_pem(&mut key_reader)?;

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?;

    let config = if let Some(ca_path) = client_ca_path {
        let ca_file = File::open(ca_path)
            .with_context(|| format!("failed to open mTLS client CA {}", ca_path.display()))?;
        let mut ca_reader = BufReader::new(ca_file);
        let ca_certs = certs_from_pem(&mut ca_reader)?;
        let mut root_store = rustls::RootCertStore::empty();
        for c in ca_certs {
            root_store
                .add(c)
                .context("failed to add CA certificate to mTLS RootCertStore")?;
        }
        let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
            Arc::new(root_store),
            provider,
        )
        .build()
        .context("failed to build mTLS WebPkiClientVerifier")?;
        builder
            .with_client_cert_verifier(verifier)
            .with_single_cert(certs, key)?
    } else if require_mtls {
        anyhow::bail!(
            "tls_require_mtls is enabled but tls_client_ca_path is not configured"
        );
    } else {
        builder
            .with_no_client_auth()
            .with_single_cert(certs, key)?
    };

    Ok(Arc::new(config))
}

#[cfg(unix)]
pub fn validate_key_permissions(key_path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::metadata(key_path)
        .with_context(|| format!("failed to stat TLS key {}", key_path.display()))?;
    let mode = meta.permissions().mode() & 0o777;
    anyhow::ensure!(
        mode & 0o077 == 0,
        "TLS private key {} has overly permissive mode {:04o}; expected 0600 or stricter",
        key_path.display(),
        mode
    );
    Ok(())
}

#[cfg(not(unix))]
pub fn validate_key_permissions(_key_path: &Path) -> Result<()> {
    Ok(())
}

fn certs_from_pem(reader: &mut BufReader<File>) -> Result<Vec<CertificateDer<'static>>> {
    use rustls_pki_types::pem::PemObject;
    let mut out = Vec::new();
    for item in CertificateDer::pem_reader_iter(reader) {
        out.push(item?);
    }
    anyhow::ensure!(!out.is_empty(), "no certificates found in PEM");
    Ok(out)
}

fn private_key_from_pem(reader: &mut BufReader<File>) -> Result<PrivateKeyDer<'static>> {
    use rustls_pki_types::pem::PemObject;
    PrivateKeyDer::from_pem_reader(reader).context("no private key found in PEM")
}

/// Runs the TLS 1.3 `wss://` broadcast server for live telemetry streaming to the Web UI.
pub async fn run_wss_server(
    listen_addr: &str,
    tls_config: Arc<ServerConfig>,
    tx: broadcast::Sender<String>,
) -> Result<()> {
    let listener = TcpListener::bind(listen_addr).await?;
    let acceptor = TlsAcceptor::from(tls_config);
    println!("[wss] TLS 1.3 WebSocket listener bound on wss://{listen_addr}");

    loop {
        let (stream, peer) = listener.accept().await?;
        let acceptor = acceptor.clone();
        let mut rx = tx.subscribe();

        tokio::spawn(async move {
            let Ok(tls_stream) = acceptor.accept(stream).await else {
                return;
            };
            let (read_half, mut write_half) = tokio::io::split(tls_stream);
            let mut reader = TokioBufReader::new(read_half);
            let mut sec_key = None;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    if k.eq_ignore_ascii_case("sec-websocket-key") {
                        sec_key = Some(v.trim().to_string());
                    }
                }
            }

            let Some(key) = sec_key else {
                let _ = peer;
                return;
            };
            let accept = derive_accept_key(key.as_bytes());
            let upgrade_resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\n\
                 Upgrade: websocket\r\n\
                 Connection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            if write_half.write_all(upgrade_resp.as_bytes()).await.is_err() {
                return;
            }

            while let Ok(msg) = rx.recv().await {
                if write_ws_text_frame(&mut write_half, msg.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
    }
}

async fn write_ws_text_frame<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    payload: &[u8],
) -> std::io::Result<()> {
    let mut header = Vec::with_capacity(10);
    header.push(0x81); // FIN + Text frame
    let len = payload.len();
    if len <= 125 {
        header.push(len as u8);
    } else if len <= 65535 {
        header.push(126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    writer.write_all(&header).await?;
    writer.write_all(payload).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tls13_provider_initializes_cleanly() {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13]);
        assert!(builder.is_ok());
    }

    #[tokio::test]
    async fn ws_text_frame_encodes_short_and_extended_payloads() {
        let mut buf = Vec::new();
        write_ws_text_frame(&mut buf, b"hello").await.unwrap();
        assert_eq!(&buf[0..2], &[0x81, 5]);
        assert_eq!(&buf[2..], b"hello");

        let mut big = Vec::new();
        let payload = vec![b'a'; 200];
        write_ws_text_frame(&mut big, &payload).await.unwrap();
        assert_eq!(big[0], 0x81);
        assert_eq!(big[1], 126);
        assert_eq!(u16::from_be_bytes([big[2], big[3]]), 200);
        assert_eq!(big.len(), 4 + 200);
    }

    #[cfg(unix)]
    #[test]
    fn key_permission_validation_rejects_world_readable_and_accepts_0600() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = std::env::temp_dir().join(format!(
            "thorium_test_key_{}.pem",
            std::process::id()
        ));
        std::fs::write(&tmp, b"dummy").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(validate_key_permissions(&tmp).is_err());

        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(validate_key_permissions(&tmp).is_ok());
        let _ = std::fs::remove_file(&tmp);
    }
}

