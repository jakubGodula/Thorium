# Thorium — Early Warning System (EWS) & Integrated Threat Detection
## Application Requirements Draft & Phased Execution Plan

> **Target Call:** `DIGITAL-ECCC-2027-DEPLOY-CYBER-11-DUALUSE` (*Dual-Use Technologies* — Digital Europe Programme / ECCC)  
> **Call Window:** 1 September 2026 – **14 January 2027, 17:00 CET** *(~5 weeks remaining)*  
> **Instrument & Topic Budget:** DIGITAL Simple Grant (€10M topic pool; standard 50% co-funding — verify SME rate up to 75% in the official Call Document)  
> **Special Condition:** Subject to **Article 12(5) of the Digital Europe Programme Regulation** (strict EU ownership/control & security safeguards).

---

## 0. Call Fit & Strategic Positioning (`DIGITAL-ECCC-2027-DEPLOY-CYBER-11-DUALUSE`)

Unlike Horizon Europe research grants, **DIGITAL-ECCC** funds **deployment**: taking **dual-use working prototypes** to **ready-to-market products and operational infrastructures** bridging the civilian and defence spheres.

Thorium is well-positioned for this exact transition:
- **Starting Point (Today, TRL 4–5):** Working open-architecture prototype with Linux eBPF LSM enforcement, Ed25519 telemetry, 108-byte zkVM privacy attestations, SIEM/XDR control plane, SBOM/CVE matching, and multi-org governance.
- **Funded Target State (End of Project, TRL 7–8):** Operational, EU-sovereign **Dual-Use Early Warning System (EWS)** and **Integrated Threat Detection Platform** (AI + ZTA + Digital Twin replay) deployable across civilian critical infrastructure (NIS2 entities, CSIRTs) and defence networks.
- **Article 12(5) & Sovereignty Alignment:** All core components (`thorium-agent`, `thorium-control`, `thorium-prover`, `src/`) are self-hostable on EU-sovereign / air-gapped infrastructure with zero mandatory non-EU cloud dependencies; federated mTLS enclave mode eliminates reliance on public third-party networks for defence deployments.

---

## 1. Executive Summary & Objective Alignment

Critical infrastructure and dual-use (civilian + military) environments face fast-moving cyber and hybrid campaigns where traditional, siloed SIEM/XDR tools react too late and cannot share actionable telemetry across organizational or national boundaries without leaking sensitive internal topology or personal data.

**Thorium** addresses this gap by combining **Linux eBPF LSM kernel enforcement**, **Zero-Knowledge (zkVM) behavioral attestations**, **Zero Trust endpoint governance**, and a **unified XDR/SIEM control plane**.

| Target EU / Program Outcome | Role of Thorium | Primary Mechanism |
| :--- | :--- | :--- |
| **Early Warning Systems (EWS)** *(Primary)* | Real-time detection, predictive pre-incident scoring, and automated cross-fleet neutralization of digital attacks. | Cross-org `epoch_day` burst correlation, behavioral anomaly scoring, and pre-emptive eBPF LSM hash/network blocking. |
| **Integrated Threat Detection Systems** *(Primary)* | Unified cross-sectoral XDR/SIEM combining **AI**, **ZTA**, and **Digital Twins**. | Behavioral ML/statistical anomaly models + dynamic ZTA trust-scored eBPF policies + deterministic Digital Twin containment replay. |
| **Secure Data Sharing Framework** *(Supporting)* | GDPR-compliant, OPSEC-safe civilian–military threat exchange. | 108-byte zkVM `PublicAttestation` (strips hostnames, private IPs, paths, `agent_pubkey`), TLP labels, mTLS, STIX 2.1 / TAXII 2.1. |
| **Cross-Sector Security Standards** *(Supporting)* | Open, interoperable dual-use telemetry & attestation schemas. | CycloneDX SBOMs, Sigma / MITRE ATT&CK rules, NIS2 24h warning templates, canonical attestation spec. |

---

## 2. Current Baseline & Readiness (Code-Verified)

Thorium is past concept stage (approx. **TRL 4–5** prototype verified in Linux VMs) with the following implemented components:

