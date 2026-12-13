#!/usr/bin/env python3
"""
Cross-VM Remote zk Proof Validation Suite for Thorium.

Tests remote zk proof generation on a separate VM for BOTH demo VMs:
  1. `thorium-test-alma10` (agent)  --> `thorium-test-ubuntu24` (remote prover on tcp://<ip>:8443)
  2. `thorium-test-ubuntu24` (agent) --> `thorium-test-alma10` (remote prover on tcp://<ip>:8443)
"""

import json
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SSH_KEY = Path.home() / ".cache" / "thorium-vms" / "demo_id_ed25519"
LIBVIRT_URI = "qemu:///system"


def ssh_opts() -> list[str]:
    return [
        "-i", str(SSH_KEY),
        "-o", "StrictHostKeyChecking=no",
        "-o", "UserKnownHostsFile=/dev/null",
        "-o", "ConnectTimeout=4",
    ]


def ensure_vm_running(vm_name: str) -> tuple[str, bool]:
    state = subprocess.check_output(
        ["virsh", "-c", LIBVIRT_URI, "domstate", vm_name], text=True
    ).strip()
    started = False
    if state != "running":
        print(f"[*] Starting VM {vm_name}...")
        subprocess.run(["virsh", "-c", LIBVIRT_URI, "start", vm_name], check=True)
        started = True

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
            res = subprocess.run(
                ["ssh", *ssh_opts(), f"thorium@{vm_ip}", "true"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            if res.returncode == 0:
                return vm_ip, started
        time.sleep(2.0)
    raise RuntimeError(f"Timed out waiting for SSH on {vm_name}")


def deploy_binaries(vm_ip: str) -> None:
    agent_bin = ROOT / "target" / "debug" / "thorium-agent"
    prover_bin = ROOT / "target" / "debug" / "thorium-prover"
    subprocess.run(
        ["scp", *ssh_opts(), str(agent_bin), str(prover_bin), f"thorium@{vm_ip}:/tmp/"],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    subprocess.run(
        [
            "ssh", *ssh_opts(), f"thorium@{vm_ip}",
            "sudo systemctl stop thorium-agent thorium-prover 2>/dev/null || true; "
            "sudo mkdir -p /opt/thorium/bin /etc/thorium /run/thorium; "
            "sudo mv /tmp/thorium-agent /tmp/thorium-prover /opt/thorium/bin/; "
            "sudo chmod +x /opt/thorium/bin/thorium-*"
        ],
        check=True,
    )


def run_remote_zk_test(agent_vm: str, agent_ip: str, prover_vm: str, prover_ip: str) -> None:
    print(f"\n=== Testing Remote zk Proof: {agent_vm} ({agent_ip}) -> {prover_vm} ({prover_ip}:8443) ===")

    # 1. Configure & start thorium-prover in remote mode on prover_vm
    prover_setup = """
set -euo pipefail
sudo tee /etc/thorium/prover-remote.toml >/dev/null <<'EOF'
mode = "remote"
backend = "mock"
socket_path = "/run/thorium/prover.sock"
listen_addr = "0.0.0.0:8443"
sui_rpc_url = "https://fullnode.devnet.sui.io:443"
package_id = "0x7c5bc185d5378176973581e776d2f52229d9c1a3f8d724dedf17fb7511e6deca"
global_registry_id = "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2"
verifier_config_id = "0x328a07e8517e75865dfafdb7f980ee1489bd178c50b1ed234460ec91247daac2"
elf_path = "/opt/thorium/bin/thorium-ebpf"
EOF
sudo pkill -f "thorium-prover" 2>/dev/null || true
nohup sudo /opt/thorium/bin/thorium-prover --config /etc/thorium/prover-remote.toml serve >/tmp/prover-remote.log 2>&1 </dev/null &
sleep 1
ss -tlpn | grep -q ":8443"
"""
    subprocess.run(
        ["ssh", *ssh_opts(), f"thorium@{prover_ip}", "bash", "-s"],
        input=prover_setup,
        text=True,
        check=True,
    )
    print(f"  -> Remote prover listening on {prover_ip}:8443")

    # 2. Configure agent_vm to ship evidence to tcp://<prover_ip>:8443 and run --once
    agent_cmd = f"""
set -euo pipefail
sudo rm -f /etc/thorium/agent.key
sudo tee /etc/thorium/agent-remote-zk.toml >/dev/null <<'EOF'
key_path = "/etc/thorium/agent.key"
sui_rpc_url = "https://fullnode.devnet.sui.io:443"
global_registry_id = "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2"
prover_endpoint = "tcp://{prover_ip}:8443"
ebpf_elf_path = "/opt/thorium/bin/thorium-ebpf"
ws_listen_addr = "127.0.0.1:9443"
tls_cert_path = "/etc/thorium/ws-cert.pem"
tls_key_path = "/etc/thorium/ws-key.pem"
network_isolation = false
allowed_egress_ips = ["127.0.0.1", "{prover_ip}"]
EOF
sudo /opt/thorium/bin/thorium-agent --config /etc/thorium/agent-remote-zk.toml --once
"""
    out = subprocess.check_output(
        ["ssh", *ssh_opts(), f"thorium@{agent_ip}", "bash", "-s"],
        input=agent_cmd,
        text=True,
    )

    # Stop remote prover after test
    subprocess.run(
        ["ssh", *ssh_opts(), f"thorium@{prover_ip}", "sudo pkill -f thorium-prover 2>/dev/null || true"],
        check=False,
    )

    proof_line = next(
        (l for l in out.splitlines() if l.startswith("[prover] Proof response:")),
        None,
    )
    assert proof_line is not None, f"Missing prover response in output:\n{out}"

    payload = json.loads(proof_line.split("[prover] Proof response:", 1)[1].strip())
    assert payload.get("status") == "proved", f"Unexpected proof payload: {payload}"
    sui = payload["sui_payload"]
    pub_inputs = sui.get("public_inputs_bytes", [])
    proof_pts = sui.get("proof_points_bytes", [])
    assert len(pub_inputs) == 108, f"Expected 108-byte canonical public inputs, got {len(pub_inputs)}"
    assert len(proof_pts) > 0, f"Empty proof_points_bytes: {payload}"
    print(
        f"  -> Verified remote zk proof from {prover_vm}: "
        f"status={payload['status']}, "
        f"curve_id={sui['curve_id']}, "
        f"proof_points={len(proof_pts)}B, "
        f"public_inputs={len(pub_inputs)}B"
    )


def main() -> int:
    started_vms: list[str] = []
    try:
        alma_ip, alma_started = ensure_vm_running("thorium-test-alma10")
        if alma_started:
            started_vms.append("thorium-test-alma10")
        ubuntu_ip, ubuntu_started = ensure_vm_running("thorium-test-ubuntu24")
        if ubuntu_started:
            started_vms.append("thorium-test-ubuntu24")

        print(f"[*] Deploying binaries to AlmaLinux ({alma_ip}) and Ubuntu ({ubuntu_ip})...")
        deploy_binaries(alma_ip)
        deploy_binaries(ubuntu_ip)

        run_remote_zk_test("thorium-test-alma10", alma_ip, "thorium-test-ubuntu24", ubuntu_ip)
        run_remote_zk_test("thorium-test-ubuntu24", ubuntu_ip, "thorium-test-alma10", alma_ip)

        print("\nALL CROSS-VM REMOTE ZK PROOF TESTS PASSED FOR BOTH DEMO VMS.")
        return 0
    finally:
        for vm in started_vms:
            print(f"[*] Shutting down {vm}...")
            subprocess.run(
                ["virsh", "-c", LIBVIRT_URI, "destroy", vm],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )


if __name__ == "__main__":
    sys.exit(main())
