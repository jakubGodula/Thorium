# Thorium — Pure-Rust Full-Stack Requirements Specification

> **Goal:** Eliminate all non-Rust runtime dependencies (Python, Go/gnark containers, C/C++ FFI where avoidable, Node/Bun/TypeScript, and vendor-locked CUDA) so the entire Thorium platform compiles from a single Cargo workspace into audited, EU-sovereign, zero-container Rust binaries — including **vendor-neutral GPU proving** (AMD RDNA 4 / Radeon AI PRO R9700, NVIDIA, Apple Silicon) via `wgpu` / Vulkan / Compute Shaders.

---

## 1. Scope & Current Non-Rust Audit

| Layer | Current Implementation | Non-Rust Dependency | Pure-Rust Target |
|---|---|---|---|
| **Core Protocol & Rules** (`thorium-core`) | Rust (`no_std`) | None | Keep (`no_std` + `alloc`) |
| **Linux Kernel Probes** (`thorium-ebpf`) | Rust (`aya-ebpf`) | None | Keep (`bpfel-unknown-none`) |
| **Endpoint Agent** (`thorium-agent`) | Rust + `aya` + `rustls` | `ring` (C/asm), shell `ss`/`journalctl`/`ps` | Pure-Rust crypto (`rustcrypto` / `aws-lc-rs` or `rustls-rustcrypto`), native `/proc` + netlink (`rtnetlink`) instead of shelling out |
| **Control Plane Storage** (`thorium-control`) | Rust + `rusqlite` (`bundled`) | C `libsqlite3` (`cc`) | Embedded pure-Rust ACID store (**`redb`** or **`fjall`** LSM-tree) + JSONL export |
| **ML Threat Scorer** (`ml-scorer/`) | Python 3 (`server.py`) | Python runtime / optional C++ `onnxruntime` | Pure-Rust inference (**`burn`** with `wgpu` backend or **`tract-onnx`**) compiled into `thorium-control` or standalone Rust sidecar |
| **zkVM & Groth16 / STARK Prover** (`thorium-prover`) | SP1 v6 (`sp1-sdk`) + Go `gnark` container | Go `gnark`, Podman/Docker, NVIDIA-only CUDA | Pure-Rust prover (**Plonky3 / Winterfell STARK** + **Arkworks `ark-groth16` BN254** or **`wgpu`/`cubecl`** GPU MSM/NTT shaders) — zero Docker/Podman, vendor-neutral GPU (AMD R9700 + NVIDIA) |
| **SOC Web Console** (`src/`) | SvelteKit 5 + TypeScript + Bun | Node/Bun + npm supply chain | Pure-Rust WASM frontend (**`Leptos`** or **`Dioxus`** + `trunk` / `cargo-leptos`) served directly from `thorium-control` |
| **E2E & Operational Tooling** (`tests/e2e/`, `scripts/`) | Python + Bash + Playwright | Python, Node, Bash | Rust `cargo test` integration harness (`tests/`) + `thorium-cli` subcommands |
| **Platform Exceptions (External Boundaries)** | Sui Move (`move/`), macOS ESF (`thorium-macos-esf/`) | Sui VM requires Move; Apple ESF is C/Obj-C framework | Keep `move/` for on-chain Sui; replace Swift ESF daemon with Rust `objc2` / direct `libEndpointSecurity` FFI if desired |

---

## 2. Functional Requirements by Subsystem

### 2.1 Pure-Rust Zero-Knowledge Prover & Vendor-Neutral GPU Acceleration (`FR-PR-ZK`)
- **FR-PR-ZK-01 (Zero Container / Zero Go Runtime):** Proof generation and verification MUST execute natively in-process in Rust without spawning Docker, Podman, or Go `gnark` binaries.
- **FR-PR-ZK-02 (108-Byte Attestation Compatibility):** The pure-Rust prover MUST commit the exact canonical 108-byte `PublicAttestation` (`binary_sha256 | behavior_pattern_id | evidence_commitment | nullifier | capability_bitmask | epoch_day`) defined in `thorium-core`.
- **FR-PR-ZK-03 (Dual Proof Systems behind `ProofBackend`):**
  - **Sui-Compatible Mode (BN254 Groth16):** Pure-Rust R1CS/Groth16 via **`ark-groth16` + `ark-bn254` + `ark-serialize`** producing Arkworks-serialized VK and proof points directly consumable by `sui::groth16` without byte-format translation.
  - **Post-Quantum Mode (STARK):** Pure-Rust transparent STARK via **`winterfell`** or **`p3-*` (Plonky3)** requiring zero trusted setup and resisting quantum attacks (Project 2 / EU PQC alignment).
