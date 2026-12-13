#!/usr/bin/env python3
"""
Automated Multi-OS System Validation Suite for Thorium.

Supports all OS families with OS-specific assertions:
  - linux   (AlmaLinux 10 rpm, Ubuntu 24 dpkg, Arch pacman; eBPF LSM + IMA)
  - bsd     (FreeBSD/OpenBSD/NetBSD; pfctl, pkg)
  - windows (Windows Server/11; WDAC + WFP, Get-Package)
  - macos   (macOS; ESF + pfctl, brew)
  - illumos (OmniOS/illumos; Unix / Generic fallback)

Usage:
  # Test Linux libvirt VMs right now:
  python3 tests/e2e/validate_vm_systems.py --vm thorium-test-alma10:linux --vm thorium-test-ubuntu24:linux

  # Or validate any already-running remote host (e.g. macOS/Windows/BSD) pointing at control plane:
  python3 tests/e2e/validate_vm_systems.py --remote my-mac-host:macos --listen 0.0.0.0:18080
"""

import argparse
import json
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SSH_KEY = Path.home() / ".cache" / "thorium-vms" / "demo_id_ed25519"
LIBVIRT_URI = "qemu:///system"

OS_PROFILES = {
    "linux": {
        "os": "linux",
        "expected_engines": ("eBPF LSM + IMA", "Linux Userspace"),
        "expected_pkg_managers": ("rpm", "dpkg", "pacman"),
        "diag_action": "kernel_lsm",
    },
    "bsd": {
        "os": "freebsd",
        "expected_engines": ("BSD pfctl + MAC", "BSD Userspace"),
        "expected_pkg_managers": ("pkg",),
        "diag_action": "kernel_lsm",
    },
    "windows": {
        "os": "windows",
        "expected_engines": ("Windows WDAC + WFP", "Windows Userspace"),
        "expected_pkg_managers": ("windows",),
        "diag_action": "ps",
    },
    "macos": {
        "os": "macos",
        "expected_engines": ("macOS ESF + pfctl", "macOS Userspace"),
        "expected_pkg_managers": ("brew",),
        "diag_action": "ps",
    },
    "illumos": {
        "os": "illumos",
        "expected_engines": ("Unix / Generic",),
        "expected_pkg_managers": (),
        "diag_action": "ps",
    },
}


def http_req(url: str, method: str = "GET", body: object | None = None) -> tuple[int, str]:
    data = None
    headers = {}
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=5) as resp:
            return resp.status, resp.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", errors="replace")


def wait_for_http(url: str, timeout: float = 10.0) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            code, _ = http_req(url)
            if code < 500:
                return
        except Exception:
            pass
        time.sleep(0.2)
    raise RuntimeError(f"Timed out waiting for {url}")


def ssh_opts() -> list[str]:
    return [
        "-i", str(SSH_KEY),
        "-o", "StrictHostKeyChecking=no",
        "-o", "UserKnownHostsFile=/dev/null",
        "-o", "ConnectTimeout=3",
    ]


