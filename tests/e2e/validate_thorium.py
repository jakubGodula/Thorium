#!/usr/bin/env python3
"""
Comprehensive External Black-Box E2E Validation Suite for Thorium.
Validates all real functionalities from the outside:
1. Control Plane HTTP/JSON API, negative inputs, rule engine, deduplication & triage
2. Real `thorium-prover` Unix socket IPC + `thorium-agent` evidence shipping
3. All 6 LiveResponseCommand variants (`IsolateHost`, `KillProcess` on a real child PID,
   `BanHash` valid & invalid, `CollectInventory`, all 4 `RunDiagnostic` actions,
   `QuarantineFile` positive & missing-file negative)
4. Software SBOM & Compliance Posture aggregation endpoints
5. TLS 1.3 enforcement on `thorium-agent` `wss://` listener (accepts TLS 1.3, rejects TLS 1.2)
6. State persistence across `thorium-control` restart
7. Built SvelteKit Web UI route & content verification across all 11 routes
"""

import json
import os
import shutil
import signal
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def http_req(url: str, method: str = "GET", body: object | None = None) -> tuple[int, str]:
    data = None
    headers = {}
    if body is not None:
        data = body.encode("utf-8") if isinstance(body, str) else json.dumps(body).encode("utf-8")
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


def wait_for_file(path: Path, timeout: float = 10.0) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if path.exists():
            return
        time.sleep(0.1)
    raise RuntimeError(f"Timed out waiting for {path}")


