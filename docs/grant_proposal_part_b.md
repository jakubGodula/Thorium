# DIGITAL-ECCC-2027-DEPLOY-CYBER-11-DUALUSE — Proposal Part B (Draft)

> **Project Title:** **THORIUM** — Sovereign Zero-Knowledge Early Warning System (EWS) & Integrated Dual-Use Threat Detection Platform  
> **Call:** `DIGITAL-ECCC-2027-DEPLOY-CYBER-11-DUALUSE` (*Dual-Use Technologies* — Digital Europe Programme / European Cybersecurity Competence Centre)  
> **Submission Deadline:** 14 January 2027, 17:00 CET  
> **Instrument:** DIGITAL Simple Grant (€10M topic pool; 50% standard co-funding — verify SME rate up to 75%)  
> **Security Condition:** Article 12(5) of Regulation (EU) 2021/694 (EU ownership, control, and security safeguards)  
> **Starting / Target Maturity:** **TRL 5–6** (code-verified working prototype) → **TRL 8** (operational multi-sector civilian & defence deployment)

---

## 1. Relevance

### 1.1 Problem Statement & European Dual-Use Need
Civilian critical infrastructure operators (NIS2 essential and important entities, national CSIRTs) and European defence networks face synchronized, fast-moving cyber and hybrid campaigns. Existing SIEM/XDR platforms fail across three operational dimensions:
1. **Late Reaction:** Detection occurs after payload execution and lateral movement, without predictive pre-incident scoring or pre-emptive cross-organization immunization.
2. **Siloed Intelligence & OPSEC/GDPR Friction:** Civilian entities cannot share raw telemetry with defence enclaves (or across borders) without risking GDPR violations, exposure of internal network topology, or operational security (OPSEC) leakage.
3. **Non-EU Cloud Lock-In:** Leading commercial XDR platforms depend on proprietary non-EU SaaS control planes and opaque AI backends incompatible with **Article 12(5)** sovereignty requirements and air-gapped defence environments.

### 1.2 Alignment with Call Objectives
**Thorium** bridges civilian and defence cybersecurity operations in a single, self-hostable, EU-sovereign platform delivering all four topic outcomes:

| Call Outcome | Thorium Capability | Technical Mechanism |
|---|---|---|
| **Early Warning Systems (EWS)** *(Primary)* | Real-time cross-org campaign detection & pre-emptive endpoint immunization | Sliding-window cross-org burst correlation, `EarlyWarningAdvisory` emission, and automated Linux eBPF LSM (`-EPERM`) blocklist sync |
| **Integrated Threat Detection (AI + ZTA + Digital Twins)** *(Primary)* | Predictive behavioral scoring, continuous endpoint Zero Trust, and safe containment dry-runs | Pluggable `ThreatScorer` (`BaselineThreatScorer` + local ML/ONNX sidecar), continuous `0–100` ZTA trust-to-eBPF enforcement, and non-destructive Digital Twin replay (`POST /api/v1/twin/simulate`) |
| **Secure Data Sharing Framework** *(Supporting)* | GDPR-compliant, OPSEC-safe civilian–defence threat exchange | 108-byte SP1 zkVM `PublicAttestation` (strips hostnames, private IPs, paths, `agent_pubkey`), TLP markings, native TLS 1.3/mTLS, and peer-to-peer enclave federation |
| **Cross-Sector Security Standards** *(Supporting)* | Interoperable EU threat intel, SBOM, and regulatory reporting | STIX 2.1 bundle export/import, CycloneDX 1.5 SBOM export, NIS2 Art. 23(4)(a) 24-hour Early Warning export, MITRE ATT&CK mapping |

### 1.3 Article 12(5) EU Sovereignty & Security-by-Design
- **Zero Non-EU Cloud Dependencies:** Every component (`thorium-agent`, `thorium-control`, `thorium-prover`, `ml-scorer`, and SvelteKit SOC Console) compiles to self-contained binaries/containers deployable on EU-sovereign or air-gapped infrastructure.
- **Air-Gapped Defence Enclave Mode:** Peer-to-peer mTLS federation (`--federation-peer`) exchanges sanitized `EarlyWarningAdvisory` batches and 108-byte zkVM attestations directly between isolated civilian and military control planes with **zero** public internet or public blockchain dependency.
- **Post-Quantum Cryptography (PQC) Readiness:** Modular `ProofBackend` trait in `thorium-core` decouples the v1 SP1 Groth16 prover from future `winterfell`-based PQ STARKs, and TLS 1.3 (`rustls`) provides a clean migration path to hybrid ML-KEM/ML-DSA.

