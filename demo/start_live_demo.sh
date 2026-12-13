#!/usr/bin/env bash
set -euo pipefail

# Starts the full Thorium live demo:
# 1. Builds latest Rust binaries (thorium-control, thorium-agent, thorium-prover) & thorium-ebpf
# 2. Starts thorium-control (HTTP :8080 + UDP Syslog :1514) & SvelteKit Web UI (:5173)
# 3. Boots thorium-test-ubuntu24 (remote zk prover on :8443 + agent) & thorium-test-alma10 (agent -> ubuntu24 prover)
# 4. Syncs latest binaries, eBPF ELF, and Sui devnet IDs from src/lib/deployed.json into both VMs

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SSH_KEY="${HOME}/.cache/thorium-vms/demo_id_ed25519"
LIBVIRT_URI="qemu:///system"
DEMO_DATA="${ROOT_DIR}/data/demo-db"
DEPLOYED_JSON="${ROOT_DIR}/src/lib/deployed.json"
EBPF_ELF="${ROOT_DIR}/target/bpfel-unknown-none/release/thorium-ebpf"

mkdir -p "$DEMO_DATA"

echo "[1/5] Building latest Thorium binaries & eBPF..."
(cd "$ROOT_DIR" && cargo build -p thorium-control -p thorium-agent -p thorium-prover)
if [[ -f "${ROOT_DIR}/thorium-ebpf/Cargo.toml" ]]; then
  (cd "$ROOT_DIR" && cargo +nightly build --manifest-path thorium-ebpf/Cargo.toml --target-dir "${ROOT_DIR}/target" --target bpfel-unknown-none --release -Z build-std=core) \
    || echo "WARNING: eBPF build skipped; using existing ${EBPF_ELF}"
fi

# Read current Sui devnet IDs from src/lib/deployed.json
read -r SUI_PKG SUI_REG SUI_VERIFIER < <(python3 - "$DEPLOYED_JSON" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
print(d["packageId"], d["globalRegistryId"], d["verifierConfigId"])
PY
)

echo "[2/5] Starting thorium-control (HTTP :8080, Syslog UDP :1514)..."
pkill -f "thorium-control --listen 127.0.0.1:8080" 2>/dev/null || true
nohup "${ROOT_DIR}/target/debug/thorium-control" \
  --listen 127.0.0.1:8080 \
  --syslog-listen 127.0.0.1:1514 \
  --data-dir "$DEMO_DATA" \
  </dev/null >/tmp/thorium-control.log 2>&1 &

echo "[3/5] Starting Web UI on http://localhost:5173 ..."
pkill -f "vite.*5173" 2>/dev/null || true
(cd "$ROOT_DIR" && nohup bun run dev -- --port 5173 </dev/null >/tmp/thorium-ui.log 2>&1 &)

sleep 2

wait_for_vm_ssh() {
  local vm="$1"
  local state
  state="$(virsh -c "$LIBVIRT_URI" domstate "$vm" 2>/dev/null || echo "missing")"
  if [[ "$state" == "missing" ]]; then
    echo "WARNING: VM $vm not found in $LIBVIRT_URI (skipping)" >&2
    return 1
  fi
  if [[ "$state" != "running" ]]; then
    echo "  -> Starting $vm in virt-manager..." >&2
    virsh -c "$LIBVIRT_URI" start "$vm" >/dev/null
  fi

  local ip=""
  for _ in {1..45}; do
    ip="$(virsh -c "$LIBVIRT_URI" domifaddr "$vm" 2>/dev/null | awk '/ipv4/ {print $4}' | cut -d/ -f1 | head -n1 || true)"
    if [[ -n "$ip" ]] && ssh -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=2 "thorium@${ip}" "true" 2>/dev/null; then
      echo "$ip"
      return 0
    fi
    sleep 2
  done
  echo "WARNING: Could not get SSH for $vm" >&2
  return 1
}

