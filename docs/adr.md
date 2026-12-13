# Architecture Decision Record (ADR): Thorium Zero-Knowledge XDR, EWS & Integrated Threat Detection Platform

**Date:** 2026-11-13 (Updated: 2026-12-09)  
**Status:** Accepted (v1 Core XDR/SIEM/zkVM) · Proposed (v2 EWS, AI/ZTA/Digital Twin & Dual-Use Extensions)  
**Scope:** v1 Prototype + v2 Dual-Use EWS & Integrated Threat Detection (`DIGITAL-ECCC-2027-DEPLOY-CYBER-11-DUALUSE`)  

---

## 1. Context & Current Repository Baseline

The `thorium` repository currently contains an early-stage prototype across three components:

| Component | Current Implementation | Gap vs. PRD |
|---|---|---|
| **Agent** (`thorium-agent/src/main.rs`) | Rust binary using `sysinfo`, `ed25519-dalek`, and `tokio`. Generates an ephemeral keypair, logs high-CPU processes 3 times, signs JSON payloads, and prints mock Sui sync/report messages to stdout. | No `aya` eBPF kernel probes, no rule enforcement, no network isolation, no WebSocket server, no prover evidence shipping, no real Sui RPC polling. |
| **Smart Contracts** (`move/sources/thorium.move`) | Single `thorium::config` module with `XDRConfig` shared object (`admin`, `authorized_nodes`, `immutable_rules_hash`, `threat_threshold`) and `add_node`, `update_rules`, `set_threshold` entry functions. | Missing multi-org management, prover fleet designation, public registries (malicious binaries, behaviors, blocking rules), node revocation, and on-chain zk proof verification. |
| **Web UI** (`src/`) | SvelteKit 2 / Svelte 5 app with `@mysten/sui` (`devnet` client in `src/lib/sui.ts`). Routes for `/`, `/threats`, `/nodes` use hardcoded mock data and `alert()` stubs. Sidebar links to missing `/config` and `/settings` routes. | No real Sui wallet integration (unused React `@mysten/dapp-kit` in `package.json`), no WebSocket client for live telemetry, no registry views, no org/prover fleet management. |
| **zk Proof Generator** | *Does not exist in repository.* | Needs standalone binary with co-located/remote modes, modular proof backend, and Sui proof submission. |

```mermaid
flowchart LR
    subgraph Device["Monitored Endpoint (Linux eBPF / Cross-OS)"]
        Kernel["eBPF LSM & cgroup_skb Probes (thorium-ebpf)"]
        Agent["thorium-agent (Ed25519, SBOM, Live Response)"]
        Kernel <-->|"Maps / RingBuf"| Agent
    end

    subgraph Control["Org Control Plane (thorium-control)"]
        IngestCP["Ingestion, SIEM, Lineage & OSV CVE"]
        EWS["EWS Burst Correlator & ThreatScorer (v2)"]
        ZTA["ZTA Trust & Digital Twin Replay (v2)"]
        Fed["STIX 2.1 / TAXII / mTLS Federation (v2)"]
        IngestCP --> EWS --> ZTA
        EWS <--> Fed
    end

    subgraph Prover["thorium-prover (Co-located or Remote)"]
        Ingest["Evidence Receiver (UDS / TLS)"]
        ZK["Modular ProofBackend (SP1 Groth16 -> PQC STARK)"]
        Submit["Attestation Submitter"]
        Ingest --> ZK --> Submit
    end

    subgraph Chain["Governance & Registry (Sui Move / Permissioned Enclave)"]
        Org["thorium::org (Fleet, RBAC, Device Invites)"]
        Ver["thorium::verifier (108-byte PublicAttestation)"]
        Reg["thorium::registry (Binaries, Behaviors, Rules)"]
        Ver --> Reg
    end

    UI["SvelteKit 5 SOC Console (Wallet-Gated)"]

    Agent -->|"Signed Telemetry & Inventory"| IngestCP
    Agent -->|"Signed Evidence"| Ingest
    ZTA -->|"Pre-Emptive Rules & ZTA Policies"| Agent
    Agent <-->|"TLS 1.3 WebSocket"| UI
    Control <-->|"API / WS (Redacted for Community)"| UI
    Submit -->|"Submit Proof"| Ver
    UI <-->|"Wallet & RPC"| Chain
```

