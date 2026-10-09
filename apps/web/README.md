# StrydeSpot Web

The StrydeSpot interface: the place ecosystem work is discovered, claimed, done,
reviewed, and approved. Next.js App Router, React 19, Tailwind 4, shadcn/ui on
Base UI.

This app is **presentation only**. It owns no rules. Every lifecycle transition,
permission, capacity limit, and validation lives in the API — if a question can
be answered by the server, this app asks the server rather than deciding.

## Running it

The API must be running first; there is no mock mode.

```bash
# from the repository root, with Postgres and Redis up
cd apps/api && cargo run -- serve     # terminal 1
cd apps/api && cargo run -- worker    # terminal 2

cd apps/web
cp .env.example .env.local
bun install
bun dev                               # http://localhost:3000
```

| Variable | Required | Purpose |
| :--- | :--- | :--- |
| `NEXT_PUBLIC_API_URL` | no | API base URL. Defaults to `http://localhost:8080`. |
| `NEXT_PUBLIC_SITE_URL` | no | Canonical origin, for metadata and absolute links. Must be in the API's `API_CORS_ORIGINS`. |
| `NEXT_PUBLIC_WALLETCONNECT_PROJECT_ID` | no | Enables WalletConnect. Without it, injected wallets only — see [Wallets](#wallets). |

## Commands

| Command | What it does |
| :--- | :--- |
| `bun dev` | Development server. |
| `bun run build` | Production build. Static routes are prerendered; Stryde, project, organization and profile pages are dynamic. |
| `bun run format:check` | Prettier, check only. `bun run format` writes. |
| `bun run lint` | ESLint. |
| `bun run typecheck` | `tsc --noEmit`. |

There are no unit tests yet. The parts of this app worth testing — the cursor and
formatter helpers, the vocabulary tables — are pure and will get tests when a
second caller makes them worth pinning down; everything else here is composition,
which the type checker and the browser already cover.

## Layout

```
app/          Routes. Each route owns a _components/ directory for its pieces.
components/
  ui/         shadcn/ui primitives, generated — edit freely, but they are library code.
  layout/     Header, footer, account menu.
  states/     Loading, empty and error states, so a route never invents its own.
  strydes/    Pieces shown wherever a Stryde appears: card, status badge, reward.
lib/
  api/        The API contract: types.ts mirrors the server, client.ts is the fetch
              layer, the rest are resource modules.
  wallet/     wagmi configuration and the SIWE message helper.
  vocabulary.ts  The words the interface uses for the API's closed sets.
stores/       Zustand stores. Auth and filter state only.
```

## Conventions

**The server decides, the interface presents.** A Stryde detail response carries
`available_triggers` (what this viewer may do next) and `viewer` (what this
viewer's relationship to the work is). The action bar renders those. No component
re-derives a lifecycle rule, and no component checks a role to decide what to
show — if it needs to, the API is missing a field.

**Links that look like buttons.** Base UI has no `asChild`. When a `Button` should
render a link, use [`ButtonLink`](./components/ui/button-link.tsx); a bare
`Button` with a `render` prop that resolves to an `<a>` produces a hydration
warning and loses button semantics for assistive technology.

**Closed sets live in `lib/vocabulary.ts`.** A status is worded once, so a card, a
filter, and a detail page agree. Adding a value the API starts returning is one
entry there rather than a search through components.

**`useSearchParams` needs a Suspense boundary.** Discovery, sign-in and
verify-email read query parameters, so their route files wrap the view in
`<Suspense>`.

**Sessions are cookie-based and silent.** The access token is short-lived; the
API client refreshes on a 401 and retries once. Nothing in the interface manages
tokens, and a signed-out visitor can still browse every public page.

## The brand mark

`public/logo.svg` and [`Mark`](./components/brand/wordmark.tsx) are the same path.
The file is there for the cases that need one; the component is inlined so it
inherits `currentColor`, which is why one asset works in both modes and why the
accent lives in CSS rather than in the SVG.

## Wallets

Wallet connection is how a person proves control of an address. It is not how a
person signs in — an account and a wallet are separate things, and connecting a
wallet to a signed-in account links the address rather than creating a second
account.

Sign-in with Ethereum follows EIP-4361: the client fetches a nonce, composes the
message, has the wallet sign it, and posts the signature back for server-side
verification. The message's domain, chain, and nonce are all checked server-side;
this app only builds the message it is told to build.

Coinbase Wallet, MetaMask and the other injected wallets work with no
configuration. **WalletConnect needs a project id** (`NEXT_PUBLIC_WALLETCONNECT_PROJECT_ID`,
from [cloud.reown.com](https://cloud.reown.com)). Without one, the wallet sheet
offers injected wallets and explains the omission rather than presenting a
connector that cannot connect.

## What this app does not do yet

Phase 2 covers the Stryde lifecycle up to **approved**. Payment, escrow,
verification providers (GitHub, X, on-chain), AI review, and reputation are later
phases. Nothing in the interface implies they exist: an approved Stryde says the
work is approved and the reward is pending, which is what is true.

The delivery and review flow is here: a contributor submits work with evidence,
a reviewer approves it, rejects it with a reason, or asks for changes, and the
revision history keeps every attempt alongside the decision made on it. Verification
runs against that evidence, and each condition's result is shown beside the revision
it belongs to.

**Connected accounts** live under Settings, next to but separate from sign-in
methods, because the two are different things. Connecting opens a popup and reports
back through `postMessage`; the callback page at `/connections/callback` exists to
close that popup and say what happened.

**Design tokens** are in `app/globals.css`. One accent, six status tones, one radius
scale. `lib/status.ts` is the only place a state becomes a tone: twenty-odd states
mapped to twenty-odd colours would be a vocabulary nobody can read.
