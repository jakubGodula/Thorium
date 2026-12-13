#!/usr/bin/env bash
set -euo pipefail

# One-command Sui devnet publish + seed script for Thorium.
# Usage: ./scripts/deploy_devnet.sh

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MOVE_DIR="$ROOT_DIR/move"
DEPLOYED_JSON="$ROOT_DIR/src/lib/deployed.json"

if ! command -v sui >/dev/null 2>&1; then
  echo "Error: 'sui' CLI not found in PATH." >&2
  exit 1
fi

if ! command -v jq >/dev/null 2>&1; then
  echo "Error: 'jq' is required to parse sui client publish JSON output." >&2
  exit 1
fi

echo "Switching Sui client to devnet..."
sui client switch --env devnet

echo "Publishing Move package to devnet..."
rm -f "$MOVE_DIR/Pub.devnet.toml"
PUBLISH_JSON=$(sui client test-publish --build-env devnet --pubfile-path "$MOVE_DIR/Pub.devnet.toml" --gas-budget 100000000 --json "$MOVE_DIR")

PACKAGE_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.type == "published") | .packageId')
REGISTRY_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::registry::GlobalRegistry"))) | .objectId')
VERIFIER_CFG_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::verifier::VerifierConfig"))) | .objectId')
VERIFIER_CAP_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::verifier::VerifierAdminCap"))) | .objectId')
PROVER_POOL_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::org::SharedProverPool"))) | .objectId')

echo "Published Package:       $PACKAGE_ID"
echo "GlobalRegistry:          $REGISTRY_ID"
echo "VerifierConfig:          $VERIFIER_CFG_ID"
echo "VerifierAdminCap:        $VERIFIER_CAP_ID"
echo "SharedProverPool:        $PROVER_POOL_ID"

# Seed a sample behavior pattern
echo "Seeding initial BehaviorPattern (id=1)..."
sui client call \
  --package "$PACKAGE_ID" \
  --module registry \
  --function register_behavior \
  --args "$REGISTRY_ID" 1 "Unauthorized Outbound Exec" "Detects execve followed by outbound connect" 8 \
  --gas-budget 10000000 >/dev/null || true

# Write deployed IDs for the SvelteKit UI and agent/prover
cat > "$DEPLOYED_JSON" <<EOF
{
  "network": "devnet",
  "packageId": "$PACKAGE_ID",
  "globalRegistryId": "$REGISTRY_ID",
  "verifierConfigId": "$VERIFIER_CFG_ID",
  "sharedProverPoolId": "$PROVER_POOL_ID"
}
EOF

echo "Wrote deployed IDs to $DEPLOYED_JSON"

