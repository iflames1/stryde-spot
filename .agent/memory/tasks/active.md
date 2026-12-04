# Active task — fix Google sign-in redirect (browser shows the session JSON)

Updated 2026-12-03. Status: implemented and verified.

## Diagnosis

`GET /api/v1/auth/google/callback` completed the flow correctly (session issued,
refresh cookie set) but responded with the `SessionResponse` JSON body, so the
browser rendered raw JSON. There was no web-side landing route, and the API
handler never sent the browser back to the web app; the flow's `return_to` was
dropped (`let (identity, _return_to) = …complete(…)`).

## What changed

1. **API** (`apps/api/src/modules/auth/http.rs`): `google_callback` now answers
   a browser navigation with a 303 `Redirect` to
   `{web_url}/auth/google/callback` instead of JSON. The refresh cookie is set
   on the way through (unchanged). `AuthService::google_callback` now returns
   `(AuthenticatedSession, Option<String>)` so the stored `return_to` from the
   start of the flow survives to the redirect (`service.rs`); the callback query
   string is never trusted for navigation direction. Failure redirects to
   `…?error=1&reason={code}:{detail}`.
2. **Web** (`apps/web/app/(public)/auth/google/callback/`): a small landing page
   (`page.tsx` wrapped in `Suspense` + `google-callback.tsx`) that restores the
   session with one `auth.refresh()` call (exchanging the cookie the API just
   set), then `router.replace(returnTo ?? "/dashboard")`. The access token never
   appears in a URL, preserving the design rule that it lives only in memory.
   Error and empty-cookie cases land back on sign-in with a plain message.
3. `google.rs::urlencode` made `pub` for reuse (same helper the connections
   module exposes via `oauth.rs`).

## Design notes

- Concurrent refresh: the callback page's `auth.refresh()` may race the global
  `SessionBootstrap` refresh in `providers.tsx`. The server's 30-second
  `REFRESH_GRACE` benign-retry path (rotated token replayed within grace
  continues from the live family session) makes this safe.