def main() -> int:
    control_bin = ROOT / "target" / "debug" / "thorium-control"
    agent_bin = ROOT / "target" / "debug" / "thorium-agent"
    prover_bin = ROOT / "target" / "debug" / "thorium-prover"

    for b in (control_bin, agent_bin, prover_bin):
        if not b.exists():
            print("Building workspace binaries...")
            subprocess.run(
                ["cargo", "build", "--offline", "-p", "thorium-control", "-p", "thorium-agent", "-p", "thorium-prover"],
                cwd=ROOT,
                check=True,
            )
            break

    tmp_dir = Path(tempfile.mkdtemp(prefix="thorium-e2e-"))
    data_dir = tmp_dir / "db"
    cp_port = free_port()
    syslog_port = free_port()
    cp_url = f"http://127.0.0.1:{cp_port}"
    prover_sock = tmp_dir / "prover.sock"

    procs: list[subprocess.Popen] = []
    try:
        # ------------------------------------------------------------------
        # 1. Start thorium-control & verify HTTP + negative edge cases
        # ------------------------------------------------------------------
        print(f"[1/7] Starting thorium-control on {cp_url} (syslog UDP :{syslog_port}) ...")
        cp = subprocess.Popen(
            [
                str(control_bin),
                "--listen",
                f"127.0.0.1:{cp_port}",
                "--data-dir",
                str(data_dir),
                "--syslog-listen",
                f"127.0.0.1:{syslog_port}",
            ],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        procs.append(cp)
        wait_for_http(f"{cp_url}/api/v1/health")

        code, body = http_req(f"{cp_url}/api/v1/health")
        assert code == 200 and json.loads(body)["status"] == "ok", f"Health failed: {code} {body}"

        for bad_url in ("/api/v1/ingest/telemetry", "/api/v1/ingest/inventory"):
            code, _ = http_req(f"{cp_url}{bad_url}", method="POST", body="{bad-json")
            assert code == 400, f"Expected 400 on malformed JSON at {bad_url}, got {code}"

        code, _ = http_req(f"{cp_url}/api/v1/does-not-exist")
        assert code == 404, f"Expected 404 on unknown route, got {code}"
        print("  -> Health & negative HTTP checks passed.")

        # ------------------------------------------------------------------
        # 2. Telemetry ingestion, rule engine, deduplication & triage
        # ------------------------------------------------------------------
        print("[2/7] Testing telemetry ingestion, rule engine, deduplication & triage...")
        ev = {
            "id": "e2e-ev-1",
            "timestamp_unix": int(time.time()),
            "hostname": "e2e-host",
            "category": "ebpf_block",
            "severity": "critical",
            "action": "exec_blocked",
            "actor": "root",
            "binary_path": "/tmp/e2e_dropper",
            "binary_sha256": "aa" * 32,
            "pid": 4242,
            "ppid": 1,
            "summary": "Blocked /tmp/e2e_dropper",
            "raw_json": "{}",
        }
        code, body = http_req(f"{cp_url}/api/v1/ingest/telemetry", method="POST", body=ev)
        assert code == 200 and json.loads(body)["alerts_generated"] >= 1, body
        http_req(f"{cp_url}/api/v1/ingest/telemetry", method="POST", body=ev)  # duplicate

        _, alerts_raw = http_req(f"{cp_url}/api/v1/alerts")
        alerts = json.loads(alerts_raw)
        ids = [a["id"] for a in alerts]
        assert len(ids) == len(set(ids)), f"Duplicate alert IDs found: {ids}"

        first_id = alerts[0]["id"]
        http_req(f"{cp_url}/api/v1/alerts/{first_id}/status", method="POST", body={"status": "investigating"})
        _, alerts_raw = http_req(f"{cp_url}/api/v1/alerts")
        assert any(a["id"] == first_id and a["status"] == "investigating" for a in json.loads(alerts_raw))

        http_req(f"{cp_url}/api/v1/alerts/{first_id}/status", method="POST", body={"status": "resolved"})
        _, alerts_raw = http_req(f"{cp_url}/api/v1/alerts")
        assert any(a["id"] == first_id and a["status"] == "resolved" for a in json.loads(alerts_raw))

        code, body = http_req(
            f"{cp_url}/api/v1/cases/{first_id}/notes",
            method="POST",
            body={"actor": "e2e-analyst", "message": "Confirmed dropper blocked by eBPF"},
        )
        assert code == 200 and json.loads(body)["ok"] is True
        _, trace_raw = http_req(f"{cp_url}/api/v1/cases/{first_id}/trace")
        trace = json.loads(trace_raw)
        assert any(t["kind"] == "detection" for t in trace) and any(t["kind"] == "analyst_note" for t in trace), trace

        _, siem_raw = http_req(f"{cp_url}/api/v1/siem/events?q=host:e2e-host")
        assert any(e["id"] == "e2e-ev-1" for e in json.loads(siem_raw))

        _, hist_raw = http_req(f"{cp_url}/api/v1/siem/histogram")
        assert len(json.loads(hist_raw)) == 12

        _, lin_raw = http_req(f"{cp_url}/api/v1/cases/{first_id}/lineage")
        assert len(json.loads(lin_raw)) >= 1

        # Trigger sliding-window brute-force correlation (3x auth_failed)
        for idx in range(3):
            http_req(
                f"{cp_url}/api/v1/ingest/telemetry",
                method="POST",
                body={
                    "id": f"e2e-bf-{idx}",
                    "timestamp_unix": int(time.time()),
                    "hostname": "e2e-ssh-host",
                    "category": "auth",
                    "severity": "medium",
                    "action": "auth_failed",
                    "actor": "root",
                    "binary_path": "/usr/sbin/sshd",
                    "binary_sha256": "",
                    "pid": 900 + idx,
                    "ppid": 1,
                    "summary": "Failed password",
                    "raw_json": "{}",
                },
            )
        _, alerts_after_bf = http_req(f"{cp_url}/api/v1/alerts")
        assert any(a["rule_id"] == "CORR-BRUTEFORCE" for a in json.loads(alerts_after_bf))

        # Test UDP syslog ingestion
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            udp.sendto(
                b"<38>Nov 20 21:00:00 fw-e2e sshd[99]: Failed password for root from 45.12.33.2",
                ("127.0.0.1", syslog_port),
            )
        time.sleep(0.3)
        _, syslog_siem = http_req(f"{cp_url}/api/v1/siem/events?q=host:fw-e2e")
        assert len(json.loads(syslog_siem)) >= 1, "Syslog UDP event not ingested!"

        # Test SIEM compaction & concurrent ingestion burst (20 parallel requests)
        import concurrent.futures

        def send_burst(i: int) -> int:
            c, _ = http_req(
                f"{cp_url}/api/v1/ingest/telemetry",
                method="POST",
                body={
                    "id": f"burst-{i}",
                    "timestamp_unix": int(time.time()),
                    "hostname": "burst-host",
                    "category": "process",
                    "severity": "info",
                    "action": "exec_trace",
                    "actor": "root",
                    "binary_path": "/usr/bin/true",
                    "binary_sha256": "",
                    "pid": 1000 + i,
                    "ppid": 1,
                    "summary": f"burst {i}",
                    "raw_json": "{}",
                },
            )
            return c

        with concurrent.futures.ThreadPoolExecutor(max_workers=10) as pool:
            codes = list(pool.map(send_burst, range(20)))
        assert all(c == 200 for c in codes), codes

        code, body = http_req(f"{cp_url}/api/v1/siem/compact", method="POST")
        assert code == 200 and json.loads(body)["ok"] is True

        # Verify --api-key 401 enforcement on a dedicated ephemeral control plane instance
        auth_port = free_port()
        auth_cp = subprocess.Popen(
            [
                str(control_bin),
                "--listen",
                f"127.0.0.1:{auth_port}",
                "--data-dir",
                str(tmp_dir / "auth-db"),
                "--api-key",
                "e2e-secret-key",
            ],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        procs.append(auth_cp)
        wait_for_http(f"http://127.0.0.1:{auth_port}/api/v1/health")
        c_unauth, _ = http_req(f"http://127.0.0.1:{auth_port}/api/v1/alerts")
        assert c_unauth == 401, f"Expected 401 without API key, got {c_unauth}"
        req_ok = urllib.request.Request(
            f"http://127.0.0.1:{auth_port}/api/v1/alerts",
            headers={"X-Api-Key": "e2e-secret-key"},
        )
        with urllib.request.urlopen(req_ok, timeout=3) as resp:
            assert resp.status == 200
        auth_cp.terminate()
        auth_cp.wait(timeout=3)
        procs.remove(auth_cp)

        code, body = http_req(f"{cp_url}/api/v1/alerts/NOPE/status", method="POST", body={"status": "resolved"})
        assert code == 200 and json.loads(body)["ok"] is False
        print("  -> Rule evaluation, deduplication, SIEM events & triage passed.")

        # ------------------------------------------------------------------
        # 3. Detector & Playbook toggles (positive + unknown ID negative)
        # ------------------------------------------------------------------
        print("[3/7] Testing detector & playbook toggles...")
        code, body = http_req(f"{cp_url}/api/v1/detectors/THOR-001/toggle", method="POST")
        assert code == 200 and json.loads(body)["enabled"] is False
        code, body = http_req(f"{cp_url}/api/v1/detectors/UNKNOWN/toggle", method="POST")
        assert code == 200 and json.loads(body)["ok"] is False

        code, body = http_req(f"{cp_url}/api/v1/playbooks/PB-01/toggle", method="POST")
        assert code == 200 and json.loads(body)["enabled"] is True
        code, body = http_req(f"{cp_url}/api/v1/playbooks/UNKNOWN/toggle", method="POST")
        assert code == 200 and json.loads(body)["ok"] is False
        print("  -> Detector & playbook toggles passed.")

        # ------------------------------------------------------------------
        # 4. Start real thorium-prover (mock backend on Unix socket)
        # ------------------------------------------------------------------
        print("[4/7] Starting real thorium-prover & generating TLS 1.3 cert...")
        prover_cfg = tmp_dir / "prover.toml"
        prover_cfg.write_text(
            f"""
mode = "colocated"
backend = "mock"
socket_path = "{prover_sock}"
listen_addr = "127.0.0.1:0"
sui_rpc_url = "https://fullnode.devnet.sui.io:443"
package_id = "0x7c5bc185d5378176973581e776d2f52229d9c1a3f8d724dedf17fb7511e6deca"
global_registry_id = "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2"
verifier_config_id = "0x328a07e8517e75865dfafdb7f980ee1489bd178c50b1ed234460ec91247daac2"
elf_path = "{tmp_dir}/missing.elf"
""".strip()
        )
        prover = subprocess.Popen(
            [str(prover_bin), "--config", str(prover_cfg), "serve"],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        procs.append(prover)
        wait_for_file(prover_sock)

        cert_path = tmp_dir / "ws-cert.pem"
        key_path = tmp_dir / "ws-key.pem"
        subprocess.run(
            [
                "openssl", "req", "-x509", "-newkey", "rsa:2048",
                "-keyout", str(key_path), "-out", str(cert_path),
                "-days", "1", "-nodes", "-subj", "/CN=localhost",
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        print("  -> Prover Unix socket & TLS cert ready.")

        # ------------------------------------------------------------------
        # 5. All 6 LiveResponseCommand types + TLS 1.3 wss:// check
        # ------------------------------------------------------------------
        print("[5/7] Validating all 6 LiveResponseCommands, Prover IPC, SBOM & Compliance...")
        hostname = socket.gethostname()
        quarantine_target = tmp_dir / "suspicious_e2e.bin"
        quarantine_target.write_bytes(b"thorium-e2e-quarantine-payload")

        dummy_proc = subprocess.Popen(["sleep", "30"])
        procs.append(dummy_proc)

        commands = [
            {"type": "collect_inventory", "command_id": "CMD-INV"},
            {"type": "run_diagnostic", "command_id": "CMD-PS", "action": "ps"},
            {"type": "run_diagnostic", "command_id": "CMD-SS", "action": "sockets"},
            {"type": "run_diagnostic", "command_id": "CMD-DF", "action": "disk"},
            {"type": "run_diagnostic", "command_id": "CMD-LSM", "action": "kernel_lsm"},
            {"type": "quarantine_file", "command_id": "CMD-QUAR-OK", "path": str(quarantine_target)},
            {"type": "quarantine_file", "command_id": "CMD-QUAR-MISS", "path": str(tmp_dir / "missing.bin")},
            {"type": "kill_process", "command_id": "CMD-KILL-OK", "pid": dummy_proc.pid},
            {"type": "kill_process", "command_id": "CMD-KILL-BAD", "pid": 99999999},
            {"type": "ban_hash", "command_id": "CMD-BAN-OK", "sha256_hex": "bb" * 32},
            {"type": "ban_hash", "command_id": "CMD-BAN-BAD", "sha256_hex": "not-valid-hex"},
            {"type": "isolate_host", "command_id": "CMD-ISO-ON", "isolate": True},
            {"type": "isolate_host", "command_id": "CMD-ISO-OFF", "isolate": False},
        ]
        for cmd in commands:
            code, _ = http_req(f"{cp_url}/api/v1/endpoints/{hostname}/command", method="POST", body=cmd)
            assert code == 200

        ws_port = free_port()
        agent_cfg = tmp_dir / "agent.toml"
        agent_cfg.write_text(
            f"""
key_path = "{tmp_dir}/agent.key"
sui_rpc_url = "https://fullnode.devnet.sui.io:443"
global_registry_id = "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2"
prover_endpoint = "unix://{prover_sock}"
ebpf_elf_path = "{tmp_dir}/missing.elf"
ws_listen_addr = "127.0.0.1:{ws_port}"
tls_cert_path = "{cert_path}"
tls_key_path = "{key_path}"
network_isolation = false
allowed_egress_ips = ["127.0.0.1"]
control_plane_url = "{cp_url}"
""".strip()
        )

        # Run agent as a short-lived daemon so we can also test TLS 1.3 handshake
        agent = subprocess.Popen(
            [str(agent_bin), "--config", str(agent_cfg)],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        procs.append(agent)

        # Wait for ACKs to arrive
        deadline = time.time() + 15.0
        ack_map: dict[str, dict] = {}
        while time.time() < deadline:
            _, acks_raw = http_req(f"{cp_url}/api/v1/endpoints/{hostname}/acks")
            ack_map = {a["command_id"]: a for a in json.loads(acks_raw)}
            if len(ack_map) >= len(commands):
                break
            time.sleep(0.3)

        assert len(ack_map) == len(commands), f"Missing ACKs: got {list(ack_map.keys())}"
        assert ack_map["CMD-INV"]["success"] is True
        assert ack_map["CMD-PS"]["success"] is True and len(ack_map["CMD-PS"]["message"]) > 0
        assert ack_map["CMD-DF"]["success"] is True and "Filesystem" in ack_map["CMD-DF"]["message"]
        assert ack_map["CMD-LSM"]["success"] is True and "lsm=" in ack_map["CMD-LSM"]["message"]
        assert ack_map["CMD-QUAR-OK"]["success"] is True and not quarantine_target.exists()
        assert ack_map["CMD-QUAR-MISS"]["success"] is False
        assert ack_map["CMD-KILL-OK"]["success"] is True and dummy_proc.poll() is not None
        assert ack_map["CMD-KILL-BAD"]["success"] is False
        assert ack_map["CMD-BAN-OK"]["success"] is True
        assert ack_map["CMD-BAN-BAD"]["success"] is False
        assert ack_map["CMD-ISO-ON"]["success"] is True
        assert ack_map["CMD-ISO-OFF"]["success"] is True

        # Verify TLS 1.3 works & TLS 1.2 is rejected on agent wss:// listener
        ctx13 = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        ctx13.check_hostname = False
        ctx13.verify_mode = ssl.CERT_NONE
        ctx13.minimum_version = ssl.TLSVersion.TLSv1_3
        with socket.create_connection(("127.0.0.1", ws_port), timeout=3) as raw_sock:
            with ctx13.wrap_socket(raw_sock) as tls_sock:
                assert tls_sock.version() == "TLSv1.3"
                ws_req = (
                    f"GET / HTTP/1.1\r\n"
                    f"Host: 127.0.0.1:{ws_port}\r\n"
                    f"Upgrade: websocket\r\n"
                    f"Connection: Upgrade\r\n"
                    f"Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
                    f"Sec-WebSocket-Version: 13\r\n\r\n"
                ).encode("ascii")
                tls_sock.sendall(ws_req)
                ws_resp = tls_sock.recv(1024).decode("ascii", errors="replace")
                assert "101 Switching Protocols" in ws_resp and "Sec-WebSocket-Accept:" in ws_resp, ws_resp

        ctx12 = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        ctx12.check_hostname = False
        ctx12.verify_mode = ssl.CERT_NONE
        ctx12.maximum_version = ssl.TLSVersion.TLSv1_2
        tls12_rejected = False
        try:
            with socket.create_connection(("127.0.0.1", ws_port), timeout=3) as raw_sock:
                with ctx12.wrap_socket(raw_sock):
                    pass
        except ssl.SSLError:
            tls12_rejected = True
        assert tls12_rejected, "Expected TLS 1.2 handshake to be rejected!"

        agent.terminate()
        agent.wait(timeout=3)
        procs.remove(agent)

        # Verify inventory, software SBOM & compliance endpoints populated
        _, eps_raw = http_req(f"{cp_url}/api/v1/inventory/endpoints")
        assert any(e["hostname"] == hostname for e in json.loads(eps_raw))

        _, sw_raw = http_req(f"{cp_url}/api/v1/inventory/software")
        sw_list = json.loads(sw_raw)
        assert len(sw_list) > 0, "Expected non-empty software inventory from agent"
        assert "cve_id" in sw_list[0] and "cve_severity" in sw_list[0], sw_list[0]

        _, comp_raw = http_req(f"{cp_url}/api/v1/compliance")
        comp_list = json.loads(comp_raw)
        assert len(comp_list) >= 3, f"Expected posture checks, got {comp_list}"

        _, zkp_raw = http_req(f"{cp_url}/api/v1/zkproofs")
        zkp_list = json.loads(zkp_raw)
        assert len(zkp_list) >= 1, f"Expected zkVM proof records from agent, got {zkp_list}"
        assert zkp_list[0]["status"] == "proved" and len(zkp_list[0]["public_inputs_hex"]) == 216, zkp_list[0]
        print("  -> All 6 LiveResponseCommands, TLS 1.3 enforcement, SBOM, Compliance & zkProofs passed.")

        # ------------------------------------------------------------------
        # 6. Persistence across control-plane restart
        # ------------------------------------------------------------------
        print("[6/7] Verifying persistence across thorium-control restart...")
        cp.terminate()
        cp.wait(timeout=5)
        procs.remove(cp)

        cp2 = subprocess.Popen(
            [str(control_bin), "--listen", f"127.0.0.1:{cp_port}", "--data-dir", str(data_dir)],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        procs.append(cp2)
        wait_for_http(f"{cp_url}/api/v1/health")
        _, health2 = http_req(f"{cp_url}/api/v1/health")
        h2 = json.loads(health2)
        assert h2["endpoints"] >= 1 and h2["alerts"] >= 1 and h2["events"] >= 1, h2
        print("  -> State persistence across restart verified.")

        # ------------------------------------------------------------------
        # 7. Built Web UI routes & content verification
        # ------------------------------------------------------------------
        print("[7/7] Verifying built Web UI routes & rendered titles...")
        ui_port = free_port()
        ui = subprocess.Popen(
            ["bun", "run", "preview", "--", "--host", "127.0.0.1", "--port", str(ui_port)],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        procs.append(ui)
        wait_for_http(f"http://127.0.0.1:{ui_port}/")

        expected_routes = {
            "/": "SOC Overview",
            "/incidents": "Incidents",
            "/threats": "SIEM Threat Hunt",
            "/nodes": "Endpoint Inventory",
            "/inventory/software": "Software",
            "/detectors": "Detection",
            "/playbooks": "SOAR Playbooks",
            "/registries": "Registries",
            "/compliance": "Posture",
            "/config": "Config",
            "/settings": "Settings",
        }
        for route, expected_text in expected_routes.items():
            code, html = http_req(f"http://127.0.0.1:{ui_port}{route}")
            assert code == 200, f"UI route {route} returned HTTP {code}"
            assert expected_text in html, f"UI route {route} missing expected text '{expected_text}'"
        print("  -> All 11 UI routes returned HTTP 200 with expected content.")

        print("\nALL COMPREHENSIVE EXTERNAL E2E VALIDATION CHECKS PASSED.")
        return 0
    finally:
        for p in procs:
            try:
                p.send_signal(signal.SIGTERM)
                p.wait(timeout=3)
            except Exception:
                p.kill()
        shutil.rmtree(tmp_dir, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
