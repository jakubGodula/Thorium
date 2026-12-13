#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="${ROOT}/scripts/podman-shim:${PATH}"
export SP1_PROVER="${SP1_PROVER:-cpu}"
exec "${ROOT}/target/release/thorium-prover" --backend sp1-local "$@"
