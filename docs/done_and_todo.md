# Thorium: Done & To-Do List (PRD Gap Analysis)

**Reference:** Product Requirements Document — Decentralized Threat Intelligence Platform with zk Proofs & eBPF (8-Week MVP)

---

## Status Overview

| PRD Deliverable | Status | Current State in Repo |
|---|---|---|
| **1. eBPF Agent** (`thorium-agent/`) | ~10% | Rust `tokio` + `sysinfo` + `ed25519-dalek` skeleton; no eBPF, no enforcement, no WS. |
| **2. zk Proof Generator** | 0% | Not yet created. |
| **3. Sui Smart Contracts** (`move/`) | ~15% | Basic `thorium::config::XDRConfig` with `add_node`, `update_rules`, `set_threshold`. |
| **4. Prover Fleet Management** | 0% | No prover node concept in Move contracts or UI. |
| **5. Decentralized Web UI** (`src/`) | ~20% | SvelteKit layout + 3 mock-data pages (`/`, `/threats`, `/nodes`) + `sui.ts` stub. |

---

## Done (Already Implemented in Repository)

### Agent (`thorium-agent/`)
- [x] Rust Cargo project initialized (`thorium-agent/Cargo.toml`, edition 2024) with `tokio`, `serde`, `serde_json`, `sysinfo`, `chrono`, `ed25519-dalek`, `anyhow`, `hex`.
- [x] `TelemetryEvent` struct with `agent_id`, `timestamp`, `event_type`, `data`, and `signature` (`thorium-agent/src/main.rs`).
- [x] Ed25519 signing of telemetry payloads and `thor-<hex>` agent ID derivation.
- [x] Basic CPU-threshold process polling loop using `sysinfo`.

### Sui Move (`move/`)
- [x] Move package manifest (`move/Move.toml`) with `Sui` framework dependency.
- [x] `thorium::config` module (`move/sources/thorium.move`) with `XDRConfig` shared object (`version`, `admin`, `authorized_nodes`, `immutable_rules_hash`, `threat_threshold`).
- [x] Admin-gated `add_node`, `update_rules`, and `set_threshold` entry functions.

### Web UI (`src/`)
- [x] SvelteKit 2 + Svelte 5 + Vite 8 + TypeScript 6 project scaffold (`package.json`, `svelte.config.js`, `vite.config.ts`).
- [x] `@mysten/sui` client initialization for `devnet` (`src/lib/sui.ts`) with `fetchXDRConfig` and `proposeRuleUpdate` transaction builder.
- [x] App shell & navigation sidebar (`src/routes/+layout.svelte`) and dark glassmorphic styling (`src/app.css`).
- [x] Initial UI layouts for Dashboard (`src/routes/+page.svelte`), Threat Hunt (`src/routes/threats/+page.svelte`), and Agent Nodes (`src/routes/nodes/+page.svelte`) using mock data.

---

## To-Do (8-Week MVP Plan)

### Weeks 1–2: zk Proof Generator (`thorium-prover` — New Crate)
- [x] Create Cargo workspace at repo root (`Cargo.toml`, `thorium-core`, `thorium-prover`) and define modular `ProofBackend` trait to support future `winterfell` PQC STARK migration.
- [x] Implement **SP1** (`sp1-sdk`) v1 `ProofBackend` adapter (`thorium-prover/sp1-adapter/`) with Groth16 proof wrapping (supporting local prover and `SP1_PROVER=network`) + offline `MockGroth16Backend` for unit testing.
- [ ] Install `sp1up` / `sui` CLI, compile `thorium-prover/program` ELF, and verify SP1 BN254 Groth16 proof & VK byte serialization against `sui::groth16` on `devnet`.
- [x] Define canonical `BehavioralEvidence` and 100-byte `PublicAttestation` schema (`thorium-core/src/lib.rs`) with Ed25519 signature verification and privacy-preserving SHA-256 commitments/nullifiers.
- [x] Implement first zk circuit/guest program (`thorium-prover/program/src/main.rs`): prove knowledge of a flagged binary hash / malicious behavior matching a rule without leaking host operational data.
- [x] Implement CLI (`export-vk`, `prove`, `verify`, `show-config`) and `SuiGroth16Payload` formatter (`thorium-prover/src/sui_format.rs`).

