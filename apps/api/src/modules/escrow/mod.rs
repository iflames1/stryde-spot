//! Stryde Escrow: the on-chain conditional payment rail.
//!
//! The contract holds the money and is the authority on balances and settlement.
//! This module verifies what the contract says and records it beside the
//! application facts — who funded, which submission the evidence commits to, and
//! which contributor account owns the payout address.

pub mod domain;
pub mod gateway;
pub mod http;
pub mod repo;
pub mod service;

pub use service::EscrowService;