- **Core Protocol & Rules (`thorium-core`)**: Ed25519-signed `BehavioralEvidence`, 108-byte canonical `PublicAttestation`, syscall/IP anonymization, `THOR-001..005` declarative detection rules, and typed telemetry/SBOM/live-response schemas (`11/11` unit tests passing).
- **Kernel Enforcement (`thorium-ebpf` & `thorium-agent`)**: `lsm.s/file_open` (`bpf_ima_file_hash` SHA-256 blocking), `bprm_check_security`, `ptrace_access_check`, `socket_connect`, `kernel_module_request`, `cgroup_skb` egress isolation, TLS 1.3 `wss://`, cross-OS package inventory, and 6 live-response actions.
- **Control Plane (`thorium-control`)**: Multi-org ingestion, SIEM search/histogram, sliding-window brute-force correlation, `ppid → pid` process lineage, OSV CVE matching, server-side investigator redaction, UDP syslog, and webhook dispatch.
- **zkVM & Governance (`thorium-prover`, `move/`)**: SP1 guest circuit for `attest_and_anonymize()`, Sui Move organization governance, single/bulk SHA-256 device invite commitments, and Group Policy RBAC (`Community Investigators` with `anonymized_only = true`).
- **SOC Console (`src/`)**: SvelteKit 5 dashboard with wallet-gated onboarding, process lineage trees, SIEM hunt, compliance posture, and zkVM proof inspection.

**Known Baseline Gaps (Addressed in Phase 0):**
1. Prover currently runs `backend = "mock"` in live demos; needs production SP1 Groth16 proving (`--features sp1`).
2. `thorium-control` serves plain HTTP behind reverse proxy and persists to `state.json` + `events.jsonl`; needs native TLS 1.3 / mTLS and indexed storage (SQLite/PostgreSQL).
3. Non-Linux agent branches (`Windows`, `macOS`, `BSD`) need target-VM verification alongside Linux eBPF.

---

## 3. Application Requirements

### 3.1 Functional Requirements — Early Warning Systems (EWS)

| ID | Priority | Requirement | Target Component(s) | Acceptance Criteria |
| :--- | :---: | :--- | :--- | :--- |
| **FR-EWS-01** | Must | **Early Warning Signal Schema:** Define canonical `EwsSignal` and `EarlyWarningAdvisory` structs capturing threat class, confidence score (`0–100`), TLP level, `binary_sha256`, `capability_bitmask`, affected CPE/OSV CVEs, `epoch_day`, and recommended containment. | `thorium-core` | Schema serialized to JSON & STIX 2.1; round-trip unit tests passing. |
| **FR-EWS-02** | Must | **Cross-Host / Cross-Org Burst Detection:** Correlate incoming alerts and 108-byte zkVM attestations across sliding time windows to detect emerging multi-target campaigns (e.g., ≥ *N* distinct hosts or ≥ *M* orgs observing the same hash/behavior pattern). | `thorium-control` | Synthetic burst test triggers an `EarlyWarningAdvisory` within `< 5s` of threshold breach. |
| **FR-EWS-03** | Must | **Pre-Emptive Fleet Immunization:** Propagate verified high-confidence advisories to subscribed endpoints so `thorium-agent` updates eBPF LSM hash/socket blocklists *before* local execution occurs. | `thorium-control`, `thorium-agent`, `thorium-ebpf` | Subscribed Linux VM blocks a previously unseen binary (`-EPERM`) within `< 10s` of advisory publication. |
| **FR-EWS-04** | Must | **Predictive / Pre-Incident Anomaly Scoring:** Score host behavior against learned/statistical baselines (rare `ppid → pid` lineage transitions, `capability_bitmask` spikes, unpatched OSV CVE + exposed listening port/outbound C2 correlation) to raise warnings *prior* to full compromise. | `thorium-control` | Pre-incident warning emitted on simulated recon/staging chain before malicious payload execution. |
| **FR-EWS-05** | Should | **Automated & Human-in-the-Loop Policy Tiers:** Support configurable EWS response modes per org/sector: `Monitor-Only`, `Quarantine-On-Confirm`, and `Auto-Block-Verified` (requiring zkVM proof + confidence ≥ threshold). | `thorium-control`, `src/` | Policy tier enforced per org; audit log records every automated or manual containment decision. |
| **FR-EWS-06** | Should | **NIS2 24-Hour Early Warning Export:** Generate structured early-warning incident reports (affected sector, suspected cross-border impact, TLP, indicators, containment status) for national CSIRTs. | `thorium-control`, `src/` | One-click JSON/PDF/STIX export containing all mandatory NIS2 Art. 23(4)(a) early-warning fields. |

### 3.2 Functional Requirements — Integrated Threat Detection (AI, ZTA, Digital Twins)

