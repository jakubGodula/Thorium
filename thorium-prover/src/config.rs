use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProverMode {
    /// Runs on the same host as `thorium-agent` (Unix domain socket / localhost).
    Colocated,
    /// Runs on a dedicated server receiving signed evidence over TLS.
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackendKind {
    /// Local SP1 Groth16 prover (Docker/Podman/CPU).
    Sp1Local,
    /// Local SP1 Groth16 GPU prover (NVIDIA CUDA).
    Sp1Cuda,
    /// Succinct Prover Network (`SP1_PROVER=network`).
    Sp1Network,
    /// Pure-Rust in-process Arkworks BN254 Groth16 prover (`thorium-zk-gpu`, zero Docker/Podman).
    ArkGroth16,
    /// Deterministic mock Groth16 backend for offline development & CI.
    Mock,
    /// Reserved for Project 2 post-quantum STARKs.
    Winterfell,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProverConfig {
    pub mode: ProverMode,
    pub backend: BackendKind,
    /// Unix socket path used in `colocated` mode.
    pub socket_path: String,
    /// Bind address used in `remote` mode.
    pub listen_addr: String,
    /// Sui fullnode RPC URL (aligned on testnet).
    pub sui_rpc_url: String,
    /// Deployed `thorium` package and `GlobalRegistry` / `VerifierConfig` IDs on Sui.
    pub package_id: String,
    pub global_registry_id: String,
    pub verifier_config_id: String,
    /// Optional TLS 1.3 cert/key for `remote` mode.
    pub tls_cert_path: Option<String>,
    pub tls_key_path: Option<String>,
    /// Path to the compiled SP1 ELF guest binary.
    pub elf_path: String,
}

impl Default for ProverConfig {
    fn default() -> Self {
        Self {
            mode: ProverMode::Colocated,
            backend: BackendKind::Mock,
            socket_path: "/run/thorium/prover.sock".to_string(),
            listen_addr: "0.0.0.0:8443".to_string(),
            sui_rpc_url: "https://fullnode.testnet.sui.io:443".to_string(),
            package_id: "0x7c5bc185d5378176973581e776d2f52229d9c1a3f8d724dedf17fb7511e6deca"
                .to_string(),
            global_registry_id:
                "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2".to_string(),
            verifier_config_id:
                "0x328a07e8517e75865dfafdb7f980ee1489bd178c50b1ed234460ec91247daac2".to_string(),
            tls_cert_path: None,
            tls_key_path: None,
            elf_path: "thorium-prover/program/elf/thorium-prover-program".to_string(),
        }
    }
}

impl ProverConfig {
    pub fn from_toml_file(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let cfg: Self = toml::from_str(&raw)?;
        Ok(cfg)
    }
}

