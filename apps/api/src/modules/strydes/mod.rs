//! The Strydes bounded context.
//!
//! Phase 1 implements `domain`: the lifecycle state machine, its guards, and the
//! mapping from each trigger to the permission it requires. The repository,
//! service and HTTP layers land with the Stryde engine, which needs the
//! submission and verification concepts they would otherwise have to invent
//! placeholders for.

pub mod domain;
pub mod path;
pub mod http;
pub mod repo;
pub mod service;

pub use domain::{
    Applied, TransitionError, TransitionFacts, Trigger, apply, available_triggers, permits,
    transition,
};
