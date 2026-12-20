//! Data Lab ordering: filter and sort over the loaded rows.
//!
//! The result is a list of indices into the row slice, so a UI can virtualise:
//! it asks for `order[first..last]` and never copies rows.

use crate::model::DataRow;
use crate::search::{normalize, row_matches};
use std::cmp::Ordering;

/// The column a table is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    /// Row id.
    Id,
    /// Name, byte order.
    Name,
    /// Category, byte order.
    Category,
    /// Region, byte order.
    Region,
    /// Amount in cents.
    Amount,
    /// Quantity.
    Quantity,
    /// Score in thousandths.
    Score,
}

impl SortKey {
    /// Every key, in column order.
    pub const ALL: [SortKey; 7] = [
        Self::Id,
        Self::Name,
        Self::Category,
        Self::Region,
        Self::Amount,
        Self::Quantity,
        Self::Score,
    ];

    /// The column header.
    pub fn label(self) -> &'static str {
        match self {
            Self::Id => "Id",
            Self::Name => "Name",
            Self::Category => "Category",
            Self::Region => "Region",
            Self::Amount => "Amount",
            Self::Quantity => "Qty",
            Self::Score => "Score",
        }
    }
}

fn compare(a: &DataRow, b: &DataRow, key: SortKey) -> Ordering {
    match key {
        SortKey::Id => a.id.cmp(&b.id),
        SortKey::Name => a.name.cmp(&b.name),
        SortKey::Category => a.category.cmp(&b.category),
        SortKey::Region => a.region.cmp(&b.region),
        SortKey::Amount => a.amount_cents.cmp(&b.amount_cents),
        SortKey::Quantity => a.quantity.cmp(&b.quantity),
        SortKey::Score => a.score_milli.cmp(&b.score_milli),
    }
}

/// Indices of the rows matching `filter` (the search rule), sorted by `key`.
/// Ties always fall back to ascending id, so the order is deterministic.
pub fn order(rows: &[DataRow], filter: &str, key: SortKey, descending: bool) -> Vec<u32> {
    let needle = normalize(filter);
    let mut indices: Vec<u32> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row_matches(row, &needle))
        .filter_map(|(index, _)| u32::try_from(index).ok())
        .collect();
    indices.sort_by(|&a, &b| {
        let (left, right) = (&rows[a as usize], &rows[b as usize]);
        let by_key = compare(left, right, key);
        let by_key = if descending { by_key.reverse() } else { by_key };
        by_key.then_with(|| left.id.cmp(&right.id))
    });
    indices
}

/// `1234567` cents as `12,345.67`.
pub fn money(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    let whole = (abs / 100).to_string();
    let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{sign}{grouped}.{:02}", abs % 100)
}

/// A score in thousandths as `12.345`.
pub fn score(milli: i32) -> String {
    format!("{}.{:03}", milli / 1_000, (milli % 1_000).abs())
}

/// Sum of `amount_cents` per category over the given indices, in ascending
/// category order: the data for the small chart.
pub fn totals_by_category(rows: &[DataRow], indices: &[u32]) -> Vec<(String, i64)> {
    let mut totals: Vec<(String, i64)> = Vec::new();
    for &index in indices {
        let Some(row) = rows.get(index as usize) else {
            continue;
        };
        match totals.iter_mut().find(|(name, _)| *name == row.category) {
            Some((_, sum)) => *sum = sum.saturating_add(row.amount_cents),
            None => totals.push((row.category.clone(), row.amount_cents)),
        }
    }
    totals.sort_by(|a, b| a.0.cmp(&b.0));
    totals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{generate, Profile, DEFAULT_SEED};

    #[test]
    fn sorts_filters_and_is_deterministic() {
        let rows = generate(Profile::Normal, DEFAULT_SEED).unwrap().rows;
        let all = order(&rows, "", SortKey::Id, false);
        assert_eq!(all.len(), 1_000);
        assert!(all.windows(2).all(|w| w[0] < w[1]));

        let by_amount = order(&rows, "", SortKey::Amount, true);
        assert!(by_amount.windows(2).all(|w| {
            let (a, b) = (&rows[w[0] as usize], &rows[w[1] as usize]);
            a.amount_cents > b.amount_cents || (a.amount_cents == b.amount_cents && a.id < b.id)
        }));

        let north = order(&rows, "NORTH", SortKey::Name, false);
        assert!(!north.is_empty() && north.len() < 1_000);
        assert!(north.iter().all(|&i| rows[i as usize].region == "North"));
        assert_eq!(north, order(&rows, "north", SortKey::Name, false));
        assert!(order(&rows, "zzz-nomatch", SortKey::Id, false).is_empty());
    }

    #[test]
    fn formats() {
        assert_eq!(money(0), "0.00");
        assert_eq!(money(1_234_567), "12,345.67");
        assert_eq!(money(10_000_000), "100,000.00");
        assert_eq!(money(-5), "-0.05");
        assert_eq!(score(12_345), "12.345");
        assert_eq!(score(7), "0.007");
    }

    #[test]
    fn totals_cover_every_selected_row() {
        let rows = generate(Profile::Normal, DEFAULT_SEED).unwrap().rows;
        let all = order(&rows, "", SortKey::Id, false);
        let totals = totals_by_category(&rows, &all);
        assert_eq!(totals.len(), 6);
        let sum: i64 = totals.iter().map(|(_, s)| s).sum();
        assert_eq!(sum, rows.iter().map(|r| r.amount_cents).sum::<i64>());
        assert!(totals_by_category(&rows, &[9_999_999]).is_empty());
    }
}
