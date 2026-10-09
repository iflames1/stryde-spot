//! Cursor pagination.
//!
//! Offset pagination silently duplicates and skips rows when the underlying list
//! changes between requests, which is exactly what happens on a busy list of open
//! work. A cursor encodes the sort key and the id of the last row seen, so the
//! next page continues from a position rather than from a count.

use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AppError, AppResult};

/// A position in a list: the sort key of the last row seen, and its id as a
/// tiebreaker so two rows sharing a timestamp still order deterministically.
pub type Cursor = (DateTime<Utc>, Uuid);

/// The most rows a caller may ask for in one page.
pub const MAX_LIMIT: i64 = 100;
/// How many rows a caller gets when they do not say.
pub const DEFAULT_LIMIT: i64 = 25;

/// The pagination block returned with every list.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Page {
    /// Pass this back to continue. Absent on the last page.
    pub next_cursor: Option<String>,
    pub has_more: bool,
    /// How many rows are in this response.
    pub count: usize,
}

impl Page {
    /// A page with nothing after it.
    pub fn complete(count: usize) -> Self {
        Self {
            next_cursor: None,
            has_more: false,
            count,
        }
    }

    /// Build a page from a fetched set.
    ///
    /// The caller fetches one row more than the limit and hands the whole set
    /// here: if there is a spare row, there is another page, and the cursor comes
    /// from the last row that *was* returned. That avoids a second `COUNT` query
    /// on every list request.
    pub fn from_items<T, F>(items: &[T], limit: i64, key: F) -> Self
    where
        F: Fn(&T) -> (DateTime<Utc>, Uuid),
    {
        let has_more = items.len() as i64 > limit;
        let returned = items.len().min(limit as usize);

        let next_cursor = if has_more {
            items.get(returned.saturating_sub(1)).map(|item| {
                let (timestamp, id) = key(item);
                encode_cursor(timestamp, id)
            })
        } else {
            None
        };

        Self {
            next_cursor,
            has_more,
            count: returned,
        }
    }
}

/// Encode a position.
pub fn encode_cursor(timestamp: DateTime<Utc>, id: Uuid) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!(
        "{}|{}",
        timestamp.timestamp_nanos_opt().unwrap_or_default(),
        id
    ))
}

/// Decode a position.
///
/// A cursor this build cannot read is a validation error rather than a silent
/// restart from the beginning, because silently returning page one to somebody
/// paging through results would loop forever.
pub fn decode_cursor(cursor: &str) -> AppResult<Cursor> {
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cursor)
        .map_err(|_| invalid_cursor())?;

    let text = String::from_utf8(raw).map_err(|_| invalid_cursor())?;

    let (timestamp, id) = text.split_once('|').ok_or_else(invalid_cursor)?;

    let nanos: i64 = timestamp.parse().map_err(|_| invalid_cursor())?;
    let id = Uuid::parse_str(id).map_err(|_| invalid_cursor())?;

    Ok((DateTime::from_timestamp_nanos(nanos), id))
}

/// Resolve and clamp a requested page size, and decode its cursor.
pub fn resolve(limit: Option<i64>, cursor: Option<&str>) -> AppResult<(i64, Option<Cursor>)> {
    let limit = limit.unwrap_or(DEFAULT_LIMIT);

    if limit < 1 {
        return Err(AppError::field(
            "limit",
            "A page must contain at least one item.",
        ));
    }

    // Clamped rather than refused: a client asking for more than the maximum
    // gets the maximum, which is friendlier than an error and still bounded.
    let limit = limit.min(MAX_LIMIT);

    let cursor = match cursor {
        Some(cursor) if !cursor.trim().is_empty() => Some(decode_cursor(cursor)?),
        _ => None,
    };

    Ok((limit, cursor))
}

fn invalid_cursor() -> AppError {
    AppError::field(
        "cursor",
        "That page marker is not valid. Start from the first page.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_round_trips() {
        let timestamp = Utc::now();
        let id = Uuid::now_v7();

        let cursor = encode_cursor(timestamp, id);
        let (decoded_timestamp, decoded_id) = decode_cursor(&cursor).expect("decodes");

        assert_eq!(decoded_timestamp, timestamp);
        assert_eq!(decoded_id, id);
    }

    #[test]
    fn a_cursor_is_url_safe() {
        let cursor = encode_cursor(Utc::now(), Uuid::now_v7());

        assert!(
            cursor
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "got {cursor}"
        );
    }

    #[test]
    fn a_malformed_cursor_is_a_field_error_not_a_silent_restart() {
        // Silently returning the first page would make a client paging through
        // results loop forever.
        for bad in ["", "!!!not-base64!!!", "YQ", "YWJj"] {
            let error = decode_cursor(bad).expect_err("must be rejected");
            assert_eq!(error.code(), crate::error::codes::VALIDATION_FAILED);
        }
    }

    #[test]
    fn the_default_page_size_applies_when_none_is_asked_for() {
        let (limit, cursor) = resolve(None, None).expect("resolves");

        assert_eq!(limit, DEFAULT_LIMIT);
        assert!(cursor.is_none());
    }

    #[test]
    fn an_oversized_page_is_clamped_rather_than_refused() {
        let (limit, _) = resolve(Some(10_000), None).expect("resolves");
        assert_eq!(limit, MAX_LIMIT);
    }

    #[test]
    fn a_page_of_zero_or_less_is_refused() {
        for bad in [0, -1] {
            assert!(resolve(Some(bad), None).is_err(), "limit {bad}");
        }
    }

    #[test]
    fn an_empty_cursor_string_is_treated_as_no_cursor() {
        let (_, cursor) = resolve(None, Some("   ")).expect("resolves");
        assert!(cursor.is_none());
    }

    #[test]
    fn a_page_with_a_spare_row_reports_more() {
        let items: Vec<(DateTime<Utc>, Uuid)> =
            (0..4).map(|_| (Utc::now(), Uuid::now_v7())).collect();

        // Three wanted, four fetched: there is another page.
        let page = Page::from_items(&items, 3, |item| *item);

        assert!(page.has_more);
        assert!(page.next_cursor.is_some());
        assert_eq!(page.count, 3);
    }

    #[test]
    fn a_page_with_no_spare_row_reports_the_end() {
        let items: Vec<(DateTime<Utc>, Uuid)> =
            (0..3).map(|_| (Utc::now(), Uuid::now_v7())).collect();

        let page = Page::from_items(&items, 3, |item| *item);

        assert!(!page.has_more);
        assert!(page.next_cursor.is_none());
        assert_eq!(page.count, 3);
    }

    #[test]
    fn the_cursor_points_at_the_last_row_returned_not_the_spare_one() {
        let items: Vec<(DateTime<Utc>, Uuid)> = (0..4)
            .map(|index| {
                (
                    DateTime::from_timestamp_nanos(index as i64 * 1_000),
                    Uuid::now_v7(),
                )
            })
            .collect();

        let page = Page::from_items(&items, 3, |item| *item);
        let (timestamp, id) =
            decode_cursor(page.next_cursor.as_ref().expect("cursor")).expect("decodes");

        assert_eq!(timestamp, items[2].0, "the cursor is the third row");
        assert_eq!(id, items[2].1);
    }

    #[test]
    fn an_empty_result_is_the_end_not_an_error() {
        let items: Vec<(DateTime<Utc>, Uuid)> = Vec::new();
        let page = Page::from_items(&items, 3, |item| *item);

        assert!(!page.has_more);
        assert_eq!(page.count, 0);
    }
}
