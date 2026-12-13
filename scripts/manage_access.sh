#!/usr/bin/env bash
set -euo pipefail

# Manage allowlisted wallet addresses in Thorium's on-chain AccessRegistry (Sui testnet).
# Usage:
#   ./scripts/manage_access.sh list
#   ./scripts/manage_access.sh add 0xADDRESS
#   ./scripts/manage_access.sh remove 0xADDRESS

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEPLOYED_JSON="$ROOT_DIR/src/lib/deployed.json"

CMD="${1:-}"
ADDR="${2:-}"

if [[ ! -f "$DEPLOYED_JSON" ]]; then
  echo "Error: $DEPLOYED_JSON not found. Run ./scripts/deploy_testnet.sh first." >&2
  exit 1
fi

PACKAGE_ID=$(jq -r '.packageId' "$DEPLOYED_JSON")
ACCESS_REGISTRY_ID=$(jq -r '.accessRegistryId' "$DEPLOYED_JSON")
ACCESS_ADMIN_CAP_ID=$(jq -r '.accessAdminCapId' "$DEPLOYED_JSON")

if [[ -z "$ACCESS_REGISTRY_ID" || "$ACCESS_REGISTRY_ID" == "null" ]]; then
  echo "Error: accessRegistryId missing in $DEPLOYED_JSON. Run ./scripts/deploy_testnet.sh first." >&2
  exit 1
fi

sui client switch --env testnet >/dev/null

case "$CMD" in
  list)
    sui client object "$ACCESS_REGISTRY_ID" --json | jq '{admin: (.content.admin // .content.fields.admin), allowed_addresses: (.content.allowed_addresses.contents // .content.fields.allowed_addresses.fields.contents)}'
    ;;
  add)
    if [[ -z "$ADDR" ]]; then
      echo "Usage: $0 add <0xADDRESS>" >&2
      exit 1
    fi
    sui client call \
      --package "$PACKAGE_ID" \
      --module access \
      --function add_address \
      --args "$ACCESS_REGISTRY_ID" "$ACCESS_ADMIN_CAP_ID" "$ADDR" \
      --gas-budget 10000000
    ;;
  remove)
    if [[ -z "$ADDR" ]]; then
      echo "Usage: $0 remove <0xADDRESS>" >&2
      exit 1
    fi
    sui client call \
      --package "$PACKAGE_ID" \
      --module access \
      --function remove_address \
      --args "$ACCESS_REGISTRY_ID" "$ACCESS_ADMIN_CAP_ID" "$ADDR" \
      --gas-budget 10000000
    ;;
  *)
    echo "Usage: $0 {list | add <0xADDRESS> | remove <0xADDRESS>}" >&2
    exit 1
    ;;
esac
