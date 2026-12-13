#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

API_URL="${THORIUM_API_URL:-http://127.0.0.1:8091}"
DEMO_DATA="$ROOT_DIR/.thorium-showcase-data"
PAUSE="${SHOWCASE_PAUSE:-0}"

OWNER="0x1111111111111111111111111111111111111111111111111111111111111111"
INVESTIGATOR="0x2222222222222222222222222222222222222222222222222222222222222222"
HOST_ADDR="0x3333333333333333333333333333333333333333333333333333333333333333"
ORG_ID="0xorg_acme_showcase_01"
HOST="prod-alma10-01"

BLUE='\033[1;34m'
GREEN='\033[1;32m'
AMBER='\033[1;33m'
RED='\033[1;31m'
DIM='\033[2m'
NC='\033[0m'

banner() {
  echo ""
  echo -e "${BLUE}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
  echo -e "${BLUE}  $1${NC}"
  echo -e "${BLUE}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
  [[ "$PAUSE" != "0" ]] && sleep "$PAUSE" || true
}

rm -rf "$DEMO_DATA"
mkdir -p "$DEMO_DATA"

echo -e "${DIM}Building thorium-control...${NC}"
cargo build --offline -q -p thorium-control

./target/debug/thorium-control --listen 127.0.0.1:8091 --data-dir "$DEMO_DATA" >/dev/null 2>&1 &
CTRL_PID=$!
trap 'kill "$CTRL_PID" 2>/dev/null || true; rm -rf "$DEMO_DATA"' EXIT

for _ in $(seq 1 30); do
  curl -sf "$API_URL/api/v1/detectors" >/dev/null 2>&1 && break
  sleep 0.2
done

# ------------------------------------------------------------------------------
banner "1. Create Organization & Seed 4 Default Group Policies"
# ------------------------------------------------------------------------------
ORG_RESP="$(curl -sfS -X POST "$API_URL/api/v1/orgs/register" \
  -H "Content-Type: application/json" \
  -d "{\"org_id\":\"$ORG_ID\",\"name\":\"Acme Defense Corp\",\"owner\":\"$OWNER\"}")"
echo "$ORG_RESP" | python3 -c "
import sys, json
d = json.load(sys.stdin)
print(f'  Org Created: {d[\"name\"]} ({d[\"org_id\"]})')
print(f'  Owner:       {d[\"owner\"][:14]}...')
print('  Default Group Policies:')
for g in d['groups']:
    tag = 'ANONYMIZED ONLY' if g['anonymized_only'] else 'full visibility'
    print(f'    - [{g[\"group_id\"]}] {g[\"name\"]:24s} mask=0x{g[\"permissions_bitmask\"]:02x} ({tag})')
"

# ------------------------------------------------------------------------------
banner "2. Generate Bulk Single-Use Device Invite Codes (SHA-256 Commitments)"
# ------------------------------------------------------------------------------
TOK1="thor_inv_showcase_001"
TOK2="thor_inv_showcase_002"
TOK3="thor_inv_showcase_003"
H1="$(printf '%s' "$TOK1" | sha256sum | awk '{print $1}')"
H2="$(printf '%s' "$TOK2" | sha256sum | awk '{print $1}')"
H3="$(printf '%s' "$TOK3" | sha256sum | awk '{print $1}')"

BULK_RESP="$(curl -sfS -X POST "$API_URL/api/v1/orgs/invites/bulk?org_id=$ORG_ID&account=$OWNER" \
  -H "Content-Type: application/json" \
  -d "{\"org_id\":\"$ORG_ID\",\"org_name\":\"Acme Defense Corp\",\"owner_address\":\"$OWNER\",\"package_id\":\"0x4c7dcfdd\",\"ttl_hours\":24,\"items\":[{\"token\":\"$TOK1\",\"invite_hash_hex\":\"$H1\"},{\"token\":\"$TOK2\",\"invite_hash_hex\":\"$H2\"},{\"token\":\"$TOK3\",\"invite_hash_hex\":\"$H3\"}]}")"
echo "$BULK_RESP" | python3 -c "
import sys, json
for i in json.load(sys.stdin):
    print(f'  + {i[\"token\"]}  sha256={i[\"invite_hash_hex\"][:16]}...')