---

## 2. Architectural Decisions

### ADR-001: Modular zkVM Layer with SP1 + Groth16 Wrapping for Sui Verification
* **Decision:** Build the zk proof generator (`thorium-prover`) around a Rust trait (`ProofBackend`) that abstracts proof generation and verification from evidence ingestion and Sui submission. For v1, implement this trait using **SP1** (`sp1-sdk`) with Groth16 recursion/wrapping (supporting both local Docker/CPU proving and `SP1_PROVER=network` via configuration), and verify proofs on Sui via `sui::groth16`.
* **Rationale:**
  * Sui Move provides native, gas-efficient `sui::groth16` verification (BN254 / BLS12-381), whereas verifying raw STARKs in Move is cost-prohibitive for an 8-week MVP.
  * Isolating the prover behind `ProofBackend` satisfies the PRD constraint that the proof layer must be swappable to `winterfell`-based post-quantum STARKs in Project 2 without rewriting the agent, evidence format, or fleet orchestration.
* **Consequences:**
  * Public inputs to the zk circuit must be standardized early (e.g., `binary_sha256`, `behavior_pattern_id`, `evidence_commitment`, `nullifier/anonymity_tag`) so that sensitive host details (IPs, usernames, paths) never appear on-chain.
  * Verify exact SP1 BN254 Groth16 proof & verifying key (VK) byte serialization against `sui::groth16` on `devnet` in Week 1–2 before building the full circuit.
  * Verifying keys (VK) will be stored in the `thorium::verifier` Move module during deployment/upgrade.

### ADR-002: Standalone Dual-Mode Prover Binary (`co-located` vs. `remote`)
* **Decision:** Package `thorium-prover` as an independent binary in a Cargo workspace, configured via CLI flags / TOML (`mode = "colocated" | "remote"`).
  * **Co-located mode:** Listens on a local Unix domain socket (or `127.0.0.1`) on high-spec workstations alongside `thorium-agent`.
  * **Remote mode:** Listens on a TLS-secured HTTP/gRPC endpoint on a dedicated server, verifying the sending agent's Ed25519 signature against the org's on-chain `authorized_nodes` list.
* **Rationale:** Operators can switch deployment topology via configuration with zero code changes, matching PRD §4.2 and §4.4.
* **Consequences:** Evidence payloads must be self-contained, deterministic, and signed by the agent's persistent Ed25519 key (replacing the current ephemeral `OsRng` keypair in `thorium-agent/src/main.rs`).

### ADR-003: eBPF Agent Architecture with `aya`, `bpf_ima_file_hash`, & TLS 1.3 WebSockets
* **Decision:** Restructure `thorium-agent` into an `aya` workspace (`thorium-ebpf` kernel crate + `thorium-agent` userspace daemon).
  * **Identity:** Persist the agent's Ed25519 keypair on disk (e.g., `/etc/thorium/agent.key`, `0600`) so on-chain org registration survives restarts.
  * **Monitoring & Enforcement:** Use `aya` eBPF programs (`tracepoint`/`sched_process_exec` for execution telemetry and `lsm/bprm_check_security` using `bpf_ima_file_hash` for synchronous pre-execution blocking returning `-EPERM`) backed by eBPF `HashMap`s populated from the Sui blocking rules registry.
  * **Network Isolation:** Implement cgroup/egress filtering in eBPF that blocks unauthorized outbound traffic when a host is isolated, while **explicitly allowlisting** the Sui fullnode RPC, the configured remote prover endpoint, and the local/org WebSocket UI listener.
  * **Persistent UI Connection:** Run a TLS 1.3 `wss://` WebSocket server (`tokio-tungstenite` + `tokio-rustls`) in `thorium-agent` so the SvelteKit UI streams live telemetry directly from the agent without browser mixed-content blocks or a centralized backend.
