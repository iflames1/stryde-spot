//! Identifier generation.
//!
//! UUIDv7 is used everywhere: the embedded millisecond timestamp keeps B-tree
//! inserts local rather than scattered, gives correct ordering for pagination
//! cursors, and keeps identifiers opaque so a public id does not disclose how
//! many rows exist.

use uuid::Uuid;

/// A new time-ordered identifier.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_time_ordered() {
        let first = new_id();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let second = new_id();

        assert!(
            first < second,
            "v7 ids must sort by creation time: {first} should precede {second}"
        );
    }

    #[test]
    fn identifiers_are_unique() {
        let ids: std::collections::HashSet<_> = (0..1000).map(|_| new_id()).collect();
        assert_eq!(ids.len(), 1000);
    }
}
