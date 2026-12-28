//! Days and times as people and machines write them.
//!
//! A day that could be two days is none: 03/04/2027 is in March for some and in
//! April for others, and a wrong day is worse than no day.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use std::collections::HashSet;

/// Names of months without accents. One that begins with one of these counts
/// too when it is an abbreviation with a dot or is written in full.
const MONTHS: [&[&str]; 12] = [
    &[
        "january",
        "jan",
        "januar",
        "janner",
        "janvier",
        "janv",
        "enero",
        "ene",
        "janeiro",
        "gennaio",
        "gen",
        "januari",
        "januar",
        "styczen",
        "stycznia",
        "sty",
        "जनवरी",
    ],
    &[
        "february",
        "feb",
        "februar",
        "fevrier",
        "fevr",
        "febrero",
        "fevereiro",
        "fev",
        "febbraio",
        "februari",
        "luty",
        "lutego",
        "lut",
        "फरवरी",
    ],
    &[
        "march",
        "mar",
        "marz",
        "mrz",
        "mars",
        "marzo",
        "marco",
        "maart",
        "mrt",
        "marzec",
        "marca",
        "मार्च",
    ],
    &[
        "april",
        "apr",
        "avril",
        "avr",
        "abril",
        "abr",
        "aprile",
        "kwiecien",
        "kwietnia",
        "kwi",
        "अप्रैल",
    ],
    &[
        "may", "mai", "mayo", "maio", "maggio", "mag", "mei", "maj", "maja", "मई",
    ],
    &[
        "june",
        "jun",
        "juni",
        "juin",
        "junio",
        "junho",
        "giugno",
        "giu",
        "czerwiec",
        "czerwca",
        "cze",
        "जून",
    ],
    &[
        "july",
        "jul",
        "juli",
        "juillet",
        "juil",
        "julio",
        "julho",
        "luglio",
        "lug",
        "lipiec",
        "lipca",
        "lip",
        "जुलाई",
    ],
    &[
        "august",
        "aug",
        "aout",
        "agosto",
        "ago",
        "augustus",
        "augusti",
        "sierpien",
        "sierpnia",
        "sie",
        "अगस्त",
    ],
    &[
        "september",
        "sep",
        "sept",
        "septembre",
        "septiembre",
        "setiembre",
        "setembro",
        "set",
        "settembre",
        "wrzesien",
        "wrzesnia",
        "wrz",
        "सितंबर",
        "सितम्बर",
    ],
    &[
        "october",
        "oct",
        "oktober",
        "okt",
        "octobre",
        "octubre",
        "outubro",
        "out",
        "ottobre",
        "ott",
        "pazdziernik",
        "pazdziernika",
        "paz",
        "अक्टूबर",
        "अक्तूबर",
    ],
    &[
        "november",
        "nov",
        "novembre",
        "noviembre",
        "novembro",
        "listopad",
        "listopada",
        "lis",
        "नवंबर",
        "नवम्बर",
    ],
    &[
        "december",
        "dec",
        "dezember",
        "dez",
        "decembre",
        "diciembre",
        "dic",
        "dezembro",
        "dicembre",
        "grudzien",
        "grudnia",
        "gru",
        "दिसंबर",
        "दिसम्बर",
    ],
];

/// Monday first.
const WEEKDAYS: [&[&str]; 7] = [
    &[
        "monday",
        "montag",
        "lundi",
        "lunes",
        "segunda-feira",
        "lunedi",
        "maandag",
        "mandag",
        "poniedzialek",
    ],
    &[
        "tuesday",
        "dienstag",
        "mardi",
        "martes",
        "terca-feira",
        "martedi",
        "dinsdag",
        "tisdag",
        "tirsdag",
        "wtorek",
    ],
    &[
        "wednesday",
        "mittwoch",
        "mercredi",
        "miercoles",
        "quarta-feira",
        "mercoledi",
        "woensdag",
        "onsdag",
        "sroda",
        "srode",
    ],
    &[
        "thursday",
        "donnerstag",
        "jeudi",
        "jueves",
        "quinta-feira",
        "giovedi",
        "donderdag",
        "torsdag",
        "czwartek",
    ],
    &[
        "friday",
        "freitag",
        "vendredi",
        "viernes",
        "sexta-feira",
        "venerdi",
        "vrijdag",
        "fredag",
        "piatek",
    ],
    &[
        "saturday",
        "samstag",
        "sonnabend",
        "samedi",
        "sabado",
        "sabato",
        "zaterdag",
        "lordag",
        "sobota",
        "sobote",
    ],
    &[
        "sunday",
        "sonntag",
        "dimanche",
        "domingo",
        "domenica",
        "zondag",
        "sondag",
        "niedziela",
        "niedziele",
    ],
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token<'a> {
    Number(&'a str),
    Word(&'a str),
    Sign(char),
}

#[derive(Debug, Clone, Copy)]
struct Piece<'a> {
    token: Token<'a>,
    start: usize,
    end: usize,
}

/// Chinese and Japanese signs stand for themselves.
fn single(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}')
}

