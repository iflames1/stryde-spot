# Active task — product refactor toward launch + hackathon

Updated 2026-11-29. Status: first vertical slice complete and verified.

## Done in this pass

1. **Memory created** at `.agent/memory/` (project, architecture, conventions,
   lessons).
2. **Branding and positioning**
   - Removed BOT Chain / "ecosystem work" language from web copy, metadata, the
     OG image, the footer, the API chain list and the docs.
   - `SUPPORTED_CHAINS` now contains only QDay Aevum Testnet (44005); the wallet
     config declares one network and the UI has no network selector.
   - The `botchain` verification provider is renamed to `chain` (migration
     `0008_chain_provider.sql`).
3. **Reward presentation**
   - The create form has one `$` field; an empty value means unpaid. Dollars are
     parsed to exact minor units (`format.dollarsToMinorUnits`).
   - The API renders money as `$500` / `$125.50` in listings, activity and the
     escrow panel; the token stays internal to settlement.
4. **Rich submissions**
   - `components/markdown/markdown-editor.tsx`: Markdown editor with formatting
     toolbar, Write/Preview, keyboard shortcuts, character count.
   - `components/markdown/markdown.tsx`: react-markdown + remark-gfm with
     `skipHtml` (no stored XSS) and safe link handling.
   - The submit dialog autosaves to `sessionStorage` per Stryde, restores on
     reopen, and offers explicit discard.
   - Reviewer view renders the Markdown via `.markdown-body` styles.
5. **Landing page** rewritten around the two audiences, real listings, plain
   payment explanation, no crypto jargon.
6. **Navigation** consolidated into `lib/navigation.ts`, shared by the public
   header, workspace header and mobile sheet; "Overview" is exact-match.
7. **Bug fixes**
   - Timeline was requested by short path and 400'd; now uses the Stryde id.
   - Submissions list was not invalidated after sending a revision.
8. **Docs** refreshed (README product-first, docs index, demo script, overview,
   architecture references) and `.agent/memory/` added.

## Verification evidence

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --all-targets` — all pass (397 lib + 33 engine + 15 contract +
  13 escrow + 13 submissions + 13 verification).
- `bun run format:check`, `bun run lint`, `bun run typecheck`,
  `bun run build` — all pass.
- Browser walkthrough against a live API/Postgres: landing page, create form
  (enter `$125.50`, stored as `125500000`), publish, claim, start,
  Markdown draft restore across reload, submit, reviewer Markdown view.
- XSS probe: submission containing `<script>` and `<img onerror>` rendered with
  zero script/img nodes and no dialog.
- Mobile 390px: no horizontal overflow.

## Review follow-ups (fixed)

1. **A row with a retired reward network is editable again.** `merge` used to
   re-resolve the whole reward on every PATCH, so a legacy row on chain 677/968
   failed even for a title or requirement change. It now re-resolves only when
   the request touches a reward field, and copies the stored reward otherwise.
   Tests: `renaming_a_stryde_keeps_a_reward_on_a_retired_network`,
   `changing_a_reward_on_a_retired_network_still_has_to_move_it`.
   Verified through the API: a draft with native/968 accepts a title edit and a
   requirements edit (200, reward preserved) while a reward edit is refused
   (422) — published rows remain immutable by the state machine, as designed.
2. **The submit dialog cannot carry a draft across Strydes.** `StrydeDetail` is
   keyed by path and `SubmitWorkForm` by Stryde id, so a cached page or a route
   change starts a fresh mount and reads that Stryde's own draft.
3. **A decimal comma is refused, not reinterpreted.** `dollarsToMinorUnits`
   accepts a comma only as a grouping separator (`1,234.56`), so `500,00` and
   `1,5` return `null` instead of becoming 100x the intended amount.

## This pass (UI/UX, docs, git)

- **Navigation** rebuilt as two levels: primary destinations that signing in
  only ever adds to (Find Strydes, Projects, then Your Strydes and
  Organizations), and
  a context bar inside `/o/...` that names the organization, the project, and
  the tabs of whichever level you are in. One header replaces the public and
  workspace pair; the mobile bar carries the same primary list. The workspace
  header, the mobile sheet and the sheet primitive are gone.
- **Cards and listings** rebuilt: org mark, reward as the second-largest element,
  one meta row, no hover lift or accent hairline. New `PageHeader`, `OrgMark`.
  Discovery opens on open work, type is a chip row, results show a count.
- **Dead links fixed**: `HeldWork` and `/me/applications` now return the Stryde's
  short path (and title, org, reward), so dashboard links resolve.
- **Docs** reduced from 38 files / ~4.4k lines to 7 files / ~1.1k lines plus
  `contracts/README.md`. `apps/web/README.md` and `CLAUDE.md` removed; their one
  load-bearing rule is in `docs/architecture.md`.
- **Demo data**: `scripts/seed-demo.sh` with a `reset` that backs up, truncates
  and seeds two organizations and eight Strydes. The local database was reset
  (backups in `/tmp/strydespot-*.dump`).
- **Git**: work now lives on `refactor/product-experience`, committed in
  coherent Conventional Commits rather than one working tree.

## Onboarding (this pass)

- `/welcome` asks one question — find work or publish work — and stores the
  answer (`strydespot:intent`). A contributor is never routed to an organization.
- `/me` redirects a fresh account to `/welcome`, and shows `GettingStarted`
  while the account has no organizations, applications or held work.
- An organization shows a setup strip (create a project → post a Stryde → fund
  it) while it has no work of its own.
- Progress is derived from queries, never stored. Only the intent and a
  "welcome seen" flag are in localStorage, read through `useSyncExternalStore`
  so the server and first client render agree.

## Still open

- Full onboarding pass (first-run guidance, contributor-specific landing after
  sign-up) is not done; current flows work but are not guided.
- Escrow settlement was not exercised end-to-end in the browser (the QA Stryde
  was never funded); API escrow tests pass.
- `forge` is not installed in this environment, so contract formatting/tests
  were not run.
- Pre-existing dev database contains thousands of integration-test rows.

## Notes / risks

- Keep the backend `RewardAsset` enum (native/erc20/fiat) for compatibility;
  the UI only creates `none` or `erc20` on 44005.
- Markdown rendering must never enable raw HTML.
