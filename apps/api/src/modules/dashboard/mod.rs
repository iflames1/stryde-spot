//! The signed-in home.
//!
//! One read model that answers the five questions a person has when they sign
//! in: applications, assignments, submissions awaiting a decision, earnings and
//! organization activity. It owns no tables and writes nothing.

pub mod http;
pub mod repo;
pub mod service;

pub use service::DashboardService;
