//! Which moment a wall-clock time is.
//!
//! A calendar names its zones freely: `Europe/Stockholm`, a Windows name, a
//! path with either inside, or anything at all with its own rules beside it.

use super::ics::Component;
use super::recur::Rule;
use chrono::{Duration, NaiveDateTime, Offset, TimeZone};
use chrono_tz::Tz;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
pub enum Zone {
    Utc,
    Named(Tz),
    /// Rules that came with the file.
    Custom(Arc<Custom>),
    /// Wherever the reader is.
    Floating,
}

#[derive(Debug, PartialEq)]
pub struct Custom {
    name: String,
    changes: Vec<Change>,
}

/// One half of a `VTIMEZONE`: from `starts` on, and each time its rule says.
#[derive(Debug, PartialEq)]
struct Change {
    starts: NaiveDateTime,
    from: Duration,
    to: Duration,
    rule: Option<Rule>,
    also: Vec<NaiveDateTime>,
}

impl Change {
    /// The last time this change happened up to `local`.
    fn last(&self, local: NaiveDateTime) -> Option<NaiveDateTime> {
        let year = Duration::days(400);
        let ruled = match &self.rule {
            Some(rule) => rule
                .starts(self.starts, local.checked_sub_signed(year)?, local)
                .pop(),
            None => None,
        };
        let single = (self.also.iter().copied())
            .chain([self.starts])
            .filter(|t| *t <= local)
            .max();
        ruled.max(single)
    }
}

impl Custom {
    fn read(component: &Component) -> Option<Self> {
        let changes: Vec<Change> = component
            .children
            .iter()
            .take(200)
            .filter_map(|c| {
                let time = |p: &super::ics::Property| super::event::read_time(&p.value);
                let from = offset(&c.get("TZOFFSETFROM")?.value)?;
                let mut rule = c.get("RRULE").and_then(|r| Rule::parse(&r.value));
                if let Some(rule) = &mut rule {
                    rule.localize(|utc| utc + from);
                }
                Some(Change {
                    starts: c.get("DTSTART").and_then(time)?.0,
                    from,
                    to: offset(&c.get("TZOFFSETTO")?.value)?,
                    rule,
                    also: c.all("RDATE").filter_map(|p| Some(time(p)?.0)).collect(),
                })
            })
            .collect();
        (!changes.is_empty()).then(|| Self {
            name: component.text("TZID", 80),
            changes,
        })
    }

    /// The offset in force at a wall-clock time.
    fn offset_at(&self, local: NaiveDateTime) -> Duration {
        let latest = self
            .changes
            .iter()
            .filter_map(|c| Some((c.last(local)?, c)))
            .max_by_key(|(at, _)| *at);
        match latest {
            // In the hour the clocks skip, the old offset still counts.
            Some((at, c)) if local - at < c.to - c.from => c.from,
            Some((_, c)) => c.to,
            None => (self.changes.iter().min_by_key(|c| c.starts))
                .map(|c| c.from)
                .unwrap_or_default(),
        }
    }

    fn local_at(&self, utc: NaiveDateTime) -> NaiveDateTime {
        let changed = self
            .changes
            .iter()
            .filter_map(|c| Some((c.last(utc + c.from)?, c)))
            .max_by_key(|(at, _)| *at);
        let offset = match changed {
            Some((_, c)) => c.to,
            None => self.offset_at(utc),
        };
        utc + offset
    }
}

/// `+0530` or `-080000`.
fn offset(text: &str) -> Option<Duration> {
    let text = text.trim();
    let (sign, digits) = match text.split_at_checked(1)? {
        ("+", d) => (1, d),
        ("-", d) => (-1, d),
        _ => (1, text),
    };
    if !(4..=6).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = |i: usize| digits.get(i..i + 2).and_then(|d| d.parse::<i64>().ok());
    let seconds = part(0)? * 3600 + part(2)? * 60 + part(4).unwrap_or(0);
    (seconds <= 16 * 3600).then(|| Duration::seconds(sign * seconds))
}

fn offset_in(zone: Tz, local: NaiveDateTime) -> Duration {
    // A time the clocks skip is read with the offset from before the gap, so
    // 2:30 becomes 3:30. One that comes twice means the first time.
    for back in [0, 3, 27] {
        let probe = local - Duration::hours(back);
        if let Some(found) = zone.offset_from_local_datetime(&probe).earliest() {
            return Duration::seconds(found.fix().local_minus_utc().into());
        }
    }
    Duration::zero()
}

