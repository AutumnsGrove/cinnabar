//! A calendar date from a unix timestamp, in about ten lines of integer arithmetic.
//!
//! The manifest wants `2026-12-08`, and the log's clock is unix seconds (K34). A date crate
//! would be a dependency for one function, so this is written out instead. The method is
//! Howard Hinnant's `civil_from_days`, which works in "eras" of 400 years so that leap years
//! fall out of the arithmetic without any lookup table.

/// `YYYY-MM-DD` in UTC for a unix timestamp in seconds.
pub fn iso_date(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64;

    // Shift the epoch to 0000-03-01, so the leap day is the last day of the "year" and
    // the months run March..February.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097); // 0..=146096
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153; // 0 is March
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}")
}

/// `YYYY-MM-DD HH:MM:SS` in UTC for a unix timestamp in seconds, for the viewer's log lines.
pub fn iso_datetime(unix_seconds: u64) -> String {
    let seconds = unix_seconds % 86_400;
    format!(
        "{} {:02}:{:02}:{:02}",
        iso_date(unix_seconds),
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_the_first_of_january_1970() {
        assert_eq!(iso_date(0), "1970-01-01");
    }

    #[test]
    fn known_timestamps_land_on_their_dates() {
        // Each of these is a date whose unix time is easy to check independently.
        assert_eq!(
            iso_date(951_782_400),
            "2000-02-29",
            "a leap day in a 400-year leap year"
        );
        assert_eq!(iso_date(1_000_000_000), "2001-09-09");
        assert_eq!(iso_date(1_700_000_000), "2023-11-14");
        assert_eq!(iso_date(1_796_688_000), "2026-12-08");
    }

    #[test]
    fn the_day_rolls_over_at_midnight_utc() {
        assert_eq!(iso_date(86_399), "1970-01-01");
        assert_eq!(iso_date(86_400), "1970-01-02");
        assert_eq!(iso_datetime(0), "1970-01-01 00:00:00");
        assert_eq!(iso_datetime(86_399), "1970-01-01 23:59:59");
        assert_eq!(iso_datetime(1_796_688_000), "2026-12-08 00:00:00");
        assert_eq!(iso_datetime(1_796_688_000 + 3_723), "2026-12-08 01:02:03");
    }

    #[test]
    fn the_end_of_a_leap_year_and_a_century_year_that_is_not_one() {
        assert_eq!(iso_date(1_709_164_800), "2024-02-29");
        assert_eq!(iso_date(1_709_251_200), "2024-03-01");
        // 2100 is not a leap year: 28 February is followed by 1 March.
        assert_eq!(iso_date(4_107_456_000), "2100-02-28");
        assert_eq!(iso_date(4_107_542_400), "2100-03-01");
    }
}
