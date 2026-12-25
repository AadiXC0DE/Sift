//! Repeating events (RFC 5545 `RRULE`), as calendars use them: daily, weekly,
//! monthly and yearly. Rules by the hour, minute, second or week number are
//! not in any calendar people share, and are read as “no rule”.
//!
//! Everything here is wall-clock time. That is what makes a meeting at nine
//! stay at nine when the clocks change; the zone is applied afterwards.

use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

/// Days, weeks, months or years looked at for one request. Enough for a daily
/// event that is a hundred years old.
const MAX_PERIODS: i64 = 40_000;
const LAST_YEAR: i32 = 2200;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<usize>,
    /// Inclusive.
    until: Option<Until>,
    by_month: Vec<i64>,
    by_month_day: Vec<i64>,
    by_year_day: Vec<i64>,
    /// With `2` for the second one in the month and `-1` for the last.
    by_day: Vec<(i64, Weekday)>,
    by_set_pos: Vec<i64>,
    week_start: Weekday,
}

/// The end of a rule, in the wall clock of the event once [`Rule::localize`]
/// has been called.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Until {
    at: NaiveDateTime,
    utc: bool,
}

impl Rule {
    pub fn parse(value: &str) -> Option<Self> {
        let mut rule = Self {
            freq: Freq::Daily,
            interval: 1,
            count: None,
            until: None,
            by_month: vec![],
            by_month_day: vec![],
            by_year_day: vec![],
            by_day: vec![],
            by_set_pos: vec![],
            week_start: Weekday::Mon,
        };
        let mut freq = None;
        for part in value.split(';').filter(|p| !p.trim().is_empty()) {
            let (name, value) = part.split_once('=')?;
            let value = value.trim().to_ascii_uppercase();
            let numbers = |least: i64, most: i64| -> Option<Vec<i64>> {
                value
                    .split(',')
                    .map(|n| n.trim().parse::<i64>().ok())
                    .map(|n| n.filter(|n| (least..=most).contains(n) && *n != 0))
                    .collect()
            };
            match name.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    freq = Some(match value.as_str() {
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        _ => return None,
                    })
                }
                "INTERVAL" => rule.interval = value.parse::<i64>().ok()?.clamp(1, 10_000),
                "COUNT" => rule.count = Some(value.parse().ok()?),
                "UNTIL" => {
                    let (at, date_only, utc) = super::event::read_time(&value)?;
                    rule.until = Some(Until {
                        // The whole last day counts.
                        at: if date_only { end_of(at.date()) } else { at },
                        utc: utc && !date_only,
                    });
                }
                "BYMONTH" => rule.by_month = numbers(1, 12)?,
                "BYMONTHDAY" => rule.by_month_day = numbers(-31, 31)?,
                "BYYEARDAY" => rule.by_year_day = numbers(-366, 366)?,
                "BYSETPOS" => rule.by_set_pos = numbers(-366, 366)?,
                "BYDAY" => rule.by_day = value.split(',').map(weekday).collect::<Option<_>>()?,
                "WKST" => rule.week_start = weekday(&value)?.1,
                "BYWEEKNO" | "BYHOUR" | "BYMINUTE" | "BYSECOND" => return None,
                _ => {}
            }
        }
        rule.freq = freq?;
        Some(rule)
    }

    /// Turn an end given in UTC into the wall clock of the event.
    pub fn localize(&mut self, to_local: impl Fn(NaiveDateTime) -> NaiveDateTime) {
        if let Some(until) = self.until.as_mut().filter(|u| u.utc) {
            until.at = to_local(until.at);
            until.utc = false;
        }
    }

    /// When the event starts, for starts from `after` to `before`. The first
    /// start always counts, whether or not it fits the rule.
    pub fn starts(
        &self,
        first: NaiveDateTime,
        after: NaiveDateTime,
        before: NaiveDateTime,
    ) -> Vec<NaiveDateTime> {
        let mut found = vec![];
        let mut counted = 1usize;
        if first >= after && first <= before {
            found.push(first);
        }
        // How often it happened before matters only when it is counted.
        let mut period = match self.count {
            Some(_) => 0,
            None => self.period_before(first.date(), after.date()),
        };
        let last_period = period + MAX_PERIODS;
        while period <= last_period {
            let Some((begins, days)) = self.period(first.date(), period) else {
                break;
            };
            if begins.and_time(NaiveTime::MIN) > before || begins.year() > LAST_YEAR {
                break;
            }
            for day in days {
                let start = day.and_time(first.time());
                if start <= first {
                    continue;
                }
                if self.count.is_some_and(|c| counted >= c)
                    || self.until.is_some_and(|u| start > u.at)
                {
                    return found;
                }
                counted += 1;
                if start >= after && start <= before {
                    found.push(start);
                }
            }
            period += 1;
        }
        found
    }

    /// A period that is surely not after `day`.
    fn period_before(&self, first: NaiveDate, day: NaiveDate) -> i64 {
        let days = (day - first).num_days();
        let passed = match self.freq {
            Freq::Daily => days,
            Freq::Weekly => days / 7,
            Freq::Monthly => days / 31,
            Freq::Yearly => days / 366,
        };
        (passed / self.interval - 1).max(0)
    }

    /// The days of one day, week, month or year that fit, in order, and the
    /// first day it can have. None past the end of the calendar.
    fn period(&self, first: NaiveDate, index: i64) -> Option<(NaiveDate, Vec<NaiveDate>)> {
        let steps = index.checked_mul(self.interval)?;
        let (begins, mut days) = match self.freq {
            Freq::Daily => {
                let day = plus_days(first, steps)?;
                let fits = self.month_fits(day)
                    && (self.by_month_day.is_empty() || self.month_day_fits(day))
                    && (self.by_day.is_empty() || self.weekday_fits(day));
                (day, if fits { vec![day] } else { vec![] })
            }
            Freq::Weekly => {
                let back = first.weekday().days_since(self.week_start);
                let monday = plus_days(first, steps.checked_mul(7)? - i64::from(back))?;
                let days = (0..7)
                    .filter_map(|n| plus_days(monday, n))
                    .filter(|d| self.month_fits(*d))
                    .filter(|d| match self.by_day.is_empty() {
                        true => d.weekday() == first.weekday(),
                        false => self.weekday_fits(*d),
                    })
                    .collect();
                (monday, days)
            }
            Freq::Monthly => {
                let month = i64::from(first.month0()) + steps;
                let year = i64::from(first.year()) + month.div_euclid(12);
                let begins = date(year, month.rem_euclid(12) + 1, 1)?;
                let days = match self.month_fits(begins) {
                    true => self.in_month(begins, first),
                    false => vec![],
                };
                (begins, days)
            }
            Freq::Yearly => {
                let begins = date(i64::from(first.year()) + steps, 1, 1)?;
                (begins, self.in_year(begins, first))
            }
        };
        days.sort_unstable();
        days.dedup();
        if !self.by_set_pos.is_empty() {
            let len = days.len() as i64;
            let mut chosen: Vec<i64> = self
                .by_set_pos
                .iter()
                .map(|n| if *n > 0 { n - 1 } else { len + n })
                .filter(|n| (0..len).contains(n))
                .collect();
            chosen.sort_unstable();
            chosen.dedup();
            days = chosen.into_iter().map(|n| days[n as usize]).collect();
        }
        Some((begins, days))
    }

    fn month_fits(&self, day: NaiveDate) -> bool {
        self.by_month.is_empty() || self.by_month.contains(&i64::from(day.month()))
    }

    fn month_day_fits(&self, day: NaiveDate) -> bool {
        let from_start = i64::from(day.day());
        let from_end = from_start - i64::from(day.num_days_in_month()) - 1;
        (self.by_month_day.iter()).any(|n| *n == from_start || *n == from_end)
    }

    fn weekday_fits(&self, day: NaiveDate) -> bool {
        self.by_day.iter().any(|(_, w)| *w == day.weekday())
    }

    /// Whether `day` is one of the days in `BYDAY`, counted within `days`.
    fn nth_weekday_fits(&self, day: NaiveDate, days: &[NaiveDate]) -> bool {
        self.by_day.iter().any(|(nth, weekday)| {
            if day.weekday() != *weekday {
                return false;
            }
            let same = || days.iter().filter(|d| d.weekday() == *weekday);
            match nth {
                0 => true,
                1.. => same().nth(*nth as usize - 1) == Some(&day),
                _ => same().rev().nth(nth.unsigned_abs() as usize - 1) == Some(&day),
            }
        })
    }

    fn in_month(&self, begins: NaiveDate, first: NaiveDate) -> Vec<NaiveDate> {
        let all: Vec<_> = (0..i64::from(begins.num_days_in_month()))
            .filter_map(|n| plus_days(begins, n))
            .collect();
        let same_day = self.by_day.is_empty() && self.by_month_day.is_empty();
        all.iter()
            .copied()
            .filter(|d| !same_day || d.day() == first.day())
            .filter(|d| self.by_month_day.is_empty() || self.month_day_fits(*d))
            .filter(|d| self.by_day.is_empty() || self.nth_weekday_fits(*d, &all))
            .collect()
    }

    fn in_year(&self, begins: NaiveDate, first: NaiveDate) -> Vec<NaiveDate> {
        let year = i64::from(begins.year());
        if !self.by_year_day.is_empty() {
            let length = days_in_year(begins);
            return (self.by_year_day.iter())
                .map(|n| if *n > 0 { n - 1 } else { length + n })
                .filter(|n| (0..length).contains(n))
                .filter_map(|n| plus_days(begins, n))
                .filter(|d| self.month_fits(*d))
                .filter(|d| self.by_day.is_empty() || self.weekday_fits(*d))
                .collect();
        }
        if !self.by_month.is_empty() {
            return (self.by_month.iter())
                .filter_map(|m| date(year, *m, 1))
                .flat_map(|m| self.in_month(m, first))
                .collect();
        }
        if !self.by_day.is_empty() || !self.by_month_day.is_empty() {
            // Without a month, the second Monday is that of the year.
            let all: Vec<_> = (0..days_in_year(begins))
                .filter_map(|n| plus_days(begins, n))
                .collect();
            return (all.iter().copied())
                .filter(|d| self.by_month_day.is_empty() || self.month_day_fits(*d))
                .filter(|d| self.by_day.is_empty() || self.nth_weekday_fits(*d, &all))
                .collect();
        }
        // 29 February only comes in a leap year.
        date(year, first.month().into(), first.day().into())
            .into_iter()
            .collect()
    }

    /// The rule as a person would say it.
    pub fn describe(&self, first: NaiveDate) -> String {
        let weekdays: Vec<Weekday> = self.by_day.iter().map(|(_, w)| *w).collect();
        let is_workweek = weekdays.len() == 5
            && !weekdays.contains(&Weekday::Sat)
            && !weekdays.contains(&Weekday::Sun);
        let every = |one: &str, many: &str| match self.interval {
            1 => format!("Every {one}"),
            n => format!("Every {n} {many}"),
        };
        let mut text = match self.freq {
            Freq::Daily | Freq::Weekly if is_workweek && self.interval == 1 => {
                "Every weekday".into()
            }
            Freq::Daily => every("day", "days"),
            Freq::Weekly => {
                let mut on = if weekdays.is_empty() {
                    vec![first.weekday()]
                } else {
                    weekdays
                };
                on.sort_by_key(Weekday::num_days_from_monday);
                format!(
                    "{} on {}",
                    every("week", "weeks"),
                    list(on.iter().map(|w| weekday_name(*w).to_string()))
                )
            }
            Freq::Monthly => format!(
                "{} on {}",
                every("month", "months"),
                self.days_of_month(first)
            ),
            Freq::Yearly if self.by_day.is_empty() => {
                format!("{} on {}", every("year", "years"), first.format("%-d %B"))
            }
            Freq::Yearly => format!(
                "{} on {} of {}",
                every("year", "years"),
                self.days_of_month(first),
                first.format("%B")
            ),
        };
        if let Some(count) = self.count {
            text.push_str(&format!(", {count} times"));
        } else if let Some(until) = &self.until {
            text.push_str(&until.at.format(" until %-d %B %Y").to_string());
        }
        text
    }

    fn days_of_month(&self, first: NaiveDate) -> String {
        let nth = |n: i64| match n {
            1 => "first".to_string(),
            2 => "second".to_string(),
            3 => "third".to_string(),
            4 => "fourth".to_string(),
            5 => "fifth".to_string(),
            -1 => "last".to_string(),
            -2 => "second to last".to_string(),
            n => format!("{}th from the end", -n),
        };
        if !self.by_day.is_empty() {
            let position = self.by_set_pos.first().copied().unwrap_or(0);
            if self.by_day.len() == 5 && position != 0 {
                return format!("the {} weekday", nth(position));
            }
            return list(self.by_day.iter().map(|(n, weekday)| {
                match if *n == 0 { position } else { *n } {
                    0 => format!("each {}", weekday_name(*weekday)),
                    n => format!("the {} {}", nth(n), weekday_name(*weekday)),
                }
            }));
        }
        if self.by_month_day.is_empty() {
            return format!("the {}", ordinal(first.day().into()));
        }
        list(self.by_month_day.iter().map(|n| match n {
            -1 => "the last day".into(),
            n if *n < 0 => format!("the {} day", nth(*n)),
            n => format!("the {}", ordinal(*n)),
        }))
    }
}

