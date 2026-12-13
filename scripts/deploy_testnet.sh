#!/usr/bin/env bash
set -euo pipefail

# One-command Sui testnet publish + allowlist + seed script for Thorium.
# Usage: ./scripts/deploy_testnet.sh [0xADDR1 0xADDR2 ...]
# The deployer wallet is automatically allowlisted in AccessRegistry::init.
# Any additional addresses passed as arguments are also added to AccessRegistry.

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

echo "Switching Sui client to testnet..."
sui client switch --env testnet

echo "Publishing Move package to testnet (auto-estimating gas via dry-run)..."
rm -f "$MOVE_DIR/Pub.testnet.toml"
if ! PUBLISH_JSON=$(sui client publish --json "$MOVE_DIR"); then
  echo "Error: sui client publish failed:" >&2
  echo "$PUBLISH_JSON" >&2
  exit 1
fi

STATUS=$(echo "$PUBLISH_JSON" | jq -r '.effects.status.status // "unknown"')
if [[ "$STATUS" != "success" ]]; then
  echo "Error: publish transaction status is '$STATUS':" >&2
  echo "$PUBLISH_JSON" | jq '.effects.status' >&2
  exit 1
fi

PACKAGE_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.type == "published") | .packageId')
ACCESS_REGISTRY_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::access::AccessRegistry"))) | .objectId')
ACCESS_ADMIN_CAP_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::access::AccessAdminCap"))) | .objectId')
REGISTRY_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::registry::GlobalRegistry"))) | .objectId')
VERIFIER_CFG_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::verifier::VerifierConfig"))) | .objectId')
VERIFIER_CAP_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::verifier::VerifierAdminCap"))) | .objectId')
PROVER_POOL_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::org::SharedProverPool"))) | .objectId')
XDR_CONFIG_ID=$(echo "$PUBLISH_JSON" | jq -r '.objectChanges[] | select(.objectType != null and (.objectType | endswith("::config::XDRConfig"))) | .objectId')

echo "Published Package:       $PACKAGE_ID"
echo "AccessRegistry:          $ACCESS_REGISTRY_ID"
echo "AccessAdminCap:          $ACCESS_ADMIN_CAP_ID"
echo "GlobalRegistry:          $REGISTRY_ID"
echo "VerifierConfig:          $VERIFIER_CFG_ID"
echo "VerifierAdminCap:        $VERIFIER_CAP_ID"
echo "SharedProverPool:        $PROVER_POOL_ID"
echo "XDRConfig:               $XDR_CONFIG_ID"

# Add any extra allowlisted addresses passed on the command line
for ADDR in "$@"; do
  echo "Allowlisting address $ADDR..."
  sui client call \
    --package "$PACKAGE_ID" \
    --module access \
    --function add_address \
    --args "$ACCESS_REGISTRY_ID" "$ACCESS_ADMIN_CAP_ID" "$ADDR" >/dev/null
done

# Seed a sample behavior pattern
echo "Seeding initial BehaviorPattern (id=1)..."
sui client call \
  --package "$PACKAGE_ID" \
  --module registry \
  --function register_behavior \
  --args "$ACCESS_REGISTRY_ID" "$REGISTRY_ID" 1 "Unauthorized Outbound Exec" "Detects execve followed by outbound connect" 8 >/dev/null || true

# Write deployed IDs for the SvelteKit UI and agent/prover
cat > "$DEPLOYED_JSON" <<EOF
{
  "network": "testnet",
  "packageId": "$PACKAGE_ID",
  "accessRegistryId": "$ACCESS_REGISTRY_ID",
  "accessAdminCapId": "$ACCESS_ADMIN_CAP_ID",
  "globalRegistryId": "$REGISTRY_ID",
  "verifierConfigId": "$VERIFIER_CFG_ID",
  "sharedProverPoolId": "$PROVER_POOL_ID",
  "xdrConfigId": "$XDR_CONFIG_ID"
}
EOF

echo "Wrote deployed IDs to $DEPLOYED_JSON"
