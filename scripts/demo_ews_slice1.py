#!/usr/bin/env python3
"""
Thorium Slice-1 EWS Proof-of-Concept Benchmark & Dual-Use Verification Demo
Measures real wall-clock latency for:
  1. Cross-org burst detection -> EarlyWarningAdvisory emission
  2. Pre-emptive eBPF BanHash propagation to an unaffected peer endpoint
  3. GDPR-safe STIX 2.1 Bundle export (verified zero PII/hostname leakage)
"""

import json
import os
import shutil
import subprocess
import tempfile
import time
import urllib.request

PORT = 18088
BASE = f"http://127.0.0.1:{PORT}"
MALICIOUS_SHA256 = "de" * 32


def http_json(method: str, path: str, payload=None):
    data = json.dumps(payload).encode("utf-8") if payload is not None else None
    headers = {"Content-Type": "application/json"} if data is not None else {}
    req = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers, method=method)
    with urllib.request.urlopen(req, timeout=5) as resp:
        return resp.status, json.loads(resp.read().decode("utf-8"))


def wait_for_health():
    for _ in range(50):
        try:
            code, _ = http_json("GET", "/api/v1/health")
            if code == 200:
                return
        except Exception:
            time.sleep(0.1)
    raise RuntimeError("thorium-control failed to become healthy")


def mk_inventory(hostname: str, org_id: str, ip: str, now: int):
    return {
        "hostname": hostname,
        "agent_id": f"agent-{hostname}",
        "sui_address": "0x01",
        "org_id": org_id,
        "os": "linux",
        "distro": "ubuntu-24.04",
        "kernel": "6.8.0-thorium",
        "arch": "x86_64",
        "ip": ip,
        "cpu_count": 4,
        "memory_mb": 8192,
        "disk_total_gb": 100,
        "disk_free_gb": 64,
        "engine": "ebpf",
        "ebpf_active": True,
        "isolated": False,
        "agent_version": "0.1.0",
        "prover_mode": "colocated",
        "packages": [{"name": "openssh-server", "version": "9.6p1", "manager": "dpkg"}],
        "listening_ports": [
            {"protocol": "tcp", "local_addr": "0.0.0.0", "port": 22, "process_name": "sshd", "pid": 812}
        ],
        "posture_checks": [
            {"id": "CHK-01", "name": "eBPF LSM Active", "framework": "NIS2", "passed": True, "detail": "bpf_lsm active"}
        ],
        "timestamp_unix": now,
    }


def mk_event(ev_id: str, hostname: str, now: int):
    return {
        "id": ev_id,
        "timestamp_unix": now,
        "hostname": hostname,
        "category": "ebpf_block",
        "severity": "critical",
        "action": "exec_blocked",
        "actor": "root",
        "binary_path": "/tmp/dualuse-implant",
        "binary_sha256": MALICIOUS_SHA256,
        "pid": 4242,
        "ppid": 1,
        "summary": "eBPF LSM blocked unauthorized binary execution (-EPERM)",
        "raw_json": "{}",
    }


