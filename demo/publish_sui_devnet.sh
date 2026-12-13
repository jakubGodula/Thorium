#!/usr/bin/env bash
set -euo pipefail

# Publishes move/ (108-byte PublicAttestation verifier.move) to the active Sui devnet
# and updates src/lib/deployed.json with the new packageId and shared object IDs.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MOVE_DIR="${ROOT_DIR}/move"
DEPLOYED_JSON="${ROOT_DIR}/src/lib/deployed.json"

echo "[1/4] Checking Sui CLI environment..."
sui client switch --env devnet >/dev/null 2>&1 || true
CHAIN_ID="$(sui client chain-identifier | tr -d '[:space:]')"
echo "  -> Active env: devnet (chain-id: ${CHAIN_ID})"

# Keep Move.toml [environments].devnet aligned with current devnet chain-id
python3 - "$MOVE_DIR/Move.toml" "$CHAIN_ID" <<'PY'
import re, sys
path, chain_id = sys.argv[1], sys.argv[2]
with open(path, "r") as f:
    txt = f.read()
txt = re.sub(r'(?m)^devnet\s*=\s*"[^"]+"', f'devnet = "{chain_id}"', txt)
with open(path, "w") as f:
    f.write(txt)
PY

# Always clear ephemeral Pub.devnet.toml before re-publishing a fresh package version
rm -f "${MOVE_DIR}/Pub.devnet.toml" "${MOVE_DIR}/Move.lock"

echo "[2/4] Checking devnet SUI gas balance..."
GAS_COUNT="$(sui client gas --json | python3 -c 'import json,sys; print(len(json.load(sys.stdin)))')"
if [[ "$GAS_COUNT" -eq 0 ]]; then
  echo "  -> No gas coins found; requesting devnet faucet..."
  sui client faucet
  for _ in {1..20}; do
    sleep 2
    GAS_COUNT="$(sui client gas --json | python3 -c 'import json,sys; print(len(json.load(sys.stdin)))')"
    if [[ "$GAS_COUNT" -gt 0 ]]; then
      break
    fi
  done
  if [[ "$GAS_COUNT" -eq 0 ]]; then
    echo "ERROR: Devnet faucet did not deliver gas coins in time." >&2
    exit 1
  fi
fi

echo "[3/4] Publishing Move package to devnet..."
PUBLISH_JSON="$(cd "$MOVE_DIR" && sui client test-publish --build-env devnet --pubfile-path Pub.devnet.toml --json)"

echo "[4/4] Updating src/lib/deployed.json..."
python3 - "$DEPLOYED_JSON" <<PY
import json, sys

raw = """${PUBLISH_JSON}"""
# sui client test-publish --json may print build logs before the JSON object
start = raw.find("{")
if start == -1:
    print("ERROR: Could not find JSON output from sui client test-publish", file=sys.stderr)
    sys.exit(1)
data = json.loads(raw[start:])

pkg_id = None
global_reg = None
verifier_cfg = None
prover_pool = None
xdr_cfg = None

for ch in data.get("objectChanges", []):
    if ch.get("type") == "published":
        pkg_id = ch.get("packageId")
    elif ch.get("type") == "created":
        otype = ch.get("objectType", "")
        oid = ch.get("objectId")
        if otype.endswith("::registry::GlobalRegistry"):
            global_reg = oid
        elif otype.endswith("::verifier::VerifierConfig"):
            verifier_cfg = oid
        elif otype.endswith("::org::SharedProverPool"):
            prover_pool = oid
        elif otype.endswith("::config::XDRConfig"):
            xdr_cfg = oid

out = {
    "network": "devnet",
    "packageId": pkg_id,
    "globalRegistryId": global_reg,
    "verifierConfigId": verifier_cfg,
    "sharedProverPoolId": prover_pool,
    "xdrConfigId": xdr_cfg,
}

missing = [k for k, v in out.items() if not v]
if missing:
    print(f"ERROR: Missing expected published IDs: {missing}", file=sys.stderr)
    sys.exit(1)

with open(sys.argv[1], "w") as f:
    json.dump(out, f, indent=2)
    f.write("\n")

print(json.dumps(out, indent=2))
PY

echo "Done! Updated ${DEPLOYED_JSON}"
