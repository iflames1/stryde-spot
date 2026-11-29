//! Bounded contexts.
//!
//! Each module owns its domain rules, its SQL, and its use cases. The layering
//! rules are in `docs/architecture.md`; the short version is
//! that a module may not reach into another module's repository for anything
//! other than its own tables, and cross-module reads go through a `repo` or
//! `service` that the owning module exposes deliberately.

pub mod activity;
pub mod applications;
pub mod assignments;
pub mod auth;
pub mod connections;
pub mod dashboard;
pub mod escrow;
pub mod organizations;
pub mod strydes;
pub mod submissions;
pub mod users;
pub mod verification;
pub mod wallets;
