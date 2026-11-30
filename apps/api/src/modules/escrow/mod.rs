//! Conditional payment for a Stryde.
//!
//! The contract is authoritative for balances; this module is the bridge that
//! refuses to record a state the chain does not support.

pub mod domain;
pub mod gateway;
pub mod http;
pub mod repo;
pub mod service;
pub mod signer;

pub use service::{EscrowConfigView, EscrowResponse, EscrowService, PayoutInstruction};

/// The stablecoin escrow settles in on the testnet.
pub const AEVUM_TUSD8: &str = service::AEVUM_TUSD8;
