#!/usr/bin/env python3
"""Thorium Optional ML/ONNX ThreatScorer Sidecar (FR-ITDS-01).

Serves POST /score and GET /health for `thorium-control --ml-scorer-url`.
Uses ONNX Runtime automatically when `--onnx-model` is provided and `onnxruntime`
is installed; otherwise runs a calibrated zero-dependency logistic anomaly model.
"""

from __future__ import annotations

import argparse
import json
import math
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

SUSPICIOUS_PARENTS = {
    "nginx", "apache2", "httpd", "sshd", "postgres", "mysqld", "java", "node", "php-fpm"
}
STAGE_TOKENS = ("curl ", "wget ", "base64", "/dev/tcp", "nc -e", "chmod +x", "mkfifo", "insmod")


def extract_features(payload: dict[str, Any]) -> tuple[list[float], list[dict[str, Any]]]:
    binary = str(payload.get("binary_path", "")).lower()
    summary = str(payload.get("summary", "")).lower()
    action = str(payload.get("action", "")).lower()
    parent = str(payload.get("parent_name") or "").lower()
    cap_mask = int(payload.get("capability_bitmask") or 0)
    cves = int(payload.get("critical_cve_count") or 0)
    ports = int(payload.get("exposed_port_count") or 0)

    factors: list[dict[str, Any]] = []

    f_stage_path = 1.0 if binary.startswith(("/tmp/", "/dev/shm/", "/var/tmp/")) else 0.0
    if f_stage_path:
        factors.append({
            "code": "ML_STAGING_EXEC",
            "weight": 25,
            "summary": f"Execution from volatile staging directory ({binary})",
        })

    f_parent = 1.0 if any(p in parent for p in SUSPICIOUS_PARENTS) else 0.0
    if f_parent and (f_stage_path or any(s in binary for s in ("sh", "bash", "python", "nc"))):
        factors.append({
            "code": "ML_SERVICE_SHELL_CHAIN",
            "weight": 30,
            "summary": f"Anomalous service-to-shell lineage ({parent} -> {binary})",
        })
    else:
        f_parent = 0.0

    matched_tokens = [t for t in STAGE_TOKENS if t in summary or t in action]
    f_tokens = min(1.0, len(matched_tokens) * 0.5)
    if matched_tokens:
        factors.append({
            "code": "ML_LOLBIN_PATTERN",
            "weight": min(30, 15 * len(matched_tokens)),
            "summary": f"Detected staging/LOLBin tokens: {', '.join(matched_tokens[:3])}",
        })

    cap_bits = bin(cap_mask).count("1")
    f_caps = min(1.0, cap_bits / 4.0)
    if cap_bits >= 2:
        factors.append({
            "code": "ML_CAPABILITY_DENSITY",
            "weight": min(25, cap_bits * 8),
            "summary": f"Elevated behavioral capability density ({cap_bits} bits, 0x{cap_mask:02x})",
        })

    f_exposure = min(1.0, (cves * 0.35) + (0.3 if ports > 0 and cves > 0 else 0.0))
    if cves > 0 and ports > 0:
        factors.append({
            "code": "ML_EXPOSED_VULN_HOST",
            "weight": 20,
            "summary": f"Exposed host ({ports} listening port(s), {cves} Critical/High CVE(s))",
        })

    return [f_stage_path, f_parent, f_tokens, f_caps, f_exposure], factors


class ThreatScoringEngine:
    def __init__(self, onnx_path: str | None = None) -> None:
        self.model_name = "thorium-ml-logistic-v1"
        self._ort_session = None
        self._input_name = None
        if onnx_path:
            try:
                import onnxruntime as ort  # type: ignore

                self._ort_session = ort.InferenceSession(onnx_path)
                self._input_name = self._ort_session.get_inputs()[0].name
                self.model_name = f"thorium-onnx:{onnx_path.rsplit('/', 1)[-1]}"
            except Exception as exc:  # pragma: no cover
                print(f"[ml-scorer] ONNX load skipped ({exc}); using calibrated logistic model")

    def score(self, payload: dict[str, Any]) -> dict[str, Any]:
        features, factors = extract_features(payload)
        if self._ort_session is not None and self._input_name is not None:
            import numpy as np  # type: ignore

            arr = np.array([features], dtype=np.float32)
            out = self._ort_session.run(None, {self._input_name: arr})[0]
            prob = float(out[0][0]) if getattr(out, "ndim", 1) > 1 else float(out[0])
            score = max(0, min(100, int(round(prob * 100))))
        else:
            # Calibrated logistic weights: [stage_path, parent_shell, lolbin_tokens, cap_density, exposure]
            weights = [2.1, 2.4, 2.2, 1.8, 1.4]
            bias = -2.6
            z = bias + sum(w * x for w, x in zip(weights, features))
            prob = 1.0 / (1.0 + math.exp(-z))
            score = max(0, min(100, int(round(prob * 100))))
            if not factors:
                score = min(score, 20)

        return {
            "score": score,
            "model": self.model_name,
            "factors": factors,
        }


def make_handler(engine: ThreatScoringEngine):
    class Handler(BaseHTTPRequestHandler):
        def _send_json(self, status: int, body: dict[str, Any]) -> None:
            raw = json.dumps(body).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        def do_GET(self) -> None:  # noqa: N802
            if self.path == "/health":
                self._send_json(200, {"status": "ok", "model": engine.model_name})
            else:
                self._send_json(404, {"error": "not found"})

        def do_POST(self) -> None:  # noqa: N802
            if self.path != "/score":
                self._send_json(404, {"error": "not found"})
                return
            length = int(self.headers.get("Content-Length", "0"))
            raw = self.rfile.read(length) if length > 0 else b"{}"
            try:
                payload = json.loads(raw.decode("utf-8"))
            except json.JSONDecodeError as exc:
                self._send_json(400, {"error": str(exc)})
                return
            self._send_json(200, engine.score(payload))

        def log_message(self, fmt: str, *args: Any) -> None:  # noqa: A002
            return

    return Handler


def main() -> None:
    parser = argparse.ArgumentParser(description="Thorium ML/ONNX ThreatScorer Sidecar")
    parser.add_argument("--listen", default="127.0.0.1:8090", help="Host:port to bind")
    parser.add_argument("--onnx-model", default=None, help="Optional ONNX model path")
    args = parser.parse_args()

    host, port_s = args.listen.rsplit(":", 1)
    engine = ThreatScoringEngine(args.onnx_model)
    server = ThreadingHTTPServer((host, int(port_s)), make_handler(engine))
    print(f"[ml-scorer] Listening on http://{args.listen} (model={engine.model_name})")
    server.serve_forever()


if __name__ == "__main__":
    main()
