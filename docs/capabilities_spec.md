# Thorium Functional Specification: XDR, SIEM & Inventory Management

This document defines the complete functional specification for **Thorium** across its three core security pillars—**XDR (Extended Detection & Response)**, **SIEM (Security Information & Event Management)**, and **Inventory Management**—structured directly for UI design, component architecture, and backend/on-chain integration.

Each capability is tagged with its current implementation status:
- **`[IMPLEMENTED]`**: Working end-to-end in the codebase today.
- **`[PARTIAL]`**: UI shell/mock or partial backend exists; needs full wiring.
- **`[PLANNED]`**: Target capability to be implemented.

---

## 0. System Architecture & UI Integration Model

Thorium combines **local kernel/endpoint enforcement**, **zero-knowledge proof generation (`thorium-prover`)**, **on-chain policy & attestation (`Sui Move`)**, and a **SvelteKit 5 SOC Console (`src/`)**.

| Layer | Transport / Interface | Purpose |
| :--- | :--- | :--- |
| **Endpoint Telemetry & Live Response** | `wss://<agent-ip>:9443` (TLS 1.3 WebSocket) | Real-time event stream, endpoint status, live isolate/kill commands |
| **Control Plane API** *(Planned)* | HTTPS REST / gRPC (`/api/v1/...`) | Multi-host fleet aggregation, SIEM query engine, case management, RBAC |
| **On-Chain Governance & Trust** | Sui JSON-RPC (`devnet` / `testnet` / `mainnet`) | Org & Device registry, Prover pool, Hash blocklists/allowlists, zkVM proof verification |
| **Frontend State** | Svelte 5 Runes (`SocStore`, `agentWs`) | Unified reactive state across Overview, SIEM Hunt, Inventory, Policies, and Settings |

---

## 1. Pillar I: XDR (Extended Detection & Response)

### 1.1 Endpoint Telemetry & Kernel Sensors
| ID | Capability | Details & OS Scope | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **XDR-1.1.1** | Process Execution Monitoring | Capture `execve`/process spawn with PID, PPID, UID/GID, CLI args, binary path, and SHA-256 hash (`bpf_ima_file_hash` on Linux 5.18+, ESF `ES_EVENT_TYPE_AUTH_EXEC` on macOS, ETW Process on Windows). | Live Feed, Alert Drawer, Process Tree | `[PARTIAL]` (Linux eBPF active; macOS/Win adapters built) |
| **XDR-1.1.2** | Mandatory Execution Blocking | Inline block of unauthorized/malicious binaries before execution (`lsm/bprm_check_security` on Linux, ESF AUTH on macOS, Minifilter/AMSI on Windows). | Detection Queue, Policy Manager | `[PARTIAL]` |
| **XDR-1.1.3** | Network Connection & Socket Telemetry | Track outbound/inbound TCP/UDP connections, DNS queries, listening sockets, remote IP/port, and owning PID. | SIEM Hunt, Host Inspector (Network tab) | `[PLANNED]` |
| **XDR-1.1.4** | File Integrity & Sensitive Path Monitoring | Monitor writes/modifications/deletes to `/etc`, `/usr/bin`, SSH keys, LaunchDaemons, Windows Registry Run keys. | SIEM Hunt, Alert Drawer | `[PLANNED]` |
| **XDR-1.1.5** | Memory & Injection Detection | Detect `ptrace`, `process_vm_writev`, unsigned dylib/DLL injection, RWX anonymous memory mappings. | Detection Queue | `[PLANNED]` |
| **XDR-1.1.6** | Kernel & Persistence Monitoring | Detect `insmod`/`modprobe`, eBPF program loads, cron/systemd unit creation, sudoers edits. | Detection Queue, SIEM Hunt | `[PLANNED]` |

