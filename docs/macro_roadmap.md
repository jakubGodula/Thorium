# Thorium Macro Development Roadmap

This document outlines where Rust macros (`macro_rules!` and potential procedural macros) add genuine clarity and eliminate boilerplate in Thorium, and where standard functions or generics should be preferred.

---

## Phase 1 — Implemented Declarative Macros (`macro_rules!`)

| Macro / Helper | Location | Purpose |
| :--- | :--- | :--- |
| **`cfg_bsd!`** | `thorium-agent/src/cfg_macros.rs` | Wraps BSD-specific items in `#[cfg(any(freebsd, openbsd, netbsd, dragonfly))]` without repeating the 4-OS list across modules. |
| **`parse_json!` & `json_ok!`** | `thorium-control/src/main.rs` | Eliminates repeated `serde_json::from_slice` → `400 Bad Request` and `serde_json::to_string` boilerplate in `route()`. |
| **`detection_rule!`** | `thorium-core/src/rules.rs` | Concise declarative DSL for defining built-in `DetectionRule`s with optional `path_contains`, `action_equals`, and `summary_contains` predicates. |

---

## Phase 2 — `thorium-ebpf` Kernel Probe & RingBuf Macros *(Implemented)*

As `thorium-ebpf` expands beyond `lsm/bprm_check_security` to file, socket, and `ptrace` LSM hooks:
1. **`emit_ebpf_event!` (`thorium-ebpf/src/main.rs`)**: Standardizes reserving a `RingBuf` entry, writing a `#[repr(C)]` event, and submitting without duplicating unsafe `aya_ebpf` buffer checks.
2. **`define_lsm_hook!` (`thorium-ebpf/src/main.rs`)**: Wraps `#[lsm(hook = "...")]` entrypoints with consistent `try_<hook>(ctx) -> Result<i32, i64>` fail-open (`0`) fallback so a probe error never blocks valid kernel execution.

---

## Phase 3 — `thorium-core` / `thorium-prover` Compile-Time Rules & Attestation

1. **`sigma_rules!` (`thorium-core/src/rules.rs`, *Implemented*)**: Batch macro wrapping `detection_rule!` to declare built-in rules (`THOR-001`..`THOR-005`) concisely.
2. **`#[derive(CanonicalBytes)]` (Optional Proc-Macro Crate `thorium-macros`)**: Only introduce a proc-macro crate if we add multiple fixed-width canonical byte structs alongside `PublicAttestation` for zkVM `commit_slice` and Sui Move BCS/Groth16 verification.

---

## Phase 4 — Guidelines: When *Not* to Use Macros

- **Uniform Logic → Functions:** Parsing `rpm`, `dpkg-query`, `pacman`, `brew`, and `pkg` output is identical except for command arguments and delimiter — use a regular function (`collect_pkg_cmd`) rather than a macro.
- **UI Reuse (`src/`) → Svelte 5 Snippets:** Use `{#snippet}` and typed components (`DataTable`, `DetailDrawer`, `FilterBar`) rather than code-gen.
- **Keep `macro_rules!` Local & Transparent:** Never hide control-flow surprises; every macro should expand to obvious, debuggable Rust.