| ID | Priority | Requirement | Target Component(s) | Acceptance Criteria |
| :--- | :---: | :--- | :--- | :--- |
| **FR-ITDS-01** | Must | **Pluggable AI/ML Scoring Interface:** Provide a clean async scoring interface (`ThreatScorer` trait / local gRPC or HTTP sidecar) so statistical models (Phase 2) and neural/LLM triage models (Phase 3) can score `SiemTelemetryEvent` streams and `ppid → pid` graphs without coupling to the kernel path. | `thorium-control`, `thorium-core` | Scorer processes ≥ 500 events/sec with graceful fail-open fallback if sidecar is unavailable. |
| **FR-ZTA-01** | Must | **Continuous Endpoint Trust Scoring:** Compute a live trust score (`0–100`) per enrolled endpoint from: cryptographic identity validity, eBPF LSM active status, posture check pass rate, critical unpatched OSV CVEs, and open EWS/XDR alerts. | `thorium-control`, `thorium-agent` | Trust score updates on every inventory/alert cycle and is visible in the SOC Console. |
| **FR-ZTA-02** | Must | **Dynamic ZTA Enforcement:** Automatically tighten eBPF policies (`socket_connect` allowlists, `cgroup_skb` micro-isolation, or `ptrace`/module lockdown) when an endpoint's trust score drops below its org's policy threshold. | `thorium-agent`, `thorium-ebpf` | Host dropping below threshold is restricted to control-plane-only egress within `< 5s`. |
| **FR-TWIN-01** | Should | **Digital Twin State & Telemetry Export:** Export normalized host topology snapshots (`HostInventorySnapshot`, listening ports, package SBOMs, `ppid → pid` graphs, and recorded `events.jsonl`) in a replayable twin format. | `thorium-control` | Twin bundle exported for any selected org/time window with PII/secrets optionally redacted. |
| **FR-TWIN-02** | Should | **Containment Dry-Run (Twin Replay Engine):** Replay recorded or synthetic attack telemetry against candidate detection rules and ZTA/EWS containment policies in an isolated simulation mode to measure blast radius and false-positive rate before live rollout. | `thorium-control`, `src/` | Replay returns predicted blocks, affected processes/services, and false-positive count before operator confirms live push. |

### 3.3 Functional Requirements — Secure Sharing & Cross-Sector Standards

| ID | Priority | Requirement | Target Component(s) | Acceptance Criteria |
| :--- | :---: | :--- | :--- | :--- |
| **FR-SHARE-01** | Must | **Standardized Threat Exchange (STIX 2.1 / TAXII 2.1):** Export and ingest `EarlyWarningAdvisory` and `PublicAttestation` objects as STIX 2.1 Bundles (`indicator`, `observed-data`, `x-thorium-zk-attestation`) with TLP markings. | `thorium-control` | Output validates against STIX 2.1 JSON schema; round-trip import into MISP/TAXII client succeeds. |
| **FR-SHARE-02** | Must | **Federated / Permissioned Enclave Mode:** Support private consortium sharing (mTLS-authenticated peer control planes or permissioned Sui/ledger deployment) in addition to public devnet, enabling military/civilian enclave separation. | `thorium-control`, `move/` | Two isolated control planes exchange verified 108-byte attestations over mTLS without public internet dependency. |
| **FR-STD-01** | Should | **CycloneDX SBOM & Sigma Rule Interop:** Export `HostInventorySnapshot.packages` as CycloneDX 1.5 JSON and import standard Sigma YAML rules into `thorium-core`'s rule engine. | `thorium-core`, `thorium-control` | Generated SBOM validates against CycloneDX 1.5 schema; sample Sigma rules execute in `evaluate_event()`. |

### 3.4 Non-Functional, Regulatory & Security Requirements

