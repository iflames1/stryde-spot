# StrydeSpot — project memory

Verified 2026-11-30. Source code and configuration outrank this file.

## What it is

StrydeSpot is a platform where organizations post paid work (**Strydes**),
contributors deliver it, and the reward is released per delivered place. The
money is locked in escrow **before** the work is offered.

Positioning: **the place where opportunities get discovered, funded, and
completed.**

## Audiences

- **Organizations** create projects, post a Stryde with a reward per place,
  fund it in the same step, and decide submissions.
- **Contributors** discover open Strydes, submit work with evidence for every
  requirement, and are paid to a linked wallet.

Neither journey needs the other's account type.

## Language rules

Use natural product language: opportunities, projects, organizations,
contributors, submissions, earnings, payments, funded tasks, **places**.

Do not use: on-chain bounty marketplace, Web3 opportunity ecosystem,
"claim", "assign", "anchor", "settle" in user-facing copy. Internal docs may say
"anchor" for the evidence commitment.

Payment presentation: show money as `$` (settlement asset is tUSD8, six decimals,
QDay Aevum Testnet chain 44005). Do not surface the token symbol as the product
currency, do not show token addresses in ordinary UI, and do not offer a network
selector.

## Current scope

- Email/Google/wallet sign-in, organizations, projects, Strydes, submissions with
  per-requirement evidence, verification providers, multi-place escrow.
- **A reward is mandatory** and always `erc20` (tUSD8 on 44005). `capacity` is
  1–32 places; funding locks `reward × places`.
- Review is `manual` (organization decides) or `automatic` (first passing
  submission is paid by the platform wallet).
- Media uploads in submissions are out of scope; the body is Markdown and
  evidence carries links.
- Retired and deleted from the schema: applications, assignments, claiming, the
  `pending_funding` state, `native`/`fiat`/unpaid rewards, `invited` mode.

## Where things are

- `apps/web` — Next.js 16 App Router client.
- `apps/api` — Rust + Axum API, PostgreSQL via sqlx, Redis for cache/rate limits.
- `contracts` — Foundry project for `StrydeEscrow` (multi-place, Solidity).
- `docs` — product, architecture, ADRs, escrow, hackathon material.
