#!/usr/bin/env bash
# Compare Thorium prover backends: mock vs SP1 CPU (Podman/Docker) vs SP1 CUDA (NVIDIA GPU).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="${ROOT}/scripts/podman-shim:${PATH}"
BIN="${ROOT}/target/release/thorium-prover"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

cat > "${TMP}/evidence.json" <<'EOF'
{
  "binary_sha256": [66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66,66],
  "behavior_pattern_id": 1,
  "observed_syscalls": ["execve", "connect"],
  "timestamp_unix": 1796860800,
  "hostname": "bench-host",
  "binary_path": "/tmp/evil_implant",
  "remote_ips": ["10.0.0.5", "203.0.113.9"],
  "agent_pubkey": [153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153,153],
  "signature": [0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]
}
EOF

cat > "${TMP}/rule.json" <<'EOF'
{
  "pattern_id": 1,
  "name": "Unauthorized Outbound Exec",
  "required_syscalls": ["execve", "connect"],
  "expected_binary_sha256": null
}
EOF

run_bench() {
  local label="$1"
  local backend="$2"
  local sp1_env="${3:-}"
  local out="${TMP}/${label}.json"
  local t0 t1 ms size
  t0="$(date +%s%3N)"
  if [[ -n "$sp1_env" ]]; then
    SP1_PROVER="$sp1_env" "$BIN" --backend "$backend" prove --evidence "${TMP}/evidence.json" --rule "${TMP}/rule.json" --out "$out" >/dev/null
  else
    "$BIN" --backend "$backend" prove --evidence "${TMP}/evidence.json" --rule "${TMP}/rule.json" --out "$out" >/dev/null
  fi
  t1="$(date +%s%3N)"
  ms="$((t1 - t0))"
  size="$(wc -c < "$out")"
  printf "| %-20s | %8d ms | %8d bytes |\n" "$label" "$ms" "$size"
}

echo "| Backend              |     Latency |    Bundle Size |"
echo "|----------------------|------------:|---------------:|"
run_bench "mock" "mock"
run_bench "sp1-elf-mock" "sp1-local" "mock"

if [[ "${RUN_CPU_GROTH16:-0}" == "1" ]]; then
  run_bench "sp1-cpu-groth16" "sp1-local" "cpu"
fi

if command -v nvidia-smi >/dev/null 2>&1; then
  run_bench "sp1-cuda-groth16" "sp1-cuda" "cuda"
else
  echo "| sp1-cuda-groth16     |   skipped (no NVIDIA CUDA GPU detected) |"
fi
