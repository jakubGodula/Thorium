# Thorium zkVM Privacy Design: Secret Witness vs. Public On-Chain Inputs

Before enabling real SP1 Groth16 proving (`--features sp1`) and live Sui `devnet` submission (`verifier::verify_and_record`), this document defines the strict cryptographic boundary between **private host secrets** (kept inside the zkVM witness) and **public outputs** (published on-chain).

---

## 1. Threat Model: Why Secrets Must Stay Off-Chain

Publishing raw endpoint security telemetry to a public blockchain (Sui) would leak:
- Internal hostnames, network topology, and private IP addresses
- File system paths, usernames, and proprietary binary names
- Which specific endpoints are vulnerable or under active attack (enabling targeted follow-on exploits)
- Agent Ed25519 identity keys (enabling endpoint correlation/tracking across time)

---

## 2. Cryptographic Boundary (`thorium-core`)

### 2.1 Private Witness (Never Leaves Prover / Never On-Chain)
Passed into SP1 zkVM via `sp1_zkvm::io::read::<BehavioralEvidence>()`:
1. **`hostname`**: Internal endpoint hostname (e.g. `prod-db-01.corp`)
2. **`binary_path`**: Exact filesystem path (e.g. `/opt/internal/app`)
3. **`internal / private IPs`**: RFC1918 (`10/8`, `172.16/12`, `192.168/16`), loopback, link-local, and CGNAT IPs (stripped via `thorium_core::filter_public_remote_ips`)
4. **`raw syscall arguments & timestamps`**: Any paths, PIDs, or exact execution timing (`timestamp_unix`)
5. **`agent_pubkey` & `signature`**: Endpoint's Ed25519 public key and signature over the evidence (verified *inside* the zkVM circuit so Sui never sees which endpoint generated the proof!)

### 2.2 Public Inputs & Anonymized Behavior Signals
- **Why Syscalls & External Actor IPs Are Valuable Publicly:** Bare syscall opcodes (`execve`, `connect`, `ptrace`) and **public external C2/actor IPs** (`198.51.100.42`) are standard VirusTotal/MISP-style threat intelligence. What leaks host identity is internal/private IPs, syscall *arguments* (paths), *exact timestamps*, and *order/frequency fingerprinting*.
- **Mandatory Anonymization (`thorium_core::anonymize_syscalls`, `behavior_tags`, `filter_public_remote_ips`):** Syscalls are stripped of arguments, deduplicated, and sorted; `remote_ips` are filtered to globally routable public actor IPs only.
- **On-Chain `PublicAttestation` (100 Canonical Bytes):**
  1. **`binary_sha256` (32 bytes)**: The malicious binary's SHA-256 hash (needed so the fleet can block it).
  2. **`behavior_pattern_id` (4 bytes, big-endian `u32`)**: Which public `BehaviorRule` (anonymized syscall pattern) was matched.
  3. **`evidence_commitment` (32 bytes)**: `SHA-256(hostname || binary_path || remote_ips || observed_syscalls || timestamp_unix)` — binds the proof to exact private telemetry without revealing any of it.
  4. **`nullifier` (32 bytes)**: `SHA-256(binary_sha256 || behavior_pattern_id || agent_pubkey)` — prevents replay while keeping `agent_pubkey` anonymous.

---

## 3. Operational Secret Handling Requirements

- **Agent Private Key (`/etc/thorium/agent.key`)**: `0600` permissions, never leaves the endpoint.
- **Remote Prover Trust**: When using `mode = "remote"`, the endpoint sends `BehavioralEvidence` over an authenticated/encrypted channel to a **trusted org-owned prover** (or runs `mode = "colocated"` locally so raw evidence never leaves the host).
- **Control Plane Separation**: `thorium-control` (private org SOC) stores full telemetry for internal analysts, while **Sui** only ever receives the 100-byte `PublicAttestation` + Groth16 proof points.