| ID | Category | Requirement |
| :--- | :--- | :--- |
| **NFR-01** | **GDPR & Privacy by Design** | No PII, internal hostnames, RFC1918/private IPs, usernames, filesystem paths, or `agent_pubkey` may leave the org boundary in shared EWS attestations. All cross-org proofs must pass through `attest_and_anonymize()` (108-byte boundary) or deterministic server-side redaction. |
| **NFR-02** | **Transport & Auth Security** | End-to-end TLS 1.3 with mutual authentication (mTLS) between `thorium-agent`, `thorium-control`, `thorium-prover` (remote mode), and federated peer control planes. |
| **NFR-03** | **Kernel Safety (Fail-Open)** | All `thorium-ebpf` hooks must preserve fail-open (`0`) error handling so a map lookup or ring-buffer error never disrupts critical infrastructure availability. |
| **NFR-04** | **Latency Budgets** | Kernel eBPF hook overhead `< 50 µs`; EWS burst detection `< 5 s`; cross-fleet pre-emptive block sync `< 10 s`; Digital Twin dry-run replay `< 3 s` per 10k events. |
| **NFR-05** | **Auditability & Retention** | Immutable audit log of all EWS advisories, ZTA policy transitions, and live-response actions, with configurable GDPR retention compaction. |
| **NFR-06** | **EU Sovereignty & Art. 12(5)** | Zero mandatory non-EU SaaS/cloud dependencies; all control-plane, prover, and AI scoring components must run on-premise / EU-sovereign infrastructure, with a clear **Post-Quantum Cryptography (PQC)** migration path (hybrid ML-KEM / ML-DSA for TLS 1.3 & telemetry signing). |

---

## 4. Key Performance Indicators (KPIs)

| Metric | Target | Verification Method |
| :--- | :--- | :--- |
| **Mean Time to Early Warning (MTTEW)** | `< 15 seconds` from initial anomalous signal to advisory emission | Automated E2E simulation (`tests/e2e/`) |
| **Cross-Org Pre-Emptive Immunization Time** | `< 10 seconds` from verified advisory to eBPF block active on peer VM | Two-VM live test (Org A detects → Org B blocks) |
| **False-Positive Auto-Block Rate** | `< 0.1%` on benign workloads | Digital Twin replay against recorded baseline telemetry |
| **Privacy Leakage (Cross-Org Share)** | `0` leaked hostnames, private IPs, paths, or device identities | Automated redaction & zkVM witness boundary audit |
| **zkVM Groth16 Proof Verification Time** | `< 50 ms` on verifier / `< 30 s` proof generation (off-path async) | SP1 benchmark in `thorium-prover` |

---

## 5. Phased Execution Plan (Work Packages)

To keep scope manageable, execution is split into **5 incremental, independently deliverable phases**. Each phase produces a runnable, testable increment.

### Phase 0 — Production Hardening Foundation *(2–3 weeks)*
*Goal: Close baseline gaps and resolve high-severity Archify structural/complexity debt before building EWS & ZTA layers on top.*
- [x] Add native **TLS 1.3 / mTLS** support to `thorium-control` (`--tls-cert`, `--tls-key`, `--tls-client-ca`, `--tls-require-mtls` in `thorium-control/src/tls.rs`).
- [x] Replace `state.json` / flat `events.jsonl` lookups with an embedded indexed store (**SQLite WAL** via `rusqlite` `bundled` in `thorium-control/src/store/db.rs`) while preserving `events.jsonl` export and auto-migrating legacy state.
- [x] Enable **SP1 v6.10 Groth16 proving** (`--features sp1` in `thorium-prover`, `sp1up` + `cargo-prove v6.10.0`, compiled RISC-V ELF `thorium-prover/program/elf/thorium-prover-program`, verified `export-vk` and end-to-end ELF `prove` producing 108-byte `PublicAttestation` + `SuiGroth16Payload`). *(Note: run with `SP1_PROVER=cpu` in `--release` or `SP1_PROVER=network` with `NETWORK_PRIVATE_KEY` for full cryptographic Groth16 proof generation.)*
- [x] *(Archify — `COUP-dfd351c504f9`, `COMP-c635401ee348`, `COMP-58a4d614c559`, `COMP-9890936a6d6d`, `COMP-d6a9193c5c85`)* Split `thorium-control/src/main.rs` (1,605 LOC → 96 LOC) and decompose `route()` (complexity 185, nesting 8, 1,075 LOC) and `handle_connection()` (complexity 35, nesting 8) into domain route modules (`routes/{ingest,siem,cases,inventory,org,ews}.rs`, `http.rs`, `ws.rs`, `syslog.rs`); simplified `format_ws_event()` and `match_cve()`.
- [x] *(Archify — `COUP-1f4feafa63f2`, `COMP-e9f0b326b660`)* Split `thorium-control/src/store.rs` (1,632 LOC) into domain modules (`store/{mod,types,redaction,siem,cases,ews,tests}.rs`) and extracted helpers from `Store::correlate_ews_from_alerts()`.
- [x] *(Archify — `COMP-54d6436b6029`, `COUP-6d6ebe5d5a41`, `COUP-fe375780b94f`)* Extracted generic `handle_client` / `serve_tcp` / `serve_unix` helpers from `thorium-prover/src/server.rs::serve()`, and re-exported public crate facades in `thorium-core/src/lib.rs` and `thorium-prover/src/lib.rs`.

