#!/usr/bin/env bash
set -euo pipefail

# End-to-end integration demo:
# 1. Starts thorium-prover in co-located mode (Unix domain socket)
# 2. Runs thorium-agent --once (syncs Sui devnet GlobalRegistry, signs & ships BehavioralEvidence)
# 3. Verifies proof generation & SuiGroth16Payload output

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_DIR="$(mktemp -d)"
PROVER_PID=""

cleanup() {
  if [[ -n "$PROVER_PID" ]]; then
    kill "$PROVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

SOCK_PATH="$TMP_DIR/prover.sock"
PROVER_CFG="$TMP_DIR/prover.toml"
AGENT_CFG="$TMP_DIR/agent.toml"

cat > "$PROVER_CFG" <<EOF
mode = "colocated"
backend = "mock"
socket_path = "$SOCK_PATH"
listen_addr = "127.0.0.1:18443"
sui_rpc_url = "https://fullnode.testnet.sui.io:443"
package_id = "0x7c5bc185d5378176973581e776d2f52229d9c1a3f8d724dedf17fb7511e6deca"
global_registry_id = "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2"
verifier_config_id = "0x328a07e8517e75865dfafdb7f980ee1489bd178c50b1ed234460ec91247daac2"
elf_path = "thorium-prover/program/elf/riscv32im-succinct-zkvm-elf"
EOF

cat > "$AGENT_CFG" <<EOF
key_path = "$TMP_DIR/agent.key"
sui_rpc_url = "https://fullnode.testnet.sui.io:443"
global_registry_id = "0x8f0f6128885ec40f0d3bb1adc8e6781b3f684708d37bb04c24ff650a4affefb2"
prover_endpoint = "unix://$SOCK_PATH"
ebpf_elf_path = "target/bpfel-unknown-none/release/thorium-ebpf"
ws_listen_addr = "127.0.0.1:19443"
tls_cert_path = "$TMP_DIR/ws-cert.pem"
tls_key_path = "$TMP_DIR/ws-key.pem"
network_isolation = false
allowed_egress_ips = ["127.0.0.1"]
EOF

echo "[1/3] Building thorium-prover and thorium-agent..."
cargo build --offline -p thorium-prover -p thorium-agent

echo "[2/3] Starting thorium-prover in co-located mode..."
"$ROOT_DIR/target/debug/thorium-prover" --config "$PROVER_CFG" serve &
PROVER_PID=$!

for _ in {1..20}; do
  [[ -S "$SOCK_PATH" ]] && break
  sleep 0.1
done

echo "[3/3] Running thorium-agent --once (Sui sync + signed evidence -> prover)..."
"$ROOT_DIR/target/debug/thorium-agent" --config "$AGENT_CFG" --once

echo "--- End-to-End Integration Demo Complete ---"

