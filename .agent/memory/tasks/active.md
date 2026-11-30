# Active task — v2 escrow rewrite (multi-place, funded at posting)

Updated 2026-11-30. Status: implemented and verified end to end, including one
real-chain run on QDay Aevum Testnet.

## What changed

1. **Contract v2** (`contracts/src/StrydeEscrow.sol`): `fundTask(taskId,
   amountPerSlot, slots, operatorMayPay)`, `paySlot(taskId, slotIndex,
   contributor, evidenceHash)`, `refundTask`, `getTask`, `getSlot`. An immutable
   `operator` may pay only tasks that opted in. 28 Foundry tests.
2. **Deployed** at `0xc9af3bb931ecd5e95426a817546983c6cbc12bb0` (operator =
   deployer = the `PRIVATE_KEY_EVM` wallet). `.env` points at it.
3. **Schema** (`0010_multislot.sql`): deletes v1 rows, drops
   `applications`/`assignments`, adds `review_mode`, `escrow_slots`, and the five
   Stryde states.
4. **Domain**: five-state lifecycle; `RewardAsset` still `erc20`; submissions own
   per-contributor progress; `review_mode` replaces `application_mode`.
5. **Escrow service**: prepare is part of creation; funding publishes; approval
   returns a `PayoutInstruction`; the worker holds the platform key and calls
   `paySlot` for automatic Strydes; refund cancels.
6. **Web**: create-and-fund in one flow with a wallet gate; evidence checklist
   per requirement; approve-and-pay with `paySlot`; live SSE updates; dashboard
   keyed on submissions.
7. **Docs and memory** rewritten; `scripts/seed-demo.sh` seeds funded-ready drafts.

## Verified

- `forge test` 28/28.
- `cargo fmt --check`, `cargo clippy --all-targets -D warnings`,
  `cargo test --all-targets` (352 unit + 7 integration).
- Web `format:check`, `lint`, `typecheck`, `build`.
- Real chain: created a $1 single-place Stryde, funded it with `cast`,
  confirmed funding (auto-opened), submitted with evidence, approved (received
  the `paySlot` instruction), paid on-chain, confirmed payout → escrow `settled`,
  Stryde `completed`, contributor balance +1 tUSD8, dashboard earnings `$1`.

## Open items

- Rotate `PRIVATE_KEY_EVM`: it was printed once in local tooling output.
- `PRIVATE_KEY_EVM` currently doubles as deployer and operator; a separate
  operator key is the better production shape.
- No automated test for the automatic-review worker path (needs a passing
  verification provider); covered by code review only.
- `/me/work` and `/me/applications` are gone; the account menu was updated to
  point at `/me`.