### Phase 1 — Slice 1: Cross-Org EWS & Pre-Emptive Sync *(3–4 weeks)*
*Goal: Deliver a working end-to-end digital-attack Early Warning System.*
- [ ] Add `EwsSignal`, `EarlyWarningAdvisory`, `TlpLevel`, and `ResponseTier` types in `thorium-core/src/telemetry.rs`.
- [ ] Implement sliding-window **cross-host / cross-org burst correlation** in `thorium-control` (new endpoints: `GET/POST /api/v1/ews/advisories`, `POST /api/v1/ews/advisories/:id/broadcast`).
- [ ] Implement **pre-emptive blocklist sync** in `thorium-agent` (polls/subscribes to verified advisories and updates eBPF LSM hash/socket maps).
- [ ] Add **Early Warnings** view and advisory approval drawer in `src/` (SvelteKit SOC Console).
- [ ] Add two-org E2E test: Org A observes threat → generates attestation/advisory → Org B pre-emptively blocks binary (`-EPERM`).

### Phase 2 — Slice 2: Predictive / AI Behavioral Analytics *(3–4 weeks)*
*Goal: Detect digital attacks before payload execution using lightweight baselines + pluggable AI.*
- [x] Define `ThreatScorer` trait in `thorium-core` (`thorium-core/src/scoring.rs`) and implement a zero-dependency **statistical baseline scorer** (`BaselineThreatScorer`) in `thorium-control/src/scorer.rs`:
  - `ppid → pid` lineage rarity & suspicious-parent scoring
  - `capability_bitmask` / syscall anomaly scoring
  - Exposure correlation (OSV Critical/High CVE + listening port / external outbound connection)
- [x] Add optional HTTP sidecar adapter (`query_ml_sidecar` / `--ml-scorer-url`) for external ML/AI models (Python/ONNX) with fail-open 250ms timeout without blocking ingestion.
- [x] Surface **Pre-Incident Warnings** (`GET /api/v1/ews/warnings`) with explainable contributing factors in the SOC Console (`src/routes/ews/+page.svelte`).
- [x] *(Archify — `COMP-0ccd7da0abc2`, `COMP-22aab9a68360`, `COMP-ab6a4f7b1939`)* Refactored frontend auth/wallet/Sui helpers (`AuthStore.refresh` in `src/lib/auth.svelte.ts`, `SuiWalletStore.connect` in `src/lib/wallet.svelte.ts`, and `fetchOwnedOrgs` in `src/lib/sui.ts`) with early returns and extracted helpers.

### Phase 3 — Slice 3: ZTA Enforcement & Digital Twin Replay *(4–5 weeks)*
*Goal: Fulfill the Integrated Threat Detection (ZTA + Digital Twins) objective.*
- [x] Implement continuous **Host Trust Score (`0–100`)** in `thorium-core/src/zta.rs` and `thorium-control/src/store/zta.rs` and expose `GET /api/v1/zta/trust` and `POST /api/v1/zta/policy`.
- [x] Wire trust-score thresholds (`zta_auto_enforce`) to dynamic eBPF isolation (`LiveResponseCommand::IsolateHost`) in `thorium-control` and `thorium-agent`.
- [x] Build **Digital Twin Replay Engine** (`POST /api/v1/twin/simulate`): replays stored `events` + `HostInventorySnapshot` against candidate hashes, detection rules, and ZTA thresholds and returns predicted alerts, blocks, isolations, and estimated false positives.
- [x] Add **ZTA Trust Scores** & **Twin Dry-Run** preview controls in `src/routes/ews/+page.svelte` before operators push EWS/ZTA policies live.
- [x] *(Archify — `COMP-241710fc9767`)* Decomposed `thorium-agent/src/main.rs::main()` (complexity 84, nesting 6, 628 LOC) into focused runtime helpers (`thorium-agent/src/runtime.rs`).
- [x] *(Archify — `COMP-d37b6235c81a`, `COMP-382a06983b98`, `COMP-0fab7db619f6`, `COMP-7f889453f429`, `COMP-5e3f122bd0b3`)* Flattened and extracted helpers in `thorium-agent/src/control_client.rs` (`run_diagnostic`, `poll_and_execute_commands`, `sync_ews_blocklist`) and `thorium-agent/src/inventory.rs` (`collect_primary_ip`, `collect_memory_mb`).

