//! Moments in words.

use std::time::{Duration, SystemTime};

/// Year, month and day of a day counted from 1 January 1970.
/// After Howard Hinnant's `civil_from_days`.
fn date(days: i64) -> (i64, usize, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let rest = day - (365 * year + year / 4 - year / 100);
    let part = (5 * rest + 2) / 153;
    let month = if part < 10 { part + 3 } else { part - 9 };
    (year + era * 400 + i64::from(month <= 2), month as usize, rest - (153 * part + 2) / 5 + 1)
}

fn seconds(at: SystemTime) -> i64 {
    at.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// For programs, such as `2026-12-25T18:30:00Z`.
pub fn exact(at: SystemTime) -> String {
    let s = seconds(at);
    let (year, month, day) = date(s.div_euclid(86_400));
    let s = s.rem_euclid(86_400);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// For people, such as "5 minutes ago".
pub fn ago(at: SystemTime) -> String {
    let past = at.elapsed().unwrap_or(Duration::ZERO).as_secs();
    let few = |n: u64, one: &str| if n == 1 { format!("1 {one} ago") } else { format!("{n} {one}s ago") };
    match past {
        0..60 => "just now".into(),
        60..3600 => few(past / 60, "minute"),
        3600..86_400 => few(past / 3600, "hour"),
        86_400..604_800 => few(past / 86_400, "day"),
        _ => {
            const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
            let (year, month, day) = date(seconds(at).div_euclid(86_400));
            format!("{day} {} {year}", MONTHS[month - 1])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_read_well() {
        let at = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        assert_eq!(exact(at(0)), "1970-01-01T00:00:00Z");
        assert_eq!(exact(at(951_782_400)), "2000-02-29T00:00:00Z");
        assert_eq!(exact(at(1_798_223_405)), "2026-12-25T18:30:05Z");
        assert_eq!(ago(at(951_782_400)), "29 February 2000");
        let before = |s: u64| ago(SystemTime::now() - Duration::from_secs(s));
        assert_eq!((before(5), before(61), before(7300), before(90_000)), ("just now".into(), "1 minute ago".into(), "2 hours ago".into(), "1 day ago".into()));
    }
}