- **FR-PR-ZK-04 (Vendor-Neutral GPU Proving — AMD R9700, NVIDIA, Apple):**
  - GPU acceleration MUST NOT hard-depend on NVIDIA CUDA.
  - Implement GPU-accelerated **Multi-Scalar Multiplication (MSM)**, **Number Theoretic Transforms (NTT / FFT)**, and **Poseidon2/SHA-256 Merkle commitments** using **`wgpu` (WGSL over Vulkan/Metal/DX12)** or **`cubecl` (Rust-to-Vulkan/ROCm/CUDA)**.
  - Must run natively on **AMD RDNA 4 (Radeon AI PRO R9700)** via Vulkan/ROCm without proprietary vendor toolkits, with automatic fallback to multi-core CPU (`rayon`).
- **FR-PR-ZK-05 (Deterministic Benchmarks):** Ship `thorium-prover bench --backends cpu,gpu` measuring prove time, verify time (`< 50 ms`), proof size, and peak VRAM/RAM.

### 2.2 Pure-Rust Embedded Storage (`FR-PR-DB`)
- **FR-PR-DB-01 (Zero C FFI Database):** Replace `rusqlite` (`libsqlite3-sys` C compilation) with a 100% pure-Rust ACID embedded engine (**`redb`** for transactional B-tree tables or **`fjall`** for write-heavy LSM-tree SIEM ingestion).
- **FR-PR-DB-02 (Indexed SIEM & Retention):** Maintain secondary indexes on `(timestamp_unix)`, `(hostname, timestamp_unix)`, and `(action)` with O(log N) range queries, crash-safe WAL/copy-on-write durability, and `events.jsonl` export/compaction parity.
- **FR-PR-DB-03 (Migration):** Auto-migrate existing `state.json` / `events.jsonl` (and optional one-time import from `thorium.db`) cleanly.

### 2.3 Pure-Rust ML / AI Threat Scoring (`FR-PR-ML`)
- **FR-PR-ML-01 (Zero Python Runtime):** Replace `ml-scorer/server.py` with a pure-Rust crate (`thorium-ml`) implementing `thorium_core::ThreatScorer`.
- **FR-PR-ML-02 (ONNX & Native Inference):** Support loading standard `.onnx` anomaly models via pure-Rust **`tract-onnx`** (CPU) or **`burn`** (`burn-wgpu` for AMD/NVIDIA GPU inference), plus the calibrated logistic fallback with zero external runtime dependencies.
- **FR-PR-ML-03 (Deployment Modes):** Runnable both **in-process** inside `thorium-control` (zero network hop, `< 1 ms` latency) and as a standalone Rust HTTP/mTLS sidecar (`thorium-ml-server`) for isolated SOC deployments.

### 2.4 Pure-Rust Endpoint Agent & Telemetry (`FR-PR-AGT`)
- **FR-PR-AGT-01 (No Subprocess Shell-Outs on Linux):** Replace `Command::new("ss")`, `Command::new("df")`, `Command::new("hostname")`, and `Command::new("journalctl")` with pure-Rust OS interfaces:
  - `/proc/net/tcp`, `/proc/net/udp`, or `netlink-packet-sock-diag` for sockets
  - `rustix` / `statvfs` for disk metrics
  - `/proc/<pid>/*` for process lineage and memory
  - Direct systemd journal binary/socket reader or pure-Rust syslog/file tailer
