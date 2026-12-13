#!/usr/bin/env bash
set -euo pipefail

# Launches an AlmaLinux 10 KVM/QEMU VM, provisions Thorium (eBPF + Prover + Agent),
# and runs a live end-to-end verification inside the VM.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
CACHE_DIR="${HOME}/.cache/thorium-vms"
mkdir -p "$CACHE_DIR"

IMG_URL="https://repo.almalinux.org/almalinux/10/cloud/x86_64/images/AlmaLinux-10-GenericCloud-latest.x86_64.qcow2"
BASE_IMG="$CACHE_DIR/AlmaLinux-10-GenericCloud-latest.x86_64.qcow2"
OVERLAY_IMG="$CACHE_DIR/alma10-demo.qcow2"
SEED_ISO="$CACHE_DIR/alma10-seed.iso"
SSH_KEY="$CACHE_DIR/demo_id_ed25519"
QEMU_PID=""

cleanup() {
  if [[ -n "$QEMU_PID" ]]; then
    echo "[*] Shutting down AlmaLinux VM (PID $QEMU_PID)..."
    kill "$QEMU_PID" 2>/dev/null || true
    wait "$QEMU_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

if [[ ! -f "$SSH_KEY" ]]; then
  ssh-keygen -t ed25519 -N "" -f "$SSH_KEY" -q
fi
PUB_KEY="$(cat "${SSH_KEY}.pub")"

if [[ ! -f "$BASE_IMG" ]]; then
  echo "[1/5] Downloading AlmaLinux 10 GenericCloud image..."
  curl -L --fail -o "$BASE_IMG" "$IMG_URL"
fi

echo "[2/5] Creating QCOW2 overlay and cloud-init seed ISO..."
rm -f "$OVERLAY_IMG" "$SEED_ISO"
qemu-img create -f qcow2 -F qcow2 -b "$BASE_IMG" "$OVERLAY_IMG" 12G >/dev/null

USER_DATA="$CACHE_DIR/user-data.yaml"
cat > "$USER_DATA" <<EOF
#cloud-config
hostname: thorium-alma-demo
users:
  - name: thorium
    sudo: ALL=(ALL) NOPASSWD:ALL
    shell: /bin/bash
    ssh_authorized_keys:
      - $PUB_KEY
runcmd:
  - mkdir -p /etc/thorium /run/thorium /opt/thorium/bin
  - grubby --update-kernel=ALL --args="lsm=lockdown,yama,integrity,selinux,bpf ima_policy=tcb" || true
EOF

cloud-localds "$SEED_ISO" "$USER_DATA"

echo "[3/5] Booting AlmaLinux 10 VM with KVM (SSH forwarded on 127.0.0.1:2222)..."
qemu-system-x86_64 \
  -enable-kvm \
  -cpu host \
  -m 2048 \
  -smp 2 \
  -drive "file=$OVERLAY_IMG,if=virtio,format=qcow2" \
  -drive "file=$SEED_ISO,if=virtio,format=raw,readonly=on" \
  -netdev "user,id=net0,hostfwd=tcp::12222-:22,hostfwd=tcp::19443-:9443,hostfwd=tcp::18443-:8443" \
  -device virtio-net-pci,netdev=net0 \
  -display none \
  -serial "file:$CACHE_DIR/alma-console.log" \
  -daemonize \
  -pidfile "$CACHE_DIR/qemu.pid"

QEMU_PID="$(cat "$CACHE_DIR/qemu.pid")"

SSH_OPTS=(-i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=3 -p 12222)
echo -n "Waiting for SSH"
for _ in {1..60}; do
  if ssh "${SSH_OPTS[@]}" thorium@127.0.0.1 "true" 2>/dev/null; then
    echo " ready!"
    break
  fi
  echo -n "."
  sleep 2
done

if ! ssh "${SSH_OPTS[@]}" thorium@127.0.0.1 "true" 2>/dev/null; then
  echo "ERROR: SSH did not become ready. Console log tail:" >&2
  tail -n 30 "$CACHE_DIR/alma-console.log" >&2 || true
  exit 1
fi

echo "[4/5] Copying Thorium binaries & eBPF ELF into AlmaLinux VM..."
scp -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -P 12222 \
  "$ROOT_DIR/target/debug/thorium-agent" \
  "$ROOT_DIR/target/debug/thorium-prover" \
  "$ROOT_DIR/thorium-ebpf/target/bpfel-unknown-none/release/thorium-ebpf" \
  thorium@127.0.0.1:/tmp/

ssh "${SSH_OPTS[@]}" thorium@127.0.0.1 "sudo mkdir -p /opt/thorium/bin /etc/thorium /run/thorium && sudo mv /tmp/thorium-* /opt/thorium/bin/ && sudo chmod +x /opt/thorium/bin/thorium-*"

echo "[5/5] Running Thorium Prover + Agent inside AlmaLinux 10 VM..."
ssh "${SSH_OPTS[@]}" thorium@127.0.0.1 bash -s <<'REMOTE'
set -euo pipefail
echo "--- AlmaLinux Kernel & OS ---"
cat /etc/os-release | grep -E "^(NAME|VERSION)="
uname -r
ls -l /sys/kernel/btf/vmlinux
cat /sys/kernel/security/lsm

sudo tee /etc/thorium/prover.toml >/dev/null <<EOF
mode = "colocated"
backend = "mock"
socket_path = "/run/thorium/prover.sock"
listen_addr = "0.0.0.0:8443"
sui_rpc_url = "https://fullnode.devnet.sui.io:443"
package_id = "0x7c5bc185d5378176973581e776d2f52229d9c1a3f8d724dedf17fb7511e6deca"
global_registry_id = "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2"
verifier_config_id = "0x328a07e8517e75865dfafdb7f980ee1489bd178c50b1ed234460ec91247daac2"
elf_path = "/opt/thorium/bin/thorium-ebpf"
EOF

sudo tee /etc/thorium/agent.toml >/dev/null <<EOF
key_path = "/etc/thorium/agent.key"
sui_rpc_url = "https://fullnode.devnet.sui.io:443"
global_registry_id = "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2"
prover_endpoint = "unix:///run/thorium/prover.sock"
ebpf_elf_path = "/opt/thorium/bin/thorium-ebpf"
ws_listen_addr = "0.0.0.0:9443"
tls_cert_path = "/etc/thorium/ws-cert.pem"
tls_key_path = "/etc/thorium/ws-key.pem"
network_isolation = false
allowed_egress_ips = ["127.0.0.1"]
EOF

sudo /opt/thorium/bin/thorium-prover --config /etc/thorium/prover.toml serve &
P_PID=$!
trap "sudo kill $P_PID 2>/dev/null || true" EXIT
sleep 1

sudo /opt/thorium/bin/thorium-agent --config /etc/thorium/agent.toml --once
REMOTE

