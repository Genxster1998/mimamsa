//! Dates and times as text: 2024-02-29 13:45:00. Written like this they sort
//! in the right order, and every program can read them.

const DAY: f64 = 86_400.0;

/// The year, month and day that is this many days after 1 January 1970.
/// After Howard Hinnant's `civil_from_days`.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// The day that comes this many days after 1 January 1970.
pub(crate) fn date(days: i64) -> String {
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The moment that comes this many seconds after the start of 1970.
pub(crate) fn moment(seconds: f64) -> String {
    // Anything finer than a millisecond is only noise.
    let seconds = (seconds * 1000.0).round() / 1000.0;
    let days = (seconds / DAY).floor();
    format!("{} {}", date(days as i64), clock(seconds - days * DAY))
}

/// A time of day, or a length of time.
pub(crate) fn clock(seconds: f64) -> String {
    let sign = if seconds < 0.0 { "-" } else { "" };
    let thousandths = (seconds.abs() * 1000.0).round() as u64;
    let (whole, rest) = (thousandths / 1000, thousandths % 1000);
    let rest = if rest == 0 { String::new() } else { format!(".{rest:03}") };
    format!("{sign}{:02}:{:02}:{:02}{rest}", whole / 3600, whole / 60 % 60, whole % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right() {
        for (days, text) in [
            (0, "1970-01-01"),
            (-1, "1969-12-31"),
            (19_782, "2024-02-29"),
            (19_783, "2024-03-01"),
            (-3653, "1960-01-01"),
            (-141_428, "1582-10-14"),
            (11_016, "2000-02-29"),
            (47_540, "2100-02-28"),
            (47_541, "2100-03-01"),
        ] {
            assert_eq!(date(days), text);
        }
        assert_eq!(moment(19_782.0 * DAY + 49_500.0), "2024-02-29 13:45:00");
        assert_eq!(moment(-0.5), "1969-12-31 23:59:59.500");
        assert_eq!(moment(1e9 + 0.000_01), "2001-09-09 01:46:40");
        assert_eq!((clock(90_061.0), clock(-61.25)), ("25:01:01".into(), "-00:01:01.250".into()));
    }
}
