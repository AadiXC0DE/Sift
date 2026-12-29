//! What the interface is told: the cards of a conversation, the codes that
//! still work, and what is coming up on which day.

use super::store::Row;
use super::{dates, Fact, Leg, Mode, Moment, State, What};
use crate::calendar::event::Span;
use crate::calendar::zone::Zone;
use crate::calendar::Times;
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use chrono::Duration;
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

/// A fact on the message it is shown with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub message_id: String,
    /// The domain the message is from.
    pub domain: String,
    pub fact: Fact,
}

/// A code that works right now.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FreshCode {
    pub account_id: String,
    pub thread_id: String,
    pub message_id: String,
    pub from: String,
    pub code: String,
    pub until: i64,
}

/// Something with a day, for the calendar.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coming {
    pub account_id: String,
    pub thread_id: String,
    pub message_id: String,
    #[serde(flatten)]
    pub when: Times,
    /// Which part of a trip, and whether this is where it ends: bringing back
    /// a car has a day of its own.
    pub leg: usize,
    pub ends: bool,
    pub fact: Fact,
}

/// A conversation with nothing but a code that no longer works.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OldCode {
    pub account_id: String,
    pub thread_id: String,
    pub from: String,
}

pub async fn of_thread(db: &Db, account_id: &str, thread_id: &str) -> Result<Vec<Card>, SiftError> {
    let rows = db
        .facts_of_thread(account_id, thread_id)
        .await
        .map_err(super::db_error)?;
    let card = |r: Row| Card {
        message_id: r.message_id,
        domain: r.domain,
        fact: r.fact,
    };
    Ok(rows
        .into_iter()
        .filter(|r| !is_settled(&r.fact))
        .map(card)
        .collect())
}

/// A bill that was paid asks for nothing.
fn is_settled(fact: &Fact) -> bool {
    matches!(fact, Fact::Bill(b) if b.paid)
}

pub async fn codes(db: &Db, account_ids: &[String]) -> Result<Vec<FreshCode>, SiftError> {
    let rows = db.facts_codes(account_ids).await.map_err(super::db_error)?;
    let code = |r: Row| match r.fact {
        Fact::Code(c) => Some(FreshCode {
            account_id: r.account_id,
            thread_id: r.thread_id,
            message_id: r.message_id,
            from: r.from,
            code: c.code,
            until: c.until,
        }),
        _ => None,
    };
    Ok(rows.into_iter().filter_map(code).collect())
}

pub async fn old_codes(db: &Db, account_ids: &[String]) -> Result<Vec<OldCode>, SiftError> {
    let rows = db
        .facts_old_codes(account_ids)
        .await
        .map_err(super::db_error)?;
    let old = |r: Row| OldCode {
        account_id: r.account_id,
        thread_id: r.thread_id,
        from: r.from,
    };
    Ok(rows.into_iter().map(old).collect())
}

/// What happens between two moments, in the order it does. Days are those of
/// the reader, like in the rest of the calendar.
pub async fn coming(
    db: &Db,
    account_ids: &[String],
    from: i64,
    to: i64,
    user: Tz,
) -> Result<Vec<Coming>, SiftError> {
    let rows = db
        .facts_ahead(account_ids, from)
        .await
        .map_err(super::db_error)?;
    let mut out: Vec<Coming> = rows.iter().flat_map(|r| on_days(r, user)).collect();
    out.retain(|c| c.when.start < to && c.when.end.max(c.when.start + 1) > from);
    out.sort_by(|a, b| {
        (a.when.start, !a.when.all_day, a.when.end).cmp(&(
            b.when.start,
            !b.when.all_day,
            b.when.end,
        ))
    });
    Ok(out)
}

fn on_days(row: &Row, user: Tz) -> Vec<Coming> {
    let item = |span: Span, leg: usize, ends: bool| Coming {
        account_id: row.account_id.clone(),
        thread_id: row.thread_id.clone(),
        message_id: row.message_id.clone(),
        when: Times::of(span, user),
        leg,
        ends,
        fact: row.fact.clone(),
    };
    let one = |span: Option<Span>| span.map(|s| item(s, 0, false)).into_iter().collect();
    match &row.fact {
        Fact::Code(_) => vec![],
        Fact::Parcel(p) if matches!(p.state, Some(State::Delivered | State::Cancelled)) => vec![],
        Fact::Parcel(p) => one(p.day.as_ref().and_then(|day| {
            let at = |time: &String| Moment {
                local: format!("{day}T{time}"),
                at: None,
            };
            match &p.window {
                Some((from, to)) => span(&at(from), Some(&at(to)), user),
                None => span(
                    &Moment {
                        local: day.clone(),
                        at: None,
                    },
                    None,
                    user,
                ),
            }
        })),
        Fact::Bill(b) if b.paid => vec![],
        Fact::Bill(b) => one(span(
            &Moment {
                local: b.day.clone(),
                at: None,
            },
            None,
            user,
        )),
        Fact::Booking(b) if b.cancelled => vec![],
        Fact::Booking(b) => one(span(&b.start, b.end.as_ref(), user)),
        Fact::Trip(t) if t.cancelled => vec![],
        Fact::Trip(t) => {
            let legs = t.legs.iter().enumerate();
            legs.flat_map(|(i, leg)| {
                if t.mode != Mode::Car {
                    return span(&leg.start, leg.end.as_ref(), user)
                        .map(|s| vec![item(s, i, false)])
                        .unwrap_or_default();
                }
                let end = leg
                    .end
                    .as_ref()
                    .and_then(|e| span(e, None, user))
                    .map(|s| item(s, i, true));
                span(&leg.start, None, user)
                    .map(|s| item(s, i, false))
                    .into_iter()
                    .chain(end)
                    .collect()
            })
            .collect()
        }
    }
}

