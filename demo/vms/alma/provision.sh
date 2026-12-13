#!/usr/bin/env bash
set -euo pipefail

# Provisioning & kernel-readiness script for AlmaLinux 9 / 10 demo VMs.
# Run inside the AlmaLinux VM as root (or via sudo).

echo "=== Thorium AlmaLinux VM Provisioning ==="

KVER_MAJOR=$(uname -r | cut -d. -f1)
KVER_MINOR=$(uname -r | cut -d. -f2)

if (( KVER_MAJOR < 5 || (KVER_MAJOR == 5 && KVER_MINOR < 18) )); then
  echo "[!] Kernel $(uname -r) is < 5.18 (AlmaLinux 9 ships 5.14 by default)."
  echo "    Installing ELRepo kernel-ml (>= 6.x) for bpf_ima_file_hash & BPF LSM..."
  dnf install -y elrepo-release
  dnf --enablerepo=elrepo-kernel install -y kernel-ml
  grubby --set-default "$(ls -1 /boot/vmlinuz-* | grep -E 'elrepo' | sort -V | tail -n1)"
  NEEDS_REBOOT=1
else
  echo "[ok] Kernel $(uname -r) meets >= 5.18 requirement."
  NEEDS_REBOOT=0
fi

dnf install -y bpftool openssl jq curl grubby

mkdir -p /etc/thorium /run/thorium /opt/thorium/bin

if [[ ! -f /etc/thorium/ws-cert.pem ]]; then
  openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 \
    -keyout /etc/thorium/ws-key.pem -out /etc/thorium/ws-cert.pem \
    -days 30 -nodes -subj "/CN=thorium-alma-demo"
  chmod 600 /etc/thorium/ws-key.pem
fi

if ! grep -qw bpf /sys/kernel/security/lsm 2>/dev/null; then
  echo "[!] Enabling BPF LSM and IMA TCB policy in GRUB..."
  grubby --update-kernel=ALL --args="lsm=lockdown,yama,integrity,selinux,bpf ima_policy=tcb"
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

