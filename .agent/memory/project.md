# StrydeSpot — project memory

Verified 2026-11-29. Source code and configuration outrank this file.

## What it is

StrydeSpot is a platform where organizations publish opportunities, contributors
discover and apply for them, work gets completed and verified, and contributors
get paid.

Positioning: **the place where opportunities get discovered, funded, and
completed.** A **Stryde** is a task or opportunity published by an organization.

## Audiences

- **Organizations** create projects, publish paid Strydes, review applications,
  assign contributors, review submissions, approve work and release payment.
- **Contributors** discover Strydes, apply, track status, deliver work, track
  review, and receive payment.

Both journeys are first-class. Contributor onboarding must not require creating an
organization.

## Language rules

Use natural product language: opportunities, projects, organizations,
contributors, applications, submissions, earnings, payments, funded tasks.

Do not use: on-chain bounty marketplace, Web3 opportunity ecosystem,
blockchain-powered work, decentralized contributor economy, or "ecosystem work".
Do not reference BOT Chain / BOTChain — that positioning is retired.

Payment presentation: show money as `$` (the settlement asset is the tUSD8
stablecoin, six decimals, on QDay Aevum Testnet chain 44005). Do not surface the
token symbol as the product's currency identity, do not show token contract
addresses in ordinary UI, and do not offer a network selector.

## Current scope

- MVP includes email/Google/wallet sign-in, organizations, projects, Strydes,
  applications, assignments, submissions with evidence, verification providers,
  and on-chain escrow settlement.
- Media uploads in submissions are out of scope for this release; the data model
  must leave room for them.
- Multi-network support is a possible future direction, not a current feature.

## Where things are

- `apps/web` — Next.js 16 App Router client.
- `apps/api` — Rust + Axum API, PostgreSQL via sqlx, Redis for cache/rate limits.
- `contracts` — Foundry project for `StrydeEscrow` (Solidity).
- `docs` — product, architecture, ADRs, hackathon material.
