//! Assignments: who is responsible for finishing the work.
//!
//! Deliberately a separate concept from an application. An application records
//! *interest*; an assignment records *responsibility*. A Stryde can receive many
//! applications and grant several assignments, and an application is not a
//! promise of one — which is why accepting an application creates an assignment
//! rather than changing the application into one.

pub mod repo;
pub mod service;

pub use service::AssignmentService;
