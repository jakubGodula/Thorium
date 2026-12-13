#!/usr/bin/env bash
set -euo pipefail

# Cleanly stops the Thorium live demo (control plane, Web UI, SSH tunnels, and KVM VMs).

LIBVIRT_URI="qemu:///system"

echo "[1/3] Stopping thorium-control and Web UI..."
pkill -f "thorium-control --listen 127.0.0.1:8080" 2>/dev/null || true
pkill -f "vite.*5173" 2>/dev/null || true

echo "[2/3] Closing SSH reverse tunnels..."
pkill -f "ssh.*-R 8080:127.0.0.1:8080" 2>/dev/null || true

echo "[3/3] Stopping test VMs..."
for vm in thorium-test-alma10 thorium-test-ubuntu24; do
  state="$(virsh -c "$LIBVIRT_URI" domstate "$vm" 2>/dev/null || echo "missing")"
  if [[ "$state" == "running" ]]; then
    echo "  -> Shutting down $vm..."
    virsh -c "$LIBVIRT_URI" shutdown "$vm" >/dev/null || true
    for _ in {1..15}; do
      state="$(virsh -c "$LIBVIRT_URI" domstate "$vm" 2>/dev/null || echo "missing")"
      if [[ "$state" != "running" ]]; then
        break
      fi
      sleep 1
    done
    if [[ "$state" == "running" ]]; then
      echo "  -> Force-stopping (destroy) $vm..."
      virsh -c "$LIBVIRT_URI" destroy "$vm" >/dev/null || true
    fi
    echo "  -> $vm is now $(virsh -c "$LIBVIRT_URI" domstate "$vm" 2>/dev/null || echo "stopped")"
  fi
done

echo "Thorium live demo stopped."

