//! Authentication: email and password, Google, and wallet signatures.

pub mod domain;
pub mod google;
pub mod http;
pub mod repo;
pub mod service;
pub mod siwe;
pub mod tokens;

pub use domain::AuthenticatedSession;
pub use service::AuthService;
pub use siwe::{SiweService, WalletPurpose};