---

## 2. Technical Architecture & Verified Baseline (TRL 5–6)

```mermaid
flowchart LR
    A["Endpoint Agent (thorium-agent + eBPF LSM)"] -->|"TLS 1.3 / Ed25519"| B["Control Plane (thorium-control + SQLite WAL)"]
    A -->|"Unix Socket / TCP"| P["SP1 v6.10 zkVM Prover (thorium-prover)"]
    P -->|"108-byte PublicAttestation"| B
    B -->|"Fail-Open HTTP"| M["ML / ONNX Sidecar (ml-scorer)"]
    B -->|"mTLS Enclave Federation"| F["Peer Enclave Control Plane"]
    B -->|"STIX 2.1 / CycloneDX 1.5 / NIS2 24h"| C["National CSIRT / MISP"]
    B -->|"Pre-Emptive BanHash & ZTA Isolation"| A
    B -->|"HTTPS / WSS"| U["SOC Web Console (SvelteKit 5)"]
```

### Code-Verified Starting Point (Measured as of December 2026)
Unlike conceptual proposals, Thorium enters the project with a fully tested, working prototype:
- **Core Protocol & Rules (`thorium-core`):** `no_std`-compatible Ed25519 `BehavioralEvidence`, canonical **108-byte `PublicAttestation`**, syscall/IP anonymization, `THOR-001..005` declarative detection rules, `ThreatScorer` trait, and ZTA/Digital Twin schemas (**14/14** unit tests passing).
- **Kernel Enforcement & Endpoint Agent (`thorium-ebpf`, `thorium-agent`):** Linux eBPF LSM hooks (`file_open` via `bpf_ima_file_hash`, `bprm_check_security`, `ptrace_access_check`, `socket_connect`, `kernel_module_request`) + `cgroup_skb` egress isolation, persistent Ed25519 identity, TLS 1.3 `wss://`, cross-OS package inventory, 6 live-response actions, and pre-emptive EWS blocklist sync (**9/9** unit tests passing).
- **Control Plane (`thorium-control`):** Native TLS 1.3 / mTLS (`rustls`), embedded **SQLite WAL** (`rusqlite` bundled) with indexed SIEM queries, multi-org RBAC & server-side investigator redaction, cross-org EWS burst correlation, `BaselineThreatScorer` + optional ML sidecar client, continuous ZTA trust scoring (`0–100`), Digital Twin dry-run simulator, STIX 2.1 export/import, CycloneDX 1.5 SBOM, NIS2 24h Early Warning export, and peer-to-peer enclave federation (**23/23** unit tests passing).
- **SP1 v6.10 zkVM Prover (`thorium-prover`):** Compiled RISC-V guest ELF (`thorium-prover-program`, `194 KB`) executing `attest_and_anonymize()` inside `sp1-zkvm v6.10.0`, wired into `thorium-prover --release --features sp1` (`sp1-sdk v6.10.0`, **3/3** unit tests passing). **Real cryptographic BN254 Groth16 proving and verification verified end-to-end on Podman 6.2.1** (`verified=true`, `1,802`-byte serialized proof, `108`-byte `PublicAttestation`, `vkey = 0x00efbb95d37d7d779c5f99715cc07694b15cfb555d5dff85d62c4a98e05058f9`, `~5m11s` pure-CPU proving without GPU; `1.81s` mock ELF execution).
- **Local ML/ONNX Sidecar (`ml-scorer/`):** EU-sovereign Python/ONNX scoring service (`POST /score`, **2/2** unit & live HTTP tests passing).
- **SOC Web Console (`src/`):** 12-route SvelteKit 5 console with wallet-gated entry, live process lineage, EWS advisories, Pre-Incident Warnings, ZTA Trust Scores, Digital Twin Dry-Run UI, and STIX/NIS2/CycloneDX export/import (`svelte-check` **0** errors/warnings; Playwright E2E passing).
- **Live End-to-End Validation:** Automated 7-stage two-enclave integration suite (`tests/e2e/validate_ews_federation.py`) passes **7/7** checks (SQLite WAL + ML sidecar scoring + EWS burst + STIX/NIS2/CycloneDX + Digital Twin `1 ms` dry-run with `0` false positives + Enclave A → Enclave B federation with `0` leaked hostnames).

---

## 3. Implementation Plan & Work Packages (24 Months)