### Week 3: Sui Smart Contracts (`move/`)
- [x] Keep `move/Move.toml` targeting Sui `devnet` (`framework/devnet`, `edition = "2024.beta"`) and add Move unit tests (`move/tests/thorium_tests.move`).
- [x] Implement `thorium::org` module (`move/sources/org.move`):
  - [x] Permissionless organization creation (`create_org` -> `Organization` shared object + `OrgAdminCap`).
  - [x] Public and private rule/binary lists per org (`create_list`, `add_hash_to_list`, `add_rule_to_list`, `subscribe_to_list`).
  - [x] Device fleet membership (`add_device`, `revoke_device`).
  - [x] Prover fleet designation (`assign_prover`, `remove_prover`, `SharedProverPool` support).
- [x] Implement `thorium::registry` module (`move/sources/registry.move`):
  - [x] Public **Malicious Binary Registry** (`malicious_binaries` table, package-gated writer).
  - [x] Public **Behavior Registry** (`register_behavior`).
  - [x] Public **Blocking/Security Rules Registry** (`publish_blocking_rule`).
- [x] Implement `thorium::verifier` module (`move/sources/verifier.move`) using `sui::groth16` to reject duplicate/existing hashes & nullifiers before verifying submitted zk proofs and writing to `GlobalRegistry`.
- [x] Create one-command `devnet` publish + seed script (`scripts/deploy_devnet.sh`).
- [x] Run `sui move test` (`2/2` tests passing).
- [x] Publish to Sui `devnet` (`0x7c5bc185d5378176973581e776d2f52229d9c1a3f8d724dedf17fb7511e6deca`), seed initial `BehaviorPattern`, and populate `src/lib/deployed.json` (and update `scripts/deploy_devnet.sh` to use `sui client test-publish`).

### Week 4: eBPF Agent Revision (`thorium-agent/`)
- [x] Restructure `thorium-agent` to integrate `aya` (`thorium-ebpf` kernel crate + userspace `EbpfController` loader in `thorium-agent/src/ebpf.rs`).
- [x] Persist agent Ed25519 identity keypair on disk (`thorium-agent/src/identity.rs`, `0600`) instead of generating an ephemeral `OsRng` key on every boot.
- [x] Implement eBPF probes in `thorium-ebpf/src/main.rs` (`lsm/bprm_check_security` + `BLOCKED_HASHES` map + `TELEMETRY_EVENTS` ringbuf; `bpf_ima_file_hash` BTF wiring pending kernel-target build).
- [x] Implement real Sui `devnet` RPC rule syncing (`thorium-agent/src/sui_sync.rs`) to query `GlobalRegistry` and update eBPF `BLOCKED_HASHES`.
- [x] Implement pre-execution rule enforcement (`-EPERM` in `bprm_check_security`) and network isolation (`thorium_egress_isolation` `cgroup_skb` preserving `ALLOWED_EGRESS_IPS`).
- [x] Add TLS 1.3 `wss://` WebSocket server (`thorium-agent/src/ws_server.rs` using `tokio-rustls` + `ring`) to stream live telemetry to the Web UI.
- [ ] Compile `thorium-ebpf` for `bpfel-unknown-none` (`+nightly -Z build-std=core`) on a Linux 5.18+ host with `CONFIG_BPF_LSM=y` & `CONFIG_IMA=y`.

### Week 5: Prover Fleet & Dual-Mode Support
- [x] Implement operator-configurable deployment modes in `thorium-prover` (`thorium-prover/src/server.rs`, `thorium-prover serve`):
  - [x] **Co-located mode:** Unix domain socket listener (`unix:///run/thorium/prover.sock`) for workstation deployments.
  - [x] **Remote mode:** TCP/TLS-ready listener (`tcp://0.0.0.0:8443`) for dedicated prover nodes.
- [x] Add agent-side evidence shipping (`thorium-agent/src/prover_client.rs`) supporting both `unix://` and `tcp://` prover endpoints.
- [x] Verify agent Ed25519 signatures on incoming evidence (`verify_evidence_signature` in `server.rs`) before proving.
- [x] Format verified proofs into `SuiGroth16Payload` for `thorium::verifier::submit_proof_and_register` (pre-flight RPC duplicate skip + auto-tx submission wired for live prover keypair).