def main():
    bin_path = os.path.abspath("target/debug/thorium-control")
    if not os.path.exists(bin_path):
        subprocess.run(["cargo", "build", "-p", "thorium-control"], check=True)

    tmp_dir = tempfile.mkdtemp(prefix="thorium-ews-demo-")
    proc = subprocess.Popen(
        [bin_path, "--listen", f"127.0.0.1:{PORT}", "--data-dir", tmp_dir],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    try:
        wait_for_health()
        now = int(time.time())

        # 1. Register 3 endpoints across Civilian Grid & Defence CERT orgs
        for host, org, ip in [
            ("civ-energy-grid-01", "org-civilian-grid", "10.10.1.11"),
            ("def-soc-node-01", "org-defence-cert", "10.20.2.21"),
            ("def-peer-enclave-02", "org-defence-cert", "10.20.2.22"),
        ]:
            http_json("POST", "/api/v1/ingest/inventory", mk_inventory(host, org, ip, now))

        # 2. First sighting on Civilian Grid (Org A) -> no cross-org burst yet
        http_json("POST", "/api/v1/ingest/telemetry", mk_event("EV-CIV-1", "civ-energy-grid-01", now))
        _, ews_before = http_json("GET", "/api/v1/ews/advisories")
        assert len(ews_before["advisories"]) == 0, "Expected 0 advisories before cross-org burst"

        # 3. Second sighting on Defence SOC (Org B) -> triggers EWS burst + auto-immunization
        t0 = time.perf_counter()
        http_json("POST", "/api/v1/ingest/telemetry", mk_event("EV-DEF-1", "def-soc-node-01", now + 2))
        _, ews_after = http_json("GET", "/api/v1/ews/advisories")
        t_advisory_ms = (time.perf_counter() - t0) * 1000.0

        assert len(ews_after["advisories"]) == 1, "Expected 1 EWS advisory after cross-org burst"
        adv = ews_after["advisories"][0]
        adv_id = adv["id"]

        # 4. Measure pre-emptive immunization delivery to unaffected peer (def-peer-enclave-02)
        t_imm_start = time.perf_counter()
        _, peer_cmds = http_json("GET", "/api/v1/agent/def-peer-enclave-02/commands")
        _, blocklist = http_json("GET", "/api/v1/ews/blocklist")
        t_imm_ms = (time.perf_counter() - t_imm_start) * 1000.0
        t_e2e_ms = (time.perf_counter() - t0) * 1000.0

        has_ban = any(
            c.get("type") == "ban_hash" and c.get("sha256_hex") == MALICIOUS_SHA256
            for c in peer_cmds
        )
        assert has_ban, f"Expected pre-emptive BanHash for def-peer-enclave-02, got {peer_cmds}"
        assert MALICIOUS_SHA256 in blocklist["hashes"], "Expected hash in /api/v1/ews/blocklist"

        # 5. Export STIX 2.1 Bundle and verify zero PII/hostname/private-IP leakage
        t_stix_start = time.perf_counter()
        _, stix = http_json("GET", f"/api/v1/ews/advisories/{adv_id}/stix")
        t_stix_ms = (time.perf_counter() - t_stix_start) * 1000.0
        stix_str = json.dumps(stix)
        for secret in ["civ-energy-grid-01", "def-soc-node-01", "def-peer-enclave-02", "10.10.1.11", "10.20.2.21"]:
            assert secret not in stix_str, f"GDPR/OPSEC violation: leaked {secret} in STIX bundle!"

        print("=== Thorium Slice-1 EWS Benchmark Results (Measured) ===")
        print(f"Advisory ID:                       {adv_id}")
        print(f"Cross-Org Scope:                   {adv['affected_org_count']} orgs, {adv['affected_host_count']} hosts")
        print(f"TLP Classification / Confidence:   TLP:{adv['tlp'].upper()} / {adv['confidence']}%")
        print(f"Status / Immunized Peers:          {adv['status']} / {len(adv['immunized_hosts'])} host(s)")
        print(f"Control-Plane Burst Latency:       {adv['detection_to_advisory_ms']} ms (in-process)")
        print(f"HTTP Detect -> Advisory Latency:   {t_advisory_ms:.2f} ms (KPI target: < 15,000 ms)")
        print(f"Peer Pre-Emptive Poll Latency:     {t_imm_ms:.2f} ms")
        print(f"Total E2E Cross-Org Immunization:  {t_e2e_ms:.2f} ms (KPI target: < 10,000 ms)")
        print(f"STIX 2.1 Bundle Export Latency:    {t_stix_ms:.2f} ms (GDPR leaks: 0)")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
        shutil.rmtree(tmp_dir, ignore_errors=True)


if __name__ == "__main__":
    main()
