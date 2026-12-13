#!/usr/bin/env bash
set -euo pipefail

# Registers and provisions Thorium demo VMs in Virtual Machine Manager (qemu:///system)
# Naming convention: thorium-test-[os_name]
#
# Usage:
#   ./demo/vms/register_virt_manager.sh           # provisions alma10 and ubuntu24
#   ./demo/vms/register_virt_manager.sh alma10    # provisions only thorium-test-alma10
#   ./demo/vms/register_virt_manager.sh ubuntu24  # provisions only thorium-test-ubuntu24

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CACHE_DIR="${HOME}/.cache/thorium-vms"
mkdir -p "$CACHE_DIR"

LIBVIRT_URI="qemu:///system"
SSH_KEY="$CACHE_DIR/demo_id_ed25519"

if [[ ! -f "$SSH_KEY" ]]; then
  ssh-keygen -t ed25519 -N "" -f "$SSH_KEY" -q
fi
PUB_KEY="$(cat "${SSH_KEY}.pub")"

AGENT_BIN="$ROOT_DIR/target/debug/thorium-agent"
PROVER_BIN="$ROOT_DIR/target/debug/thorium-prover"
EBPF_ELF="$ROOT_DIR/thorium-ebpf/target/bpfel-unknown-none/release/thorium-ebpf"

for bin in "$AGENT_BIN" "$PROVER_BIN" "$EBPF_ELF"; do
  if [[ ! -f "$bin" ]]; then
    echo "ERROR: Missing build artifact: $bin" >&2
    exit 1
  fi
done

upload_volume() {
  local local_file="$1"
  local vol_name="$2"
  local size_bytes
  size_bytes="$(stat -c%s "$local_file")"

  if virsh -c "$LIBVIRT_URI" vol-info --pool default "$vol_name" >/dev/null 2>&1; then
    virsh -c "$LIBVIRT_URI" vol-delete --pool default "$vol_name" >/dev/null
  fi

  local format="raw"
  if [[ "$vol_name" == *.qcow2 ]]; then
    format="qcow2"
  fi

  virsh -c "$LIBVIRT_URI" vol-create-as default "$vol_name" "$size_bytes" --format "$format" --allocation "$size_bytes" >/dev/null
  virsh -c "$LIBVIRT_URI" vol-upload --pool default "$vol_name" "$local_file"
}

provision_vm() {
  local os_name="$1"
  local vm_name="thorium-test-${os_name}"
  local img_url=""
  local base_img=""
  local lsm_args=""

  case "$os_name" in
    alma10)
      img_url="https://repo.almalinux.org/almalinux/10/cloud/x86_64/images/AlmaLinux-10-GenericCloud-latest.x86_64.qcow2"
      base_img="$CACHE_DIR/AlmaLinux-10-GenericCloud-latest.x86_64.qcow2"
      lsm_args="lsm=lockdown,yama,integrity,selinux,bpf ima_policy=tcb"
      ;;
    ubuntu24)
      img_url="https://cloud-images.ubuntu.com/noble/current/noble-server-cloudimg-amd64.img"
      base_img="$CACHE_DIR/noble-server-cloudimg-amd64.img"
      lsm_args="lsm=landlock,lockdown,yama,integrity,apparmor,bpf ima_policy=tcb"
      ;;
    arch)
      img_url="https://geo.mirror.pkgbuild.com/images/latest/Arch-Linux-x86_64-cloudimg.qcow2"
      base_img="$CACHE_DIR/Arch-Linux-x86_64-cloudimg.qcow2"
      lsm_args="lsm=landlock,lockdown,yama,integrity,bpf ima_policy=tcb"
      ;;
    *)
      echo "ERROR: Unsupported os_name '$os_name' (expected alma10, ubuntu24, or arch)" >&2
      return 1
      ;;
  esac

  echo "============================================================"
  echo " Provisioning VM: $vm_name"
  echo "============================================================"

  if [[ ! -f "$base_img" ]]; then
    echo "[1/6] Downloading base cloud image for $os_name..."
    curl -L --fail -o "$base_img" "$img_url"
  else
    echo "[1/6] Using cached base image: $base_img"
  fi

  # Remove any previous domain with the same name
  if virsh -c "$LIBVIRT_URI" dominfo "$vm_name" >/dev/null 2>&1; then
    echo "      Removing existing libvirt domain $vm_name..."
    virsh -c "$LIBVIRT_URI" destroy "$vm_name" >/dev/null 2>&1 || true
    virsh -c "$LIBVIRT_URI" undefine "$vm_name" --remove-all-storage >/dev/null 2>&1 || \
      virsh -c "$LIBVIRT_URI" undefine "$vm_name" >/dev/null 2>&1 || true
  fi

  echo "[2/6] Preparing standalone 12G QCOW2 disk and cloud-init seed ISO..."
  local work_disk="$CACHE_DIR/${vm_name}.qcow2"
  local seed_iso="$CACHE_DIR/${vm_name}-seed.iso"
  local user_data="$CACHE_DIR/${vm_name}-user-data.yaml"
  local meta_data="$CACHE_DIR/${vm_name}-meta-data.yaml"

  rm -f "$work_disk" "$seed_iso"
  qemu-img convert -f qcow2 -O qcow2 "$base_img" "$work_disk"
  qemu-img resize "$work_disk" 12G >/dev/null

  cat > "$meta_data" <<EOF