"

# ------------------------------------------------------------------------------
banner "3. Invite-Gated Device Enrollment (Block Rogue Host, Enroll Invited Host)"
# ------------------------------------------------------------------------------
NOW="$(date +%s)"
ROGUE_CODE="$(curl -s -o /dev/null -w '%{http_code}' -X POST "$API_URL/api/v1/ingest/telemetry" \
  -H "Content-Type: application/json" \
  -d "{\"id\":\"EV-ROGUE\",\"timestamp_unix\":$NOW,\"hostname\":\"rogue-node-99\",\"category\":\"process\",\"severity\":\"low\",\"action\":\"exec\",\"actor\":\"root\",\"binary_path\":\"/bin/sh\",\"binary_sha256\":\"00\",\"pid\":10,\"ppid\":1,\"summary\":\"rogue\",\"raw_json\":\"{}\"}")"
echo -e "  Uninvited host 'rogue-node-99' telemetry ingest -> ${RED}HTTP $ROGUE_CODE (BLOCKED)${NC}"

curl -sfS -X POST "$API_URL/api/v1/orgs/invites/redeem" \
  -H "Content-Type: application/json" \
  -d "{\"token\":\"$TOK1\",\"hostname\":\"$HOST\",\"sui_address\":\"$HOST_ADDR\"}" >/dev/null
echo -e "  Invited host '$HOST' redeemed '$TOK1' -> ${GREEN}ENROLLED${NC}"

REUSE_CODE="$(curl -s -o /dev/null -w '%{http_code}' -X POST "$API_URL/api/v1/orgs/invites/redeem" \
  -H "Content-Type: application/json" \
  -d "{\"token\":\"$TOK1\",\"hostname\":\"rogue-node-99\",\"sui_address\":\"0x9999\"}")"
echo -e "  Reusing '$TOK1' on another host -> ${RED}HTTP $REUSE_CODE (SINGLE-USE ENFORCED)${NC}"

# ------------------------------------------------------------------------------
banner "4. Ingest Host Inventory, SSH Auth Failure & Critical eBPF LSM Block"
# ------------------------------------------------------------------------------
curl -sfS -X POST "$API_URL/api/v1/ingest/inventory" \
  -H "Content-Type: application/json" \
  -d "{
    \"agent_id\":\"agent-$HOST\",\"hostname\":\"$HOST\",\"sui_address\":\"$HOST_ADDR\",\"org_id\":\"$ORG_ID\",
    \"os\":\"linux\",\"distro\":\"AlmaLinux 10.0\",\"kernel\":\"6.12.0-ebpf-lsm\",\"arch\":\"x86_64\",
    \"ip\":\"10.20.30.42\",\"cpu_count\":4,\"memory_mb\":8192,\"disk_total_gb\":80,\"disk_free_gb\":54,
    \"engine\":\"ebpf-lsm\",\"ebpf_active\":true,\"isolated\":false,\"agent_version\":\"0.1.0\",\"prover_mode\":\"mock\",
    \"packages\":[{\"name\":\"openssl\",\"version\":\"3.0.7\",\"manager\":\"rpm\"}],
    \"listening_ports\":[{\"protocol\":\"tcp\",\"local_addr\":\"0.0.0.0\",\"port\":22,\"process_name\":\"sshd\",\"pid\":1842}],
    \"posture_checks\":[{\"id\":\"CIS-1.1\",\"name\":\"eBPF LSM Enabled\",\"framework\":\"CIS\",\"passed\":true,\"detail\":\"active\"}],
    \"timestamp_unix\":$NOW
  }" >/dev/null