impl Zone {
    /// Milliseconds since 1970 for a wall-clock time here.
    pub fn instant(&self, local: NaiveDateTime, user: Tz) -> i64 {
        let offset = match self {
            Self::Utc => Duration::zero(),
            Self::Named(zone) => offset_in(*zone, local),
            Self::Custom(custom) => custom.offset_at(local),
            Self::Floating => offset_in(user, local),
        };
        (local - offset).and_utc().timestamp_millis()
    }

    /// The wall clock here at a moment.
    pub fn local(&self, ms: i64, user: Tz) -> NaiveDateTime {
        let utc = chrono::DateTime::from_timestamp_millis(ms)
            .unwrap_or_default()
            .naive_utc();
        match self {
            Self::Utc => utc,
            Self::Named(zone) => zone.from_utc_datetime(&utc).naive_local(),
            Self::Custom(custom) => custom.local_at(utc),
            Self::Floating => user.from_utc_datetime(&utc).naive_local(),
        }
    }

    /// What to call it: `London` for `Europe/London`. None when naming it
    /// would tell nobody anything.
    pub fn place(&self) -> Option<String> {
        match self {
            Self::Named(zone) => zone
                .name()
                .contains('/')
                .then(|| zone.name().rsplit('/').next())
                .flatten()
                .filter(|_| !zone.name().starts_with("Etc/"))
                .map(|city| city.replace('_', " ")),
            Self::Custom(custom) => Some(custom.name.clone()).filter(|n| !n.is_empty()),
            Self::Utc | Self::Floating => None,
        }
    }
}

/// The zones a file explains itself.
#[derive(Debug, Default)]
pub struct Zones(HashMap<String, Zone>);

impl Zones {
    pub fn learn(&mut self, component: &Component) {
        let Some(id) = component.get("TZID").map(|p| p.value.trim().to_string()) else {
            return;
        };
        if self.0.len() >= 500 {
            return;
        }
        let known = known(&id).or_else(|| known(&component.text("X-LIC-LOCATION", 80)));
        let zone = match known {
            Some(zone) => Zone::Named(zone),
            None => match Custom::read(component) {
                Some(custom) => Zone::Custom(Arc::new(custom)),
                None => return,
            },
        };
        self.0.insert(id, zone);
    }

    /// A name nobody knows is read as the reader's own zone: the time is then
    /// shown as it was written.
    pub fn find(&self, id: &str) -> Zone {
        let id = id.trim();
        self.0
            .get(id)
            .cloned()
            .or_else(|| known(id).map(Zone::Named))
            .unwrap_or(Zone::Floating)
    }
}

fn known(id: &str) -> Option<Tz> {
    let id = id.trim().trim_matches('"').trim_start_matches('/');
    let direct = |name: &str| name.parse::<Tz>().ok();
    let ending = |parts: usize| {
        let all: Vec<&str> = id.split('/').collect();
        (all.len() > parts).then(|| all[all.len() - parts..].join("/"))
    };
    direct(id)
        .or_else(|| windows(id))
        // `/example.org/20250101_1/Europe/Stockholm`
        .or_else(|| ending(3).and_then(|n| direct(&n)))
        .or_else(|| ending(2).and_then(|n| direct(&n)))
}

fn windows(name: &str) -> Option<Tz> {
    WINDOWS
        .iter()
        .find(|(windows, _)| windows.eq_ignore_ascii_case(name))
        .and_then(|(_, iana)| iana.parse().ok())
}