### 1.2 Detection Engine & Correlation
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **XDR-1.2.1** | Hash Blocklist / Allowlist Matching | Match binary SHA-256 against Sui on-chain Merkle roots (`RegistryList`) cached in eBPF/agent maps. | `/registries`, Detection Queue | `[PARTIAL]` |
| **XDR-1.2.2** | Behavioral & Sigma-Style Rules | Declarative YAML/JSON rules matching process lineage (e.g., `nginx -> sh -> curl`), encoded PowerShell/bash, reverse shells. | `/detectors` (Rule Manager) | `[PLANNED]` |
| **XDR-1.2.3** | MITRE ATT&CK Tagging | Map every detection to Tactics & Techniques (e.g., `TA0002 Execution`, `T1059.004 Unix Shell`). | Alert Table, Alert Detail Drawer, MITRE Heatmap | `[PARTIAL]` (UI fields present) |
| **XDR-1.2.4** | Process Tree Reconstruction | Build parent-child execution graph (`systemd -> sshd -> bash -> curl -> payload`) for root-cause analysis. | Alert Detail Drawer / Incident Graph | `[PLANNED]` |
| **XDR-1.2.5** | Multi-Event Incident Correlation | Group related alerts on the same host/user/timeframe into a single **Incident** with unified risk score. | `/incidents` (Incident Workbench) | `[PLANNED]` |
| **XDR-1.2.6** | Threat Intelligence IOC Matching | Match IPs, domains, URLs, and hashes against external feeds (MISP, Abuse.ch, OTX) + Sui community lists. | `/registries`, Alert Drawer | `[PLANNED]` |

### 1.3 Alert Triage & Case Management
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **XDR-1.3.1** | Severity & Status Filtering | Filter detections by `Critical / High / Medium / Low` and `Open / Investigating / Resolved / Suppressed`. | `/` (SOC Overview Queue) | `[IMPLEMENTED]` (UI state) |
| **XDR-1.3.2** | Alert Detail Slide-Over Drawer | Inspect host, binary path, SHA-256, MITRE ID, zk-proof status, raw telemetry, and response actions. | `/` (SOC Overview Drawer) | `[IMPLEMENTED]` (UI state) |
| **XDR-1.3.3** | Analyst Assignment & Comments | Assign alerts/incidents to SOC analysts, add investigation notes, and view audit history of state changes. | Alert Drawer, `/incidents` | `[PLANNED]` |
| **XDR-1.3.4** | Suppression & Allowlist Exceptions | Create scoped exceptions (e.g., suppress hash `abc...` on host `ci-runner-*`) with expiration dates. | Alert Drawer -> "Allowlist" modal | `[PLANNED]` |
| **XDR-1.3.5** | SLA & MTTD / MTTR Metrics | Track Mean Time to Detect and Mean Time to Respond across severity tiers. | `/` (KPI Strip & Analytics) | `[PLANNED]` |

### 1.4 Active Response & Remediation (SOAR)
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **XDR-1.4.1** | Host Network Isolation | Block all non-management traffic on an endpoint (eBPF TC/XDP on Linux, `pfctl` on macOS, WFP on Windows) while keeping control-plane `wss://` alive. | `/` Drawer, `/nodes` Inspector & Table | `[PARTIAL]` (UI toggle + Linux/Win/macOS engine hooks) |
| **XDR-1.4.2** | Remote Process Termination | Send `SIGKILL` / `TerminateProcess` to a malicious PID/process tree from the console. | Alert Drawer, Host Inspector (Processes) | `[PLANNED]` |
| **XDR-1.4.3** | File Quarantine & Retrieval | Move malicious binary to encrypted quarantine vault and optionally download sample for analysis. | Alert Drawer | `[PLANNED]` |
| **XDR-1.4.4** | One-Click On-Chain Hash Ban | Publish malicious SHA-256 directly to a Sui `RegistryList` via PTB so the entire fleet blocks it immediately. | Alert Drawer -> "Ban Fleet-Wide", `/registries` | `[PARTIAL]` (`buildPublishBlockingRuleTx` exists) |
| **XDR-1.4.5** | Automated Response Playbooks | Trigger workflows on conditions (e.g., *If Critical + Confidence > 90% -> Isolate Host + Notify Slack/Webhook*). | `/playbooks` | `[PLANNED]` |
| **XDR-1.4.6** | Live Forensic Shell / Artifact Triage | Read-only remote diagnostic commands (`ps`, `netstat`, `lsof`, log bundle export) over authenticated WS. | `/nodes` Host Inspector | `[PLANNED]` |

### 1.5 zkVM Proof-of-Enforcement & Cryptographic Attestation
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **XDR-1.5.1** | Execution & Policy Proof Generation | `thorium-prover` (SP1 zkVM) proves that an endpoint evaluated policy against a binary hash honestly. | Alert Drawer (`zk Verified` badge), `/nodes` | `[PARTIAL]` (`mock` & `sp1` backends) |
| **XDR-1.5.2** | On-Chain Proof Verification | Submit proof + public inputs to Sui `verifier.move` contract for immutable auditability. | `/registries`, Proof Explorer modal | `[PARTIAL]` |

