use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::sync::Arc;
use thorium_core::{BehaviorRule, BehavioralEvidence, ProofBundle};
use thorium_prover::{
    build_backend, serve, BackendKind, ProverConfig, ProverMode, SuiGroth16Payload,
};

#[derive(Parser)]
#[command(name = "thorium-prover", about = "Thorium standalone zk proof generator")]
struct Cli {
    /// Path to optional TOML configuration file
    #[arg(long)]
    config: Option<PathBuf>,

    /// Override deployment mode (colocated | remote)
    #[arg(long)]
    mode: Option<String>,

    /// Override proof backend (ark-groth16 | sp1-local | sp1-cuda | sp1-network | mock | winterfell)
    #[arg(long)]
    backend: Option<String>,

    /// Override compiled SP1 ELF path
    #[arg(long)]
    elf: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate a zk proof + Sui Groth16 payload from JSON evidence and rule files
    Prove {
        #[arg(long)]
        evidence: PathBuf,
        #[arg(long)]
        rule: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Verify a ProofBundle JSON file
    Verify {
        #[arg(long)]
        bundle: PathBuf,
    },
    /// Export the verifying key bytes (hex) for `thorium::verifier` deployment
    ExportVk,
    /// Print effective configuration
    ShowConfig,
    /// Run prover daemon in co-located (Unix socket) or remote (TCP) mode
    Serve,
}

fn parse_mode(s: &str) -> Result<ProverMode> {
    match s {
        "colocated" => Ok(ProverMode::Colocated),
        "remote" => Ok(ProverMode::Remote),
        other => anyhow::bail!("unknown mode `{other}`; expected `colocated` or `remote`"),
    }
}

fn parse_backend(s: &str) -> Result<BackendKind> {
    match s {
        "ark-groth16" => Ok(BackendKind::ArkGroth16),
        "sp1-local" => Ok(BackendKind::Sp1Local),
        "sp1-cuda" => Ok(BackendKind::Sp1Cuda),
        "sp1-network" => Ok(BackendKind::Sp1Network),
        "mock" => Ok(BackendKind::Mock),
        "winterfell" => Ok(BackendKind::Winterfell),
        other => anyhow::bail!("unknown backend `{other}`"),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = match &cli.config {
        Some(path) => ProverConfig::from_toml_file(path)?,
        None => ProverConfig::default(),
    };

    if let Some(m) = &cli.mode {
        cfg.mode = parse_mode(m)?;
    }
    if let Some(b) = &cli.backend {
        cfg.backend = parse_backend(b)?;
    }
    if let Some(e) = &cli.elf {
        cfg.elf_path = e.to_string_lossy().to_string();
    }

    match cli.command {
        Commands::ShowConfig => {
            println!("{}", serde_json::to_string_pretty(&cfg)?);
        }
        Commands::Serve => {
            let backend: Arc<dyn thorium_core::ProofBackend> = Arc::from(build_backend(&cfg)?);
            serve(cfg, backend).await?;
        }
        Commands::ExportVk => {
            let backend = build_backend(&cfg)?;
            let vk = backend.verifying_key()?;
            println!("{}", hex::encode(vk));
        }
        Commands::Prove {
            evidence,
            rule,
            out,
        } => {
            let backend = build_backend(&cfg)?;
            let ev: BehavioralEvidence = serde_json::from_reader(std::fs::File::open(evidence)?)?;
            let rl: BehaviorRule = serde_json::from_reader(std::fs::File::open(rule)?)?;
            let bundle = backend.prove(&ev, &rl)?;
            let sui_payload = SuiGroth16Payload::from_bundle(&bundle);

            let output = serde_json::json!({
                "bundle": bundle,
                "sui_payload": sui_payload,
            });
            let json = serde_json::to_string_pretty(&output)?;
            if let Some(out_path) = out {
                std::fs::write(out_path, &json)?;
            } else {
                println!("{json}");
            }
        }
        Commands::Verify { bundle } => {
            let backend = build_backend(&cfg)?;
            let b: ProofBundle = serde_json::from_reader(std::fs::File::open(bundle)?)?;
            let ok = backend.verify(&b)?;
            println!("verified={ok}");
            if !ok {
                std::process::exit(1);
            }
        }
    }

    Ok(())
}