/// From Unicode CLDR, `windowsZones.xml`: what Outlook calls its zones.
const WINDOWS: &[(&str, &str)] = &[
    ("Dateline Standard Time", "Etc/GMT+12"),
    ("UTC-11", "Etc/GMT+11"),
    ("Aleutian Standard Time", "America/Adak"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("Marquesas Standard Time", "Pacific/Marquesas"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("UTC-09", "Etc/GMT+9"),
    ("Pacific Standard Time (Mexico)", "America/Tijuana"),
    ("UTC-08", "Etc/GMT+8"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("Mountain Standard Time (Mexico)", "America/Mazatlan"),
    ("Mountain Standard Time", "America/Denver"),
    ("Yukon Standard Time", "America/Whitehorse"),
    ("Central America Standard Time", "America/Guatemala"),
    ("Central Standard Time", "America/Chicago"),
    ("Easter Island Standard Time", "Pacific/Easter"),
    ("Central Standard Time (Mexico)", "America/Mexico_City"),
    ("Canada Central Standard Time", "America/Regina"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("Eastern Standard Time (Mexico)", "America/Cancun"),
    ("Eastern Standard Time", "America/New_York"),
    ("Haiti Standard Time", "America/Port-au-Prince"),
    ("Cuba Standard Time", "America/Havana"),
    ("US Eastern Standard Time", "America/Indiana/Indianapolis"),
    ("Turks And Caicos Standard Time", "America/Grand_Turk"),
    ("Paraguay Standard Time", "America/Asuncion"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("Venezuela Standard Time", "America/Caracas"),
    ("Central Brazilian Standard Time", "America/Cuiaba"),
    ("SA Western Standard Time", "America/La_Paz"),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("Tocantins Standard Time", "America/Araguaina"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("SA Eastern Standard Time", "America/Cayenne"),
    ("Argentina Standard Time", "America/Argentina/Buenos_Aires"),
    ("Greenland Standard Time", "America/Nuuk"),
    ("Montevideo Standard Time", "America/Montevideo"),
    ("Magallanes Standard Time", "America/Punta_Arenas"),
    ("Saint Pierre Standard Time", "America/Miquelon"),
    ("Bahia Standard Time", "America/Bahia"),
    ("UTC-02", "Etc/GMT+2"),
    ("Azores Standard Time", "Atlantic/Azores"),
    ("Cape Verde Standard Time", "Atlantic/Cape_Verde"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("Sao Tome Standard Time", "Africa/Sao_Tome"),
    ("Morocco Standard Time", "Africa/Casablanca"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Romance Standard Time", "Europe/Paris"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("W. Central Africa Standard Time", "Africa/Lagos"),
    ("Jordan Standard Time", "Asia/Amman"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Middle East Standard Time", "Asia/Beirut"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("Syria Standard Time", "Asia/Damascus"),
    ("West Bank Standard Time", "Asia/Hebron"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("FLE Standard Time", "Europe/Kyiv"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("South Sudan Standard Time", "Africa/Juba"),
    ("Kaliningrad Standard Time", "Europe/Kaliningrad"),
    ("Sudan Standard Time", "Africa/Khartoum"),
    ("Libya Standard Time", "Africa/Tripoli"),
    ("Namibia Standard Time", "Africa/Windhoek"),
    ("Arabic Standard Time", "Asia/Baghdad"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("Belarus Standard Time", "Europe/Minsk"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("E. Africa Standard Time", "Africa/Nairobi"),
    ("Volgograd Standard Time", "Europe/Volgograd"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Astrakhan Standard Time", "Europe/Astrakhan"),
    ("Azerbaijan Standard Time", "Asia/Baku"),
    ("Russia Time Zone 3", "Europe/Samara"),
    ("Mauritius Standard Time", "Indian/Mauritius"),
    ("Saratov Standard Time", "Europe/Saratov"),
    ("Georgian Standard Time", "Asia/Tbilisi"),
    ("Caucasus Standard Time", "Asia/Yerevan"),
    ("Afghanistan Standard Time", "Asia/Kabul"),
    ("West Asia Standard Time", "Asia/Tashkent"),
    ("Qyzylorda Standard Time", "Asia/Qyzylorda"),
    ("Ekaterinburg Standard Time", "Asia/Yekaterinburg"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("India Standard Time", "Asia/Kolkata"),
    ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Nepal Standard Time", "Asia/Kathmandu"),
    ("Central Asia Standard Time", "Asia/Bishkek"),
    ("Bangladesh Standard Time", "Asia/Dhaka"),
    ("Omsk Standard Time", "Asia/Omsk"),
    ("Myanmar Standard Time", "Asia/Yangon"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("Altai Standard Time", "Asia/Barnaul"),
    ("W. Mongolia Standard Time", "Asia/Hovd"),
    ("North Asia Standard Time", "Asia/Krasnoyarsk"),
    ("N. Central Asia Standard Time", "Asia/Novosibirsk"),
    ("Tomsk Standard Time", "Asia/Tomsk"),
    ("China Standard Time", "Asia/Shanghai"),
    ("North Asia East Standard Time", "Asia/Irkutsk"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("Ulaanbaatar Standard Time", "Asia/Ulaanbaatar"),
    ("Aus Central W. Standard Time", "Australia/Eucla"),
    ("Transbaikal Standard Time", "Asia/Chita"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("North Korea Standard Time", "Asia/Pyongyang"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("Yakutsk Standard Time", "Asia/Yakutsk"),
    ("Cen. Australia Standard Time", "Australia/Adelaide"),
    ("AUS Central Standard Time", "Australia/Darwin"),
    ("E. Australia Standard Time", "Australia/Brisbane"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("West Pacific Standard Time", "Pacific/Port_Moresby"),
    ("Tasmania Standard Time", "Australia/Hobart"),
    ("Vladivostok Standard Time", "Asia/Vladivostok"),
    ("Lord Howe Standard Time", "Australia/Lord_Howe"),
    ("Bougainville Standard Time", "Pacific/Bougainville"),
    ("Russia Time Zone 10", "Asia/Srednekolymsk"),
    ("Magadan Standard Time", "Asia/Magadan"),
    ("Norfolk Standard Time", "Pacific/Norfolk"),
    ("Sakhalin Standard Time", "Asia/Sakhalin"),
    ("Central Pacific Standard Time", "Pacific/Guadalcanal"),
    ("Russia Time Zone 11", "Asia/Kamchatka"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("UTC+12", "Etc/GMT-12"),
    ("Fiji Standard Time", "Pacific/Fiji"),
    ("Chatham Islands Standard Time", "Pacific/Chatham"),
    ("UTC+13", "Etc/GMT-13"),
    ("Tonga Standard Time", "Pacific/Tongatapu"),
    ("Samoa Standard Time", "Pacific/Apia"),
    ("Line Islands Standard Time", "Pacific/Kiritimati"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::ics::{items, Item};

    const STOCKHOLM: Tz = chrono_tz::Europe::Stockholm;

    fn at(text: &str) -> NaiveDateTime {
        crate::calendar::event::read_time(text).unwrap().0
    }

    /// The moment as UTC, and back again.
    fn utc(zone: &Zone, local: &str) -> String {
        let ms = zone.instant(at(local), STOCKHOLM);
        let there = zone.local(ms, STOCKHOLM);
        let same = there == at(local);
        let text = Zone::Utc
            .local(ms, STOCKHOLM)
            .format("%Y%m%dT%H%M")
            .to_string();
        if same {
            text
        } else {
            format!("{text} is {}", there.format("%H%M"))
        }
    }

    fn zones(text: &str) -> Zones {
        let mut zones = Zones::default();
        for item in items(text) {
            if let Item::Component(c) = item {
                zones.learn(&c);
            }
        }
        zones
    }

    const OWN_RULES: &str = "BEGIN:VCALENDAR
BEGIN:VTIMEZONE
TZID:Customized Time Zone
BEGIN:STANDARD
DTSTART:16010101T030000
TZOFFSETFROM:+0200
TZOFFSETTO:+0100
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T020000
TZOFFSETFROM:+0100
TZOFFSETTO:+0200
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3
END:DAYLIGHT
END:VTIMEZONE
END:VCALENDAR";

    #[test]
    fn rules_in_the_file_agree_with_the_database_through_both_changes() {
        let own = zones(OWN_RULES).find("Customized Time Zone");
        assert!(matches!(own, Zone::Custom(_)));
        for zone in [own, Zone::Named(STOCKHOLM), Zone::Floating] {
            for (local, expected) in [
                ("20260115T090000", "20260115T0800"),
                ("20260715T090000", "20260715T0700"),
                ("20260329T015900", "20260329T0059"),
                // Skipped on 29 March: half past two is half past three.
                ("20260329T023000", "20260329T0130 is 0330"),
                ("20260329T030000", "20260329T0100"),
                // Twice on 25 October: the first one.
                ("20261025T023000", "20261025T0030"),
                ("20261025T030000", "20261025T0200"),
            ] {
                assert_eq!(utc(&zone, local), expected, "{zone:?} {local}");
            }
        }
    }

    #[test]
    fn zones_are_found_under_the_names_calendars_use() {
        let none = Zones::default();
        for (name, expected) in [
            ("Europe/London", "Europe/London"),
            ("W. Europe Standard Time", "Europe/Berlin"),
            ("pacific standard time", "America/Los_Angeles"),
            ("/citadel.org/20250101_1/Europe/Paris", "Europe/Paris"),
            (
                "/x.org/America/Argentina/Buenos_Aires",
                "America/Argentina/Buenos_Aires",
            ),
        ] {
            let Zone::Named(found) = none.find(name) else {
                panic!("{name}")
            };
            assert_eq!(found.name(), expected);
        }
        assert_eq!(none.find("Nowhere at all"), Zone::Floating);
        for (windows, iana) in WINDOWS {
            assert!(iana.parse::<Tz>().is_ok(), "{windows}: {iana}");
        }
        assert_eq!(none.find("America/New_York").place().unwrap(), "New York");
        assert_eq!(none.find("UTC").place(), None);
        assert_eq!(none.find("Etc/GMT+5").place(), None);
    }

    #[test]
    fn odd_offsets_and_empty_rules_are_harmless() {
        assert_eq!(offset("+0530"), Some(Duration::minutes(330)));
        assert_eq!(offset("-080000"), Some(Duration::hours(-8)));
        for bad in ["", "+", "+9", "+9999", "é123", "+12:30"] {
            assert_eq!(offset(bad), None, "{bad}");
        }
        let empty = zones("BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:X\nEND:VTIMEZONE\nEND:VCALENDAR");
        assert_eq!(empty.find("X"), Zone::Floating);
    }
}
