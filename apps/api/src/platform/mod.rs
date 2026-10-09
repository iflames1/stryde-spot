//! Cross-cutting infrastructure. Nothing in this module knows about any domain
//! concept: it is the layer the domain is built on, not a peer of it.

pub mod cache;
pub mod clock;
pub mod crypto;
pub mod db;
pub mod email;
pub mod events;
pub mod ids;
pub mod jobs;
pub mod pagination;
pub mod request;
