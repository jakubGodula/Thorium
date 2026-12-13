# Thorium Edge-Case Test Plan

This document catalogs edge-case test scenarios across all layers of Thorium: **Core Protocol & Rules (`thorium-core`)**, **Control Plane Persistence (`thorium-control`)**, **Endpoint Agent & Live Response (`thorium-agent`)**, **zkVM Prover (`thorium-prover`)**, **On-Chain Contracts (`move/`)**, and **Web UI (`src/`)**.

---

## 1. `thorium-core` (Rules, Attestation & Telemetry Schemas)
- **EC-CORE-01**: Disabled `DetectionRule` (`enabled: false`) must not emit an alert even on an exact match.
- **EC-CORE-02**: Multi-predicate rule (`category` + `path_contains` + `action_equals`) must not emit an alert on partial matches.
- **EC-CORE-03**: `PublicAttestation::from_canonical_bytes` must reject buffers `< 100` or `> 100` bytes with `InvalidPublicInputsLength`.
- **EC-CORE-04**: All 6 `LiveResponseCommand` variants (`IsolateHost`, `KillProcess`, `BanHash`, `CollectInventory`, `RunDiagnostic`, `QuarantineFile`) must round-trip cleanly through `serde_json`.

## 2. `thorium-control` (Persistence, Deduplication & Command Queue)
- **EC-CTRL-01**: Duplicate event ingestion with the same `(rule_id, event_id)` must not duplicate `XdrAlertRecord`s.
- **EC-CTRL-02**: `set_alert_status`, `toggle_rule`, and `toggle_playbook` with unknown IDs must return `false` / `None` without mutating state.
- **EC-CTRL-03**: `drain_commands` must return queued commands once and return empty on immediate re-drain; `IsolateHost` must update `endpoint.isolated` and survive `Store::open` reload.
- **EC-CTRL-04**: Corrupt `state.json` or malformed lines in `events.jsonl` must recover gracefully without panicking.
- **EC-CTRL-05**: Malformed HTTP JSON bodies or unknown routes must return `400` / `404` JSON errors without dropping the server loop.

## 3. `thorium-agent` (Inventory, Live Response & Quarantine)
- **EC-AGT-01**: `quarantine_file` on a non-existent file returns `success=false` with a clear message.
- **EC-AGT-02**: `quarantine_file` on an existing file moves it to quarantine, computes SHA-256, and sets `0000` mode on Unix.
- **EC-AGT-03**: `BanHash` with invalid hex or wrong byte length (`!= 32`) returns `success=false` without mutating `blocked_hashes`.
- **EC-AGT-04**: `KillProcess` on a non-existent PID returns `success=false` without panicking.
- **EC-AGT-05**: `AgentConfig` TOML without `control_plane_url` defaults to `Some("http://127.0.0.1:8080")`.
- **EC-AGT-06**: Missing `/sys/kernel/security/lsm` or `rpm`/`dpkg` binaries degrade gracefully in `collect_host_inventory`.

## 4. `thorium-prover` & `move/` (zkVM & On-Chain)
- **EC-PRV-01**: Forged or tampered `BehavioralEvidence` Ed25519 signature must be rejected before proving.
- **EC-MOVE-01**: Non-admin/non-owner calls to `org::revoke_device` or `registry::publish_blocking_rule` must abort on-chain.

## 5. Web UI (`src/`)
- **EC-UI-01**: Control plane offline (`fetch` throws/500) must fall back to local demo state and show `Control Plane: Demo`.
- **EC-UI-02**: Empty search/filter results in `DataTable` must render `emptyText` cleanly without layout collapse.
- **EC-UI-03**: Pressing `Escape` or clicking backdrop must close `DetailDrawer`; invalid PID or empty quarantine path must show an error toast without firing an API call.