- **FR-PR-AGT-02 (Pure-Rust Cryptography):** Use pure-Rust crypto primitives (`ed25519-dalek`, `sha2`, `blake3`, `rustls` with a pure-Rust provider where FIPS/C-free builds are required) and zero `openssl-sys` dependencies.

### 2.5 Pure-Rust Web Console (`FR-PR-UI`, Optional Track)
- **FR-PR-UI-01 (Zero Node/Bun/npm):** If full-stack pure Rust is required end-to-end, replace SvelteKit 5 (`src/`) with a Rust-to-WASM SPA (**`Leptos`** or **`Dioxus`**) sharing `thorium-core` structs directly (zero TypeScript/Rust schema drift!).
- **FR-PR-UI-02 (Single-Binary Embedding):** Embed compiled WASM + CSS assets into `thorium-control` via `rust-embed` so the entire control plane + SOC Console ships as **one static binary**.
- **FR-PR-UI-03 (Wallet Standard Bridge):** Use thin `wasm-bindgen` bindings only for the browser's `window` Wallet Standard (`Slush Wallet`) injection.

---

## 3. Non-Functional & Supply-Chain Requirements (`NFR-PR`)

| ID | Category | Requirement | Verification |
|---|---|---|---|
| **NFR-PR-01** | **Zero C/C++/Go/Python Build Toolchains** | `cargo build --release --workspace` MUST succeed on a clean Linux host with only `rustc` + `cargo` (no `gcc`, `cmake`, `go`, `python3`, `docker`, or `node` required for core binaries). | Clean container build test (`scratch` / `musl`) |
| **NFR-PR-02** | **Memory Safety (`#![forbid(unsafe_code)]`)** | Enforce `#![forbid(unsafe_code)]` in `thorium-core`, `thorium-control`, `thorium-ml`, and `thorium-prover` (restrict `unsafe` strictly to `thorium-ebpf` kernel hooks and OS FFI adapters). | Compiler crate attribute + CI gate |
| **NFR-PR-03** | **Static Reproducible Binaries** | Support static `x86_64-unknown-linux-musl` / `aarch64-unknown-linux-musl` builds with `Cargo.lock` vendoring (`cargo vendor`) for air-gapped EU defence enclaves. | Offline `cargo build --frozen --offline` |
| **NFR-PR-04** | **License & Vulnerability Hygiene** | All workspace crates audited with `cargo-deny` (permissive EU-compatible licenses: MIT/Apache-2.0/BSD-3; zero RustSec advisories). | `cargo deny check` in CI |
| **NFR-PR-05** | **Performance Targets** | Control-plane ingestion `>= 5,000 events/s`; in-process ML scoring `< 1 ms`; Digital Twin replay `< 500 ms` per 10k events; GPU-accelerated proof generation `< 15 s` on AMD R9700 / NVIDIA RTX class GPUs. | `cargo bench` (`criterion`) |

---

## 4. Recommended Migration Order (Incremental, Zero-Downtime)

1. **Stage 1 — Pure-Rust Storage & ML (`thorium-control` + `thorium-ml`):** Swap `rusqlite` → `redb` (or `fjall`) and replace `ml-scorer/server.py` with `thorium-ml` (`tract-onnx` / `burn-wgpu`). *Immediately removes C SQLite and Python.*
2. **Stage 2 — Pure-Rust Agent Telemetry (`thorium-agent`):** Replace Linux `ss`/`df`/`hostname` shell-outs with `/proc` + `rustix` + netlink. *Removes runtime shell dependencies.*
3. **Stage 3 — Pure-Rust Vendor-Neutral GPU Prover (`thorium-prover`):** Implement an `ark-groth16` (BN254) + `winterfell`/`p3` STARK backend with `wgpu` / `cubecl` Vulkan compute shaders (running natively on your **AMD Radeon AI PRO R9700** with zero Podman/Go/CUDA).
4. **Stage 4 — Pure-Rust E2E Harness & Optional WASM UI:** Port `tests/e2e/validate_*.py` to Rust integration tests; optionally port `src/` to `Leptos`/`Dioxus` embedded in `thorium-control` via `rust-embed` (keeping SvelteKit until parity is reached).