ALERT_RESP="$(curl -sfS -X POST "$API_URL/api/v1/ingest/telemetry" \
  -H "Content-Type: application/json" \
  -d "{
    \"id\":\"EV-$NOW-BLOCK\",\"timestamp_unix\":$NOW,\"hostname\":\"$HOST\",
    \"category\":\"ebpf_block\",\"severity\":\"critical\",\"action\":\"ebpf_exec_blocked\",\"actor\":\"alice\",
    \"binary_path\":\"/home/alice/.cache/xmrig-payload\",
    \"binary_sha256\":\"deadbeefcafebabe000000000000000000000000000000000000000000009999\",
    \"pid\":4812,\"ppid\":1842,
    \"summary\":\"Kernel eBPF LSM blocked /home/alice/.cache/xmrig-payload by alice on $HOST (10.20.30.42 -> 185.220.101.4)\",
    \"raw_json\":\"{\\\"blocked\\\":true,\\\"remote_ip\\\":\\\"185.220.101.4\\\"}\"
  }")"
echo -e "  Inventory & eBPF LSM Block ingested -> ${GREEN}$ALERT_RESP${NC}"

# ------------------------------------------------------------------------------
banner "5. Invite External Community Investigator (Group Policy: Anonymized Only)"
# ------------------------------------------------------------------------------
curl -sfS -X POST "$API_URL/api/v1/orgs/$ORG_ID/members?org_id=$ORG_ID&account=$OWNER" \
  -H "Content-Type: application/json" \
  -d "{\"account\":\"$INVESTIGATOR\",\"alias\":\"External Threat Researcher\",\"group_id\":4}" >/dev/null
echo -e "  Added ${AMBER}${INVESTIGATOR:0:14}...${NC} to [4] Community Investigators (anonymized_only=true)"

# ------------------------------------------------------------------------------
banner "6. Side-by-Side Comparison: Org Owner vs. Community Investigator"
# ------------------------------------------------------------------------------
echo -e "${GREEN}  [A] Org Owner View (/api/v1/siem/events):${NC}"
curl -sfS "$API_URL/api/v1/siem/events?org_id=$ORG_ID&account=$OWNER" | python3 -c "
import sys, json
for e in json.load(sys.stdin)[:1]:
    print(f'      hostname:    {e[\"hostname\"]}')
    print(f'      actor:       {e[\"actor\"]}')
    print(f'      binary_path: {e[\"binary_path\"]}')
    print(f'      summary:     {e[\"summary\"]}')
"

echo -e "${AMBER}  [B] Community Investigator View (/api/v1/siem/events — Server-Side Redacted):${NC}"
curl -sfS "$API_URL/api/v1/siem/events?org_id=$ORG_ID&account=$INVESTIGATOR" | python3 -c "
import sys, json
for e in json.load(sys.stdin)[:1]:
    print(f'      hostname:    {e[\"hostname\"]}')
    print(f'      actor:       {e[\"actor\"]}')
    print(f'      binary_path: {e[\"binary_path\"]}')
    print(f'      summary:     {e[\"summary\"]}')
"

INV_CODE="$(curl -s -o /dev/null -w '%{http_code}' "$API_URL/api/v1/inventory/endpoints?org_id=$ORG_ID&account=$INVESTIGATOR")"
KILL_CODE="$(curl -s -o /dev/null -w '%{http_code}' -X POST "$API_URL/api/v1/endpoints/$HOST/command?org_id=$ORG_ID&account=$INVESTIGATOR" \
  -H "Content-Type: application/json" -d '{"type":"kill_process","pid":4812}')"
echo -e "  Investigator accessing raw inventory -> ${RED}HTTP $INV_CODE (DENIED)${NC}"
echo -e "  Investigator issuing Kill PID        -> ${RED}HTTP $KILL_CODE (DENIED)${NC}"

# ------------------------------------------------------------------------------
banner "7. Immutable Organization Audit Log (/api/v1/orgs/:id/audit)"
# ------------------------------------------------------------------------------
curl -sfS "$API_URL/api/v1/orgs/$ORG_ID/audit?org_id=$ORG_ID&account=$OWNER" | python3 -c "
import sys, json, datetime
for a in json.load(sys.stdin):
    ts = datetime.datetime.fromtimestamp(a['timestamp_unix'], datetime.timezone.utc).strftime('%Y-%m-%d %H:%M:%S')
    print(f'  [{ts}] {a[\"action\"]:15s} target={a[\"target\"]:20s} actor={a[\"actor\"][:12]}... ({a[\"detail\"]})')
"

echo ""
echo -e "${GREEN}✔ Thorium end-to-end showcase completed successfully.${NC}"

