#!/usr/bin/env bash
set -euo pipefail

# Triggers a repeatable live attack & detection sequence inside thorium-test-alma10:
# 1. Drops & executes /tmp/demo_dropper on thorium-test-alma10 (real SHA-256 + PID/PPID)
# 2. Posts an ebpf_block (THOR-001) telemetry event with that real binary SHA-256
# 3. Sends 3x failed SSH authentication syslog events to UDP :1514 to fire CORR-BRUTEFORCE
# 4. Prints live Web UI triage & containment walkthrough steps

SSH_KEY="${HOME}/.cache/thorium-vms/demo_id_ed25519"
LIBVIRT_URI="qemu:///system"
CONTROL_URL="http://127.0.0.1:8080"
VM="thorium-test-alma10"

echo "[1/4] Locating ${VM}..."
ALMA_IP="$(virsh -c "$LIBVIRT_URI" domifaddr "$VM" 2>/dev/null | awk '/ipv4/ {print $4}' | cut -d/ -f1 | head -n1 || true)"
if [[ -z "$ALMA_IP" ]]; then
  echo "ERROR: ${VM} is not running. Run ./demo/start_live_demo.sh first." >&2
  exit 1
fi

echo "[2/4] Dropping /tmp/demo_dropper inside ${VM} (${ALMA_IP})..."
DROPPER_INFO="$(ssh -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null "thorium@${ALMA_IP}" bash -s <<'REMOTE'
cp /bin/true /tmp/demo_dropper
chmod +x /tmp/demo_dropper
/tmp/demo_dropper
SHA="$(sha256sum /tmp/demo_dropper | awk '{print $1}')"
echo "${SHA} $$ $PPID"
REMOTE
)"
read -r DROPPER_SHA DROPPER_PID DROPPER_PPID <<< "$DROPPER_INFO"
NOW_TS="$(date +%s)"
EVENT_ID="DEMO-ATTACK-${NOW_TS}"

echo "  -> /tmp/demo_dropper sha256=${DROPPER_SHA}"

echo "[3/4] Sending THOR-001 (ebpf_block) + 3x SSH brute-force syslog events..."
curl -s -X POST "${CONTROL_URL}/api/v1/ingest/telemetry" \
  -H "Content-Type: application/json" \
  -d "{
    \"id\": \"${EVENT_ID}\",
    \"timestamp_unix\": ${NOW_TS},
    \"hostname\": \"${VM}\",
    \"category\": \"ebpf_block\",
    \"severity\": \"critical\",
    \"action\": \"exec_blocked\",
    \"actor\": \"root\",
    \"binary_path\": \"/tmp/demo_dropper\",
    \"binary_sha256\": \"${DROPPER_SHA}\",
    \"pid\": ${DROPPER_PID},
    \"ppid\": ${DROPPER_PPID},
    \"summary\": \"Blocked unsigned binary /tmp/demo_dropper (-EPERM)\",
    \"raw_json\": \"{}\"
  }" >/dev/null

# Trigger CORR-BRUTEFORCE via UDP syslog (:1514)
python3 - <<PY
import socket
sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
for i in range(3):
    msg = f"<38>1 2026-11-20T21:00:0{i}Z ${VM} sshd 440{i} - - Failed password for root from 203.0.113.42 port 5120{i} ssh2"
    sock.sendto(msg.encode(), ("127.0.0.1", 1514))
PY

sleep 1

echo "[4/4] Verifying live control-plane detections..."
python3 - <<'PY'
import json, urllib.request
alerts = json.loads(urllib.request.urlopen("http://127.0.0.1:8080/api/v1/alerts").read())
proofs = json.loads(urllib.request.urlopen("http://127.0.0.1:8080/api/v1/zkproofs").read())
print(f"  -> Active alerts   : {len(alerts)}")
for a in alerts[-4:]:
    print(f"     - [{a.get('severity','?')}] {a.get('rule_id','?')} on {a.get('hostname','?')}: {a.get('title','')}")
print(f"  -> ZK Proof records: {len(proofs)}")
PY

echo ""
echo "============================================================"
echo " Attack Triggered! Live Demo Walkthrough (http://localhost:5173):"
echo "  1. Open 'Alerts'    -> Inspect THOR-001 (/tmp/demo_dropper) & CORR-BRUTEFORCE"
echo "  2. Open 'Inventory' -> Select ${VM}, click 'Quarantine' on /tmp/demo_dropper"
echo "  3. Open 'ZK Proofs' -> Inspect cross-VM Groth16 proof records & Sui tx hashes"
echo "  4. Open 'Compliance'-> Review real CIS/kernel posture checks across both VMs"
echo "============================================================"

