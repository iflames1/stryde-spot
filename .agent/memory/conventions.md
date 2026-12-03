# Conventions (verified)

## Repository

- Git: work on a feature branch; Conventional Commits (`fix:`, `feat:`,
  `refactor:`, `docs:`). Do not rewrite shared history.

## Web

- TypeScript strict; `@/*` path alias to `apps/web`.
- Formatting: Prettier in `apps/web/.prettierrc` — tabWidth 4, no semicolons,
  double quotes, printWidth 80, tailwindcss plugin. Run `bun run format`.
- Lint: `bun run lint` (eslint-config-next).
- Components: function declarations, named exports, `"use client"` only when the
  component needs state/effects/browser APIs.
- Comments explain *why*, never restate *what*.
- Server data through TanStack Query; do not copy server state into Zustand.
- Wording: one vocabulary source (`lib/vocabulary.ts`, `lib/format.ts`,
  `lib/status.ts`). Do not hard-code a status label in a component.
- Navigation goes through `lib/navigation.ts`.
- The noun is **Stryde**: "Strydes", "Your Strydes", "Post a Stryde", "Open
  Strydes". Never "claim", "assign" or "apply" — people **submit**.
- Accessibility: real `<button>`/`<a>`, labelled inputs, visible focus,
  `aria-current`, no colour-only meaning.
- Page width comes from `components/layout/page-container.tsx`.
- A destructive or money-moving action confirms inline; the button says what it
  pays (`Approve and pay $500`).

## API (Rust)

- Rust edition 2024, `cargo fmt`, clippy-clean with `-D warnings`.
- Module anatomy: `http.rs` routes and DTOs, `service.rs` policy, `repo.rs` SQL.
- Authorization through `authz` actions/policies; never hand-roll an owner check.
- Validation messages are written for a person and surfaced verbatim.
- Database constraints mirror service validation.
- Tests are behaviour-named sentences
  (`a_second_place_is_paid_independently_and_completes_the_stryde_at_the_last`).
- One contributor submission per Stryde is final. Do not reintroduce revisions
  or allow a new submission after rejection without an explicit product change.
- System closure reviews use the stable `Stryde Bot` agent identity; user-facing
  UI should distinguish it from a person reviewer.

## Contracts

- Foundry. Solidity 0.8.28, `evm_version = "shanghai"` (Aevum has no MCOPY).
- Never treat a client success message as payment proof; verify receipts/events.
- A new contract is a redeploy and an `ESCROW_CONTRACT_ADDRESS` change; the old
  address is never migrated.

## Verification commands

```
cd apps/web    && bun run format:check && bun run lint && bun run typecheck && bun run build
cd apps/api    && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --all-targets
cd contracts   && forge fmt --check && forge test
```
