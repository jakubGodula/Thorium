#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

API_URL="${THORIUM_API_URL:-http://127.0.0.1:8080}"
DEMO_DATA="$ROOT_DIR/.thorium-walkthrough-data"

OWNER_ADDR="0xdeb1ae5be69aaa53591381fbf799232bf350ceed8875a2875a53a07675caa583"
RESPONDER_ADDR="0xb8034537cae14572bb14f77956144eea14fc4d42748a74aa12b02c1a3223efb3"
INVESTIGATOR_ADDR="0x2f7c38f68fee0d99cf33cd5d5e6323a24014399bf997b1cfba1e5e7f81204a89"
HOST_SUI_ADDR="0x3333333333333333333333333333333333333333333333333333333333333333"
HOSTNAME_DEMO="prod-alma10-01"

usage() {
  cat <<EOF
Thorium Recreatable Walkthrough Script

Usage:
  ./demo/record_walkthrough.sh                  # Fresh state + start control plane & UI + print recording steps
  ./demo/record_walkthrough.sh --auto-seed      # Fresh state + pre-seed Org, Device, Telemetry & Investigator
  ./demo/record_walkthrough.sh --enroll <TOKEN> # Enroll simulated host with a token you generated in the UI & stream events

EOF
}

stream_demo_telemetry() {
  local host="$1"
  local org_id="$2"
  local now
  now="$(date +%s)"

  echo "==> Sending host inventory snapshot for $host (org=$org_id)..."
  curl -sfS -X POST "$API_URL/api/v1/ingest/inventory" \
    -H "Content-Type: application/json" \
    -d "{
      \"agent_id\": \"agent-$host\",
      \"hostname\": \"$host\",
      \"sui_address\": \"$HOST_SUI_ADDR\",
      \"org_id\": \"$org_id\",
      \"os\": \"linux\",
      \"distro\": \"AlmaLinux 10.0\",
      \"kernel\": \"6.12.0-ebpf-lsm\",
      \"arch\": \"x86_64\",
      \"ip\": \"10.20.30.42\",
      \"cpu_count\": 4,
      \"memory_mb\": 8192,
      \"disk_total_gb\": 80,
      \"disk_free_gb\": 54,
      \"engine\": \"ebpf-lsm\",
      \"ebpf_active\": true,
      \"isolated\": false,
      \"agent_version\": \"0.1.0\",
      \"prover_mode\": \"mock\",
      \"packages\": [
        {\"name\": \"openssl\", \"version\": \"3.0.7\", \"manager\": \"rpm\"},
        {\"name\": \"openssh-server\", \"version\": \"9.6p1\", \"manager\": \"rpm\"},
        {\"name\": \"systemd\", \"version\": \"256\", \"manager\": \"rpm\"}
      ],
      \"listening_ports\": [
        {\"protocol\": \"tcp\", \"local_addr\": \"0.0.0.0\", \"port\": 22, \"process_name\": \"sshd\", \"pid\": 1842}
      ],
      \"posture_checks\": [
        {\"id\": \"CIS-1.1\", \"name\": \"eBPF LSM Enabled\", \"framework\": \"CIS\", \"passed\": true, \"detail\": \"bpf LSM active\"},
        {\"id\": \"CIS-5.2\", \"name\": \"SSH Root Login Disabled\", \"framework\": \"CIS\", \"passed\": true, \"detail\": \"PermitRootLogin no\"},
        {\"id\": \"SOC2-CC6\", \"name\": \"Firewall Active\", \"framework\": \"SOC2\", \"passed\": true, \"detail\": \"nftables enforced\"}
      ],
      \"timestamp_unix\": $now
    }" >/dev/null

  echo "==> Streaming realistic SIEM + eBPF LSM block telemetry..."
  curl -sfS -X POST "$API_URL/api/v1/ingest/telemetry" \
    -H "Content-Type: application/json" \
    -d "{
      \"id\": \"EV-$now-1\",
      \"timestamp_unix\": $((now - 12)),
      \"hostname\": \"$host\",
      \"category\": \"auth\",
      \"severity\": \"medium\",
      \"action\": \"ssh_auth_failed\",
      \"actor\": \"root\",
      \"binary_path\": \"/usr/sbin/sshd\",
      \"binary_sha256\": \"a1b2c3d4e5f60000000000000000000000000000000000000000000000001111\",
      \"pid\": 1842,
      \"ppid\": 1,
      \"summary\": \"Failed SSH password for root from 185.220.101.4 on $host (internal 10.20.30.42)\",
      \"raw_json\": \"{\\\"remote_ip\\\":\\\"185.220.101.4\\\",\\\"user\\\":\\\"root\\\"}\"
    }" >/dev/null

  curl -sfS -X POST "$API_URL/api/v1/ingest/telemetry" \
    -H "Content-Type: application/json" \
    -d "{
      \"id\": \"EV-$now-2\",
      \"timestamp_unix\": $((now - 5)),
      \"hostname\": \"$host\",
      \"category\": \"ebpf_block\",
      \"severity\": \"critical\",
      \"action\": \"ebpf_exec_blocked\",
      \"actor\": \"alice\",
      \"binary_path\": \"/home/alice/.cache/xmrig-payload\",
      \"binary_sha256\": \"deadbeefcafebabe000000000000000000000000000000000000000000009999\",
      \"pid\": 4812,
      \"ppid\": 1842,
      \"summary\": \"Kernel eBPF LSM blocked execution of /home/alice/.cache/xmrig-payload by user alice on $host (10.20.30.42 -> 185.220.101.4)\",
      \"raw_json\": \"{\\\"blocked\\\":true,\\\"remote_ip\\\":\\\"185.220.101.4\\\"}\"
    }" >/dev/null
  echo "==> Telemetry & Critical Alert ingested for $host."
}

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  usage
  exit 0
fi

if [[ "${1:-}" == "--enroll" ]]; then
  TOKEN="${2:-}"
  if [[ -z "$TOKEN" ]]; then
    echo "Error: pass an invite token: ./demo/record_walkthrough.sh --enroll thor_inv_..."
    exit 1
  fi
  echo "==> Redeeming device invite token: $TOKEN"
  RESP="$(curl -sf -X POST "$API_URL/api/v1/orgs/invites/redeem" \
    -H "Content-Type: application/json" \
    -d "{\"token\":\"$TOKEN\",\"hostname\":\"$HOSTNAME_DEMO\",\"sui_address\":\"$HOST_SUI_ADDR\"}")"
  ORG_ID="$(echo "$RESP" | python3 -c "import sys,json; print(json.load(sys.stdin)['org_id'])")"
  echo "==> Enrolled $HOSTNAME_DEMO into org $ORG_ID"
  stream_demo_telemetry "$HOSTNAME_DEMO" "$ORG_ID"
  exit 0
fi

AUTO_SEED=false
if [[ "${1:-}" == "--auto-seed" ]]; then
  AUTO_SEED=true
fi

echo "==> Resetting demo state at $DEMO_DATA"
rm -rf "$DEMO_DATA"
mkdir -p "$DEMO_DATA"

echo "==> Building thorium-control..."
cargo build --offline -p thorium-control

./target/debug/thorium-control --listen 0.0.0.0:8080 --data-dir "$DEMO_DATA" &
CTRL_PID=$!
trap 'echo ""; echo "==> Stopping Thorium walkthrough..."; kill "$CTRL_PID" 2>/dev/null || true' EXIT

# Wait for control plane to be ready
for _ in $(seq 1 30); do
  if curl -sf "$API_URL/api/v1/detectors" >/dev/null 2>&1; then
    break
  fi
  sleep 0.2
done

if [[ "$AUTO_SEED" == "true" ]]; then
  echo "==> Auto-seeding deterministic walkthrough scenario..."
  ORG_ID="0x9437a8dc587708b2930619ae0193aa8abf89a241891d60591b5bf37696089248"
  curl -sf -X POST "$API_URL/api/v1/orgs/register" \
    -H "Content-Type: application/json" \
    -d "{\"org_id\":\"$ORG_ID\",\"name\":\"Acme Defense Corp\",\"owner\":\"$OWNER_ADDR\"}" >/dev/null

  INV_TOKEN="thor_inv_demo_0001"
  INV_HASH="$(printf '%s' "$INV_TOKEN" | sha256sum | awk '{print $1}')"
  curl -sfS -X POST "$API_URL/api/v1/orgs/invites/bulk?org_id=$ORG_ID&account=$OWNER_ADDR" \
    -H "Content-Type: application/json" \
    -d "{\"org_id\":\"$ORG_ID\",\"org_name\":\"Acme Defense Corp\",\"owner_address\":\"$OWNER_ADDR\",\"package_id\":\"0x4c7dcfdd\",\"ttl_hours\":24,\"items\":[{\"token\":\"$INV_TOKEN\",\"invite_hash_hex\":\"$INV_HASH\"}]}" >/dev/null

  curl -sf -X POST "$API_URL/api/v1/orgs/invites/redeem" \
    -H "Content-Type: application/json" \
    -d "{\"token\":\"$INV_TOKEN\",\"hostname\":\"$HOSTNAME_DEMO\",\"sui_address\":\"$HOST_SUI_ADDR\"}" >/dev/null

  stream_demo_telemetry "$HOSTNAME_DEMO" "$ORG_ID"

  curl -sfS -X POST "$API_URL/api/v1/orgs/$ORG_ID/members?org_id=$ORG_ID&account=$OWNER_ADDR" \
    -H "Content-Type: application/json" \
    -d "{\"account\":\"$RESPONDER_ADDR\",\"alias\":\"SOC Responder\",\"group_id\":2}" >/dev/null

  curl -sfS -X POST "$API_URL/api/v1/orgs/$ORG_ID/members?org_id=$ORG_ID&account=$OWNER_ADDR" \
    -H "Content-Type: application/json" \
    -d "{\"account\":\"$INVESTIGATOR_ADDR\",\"alias\":\"External Researcher\",\"group_id\":4}" >/dev/null

  cat <<EOF

=====================================================================
  THORIUM AUTO-SEEDED WALKTHROUGH READY FOR RECORDING
=====================================================================
  SOC Console:   http://127.0.0.1:5173
  Control Plane: $API_URL

  In the topbar Wallet Switcher (+ Add Test Wallet), paste:
    1) Org Owner (thorium-owner):
       Address: $OWNER_ADDR
       -> Full visibility, Kill PID/Quarantine, /org IAM & Audit Log.

    2) SOC Responder (thorium-responder):
       Address: $RESPONDER_ADDR
       -> Full telemetry & Live Response, NO /org IAM management.

    3) Community Investigator (thorium-investigator):
       Address: $INVESTIGATOR_ADDR
       -> Amber Anonymized Banner, redacted hostnames/IPs/paths, NO live-response or inventory.
=====================================================================

EOF
else
  cat <<EOF

=====================================================================
  THORIUM INTERACTIVE WALKTHROUGH READY FOR RECORDING
=====================================================================
  SOC Console:   http://127.0.0.1:5173
  Control Plane: $API_URL

  Recording Cue Sheet:
    [Scene 1] Open http://127.0.0.1:5173 -> Sign in with Slush (or + Quick Test Wallet).
    [Scene 2] Complete Onboarding Wizard: Create Org -> Generate Bulk Invite Codes -> Copy 1 token.
    [Scene 3] In a second terminal, enroll a simulated host & stream live eBPF attack:
                ./demo/record_walkthrough.sh --enroll <PASTE_TOKEN_HERE>
    [Scene 4] Explore SOC Overview, Incidents (Process Tree + Kill PID), and /org -> Audit Log.
    [Scene 5] In topbar Wallet Switcher -> "+ Add Test Wallet" (e.g. Investigator) -> Copy its address.
              Switch back to Owner -> /org -> Users & Investigators -> Add to "Community Investigators".
    [Scene 6] Switch to Investigator wallet -> Show Anonymized Banner & redacted SIEM logs!
=====================================================================

EOF
fi

bun run dev -- --host 0.0.0.0 --port 5173

