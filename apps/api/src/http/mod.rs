//! The HTTP surface.
//!
//! Everything a client can reach is assembled here, with the middleware stack
//! applied in one place, so the order of the layers is auditable rather than
//! implied.

pub mod chains;
pub mod middleware;
pub mod router;
pub mod state;

pub use state::AppState;
