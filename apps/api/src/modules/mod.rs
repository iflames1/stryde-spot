//! Bounded contexts.
//!
//! Each module owns its domain rules, its SQL, and its use cases, and exposes
//! only `contract` to its neighbours. The layering rules are in
//! `docs/architecture/system-architecture.md`; the short version is that a
//! module may not reach into another module's repository or domain internals.

pub mod strydes;
