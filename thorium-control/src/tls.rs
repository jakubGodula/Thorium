use anyhow::{Context, Result};
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

/// Validates private key file permissions (0600 or stricter on Unix) and builds
/// a strict **TLS 1.3** `rustls::ServerConfig`, optionally enforcing **mTLS**
/// against a client CA bundle.
pub fn build_tls13_server_config(
    cert_path: &Path,
    key_path: &Path,
    client_ca_path: Option<&Path>,
    require_mtls: bool,
) -> Result<Arc<ServerConfig>> {
    validate_key_permissions(key_path)?;

    let cert_file = File::open(cert_path)
        .with_context(|| format!("failed to open TLS cert {}", cert_path.display()))?;
    let mut cert_reader = BufReader::new(cert_file);
    let certs = certs_from_pem(&mut cert_reader)?;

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
        for cert in ca_certs {
            root_store
                .add(cert)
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
        anyhow::bail!("--tls-require-mtls is set but --tls-client-ca was not provided");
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

#[cfg(test)]
mod tests {
    use super::validate_key_permissions;

    #[test]
    fn tls13_crypto_provider_initializes() {
        let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
        let builder = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13]);
        assert!(builder.is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn key_permission_validation_rejects_world_readable_and_accepts_0600() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!(
            "thorium_ctrl_key_perm_{}.pem",
            std::process::id()
        ));
        std::fs::write(&path, b"dummy").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(validate_key_permissions(&path).is_err());

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(validate_key_permissions(&path).is_ok());
        let _ = std::fs::remove_file(&path);
    }
}
