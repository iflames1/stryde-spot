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

## Follow-up — evidence is only for link-checked conditions (2026-12-02)

A submission asks for evidence only where a check reads a link. Manual
conditions are decided from the submission itself, so the form now shows
"What you did" + optional "Details" and no evidence inputs.

- `verification::params::requires_evidence(provider, method)` is the single
  source (GitHub `pr_*` / `issue_*`). Exposed on `RequirementView` as
  `requires_evidence`, and used by both the submission form and the API's
  coverage check, so they cannot disagree.
- `assert_evidence_covers_requirements` now only demands evidence for those
  conditions; the refusal names the condition summaries instead of methods.
- Tests: `params` unit test for the predicate; integration tests
  `a_manual_submission_needs_no_evidence` and
  `a_link_checked_submission_without_evidence_is_refused` (the fixture now
  creates a Stryde from a supplied requirement and derives `operator_may_pay`
  from `review_mode` when funding).

## Follow-up — compact review queue and a quieter escrow card (2026-12-02)

- `stryde-submissions.tsx` renders each delivery as a two-line card (revision,
  status, handle/time, clamped summary) with **Reject** and **Open**. The whole
  card opens a dialog holding the full detail plus **Reject / Approve and pay**;
  Reject on the card opens that dialog with the reason field already shown.
  The dialog reads the submission from the refreshed query, so a decision is
  visible in place. Approving opens the wallet modal when no wallet is
  connected; the payout still comes from the funder/operator wallet.
- `stryde-escrow.tsx` no longer renders **Connect wallet**: funding and refund
  already connect on demand, and a contributor connects the payout wallet in
  the submission prerequisites. Refund opens the wallet modal when no wallet is
  connected, because only the funding wallet may refund.

## Follow-up — a one-row queue and contained prose (2026-12-02)

- `SubmissionCard` is now a single row filling the column: revision, status and
  handle/time above a one-line summary on the left, **Reject** / **Open**
  vertically centred on the right. The list is a `grid gap-3`, so every card has
  the same width as the other sections on the Stryde page.
- The review dialog (`sm:max-w-3xl`) labels the parts it now stacks: **What you
  did** (plain text, line breaks preserved), **Details** (Markdown), **Evidence**,
  then the verification report and the decisions.
- `Collapsible` measures `scrollHeight` against `clientHeight` with a
  `ResizeObserver` and only shows **Read more** when the content actually
  overflows; collapsed content gets a CSS mask fade. Verified in a browser
  against the dev database: the card click, the card Reject (reason field open),
  the dialog, and Read more/Show less.

