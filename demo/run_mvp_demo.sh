#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Starting Thorium MVP Demo"
echo "    Control Plane: http://127.0.0.1:8080"
echo "    SOC Console:   http://127.0.0.1:5173"
echo ""

cargo build --offline -p thorium-control
./target/debug/thorium-control --listen 0.0.0.0:8080 --data-dir "$ROOT_DIR/.thorium-demo-data" &
CTRL_PID=$!

trap 'echo ""; echo "==> Stopping Thorium MVP Demo"; kill "$CTRL_PID" 2>/dev/null || true' EXIT

echo "==> Control Plane running (PID $CTRL_PID)"
echo "==> Next steps:"
echo "    1. Open http://127.0.0.1:5173 and sign in with Slush Wallet (or + Quick Test Wallet)."
echo "    2. Complete the 3-step Onboarding Wizard to create an Organization and generate invite tokens."
echo "    3. Enroll an endpoint: thorium-agent --enroll <TOKEN>"
echo "    4. Add a second test wallet in the topbar Wallet Switcher and invite it as a Community Investigator to verify server-side log anonymization."
echo ""

bun run dev -- --host 0.0.0.0 --port 5173

