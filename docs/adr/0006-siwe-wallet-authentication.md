# ADR 0006 — SIWE-style challenge/response for wallet authentication

**Status:** Accepted
**Date:** 2026-10-08

## Context

Wallet authentication must prove address ownership without the user revealing anything compromising, must resist replay, and must work across BOT Chain mainnet (677) and testnet (968). Two mechanisms are available: ask the wallet to sign a message (free, no transaction, works on any network), or ask the wallet to send a transaction (costs gas, mutates state, and fails for a user with no funds).

## Decision

Use Sign-In With Ethereum (EIP-4361) message signing. The API issues a server-generated nonce and a fully-formed SIWE message, stores the nonce in Redis with a 5-minute TTL and a `purpose` (`sign_in` or `link_wallet`), and verifies the returned signature by recovering the signer address from the EIP-191 `personal_sign` hash. Verification recomputes the expected message from typed fields rather than trusting the submitted text, and asserts domain, URI, chain, and expiry.

## Consequences

**Positive**

- No gas, no transaction, no balance requirement — a wallet-only user can sign up with a fresh account.
- Replay is structurally prevented: the nonce is single-use and deleted on the first verification attempt, win or lose.
- The same flow serves both sign-in and wallet linking, parameterised by `purpose`.
- Chain metadata beyond the chain ID is not required for authentication, so adding a chain is a configuration change.

**Negative**

- Requires a signing-capable wallet; hardware wallets and some mobile flows are less smooth than a passkey.
- Signature recovery needs a real secp256k1 implementation in Rust, which is an additional dependency outside the standard crate list.

**Mitigations**

- `alloy` is used for EIP-191 hashing and signature recovery; it is the maintained implementation of exactly this standard, and it is confined to one module so it can be swapped.
- A nonce-bearing message is shown to the user before signing, so the request is legible rather than a blind hex prompt.
- The `purpose` split keeps the linking flow from ever creating an account as a side effect.