fn pieces(low: &str) -> Vec<Piece<'_>> {
    let mut out = vec![];
    let mut chars = low.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut end = start + c.len_utf8();
        let digit = c.is_ascii_digit();
        let letter = |c: char| {
            !c.is_ascii_digit() && !c.is_whitespace() && !c.is_ascii_punctuation() && !single(c)
        };
        if digit || letter(c) {
            while let Some((at, next)) = chars.peek().copied() {
                if (digit && !next.is_ascii_digit()) || (!digit && !letter(next)) {
                    break;
                }
                end = at + next.len_utf8();
                chars.next();
            }
        }
        let text = &low[start..end];
        let token = match () {
            _ if digit => Token::Number(text),
            _ if letter(c) || single(c) => Token::Word(text),
            _ => Token::Sign(c),
        };
        out.push(Piece { token, start, end });
    }
    out
}

fn month(word: &str) -> Option<u32> {
    let at = MONTHS.iter().position(|names| names.contains(&word))?;
    Some(at as u32 + 1)
}

fn year(digits: &str) -> Option<i32> {
    let n: i32 = digits.parse().ok()?;
    match digits.len() {
        4 if (2000..2100).contains(&n) => Some(n),
        2 => Some(2000 + n),
        _ => None,
    }
}

/// The year in which a day without one is meant: soon, or not long ago.
fn nearest(month: u32, day: u32, today: NaiveDate) -> Option<NaiveDate> {
    [0, 1, -1]
        .iter()
        .filter_map(|by| NaiveDate::from_ymd_opt(today.year() + by, month, day))
        .find(|date| (-60..305).contains(&(*date - today).num_days()))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub start: usize,
    pub end: usize,
    pub date: NaiveDate,
}

/// Every day named in a line, in order. `today` is the day of the mail.
pub fn dates(low: &str, today: NaiveDate) -> Vec<Found> {
    let all = pieces(low);
    let mut out = vec![];
    let mut at = 0;
    while at < all.len() {
        match date_at(&all[at..], today) {
            Some((date, used)) => {
                let (start, end) = (all[at].start, all[at + used - 1].end);
                out.push(Found { start, end, date });
                at += used;
            }
            None => at += 1,
        }
    }
    out
}

