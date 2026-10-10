//! The short public address of a Stryde.
//!
//! A Stryde is linked as `/strydes/{path}` rather than `/strydes/{uuid}`. The
//! uuid remains the primary key and the thing every foreign key points at; this
//! is only what a person reads, retypes and shares.
//!
//! The alphabet is Crockford's base32: digits and lowercase letters with `i`,
//! `l`, `o` and `u` removed. That leaves 32 symbols, so eight characters give
//! 32^8 ≈ 1.1×10^12 values, and the four characters people confuse when reading a
//! value aloud or copying it from a screenshot are absent. There is no case to get
//! wrong either, because it is lower case only.

const ALPHABET: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// How long every path is. Fixed, so a path is recognisable at a glance and
/// there is no shorter value that could collide with a longer one.
pub const LENGTH: usize = 8;

/// A fresh path.
///
/// Uniqueness is not decided here: the caller retries on the database's unique
/// violation, because a check before the insert cannot be race-free and the index
/// is the only place that can settle it. At this alphabet and length, a collision
/// needs on the order of a million live Strydes before it is even plausible, so
/// the retry is a correctness measure rather than a load measure.
pub fn generate() -> String {
    let mut bytes = [0u8; LENGTH];

    if getrandom::fill(&mut bytes).is_err() {
        // Should not happen, and returning a constant would be worse than a
        // refused write: every caller would collide with every other. The empty
        // string fails the format check at the database, so the failure is loud.
        return String::new();
    }

    bytes
        .into_iter()
        .map(|byte| ALPHABET[(byte as usize) % ALPHABET.len()] as char)
        .collect()
}

/// Whether a value is shaped like a path.
///
/// Used to tell a path from a uuid in a route, so both can be accepted while
/// existing links are migrated.
pub fn is_path(value: &str) -> bool {
    value.len() == LENGTH
        && value
            .bytes()
            .all(|byte| ALPHABET.contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn a_path_is_the_expected_length_and_alphabet() {
        for _ in 0..200 {
            let path = generate();

            assert_eq!(path.len(), LENGTH);
            assert!(is_path(&path), "{path} should be a path");
            assert!(
                !path.contains(['i', 'l', 'o', 'u']),
                "{path} must not use the confusable characters"
            );
            assert_eq!(path, path.to_lowercase());
        }
    }

    #[test]
    fn generated_paths_do_not_repeat_in_a_small_sample() {
        // Not a uniqueness guarantee, which is the index's job. This catches an
        // alphabet or indexing mistake that made generation deterministic.
        let paths: HashSet<String> = (0..1000).map(|_| generate()).collect();
        assert!(paths.len() > 990, "generation looks repetitive");
    }

    #[test]
    fn a_uuid_is_not_mistaken_for_a_path() {
        assert!(!is_path("01a12795-7d68-77ca-9157-21936cf59112"));

        // Length, either side.
        assert!(!is_path(""));
        assert!(!is_path("abcdefg"));
        assert!(!is_path("abcdefghi"));

        // A character outside the alphabet, which is what makes the four
        // confusable letters unusable rather than merely discouraged.
        assert!(!is_path("01a1279i"));
        assert!(!is_path("01a1279o"));
        assert!(!is_path("01a1279l"));
        assert!(!is_path("01a1279u"));

        assert!(!is_path("ABCDEFGH"), "upper case is not a path");

        // Worth knowing rather than asserting away: eight lowercase hex
        // characters, which is what a truncated uuid looks like, is also a valid
        // path. Nothing depends on telling those apart, because a uuid in a route
        // is always the full 36-character form.
        assert!(is_path("01a12795"));
    }
}