instance-id: ${vm_name}
local-hostname: ${vm_name}
EOF

  cat > "$user_data" <<EOF
#cloud-config
hostname: ${vm_name}
manage_etc_hosts: true
users:
  - name: thorium
    sudo: ALL=(ALL) NOPASSWD:ALL
    groups: wheel,sudo
    shell: /bin/bash
    lock_passwd: false
    plain_text_passwd: thorium
    ssh_authorized_keys:
      - ${PUB_KEY}
ssh_pwauth: true
chpasswd:
  expire: false
runcmd:
  - mkdir -p /etc/thorium /run/thorium /opt/thorium/bin
EOF

  cloud-localds "$seed_iso" "$user_data" "$meta_data"

  echo "[3/6] Uploading disk and seed ISO to libvirt 'default' pool..."
  upload_volume "$work_disk" "${vm_name}.qcow2"
  upload_volume "$seed_iso" "${vm_name}-seed.iso"
  rm -f "$work_disk" "$seed_iso"

  echo "[4/6] Registering $vm_name in Virtual Machine Manager ($LIBVIRT_URI)..."
  virt-install \
    --connect "$LIBVIRT_URI" \
    --name "$vm_name" \
    --memory 2048 \
    --vcpus 2 \
    --osinfo detect=on,require=off \
    --disk "vol=default/${vm_name}.qcow2,bus=virtio" \
    --disk "vol=default/${vm_name}-seed.iso,device=cdrom" \
    --network "network=default,model=virtio" \
    --graphics spice \
    --video virtio \
    --channel spicevmc \
    --import \
    --noautoconsole >/dev/null

  echo -n "[5/6] Waiting for DHCP IP & SSH on $vm_name"
  local vm_ip=""
  for _ in {1..60}; do
    vm_ip="$(virsh -c "$LIBVIRT_URI" domifaddr "$vm_name" 2>/dev/null | awk '/ipv4/ {print $4}' | cut -d/ -f1 | head -n1 || true)"
    if [[ -n "$vm_ip" ]]; then
      if ssh -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=2 "thorium@${vm_ip}" "true" 2>/dev/null; then
        echo " ready ($vm_ip)!"
        break
      fi
    fi
    echo -n "."
    sleep 2
  done

  if [[ -z "$vm_ip" ]] || ! ssh -i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=3 "thorium@${vm_ip}" "true" 2>/dev/null; then
    echo ""
    echo "ERROR: Could not reach $vm_name via SSH (ip='$vm_ip')." >&2
    return 1
  fi

  local ssh_opts=(-i "$SSH_KEY" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5)

  echo "[6/6] Installing Thorium binaries, eBPF LSM kernel args, and systemd services..."
  scp "${ssh_opts[@]}" "$AGENT_BIN" "$PROVER_BIN" "$EBPF_ELF" "thorium@${vm_ip}:/tmp/" >/dev/null

  ssh "${ssh_opts[@]}" "thorium@${vm_ip}" bash -s -- "$os_name" "$lsm_args" "$vm_name" <<'REMOTE'
set -euo pipefail
OS_NAME="$1"
LSM_ARGS="$2"
VM_NAME="$3"

sudo mkdir -p /opt/thorium/bin /etc/thorium /run/thorium
sudo mv /tmp/thorium-* /opt/thorium/bin/
sudo chmod +x /opt/thorium/bin/thorium-*

