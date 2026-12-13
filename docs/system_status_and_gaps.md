# Thorium System Status, Covered Functionality & Gap Audit

This document provides an accurate, code-verified summary of **what Thorium currently covers and has tested**, **what is missing or partially implemented**, and **what has not yet been tested**.

---

## 1. Functionality Covered Today (Implemented & Verified)

### 1.1 Core Protocol, Anonymization & Detection Engine (`thorium-core`)
- **Cryptographic Evidence & 108-Byte Attestation** (`thorium-core/src/lib.rs`): `BehavioralEvidence` Ed25519 signing/verification, `anonymize_syscalls()`, `behavior_tags()`, `capability_bitmask()`, `filter_public_remote_ips()` (preserving external actor IPs while stripping RFC1918/loopback/CGNAT), and `attest_and_anonymize()` producing canonical 108-byte `PublicAttestation` (`binary_sha256 | behavior_pattern_id | evidence_commitment | nullifier | capability_bitmask | epoch_day`).
- **Telemetry & Live Response Schemas** (`thorium-core/src/telemetry.rs`): Canonical serde structs for `HostInventorySnapshot`, `SoftwarePackage`, `ListeningPort`, `PostureCheck`, `SiemTelemetryEvent`, `DetectionRule`, `XdrAlertRecord`, `LiveResponseCommand` (6 variants), `LiveResponseAck`, and `ZkProofRecord`.
- **Declarative Rule Engine** (`thorium-core/src/rules.rs`): `sigma_rules!` / `detection_rule!` DSL defining `THOR-001`..`THOR-005` and `evaluate_event()`.
- **Verified**: `11/11` Rust unit tests passing.

### 1.2 Persistent Control Plane (`thorium-control`)
- **HTTP/JSON API, Auth & Persistence** (`thorium-control/src/main.rs`, `store.rs`): Async `tokio` HTTP/1.1 server with CORS, optional `--api-key` authentication (`401 Unauthorized`), `--webhook-url` SOAR alert dispatch, `--syslog-listen` UDP Syslog collector, `state.json` persistence, and `events.jsonl` with retention compaction (`POST /api/v1/siem/compact`).
- **XDR, SIEM & Inventory Capabilities**:
  - Inventory, telemetry & zkVM proof ingestion (`POST /api/v1/ingest/inventory`, `/telemetry`, `/zkproof`)
  - Rule evaluation + sliding-window brute-force correlation (`CORR-BRUTEFORCE`) + alert deduplication + triage
  - Structured SIEM search (`GET /api/v1/siem/events?q=host:...`) and 12-bucket timeline histogram (`GET /api/v1/siem/histogram`)
  - Per-case investigation log traces, analyst notes, and real `ppid -> pid` process lineage (`GET /api/v1/cases/:id/trace`, `/notes`, `/lineage`)
  - Incident grouping (`/api/v1/incidents`), SBOM + CVE matching + live OSV.dev sync (`POST /api/v1/inventory/cve-sync`), compliance posture aggregation (`/api/v1/compliance`)
  - Live response command queue & ACK retrieval
- **Verified**: `10/10` Rust unit tests + `7/7` external black-box E2E checks (`tests/e2e/validate_thorium.py`, including 20-request concurrency burst, Syslog UDP, and `--api-key` `401` enforcement).

### 1.3 Endpoint Agent (`thorium-agent`) & Kernel (`thorium-ebpf`)
- **Linux Kernel Enforcement & RingBuf Streaming** (`ebpf.rs`, `thorium-ebpf/src/main.rs`): `lsm.s/file_open` (`bpf_ima_file_hash` SHA-256 blocking), `bprm_check_security`, `ptrace_access_check`, `socket_connect`, `kernel_module_request`, `cgroup_skb` egress isolation, and `drain_exec_events()` `RingBuf` streaming.
- **RFC 6455 TLS 1.3 WebSocket Server** (`ws_server.rs`): Enforces TLS 1.3 (`rustls`), completes `101 Switching Protocols`, and streams WebSocket text frames (`write_ws_text_frame()`).
- **Cross-OS Inventory & Live Response** (`inventory.rs`, `control_client.rs`, `cfg_macros.rs`, `bsd.rs`, `macos.rs`, `windows.rs`, `windows_etw.rs`): Unified `collect_pkg_cmd()` for `rpm`, `dpkg`, `pacman`, `brew`, `windows`, and `pkg`; `ppid` process scanning; all 6 `LiveResponseCommand`s; `ZkProofRecord` forwarding.
- **Verified**: `8/8` unit tests + live VM validation (`tests/e2e/validate_vm_systems.py`) on `thorium-test-alma10` and `thorium-test-ubuntu24`.

### 1.4 zkVM Prover (`thorium-prover`) & Sui Move (`move/`)
- **Prover Daemon & Guest Circuit**: `thorium-prover/program/src/main.rs` runs `attest_and_anonymize()` and commits the 108-byte `PublicAttestation`. Cross-VM proving verified between `thorium-test-alma10` and `thorium-test-ubuntu24` (`3/3` prover unit tests).
- **Move Contracts**: `verifier.move` updated to parse and emit the 108-byte `PublicAttestation` (`capability_bitmask` and `epoch_day`).

### 1.5 Web UI Console (`src/`)
- **Design System & 11 Routes**: Flat dark enterprise theme (`src/app.css`) with 7 shared Svelte 5 components, live `Control Plane` polling, clickable detections → trace data, per-case `ppid` lineage & log traces, SIEM histogram + CSV/NDJSON export, OSV CVE sync button, and zkVM proof trace drawer (`svelte-check` `0` errors/warnings, `vite preview` HTTP `200` on all 11 routes).

---

## 2. Remaining Missing Pieces & Untested Areas

1. **Real SP1 zkVM Proof Run (`--features sp1`) & Sui `devnet` Re-Publish**: All live prover runs still use `backend = "mock"`; `Move.lock` / `verifier.move` need to be re-published to the current Sui `devnet` (`227014d4`) for live on-chain Groth16 verification.
2. **Indexed Database Storage & TLS on `thorium-control`**: Persistence uses atomic `state.json` + `events.jsonl` rather than SQLite/ClickHouse, and `thorium-control` serves plain HTTP (`--api-key` auth is implemented; TLS termination is still external/reverse-proxy).
3. **Non-Linux OS Execution & Additional VMs**: `macOS`, `Windows`, `BSD`, and `illumos` `#[cfg(target_os = ...)]` branches have not yet been executed on target OS VMs (`thorium-test-arch`, `thorium-test-freebsd14`, `thorium-test-win2022`, `thorium-test-omnios`).
4. **Headless Browser E2E Tests**: UI routes are verified via `svelte-check`, `vite build`, and HTTP `200` checks, not Playwright/Cypress DOM click-through tests.