- `return_to` is the value stored at flow start; Google does not echo it, and
  the callback query string is ignored for navigation to avoid an open-redirect
  vector at an API URL. The web component additionally refuses `//` and `\`
  values defensively.

## Verified

- API: `cargo fmt --check` clean, `cargo clippy --all-targets` 0 warnings,
  `cargo test --all-targets`: 364 unit + 22 integration passed. New tests cover
  `success_target` (with/without/blank `return_to`) and `failure_target`
  URL-encoding.
- Web: `prettier --check`, `tsc --noEmit`, `eslint`, and `next build` all clean;
  `/auth/google/callback` renders as a static route.
- Not run: end-to-end browser pass through Google (requires the local API +
  web servers and Google credentials, both currently offline).

----
# Active task — v2 escrow rewrite (multi-place, funded at posting)

Updated 2026-12-02. Status: implemented and verified end to end, including one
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

- `stryde-submissions.tsx` renders each delivery as a compact card (status,
  handle/time, clamped summary) with **Reject** and **Open**. The whole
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

## Follow-up — linking GitHub and final submissions (2026-12-02)

Status: implementation, read-only review, focused checks, and final diff
inspection complete.

- GitHub checks now expose scope identifiers on requirement views. When OAuth
  is configured, a contributor must have an active connection with the needed
  scopes before submitting; the API repeats the check. Current GitHub checks
  support public repositories only.
- Automatic checks remain queued after submission. The worker locks a pending
  submission during evaluation and skips stale jobs once a decision has closed
  it. Reverification uses the contributor's connection.
- Rejections are final, enforced by the service and a unique database index.
  Completion rejects remaining submissions in the same transaction, attributed
  to the Stryde Bot reviewer agent.
- Submission and dashboard views no longer expose revision numbers; escrow
  evidence hashing now uses v3 without a revision field.
- Updated OAuth setup instructions and `.env.example`; actual `.env` secrets
  were not changed. The development migration 0011 was applied as approved.
- The read-only review caught and the implementation fixed two UX mismatches:
  the submit action now stays unavailable after any prior submission, and
  rejection copy explains the decision instead of implying another attempt.
  Requirements also show an inline connect action to signed-in users with no
  linked accounts and explain when the provider is unavailable.
- Verification: `cargo test --all-targets` (358 unit + 11 integration passed),
  `cargo clippy --all-targets -- -D warnings`, Rust formatting, web Prettier,
  ESLint, TypeScript, production build, and the Next route compile check passed.
- Browser smoke check reached `/strydes`; no authenticated account was
  available to exercise the GitHub submission dialog. Browser console showed
  two anonymous `/auth/refresh` 401s; Next runtime diagnostics were otherwise
  clear.

## Follow-up — profile, password, and participation UX (2026-12-03)

Status: implemented and verified on `feat/profile-ux-password-participation`.
The user authorized a local merge into `dev`; no remote push was made.

- Updated the public `/u/{username}` profile for mobile, with GitHub and X brand
  marks, and added a same-page profile editor. Settings now includes password
  setup and change flows; adding requires a verified email, and changing
  requires the current password.
- Migration 0016 permits a verified email to have both Google and password
  identities. Password login, reset, and account identity removal now serialize
  through the user row so password changes cannot race session issuance and
  concurrent removals cannot remove every sign-in method.
- Participation review has Pending, Approved, and Rejected tabs, contributor
  profile links and avatars, re-request after rejection, and approval of
  rejected requests. The Stryde live-update fingerprint includes participation
  changes. Approval now checks the Stryde is open and has remaining capacity
  while holding its row lock.
- A read-only review found the login/reset race, last-method removal race, and
  approval-after-close/full cases. The fixes add regression coverage for
  concurrent identity removal, paused/full approval, and old/new password
  login behavior.
- Applied pending migrations 0015 and 0016 to the configured development
  database. API verification passed: formatting, 360 unit tests, 22 integration
  tests, and clippy. Web formatting, lint, typecheck, and production build
  passed.
- A mocked profile was visually checked at 390px with no horizontal overflow.
  An authenticated browser session was unavailable for verifying the Settings
  password form.

## Follow-up — payout recovery and migration safety (2026-12-02)

- Diagnosed the reported payout failure: migration 0010's `escrow_slots_paid_complete`
  check required `tx_hash IS NULL` while a slot was reserved, but the automatic
  worker persisted a transaction hash before confirming payment. That made the
  database write fail after the chain broadcast; the old combined verification
  job then retried against an already-approved submission and skipped it.
- Migration 0012 allows a reserved slot to hold a pending transaction and adds
  `signed_transaction`. The worker now calculates and stores the signed payload
  and its transaction hash before broadcast, and rebroadcasts that same payload
  on retries. The contributor payout retry continues to requeue the independent
  payout job.
- Follow-up review found that different payout jobs in multiple worker instances
  could still select the same operator nonce. Migration 0013 adds a durable
  per-chain/operator nonce counter; transaction-scoped PostgreSQL advisory locks
  serialize allocation, and the counter + signed transaction persist atomically.
- GitHub secondary rate limits are retryable when indicated by `Retry-After` or
  the response body. Other ambiguous 403s remain inconclusive, and 401 responses
  explicitly ask the user to reconnect rather than suggesting a private repo.
- `cargo run -- migrate` refuses to apply destructive migration 0011 in
  production unless `ALLOW_DESTRUCTIVE_SUBMISSION_MIGRATION=true` is explicitly
  set. Production API startup continues to leave migration application manual.
- GitHub repository checks now treat non-rate-limited 403 responses as
  inconclusive provider/access failures, not definitive private repositories.
- Applied migrations 0012 and 0013 to the local development database.
  `a_reserved_slot_can_store_a_pending_signed_transaction` verifies the pending
  transaction state; `operator_nonce_reservations_advance_past_pending_transactions`
  verifies concurrent worker reservations against PostgreSQL.
- Final API validation: `cargo fmt --check`, `cargo check --all-targets`,
  `cargo clippy --all-targets -- -D warnings`, and `cargo test --all-targets`
  passed (358 unit tests and 14 integration tests). The full browser-authenticated
  flow remains unverified because no authenticated browser session/API was
  available.

## Follow-up — funder-address payout revert (2026-12-03)

- Diagnosed the latest automatic payout failure by simulating the exact pending
  `paySlot` call. The revert selector matched `ContributorCannotBeFunder()`;
  the contributor wallet stored in the reserved slot was the same address as
  the task funder. The slot had no transaction hash or signed transaction, so
  no payment was broadcast.
- New approvals now choose the contributor's preferred linked wallet unless it
  equals the funder, then use another linked wallet. If none exists, approval
  returns an actionable `payout_wallet_invalid` error.
- An existing reserved slot with this mismatch can be redirected only while no
  transaction hash or signed payload exists. Already-prepared transactions are
  left untouched.
- Added integration coverage for the no-alternate-wallet guard, selection of an
  alternate wallet, and repair of the unbroadcast reserved slot.
- Verification: `cargo fmt --check`, `cargo test --all-targets` (358 unit and 16
  integration tests), `cargo clippy --all-targets -- -D warnings`, and
  `git diff --check` passed. The full escrow integration suite passed again after
  adding the signed-slot immutability assertion. Scoped read-only review found no
  material issues.
- To recover this payout after deploying the change, link another wallet to the
  contributor account and use **Retry payout**. The current failed payout has
  no signed/broadcast transaction, so the reserved slot can be safely redirected.

## Follow-up — application modes and contributor profiles (2026-12-03)

Status: implementation is committed on `feat/application-modes-and-contributor-profile`;
local merge into `dev` is authorized. No remote push has been made.

- Removed Milestone as a Stryde kind and added a forward migration that deletes
  any existing Milestone Strydes. Added open, approval-required, and invite-only
  modes; invite-only is marked coming soon. Participation requests are checked
  server-side before submissions, and cards/details identify the mode.
- Added public contributor portfolios at `/u/{username}` with profile editing,
  links, skills, stats, and contribution history. Moved account settings to
  `/settings`, removed the dedicated `/me` page without a redirect, and removed
  profile editing from settings.
- Added profile-data constraints in migration 0015. Migration 0014 applied
  locally earlier; 0015 could not be applied because the configured DB timed out.
- Read-only review found creators could submit to their own Strydes. Added a
  server-side conflict check and an integration test for this case.
- Verified web formatting, lint, typecheck, and production build; Rust format,
  clippy, and integration-test compilation pass. Runtime integration tests
  could not connect to PostgreSQL (`PoolTimedOut`). Browser checks confirmed
  `/me` returns 404 and `/settings` redirects signed-out visitors to sign-in;
  profile data could not be verified because the local API was unavailable.


## Follow-up — email delivery via Resend (2026-12-03)

Status: committed on `feat/email-delivery-resend` and merged into `dev` via
PR #26 on 2026-12-04 (merge commit `400de67`). Local `dev` fast-forwarded.

- Added `EmailProvider::Resend` and `EMAIL_RESEND_API_KEY`; implemented
  `ResendEmailSender` (resend-rs 0.39) in `platform/email.rs`, wired into
  `build_sender`, with a boot-time `health()` that treats Resend's
  `restricted_api_key` 401 on a read probe as healthy (send-only keys cannot
  read; the real send proves the key).
- `serve` and `worker` now call the sender's `health()` at boot (skipped for
  `log`), so a bad key stops the process at startup.
- New transactional templates: submission_paid, stryde_completed,
  participation_accepted/rejected, submission_rejected,
  submission_closed_on_completion. All enqueued **inside the same DB
  transaction** as the state change via `workers::enqueue_email`, and only to
  users with a verified primary email (`users::repo::verified_email_of`).
- Hooks: escrow `confirm_payout` (paid → contributor; completion → funder),
  `reconcile` (completion → funder), submissions `decide_participation`
  (accepted/rejected → requester), `reject` (rejected → contributor),
  `close_pending_for_completion` (closure → unselected contributor).
- `EscrowService`, `SubmissionService`, `StrydeService` gained a `web_url`
  field (links in emails); bootstrap and tests updated.
- Verified: 371 lib tests + 22 integration tests pass, fmt + clippy clean,
  `check-config` prints resend in production, missing key rejected in
  production, and a live Resend send from `strydespot.hiflames.dev` succeeded.
- `.env` (git-ignored) now has `EMAIL_PROVIDER=log` (dev default) with the
  working `EMAIL_RESEND_API_KEY`; switch to `resend` to send real mail.