if [[ "$OS_NAME" == "alma10" ]]; then
  sudo grubby --update-kernel=ALL --args="$LSM_ARGS" || true
  if command -v firewall-cmd >/dev/null 2>&1; then
    sudo firewall-cmd --permanent --add-port=9443/tcp >/dev/null 2>&1 || true
    sudo firewall-cmd --permanent --add-port=8443/tcp >/dev/null 2>&1 || true
    sudo firewall-cmd --reload >/dev/null 2>&1 || true
  fi
elif [[ "$OS_NAME" == "ubuntu24" ]]; then
  if ! grep -q "ima_policy=tcb" /etc/default/grub; then
    sudo sed -i "s/^GRUB_CMDLINE_LINUX_DEFAULT=\"\(.*\)\"/GRUB_CMDLINE_LINUX_DEFAULT=\"\1 ${LSM_ARGS}\"/" /etc/default/grub
    sudo update-grub >/dev/null 2>&1 || true
  fi
  if command -v ufw >/dev/null 2>&1; then
    sudo ufw allow 9443/tcp >/dev/null 2>&1 || true
    sudo ufw allow 8443/tcp >/dev/null 2>&1 || true
  fi
elif [[ "$OS_NAME" == "arch" ]]; then
  if [[ -f /etc/default/grub ]] && ! grep -q "ima_policy=tcb" /etc/default/grub; then
    sudo sed -i "s/^GRUB_CMDLINE_LINUX_DEFAULT=\"\(.*\)\"/GRUB_CMDLINE_LINUX_DEFAULT=\"\1 ${LSM_ARGS}\"/" /etc/default/grub
    sudo grub-mkconfig -o /boot/grub/grub.cfg >/dev/null 2>&1 || true
  fi
fi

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
allowed_egress_ips = ["127.0.0.1", "192.168.122.1"]
control_plane_url = "http://192.168.122.1:8080"
EOF

sudo tee /etc/systemd/system/thorium-prover.service >/dev/null <<EOF
[Unit]
Description=Thorium zkVM Prover Service
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/opt/thorium/bin/thorium-prover --config /etc/thorium/prover.toml serve
Restart=always
RestartSec=2
RuntimeDirectory=thorium

[Install]
WantedBy=multi-user.target
EOF

sudo tee /etc/systemd/system/thorium-agent.service >/dev/null <<EOF
[Unit]
Description=Thorium XDR Endpoint Agent
After=thorium-prover.service
Requires=thorium-prover.service

[Service]
Type=simple
ExecStart=/opt/thorium/bin/thorium-agent --config /etc/thorium/agent.toml
Restart=always
RestartSec=3

[Install]
WantedBy=multi-user.target
EOF

sudo tee /etc/motd >/dev/null <<EOF
============================================================
 Thorium XDR Demo Endpoint: ${VM_NAME}
 Console Login : thorium / thorium
 Agent WS URL  : wss://$(hostname -I | awk '{print $1}'):9443
 Prover Status : systemctl status thorium-prover
 Agent Logs    : journalctl -u thorium-agent -f
============================================================
EOF

sudo systemctl daemon-reload
sudo systemctl enable thorium-prover thorium-agent
sudo systemctl reboot
REMOTE

  echo -n "      Waiting for $vm_name to reboot with eBPF LSM active"
  sleep 6
  for _ in {1..45}; do
    if ssh "${ssh_opts[@]}" "thorium@${vm_ip}" "true" 2>/dev/null; then
      echo " online!"
      break
    fi
    echo -n "."
    sleep 2
  done

  ssh "${ssh_opts[@]}" "thorium@${vm_ip}" bash -s <<'VERIFY'
echo "  Hostname : $(hostname)"
echo "  IP Addr  : $(hostname -I | awk '{print $1}')"
echo "  Kernel   : $(uname -r)"
echo "  LSMs     : $(cat /sys/kernel/security/lsm)"
echo "  Prover   : $(systemctl is-active thorium-prover)"
echo "  Agent    : $(systemctl is-active thorium-agent)"
VERIFY
}

TARGETS=("$@")
if [[ ${#TARGETS[@]} -eq 0 ]]; then
  TARGETS=("alma10" "ubuntu24")
fi

for target in "${TARGETS[@]}"; do
  provision_vm "$target"
done

echo ""
echo "Done! Registered VMs in Virtual Machine Manager ($LIBVIRT_URI):"
virsh -c "$LIBVIRT_URI" list --all | grep -E "Name|---|thorium-test-"

