//! Calendars and invitations.
//!
//! * [`ics`], [`event`], [`recur`], [`zone`], [`links`] read calendar files.
//! * [`invite`] is the card on a message, and the answer to it.
//! * [`feed`] keeps a copy of each calendar the user added.
//! * [`slots`] finds free time.
//! * [`store`] is what is kept in the database.
//!
//! Sift only reads calendars. An app password gives it mail and nothing else,
//! so answers travel as mail, and the organizer's program does the rest.

pub mod demo;
pub mod event;
pub mod feed;
pub mod ics;
pub mod invite;
pub mod links;
pub mod recur;
pub mod slots;
pub mod store;
pub mod zone;

use chrono_tz::Tz;
use event::{Answer, Instance, Span};
use serde::Serialize;
use zone::Zone;

/// The zone the interface runs in. It knows the name; Windows does not.
pub fn user_zone(name: &str) -> Tz {
    name.parse().unwrap_or(Tz::UTC)
}

/// The zone of this computer, for work that no interface asked for.
pub fn system_zone() -> Tz {
    iana_time_zone::get_timezone()
        .map(|name| user_zone(&name))
        .unwrap_or(Tz::UTC)
}

/// When something happens, for the interface.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Times {
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// The first and the last day it touches, `YYYY-MM-DD`.
    pub first_day: String,
    pub last_day: String,
}

impl Times {
    pub fn of(span: Span, user: Tz) -> Self {
        let day = |ms| {
            Zone::Named(user)
                .local(ms, user)
                .format("%Y-%m-%d")
                .to_string()
        };
        Self {
            start: span.start,
            end: span.end,
            all_day: span.whole_day,
            first_day: day(span.start),
            // Until midnight is not the next day.
            last_day: day((span.end - 1).max(span.start)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Join {
    pub url: String,
    pub service: String,
}

impl Join {
    pub fn of(meeting: &links::Meeting) -> Self {
        Self {
            url: meeting.url.clone(),
            service: meeting.service.to_string(),
        }
    }
}

/// One row of the agenda, with what opens under it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgendaEvent {
    pub calendar_id: String,
    pub uid: String,
    pub title: String,
    #[serde(flatten)]
    pub when: Times,
    pub repeats: Option<String>,
    pub location: String,
    pub join: Option<Join>,
    pub description: String,
    pub organizer: Option<event::Person>,
    pub people: Vec<event::Person>,
    pub tentative: bool,
    /// What the user answered, when they are on the list.
    pub answer: Option<Answer>,
}

impl AgendaEvent {
    pub fn of(calendar_id: &str, i: &Instance<'_>, me: &[String], user: Tz) -> Self {
        let event = i.event;
        Self {
            calendar_id: calendar_id.to_string(),
            uid: event.uid.clone(),
            title: event.title.clone(),
            when: Times::of(i.span, user),
            repeats: i.rule.map(|r| r.describe(event.start.local.date())),
            location: event.location.clone(),
            join: event.link.as_ref().map(Join::of),
            description: event.description.clone(),
            organizer: event.organizer.clone(),
            people: event.people.clone(),
            tentative: event.tentative,
            answer: me
                .iter()
                .find_map(|email| event.has(email))
                .map(|person| person.answer),
        }
    }
}
