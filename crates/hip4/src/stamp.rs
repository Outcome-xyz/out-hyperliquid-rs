//! Template date stamps: `YYYYMMDD` and `YYYYMMDD-HHMM`, always UTC.

use time::{Date, OffsetDateTime};

/// Parses a `YYYYMMDD` or `YYYYMMDD-HHMM` UTC stamp.
///
/// Out-of-range parts are refused rather than rolled over. A rolling parse would turn month
/// 13 into the following January and `20260231` into 2 March, quietly deploying a market
/// that expires on a different day than the one asked for.
#[must_use]
pub fn parse_stamp(stamp: &str) -> Option<OffsetDateTime> {
    let (day, time) = match stamp.split_once('-') {
        Some((day, time)) => (day, Some(time)),
        None => (stamp, None),
    };

    if day.len() != 8 || !day.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i32 = day[0..4].parse().ok()?;
    let month: u8 = day[4..6].parse().ok()?;
    let date: u8 = day[6..8].parse().ok()?;

    let (hour, minute) = match time {
        None => (0, 0),
        Some(time) => {
            if time.len() != 4 || !time.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let hour: u8 = time[0..2].parse().ok()?;
            let minute: u8 = time[2..4].parse().ok()?;
            if hour > 23 || minute > 59 {
                return None;
            }
            (hour, minute)
        }
    };

    Date::from_calendar_date(year, month.try_into().ok()?, date)
        .ok()?
        .with_hms(hour, minute, 0)
        .ok()
        .map(time::PrimitiveDateTime::assume_utc)
}

/// Whether a stamp carries a time component, which is how the `date` and `dateTime` hints
/// are told apart.
#[must_use]
pub fn stamp_has_time(stamp: &str) -> bool {
    stamp.contains('-')
}

/// Formats a UTC instant as `YYYYMMDD-HHMM`, for a `dateTime` keyword.
///
/// # Panics
///
/// Panics if the UTC date is outside the range supported by `time`.
#[must_use]
pub fn format_stamp(at: OffsetDateTime) -> String {
    let utc = at.to_utc();
    format!(
        "{}-{:02}{:02}",
        format_day_stamp(at),
        utc.hour(),
        utc.minute()
    )
}

/// Formats a UTC instant as `YYYYMMDD`, for a `date` keyword.
///
/// # Panics
///
/// Panics if the UTC date is outside the range supported by `time`.
#[must_use]
pub fn format_day_stamp(at: OffsetDateTime) -> String {
    let (year, month, day) = at.to_utc().to_calendar_date();
    // A negative year has four digits plus the sign, as in ISO 8601.
    let width = if year < 0 { 5 } else { 4 };
    format!("{year:0width$}{:02}{day:02}", u8::from(month))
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
    fn formatting_uses_the_utc_calendar_day() {
        let local = parse_stamp("20260101-2330")
            .unwrap()
            .to_offset(time::UtcOffset::from_hms(2, 0, 0).unwrap());
        assert_eq!(local.day(), 2);
        assert_eq!(format_stamp(local), "20260101-2330");
        assert_eq!(format_day_stamp(local), "20260101");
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
