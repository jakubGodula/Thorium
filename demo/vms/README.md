# Local VM Demo Setup (NixOS, AlmaLinux & Ubuntu)

Run `thorium-agent` and `thorium-prover` inside local VMs while connecting to **Sui `devnet`** (blockchain) and streaming live telemetry (`wss://`) to the SvelteKit Web UI on your host.

---

## Option 1: NixOS VM (Recommended for Fastest Reproducible Boot)

[configuration.nix](nixos/configuration.nix) pins Linux 6.6 LTS with `CONFIG_BPF_LSM=y`, `CONFIG_IMA=y`, `ima_policy=tcb`, `bpffs`, TLS 1.3 cert generation, and systemd units for both `thorium-prover` and `thorium-agent`.

```bash
# Build & launch a local QEMU VM from your host (requires Nix)
nixos-rebuild build-vm -I nixos-config=./demo/vms/nixos/configuration.nix
QEMU_NET_OPTS="hostfwd=tcp::9443-:9443,hostfwd=tcp::8443-:8443,hostfwd=tcp::2222-:22" \
  ./result/bin/run-thorium-demo-vm
```

Copy the compiled binaries into `/opt/thorium/bin/` inside the VM:
```bash
scp -P 2222 target/debug/thorium-agent target/debug/thorium-prover thorium@localhost:/tmp/
ssh -p 2222 thorium@localhost "sudo mv /tmp/thorium-* /opt/thorium/bin/ && sudo systemctl restart thorium-prover thorium-agent"
```

---

## Option 2: AlmaLinux VM (AlmaLinux 10 or AlmaLinux 9 + ELRepo `kernel-ml`)

* **AlmaLinux 10** ships with Linux 6.12+ (meets the `>= 5.18` `bpf_ima_file_hash` requirement out of the box).
* **AlmaLinux 9** ships with Linux 5.14, so [provision.sh](alma/provision.sh) automatically installs ELRepo `kernel-ml` and updates GRUB with `lsm=...,bpf ima_policy=tcb`.

1. Boot an AlmaLinux KVM/QEMU VM with [cloud-init.yaml](alma/cloud-init.yaml) (or SSH in and run `sudo ./provision.sh`).
2. Reboot if prompted so the new kernel / `lsm=...,bpf` / `ima_policy=tcb` flags take effect.
3. Copy `thorium-agent`, `thorium-prover`, and `thorium-ebpf` ELF into `/opt/thorium/bin/`.

---

## Option 3: Ubuntu VM (24.04 LTS or 22.04 LTS + HWE)

* **Ubuntu 24.04 LTS** ships with Linux 6.8+ (meets `>= 5.18` out of the box).
* **Ubuntu 22.04 LTS** GA ships 5.15, so [ubuntu/provision.sh](ubuntu/provision.sh) installs `linux-generic-hwe-22.04` if needed and configures GRUB with `lsm=landlock,lockdown,yama,integrity,apparmor,bpf ima_policy=tcb`.

1. Boot an Ubuntu KVM/QEMU/Multipass VM with [ubuntu/cloud-init.yaml](ubuntu/cloud-init.yaml) (or SSH in and run `sudo ./demo/vms/ubuntu/provision.sh`).
2. Reboot if prompted, then copy `thorium-agent`, `thorium-prover`, and `thorium-ebpf` ELF into `/opt/thorium/bin/`.

---

## Connect the Host Web UI to the VM

1. On your host, run `bun run dev` and open the SvelteKit UI.
2. Go to **Settings** (`/settings`) and connect to `wss://127.0.0.1:9443` (or `wss://<vm-ip>:9443`).
3. Sui `devnet` transactions and registry reads happen directly from the browser and from the VM to `https://fullnode.devnet.sui.io:443`.

