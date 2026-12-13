use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    /// Persistent Ed25519 keypair path (0600).
    pub key_path: String,
    /// Sui testnet RPC endpoint.
    pub sui_rpc_url: String,
    /// Deployed `thorium::registry::GlobalRegistry` object ID.
    pub global_registry_id: String,
    /// Optional `thorium::org::Organization` object ID for org-approved lists.
    pub org_id: Option<String>,
    /// Optional one-time organization invite token for endpoint enrollment.
    #[serde(default)]
    pub invite_token: Option<String>,
    /// Prover endpoint (`unix:///run/thorium/prover.sock` or `https://prover:8443`).
    pub prover_endpoint: String,
    /// Path to compiled `thorium-ebpf` ELF object.
    pub ebpf_elf_path: String,
    /// TLS 1.3 WebSocket listen address for direct UI streaming.
    pub ws_listen_addr: String,
    /// PEM-encoded certificate chain and PKCS#8 private key for TLS 1.3 `wss://`.
    pub tls_cert_path: String,
    pub tls_key_path: String,
    /// Optional PEM-encoded Org CA certificate bundle for mTLS client verification.
    #[serde(default)]
    pub tls_client_ca_path: Option<String>,
    /// Require mutual TLS (client cert signed by `tls_client_ca_path`) on `wss://`.
    #[serde(default)]
    pub tls_require_mtls: bool,
    /// Enable host network isolation while preserving Sui RPC, prover, and UI WS.
    pub network_isolation: bool,
    /// Allowlisted IPv4 addresses (e.g., Sui RPC / remote prover / UI host).
    pub allowed_egress_ips: Vec<String>,
    /// Optional Thorium Control Plane base URL (e.g., `http://127.0.0.1:8080`).
    #[serde(default = "default_control_plane_url")]
    pub control_plane_url: Option<String>,
}

fn default_control_plane_url() -> Option<String> {
    Some("http://127.0.0.1:8080".to_string())
}

impl Default for AgentConfig {
    fn default() -> Self {
        #[cfg(target_os = "windows")]
        let (key_path, prover_endpoint, tls_cert_path, tls_key_path) = (
            r"C:\ProgramData\Thorium\agent.key".to_string(),
            "tcp://127.0.0.1:8443".to_string(),
            r"C:\ProgramData\Thorium\ws-cert.pem".to_string(),
            r"C:\ProgramData\Thorium\ws-key.pem".to_string(),
        );
        #[cfg(target_os = "macos")]
        let (key_path, prover_endpoint, tls_cert_path, tls_key_path) = (
            "/Library/Application Support/Thorium/agent.key".to_string(),
            "unix:///var/run/thorium/prover.sock".to_string(),
            "/Library/Application Support/Thorium/ws-cert.pem".to_string(),
            "/Library/Application Support/Thorium/ws-key.pem".to_string(),
        );
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let (key_path, prover_endpoint, tls_cert_path, tls_key_path) = (
            "/etc/thorium/agent.key".to_string(),
            "unix:///run/thorium/prover.sock".to_string(),
            "/etc/thorium/ws-cert.pem".to_string(),
            "/etc/thorium/ws-key.pem".to_string(),
        );

        Self {
            key_path,
            sui_rpc_url: "https://fullnode.testnet.sui.io:443".to_string(),
            global_registry_id:
                "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2".to_string(),
            org_id: None,
            invite_token: None,
            prover_endpoint,
            ebpf_elf_path: "target/bpfel-unknown-none/release/thorium-ebpf".to_string(),
            ws_listen_addr: "127.0.0.1:9443".to_string(),
            tls_cert_path,
            tls_key_path,
            tls_client_ca_path: None,
            tls_require_mtls: false,
            network_isolation: false,
            allowed_egress_ips: vec!["127.0.0.1".to_string()],
            control_plane_url: default_control_plane_url(),
        }
    }
}

impl AgentConfig {
    pub fn from_toml_file(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        Ok(toml::from_str(&raw)?)
    }
}