fn ordinal(n: i64) -> String {
    let ending = match (n % 10, n % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    format!("{n}{ending}")
}

fn list(items: impl Iterator<Item = String>) -> String {
    let items: Vec<String> = items.collect();
    match items.split_last() {
        None => String::new(),
        Some((only, [])) => only.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

fn weekday_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

/// `MO`, `2TU` or `-1FR`.
fn weekday(text: &str) -> Option<(i64, Weekday)> {
    let text = text.trim();
    let at = text.find(|c: char| c.is_ascii_alphabetic())?;
    let day = match &text[at..] {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    };
    let nth = match &text[..at] {
        "" => 0,
        n => n.parse().ok().filter(|n: &i64| n.abs() <= 53)?,
    };
    Some((nth, day))
}

fn date(year: i64, month: i64, day: i64) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(
        i32::try_from(year).ok()?,
        u32::try_from(month).ok()?,
        u32::try_from(day).ok()?,
    )
}

fn plus_days(day: NaiveDate, n: i64) -> Option<NaiveDate> {
    let days = Days::new(n.unsigned_abs());
    if n < 0 {
        day.checked_sub_days(days)
    } else {
        day.checked_add_days(days)
    }
}

fn days_in_year(day: NaiveDate) -> i64 {
    365 + i64::from(day.leap_year())
}

fn end_of(day: NaiveDate) -> NaiveDateTime {
    day.and_hms_opt(23, 59, 59).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        crate::calendar::event::read_time(text).unwrap().0
    }

    /// The starts as `MMDD`, all at the time of the first one.
    fn days(rule: &str, first: &str, after: &str, before: &str) -> String {
        let first = at(first);
        Rule::parse(rule)
            .unwrap()
            .starts(first, at(after), at(before))
            .iter()
            .map(|d| {
                assert_eq!(d.time(), first.time());
                d.format("%m%d").to_string()
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Every expectation here was also computed with python-dateutil.
    #[test]
    fn rules_give_the_days_other_calendars_give() {
        let year = ("20260101T000000", "20261231T235959");
        for (rule, first, (after, before), expected) in [
            (
                "FREQ=DAILY;INTERVAL=10;COUNT=4",
                "20260105T090000",
                year,
                "0105 0115 0125 0204",
            ),
            (
                "FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20260121T090000",
                "20260105T090000",
                year,
                "0105 0107 0112 0114 0119 0121",
            ),
            // The week starts on Sunday, which changes which weeks are skipped.
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU;WKST=SU;COUNT=4",
                "20260106T090000",
                year,
                "0106 0118 0120 0201",
            ),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU;WKST=MO;COUNT=4",
                "20260106T090000",
                year,
                "0106 0111 0120 0125",
            ),
            // Months without a 31st are skipped, not shortened.
            (
                "FREQ=MONTHLY",
                "20260131T090000",
                year,
                "0131 0331 0531 0731 0831 1031 1231",
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=3",
                "20260131T090000",
                year,
                "0131 0228 0331",
            ),
            (
                "FREQ=MONTHLY;BYDAY=2TU",
                "20260113T090000",
                ("20260301T000000", "20260630T000000"),
                "0310 0414 0512 0609",
            ),
            (
                "FREQ=MONTHLY;BYDAY=-1FR;COUNT=3",
                "20260130T090000",
                year,
                "0130 0227 0327",
            ),
            (
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4",
                "20260130T090000",
                year,
                "0130 0227 0331 0430",
            ),
            // Friday the 13th.
            (
                "FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13",
                "20260213T090000",
                year,
                "0213 0313 1113",
            ),
            (
                "FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU",
                "20200329T010000",
                ("20260101T000000", "20271231T000000"),
                "0329 0328",
            ),
            (
                "FREQ=YEARLY",
                "20240229T090000",
                ("20250101T000000", "20330101T000000"),
                "0229 0229",
            ),
            (
                "FREQ=YEARLY;BYYEARDAY=1,-1",
                "20260101T090000",
                year,
                "0101 1231",
            ),
            (
                "FREQ=YEARLY;BYDAY=20MO",
                "20260518T090000",
                ("20260101T000000", "20281231T000000"),
                "0518 0517 0515",
            ),
        ] {
            assert_eq!(days(rule, first, after, before), expected, "{rule}");
        }
    }

    #[test]
    fn an_old_event_is_found_without_walking_through_its_past() {
        let found = days(
            "FREQ=WEEKLY;INTERVAL=3;BYDAY=TH",
            "19990107T090000",
            "20260101T000000",
            "20260228T000000",
        );
        assert_eq!(found, "0115 0205 0226");
        let first = at("19000101T090000");
        let rule = Rule::parse("FREQ=DAILY;COUNT=999999999").unwrap();
        assert!(rule
            .starts(first, at("21000101T000000"), at("21000102T000000"))
            .is_empty());
        // The first of an event that does not fit its own rule still happens.
        assert_eq!(
            days(
                "FREQ=WEEKLY;BYDAY=FR;COUNT=2",
                "20260107T090000",
                "20260101",
                "20261231"
            ),
            "0107 0109"
        );
    }

    #[test]
    fn a_rule_that_cannot_be_read_is_no_rule() {
        for bad in [
            "",
            "FREQ=HOURLY",
            "FREQ=WEEKLY;BYDAY=XX",
            "FREQ=DAILY;COUNT=-1",
            "FREQ=YEARLY;BYWEEKNO=20",
            "FREQ=MONTHLY;BYMONTHDAY=0",
            "INTERVAL=2",
            "FREQ",
        ] {
            assert!(Rule::parse(bad).is_none(), "{bad}");
        }
        assert!(Rule::parse("freq=daily;interval=0;X-ODD=1").is_some());
    }

    #[test]
    fn rules_read_as_sentences() {
        let first = NaiveDate::from_ymd_opt(2026, 1, 22).unwrap();
        for (rule, words) in [
            ("FREQ=DAILY", "Every day"),
            ("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", "Every weekday"),
            ("FREQ=WEEKLY", "Every week on Thursday"),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=TH,MO,TU;COUNT=6",
                "Every 2 weeks on Monday, Tuesday and Thursday, 6 times",
            ),
            (
                "FREQ=MONTHLY;UNTIL=20270503T220000Z",
                "Every month on the 22nd until 3 May 2027",
            ),
            ("FREQ=MONTHLY;BYDAY=-1FR", "Every month on the last Friday"),
            (
                "FREQ=MONTHLY;BYDAY=TH;BYSETPOS=2",
                "Every month on the second Thursday",
            ),
            (
                "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
                "Every month on the last weekday",
            ),
            (
                "FREQ=MONTHLY;BYMONTHDAY=1,-1",
                "Every month on the 1st and the last day",
            ),
            ("FREQ=YEARLY", "Every year on 22 January"),
            (
                "FREQ=YEARLY;BYMONTH=1;BYDAY=4TH",
                "Every year on the fourth Thursday of January",
            ),
        ] {
            assert_eq!(Rule::parse(rule).unwrap().describe(first), words);
        }
    }
}
