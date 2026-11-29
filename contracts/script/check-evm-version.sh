#!/usr/bin/env bash
#
# Fail if the compiled escrow uses an opcode QDay Aevum cannot execute.
#
# The chain supports PUSH0 (Shanghai) but not Cancun. A Cancun build compiles and
# deploys cleanly, then reverts with "invalid opcode: MCOPY" inside the first
# function that copies memory — which is fundTask, because it encodes a call to
# the token. The receipt carries no revert reason, so this is worth catching
# before a wallet transaction discovers it.

set -euo pipefail

cd "$(dirname "$0")/.."

ARTIFACT="out/StrydeEscrow.sol/StrydeEscrow.json"

[ -f "$ARTIFACT" ] || {
    echo "No build found. Run: forge build" >&2
    exit 1
}

CODE=$(python3 -c "import json;print(json.load(open('$ARTIFACT'))['deployedBytecode']['object'])")

FORBIDDEN=$(cast disassemble "$CODE" | awk '{print $2}' | grep -E '^(MCOPY|TLOAD|TSTORE|BLOBHASH|BLOBBASEFEE)$' | sort -u || true)

if [ -n "$FORBIDDEN" ]; then
    echo "The compiled escrow uses opcodes this chain cannot run:" >&2
    echo "$FORBIDDEN" | sed 's/^/  - /' >&2
    echo >&2
    echo "Set evm_version = \"shanghai\" in foundry.toml and rebuild." >&2
    exit 1
fi

echo "OK: no post-Shanghai opcodes in the compiled escrow."