def ensure_vm_running_and_get_ip(vm_name: str) -> tuple[str, bool]:
    state_out = subprocess.check_output(
        ["virsh", "-c", LIBVIRT_URI, "domstate", vm_name], text=True
    ).strip()
    started_by_us = False
    if state_out != "running":
        print(f"  -> Starting libvirt VM {vm_name}...")
        subprocess.run(["virsh", "-c", LIBVIRT_URI, "start", vm_name], check=True)
        started_by_us = True

    deadline = time.time() + 90.0
    vm_ip = ""
    while time.time() < deadline:
        out = subprocess.check_output(
            ["virsh", "-c", LIBVIRT_URI, "domifaddr", vm_name], text=True
        )
        for line in out.splitlines():
            if "ipv4" in line:
                vm_ip = line.split()[3].split("/")[0]
                break
        if vm_ip:
            probe = subprocess.run(
                ["ssh", *ssh_opts(), f"thorium@{vm_ip}", "true"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            if probe.returncode == 0:
                return vm_ip, started_by_us
        time.sleep(2.0)

    raise RuntimeError(f"Timed out waiting for SSH on VM {vm_name} (ip={vm_ip})")


def validate_endpoint_in_control_plane(
    cp_url: str, hostname: str, profile_name: str
) -> None:
    profile = OS_PROFILES[profile_name]

    _, eps_raw = http_req(f"{cp_url}/api/v1/inventory/endpoints")
    eps = json.loads(eps_raw)
    ep = next((e for e in eps if e["hostname"] == hostname), None)
    assert ep is not None, f"Endpoint {hostname} not found in control plane: {[e['hostname'] for e in eps]}"

    assert ep["engine"] in profile["expected_engines"], (
        f"{hostname}: unexpected engine {ep['engine']} (expected one of {profile['expected_engines']})"
    )
    if profile["expected_pkg_managers"]:
        mgrs = {p["manager"] for p in ep.get("packages", [])}
        assert mgrs & set(profile["expected_pkg_managers"]), (
            f"{hostname}: expected package managers {profile['expected_pkg_managers']}, got {mgrs}"
        )
    assert len(ep.get("posture_checks", [])) >= 1, f"{hostname}: missing posture_checks"
    print(
        f"  -> Inventory verified: os={ep['os']}, distro='{ep['distro']}', "
        f"engine='{ep['engine']}', ebpf_active={ep['ebpf_active']}, "
        f"packages={len(ep['packages'])}, ports={len(ep['listening_ports'])}"
    )


def test_linux_vm(vm_name: str, profile_name: str, cp_url: str, cp_vm_url: str) -> None:
    print(f"\n=== Validating VM '{vm_name}' (profile={profile_name}) ===")
    vm_ip, started_by_us = ensure_vm_running_and_get_ip(vm_name)
    print(f"  -> VM {vm_name} reachable at {vm_ip}")

    try:
        agent_bin = ROOT / "target" / "debug" / "thorium-agent"
        ebpf_elf = ROOT / "thorium-ebpf" / "target" / "bpfel-unknown-none" / "release" / "thorium-ebpf"

        # Upload latest thorium-agent + eBPF ELF
        subprocess.run(
            ["scp", *ssh_opts(), str(agent_bin), str(ebpf_elf), f"thorium@{vm_ip}:/tmp/"],
            check=True,
            stdout=subprocess.DEVNULL,
        )

        # Configure agent.toml to point at host control plane and create a quarantine test file
        remote_setup = f"""
set -euo pipefail
sudo systemctl stop thorium-agent 2>/dev/null || true
sudo mkdir -p /opt/thorium/bin /etc/thorium /run/thorium
sudo rm -f /etc/thorium/agent.key
sudo mv /tmp/thorium-agent /opt/thorium/bin/thorium-agent
sudo mv /tmp/thorium-ebpf /opt/thorium/bin/thorium-ebpf
sudo chmod +x /opt/thorium/bin/thorium-agent

sudo tee /etc/thorium/agent.toml >/dev/null <<'EOF'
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
control_plane_url = "{cp_vm_url}"
EOF

echo "malicious-test" > /tmp/thorium_vm_quarantine_test.bin
hostname
"""
        hostname = subprocess.check_output(
            ["ssh", *ssh_opts(), f"thorium@{vm_ip}", "bash", "-s"],
            input=remote_setup,
            text=True,
        ).strip().splitlines()[-1]

        # Queue Live Response commands for this VM
        cmds = [
            {"type": "run_diagnostic", "command_id": f"{vm_name}-PS", "action": "ps"},
            {"type": "run_diagnostic", "command_id": f"{vm_name}-LSM", "action": OS_PROFILES[profile_name]["diag_action"]},
            {"type": "quarantine_file", "command_id": f"{vm_name}-QUAR", "path": "/tmp/thorium_vm_quarantine_test.bin"},
            {"type": "quarantine_file", "command_id": f"{vm_name}-QUAR-MISS", "path": "/tmp/does_not_exist_999.bin"},
        ]
        for cmd in cmds:
            code, _ = http_req(f"{cp_url}/api/v1/endpoints/{hostname}/command", method="POST", body=cmd)
            assert code == 200

        # Run thorium-agent --once inside the VM with an SSH reverse tunnel to host thorium-control
        cp_port = cp_url.rsplit(":", 1)[-1]
        out = subprocess.check_output(
            [
                "ssh",
                *ssh_opts(),
                "-R",
                f"{cp_port}:127.0.0.1:{cp_port}",
                f"thorium@{vm_ip}",
                "sudo /opt/thorium/bin/thorium-agent --config /etc/thorium/agent.toml --once",
            ],
            text=True,
        )
        print(f"  -> Agent output inside {vm_name}:")
        for line in out.strip().splitlines()[:6]:
            print(f"     {line}")

        validate_endpoint_in_control_plane(cp_url, hostname, profile_name)

        # Verify Live Response ACKs from inside the VM
        _, acks_raw = http_req(f"{cp_url}/api/v1/endpoints/{hostname}/acks")
        ack_map = {a["command_id"]: a for a in json.loads(acks_raw)}
        assert ack_map[f"{vm_name}-PS"]["success"] is True, ack_map
        assert ack_map[f"{vm_name}-LSM"]["success"] is True, ack_map
        assert ack_map[f"{vm_name}-QUAR"]["success"] is True, ack_map
        assert ack_map[f"{vm_name}-QUAR-MISS"]["success"] is False, ack_map
        print(f"  -> Live Response ACKs (ps, kernel_lsm, quarantine, missing-file) verified on {vm_name}!")
    finally:
        if started_by_us:
            print(f"  -> Shutting down VM {vm_name}...")
            subprocess.run(
                ["virsh", "-c", LIBVIRT_URI, "destroy", vm_name],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--vm", action="append", default=[], help="VM_NAME:OS_PROFILE (e.g. thorium-test-alma10:linux)")
    parser.add_argument("--remote", action="append", default=[], help="HOSTNAME:OS_PROFILE already reporting to control plane")
    parser.add_argument("--listen", default="127.0.0.1:18080", help="Control plane bind address")
    parser.add_argument("--vm-cp-url", default="http://127.0.0.1:18080", help="Control plane URL reachable from VMs via SSH -R")
    args = parser.parse_args()

    control_bin = ROOT / "target" / "debug" / "thorium-control"
    tmp_dir = Path(tempfile.mkdtemp(prefix="thorium-vm-e2e-"))
    cp_local_url = f"http://127.0.0.1:{args.listen.split(':')[-1]}"

    cp = subprocess.Popen(
        [str(control_bin), "--listen", args.listen, "--data-dir", str(tmp_dir / "db")],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    try:
        wait_for_http(f"{cp_local_url}/api/v1/health")
        print(f"Control plane listening on {args.listen} (VM URL: {args.vm_cp_url})")

        for spec in args.vm:
            vm_name, profile = spec.split(":", 1)
            test_linux_vm(vm_name, profile, cp_local_url, args.vm_cp_url)

        for spec in args.remote:
            hostname, profile = spec.split(":", 1)
            validate_endpoint_in_control_plane(cp_local_url, hostname, profile)

        print("\nALL MULTI-OS SYSTEM VALIDATION CHECKS PASSED.")
        return 0
    finally:
        cp.send_signal(signal.SIGTERM)
        try:
            cp.wait(timeout=3)
        except Exception:
            cp.kill()
        shutil.rmtree(tmp_dir, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
