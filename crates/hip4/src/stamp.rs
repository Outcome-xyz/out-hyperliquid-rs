//! Template date stamps: `YYYYMMDD` and `YYYYMMDD-HHMM`, always UTC.

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

/// Parses a `YYYYMMDD` or `YYYYMMDD-HHMM` UTC stamp.
///
/// Out-of-range parts are refused rather than rolled over. A rolling parse would turn month
/// 13 into the following January and `20260231` into 2 March, quietly deploying a market
/// that expires on a different day than the one asked for.
#[must_use]
pub fn parse_stamp(stamp: &str) -> Option<DateTime<Utc>> {
    let (day, time) = match stamp.split_once('-') {
        Some((day, time)) => (day, Some(time)),
        None => (stamp, None),
    };

    if day.len() != 8 || !day.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i32 = day[0..4].parse().ok()?;
    let month: u32 = day[4..6].parse().ok()?;
    let date: u32 = day[6..8].parse().ok()?;

    let (hour, minute) = match time {
        None => (0, 0),
        Some(time) => {
            if time.len() != 4 || !time.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let hour: u32 = time[0..2].parse().ok()?;
            let minute: u32 = time[2..4].parse().ok()?;
            if hour > 23 || minute > 59 {
                return None;
            }
            (hour, minute)
        }
    };

    // `from_ymd_opt` rejects a day that does not exist in that month, which is the check a
    // rolling constructor would skip.
    NaiveDate::from_ymd_opt(year, month, date)?
        .and_hms_opt(hour, minute, 0)
        .map(|naive| Utc.from_utc_datetime(&naive))
}

/// Whether a stamp carries a time component, which is how the `date` and `dateTime` hints
/// are told apart.
#[must_use]
pub fn stamp_has_time(stamp: &str) -> bool {
    stamp.contains('-')
}

/// Formats a UTC instant as `YYYYMMDD-HHMM`, for a `dateTime` keyword.
#[must_use]
pub fn format_stamp(at: DateTime<Utc>) -> String {
    at.format("%Y%m%d-%H%M").to_string()
}

/// Formats a UTC instant as `YYYYMMDD`, for a `date` keyword.
#[must_use]
pub fn format_day_stamp(at: DateTime<Utc>) -> String {
    at.format("%Y%m%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_forms_parse() {
        let day = parse_stamp("20260901").unwrap();
        assert_eq!(format_day_stamp(day), "20260901");
        assert_eq!(format_stamp(day), "20260901-0000");

        let moment = parse_stamp("20260901-1230").unwrap();
        assert_eq!(format_stamp(moment), "20260901-1230");
    }

    #[test]
    fn out_of_range_parts_are_refused_not_rolled_over() {
        // Each of these would silently become a different, valid date under a rolling parse.
        assert!(parse_stamp("20261301").is_none(), "month 13");
        assert!(parse_stamp("20260231").is_none(), "31 February");
        assert!(parse_stamp("20260431").is_none(), "31 April");
        assert!(parse_stamp("20260900").is_none(), "day zero");
        assert!(parse_stamp("20260001").is_none(), "month zero");
        assert!(parse_stamp("20260901-2400").is_none(), "hour 24");
        assert!(parse_stamp("20260901-1260").is_none(), "minute 60");
    }

    #[test]
    fn leap_days_follow_the_calendar() {
        assert!(parse_stamp("20240229").is_some(), "2024 is a leap year");
        assert!(parse_stamp("20260229").is_none(), "2026 is not");
    }

    #[test]
    fn malformed_stamps_are_refused() {
        for bad in [
            "",
            "2026",
            "202609011",
            "2026-09-01",
            "20260901-12",
            "20260901-12300",
            "abcdefgh",
            "2026090a",
            "20260901-12ab",
            " 20260901",
            "20260901-",
        ] {
            assert!(parse_stamp(bad).is_none(), "{bad:?} should not parse");
        }
    }

    #[test]
    fn a_time_component_is_detectable() {
        assert!(!stamp_has_time("20260901"));
        assert!(stamp_has_time("20260901-1200"));
    }
}