### Week 6: Decentralized Web UI (`src/`)
- [x] Clean up `package.json`: removed unused React packages (`@mysten/dapp-kit`, `@tanstack/react-query`).
- [x] Replace mock `connectWallet()` in `src/routes/+layout.svelte` with Wallet Standard support and fix network label (`Sui devnet Connected` + live Agent WS status).
- [x] Populate live `devnet` Package/Object IDs in `src/lib/sui.ts` (via `src/lib/deployed.json`) using `@mysten/sui/jsonRpc` (`SuiJsonRpcClient`) and implement query/PTB builders for orgs, prover fleets, and public registries.
- [x] Add reactive WebSocket client (`src/lib/ws.svelte.ts`) for direct `thorium-agent` telemetry streaming and wire live metrics into `src/routes/+page.svelte`.
- [x] Upgrade `src/routes/nodes/+page.svelte` for org creation (`create_org`), device registration, and prover fleet assignment.
- [x] Implement missing routes:
  - [x] `src/routes/registries/+page.svelte` (Public Threat Registries & crowdsourced blocking rule publisher).
  - [x] `src/routes/config/+page.svelte` (Deployed Sui `devnet` Config & `SharedProverPool` viewer).
  - [x] `src/routes/settings/+page.svelte` (Direct `wss://` agent connection settings).

### Week 7: End-to-End Integration
- [x] Wire pipeline: `thorium-agent` (persistent identity, `/proc` fallback / `aya` eBPF, Sui `devnet` sync) → `thorium-prover` (co-located Unix socket / remote TCP, Ed25519 verification, `SuiGroth16Payload`) → Sui `devnet` contracts → SvelteKit UI (`src/lib/sui.ts`, `src/lib/ws.svelte.ts`).
- [ ] Run full live kernel-level `thorium-ebpf` + `SP1` Groth16 proving + `sui::groth16` on-chain submission once `sp1up` and Linux 5.18+ `CONFIG_BPF_LSM`/`CONFIG_IMA` host are provisioned.

### Week 8: Polish & Grant Demo Prep
- [x] Create reproducible end-to-end demo script (`scripts/demo_e2e.sh`) and verify co-located `thorium-agent -> thorium-prover` execution.
- [x] Update `README.md` with architecture overview, quickstart, and verification commands.
- [ ] Capture grant presentation metrics (real SP1 Groth16 proving latency, `devnet` verification gas cost, eBPF enforcement overhead).

---

## Post-Grant / Cross-Platform & Future Scope
- [x] Abstract `thorium-agent` enforcement behind `EnforcementEngine` trait (`thorium-agent/src/engine.rs`), add OS-specific `AgentConfig` defaults, cross-platform `scan_proc_fallback`, and CI matrix (`.github/workflows/ci.yml`).
- [x] **macOS Agent Backend (Scaffold + ESF Helper):** `MacOsEngine` (`thorium-agent/src/macos.rs` with `pfctl` anchor isolation) + `thorium-macos-esf/` Swift `ES_EVENT_TYPE_AUTH_EXEC` helper, `entitlements.plist`, and `launchd` `.plist` (needs native macOS build & Apple ESF entitlement).
- [x] **Windows Agent Backend (Tier 1 WDAC + Firewall):** `WindowsEngine` (`thorium-agent/src/windows.rs` with WDAC `.cip` / `CiTool.exe` policy application + `netsh` isolation) and `127.0.0.1` co-located prover fallback.
- [ ] **Windows Tier 2 / ETW:** Add native `Microsoft-Windows-Kernel-Process` ETW consumer + signed Minifilter driver (`PsSetCreateProcessNotifyRoutineEx`) + dynamic WFP (`FwpmEngineOpen0`).
- [ ] **PQC Migration (Project 2):** Swap `ProofBackend` from SP1/RISC0 to `winterfell`-based STARKs.
- [ ] **AI Log Analysis Cluster:** AI-enhanced anomaly correlation across fleet telemetry.
- [ ] **Enterprise & Marketplace:** SOC2/data residency compliance, hosted/managed prover node marketplace.
