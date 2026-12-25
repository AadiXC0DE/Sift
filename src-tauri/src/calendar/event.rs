//! What an event is, and when it happens.

use super::ics::{self, Component, Item, Property};
use super::links;
use super::recur::Rule;
use super::zone::{Zone, Zones};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use chrono_tz::Tz;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

const DAY: i64 = 86_400_000;
const MAX_PEOPLE: usize = 300;
/// Events of one calendar shown for one request.
const MAX_INSTANCES: usize = 2_000;

/// `20260115`, `20260115T090000` or `20260115T080000Z`: the time, whether it
/// is a whole day, and whether it is UTC.
pub fn read_time(text: &str) -> Option<(NaiveDateTime, bool, bool)> {
    let text = text.trim();
    let (text, utc) = match text.strip_suffix(['Z', 'z']) {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let number = |s: &str| {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    let (day, time) = match text.split_once(['T', 't']) {
        Some((day, time)) => (day, Some(time)),
        None => (text, None),
    };
    if day.len() != 8 || !day.is_ascii() {
        return None;
    }
    let (y, m, d) = (number(&day[..4])?, number(&day[4..6])?, number(&day[6..])?);
    // Outlook starts its zones in 1601.
    let date =
        NaiveDate::from_ymd_opt(y as i32, m, d).filter(|d| (1600..2200).contains(&d.year()))?;
    let Some(time) = time else {
        return Some((date.and_hms_opt(0, 0, 0)?, true, false));
    };
    if !(time.len() == 6 || time.len() == 4) || !time.is_ascii() {
        return None;
    }
    let second = match time.get(4..) {
        Some("") | None => 0,
        Some(s) => number(s)?.min(59),
    };
    let time = date.and_hms_opt(number(&time[..2])?, number(&time[2..4])?, second)?;
    Some((time, false, utc))
}

/// `PT1H30M`, `P1D`, `P2W`.
fn read_duration(text: &str) -> Option<Duration> {
    let text = text.trim().trim_start_matches('+').strip_prefix('P')?;
    let (mut total, mut digits, mut in_time) = (0i64, String::new(), false);
    for c in text.chars() {
        if c.is_ascii_digit() && digits.len() < 7 {
            digits.push(c);
            continue;
        }
        if c == 'T' {
            in_time = true;
            continue;
        }
        let seconds = match (c, in_time) {
            ('W', _) => 604_800,
            ('D', _) => 86_400,
            ('H', true) => 3_600,
            ('M', true) => 60,
            ('S', true) => 1,
            _ => return None,
        };
        total = total.checked_add(digits.parse::<i64>().ok()?.checked_mul(seconds)?)?;
        digits.clear();
    }
    digits.is_empty().then(|| Duration::try_seconds(total))?
}

/// A time as the file gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct When {
    pub local: NaiveDateTime,
    pub zone: Zone,
    pub whole_day: bool,
}

impl When {
    fn read(property: &Property, zones: &Zones) -> Option<Self> {
        Self::all(property, zones).next()
    }

    fn all<'a>(property: &'a Property, zones: &'a Zones) -> impl Iterator<Item = Self> + 'a {
        let named = property.param("TZID").map(|id| zones.find(id));
        property.value.split(',').filter_map(move |one| {
            // Of a period only the start matters here.
            let (local, whole_day, utc) = read_time(one.split('/').next()?)?;
            let zone = match (&named, utc) {
                (_, true) => Zone::Utc,
                (Some(zone), _) if !whole_day => zone.clone(),
                _ => Zone::Floating,
            };
            Some(Self {
                local,
                zone,
                whole_day,
            })
        })
    }

    pub fn instant(&self, user: Tz) -> i64 {
        self.zone.instant(self.local, user)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Person {
    pub name: String,
    pub email: String,
    pub answer: Answer,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    #[default]
    None,
    Accepted,
    Tentative,
    Declined,
}

impl Answer {
    pub fn read(text: &str) -> Self {
        match text.trim().to_ascii_uppercase().as_str() {
            "ACCEPTED" => Self::Accepted,
            "TENTATIVE" => Self::Tentative,
            "DECLINED" => Self::Declined,
            _ => Self::None,
        }
    }

    /// As it is written in a file.
    pub fn as_ics(self) -> &'static str {
        match self {
            Self::None => "NEEDS-ACTION",
            Self::Accepted => "ACCEPTED",
            Self::Tentative => "TENTATIVE",
            Self::Declined => "DECLINED",
        }
    }
}

impl Person {
    pub fn read(property: &Property) -> Self {
        let value = property.value.trim();
        let email = match value.get(..7) {
            Some(scheme) if scheme.eq_ignore_ascii_case("mailto:") => &value[7..],
            _ => property.param("EMAIL").unwrap_or_default(),
        };
        let email = email.split('?').next().unwrap_or_default();
        let email = urlencoding::decode(email)
            .map(|e| e.trim().to_string())
            .unwrap_or_default();
        let name = property.param("CN").unwrap_or_default().trim();
        Self {
            name: ics::readable(name, 120),
            email: email.chars().take(254).collect(),
            answer: Answer::read(property.param("PARTSTAT").unwrap_or_default()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub uid: String,
    pub sequence: i64,
    pub stamp: i64,
    pub start: When,
    length: Duration,
    pub title: String,
    pub location: String,
    pub description: String,
    pub link: Option<links::Meeting>,
    pub organizer: Option<Person>,
    pub people: Vec<Person>,
    pub cancelled: bool,
    pub tentative: bool,
    /// Shown, but others may still book this time.
    pub free: bool,
    pub rule: Option<Rule>,
    pub also: Vec<When>,
    except: Vec<When>,
    /// Which one of a repeated event this replaces.
    pub replaces: Option<When>,
}

impl Event {
    /// None for what is not an event, or has no time.
    pub fn read(c: &Component, zones: &Zones) -> Option<Self> {
        if c.name != "VEVENT" {
            return None;
        }
        let start = When::read(c.get("DTSTART")?, zones)?;
        let end = c.get("DTEND").and_then(|p| When::read(p, zones));
        let length = match (end, c.get("DURATION")) {
            // Both in whatever zone they name. The reader's zone only matters
            // when neither names one, and then it cancels out.
            (Some(end), _) => Duration::milliseconds(end.instant(Tz::UTC) - start.instant(Tz::UTC)),
            (None, Some(d)) => read_duration(&d.value).unwrap_or_default(),
            (None, None) if start.whole_day => Duration::days(1),
            (None, None) => Duration::zero(),
        };
        let least = if start.whole_day { 1 } else { 0 };
        let length = length.clamp(Duration::days(least), Duration::days(3_660));
        let mut rule = c.get("RRULE").and_then(|p| Rule::parse(&p.value));
        if let Some(rule) = &mut rule {
            rule.localize(|utc| {
                let ms = utc.and_utc().timestamp_millis();
                start.zone.local(ms, Tz::UTC)
            });
        }
        let status = c.text("STATUS", 20).to_ascii_uppercase();
        let busy = c
            .text("X-MICROSOFT-CDO-BUSYSTATUS", 20)
            .to_ascii_uppercase();
        let description = plain(&c.text("DESCRIPTION", 8_000));
        let location = c.text("LOCATION", 300).replace('\n', ", ");
        let link = links::find(c, &location);
        let is_person = |p: &&Property| !matches!(p.param("CUTYPE"), Some(t) if t.eq_ignore_ascii_case("RESOURCE") || t.eq_ignore_ascii_case("ROOM"));
        Some(Self {
            uid: c.text("UID", 1_000),
            sequence: c.text("SEQUENCE", 12).parse().unwrap_or(0),
            stamp: c
                .get("DTSTAMP")
                .and_then(|p| When::read(p, zones))
                .map(|w| w.instant(Tz::UTC))
                .unwrap_or(0),
            title: c.text("SUMMARY", 300).replace('\n', " "),
            location,
            description,
            link,
            organizer: c.get("ORGANIZER").map(Person::read),
            people: c
                .all("ATTENDEE")
                .filter(is_person)
                .take(MAX_PEOPLE)
                .map(Person::read)
                .collect(),
            cancelled: status == "CANCELLED",
            tentative: status == "TENTATIVE",
            free: c.text("TRANSP", 20).eq_ignore_ascii_case("TRANSPARENT")
                || busy == "FREE"
                || busy == "WORKINGELSEWHERE",
            rule,
            also: c
                .all("RDATE")
                .flat_map(|p| When::all(p, zones))
                .take(2_000)
                .collect(),
            except: c
                .all("EXDATE")
                .flat_map(|p| When::all(p, zones))
                .take(5_000)
                .collect(),
            replaces: c.get("RECURRENCE-ID").and_then(|p| When::read(p, zones)),
            start,
            length,
        })
    }

    pub fn repeats(&self) -> bool {
        self.rule.is_some() || !self.also.is_empty()
    }

    /// The first time, or the only one.
    pub fn span(&self, user: Tz) -> Span {
        self.span_from(self.start.local, user)
    }

    fn span_from(&self, local: NaiveDateTime, user: Tz) -> Span {
        if self.start.whole_day {
            let end = local + self.length;
            return Span {
                start: Zone::Floating.instant(local, user),
                end: Zone::Floating.instant(end, user),
                whole_day: true,
            };
        }
        let start = self.start.zone.instant(local, user);
        Span {
            start,
            end: start + self.length.num_milliseconds(),
            whole_day: false,
        }
    }

    pub fn has(&self, email: &str) -> Option<&Person> {
        self.people.iter().find(|p| same_address(&p.email, email))
    }
}

/// Google ignores dots and what follows a plus in its own addresses.
pub fn same_address(a: &str, b: &str) -> bool {
    let plain = |address: &str| {
        let address = address.trim().to_lowercase();
        match address.rsplit_once('@') {
            Some((name, "gmail.com" | "googlemail.com")) => {
                let name = name.split('+').next().unwrap_or_default();
                format!("{}@gmail.com", name.replace('.', ""))
            }
            _ => address,
        }
    };
    !a.trim().is_empty() && plain(a) == plain(b)
}

/// Google writes descriptions in HTML.
fn plain(text: &str) -> String {
    let looks_html = ["<br", "<p", "<a ", "<b>", "<div", "<ul", "<span", "<html"]
        .iter()
        .any(|tag| text.contains(tag));
    if looks_html {
        crate::render::text::html_to_lines(&text.replace('\n', "<br>"))
    } else {
        text.replace("&nbsp;", " ").replace("&amp;", "&")
    }
}

/// Milliseconds since 1970, with the end not part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    pub whole_day: bool,
}

impl Span {
    /// An event without a length still happens at its start.
    fn touches(&self, from: i64, to: i64) -> bool {
        self.start < to && self.end.max(self.start + 1) > from
    }
}

/// One happening of an event.
#[derive(Debug)]
pub struct Instance<'a> {
    pub event: &'a Event,
    pub span: Span,
    /// Of the event it belongs to, when this one was changed.
    pub rule: Option<&'a Rule>,
}

/// A calendar as it was read.
#[derive(Debug, Default)]
pub struct Calendar {
    pub name: String,
    events: Vec<Event>,
    /// By UID: the changed happenings of a repeated event.
    changed: HashMap<String, Vec<Event>>,
}

impl Calendar {
    /// Read text that has been through [`ics::unfold`]. Single events that
    /// ended before `since` are left out. None when it is not a calendar.
    pub fn read(text: &str, since: i64) -> Option<Self> {
        // The zones first: some files explain them at the end.
        let (mut zones, mut calendar) = (Zones::default(), Self::default());
        let mut is_calendar = text
            .get(..200)
            .unwrap_or(text)
            .to_ascii_uppercase()
            .contains("BEGIN:VCALENDAR");
        for item in ics::items(text) {
            is_calendar = true;
            match item {
                Item::Component(c) if c.name == "VTIMEZONE" => zones.learn(&c),
                Item::Header(p) if p.name == "X-WR-CALNAME" => {
                    calendar.name = ics::readable(&p.value, 80);
                }
                _ => {}
            }
        }
        if !is_calendar {
            return None;
        }
        let mut place: HashMap<String, usize> = HashMap::new();
        for item in ics::items(text) {
            let Item::Component(c) = item else { continue };
            let Some(event) = Event::read(&c, &zones) else {
                continue;
            };
            if event.replaces.is_some() {
                if let Some(changed) = calendar.changed.get_mut(&event.uid) {
                    changed.push(event);
                } else {
                    calendar.changed.insert(event.uid.clone(), vec![event]);
                }
                continue;
            }
            if !event.repeats() && event.span(Tz::UTC).end < since - DAY {
                continue;
            }
            // The same event twice: the newer version counts.
            match place.get(&event.uid).filter(|_| !event.uid.is_empty()) {
                Some(at) if calendar.events[*at].sequence > event.sequence => {}
                Some(at) => calendar.events[*at] = event,
                None => {
                    place.insert(event.uid.clone(), calendar.events.len());
                    calendar.events.push(event);
                }
            }
        }
        Some(calendar)
    }

    /// What happens between two moments, in order.
    pub fn between(&self, from: i64, to: i64, user: Tz) -> Vec<Instance<'_>> {
        let mut found: Vec<Instance> = vec![];
        for event in self.events.iter().filter(|e| !e.cancelled) {
            let changed = self.changed.get(&event.uid);
            self.of(event, changed, (from, to), user, &mut found);
        }
        for event in self.changed.values().flatten().filter(|e| !e.cancelled) {
            let span = event.span(user);
            if span.touches(from, to) {
                let of = self.events.iter().find(|e| e.uid == event.uid);
                found.push(Instance {
                    event,
                    span,
                    rule: of.and_then(|e| e.rule.as_ref()),
                });
            }
        }
        found.sort_by_key(|i| (i.span.start, !i.span.whole_day, i.span.end));
        found.truncate(MAX_INSTANCES);
        found
    }

    fn of<'a>(
        &self,
        event: &'a Event,
        changed: Option<&Vec<Event>>,
        (from, to): (i64, i64),
        user: Tz,
        found: &mut Vec<Instance<'a>>,
    ) {
        let mut starts = vec![event.start.local];
        if event.repeats() {
            let margin = Duration::days(2);
            let local = |ms| event.start.zone.local(ms, user);
            let window = (local(from) - event.length - margin, local(to) + margin);
            starts = match &event.rule {
                Some(rule) => rule.starts(event.start.local, window.0, window.1),
                None => starts,
            };
            for extra in &event.also {
                starts.push(match event.start.whole_day || extra.whole_day {
                    true => extra.local,
                    false => local(extra.instant(user)),
                });
            }
            starts.sort_unstable();
            starts.dedup();
        }
        let is = |when: &When, local: NaiveDateTime, start: i64| match when.whole_day {
            true => when.local.date() == local.date(),
            false => when.instant(user) == start,
        };
        for local in starts {
            let span = event.span_from(local, user);
            if !span.touches(from, to)
                || event.except.iter().any(|e| is(e, local, span.start))
                || (changed.into_iter().flatten())
                    .filter_map(|c| c.replaces.as_ref())
                    .any(|r| is(r, local, span.start))
            {
                continue;
            }
            found.push(Instance {
                event,
                span,
                rule: event.rule.as_ref(),
            });
        }
    }

    /// When the user cannot be booked, by any of `me`.
    pub fn busy(&self, from: i64, to: i64, user: Tz, me: &HashSet<String>) -> Vec<(i64, i64)> {
        self.between(from, to, user)
            .iter()
            .filter(|i| !i.event.free && i.span.end > i.span.start)
            .filter(|i| {
                let mine = me.iter().find_map(|email| i.event.has(email));
                mine.is_none_or(|p| p.answer != Answer::Declined)
            })
            .map(|i| (i.span.start, i.span.end))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOCKHOLM: Tz = chrono_tz::Europe::Stockholm;

    fn calendar(events: &str) -> Calendar {
        let text = format!("BEGIN:VCALENDAR\nX-WR-CALNAME:Work\n{events}\nEND:VCALENDAR");
        Calendar::read(&ics::unfold(text.as_bytes()), 0).unwrap()
    }

    fn ms(text: &str) -> i64 {
        let (at, _, _) = read_time(text).unwrap();
        STOCKHOLM_ZONE.instant(at, STOCKHOLM)
    }
    const STOCKHOLM_ZONE: Zone = Zone::Named(STOCKHOLM);

    /// `title MMDD HHMM-HHMM` in Stockholm.
    fn listed(calendar: &Calendar, from: &str, to: &str) -> Vec<String> {
        calendar
            .between(ms(from), ms(to), STOCKHOLM)
            .iter()
            .map(|i| {
                let local = |ms| STOCKHOLM_ZONE.local(ms, STOCKHOLM);
                if i.span.whole_day {
                    let last = local(i.span.end) - Duration::seconds(1);
                    return format!(
                        "{} {}-{}",
                        i.event.title,
                        local(i.span.start).format("%m%d"),
                        last.format("%m%d")
                    );
                }
                format!(
                    "{} {}-{}",
                    i.event.title,
                    local(i.span.start).format("%m%d %H%M"),
                    local(i.span.end).format("%H%M")
                )
            })
            .collect()
    }

    #[test]
    fn a_weekly_meeting_keeps_its_time_where_it_was_made() {
        // New York changes its clocks on 8 March, Stockholm on 29 March. For
        // three weeks the meeting is an hour earlier in Stockholm.
        let c = calendar(
            "BEGIN:VEVENT\nUID:1\nSUMMARY:Standup\nDTSTART;TZID=America/New_York:20260226T090000\nDTEND;TZID=America/New_York:20260226T093000\nRRULE:FREQ=WEEKLY;UNTIL=20260402T130000Z\nEND:VEVENT",
        );
        assert_eq!(
            listed(&c, "20260201", "20260501"),
            [
                "Standup 0226 1500-1530",
                "Standup 0305 1500-1530",
                "Standup 0312 1400-1430",
                "Standup 0319 1400-1430",
                "Standup 0326 1400-1430",
                "Standup 0402 1500-1530",
            ]
        );
    }

    #[test]
    fn exceptions_moves_and_cancellations_of_a_series_are_followed() {
        let c = calendar(
            "BEGIN:VEVENT\nUID:1\nSUMMARY:Review\nDTSTART;TZID=Europe/Stockholm:20260105T100000\nDURATION:PT1H\nRRULE:FREQ=DAILY;COUNT=7\nEXDATE;TZID=Europe/Stockholm:20260106T100000\nEXDATE:20260107T090000Z\nEXDATE;VALUE=DATE:20260108\nRDATE;TZID=Europe/Stockholm:20260120T100000\nEND:VEVENT
BEGIN:VEVENT\nUID:1\nSUMMARY:Review moved\nRECURRENCE-ID:20260109T090000Z\nDTSTART;TZID=Europe/Stockholm:20260116T140000\nDTEND;TZID=Europe/Stockholm:20260116T150000\nEND:VEVENT
BEGIN:VEVENT\nUID:1\nSUMMARY:Review\nSTATUS:CANCELLED\nRECURRENCE-ID;TZID=Europe/Stockholm:20260110T100000\nDTSTART;TZID=Europe/Stockholm:20260110T100000\nEND:VEVENT",
        );
        assert_eq!(
            listed(&c, "20260101", "20260201"),
            [
                "Review 0105 1000-1100",
                "Review 0111 1000-1100",
                "Review moved 0116 1400-1500",
                "Review 0120 1000-1100",
            ]
        );
        let moved = c.between(ms("20260116"), ms("20260117"), STOCKHOLM);
        assert!(moved[0].rule.is_some(), "it still belongs to the series");
    }

    #[test]
    fn whole_days_are_the_same_days_for_everyone() {
        let c = calendar(
            "BEGIN:VEVENT\nUID:1\nSUMMARY:Holiday\nDTSTART;VALUE=DATE:20260328\nDTEND;VALUE=DATE:20260331\nEND:VEVENT
BEGIN:VEVENT\nUID:2\nSUMMARY:Birthday\nDTSTART;VALUE=DATE:19900329\nRRULE:FREQ=YEARLY\nEND:VEVENT",
        );
        // The clocks change on the 29th, so that day has 23 hours.
        assert_eq!(
            listed(&c, "20260329", "20260330"),
            ["Holiday 0328-0330", "Birthday 0329-0329"]
        );
        let tokyo = c.between(0, i64::MAX / 4, chrono_tz::Asia::Tokyo);
        assert_eq!(tokyo[0].span.start % DAY, 15 * 3_600_000);
        assert!(listed(&c, "20260331", "20260401").is_empty());
    }

    #[test]
    fn what_is_running_or_has_no_length_is_included() {
        let c = calendar(
            "BEGIN:VEVENT\nUID:1\nSUMMARY:Call\nDTSTART:20260115T080000Z\nDTEND:20260115T100000Z\nEND:VEVENT
BEGIN:VEVENT\nUID:2\nSUMMARY:Reminder\nDTSTART:20260115T093000\nEND:VEVENT
BEGIN:VEVENT\nUID:3\nSUMMARY:Backwards\nDTSTART:20260115T100000\nDTEND:20260115T080000\nEND:VEVENT
BEGIN:VEVENT\nUID:4\nSUMMARY:No time\nEND:VEVENT\nBEGIN:VTODO\nUID:5\nDTSTART:20260115T100000\nEND:VTODO",
        );
        assert_eq!(
            listed(&c, "20260115T093000", "20260115T100001"),
            [
                "Call 0115 0900-1100",
                "Reminder 0115 0930-0930",
                "Backwards 0115 1000-1000"
            ]
        );
    }

    #[test]
    fn only_what_takes_time_makes_the_user_busy() {
        let c = calendar(
            "BEGIN:VEVENT\nUID:1\nDTSTART:20260115T090000\nDURATION:PT1H\nEND:VEVENT
BEGIN:VEVENT\nUID:2\nTRANSP:TRANSPARENT\nDTSTART:20260115T110000\nDURATION:PT1H\nEND:VEVENT
BEGIN:VEVENT\nUID:3\nATTENDEE;PARTSTAT=DECLINED:mailto:No.Ra+cal@gmail.com\nDTSTART:20260115T130000\nDURATION:PT1H\nEND:VEVENT
BEGIN:VEVENT\nUID:4\nX-MICROSOFT-CDO-BUSYSTATUS:FREE\nDTSTART:20260115T150000\nDURATION:PT1H\nEND:VEVENT",
        );
        let me = HashSet::from(["nora@gmail.com".to_string()]);
        let busy = c.busy(ms("20260115"), ms("20260116"), STOCKHOLM, &me);
        assert_eq!(busy, [(ms("20260115T090000"), ms("20260115T100000"))]);
    }

    #[test]
    fn old_and_repeated_versions_do_not_pile_up() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:1\nSUMMARY:Old\nDTSTART:20200101T100000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:2\nSEQUENCE:2\nSUMMARY:New\nDTSTART:20260115T100000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:2\nSEQUENCE:1\nSUMMARY:Before\nDTSTART:20260114T100000Z\nEND:VEVENT\nEND:VCALENDAR";
        let c = Calendar::read(text, ms("20260101")).unwrap();
        assert_eq!(c.events.len(), 1);
        assert_eq!(c.events[0].title, "New");
        assert!(Calendar::read("<html>Sign in</html>", 0).is_none());
        assert!(Calendar::read("BEGIN:VCALENDAR\nEND:VCALENDAR", 0).is_some());
    }

    #[test]
    fn times_and_lengths_that_make_no_sense_are_refused() {
        for bad in [
            "",
            "2026",
            "20261301",
            "20260115T250000",
            "20260115T",
            "2026011éT10",
            "99990101",
            "20260115T10é0",
        ] {
            assert_eq!(read_time(bad), None, "{bad}");
        }
        assert_eq!(read_duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(read_duration("P1DT2H"), Some(Duration::hours(26)));
        assert_eq!(read_duration("P2W"), Some(Duration::days(14)));
        for bad in ["", "P", "1H", "PT", "PTH", "PT5", "P99999999999999W"] {
            assert!(read_duration(bad).unwrap_or_default().is_zero(), "{bad}");
        }
    }

    #[test]
    fn descriptions_written_as_html_become_text() {
        let c = calendar("BEGIN:VEVENT\nUID:1\nDTSTART:20260115T090000\nDESCRIPTION:<p>Agenda</p><ul><li>Budget</li></ul><script>x</script>\nEND:VEVENT");
        let text = &c.events[0].description;
        assert!(
            text.contains("Agenda") && text.contains("Budget") && !text.contains('<'),
            "{text}"
        );
    }
}