* **Rationale:** Meets PRD §4.1 requirements for real eBPF enforcement, rule syncing, and maintaining UI connectivity during network isolation, with zero race window on blocked binaries and in-kernel hash lookup via IMA.
* **Consequences:** Requires Linux kernel **5.18+** with BTF (`CONFIG_DEBUG_INFO_BTF=y`), `CONFIG_BPF_LSM=y`, `CONFIG_IMA=y` (with an active IMA measurement policy), `bpf` enabled in `/sys/kernel/security/lsm`, and `CAP_BPF` / `CAP_NET_ADMIN` privileges (tracked in `os_requirements.md`).

### ADR-004: Modular Sui Move Package (`thorium::org`, `thorium::registry`, `thorium::verifier`)
* **Decision:** Replace the single `thorium::config::XDRConfig` prototype in `move/sources/thorium.move` with three focused Move modules:
  1. `thorium::org`: Permissionless organization creation (`create_org` -> `Organization` shared object + `OrgAdminCap`), monitored device fleet (add/revoke), designated prover node fleet (org-owned or shared pool), and **public or private rule/binary lists** owned by the org. Agents only enforce lists their org has approved/subscribed to.
  2. `thorium::registry`: Publicly readable shared registries for **Malicious Binaries** (SHA-256 -> zk-verified metadata), **Behavior Patterns**, and **Blocking/Security Rules** (versioned, readable by all agents).
  3. `thorium::verifier`: Stores Groth16 verifying keys and exposes entry functions that check for existing/duplicate binary hashes before verifying a submitted zk proof (`sui::groth16`) and writing new entries into `MaliciousBinaryRegistry` or `BehaviorRegistry`.
* **Rationale:** Enables anyone to create an org and curate public or private lists without risking global rule poisoning, while enforcing cryptographic proof verification and deduplication before public registry writes.
* **Consequences:**
  * `move/Move.toml` (`framework/devnet`) and `src/lib/sui.ts` (`devnet`) are aligned on **Sui Devnet** for the 8-week MVP.
  * Include a one-command **publish + seed script** to redeploy contracts, upload the Groth16 VK, seed sample org/rules, and update IDs after periodic `devnet` state wipes.

### ADR-005: Decentralized SvelteKit UI with Wallet Standard & Direct RPC/WS
* **Decision:** Keep the existing SvelteKit 2 / Svelte 5 frontend (`src/`), remove the unused React packages (`@mysten/dapp-kit`, `@tanstack/react-query`) from `package.json`, and integrate `@mysten/wallet-standard` + `@mysten/sui` directly in Svelte stores.
* **Rationale:** Eliminates React-in-SvelteKit dependency conflicts while preserving the "no centralized backend" constraint: all state mutations go directly through the user's Sui wallet, and live logs stream directly over WebSockets from `thorium-agent`.
* **Consequences:** `src/routes/+layout.svelte` must be updated from the hardcoded `"Sui Mainnet Connected"` label to reflect **Sui Devnet** (matching `src/lib/sui.ts`).

### ADR-006: Cross-Platform Agent Abstraction (`EnforcementEngine` for Linux, macOS, Windows)
* **Decision:** Abstract kernel enforcement and network isolation behind `thorium_agent::engine::EnforcementEngine` (`thorium-agent/src/engine.rs`), gating `aya` under `#[cfg(target_os = "linux")]` so the agent control plane (identity, Sui RPC sync, TLS 1.3 `wss://`, prover shipping) compiles cleanly across Linux, macOS, and Windows.
* **Platform Backends:**
  * **Linux:** `aya` eBPF (`lsm/bprm_check_security` + `cgroup_skb` egress isolation).
  * **macOS:** Apple Endpoint Security Framework (`ES_EVENT_TYPE_AUTH_EXEC` for synchronous pre-execution blocking) + `pf` / `NEFilterDataProvider` for network isolation.
  * **Windows:** ETW (`Microsoft-Windows-Kernel-Process` / `Kernel-File`) + WDAC/AppLocker (v1) or signed Minifilter driver (v2) + WFP (`FwpmEngineOpen0`) for network isolation; `tcp://127.0.0.1` for co-located prover IPC.