| WP | Title | Timeline | Core Deliverables |
|---|---|---|---|
| **WP1** | **Production Hardening & Cryptographic Certification** | M1–M6 | Full cryptographic SP1 Groth16 GPU/cluster proving benchmarks; hardware HSM key storage for mTLS/Ed25519; PostgreSQL/ClickHouse HA adapter alongside embedded SQLite WAL; PQC hybrid TLS 1.3 & STARK roadmap validation. |
| **WP2** | **Operational Cross-Org EWS & Multi-OS Enforcement** | M3–M12 | Production Linux eBPF LSM packaging (RPM/DEB/Arch); signed Windows Tier-2 ETW/Minifilter & macOS EndpointSecurity (ESF) notarization; automated CSIRT TAXII 2.1 server/client synchronization. |
| **WP3** | **AI Anomaly Models, ZTA Policies & Digital Twin Scale-Out** | M6–M16 | Curated EU dual-use attack/benign telemetry datasets; trained ONNX graph/sequence models for `ml-scorer`; fine-grained ZTA `socket_connect` / micro-segmentation policies; 100k-event Digital Twin replay benchmarking. |
| **WP4** | **Dual-Use Civilian & Defence Enclave Pilots** | M12–M22 | Pilot 1: Civilian NIS2 critical infrastructure + national CSIRT (24h warning & STIX/CycloneDX workflow). Pilot 2: Air-gapped civilian–defence mTLS federated enclave exercise (pre-emptive immunization across security boundaries with zero OPSEC leakage). |
| **WP5** | **Governance, Compliance, Dissemination & Exploitation** | M1–M24 | NIS2 / CRA / GDPR DPIA compliance package; Article 12(5) ongoing security audit; open-standard attestation specification; commercialization & EU public-sector procurement readiness. |

### Key Risks & Mitigations
1. **False-positive pre-emptive blocking on critical infrastructure:** Mitigated via mandatory Digital Twin dry-run preview, default `Monitor-Only` / `Quarantine-On-Confirm` policy tiers, and multi-org + zkVM quorum before `Auto-Block-Verified`.
2. **zkVM Groth16 proving latency on real-time endpoints:** Local eBPF LSM enforcement executes synchronously in `< 50 µs`; zkVM proof generation runs asynchronously off-path on co-located or dedicated GPU/network prover nodes.
3. **Classified/military incompatibility with public ledgers:** All governance and threat-sharing layers run natively over permissioned mTLS enclave federation without requiring any public blockchain.

---

## 4. Impact & Key Performance Indicators (KPIs)

| KPI | Target (TRL 8) | Current Verified Baseline (TRL 5–6) |
|---|---|---|
| **Mean Time to Early Warning (MTTEW)** | `< 15 s` | `< 1 s` (in-memory + SQLite WAL burst correlation) |
| **Cross-Org Pre-Emptive Immunization Time** | `< 10 s` | `< 3 s` (agent poll/sync loop + eBPF map update) |
| **Digital Twin Replay Speed** | `< 3 s` / 10k events | `1 ms` (local E2E burst replay, `0` false positives) |
| **Cross-Enclave PII / Hostname Leakage** | `0` leaked fields | **`0`** verified in automated E2E federation & zkVM tests |
| **SP1 zkVM Groth16 Proving & Verification** | `< 30 s` off-path async (GPU/cluster) | **Verified real BN254 Groth16 (`verified=true`)** on CPU+Podman (`~5m11s` CPU; GPU/cluster acceleration in WP1) |
| **NIS2 Art. 23(4)(a) Early Warning Readiness** | `< 24 h` (1-click) | **1-click JSON export** live in SOC Console |

---

## 5. Pre-Submission Checklist (Dec 13, 2026 → Jan 14, 2027)

- [ ] **Consortium & Eligibility (by Dec 20):** Confirm PICs and **Article 12(5)** EU ownership/control declarations for Lead SME, Civilian Critical Infrastructure / CSIRT pilot partner, and Defence / Dual-Use validation partner.
- [ ] **Budget & Effort Table (by Dec 27):** Allocate person-months across WP1–WP5, hardware/GPU prover cluster costs, and co-funding split.
- [ ] **Letters of Support & Screenshots (by Jan 5):** Capture live SOC Console screenshots (EWS, Pre-Incident Warnings, ZTA Trust, Digital Twin Dry-Run) and collect end-user Letters of Support.
- [ ] **Portal Upload & Early Submission (by Jan 12):** Complete EU Funding & Tenders Portal Part A forms and submit 48 hours ahead of the **14 January 2027, 17:00 CET** deadline.
