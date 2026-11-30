#!/usr/bin/env bash
#
# Check everything a deploy needs before it spends gas, so a mismatch is a
# message rather than a reverted transaction at the end of a wallet prompt.
#
#   ./script/preflight.sh <deployer-address>
#
# Nothing here is secret: it reads public state from the RPC.

set -euo pipefail

RPC="${AEVUM_RPC_URL:-https://rpc-test.qday.info}"
EXPECTED_CHAIN_ID=44005
TUSD8="${TUSD8_ADDRESS:-0x456569838f1d43009A91ebA4263147Afd7233483}"
MIN_GAS_WEI="${MIN_GAS_WEI:-500000000000000}" # 0.0005 tQDAY

fail() {
    printf '  ✗ %s\n' "$1" >&2
    exit 1
}

pass() {
    printf '  ✓ %s\n' "$1"
}

command -v cast >/dev/null 2>&1 || fail "cast is not on PATH. Install Foundry: curl -sSL https://foundry.paradigm.xyz | bash && foundryup"

WALLET="${1:-}"
[ -n "$WALLET" ] || fail "usage: ./script/preflight.sh <deployer-address>"

echo "Preflight for $WALLET"
echo "  RPC: $RPC"

CHAIN_ID=$(cast chain-id --rpc-url "$RPC" 2>/dev/null) || fail "cannot reach $RPC"
[ "$CHAIN_ID" = "$EXPECTED_CHAIN_ID" ] || fail "RPC reports chain $CHAIN_ID, expected $EXPECTED_CHAIN_ID"
pass "chain id is $CHAIN_ID"

BALANCE_WEI=$(cast balance "$WALLET" --rpc-url "$RPC" 2>/dev/null) || fail "cannot read the wallet balance"
BALANCE=$(cast balance "$WALLET" --rpc-url "$RPC" --ether 2>/dev/null | sed 's/0*$//; s/\.$//')

if [ "$BALANCE_WEI" -lt "$MIN_GAS_WEI" ]; then
    fail "wallet holds $BALANCE tQDAY, which is not enough for deployment gas. Claim at https://faucet.qday.info/en"
fi
pass "wallet holds $BALANCE tQDAY for gas"

# The single most expensive way to get this wrong: every transaction reverts with
# "invalid opcode: MCOPY" and the receipt has no revert reason to read. The target
# chain is Shanghai; a Cancun build is rejected at compile-to-deploy time here.
ARTIFACT="out/StrydeEscrow.sol/StrydeEscrow.json"
if [ -f "$ARTIFACT" ]; then
    CODE=$(python3 -c "import json,sys;print(json.load(open('$ARTIFACT'))['deployedBytecode']['object'])" 2>/dev/null || true)
    if [ -n "$CODE" ]; then
        if cast disassemble "$CODE" 2>/dev/null | grep -qw MCOPY; then
            fail "the compiled escrow contains MCOPY, which this chain cannot execute. Run ./script/check-evm-version.sh"
        fi
        pass "compiled escrow targets an opcode set this chain can run"
    fi
else
    echo "  · no build in out/ — run forge build first to have its opcodes checked"
fi

DECIMALS=$(cast call "$TUSD8" "decimals()(uint8)" --rpc-url "$RPC" 2>/dev/null) || fail "cannot read decimals() from $TUSD8 — is this the right token for this network?"
[ "$DECIMALS" = "6" ] || fail "tUSD8 reports $DECIMALS decimals, expected 6 — amounts would be off by orders of magnitude"
pass "tUSD8 at $TUSD8 reports 6 decimals"

# The escrow holds the token; the deployer does not need any to deploy, but a
# funder does. Report it so the next step is not a surprise.
# `cast call` annotates large integers ("5000000 [5e6]"), which is not a number
# to bash; take the first field.
TOKEN_BALANCE=$(cast call "$TUSD8" "balanceOf(address)(uint256)" "$WALLET" --rpc-url "$RPC" 2>/dev/null | awk '{print $1}' || echo 0)
case "$TOKEN_BALANCE" in ''|*[!0-9]*) TOKEN_BALANCE=0 ;; esac
if [ "$TOKEN_BALANCE" = "0" ]; then
    echo "  · this wallet holds no tUSD8; it can deploy but not fund an escrow"
else
    pass "wallet holds $((TOKEN_BALANCE / 1000000)).$((TOKEN_BALANCE % 1000000 / 100000)) tUSD8"
fi

# The operator is the wallet that may settle automatic Strydes. It defaults to
# the deployer; a separate one is the better production shape, so name it here.
echo "  . operator defaults to the deployer ($WALLET); set OPERATOR_ADDRESS to split them."

echo
echo "Ready. Deploy with:"
echo "  forge script script/Deploy.s.sol:Deploy \\"
echo "    --rpc-url $RPC \\"
echo "    --non-interactive --broadcast --silent"
