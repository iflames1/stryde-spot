# Conventions (verified)

## Repository

- Git: work on `dev`; Conventional Commits (`fix:`, `feat:`, `refactor:`,
  `docs:`). Do not rewrite shared history.
- No `.github/instructions`; engineering instructions live in the harness config.

## Web

- TypeScript strict; `@/*` path alias to `apps/web`.
- Formatting: Prettier in `apps/web/.prettierrc` — tabWidth 4, no semicolons,
  double quotes, printWidth 80, tailwindcss plugin. Run `bun run format` after
  editing or match the surrounding file exactly.
- Lint: `bun run lint` (eslint-config-next).
- Components: function declarations, named exports, `"use client"` only when the
  component needs state/effects/browser APIs.
- Comments explain *why*, never restate *what*. The existing codebase comments
  decisions; match that voice or omit the comment.
- Server data through TanStack Query hooks; do not copy server state into
  Zustand.
- Wording: one vocabulary source (`lib/vocabulary.ts`, `lib/format.ts`,
  `lib/status.ts`). Do not hard-code a status label in a component.
- Navigation goes through `lib/navigation.ts`. Do not build a nav list inside a
  component; two lists is how the header and the mobile menu start disagreeing.
  The primary list is short on purpose: Strydes for everybody, plus Dashboard
  once signed in. Projects, Your Strydes and Organizations come from
  `secondaryNavigation()` and render in the account menu.
- The noun is **Stryde**, never "work" or "opportunity", in product copy:
  "Strydes" (nav), "Your Strydes", "Post a Stryde", "Open Strydes". "Opportunity"
  is allowed only in the positioning line. Keeping the brand noun in navigation
  and CTAs is what makes the product feel like itself.
- Accessibility: real `<button>`/`<a>` elements, labelled inputs, visible focus,
  `aria-current` for active nav, no colour-only meaning.
- Page width is one decision, in `components/layout/page-container.tsx`: `wide`
  (`max-w-6xl`) for surfaces you scan, `form` (`max-w-3xl`) for a single column of
  fields or prose. Do not hand-roll `mx-auto max-w-*` in a page.

## API (Rust)

- Rust edition 2024, `cargo fmt` defaults, clippy-clean.
- Module anatomy: `http.rs` routes and request/response types, `service.rs`
  policy and orchestration, `repo.rs` SQL only.
- Authorization through `authz` actions/policies; never hand-roll an owner check
  in a handler.
- Validation messages are written for a person and are surfaced verbatim by the
  client.
- Database constraints mirror service validation (`CHECK` constraints).
- Tests are behaviour-named sentences (e.g.
  `a_revision_cannot_be_decided_twice`).

## Contracts

- Foundry (`forge test`). Solidity version pinned in `foundry.toml`.
- Never treat a client success message as payment proof; verify receipts/events.

## Verification commands

```
cd apps/web    && bun run typecheck && bun run lint && bun run build
cd apps/api    && cargo test --all-targets
cd contracts   && forge test
```
