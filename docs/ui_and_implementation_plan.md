# Thorium UI Design & Staged Implementation Plan

This plan defines a **sleek, understated, enterprise-grade UI** (zero neon glows, zero glassmorphism blur) paired with a **DRY component architecture** and a **4-stage implementation roadmap** to replace every remaining mockup with live functionality.

---

## 1. Visual & UX Design System ("Crisp, High-Density, Zero-Flash")

The interface follows a utilitarian security-console aesthetic (similar to Linear, Cloudflare Zero Trust, and Datadog Security):

### 1.1 Color & Surface Tokens (`src/app.css`)
Replace `.glass-card`, `.glow-blue`, and radial background gradients with flat, high-contrast surfaces and hairline borders:
- **Canvas**: `#0b0e14`
- **Primary Panel**: `#11161f`
- **Elevated / Hover**: `#161c28`
- **Border**: `1px solid #222938` (no drop shadows, no `backdrop-filter: blur`)
- **Text Primary / Muted**: `#e6edf3` / `#8b949e`
- **Accent (Interactive Focus Only)**: `#3b82f6`
- **Semantic Status (Reserved Strictly for Data, Never Chrome)**:
  - Critical: `#e5484d`
  - High: `#f76b15`
  - Medium: `#e5a000`
  - Low / Info: `#3b82f6`
  - Healthy / Verified: `#30a46c`

### 1.2 Typography & Layout Grammar
- **UI Font**: `Inter`, system-ui, sans-serif (`13px`–`14px` base density for tables).
- **Monospace**: `JetBrains Mono` / `ui-monospace` with `font-variant-numeric: tabular-nums` for all timestamps, SHA-256 hashes, IPs, PIDs, ports, and Sui object IDs.
- **Consistent Page Skeleton**: Every route follows the exact same 4-zone vertical rhythm:
  1. `PageHeader` (title, 1-line description, right-aligned primary action)
  2. `KpiRow` (optional 4-column compact metric strip)
  3. `FilterBar` (search input + segmented status/category tabs)
  4. `DataTable` + optional right-hand `DetailDrawer`

---

## 2. DRY Shared Component Architecture (`src/lib/components/`)

To avoid duplicating table markup, badge styles, drawers, and fetch logic across 11 routes, all pages are built from **7 shared primitives**:

| Component | Responsibility | Used By |
| :--- | :--- | :--- |
| **`PageHeader.svelte`** | Standard page title, subtitle, and action button slot | All 11 routes |
| **`KpiRow.svelte`** | Compact 4-card numeric summary strip (`tabular-nums`) | `/`, `/nodes`, `/inventory/software`, `/compliance` |
| **`FilterBar.svelte`** | Segmented pill filters + scoped search + result count | `/`, `/threats`, `/nodes`, `/inventory/software`, `/detectors` |
| **`DataTable.svelte`** | Generic typed table with sortable headers, row click, empty state | `/`, `/threats`, `/nodes`, `/inventory/software`, `/detectors` |
| **`StatusBadge.svelte`** | Single mapping for `Severity`, `AlertStatus`, `EndpointStatus`, `Pass/Fail` | All data views |
| **`DetailDrawer.svelte`** | Slide-over inspector (`Esc` to close, key-value grid, raw JSON tab, action bar) | `/` (Alert), `/threats` (Log), `/nodes` (Host) |
| **`ToastHost.svelte`** | Subtle bottom-right notifications for API / Sui TX / Live Response feedback | Global (`+layout.svelte`) |

---

## 3. Grouping Mocked Functionalities by Type (No Duplication)

Instead of building bespoke one-off backends for each page, all remaining mocked/scaffolded UI features group into **3 shared functional families**:

### Group A: Telemetry, Detection & Case Triage
*Routes: `/`, `/incidents`, `/threats`, `/detectors`*
- **Shared Mechanism**: All 4 views operate on the single pipeline:
  `SiemTelemetryEvent` → `thorium_core::rules::evaluate_event()` → `XdrAlertRecord` (grouped by `hostname` + `rule_id` into `Incident`s).
- **Zero Duplication**: One `Store` query/filter helper serves both `/threats` (raw events) and `/` + `/incidents` (alerts & correlated cases); `/detectors` toggles rules in the exact same `ControlPlaneState.rules` vector.

### Group B: Fleet, Software & Compliance Inventory
*Routes: `/nodes`, `/inventory/software`, `/compliance`*
- **Shared Mechanism**: All 3 views are projections of a single `HostInventorySnapshot` pushed by `thorium-agent`:
  - `/nodes` projects host identity, hardware (`cpu_count`, `memory_mb`, `disk`), `listening_ports`, and `packages`.
  - `/inventory/software` aggregates `packages` across all hosts (`GET /api/v1/inventory/software`).
  - `/compliance` aggregates `posture_checks` across all hosts (`GET /api/v1/compliance`).

### Group C: Active Response, Automation & On-Chain Governance
*Routes: `/playbooks`, `/registries`, `/config`, `/settings`*
- **Shared Mechanism**:
  - `/playbooks` + live buttons in `/` & `/nodes` all dispatch the same `LiveResponseCommand` enum (`IsolateHost`, `KillProcess`, `BanHash`, `CollectInventory`).
  - `/registries` + `/config` share the Sui PTB builder & RPC reader in `src/lib/sui.ts`.

---

## 4. Staged Implementation Plan

### Stage 1 — Sleek Design System & Shared Components
1. Update `src/app.css` with flat dark tokens, crisp `1px` borders, `tabular-nums`, and remove all glow/blur rules.
2. Create `src/lib/components/` (`PageHeader`, `KpiRow`, `FilterBar`, `DataTable`, `StatusBadge`, `DetailDrawer`, `ToastHost`).
3. Refactor `+layout.svelte` (clean `240px` sidebar, remove flashy gradients) and `/` (`SOC Overview`) to use the new primitives.

### Stage 2 — Wire Inventory, Software, Detectors & Compliance to `thorium-control`
1. Create `src/lib/api.ts` typed client for `http://127.0.0.1:8080/api/v1/...`.
2. Upgrade `/nodes` Host Inspector into a multi-tab `DetailDrawer` showing real `packages`, `listening_ports`, `posture_checks`, CPU/RAM/disk from `HostInventorySnapshot`.
3. Replace mock arrays in `/inventory/software`, `/compliance`, and `/detectors` with live fetches from `/api/v1/inventory/software`, `/api/v1/compliance`, and `/api/v1/detectors` (with real `POST /api/v1/detectors/:id/toggle`).

### Stage 3 — Incident Correlation & SOAR Playbook Engine
1. Add `Incident` correlation (grouping alerts by `hostname` + time window) and `Playbook` auto-evaluation (matching incoming alerts to `LiveResponseCommand`s) in `thorium-control/src/store.rs`.
2. Expose `GET /api/v1/incidents` and `GET/POST /api/v1/playbooks` in `thorium-control/src/main.rs`.
3. Wire `/incidents` and `/playbooks` to those live endpoints.

### Stage 4 — Live Response & On-Chain Sui Closure
1. Wire `Kill PID` and `Collect Inventory` buttons in `/nodes` and `/` drawers to `soc.sendEndpointCommand(...)`.
2. Wire `Ban Hash Fleet-Wide` to both Sui `buildPublishBlockingRuleTx` (`src/lib/sui.ts`) and `BanHash` live response command.
3. Add persistent `agent.toml` / `prover.toml` export and endpoint WS/Control Plane URL configuration in `/config` and `/settings`.
