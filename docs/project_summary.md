# Thorium — Zero-Knowledge XDR, SIEM & On-Chain Endpoint Governance

**Thorium** is an autonomous, privacy-preserving Extended Detection & Response (XDR) and SIEM platform that combines **Linux kernel eBPF LSM enforcement**, **Zero-Knowledge (zkVM) behavioral attestations**, and **Sui blockchain organization governance**.

---

## 1. Core Architecture

| Layer | Technology | Responsibility |
| :--- | :--- | :--- |
| **Endpoint Agent** (`thorium-agent`) | Rust + Aya eBPF LSM | Pre-execution binary hashing (`bpf_ima_file_hash`), ptrace/module blocking, cgroup egress host isolation (`-EPERM`), host SBOM/posture inventory, Ed25519 telemetry signing, and live response (`kill_process`, `quarantine_file`, `isolate_host`). |
| **Control Plane** (`thorium-control`) | Rust (Axum) | Multi-organization telemetry ingestion, THOR-001..005 SIEM correlation engine, UDP syslog ingestion, OSV CVE matching, WebSocket live streaming, RBAC Group Policy enforcement, and deterministic server-side log anonymization. |
| **zkVM Prover** (`thorium-prover` & `thorium-core`) | Rust (SP1 / Groth16) | Proves `BehavioralEvidence` (binary SHA-256 + matched syscall signature + anonymized remote IOCs) into a canonical **108-byte `PublicAttestation`** without leaking hostnames, internal IPs, or command-line arguments. |
| **On-Chain Governance** (`move/sources/org.move`) | Sui Move (Devnet) | Organization creation, multi-admin delegation, Group Policy Engine, single/bulk unique SHA-256 device invite commitments, and cryptographic device enrollment. |
| **SOC Console** (`src/`) | SvelteKit 5 + Slush Wallet | Wallet-gated onboarding wizard, org switcher, live process lineage trees, SIEM threat hunt, incident workbench, Org & IAM management, and multi-wallet / test-persona switcher. |

---

## 2. Security & Governance Flow

1. **Wallet-Gated Entry:** Users authenticate with **Slush Wallet** (or another Wallet Standard provider / local test persona). No fleet or telemetry data is exposed prior to authentication and organization scoping.
2. **Organization Onboarding:** New accounts either create an on-chain `Organization` (becoming Owner) or redeem a member invite to join an existing organization.
3. **Bulk Single-Use Device Invites:** Owners and Admins generate single or bulk (up to 500) unique, single-use invite codes whose SHA-256 commitments are anchored on-chain.
4. **Device Enrollment:** Endpoints enroll via `thorium-agent --enroll <token>`, binding their deterministic 32-byte Sui identity to the organization. Uninvited hosts are rejected.
5. **Group Policy Engine & Community Investigators:**
   - Default policy groups: **Org Admins** (`0x7F`), **SOC Responders** (`0x1F`), **Internal Analysts** (`0x07`), and **Community Investigators** (`0x03`, `anonymized_only = true`).
   - Third-party / community investigators can be invited to assist with threat hunting while the control plane **redacts hostnames, internal IPs, usernames, and file paths server-side** and disables live-response actions and raw inventory views.

---

## 3. Key Capabilities

- **Kernel-Level Defense:** Real-time eBPF LSM hooks trace and block unauthorized executions, kernel module loads, and `ptrace` tampering, with cgroup-level network isolation.
- **Live Telemetry & Process Lineage:** Per-host WebSocket streaming aggregates events into interactive `ppid → pid` process trees with ancestor chains and one-click containment (`Kill PID`, `Quarantine`).
- **SIEM & Vulnerability Management:** Built-in detection rules (`THOR-001..005`), sliding-window SSH brute-force correlation, CSV/NDJSON exports, and live OSV CVE matching against collected host packages.
- **Privacy-Preserving Threat Intel:** Verified 108-byte zkVM attestations can be published to the Sui `GlobalRegistry` so organizations share cryptographic proof of threats without exposing sensitive internal infrastructure.

---

## 4. Current Status

- **Sui Move Contracts:** Compiled, unit-tested (`7/7` passing), and deployed to Sui `devnet`.
- **Rust Workspace (`thorium-core`, `thorium-prover`, `thorium-agent`, `thorium-control`):** `34/34` unit tests passing, including multi-org isolation, invite-gating, and investigator redaction tests.
- **Frontend SOC Console:** Type-checked (`0` errors, `0` warnings) and production-built with full Slush Wallet integration, onboarding wizard, IAM suite, and multi-wallet switcher.