deploy_and_start_vm() {
  local vm="$1"
  local ip="$2"
  local prover_mode="$3"     # "remote" or "colocated"
  local prover_endpoint="$4" # e.g. "unix:///run/thorium/prover.sock" or "tcp://192.168.122.x:8443"

  echo "  -> Syncing binaries & eBPF ELF to ${vm} (${ip})..."
  scp -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -q \
    "${ROOT_DIR}/target/debug/thorium-agent" \
    "${ROOT_DIR}/target/debug/thorium-prover" \
    "thorium@${ip}:/tmp/"
  if [[ -f "$EBPF_ELF" ]]; then
    scp -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -q \
      "$EBPF_ELF" "thorium@${ip}:/tmp/thorium-ebpf"
  fi

  # Close any stale reverse tunnel to this IP before opening a fresh one
  pkill -f "ssh.*-R 8080:127.0.0.1:8080.*thorium@${ip}" 2>/dev/null || true
  ssh -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
    -o ExitOnForwardFailure=yes -R 8080:127.0.0.1:8080 -f -N "thorium@${ip}"

  ssh -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null "thorium@${ip}" bash -s <<REMOTE
set -euo pipefail
sudo systemctl stop thorium-agent 2>/dev/null || true
sudo systemctl stop thorium-prover 2>/dev/null || true
sudo mkdir -p /opt/thorium/bin /etc/thorium /run/thorium
sudo mv /tmp/thorium-agent /opt/thorium/bin/thorium-agent
sudo mv /tmp/thorium-prover /opt/thorium/bin/thorium-prover
sudo chmod +x /opt/thorium/bin/thorium-agent /opt/thorium/bin/thorium-prover
if [[ -f /tmp/thorium-ebpf ]]; then
  sudo mv /tmp/thorium-ebpf /opt/thorium/bin/thorium-ebpf
  sudo chmod +x /opt/thorium/bin/thorium-ebpf
fi
sudo restorecon -Rv /opt/thorium/bin 2>/dev/null || true

if [[ -f /etc/thorium/agent.toml ]]; then
  sudo sed -i 's|^control_plane_url = .*|control_plane_url = "http://127.0.0.1:8080"|' /etc/thorium/agent.toml
  grep -q '^control_plane_url' /etc/thorium/agent.toml || echo 'control_plane_url = "http://127.0.0.1:8080"' | sudo tee -a /etc/thorium/agent.toml >/dev/null
  sudo sed -i 's|^prover_endpoint = .*|prover_endpoint = "${prover_endpoint}"|' /etc/thorium/agent.toml
  grep -q '^prover_endpoint' /etc/thorium/agent.toml || echo 'prover_endpoint = "${prover_endpoint}"' | sudo tee -a /etc/thorium/agent.toml >/dev/null
  sudo sed -i 's|^global_registry_id = .*|global_registry_id = "${SUI_REG}"|' /etc/thorium/agent.toml
  grep -q '^global_registry_id' /etc/thorium/agent.toml || echo 'global_registry_id = "${SUI_REG}"' | sudo tee -a /etc/thorium/agent.toml >/dev/null
  sudo sed -i 's|^ebpf_elf_path = .*|ebpf_elf_path = "/opt/thorium/bin/thorium-ebpf"|' /etc/thorium/agent.toml
fi

if [[ -f /etc/thorium/prover.toml ]]; then
  sudo sed -i 's|^mode = .*|mode = "${prover_mode}"|' /etc/thorium/prover.toml
  sudo sed -i 's|^package_id = .*|package_id = "${SUI_PKG}"|' /etc/thorium/prover.toml
  sudo sed -i 's|^global_registry_id = .*|global_registry_id = "${SUI_REG}"|' /etc/thorium/prover.toml
  sudo sed -i 's|^verifier_config_id = .*|verifier_config_id = "${SUI_VERIFIER}"|' /etc/thorium/prover.toml
fi

if [[ "${prover_mode}" == "remote" ]]; then
  sudo ufw allow 8443/tcp 2>/dev/null || true
  sudo firewall-cmd --add-port=8443/tcp 2>/dev/null || true
fi

sudo systemctl start thorium-prover 2>/dev/null || true
sudo systemctl start thorium-agent
REMOTE
}

echo "[4/5] Booting Linux VMs & configuring cross-VM remote ZK proving..."
UBUNTU_IP="$(wait_for_vm_ssh "thorium-test-ubuntu24" || true)"
ALMA_ENDPOINT="unix:///run/thorium/prover.sock"
if [[ -n "$UBUNTU_IP" ]]; then
  deploy_and_start_vm "thorium-test-ubuntu24" "$UBUNTU_IP" "remote" "unix:///run/thorium/prover.sock"
  ALMA_ENDPOINT="tcp://${UBUNTU_IP}:8443"
fi

ALMA_IP="$(wait_for_vm_ssh "thorium-test-alma10" || true)"
if [[ -n "$ALMA_IP" ]]; then
  deploy_and_start_vm "thorium-test-alma10" "$ALMA_IP" "colocated" "$ALMA_ENDPOINT"
fi

echo "[5/5] Verifying control plane health..."
curl -s http://127.0.0.1:8080/api/v1/health || true
echo ""
echo "============================================================"
echo " Thorium Live Demo Ready!"
echo "  Web UI        : http://localhost:5173"
echo "  Control Plane : http://127.0.0.1:8080/api/v1/health"
echo "  Ubuntu Prover : ${UBUNTU_IP:-unavailable}:8443 (remote ZK prover)"
echo "  Alma Agent    : ${ALMA_IP:-unavailable} -> ${ALMA_ENDPOINT}"
echo "  Next step     : ./demo/trigger_attack.sh"
echo "============================================================"
