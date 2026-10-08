//! StrydeSpot API.
//!
//! The API service owns all domain state, authorization, persistence, events and
//! jobs. The web application is a client of this crate's HTTP surface, exactly
//! like the external agents that will follow it.
//!
//! Module layout follows `docs/architecture/system-architecture.md`: `platform`
//! is cross-cutting infrastructure that knows nothing about the domain,
//! `modules` holds the bounded contexts, and `http` is transport.

pub mod authz;
pub mod config;
pub mod domain;
pub mod error;
pub mod http;
pub mod modules;
pub mod platform;
pub mod telemetry;
pub mod workers;
