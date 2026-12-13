#!/usr/bin/env bash
set -euo pipefail

# Provisioning & kernel-readiness script for Ubuntu 22.04 / 24.04 LTS demo VMs.
# Run inside the Ubuntu VM as root (or via sudo).

echo "=== Thorium Ubuntu VM Provisioning ==="

KVER_MAJOR=$(uname -r | cut -d. -f1)
KVER_MINOR=$(uname -r | cut -d. -f2)

apt-get update -y
apt-get install -y openssl jq curl bpftool || apt-get install -y openssl jq curl linux-tools-common linux-tools-generic

NEEDS_REBOOT=0

if (( KVER_MAJOR < 5 || (KVER_MAJOR == 5 && KVER_MINOR < 18) )); then
  echo "[!] Kernel $(uname -r) is < 5.18 (Ubuntu 22.04 GA ships 5.15)."
  echo "    Installing HWE kernel (>= 6.5/6.8) for bpf_ima_file_hash..."
  apt-get install -y --install-recommends linux-generic-hwe-22.04
  NEEDS_REBOOT=1
else
  echo "[ok] Kernel $(uname -r) meets >= 5.18 requirement."
fi

mkdir -p /etc/thorium /run/thorium /opt/thorium/bin

if [[ ! -f /etc/thorium/ws-cert.pem ]]; then
  openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 \
    -keyout /etc/thorium/ws-key.pem -out /etc/thorium/ws-cert.pem \
    -days 30 -nodes -subj "/CN=thorium-ubuntu-demo"
  chmod 600 /etc/thorium/ws-key.pem
fi

if ! grep -qw bpf /sys/kernel/security/lsm 2>/dev/null || [[ ! -f /sys/kernel/security/ima/policy ]]; then
  echo "[!] Enabling BPF LSM and IMA TCB policy in GRUB..."
  if ! grep -q "ima_policy=tcb" /etc/default/grub; then
    sed -i 's/GRUB_CMDLINE_LINUX_DEFAULT="\([^"]*\)"/GRUB_CMDLINE_LINUX_DEFAULT="\1 lsm=landlock,lockdown,yama,integrity,apparmor,bpf ima_policy=tcb"/' /etc/default/grub
    update-grub
  fi
  NEEDS_REBOOT=1
fi

cat > /etc/systemd/system/thorium-prover.service <<'EOF'
[Unit]
Description=Thorium zk Proof Generator
After=network-online.target

[Service]
ExecStart=/opt/thorium/bin/thorium-prover --mode colocated serve
Restart=on-failure
RuntimeDirectory=thorium

[Install]
WantedBy=multi-user.target
EOF

cat > /etc/systemd/system/thorium-agent.service <<'EOF'
[Unit]
Description=Thorium eBPF XDR Agent
After=network-online.target thorium-prover.service

[Service]
ExecStart=/opt/thorium/bin/thorium-agent
Restart=on-failure

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable thorium-prover thorium-agent

if [[ "$NEEDS_REBOOT" -eq 1 ]]; then
  echo "[*] Kernel/GRUB updated. Reboot the VM, then verify with:"
  echo "    uname -r && cat /sys/kernel/security/lsm | grep -w bpf && ls -l /sys/kernel/security/ima/policy"
else
  systemctl restart thorium-prover thorium-agent
  echo "[ok] Thorium services started."
fi