### Phase 4 — Standards, Federation & Pilot Readiness *(3–4 weeks)*
*Goal: Make Thorium ready for EU cross-border / dual-use evaluation and pilots.*
- [x] Add **STIX 2.1** bundle export (`GET /api/v1/ews/advisories/:id/stix`) & import (`POST /api/v1/stix/import`) and **CycloneDX 1.5** SBOM export (`GET /api/v1/inventory/sbom`) in `thorium-control/src/standards.rs`.
- [x] Add **NIS2 24h Early Warning** report generator (`GET /api/v1/ews/advisories/:id/nis2`) and export/import controls in `src/routes/ews/+page.svelte`.
- [x] Add **peer-to-peer control-plane federation** (`POST /api/v1/federation/ingest`, `POST /api/v1/federation/push`, `--federation-peer`) over TLS 1.3/mTLS for air-gapped / permissioned civilian–military enclaves (`thorium-control/src/federation.rs`).
- [ ] Run full multi-OS VM validation (`docs/multi_os_vm_plan.md`) and Playwright E2E UI verification.

---

## 6. Key Risks & Mitigations

| Risk | Impact | Mitigation |
| :--- | :--- | :--- |
| **False-positive pre-emptive blocking** disrupts critical infrastructure | High | Default to `Monitor-Only` / `Quarantine-On-Confirm`; require Digital Twin dry-run + zkVM proof verification + multi-org quorum before `Auto-Block-Verified`. |
| **SP1 Groth16 proving latency** delays real-time response | Medium | Decouple local eBPF blocking (`< 50 µs`, synchronous) from zkVM proof generation (asynchronous off-path worker) so local defense is never blocked by proving. |
| **Public blockchain unacceptable for military/classified enclaves** | High | Keep blockchain layer pluggable: support mTLS peer-to-peer federation and permissioned Sui/consortium deployments alongside public devnet. |
| **Scope creep into physical/hybrid sensors** | Medium | Keep Thorium's core focused on digital/cyber EWS; ingest external hybrid/OT alerts via standardized Syslog/STIX 2.1 webhooks rather than building proprietary OT hardware drivers. |

---

## 7. Immediate Pre-Submission Roadmap (Dec 9, 2026 → Jan 14, 2027)

Because the **`DIGITAL-ECCC-2027-DEPLOY-CYBER-11-DUALUSE`** deadline is **14 January 2027 (17:00 CET)**, separate **what is needed to win the grant** from **what gets built after award**:

| Week | Focus | Concrete Outputs |
| :--- | :--- | :--- |
| **Week 1 (Dec 9–15)** | **Eligibility, Consortium & Scope Lock** | • Confirm **Article 12(5)** EU ownership/control eligibility for all partners.<br>• Lock consortium roles: e.g., Lead/Tech SME (Thorium), Civilian Critical Infra / CSIRT pilot partner, Defence / Dual-Use validation partner, Academic/AI partner (optional).<br>• Freeze the 2 primary outcomes (**EWS** + **Integrated Threat Detection**) and 2 supporting outcomes (**Secure Data Sharing** + **Standards**). |
| **Week 2 (Dec 16–22)** | **Proposal Part B (Relevance & Technical Architecture)** | • Convert Sections 1–5 of this document into Part B: *Relevance*, *Implementation (Work Packages = Phases 0–4)*, and *Impact (KPIs, NIS2/CRA/GDPR, dual-use commercialization)*.<br>• Draft the **Article 12(5) Security Self-Assessment / Ownership Control Declaration**. |
| **Week 3 (Dec 23–29)** | **Budget, Milestones & Thin Proof-of-Concept** | • Finalize partner effort (person-months), co-funding split, and WP deliverables.<br>• *(Optional high-impact demo)* Implement Slice 1's minimal `EarlyWarningAdvisory` struct + two-VM pre-emptive block demo to include live screenshots/metrics in Part B. |
| **Week 4 (Dec 30–Jan 5)** | **Review & Compliance Check** | • Cross-check against every bullet in the official Call Document & Evaluation Criteria (Relevance, Implementation, Impact).<br>• Collect partner PICs, Letters of Support (especially from a national CSIRT or defence end-user), and signed Art. 12(5) declarations. |
| **Week 5 (Jan 6–14)** | **Portal Upload & Early Submission** | • Complete Part A forms on the EU Funding & Tenders Portal.<br>• Submit a complete draft by **Jan 12** (48h buffer before **Jan 14, 17:00 CET**). |
