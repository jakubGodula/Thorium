# Multi-OS Virtual Machine Testing Plan

This plan covers adding VMs for all OS families that are not yet tested in Virtual Machine Manager (`qemu:///system`), following the `thorium-test-[os_name]` naming convention.

---

## 1. Current Coverage vs. Target Matrix

| OS Family | Target VM Name | Hypervisor / Runner | Enforcement & Telemetry Tested | Status |
| :--- | :--- | :--- | :--- | :--- |
| **Linux (RHEL)** | `thorium-test-alma10` | Linux KVM (`virt-manager`) | eBPF LSM + IMA, `rpm`, `ss` | **Implemented** |
| **Linux (Debian)** | `thorium-test-ubuntu24` | Linux KVM (`virt-manager`) | eBPF LSM + IMA, `dpkg`, `ss` | **Implemented** |
| **Linux (Arch)** | `thorium-test-arch` | Linux KVM (`virt-manager`) | eBPF LSM + IMA, `pacman`, `ss` | **Planned (Stage 1)** |
| **BSD (FreeBSD)** | `thorium-test-freebsd14` | Linux KVM (`virt-manager`) | `BsdEngine` (`pfctl`), `pkg`, `lsof`, `sysctl` | **Planned (Stage 1)** |
| **BSD (OpenBSD)** | `thorium-test-openbsd76` | Linux KVM (`virt-manager`) | `BsdEngine` (`pfctl`), `rcctl`, `netstat` | **Planned (Stage 2)** |
| **Windows** | `thorium-test-win2022` / `win11` | Linux KVM + OVMF + `swtpm` (`virt-manager`) | `WindowsEngine` (WDAC + WFP), `Get-Package`, `netstat -ano` | **Planned (Stage 2)** |
| **illumos / Solaris** | `thorium-test-omnios` | Linux KVM (`virt-manager`) | `StubEngine` (`Unix / Generic`), `ps`, `df` | **Planned (Stage 3)** |
| **macOS** | `thorium-test-macos` | GitHub Actions `macos-15` / Apple-hardware Tart | `MacOsEngine` (`ThoriumESF` + `pfctl`), `brew`, `lsof` | **CI / Apple Hardware** |

> **macOS Virtualization Note:** Apple's SLA restricts macOS virtualization to Apple-branded hardware. Therefore, macOS is tested via GitHub Actions `macos-*` runners (`.github/workflows/ci.yml`) or **Tart / UTM** on a Mac rather than Linux KVM `virt-manager`.

---

## 2. Per-OS VM Provisioning Blueprint

### Stage 1: FreeBSD 14.2 (`thorium-test-freebsd14`)
1. **Base Image**: Download `FreeBSD-14.2-RELEASE-amd64-BASIC-CLOUDINIT-ufs.qcow2.xz` from `download.freebsd.org` into `~/.cache/thorium-vms/`.
2. **Cloud-Init (`nuageinit`)**: Configure `thorium` user (SSH key + password `thorium`), enable `pf_enable="YES"` and `sshd_enable="YES"` in `/etc/rc.conf`.
3. **Register in `virt-manager`**: `virt-install --connect qemu:///system --name thorium-test-freebsd14 --memory 2048 --vcpus 2 --network network=default,model=virtio --graphics spice --import`.
4. **Build & Service**: Either cross-compile `thorium-agent` (`x86_64-unknown-freebsd`) or build inside the VM (`pkg install -y rust lsof`), install `/usr/local/etc/rc.d/thorium_agent`, and point `control_plane_url` to the host `virbr0` gateway (`http://192.168.122.1:8080`).

### Stage 2: Windows Server 2022 / Windows 11 (`thorium-test-win2022`)
1. **Prerequisites on Host**: Install `edk2-ovmf`, `swtpm`, and `virtio-win.iso` (storage/network drivers for QEMU/KVM).
2. **Unattended Install (`autounattend.xml`)**:
   - Create `thorium` admin user, install `virtio-win` drivers, enable **OpenSSH Server**, open firewall port `9443/tcp`, and enable `Set-ExecutionPolicy RemoteSigned`.
3. **Register in `virt-manager`**: `virt-install --connect qemu:///system --name thorium-test-win2022 --memory 4096 --vcpus 2 --boot uefi --tpm backend.type=emulator,backend.version=2.0,model=tpm-tis --disk ...,bus=virtio --graphics spice`.
4. **Cross-Compile & Deploy**:
   - On Linux host: `rustup target add x86_64-pc-windows-gnu` + `mingw-w64` -> `cargo build --release --target x86_64-pc-windows-gnu -p thorium-agent -p thorium-prover`.
   - `scp` `thorium-agent.exe` to `C:\ProgramData\Thorium\bin\` and register as a Windows Service (`sc.exe create ThoriumAgent`).

### Stage 3: OpenBSD 7.6 & OmniOS illumos (`thorium-test-openbsd76`, `thorium-test-omnios`)
1. **OpenBSD 7.6**: Boot `install76.iso` with an HTTP-served `install.conf` (OpenBSD `autoinstall`), enable `pf`, compile/deploy `thorium-agent` (`rcctl enable thorium_agent`).
2. **OmniOS illumos**: Import OmniOS cloud QCOW2 into `default` pool, register SMF service for `thorium-agent` pointing to `http://192.168.122.1:8080`, validating the `Unix / Generic` inventory & diagnostic paths.

---

## 3. Unified External Validation Across VMs

1. Extend `demo/vms/register_virt_manager.sh` to accept `freebsd14`, `openbsd76`, `win2022`, and `omnios` targets alongside `alma10` and `ubuntu24`.
2. Extend `tests/e2e/validate_thorium.py` with `--remote-host <hostname>` so the host starts `thorium-control` on `192.168.122.1:8080` and automatically verifies:
   - Remote VM registers in `/api/v1/inventory/endpoints` with the expected OS `engine` (`BSD pfctl + MAC`, `Windows WDAC + WFP`, etc.)
   - Remote `packages`, `listening_ports`, and `posture_checks` populate `/api/v1/inventory/software` and `/api/v1/compliance`
   - All `LiveResponseCommand` actions (`RunDiagnostic`, `QuarantineFile`, `KillProcess`, `IsolateHost`) succeed on the target VM.
