//! Fixture day offsets to calendar dates, without a clock or a date crate.

/// Days from 1970-01-01 to the fixture epoch, 2026-01-01.
const EPOCH_DAYS: i64 = 20_454;

/// Proleptic Gregorian (year, month, day) for a day count since 1970-01-01.
/// Howard Hinnant's `civil_from_days`.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// ISO date (`2026-01-31`) for a fixture day offset.
pub fn day_label(day: i32) -> String {
    let (year, month, day) = civil_from_days(EPOCH_DAYS + i64::from(day));
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates() {
        assert_eq!(day_label(0), "2026-01-01");
        assert_eq!(day_label(30), "2026-01-31");
        assert_eq!(day_label(31), "2026-02-01");
        assert_eq!(day_label(59), "2026-03-01");
        assert_eq!(day_label(365), "2027-01-01");
        assert_eq!(day_label(-1), "2025-12-31");
        // 2028 is a leap year.
        assert_eq!(day_label(365 + 365 + 59), "2028-02-29");
    }
}
