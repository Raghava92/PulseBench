//! Search contract: ASCII case-insensitive substring match, results in
//! ascending id order. `Store` implements the same rule in SQL; the tests
//! hold the two together.

use crate::model::{DataRow, Note};

/// Normalises a query the way every implementation must: trimmed, ASCII
/// lower-cased. An empty result means "no filter".
pub fn normalize(query: &str) -> String {
    query.trim().to_ascii_lowercase()
}

/// `needle` must already be normalised.
pub fn contains_ci(haystack: &str, needle: &str) -> bool {
    let (hay, needle) = (haystack.as_bytes(), needle.as_bytes());
    if needle.is_empty() {
        return true;
    }
    hay.windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

pub fn note_matches(note: &Note, needle: &str) -> bool {
    contains_ci(&note.title, needle) || contains_ci(&note.body, needle)
}

pub fn row_matches(row: &DataRow, needle: &str) -> bool {
    contains_ci(&row.name, needle)
        || contains_ci(&row.category, needle)
        || contains_ci(&row.region, needle)
}

/// Ids of matching notes. `notes` must be in ascending id order.
pub fn search_note_ids(notes: &[Note], query: &str) -> Vec<String> {
    let needle = normalize(query);
    notes
        .iter()
        .filter(|note| note_matches(note, &needle))
        .map(|note| note.id.clone())
        .collect()
}

/// Ids of matching rows. `rows` must be in ascending id order.
pub fn search_row_ids(rows: &[DataRow], query: &str) -> Vec<u32> {
    let needle = normalize(query);
    rows.iter()
        .filter(|row| row_matches(row, &needle))
        .map(|row| row.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_insensitive_ascii_only() {
        assert!(contains_ci("Frame Budget", "budget"));
        assert!(contains_ci("anything", ""));
        assert!(!contains_ci("abc", "abcd"));
        assert!(!contains_ci("", "a"));
        // Non-ASCII is compared byte for byte, never case-folded.
        assert!(contains_ci("naïve 日本語", "日本"));
    }

    #[test]
    fn normalize_trims_and_lowers() {
        assert_eq!(normalize("  LaTency "), "latency");
    }
}
