use anyhow::Result;
use sp1_sdk::{
    Elf, HashableKey, ProveRequest, Prover, ProverClient, ProvingKey, SP1ProofWithPublicValues,
    SP1Stdin,
};
use std::future::Future;
use std::path::Path;
use thorium_core::{
    BehaviorRule, BehavioralEvidence, ProofBackend, ProofBundle, ProofSystem, PublicAttestation,
};

/// Execution target for the SP1 v6 Groth16 prover backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sp1ProverTarget {
    Cpu,
    Cuda,
    Network,
}

/// Real SP1 v6 Groth16 backend implementing `thorium_core::ProofBackend`.
/// Supports local CPU/Podman, NVIDIA CUDA GPU (`--features sp1-cuda`), and `SP1_PROVER=network`.
pub struct Sp1Groth16Backend {
    elf: Vec<u8>,
    target: Sp1ProverTarget,
}

impl Sp1Groth16Backend {
    pub fn from_elf_path(elf_path: &Path, target: Sp1ProverTarget) -> Result<Self> {
        let elf = std::fs::read(elf_path)?;
        Ok(Self { elf, target })
    }

    fn elf(&self) -> Elf {
        Elf::Dynamic(self.elf.clone().into())
    }
}

fn run_async<F: Future>(fut: F) -> F::Output {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        tokio::task::block_in_place(|| handle.block_on(fut))
    } else {
        tokio::runtime::Runtime::new()
            .expect("failed to create tokio runtime for SP1 prover")
            .block_on(fut)
    }
}

impl ProofBackend for Sp1Groth16Backend {
    fn system(&self) -> ProofSystem {
        ProofSystem::Sp1Groth16
    }

    fn verifying_key(&self) -> Result<Vec<u8>> {
        let elf = self.elf();
        run_async(async move {
            let client = ProverClient::from_env().await;
            let pk = client.setup(elf).await?;
            Ok(pk.verifying_key().bytes32().as_bytes().to_vec())
        })
    }

    fn prove(&self, evidence: &BehavioralEvidence, rule: &BehaviorRule) -> Result<ProofBundle> {
        let mut stdin = SP1Stdin::new();
        stdin.write(evidence);
        stdin.write(rule);

        let elf = self.elf();
        let target = self.target;
        run_async(async move {
            let (vk_bytes, proof) = match target {
                Sp1ProverTarget::Cuda => {
                    #[cfg(feature = "cuda")]
                    {
                        let client = ProverClient::builder().cuda().build().await;
                        let pk = client.setup(elf).await?;
                        let proof = client.prove(&pk, stdin).groth16().await?;
                        (pk.verifying_key().bytes32().as_bytes().to_vec(), proof)
                    }
                    #[cfg(not(feature = "cuda"))]
                    {
                        anyhow::bail!(
                            "sp1-cuda requires building `thorium-prover` with `--features sp1-cuda` on an NVIDIA CUDA host"
                        );
                    }
                }
                Sp1ProverTarget::Network => {
                    let client = ProverClient::from_env().await;
                    let pk = client.setup(elf).await?;
                    let proof = client.prove(&pk, stdin).groth16().await?;
                    (pk.verifying_key().bytes32().as_bytes().to_vec(), proof)
                }
                Sp1ProverTarget::Cpu => {
                    if std::env::var("SP1_PROVER").is_ok() {
                        let client = ProverClient::from_env().await;
                        let pk = client.setup(elf).await?;
                        let proof = client.prove(&pk, stdin).groth16().await?;
                        (pk.verifying_key().bytes32().as_bytes().to_vec(), proof)
                    } else {
                        let client = ProverClient::builder().cpu().build().await;
                        let pk = client.setup(elf).await?;
                        let proof = client.prove(&pk, stdin).groth16().await?;
                        (pk.verifying_key().bytes32().as_bytes().to_vec(), proof)
                    }
                }
            };

            let public_bytes = proof.public_values.as_slice();
            let attestation = PublicAttestation::from_canonical_bytes(public_bytes)?;

            Ok(ProofBundle {
                system: ProofSystem::Sp1Groth16,
                attestation,
                proof_bytes: bincode::serialize(&proof)?,
                vk_bytes,
            })
        })
    }

    fn verify(&self, bundle: &ProofBundle) -> Result<bool> {
        let elf = self.elf();
        let sp1_proof: SP1ProofWithPublicValues = bincode::deserialize(&bundle.proof_bytes)?;
        run_async(async move {
            let client = ProverClient::from_env().await;
            let pk = client.setup(elf).await?;
            Ok(client.verify(&sp1_proof, pk.verifying_key(), None).is_ok())
        })
    }
}
