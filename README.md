# Thorium — Zero-Knowledge XDR, SIEM & Dual-Use Early Warning Platform

Thorium combines **eBPF kernel enforcement** (`aya`), **zero-knowledge proofs** (`SP1` Groth16), **multi-org SIEM/XDR control plane** (`thorium-control`), and **Sui Move smart contracts** to create a privacy-preserving, verifiable threat intelligence and early-warning platform with a SvelteKit 5 SOC console.

## Architecture (Current Implementation)

| Component | Path | Purpose |
|---|---|---|
| **Shared zk/Core Types** | `thorium-core/` | `no_std` `BehavioralEvidence`, 108-byte `PublicAttestation`, `ProofBackend` trait, Ed25519 verification, `THOR-001..005` declarative rule engine, telemetry & SBOM schemas |
| **eBPF Kernel Probes** | `thorium-ebpf/` | `lsm.s/file_open` (`bpf_ima_file_hash`), `bprm_check_security`, `ptrace_access_check`, `socket_connect`, `kernel_module_request` (`-EPERM`) + `cgroup_skb` network isolation |
| **Endpoint Agent** | `thorium-agent/` | Persistent Ed25519 identity, `aya` loader, cross-OS SBOM/posture inventory, live response (`kill`, `quarantine`, `isolate`), TLS 1.3 `wss://` server, prover & control-plane client |
| **Control Plane** | `thorium-control/` | Multi-org telemetry ingestion, SIEM search/histogram, sliding-window brute-force correlation, `ppid → pid` lineage, OSV CVE matching, UDP syslog, Group Policy RBAC & server-side redaction |
| **zk Proof Generator** | `thorium-prover/` | Standalone dual-mode (`colocated` Unix socket / `remote` TCP) prover + `sp1-adapter/` + `program/` |
| **Sui Move Contracts** | `move/` | `thorium::org` (fleets, Group Policy Engine, single/bulk SHA-256 device invites), `thorium::registry`, `thorium::verifier` (`sui::groth16`) |
| **SOC Web Console** | `src/` | SvelteKit 2 / Svelte 5 dashboard with Slush Wallet onboarding, live process lineage, SIEM threat hunt, incident workbench, IAM management, and zkVM proof inspection |

## Planned Extensions — Dual-Use EWS & Integrated Threat Detection

Thorium is being extended toward an EU-sovereign **Early Warning System (EWS)** and **Integrated Threat Detection System** aligned with `DIGITAL-ECCC-2027-DEPLOY-CYBER-11-DUALUSE` (see [docs/ews_application_requirements.md](docs/ews_application_requirements.md) and [docs/adr.md](docs/adr.md)):

- **Cross-Org Early Warning System (EWS):** Sliding-window burst correlation across hosts/orgs (`epoch_day` attestations & alerts), structured `EarlyWarningAdvisory` emission, NIS2 24h warning exports, and pre-emptive eBPF blocklist immunization.
- **Integrated Threat Detection (AI + ZTA + Digital Twins):** Pluggable `ThreatScorer` (statistical baseline + ML sidecar) for pre-incident warnings, continuous endpoint ZTA trust scoring wired to dynamic eBPF policies, and a Digital Twin replay engine to dry-run containment rules against recorded `events.jsonl` before live rollout.
- **EU Sovereignty & Interoperability:** Native TLS 1.3 / mTLS federation for civilian–military enclaves, STIX 2.1 / TAXII 2.1 & CycloneDX 1.5 exports, TLP markings, and a Post-Quantum Cryptography (PQC) migration path.

## Documentation

* [EWS & Integrated Threat Detection — Application Requirements & Execution Plan](docs/ews_application_requirements.md)
* [Architecture Decision Record (ADR)](docs/adr.md)
* [Project Summary](docs/project_summary.md)
* [System Status & Gap Audit](docs/system_status_and_gaps.md)
* [zkVM Privacy Design](docs/zkvm_privacy_design.md)
* [OS & Kernel Requirements](docs/os_requirements.md)
* [Done & To-Do List](docs/done_and_todo.md)

## Quickstart & Verification

### 1. Rust Workspace Tests (`thorium-core`, `thorium-prover`, `thorium-agent`, `thorium-control`)
```bash
cargo test --offline -p thorium-core -p thorium-prover -p thorium-agent -p thorium-control
```

### 2. Sui Move Tests & Devnet Deployment
```bash
sui move test --path move
./scripts/deploy_devnet.sh
```

### 3. End-to-End Agent → Prover Integration Demo
```bash
./scripts/demo_e2e.sh
```

### 4. Web UI Typecheck, Build & Dev Server
```bash
bun run check && bun run build
bun run dev
```
