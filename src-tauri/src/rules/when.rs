//! Until when a rule snoozes, and when it reminds. A rule is written once and
//! runs for years, so it names a day and not a date. The hours are those of
//! the snooze menu (`src/features/snooze/when.ts`).

use chrono::{DateTime, Datelike, Days, TimeZone, Timelike, Weekday};

const MORNING: u32 = 8;
const EVENING: u32 = 18;
/// From then on “this evening” is the next one.
const LATE: u32 = 17;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Until {
    Evening,
    Tomorrow,
    /// The next one, never today.
    Day(Weekday),
}

/// `evening`, `tomorrow`, or a weekday such as `monday`.
pub fn parse(value: &str) -> Option<Until> {
    match value {
        "evening" => Some(Until::Evening),
        "tomorrow" => Some(Until::Tomorrow),
        // chrono also takes “mon” and “MONDAY”, which nothing here writes.
        day if day.ends_with("day") && day == day.to_lowercase() => {
            day.parse().ok().map(Until::Day)
        }
        _ => None,
    }
}

impl Until {
    pub fn after<Tz: TimeZone>(self, now: &DateTime<Tz>) -> i64 {
        match self {
            Self::Evening => at(now, u64::from(now.hour() >= LATE), EVENING),
            Self::Tomorrow => at(now, 1, MORNING),
            Self::Day(day) => {
                let ahead = day.days_since(now.weekday());
                at(now, u64::from(if ahead == 0 { 7 } else { ahead }), MORNING)
            }
        }
    }
}

/// The morning, so many days from now.
pub fn morning_in<Tz: TimeZone>(now: &DateTime<Tz>, days: u64) -> i64 {
    at(now, days, MORNING)
}

fn at<Tz: TimeZone>(now: &DateTime<Tz>, days: u64, hour: u32) -> i64 {
    let day = now.date_naive() + Days::new(days);
    // In the night when the clock changes an hour is missing, never this one.
    day.and_hms_opt(hour, 0, 0)
        .and_then(|t| now.timezone().from_local_datetime(&t).earliest())
        .map_or(now.timestamp_millis(), |t| t.timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn a_day_is_the_next_one_and_the_evening_is_never_over() {
        // A Monday.
        let at = |hour| Utc.with_ymd_and_hms(2026, 3, 2, hour, 30, 0).unwrap();
        let after = |value: &str, hour| {
            let ms = parse(value).unwrap().after(&at(hour));
            let time = Utc.timestamp_millis_opt(ms).unwrap();
            time.format("%a %d %H:%M").to_string()
        };
        assert_eq!(after("evening", 9), "Mon 02 18:00");
        assert_eq!(after("evening", 17), "Tue 03 18:00");
        assert_eq!(after("tomorrow", 23), "Tue 03 08:00");
        assert_eq!(after("friday", 9), "Fri 06 08:00");
        assert_eq!(after("monday", 1), "Mon 09 08:00");
        for bad in ["", "someday", "Monday", "mon", "next week", "today"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(
            morning_in(&at(20), 3),
            at(8).timestamp_millis() + 3 * 86_400_000 - 1_800_000
        );
    }
}
