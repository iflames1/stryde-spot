# StrydeEscrow

Conditional, multi-place payment for a StrydeSpot task, denominated in one
ERC-20 (tUSD8 on QDay Aevum Testnet, chain 44005, six decimals).

A task is funded once for `slots` places at `amountPerSlot` each. Every place is
paid independently, and paying a place is the same action as anchoring the
evidence that won it.

```
None ──fund──► Funded ──paySlot (× slots)──► Settled
                  └──────── refundTask ─────► Refunded
```

## Api

| Function | Caller | Does |
| :--- | :--- | :--- |
| `fundTask(bytes32 taskId, uint256 amountPerSlot, uint32 slots, bool operatorMayPay)` | funder | Locks `amountPerSlot * slots` |
| `paySlot(bytes32 taskId, uint32 slotIndex, address contributor, bytes32 evidenceHash)` | funder, or the operator when opted in | Pays one place and records its evidence |
| `refundTask(bytes32 taskId)` | funder | Returns every unpaid place, only while nothing has been paid |
| `getTask(bytes32)` | anyone | `(funder, amountPerSlot, slots, paidSlots, operatorMayPay, status, fundedAt)` |
| `getSlot(bytes32, uint32)` | anyone | `(contributor, evidenceHash, paidAt)` |

Events: `TaskFunded(taskId, funder, amountPerSlot, slots, operatorMayPay)`,
`SlotPaid(taskId, slotIndex, contributor, evidenceHash, amount)`,
`TaskRefunded(taskId, funder, amount)`.

`MAX_SLOTS` is 32. A task id can be funded once; a place can be paid once.

## The operator

`operator` is immutable, set at deployment. It may call **only** `paySlot`, and
only for a task whose funder passed `operatorMayPay = true` at funding time. It
cannot refund, cannot change an amount, and cannot exceed the slot count. A
manual-review Stryde funds with `false`, so the platform key cannot move that
money even if the server is compromised. An automatic-review Stryde funds with
`true`, which is what lets the worker pay the first submission that passes.

## Deploy

The deployer needs tQDAY for gas, not tokens. The key comes from
`PRIVATE_KEY_EVM` (with or without a `0x` prefix); `OPERATOR_ADDRESS` overrides
the operator, which otherwise defaults to the deployer.

```bash
cd contracts
forge install foundry-rs/forge-std --no-git   # first time only
forge test

./script/preflight.sh <deployer-address>

forge script script/Deploy.s.sol:Deploy \
  --rpc-url "$ESCROW_RPC_URL" \
  --broadcast --silent
```

Then set the printed address in the API environment and restart it:

```dotenv
ESCROW_CONTRACT_ADDRESS=0x...
ESCROW_OPERATOR_PRIVATE_KEY=0x...   # aliases PRIVATE_KEY_EVM
ESCROW_AUTOPAY_ENABLED=true
```

The key is read by the **worker only**. The HTTP process never builds a signer,
which is what keeps a request handler unable to move money.

> **The build targets Shanghai.** QDay Aevum supports `PUSH0` but not Cancun's
> `MCOPY`. `evm_version` is pinned in `foundry.toml` and guarded by a test plus
> `script/preflight.sh`.

## Local run

```bash
anvil
forge script script/DeployLocal.s.sol:DeployLocal \
  --rpc-url http://127.0.0.1:8545 \
  --private-key $ANVIL_PRIVATE_KEY \
  --broadcast
```

## Security model

- **No platform key in the API process.** Only the worker holds one, and only
  behind `ESCROW_AUTOPAY_ENABLED`.
- **The operator's power is bounded on-chain**, by `operatorMayPay`, the fixed
  amount per place, the slot count, and the absence of any refund path.
- **Checks-effects-interactions and a reentrancy guard** on `paySlot` and
  `refundTask`; a hostile token cannot pay twice.
- **Fee-on-transfer tokens are refused**: the received amount must equal the
  funded amount.
- **No owner, no upgrade path, no rescue function.** The token and the operator
  are fixed at deployment.

## Tests

`forge test` covers funding, per-place payment, duplicate-place refusal, the
operator's limits, refunds, reentrancy, and the Shanghai opcode guard.
