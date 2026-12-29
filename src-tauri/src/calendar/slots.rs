//! Free time. This is arithmetic, not a guess: a model only ever sees the
//! result.

use super::store::Hours;
use super::zone::Zone;
use chrono::{Datelike, Days, Duration, NaiveDateTime, Timelike};
use chrono_tz::Tz;
use serde::Serialize;

const MINUTE: i64 = 60_000;
/// How far ahead to look, and how much to offer.
const LOOK_AHEAD: u64 = 21;
const MAX_DAYS: usize = 4;
const MAX_RANGES: usize = 3;
/// Nobody can answer and be ready sooner than this.
const NOTICE: i64 = 3 * 60 * MINUTE;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FreeDay {
    /// `YYYY-MM-DD`
    pub day: String,
    pub free: Vec<FreeRange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct FreeRange {
    pub start: i64,
    pub end: i64,
}

/// The first few days with room for a meeting, within the user's hours.
/// `busy` may overlap and be in any order.
pub fn find(busy: &[(i64, i64)], hours: &Hours, now: i64, user: Tz) -> Vec<FreeDay> {
    let zone = Zone::Named(user);
    let length = i64::from(hours.length.max(5)) * MINUTE;
    let mut busy = busy.to_vec();
    busy.sort_unstable();
    let today = zone.local(now, user).date();
    let mut found = vec![];
    for n in 0..LOOK_AHEAD {
        let Some(day) = today.checked_add_days(Days::new(n)) else {
            break;
        };
        if !hours.days.contains(&day.weekday().number_from_monday()) {
            continue;
        }
        let midnight = day.and_hms_opt(0, 0, 0).unwrap_or_default();
        let at = |minutes: u32| zone.instant(midnight + Duration::minutes(minutes.into()), user);
        let (mut from, until) = (at(hours.start).max(now + NOTICE), at(hours.end));
        let mut free = vec![];
        for (start, end) in busy.iter().copied().chain([(until, until)]) {
            if start.min(until) > from {
                free.extend(quarters(from, start.min(until), length, user));
            }
            from = from.max(end);
            if from >= until {
                break;
            }
        }
        // The longest say most, but they are listed as the day goes.
        if free.len() > MAX_RANGES {
            free.sort_by_key(|r| r.start - r.end);
            free.truncate(MAX_RANGES);
            free.sort_by_key(|r| r.start);
        }
        if !free.is_empty() {
            found.push(FreeDay {
                day: day.format("%Y-%m-%d").to_string(),
                free,
            });
        }
        if found.len() == MAX_DAYS {
            break;
        }
    }
    found
}

pub fn horizon(now: i64) -> i64 {
    now + (LOOK_AHEAD as i64 + 1) * 24 * 60 * MINUTE
}

/// Start and end on a quarter of an hour, when enough is left.
fn quarters(start: i64, end: i64, length: i64, user: Tz) -> Option<FreeRange> {
    let past = |ms: i64| {
        let local: NaiveDateTime = Zone::Named(user).local(ms, user);
        i64::from(local.minute() % 15) * MINUTE + ms.rem_euclid(MINUTE)
    };
    let start = match past(start) {
        0 => start,
        over => start - over + 15 * MINUTE,
    };
    let end = end - past(end);
    (end - start >= length).then_some(FreeRange { start, end })
}

/// Whether the user's own words ask for a time to meet. Sift decides this, so
/// free times go to a model only with a request that needs them.
pub fn wants_times(wish: &str) -> bool {
    const WORDS: &[&str] = &[
        "meet",
        "meeting",
        "meetings",
        "call",
        "schedule",
        "reschedule",
        "availability",
        "available",
        "slot",
        "slots",
        "appointment",
        "times",
        "calendar",
        "coffee",
        "lunch",
        // German, Swedish, French, Spanish, Dutch
        "treffen",
        "termin",
        "termine",
        "besprechung",
        "anruf",
        "möte",
        "träffas",
        "tider",
        "samtal",
        "réunion",
        "rendez-vous",
        "rencontrer",
        "appel",
        "créneaux",
        "reunión",
        "reunirnos",
        "cita",
        "llamada",
        "horarios",
        "afspraak",
        "vergadering",
        "afspreken",
    ];
    wish.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .any(|word| WORDS.contains(&word))
}

/// Whether somebody's message is about a day or a time, so that an answer has
/// to know whether the user is free then.
pub fn names_a_time(text: &str) -> bool {
    const DAYS: &[&str] = &[
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "tomorrow",
        "tonight",
        "o'clock",
        "montag",
        "dienstag",
        "mittwoch",
        "donnerstag",
        "freitag",
        "samstag",
        "sonntag",
        "morgen",
        "uhr",
        "måndag",
        "tisdag",
        "onsdag",
        "torsdag",
        "fredag",
        "lördag",
        "söndag",
        "imorgon",
        "lundi",
        "mardi",
        "mercredi",
        "jeudi",
        "vendredi",
        "samedi",
        "dimanche",
        "demain",
        "lunes",
        "martes",
        "miércoles",
        "jueves",
        "viernes",
        "sábado",
        "domingo",
        "mañana",
        "maandag",
        "dinsdag",
        "woensdag",
        "donderdag",
        "vrijdag",
        "zaterdag",
        "zondag",
    ];
    let clock = |word: &str| {
        word.split_once(':')
            .is_some_and(|(h, m)| h.parse().is_ok_and(|h: u8| h < 24) && m.len() == 2)
    };
    let text = text.to_lowercase().replace('’', "'");
    wants_times(&text)
        || text
            .split(|c: char| !(c.is_alphanumeric() || matches!(c, ':' | '\'')))
            .any(|word| DAYS.contains(&word) || clock(word))
}

/// How many days ahead a model is told about.
const TOLD_DAYS: u64 = 12;

/// For a model: when the user is taken on each of the coming days, and nothing
/// about what it is.
pub fn taken_as_data(busy: &[(i64, i64)], now: i64, user: Tz) -> serde_json::Value {
    let zone = Zone::Named(user);
    let today = zone.local(now, user).date();
    let lines = (0..TOLD_DAYS).filter_map(|n| {
        let day = today.checked_add_days(Days::new(n))?;
        let begins = zone.instant(day.and_hms_opt(0, 0, 0)?, user);
        let ends = zone.instant(
            day.checked_add_days(Days::new(1))?.and_hms_opt(0, 0, 0)?,
            user,
        );
        let mut spans: Vec<(i64, i64)> = Vec::new();
        let mut own: Vec<(i64, i64)> = busy
            .iter()
            .filter(|(from, to)| *from < ends && *to > begins)
            .map(|(from, to)| (*from.max(&begins), *to.min(&ends)))
            .collect();
        own.sort_unstable();
        for (from, to) in own {
            match spans.last_mut() {
                Some(last) if from <= last.1 => last.1 = last.1.max(to),
                _ => spans.push((from, to)),
            }
        }
        let clock = |ms| zone.local(ms, user).format("%H:%M").to_string();
        let said: Vec<String> = spans
            .iter()
            .map(|(from, to)| match (*from == begins, *to == ends) {
                (true, true) => "all day".into(),
                (_, true) => format!("{}–24:00", clock(*from)),
                _ => format!("{}–{}", clock(*from), clock(*to)),
            })
            .collect();
        let said = if said.is_empty() {
            "nothing".into()
        } else {
            said.join(", ")
        };
        Some(format!("{}: {said}", day.format("%A %-d %B %Y")))
    });
    serde_json::json!({ "zone": user.name(), "days": lines.collect::<Vec<_>>() })
}

/// For a model: one line for each day, and the zone.
pub fn as_data(days: &[FreeDay], user: Tz) -> serde_json::Value {
    let clock = |ms| Zone::Named(user).local(ms, user);
    let lines: Vec<String> = days
        .iter()
        .filter_map(|d| {
            let ranges: Vec<String> = (d.free.iter())
                .map(|r| {
                    let (start, end) = (clock(r.start), clock(r.end));
                    format!("{}–{}", start.format("%H:%M"), end.format("%H:%M"))
                })
                .collect();
            let day = clock(d.free.first()?.start).format("%A %-d %B %Y");
            Some(format!("{day}: {}", ranges.join(", ")))
        })
        .collect();
    serde_json::json!({ "zone": user.name(), "times": lines })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOCKHOLM: Tz = chrono_tz::Europe::Stockholm;

    fn ms(text: &str) -> i64 {
        let (at, _, _) = super::super::event::read_time(text).unwrap();
        Zone::Named(STOCKHOLM).instant(at, STOCKHOLM)
    }

    fn offered(busy: &[(&str, &str)], hours: &Hours, now: &str) -> Vec<String> {
        let busy: Vec<_> = busy.iter().map(|(a, b)| (ms(a), ms(b))).collect();
        let found = find(&busy, hours, ms(now), STOCKHOLM);
        as_data(&found, STOCKHOLM)["times"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap().replace(" 2026", ""))
            .collect()
    }

    #[test]
    fn free_time_is_what_is_left_of_the_working_day() {
        let busy = [
            // Overlapping, out of order, and one across midnight.
            ("20260116T100000", "20260116T113500"),
            ("20260116T093000", "20260116T103000"),
            ("20260116T150000", "20260117T090000"),
            ("20260119T090000", "20260119T170000"),
            ("20260120T091000", "20260120T165000"),
        ];
        assert_eq!(
            offered(&busy, &Hours::default(), "20260115T121000"),
            [
                // Three hours from now, on the next quarter.
                "Thursday 15 January: 15:15–17:00",
                "Friday 16 January: 09:00–09:30, 11:45–15:00",
                // Saturday, Sunday and the full Monday are left out, and ten
                // minutes at either end of Tuesday are no meeting.
                "Wednesday 21 January: 09:00–17:00",
                "Thursday 22 January: 09:00–17:00",
            ]
        );
    }

    #[test]
    fn what_is_taken_is_told_without_what_it_is() {
        let busy = [
            ("20260116T100000", "20260116T113000"),
            ("20260116T093000", "20260116T103000"),
            ("20260117T200000", "20260119T000000"),
        ]
        .map(|(a, b)| (ms(a), ms(b)));
        let data = taken_as_data(&busy, ms("20260115T121000"), STOCKHOLM);
        assert_eq!(data["zone"], "Europe/Stockholm");
        let days = data["days"].as_array().unwrap();
        assert_eq!(days.len(), 12);
        assert_eq!(
            days[..5],
            [
                "Thursday 15 January 2026: nothing",
                "Friday 16 January 2026: 09:30–11:30",
                "Saturday 17 January 2026: 20:00–24:00",
                "Sunday 18 January 2026: all day",
                "Monday 19 January 2026: nothing",
            ]
        );
    }

    #[test]
    fn a_day_or_an_hour_is_noticed() {
        for text in [
            "Is Thursday at three fine?",
            "um 15:30?",
            "Passt es morgen?",
            "Can we meet?",
        ] {
            assert!(names_a_time(text), "{text}");
        }
        for text in ["What did it cost?", "ratio 16:9 or 300:20", "Thanks!"] {
            assert!(!names_a_time(text), "{text}");
        }
    }

    #[test]
    fn hours_stay_the_same_when_the_clocks_change() {
        let hours = Hours {
            days: vec![7],
            start: 60,
            end: 240,
            length: 60,
        };
        let found = find(&[], &hours, ms("20260327T090000"), STOCKHOLM);
        // On 29 March the hour from two to three does not exist.
        assert_eq!(found[0].free[0].end - found[0].free[0].start, 120 * MINUTE);
        assert_eq!(found[1].free[0].end - found[1].free[0].start, 180 * MINUTE);
    }

    #[test]
    fn a_long_meeting_needs_a_long_gap_and_no_days_mean_no_offer() {
        let mut hours = Hours {
            length: 120,
            ..Default::default()
        };
        let busy = [
            ("20260116T103000", "20260116T113000"),
            ("20260116T130000", "20260116T140000"),
        ];
        assert_eq!(
            offered(&busy, &hours, "20260115T170000")[0],
            "Friday 16 January: 14:00–17:00"
        );
        hours.days.clear();
        assert!(offered(&busy, &hours, "20260115T170000").is_empty());
    }

    #[test]
    fn only_a_wish_about_meeting_asks_for_times() {
        for yes in [
            "suggest a call next week",
            "Can we meet?",
            "schlag einen Termin vor",
            "föreslå ett möte",
        ] {
            assert!(wants_times(yes), "{yes}");
        }
        for no in [
            "",
            "say thanks, the metering works",
            "no, too expensive",
            "recall the offer",
        ] {
            assert!(!wants_times(no), "{no}");
        }
    }
}