/// From one moment to another. Where the zone of a place isn't known, its
/// clock is taken for the reader's.
fn span(start: &Moment, end: Option<&Moment>, user: Tz) -> Option<Span> {
    let instant = |m: &Moment, plus_days: i64| {
        let written = dates::written(&m.local)?;
        let local = written.local + Duration::days(plus_days);
        let at =
            m.at.filter(|_| plus_days == 0)
                .unwrap_or_else(|| Zone::Floating.instant(local, user));
        Some((at, written.day_only))
    };
    let (from, whole_day) = instant(start, 0)?;
    if whole_day {
        let last = end.unwrap_or(start);
        let day = Moment {
            local: last.local.get(..10)?.to_string(),
            at: None,
        };
        let (to, _) = instant(&day, 1)?;
        return Some(Span {
            start: from,
            end: to,
            whole_day,
        });
    }
    let to = match end {
        // Until the end of a day that is all we know.
        Some(e) => {
            let day_only = dates::written(&e.local)?.day_only;
            instant(e, i64::from(day_only))?.0
        }
        None => from,
    };
    Some(Span {
        start: from,
        end: to.max(from),
        whole_day,
    })
}

/// What today brings, for the daily brief: one sentence, or none. `hide`
/// keeps names and sums off a lock screen.
pub fn today_line(items: &[Coming], hide: bool) -> Option<String> {
    let mut items: Vec<&Coming> = items.iter().collect();
    // A hotel somebody is staying in is no news.
    items.retain(|c| {
        !(c.when.start < now_ms() && matches!(&c.fact, Fact::Trip(t) if t.mode == Mode::Stay))
    });
    if let ([one], false) = (&items[..], hide) {
        return Some(sentence(one));
    }
    let mut counts: Vec<(&str, &str, usize)> = vec![];
    for item in &items {
        let (one, many) = noun(item);
        match counts.iter_mut().find(|(o, ..)| *o == one) {
            Some((.., n)) => *n += 1,
            None => counts.push((one, many, 1)),
        }
    }
    let parts: Vec<String> = counts
        .iter()
        .map(|(one, many, n)| {
            if *n == 1 {
                one.to_string()
            } else {
                format!("{n} {many}")
            }
        })
        .collect();
    let (last, first) = parts.split_last()?;
    Some(match first {
        [] => format!("Today: {last}."),
        first => format!("Today: {} and {last}.", first.join(", ")),
    })
}

fn noun(item: &Coming) -> (&'static str, &'static str) {
    match &item.fact {
        Fact::Parcel(_) => ("a parcel", "parcels"),
        Fact::Bill(_) => ("a bill to pay", "bills to pay"),
        Fact::Trip(t) => match t.mode {
            Mode::Flight => ("a flight", "flights"),
            Mode::Train => ("a train", "trains"),
            Mode::Bus => ("a bus", "buses"),
            Mode::Ferry => ("a ferry", "ferries"),
            Mode::Stay => ("a hotel", "hotels"),
            Mode::Car => ("a rental car", "rental cars"),
        },
        Fact::Booking(b) => match b.what {
            What::Table => ("a table", "tables"),
            What::Event => ("an event", "events"),
            What::Appointment => ("an appointment", "appointments"),
        },
        Fact::Code(_) => ("a code", "codes"),
    }
}

/// The clock of a moment there.
fn clock(m: &Moment) -> Option<&str> {
    m.local.get(11..16)
}

fn sentence(item: &Coming) -> String {
    let at =
        |m: &Moment, before: &str| clock(m).map(|t| format!("{before}{t}")).unwrap_or_default();
    match &item.fact {
        Fact::Parcel(p) => match &p.shop {
            Some(shop) => format!("A parcel from {shop} arrives."),
            None => "A parcel arrives.".into(),
        },
        Fact::Bill(b) => {
            let sum = b
                .currency
                .as_ref()
                .map_or(b.amount.clone(), |c| format!("{c} {}", b.amount));
            format!("{sum} to {} is due.", b.who)
        }
        Fact::Trip(t) => {
            let Some(leg) = t.legs.get(item.leg) else {
                return String::new();
            };
            let to = |leg: &Leg| leg.to.as_ref().map(|p| p.name.clone()).unwrap_or_default();
            let vehicle = match t.mode {
                Mode::Flight => "Flight",
                Mode::Train => "Train",
                Mode::Bus => "Bus",
                Mode::Ferry => "Ferry",
                Mode::Stay => {
                    return format!(
                        "Check in at {}{}.",
                        leg.from.name,
                        at(&leg.start, ", from ")
                    )
                }
                Mode::Car if item.ends => {
                    let back = leg.end.as_ref().map(|e| at(e, " by ")).unwrap_or_default();
                    return format!("The rental car goes back{back}.");
                }
                Mode::Car => return format!("Pick up the rental car{}.", at(&leg.start, " at ")),
            };
            format!("{vehicle} to {}{}.", to(leg), at(&leg.start, " at "))
        }
        Fact::Booking(b) => {
            let what = if b.what == What::Table {
                format!("Table at {}", b.name)
            } else {
                b.name.clone()
            };
            format!("{what}{}.", at(&b.start, " at "))
        }
        Fact::Code(_) => String::new(),
    }
}
