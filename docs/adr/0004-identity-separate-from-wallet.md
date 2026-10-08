# ADR 0004 — Identity and wallet are separate concepts

**Status:** Accepted
**Date:** 2026-10-08

## Context

StrydeSpot supports three authentication methods, and wallets are one of them. The obvious shortcut is to treat a wallet address as the primary account identifier and bolt email or Google on as optional extras. That shortcut has three consequences: users who sign in with email are second-class, adding a wallet changes what an account *is*, and the platform drifts toward requiring a wallet to participate.

## Decision

A `User` is the account, and it is independent of any wallet. Authentication methods are rows in `auth_identities` (`password`, `google`, `wallet`). Wallets are rows in `wallets`, owned by a user, chain-aware, verified by signature, and unique per `(chain_family, address)`. A wallet authentication method references the wallet row it authenticates.

## Consequences

**Positive**

- A user with no wallet is fully functional, which is what makes "browse without a wallet" a real guarantee rather than a UI policy.
- A user who signed up with a wallet can add and verify an email later, and vice versa, without an account conversion.
- A user may hold multiple wallets, with exactly one flagged primary.
- The `UNIQUE (chain_family, address)` constraint makes "two accounts claim the same address" impossible at the database level, so ownership is a fact rather than a convention. It is keyed on the chain family rather than the chain id because an EVM address is the same key on every EVM chain; scoping per chain would let one wallet be claimed twice by presenting it on two networks.
- Future methods (passkeys, more OAuth providers) extend one enum instead of reshaping the account.

**Negative**

- Sign-in is a two-step resolution (proof → identity → user) rather than a direct lookup.
- Account linking needs an explicit conflict path when a proof resolves to an address already owned elsewhere.

**Mitigations**

- Conflict resolution is a typed `409` with an audit record, never a silent account merge — silent merging is an account-takeover vector, so this is a feature, not a cost.