---

## 2. Pillar II: SIEM (Security Information & Event Management)

### 2.1 Log Collection & Normalization
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **SIEM-2.1.1** | Live Agent Event Streaming | Stream telemetry over TLS 1.3 `wss://` from endpoints into the UI and ingestion pipeline. | `/threats`, Global Status Bar | `[IMPLEMENTED]` |
| **SIEM-2.1.2** | OCSF / ECS Schema Normalization | Normalize Linux/macOS/Windows events into a unified schema (`timestamp`, `category`, `action`, `actor`, `process`, `network`, `host`, `outcome`). | `/threats` Table & Field Picker | `[PARTIAL]` |
| **SIEM-2.1.3** | OS & Auth Log Collectors | Ingest `journald` / `/var/log/auth.log` / `auditd`, macOS Unified Log, Windows Security Event Log (4624/4625/4688). | `/threats` (`Auth` category), `/settings` Collectors | `[PLANNED]` |
| **SIEM-2.1.4** | External Syslog & Webhook Ingest | Accept RFC 5424 Syslog, AWS CloudTrail, Entra ID / Okta, and firewall logs into central SIEM store. | `/settings` -> Ingestion Sources | `[PLANNED]` |

### 2.2 Log Explorer & Threat Hunting
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **SIEM-2.2.1** | Global & Scoped Search Query Bar | Filter logs by keyword, hostname, PID, hash, IP, or structured query (`host:thorium-alma AND category:process`). | Topbar Search, `/threats` Query Bar | `[PARTIAL]` (Substring search implemented) |
| **SIEM-2.2.2** | Time-Range Picker & Event Histogram | Select presets (`15m`, `1h`, `24h`, `7d`, custom range) with a timeline bar chart showing event volume spikes. | Topbar Time Pills, `/threats` Histogram | `[PARTIAL]` (Time pills in UI) |
| **SIEM-2.2.3** | Faceted Category & Severity Filters | One-click pills for `All`, `Process`, `Network`, `Auth`, `File`, `eBPF Block` plus dynamic field facets. | `/threats` Filter Strip | `[IMPLEMENTED]` (Core pills) |
| **SIEM-2.2.4** | Raw JSON & Parsed Field Inspector | Click any log row to inspect formatted JSON, copy fields, or pivot to `"Filter by this Host/Hash/IP"`. | `/threats` Inspector Panel | `[IMPLEMENTED]` (JSON inspector) |
| **SIEM-2.2.5** | Saved Hunts & Scheduled Queries | Save frequent hunting queries, pin them to dashboards, or schedule them to fire alerts. | `/threats` Saved Queries Sidebar | `[PLANNED]` |
| **SIEM-2.2.6** | Log Export | Export filtered query results as CSV, JSON, or NDJSON for external review. | `/threats` Toolbar | `[PLANNED]` |

### 2.3 Correlation, Retention & Compliance
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **SIEM-2.3.1** | Stateful Correlation Rules | Sliding-window rules (e.g., *5 failed SSH logins + 1 successful login within 2m -> Brute Force Success*). | `/detectors` | `[PLANNED]` |
| **SIEM-2.3.2** | Tamper-Evident Log Anchoring | Periodically hash log batches into Merkle roots and anchor on Sui so log tampering is cryptographically detectable. | `/compliance` / Audit Verification | `[PLANNED]` |
| **SIEM-2.3.3** | Retention Policies & Storage Metrics | Configure Hot (searchable SSD) vs Cold (S3/archive) retention (30d / 90d / 365d) and monitor EPS (Events/Sec). | `/settings` -> Storage & Retention | `[PLANNED]` |
| **SIEM-2.3.4** | Compliance Dashboards | Pre-built control views for **SOC 2**, **ISO 27001**, **NIS2**, and **PCI-DSS** backed by SIEM & XDR evidence. | `/compliance` | `[PLANNED]` |

---

## 3. Pillar III: Inventory Management (Assets, Software & Fleet)