* **Consequences:** Production macOS requires Apple Developer ID + `com.apple.developer.endpoint-security.client` entitlement; production Windows kernel Minifilter requires EV Code Signing + Microsoft WHQL attestation.

---

## 3. v2 Architectural Decisions (Control Plane, EWS & Dual-Use Extensions)

### ADR-007: Persistent Multi-Org Control Plane (`thorium-control`) & Server-Side Redaction *(Implemented v1 · Hardening in Phase 0)*
* **Decision:** Introduce an org-scoped Rust control plane (`thorium-control`) for SIEM ingestion, `THOR-001..005` rule evaluation, sliding-window correlation, `ppid → pid` process lineage, OSV CVE matching, live-response queueing, and deterministic server-side redaction for `Community Investigators` (`anonymized_only = true`), while keeping cross-org public sharing strictly limited to 108-byte zkVM `PublicAttestation`s.
* **Phase 0 Hardening:** Add native TLS 1.3 / mTLS termination to `thorium-control` and migrate persistence from `state.json` + flat `events.jsonl` scans to an embedded indexed SQLite (WAL) store while preserving JSONL export for audit and Digital Twin replay.

### ADR-008: Cross-Org Early Warning System (EWS) & Pre-Emptive Fleet Immunization *(Proposed — Phase 1)*
* **Decision:** Extend `thorium-core` with canonical `EwsSignal`, `EarlyWarningAdvisory`, `TlpLevel`, and `ResponseTier` schemas, and add a sliding-window burst correlator in `thorium-control` that detects emerging multi-host / multi-org campaigns across `epoch_day` attestations and SIEM alerts.
* **Enforcement:** Verified high-confidence advisories are synced to subscribed `thorium-agent` instances to update eBPF LSM hash/socket blocklists *before* local execution (`-EPERM`), governed by per-org response tiers (`Monitor-Only`, `Quarantine-On-Confirm`, `Auto-Block-Verified`).
* **Rationale:** Turns isolated endpoint detections into a pre-emptive European/cross-fleet Early Warning System without exposing victim identities.

### ADR-009: Integrated Threat Detection — Pluggable AI Scoring, Dynamic ZTA Trust & Digital Twin Replay *(Proposed — Phases 2–3)*
* **Decision:** Layer three integrated capabilities onto `thorium-control` and `thorium-agent` without adding latency or fragility to the synchronous eBPF kernel path:
  1. **AI / Predictive Scoring (`ThreatScorer`):** Start with a zero-dependency statistical baseline scorer (`ppid → pid` lineage rarity, `capability_bitmask` spikes, unpatched OSV CVE + exposed network correlation) behind an async trait that also supports optional local ML/ONNX sidecars.
  2. **Dynamic ZTA Trust Enforcement:** Compute a continuous `0–100` endpoint trust score from cryptographic identity, eBPF health, posture checks, CVEs, and open alerts; automatically tighten eBPF `socket_connect` / `cgroup_skb` policies when trust drops below org thresholds.
  3. **Digital Twin Containment Replay:** Replay recorded `events.jsonl` + `HostInventorySnapshot` state against candidate rules and EWS/ZTA policies (`POST /api/v1/twin/simulate`) to quantify blast radius and false-positive rate prior to live enforcement.

### ADR-010: Dual-Use EU Sovereignty, Federated Enclaves, Standards & PQC Readiness *(Proposed — Phase 4)*
* **Decision:** Support **permissioned / mTLS peer-to-peer control-plane federation** alongside public Sui `devnet` so civilian and defence enclaves can exchange verified 108-byte attestations on EU-sovereign or air-gapped infrastructure in compliance with **Digital Europe Article 12(5)** and **GDPR**.
* **Interoperability & PQC:** Add **STIX 2.1 / TAXII 2.1** threat-bundle exchange, **CycloneDX 1.5** SBOM export, **Sigma YAML** rule import, and **NIS2 Art. 23(4)(a)** 24-hour early-warning templates. Preserve a clean **Post-Quantum Cryptography (PQC)** migration path via `ProofBackend` (STARKs) and hybrid ML-KEM / ML-DSA for TLS 1.3 and telemetry signing.