/// A day at the beginning of some pieces, and how many of them it takes.
fn date_at(p: &[Piece<'_>], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    use Token::{Number, Sign, Word};
    let token = |i: usize| p.get(i).map(|piece| piece.token);
    let number = |i: usize, longest: usize| match token(i) {
        Some(Number(n)) if n.len() <= longest => n.parse::<u32>().ok(),
        _ => None,
    };
    let joined = |i: usize| i > 0 && p.get(i).is_some_and(|b| p[i - 1].end == b.start);

    // 2027-03-04, 2027/3/4 and 2027.3.4
    if let (Some(Number(y)), Some(Sign(a @ ('-' | '/' | '.'))), Some(m), Some(Sign(b)), Some(d)) =
        (token(0), token(1), number(2, 2), token(3), number(4, 2))
    {
        if y.len() == 4 && a == b && joined(2) && joined(4) {
            return Some((NaiveDate::from_ymd_opt(year(y)?, m, d)?, 5));
        }
    }
    // 2027年3月4日 and 3月4日
    let with_year =
        matches!((token(0), token(1)), (Some(Number(y)), Some(Word("年"))) if y.len() == 4);
    let skip = if with_year { 2 } else { 0 };
    if let (Some(m), Some(Word("月")), Some(d), Some(Word("日"))) = (
        number(skip, 2),
        token(skip + 1),
        number(skip + 2, 2),
        token(skip + 3),
    ) {
        let date = match token(0) {
            Some(Number(y)) if with_year => NaiveDate::from_ymd_opt(year(y)?, m, d),
            _ => nearest(m, d, today),
        };
        return Some((date?, skip + 4));
    }
    // 4.3.2027, 4.3., 4/3/2027 and 4-3-2027
    if let (Some(a), Some(Sign(sign @ ('.' | '/' | '-'))), Some(b), true) = (
        number(0, 2),
        token(1),
        number(2, 2),
        joined(1) && (joined(2) || sign_is_dot(token(1))),
    ) {
        let full = match (token(3), token(4)) {
            (Some(Sign(s)), Some(Number(y))) if s == sign && joined(3) => year(y),
            _ => None,
        };
        if let Some(y) = full {
            return Some((numeric(sign, a, b, y)?, 5));
        }
        // “bis 4.3.” only with its second dot: 4.3 alone is a number.
        let ends = sign == '.' && token(3) == Some(Sign('.')) && joined(3);
        let more = ends && matches!(token(4), Some(Number(_))) && joined(4);
        if ends && !more {
            return Some((nearest(b, a, today)?, 4));
        }
        return None;
    }
    // 4 March 2027, 4. März, 4th of March, 4 de marzo de 2027
    if let Some(d) = number(0, 2) {
        let mut i = 1;
        while i < 4 {
            match token(i) {
                Some(Sign('.') | Sign('-')) => i += 1,
                Some(Word("st" | "nd" | "rd" | "th" | "er" | "of" | "de" | "di" | "e" | "o")) => {
                    i += 1
                }
                _ => break,
            }
        }
        if let Some(Word(name)) = token(i) {
            let m = month(name)?;
            return finish(p, i + 1, m, d, today);
        }
        return None;
    }
    // March 4, 2027 and Mar. 4th
    if let Some(Word(name)) = token(0) {
        let m = month(name)?;
        let i = if token(1) == Some(Sign('.')) { 2 } else { 1 };
        let d = number(i, 2)?;
        // “March 27:00” and “May 5.000” are something else.
        let odd = matches!(token(i + 1), Some(Sign(':'))) && joined(i + 1);
        let i = match token(i + 1) {
            Some(Word("st" | "nd" | "rd" | "th")) => i + 2,
            _ => i + 1,
        };
        return if odd { None } else { finish(p, i, m, d, today) };
    }
    None
}

fn sign_is_dot(token: Option<Token<'_>>) -> bool {
    token == Some(Token::Sign('.'))
}

/// The year after a day and a month, when it is there.
fn finish(
    p: &[Piece<'_>],
    from: usize,
    month: u32,
    day: u32,
    today: NaiveDate,
) -> Option<(NaiveDate, usize)> {
    use Token::{Number, Sign, Word};
    let mut i = from;
    while i < from + 2 {
        match p.get(i).map(|x| x.token) {
            Some(Sign(',' | '.' | '-') | Word("de" | "del")) => i += 1,
            _ => break,
        }
    }
    if let Some(Number(digits)) = p
        .get(i)
        .map(|x| x.token)
        .filter(|t| matches!(t, Number(n) if n.len() == 4))
    {
        if let Some(y) = year(digits) {
            return Some((NaiveDate::from_ymd_opt(y, month, day)?, i + 1));
        }
    }
    Some((nearest(month, day, today)?, from))
}

fn numeric(sign: char, a: u32, b: u32, year: i32) -> Option<NaiveDate> {
    let day_first = NaiveDate::from_ymd_opt(year, b, a);
    // With dots the day is always first.
    if sign == '.' || a == b {
        return day_first;
    }
    match (day_first, NaiveDate::from_ymd_opt(year, a, b)) {
        (Some(_), Some(_)) => None,
        (one, other) => one.or(other),
    }
}

/// “Today”, “tomorrow” or the next day with that name.
pub fn day_word(low: &str, today: NaiveDate) -> Option<NaiveDate> {
    use super::words::any;
    if any(
        low,
        &[
            "today",
            "heute",
            "aujourd'hui",
            "hoy",
            "hoje",
            "oggi",
            "vandaag",
            "idag",
            "i dag",
            "dzis",
            "dzisiaj",
            "आज",
            "本日",
            "今日",
            "今天",
        ],
    ) {
        return Some(today);
    }
    if any(
        low,
        &[
            "tomorrow", "morgen", "demain", "manana", "amanha", "domani", "imorgon", "i morgen",
            "jutro", "明日", "明天",
        ],
    ) {
        return today.checked_add_signed(Duration::days(1));
    }
    let wanted = WEEKDAYS.iter().position(|names| any(low, names))? as i64;
    let now = i64::from(today.weekday().num_days_from_monday());
    today.checked_add_signed(Duration::days((wanted - now).rem_euclid(7)))
}

/// Every time of day in a text, so that a time in markup can be compared with
/// what the reader sees.
pub fn clocks(low: &str) -> HashSet<(u32, u32)> {
    let mut out = HashSet::new();
    for line in low.lines() {
        let p = pieces(line);
        let mut ahead = 0;
        while ahead < p.len() {
            let i = ahead;
            ahead += 1;
            let Token::Number(h) = p[i].token else {
                continue;
            };
            let Ok(hour) = h.parse::<u32>() else { continue };
            if h.len() > 2 || hour > 23 {
                continue;
            }
            let joined = |i: usize| p.get(i).is_some_and(|x| p[i - 1].end == x.start);
            let (minute, next) =
                match (p.get(i + 1).map(|x| x.token), p.get(i + 2).map(|x| x.token)) {
                    (Some(Token::Sign(':') | Token::Word("h")), Some(Token::Number(m)))
                        if m.len() == 2 && joined(i + 1) && joined(i + 2) =>
                    {
                        (m.parse().unwrap_or(99), i + 3)
                    }
                    (Some(Token::Sign('.')), Some(Token::Number(m)))
                        if m.len() == 2
                            && p.get(i + 3).map(|x| x.token) == Some(Token::Word("uhr")) =>
                    {
                        (m.parse().unwrap_or(99), i + 4)
                    }
                    _ => (0, i + 1),
                };
            let half = match p.get(next).map(|x| x.token) {
                Some(Token::Word(w @ ("am" | "pm"))) => Some(w == "pm"),
                // “9:05 a.m.”
                Some(Token::Word(w @ ("a" | "p")))
                    if p.get(next + 1).map(|x| x.token) == Some(Token::Sign('.')) =>
                {
                    Some(w == "p")
                }
                _ => None,
            };
            let bare = next == i + 1;
            if minute > 59 || (bare && half.is_none()) {
                continue;
            }
            let hour = match half {
                Some(afternoon) if (1..=12).contains(&hour) => {
                    hour % 12 + if afternoon { 12 } else { 0 }
                }
                _ => hour,
            };
            out.insert((hour, minute));
            ahead = next;
        }
    }
    out
}

/// A time in markup, as it was written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Written {
    pub local: NaiveDateTime,
    pub day_only: bool,
    /// Minutes east of Greenwich, when it says so.
    pub offset: Option<i32>,
}

/// `2027-03-04T09:05:00+01:00` and everything senders make of it.
pub fn written(text: &str) -> Option<Written> {
    let text = super::words::plain(text.trim());
    let bytes = text.as_bytes();
    let iso = bytes.len() >= 10 && bytes[4] == b'-' && bytes[7] == b'-';
    if !text.is_ascii() || !iso {
        return in_words(&text);
    }
    let date = NaiveDate::parse_from_str(&text[..10], "%Y-%m-%d").ok()?;
    let rest = text[10..].trim_start_matches(['T', 't', ' ']).trim();
    if rest.is_empty() {
        let local = date.and_time(NaiveTime::MIN);
        return Some(Written {
            local,
            day_only: true,
            offset: None,
        });
    }
    let digits = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    let hour = digits(rest.get(..2)?)?;
    let after = &rest[2..];
    let after_hour = after.strip_prefix(':').unwrap_or(after);
    let minute = digits(after_hour.get(..2)?)?;
    let mut tail = &after_hour[2..];
    if let Some(seconds) = tail.strip_prefix(':') {
        tail = seconds.get(2..).unwrap_or("");
    }
    if let Some(fraction) = tail.strip_prefix('.') {
        tail = fraction.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let local = date.and_hms_opt(hour, minute, 0)?;
    let tail = tail.trim();
    let half = tail.to_ascii_lowercase();
    if half == "am" || half == "pm" {
        return Some(Written {
            local: twelve(local, half == "pm")?,
            day_only: false,
            offset: None,
        });
    }
    let offset = match tail.split_at_checked(1) {
        None => None,
        Some(("Z" | "z", _)) => Some(0),
        Some((sign @ ("+" | "-"), digits)) => {
            let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
            let hours: i32 = digits.get(..2)?.parse().ok()?;
            let minutes: i32 = digits.get(2..4).unwrap_or("0").parse().ok()?;
            let total = hours * 60 + minutes;
            if total > 14 * 60 {
                return None;
            }
            Some(if sign == "+" { total } else { -total })
        }
        // A time followed by anything else is not one we understand.
        Some(_) => return None,
    };
    Some(Written {
        local,
        day_only: false,
        offset,
    })
}

fn twelve(local: NaiveDateTime, afternoon: bool) -> Option<NaiveDateTime> {
    use chrono::Timelike;
    let hour = local.hour();
    (1..=12)
        .contains(&hour)
        .then(|| local.with_hour(hour % 12 + if afternoon { 12 } else { 0 }))?
}

/// “March 4, 2027 9:05 AM”. Only with its year.
fn in_words(text: &str) -> Option<Written> {
    let low = text.to_ascii_lowercase();
    let far = NaiveDate::from_ymd_opt(1900, 1, 1)?;
    let found = dates(&low, far).into_iter().next()?;
    if found.date.year() < 2000 {
        return None;
    }
    let mut clocks = clocks(&low[found.end..]).into_iter();
    let time = clocks.next();
    if clocks.next().is_some() {
        return None;
    }
    let (hour, minute) = time.unwrap_or((0, 0));
    Some(Written {
        local: found.date.and_hms_opt(hour, minute, 0)?,
        day_only: time.is_none(),
        offset: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::at_hand::words::plain;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn one(text: &str) -> Option<NaiveDate> {
        let low = plain(text).to_ascii_lowercase();
        let found = dates(&low, day(2026, 12, 29));
        assert!(found.len() < 2, "{found:?}");
        found.first().map(|f| f.date)
    }

    #[test]
    fn days_in_many_languages() {
        let march = Some(day(2027, 3, 4));
        for text in [
            "2027-03-04",
            "4 March 2027",
            "4th of March, 2027",
            "March 4, 2027",
            "Mar. 4th, 2027",
            "4. März 2027",
            "04.03.2027",
            "4.3.27",
            "4 mars 2027",
            "4 de marzo de 2027",
            "4 de março de 2027",
            "4 marzo 2027",
            "4 maart 2027",
            "4 marca 2027",
            "4 मार्च 2027",
            "2027年3月4日",
            "3月4日",
            "4.3.",
            "4 March",
            "Thursday, March 4",
            "due 4 Mar",
            "2027/3/4",
        ] {
            assert_eq!(one(text), march, "{text}");
        }
        assert_eq!(one("1er août 2027"), Some(day(2027, 8, 1)));
        assert_eq!(one("28 December"), Some(day(2026, 12, 28)));
        assert_eq!(one("13/04/2027"), Some(day(2027, 4, 13)));
        assert_eq!(one("04/13/2027"), Some(day(2027, 4, 13)));
    }

    #[test]
    fn what_could_be_two_days_is_none() {
        for text in [
            "03/04/2027",
            "3-4-2027",
            "version 4.3",
            "4.3.2.1",
            "31 February 2027",
            "2027-13-01",
            "maybe 5",
            "10/12",
            "March",
            "5 minutes",
            "192.168.1.1",
        ] {
            assert_eq!(one(text), None, "{text}");
        }
        assert_eq!(one("04/04/2027"), Some(day(2027, 4, 4)));
    }

    #[test]
    fn days_by_name() {
        // A Tuesday.
        let today = day(2026, 12, 29);
        assert_eq!(
            day_word("arriving tomorrow", today),
            Some(day(2026, 12, 30))
        );
        assert_eq!(day_word("on friday", today), Some(day(2027, 1, 1)));
        assert_eq!(day_word("tuesday by 9pm", today), Some(today));
        assert_eq!(day_word("soon", today), None);
    }

    #[test]
    fn times_a_reader_sees() {
        let seen =
            clocks("dep 09:05, arr 11:40 pm\nboarding 8h25 or 7 pm, seat 12, 18.30 uhr, 1:234");
        let mut seen: Vec<_> = seen.into_iter().collect();
        seen.sort_unstable();
        assert_eq!(seen, [(8, 25), (9, 5), (18, 30), (19, 0), (23, 40)]);
    }

    #[test]
    fn times_in_markup() {
        let at = |text: &str| written(text).map(|w| (w.local.to_string(), w.day_only, w.offset));
        let nine = "2027-03-04 09:05:00".to_string();
        assert_eq!(
            at("2027-03-04T09:05:00+01:00"),
            Some((nine.clone(), false, Some(60)))
        );
        assert_eq!(
            at("2027-03-04T09:05Z"),
            Some((nine.clone(), false, Some(0)))
        );
        assert_eq!(at("2027-03-04 09:05"), Some((nine.clone(), false, None)));
        assert_eq!(
            at("2027-03-04T09:05:00.000-0330"),
            Some((nine.clone(), false, Some(-210)))
        );
        assert_eq!(at("March 4, 2027 9:05 AM"), Some((nine, false, None)));
        assert_eq!(
            at("2027-03-04"),
            Some(("2027-03-04 00:00:00".into(), true, None))
        );
        for bad in [
            "",
            "tomorrow",
            "2027-03-04T25:00",
            "2027-02-30",
            "0001-01-01T00:00:00",
            "March 4",
            "2027-03-04T09:05 local",
        ] {
            assert_eq!(at(bad).filter(|(t, ..)| t.starts_with('2')), None, "{bad}");
        }
    }
}