### 3.1 Endpoint & Hardware Asset Inventory
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **INV-3.1.1** | Hostname-First Fleet Directory | Display real hostnames (`thorium-test-alma10`, `mac-eng-01`, etc.), OS/distro, kernel version, IP, and status. | `/nodes` Inventory Table | `[IMPLEMENTED]` |
| **INV-3.1.2** | Hardware & System Metadata | Collect CPU model/cores, RAM, disk capacity/usage, architecture (`x86_64`/`arm64`), MAC addresses, and VM/Cloud provider tags. | `/nodes` Host Inspector | `[PLANNED]` |
| **INV-3.1.3** | Asset Lifecycle & Heartbeat Tracking | Track `Online`, `Isolated`, `Offline`, `Decommissioned`, `Revoked` states, `first_seen`, and `last_heartbeat`. | `/nodes` Status Tabs & Badges | `[PARTIAL]` |
| **INV-3.1.4** | Asset Grouping, Tags & Criticality | Organize endpoints into groups (`Production`, `Workstations`, `VMs`, `DMZ`) with criticality tiers (`Tier 0/1/2`). | `/nodes` Filter & Tag Editor | `[PLANNED]` |

### 3.2 Sensor Health & Security Posture
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **INV-3.2.1** | Enforcement Engine Visibility | Show active kernel enforcement driver (`eBPF LSM + IMA`, `macOS ESF`, `Windows WFP`), degraded states, and errors. | `/nodes` Table & Host Inspector | `[PARTIAL]` |
| **INV-3.2.2** | Agent & Prover Version Tracking | Track `thorium-agent` and `thorium-prover` versions, prover mode (`colocated` / `remote`), and pending upgrades. | `/nodes` Host Inspector | `[PLANNED]` |
| **INV-3.2.3** | Cryptographic Identity & Cert Health | Display endpoint Ed25519 public key fingerprint, Sui Device Object ID, and TLS 1.3 cert expiration. | `/nodes` Host Inspector | `[PLANNED]` |

### 3.3 Software, Services & Vulnerability Inventory (SBOM / CVE)
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **INV-3.3.1** | Installed Software & Package Inventory | Periodically enumerate `rpm`, `dpkg`, `brew`, `winget`/MSI packages with versions and publisher. | `/nodes` Inspector -> "Software" Tab | `[PLANNED]` |
| **INV-3.3.2** | Running Services & Listening Ports | Snapshot active systemd/launchd/Windows services and open TCP/UDP ports per host. | `/nodes` Inspector -> "Services & Ports" Tab | `[PLANNED]` |
| **INV-3.3.3** | Binary Hash & SBOM Catalog | Index observed executables across the fleet by SHA-256, signer, and prevalence (e.g., *seen on 1 host vs 500 hosts*). | `/inventory/software` | `[PLANNED]` |
| **INV-3.3.4** | CVE & Kernel Patch Assessment | Match installed packages & kernel versions against NVD/OSV advisories to surface vulnerable hosts. | `/inventory/vulnerabilities`, Host Inspector | `[PLANNED]` |
| **INV-3.3.5** | Hardening & Posture Benchmarks | Check kernel flags (`lsm=...,bpf`, `ima_policy=tcb`), disk encryption, firewall status, and root SSH config. | `/compliance`, Host Inspector | `[PLANNED]` |

### 3.4 On-Chain Organization & Fleet Governance (Sui Move)
| ID | Capability | Details | UI Touchpoint | Status |
| :--- | :--- | :--- | :--- | :--- |
| **INV-3.4.1** | Organization Management | Create and manage Organizations on Sui (`org::create_org`). | `/nodes` -> Sui Fleet Actions | `[PARTIAL]` (`buildCreateOrgTx` wired) |
| **INV-3.4.2** | Device Enrollment & Revocation | Register endpoint public keys to an Org (`org::add_device`) and revoke compromised devices (`org::revoke_device`). | `/nodes` Table & Sui Actions | `[PARTIAL]` (`buildAddDeviceTx`, `buildRevokeDeviceTx`) |
| **INV-3.4.3** | Prover Pool Assignment | Assign remote/shared zkVM provers to endpoints (`org::assign_prover`). | `/nodes` -> Prover Pool Panel | `[PARTIAL]` (`buildAssignProverTx`) |
| **INV-3.4.4** | Policy & Blocklist Subscriptions | Create `RegistryList` objects and publish blocking rules (`registry::create_list`, `publish_blocking_rule`). | `/registries` | `[PARTIAL]` |

---

## 4. UI Route Map & Component Matrix

| Route | Section | Primary Purpose | Key UI Components |
| :--- | :--- | :--- | :--- |
| **`/`** | `MONITOR` | **SOC Overview & XDR Triage** | KPI Strip, Severity Filter Bar, Active Detection Queue Table, Alert Detail Slide-Over Drawer, Sui Network Status Card |
| **`/incidents`** *(Planned)* | `MONITOR` | **Incident Workbench** | Correlated Incident List, Process Execution Tree Graph, Investigation Timeline, Analyst Notes |
| **`/threats`** | `MONITOR` | **SIEM Log Explorer & Hunt** | KQL Search Bar, Event Volume Histogram, Category Pills, Live/Historical Event Stream Table, Raw JSON & Pivot Inspector |
| **`/nodes`** | `INVENTORY & FLEET` | **Endpoint Inventory & Provers** | Fleet Summary Cards, Status Tabs, Hostname-Indexed Inventory Table, Multi-Tab Host Inspector (Overview / Processes / Software / Ports), Isolate/Revoke Controls, Sui PTB Builders |
| **`/inventory/software`** *(Planned)* | `INVENTORY & FLEET` | **Software, Binaries & CVEs** | Fleet-wide Package Search, Rare Binary Prevalence Table, CVE Severity Breakdown |
| **`/registries`** | `INTELLIGENCE & CHAIN` | **Threat Intel & On-Chain Lists** | Sui `RegistryList` Explorer, SHA-256 Blocklist/Allowlist Editor, IOC Feed Sync |
| **`/detectors`** *(Planned)* | `INTELLIGENCE & CHAIN` | **Detection & Correlation Rules** | Sigma/Behavioral Rule Editor, Enable/Disable Toggles, MITRE ATT&CK Coverage Matrix |
| **`/playbooks`** *(Planned)* | `INTELLIGENCE & CHAIN` | **SOAR Response Automation** | Trigger-Condition-Action Builder, Approval Queue, Execution Audit Log |
| **`/compliance`** *(Planned)* | `SYSTEM` | **Posture & Audit Reports** | CIS/OS Hardening Score, Sui Merkle Log Verification, SOC2/ISO27001/NIS2 Export |
| **`/config`** | `SYSTEM` | **Policy & Agent Config** | Global `xdr_config` Viewer/Editor, Agent `agent.toml` / `prover.toml` Generator |
| **`/settings`** | `SYSTEM` | **Connections & Admin** | Agent WebSocket URL (`wss://`), Sui Network & Wallet Connect, Retention & RBAC Settings |

---

## 5. Core TypeScript Data Contracts (For UI Development)

To build the UI cleanly against both mock/local state and future live endpoints, all Svelte components should consume these canonical interfaces (extending `src/lib/soc.svelte.ts`):

```typescript
export type Severity = 'critical' | 'high' | 'medium' | 'low' | 'info';
export type AlertStatus = 'open' | 'investigating' | 'resolved' | 'suppressed';
export type EndpointStatus = 'online' | 'isolated' | 'offline' | 'revoked';
export type SiemCategory = 'process' | 'network' | 'auth' | 'file' | 'ebpf_block';

export interface XdrAlert {
  id: string;
  timestamp: string;
  hostname: string;
  endpointId: string;
  title: string;
  description: string;
  severity: Severity;
  confidence: number; // 0-100
  status: AlertStatus;
  mitreTactic: string;
  mitreTechnique: string;
  processName: string;
  processPath: string;
  pid: number;
  ppid: number;
  sha256: string;
  zkVerified: boolean;
  suiTxDigest?: string;
  assignedTo?: string;
}

export interface SiemEvent {
  id: string;
  timestamp: string;
  hostname: string;
  category: SiemCategory;
  severity: Severity;
  action: string;
  actor: string;
  summary: string;
  raw: Record<string, unknown>;
}

export interface EndpointAsset {
  id: string;
  hostname: string;
  os: 'linux' | 'macos' | 'windows';
  distro: string;
  kernel: string;
  arch: string;
  ip: string;
  status: EndpointStatus;
  isolated: boolean;
  engine: string; // e.g. 'eBPF LSM + IMA', 'macOS ESF', 'Windows WFP'
  proverMode: 'colocated' | 'remote';
  agentVersion: string;
  lastSeen: string;
  tags: string[];
  suiDeviceId?: string;
}
```
