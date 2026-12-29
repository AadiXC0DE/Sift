//! At hand: what a mail says that somebody needs, ready to use. Codes, parcels,
//! trips, bookings and bills, read on this computer without AI.
//!
//! * [`markup`] and [`schema`] read schema.org from the HTML a sender wrote.
//! * [`pass`] reads tickets and boarding passes (`.pkpass`).
//! * [`codes`], [`carriers`], [`parcels`] and [`bills`] are rules for text, with
//!   [`words`] and [`dates`] below them.
//! * [`store`] keeps what was found, and [`cards`] is what the interface shows.
//!
//! Mail is written by strangers. What is read here is text and a link that is
//! only opened when the user presses it, and showing nothing is always better
//! than showing something wrong.

pub mod airports;
pub mod arrival;
pub mod bills;
pub mod cards;
pub mod carriers;
pub mod codes;
pub mod dates;
pub mod markup;
pub mod parcels;
pub mod pass;
pub mod schema;
pub mod store;
pub mod words;

use crate::db::now_ms;
use crate::errors::SiftError;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Grows when the rules get better: everything is then read again.
pub const VERSION: i64 = 1;
/// The setting that turns all of this on.
pub const SETTING: &str = "atHand";
/// Nothing in one mail is worth more cards than this.
const MOST: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Fact {
    Code(Code),
    Parcel(Parcel),
    Trip(Trip),
    Booking(Booking),
    Bill(Bill),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Code {
    pub code: String,
    /// Until when it works, in milliseconds.
    pub until: i64,
    /// The mail says so. Otherwise it is a guess.
    pub stated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Sent,
    /// With the driver.
    Out,
    /// Waits where it can be fetched.
    Pickup,
    Delivered,
    Problem,
    Cancelled,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Parcel {
    pub what: Option<String>,
    pub shop: Option<String>,
    pub carrier: Option<String>,
    pub number: Option<String>,
    /// The page that shows where it is. Always https.
    pub link: Option<String>,
    /// The day it is expected, `YYYY-MM-DD`.
    pub day: Option<String>,
    /// Between which times that day, `HH:MM`.
    pub window: Option<(String, String)>,
    pub state: Option<State>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Flight,
    Train,
    Bus,
    Ferry,
    /// From checking in to checking out.
    Stay,
    /// From picking a car up to bringing it back.
    Car,
}

/// A time on the clock of the place it is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    /// `2027-03-04T09:05`, or `2027-03-04` when only the day is known.
    pub local: String,
    /// The same as a moment, when the place's zone is known.
    pub at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub name: String,
    /// The three letters of an airport.
    pub code: Option<String>,
    pub address: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leg {
    pub from: Place,
    /// A stay has no other place.
    pub to: Option<Place>,
    pub start: Moment,
    pub end: Option<Moment>,
    /// `LH 902`.
    pub number: Option<String>,
    pub seat: Option<String>,
    pub coach: Option<String>,
    pub gate: Option<String>,
    pub terminal: Option<String>,
    pub platform: Option<String>,
}

/// What a scanner reads from a ticket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Barcode {
    /// `qr`, `aztec` or `pdf417`.
    pub format: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trip {
    pub mode: Mode,
    /// The airline, the railway or the company the car is from.
    pub by: Option<String>,
    pub reference: Option<String>,
    pub legs: Vec<Leg>,
    pub cancelled: bool,
    pub barcode: Option<Barcode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    Table,
    Event,
    Appointment,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Booking {
    pub what: What,
    /// The restaurant, the concert or what the appointment is for.
    pub name: String,
    pub place: Option<String>,
    pub start: Moment,
    pub end: Option<Moment>,
    pub people: Option<i64>,
    pub seat: Option<String>,
    pub reference: Option<String>,
    pub cancelled: bool,
    pub barcode: Option<Barcode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bill {
    pub who: String,
    /// A plain number when there is a currency, and otherwise the sum the way
    /// the mail writes it.
    pub amount: String,
    /// Three letters, from markup.
    pub currency: Option<String>,
    /// The last day to pay it, `YYYY-MM-DD`.
    pub day: String,
    pub number: Option<String>,
    pub paid: bool,
}

/// What a mail is read from.
#[derive(Debug, Clone, Default)]
pub struct Mail<'a> {
    pub from_name: &'a str,
    pub from_email: &'a str,
    pub subject: &'a str,
    /// When it was received.
    pub at: i64,
    /// What it says, as lines.
    pub text: &'a str,
    /// What [`markup::read`] found in the HTML of the sender.
    pub markup: &'a [Value],
    /// Attached passes.
    pub passes: Vec<Vec<u8>>,
}

impl Mail<'_> {
    /// Who a person would say it is from.
    fn sender(&self) -> String {
        let name = words::tidy(self.from_name, 60);
        if !name.is_empty() && !name.contains('@') {
            return name;
        }
        crate::unsubscribe::domain_of(self.from_email)
    }

    fn day(&self) -> NaiveDate {
        let at = chrono::DateTime::from_timestamp_millis(self.at).unwrap_or_default();
        at.with_timezone(&chrono::Local).date_naive()
    }
}

/// How long a code is offered when the mail doesn't say how long it works.
const CODE_WORKS_MS: i64 = 15 * 60_000;

/// Everything of use in a mail. What the sender marked up counts before what
/// the text seems to say.
pub fn read(mail: &Mail<'_>) -> Vec<Fact> {
    let lines = words::lines(mail.text);
    let mut facts = schema::read(mail);
    for bytes in &mail.passes {
        if let Some(fact) = pass::read(bytes, mail) {
            // The pass knows the seat, and the markup of the same mail the rest.
            match facts.iter_mut().find(|f| same(f, &fact)) {
                Some(known) => *known = merged(&fact, known),
                None => facts.push(fact),
            }
        }
    }
    let has = |facts: &[Fact], kind: &str| facts.iter().any(|f| f.kind() == kind);
    if facts.is_empty() {
        if let Some(found) = codes::read(mail.subject, &lines) {
            let works = found.minutes.map_or(CODE_WORKS_MS, |m| m * 60_000);
            facts.push(Fact::Code(Code {
                code: found.code,
                until: mail.at + works,
                stated: found.minutes.is_some(),
            }));
            return facts;
        }
    }
    let sender = mail.sender();
    if !has(&facts, "parcel") {
        let found = parcels::read(mail.subject, &lines, &sender, mail.day());
        facts.extend(found.into_iter().map(Fact::Parcel));
    }
    if !has(&facts, "bill") {
        let found = bills::read(mail.subject, &lines, &sender, mail.day());
        facts.extend(found.map(Fact::Bill));
    }
    facts.truncate(MOST);
    facts
}

/// The same thing in two mails, or in the mail and in its pass.
fn same(a: &Fact, b: &Fact) -> bool {
    // Two without a number have nothing in common.
    if a.kind() == b.kind() && a.key().is_some() && a.key() == b.key() {
        return true;
    }
    match (a, b) {
        (Fact::Trip(a), Fact::Trip(b)) => {
            a.mode == b.mode && a.legs.iter().any(|l| b.legs.iter().any(|m| l.same_as(m)))
        }
        (Fact::Booking(a), Fact::Booking(b)) => {
            a.start.local == b.start.local && a.name.eq_ignore_ascii_case(&b.name)
        }
        _ => false,
    }
}

impl Fact {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Code(_) => "code",
            Self::Parcel(_) => "parcel",
            Self::Trip(_) => "trip",
            Self::Booking(_) => "booking",
            Self::Bill(_) => "bill",
        }
    }

    /// What it is about: the same in every mail about the same parcel, trip or
    /// bill. Nothing when no other mail can be about it.
    pub fn key(&self) -> Option<String> {
        let clean = |s: &str| {
            let kept: String = s.chars().filter(|c| c.is_alphanumeric()).collect();
            kept.to_uppercase()
        };
        let known = |s: &Option<String>| s.as_deref().map(clean).filter(|s| s.len() >= 4);
        match self {
            Self::Code(_) => None,
            Self::Parcel(p) => known(&p.number),
            Self::Trip(t) => known(&t.reference),
            Self::Booking(b) => known(&b.reference),
            Self::Bill(b) => known(&b.number).map(|n| format!("{}/{n}", clean(&b.who))),
        }
    }
}

impl Leg {
    /// The same journey, perhaps with other times.
    fn same_as(&self, other: &Self) -> bool {
        let day = |l: &Self| l.start.local.get(..10).map(str::to_string);
        let place = |p: &Place| p.code.clone().unwrap_or_else(|| p.name.to_lowercase());
        let numbers = (&self.number, &other.number);
        if let (Some(a), Some(b)) = numbers {
            return a == b && day(self) == day(other);
        }
        day(self) == day(other)
            && place(&self.from) == place(&other.from)
            && self.to.as_ref().map(place) == other.to.as_ref().map(place)
    }
}

/// What is known when a newer mail says something about the same thing: the
/// newer one is right, and what it leaves out still holds.
pub fn merged(newer: &Fact, older: &Fact) -> Fact {
    fn or<T: Clone>(a: &Option<T>, b: &Option<T>) -> Option<T> {
        a.clone().or_else(|| b.clone())
    }
    match (newer, older) {
        (Fact::Parcel(n), Fact::Parcel(o)) => Fact::Parcel(Parcel {
            what: or(&n.what, &o.what),
            shop: or(&n.shop, &o.shop),
            carrier: or(&n.carrier, &o.carrier),
            number: or(&n.number, &o.number),
            link: or(&n.link, &o.link),
            day: or(&n.day, &o.day),
            // Times belong to their day.
            window: if n.day.is_some() {
                n.window.clone()
            } else {
                o.window.clone()
            },
            state: or(&n.state, &o.state),
        }),
        (Fact::Trip(n), Fact::Trip(o)) => Fact::Trip(Trip {
            mode: n.mode,
            by: or(&n.by, &o.by),
            reference: or(&n.reference, &o.reference),
            legs: merged_legs(&n.legs, &o.legs),
            cancelled: n.cancelled,
            barcode: or(&n.barcode, &o.barcode),
        }),
        (Fact::Booking(n), Fact::Booking(o)) => Fact::Booking(Booking {
            place: or(&n.place, &o.place),
            end: if n.start == o.start {
                or(&n.end, &o.end)
            } else {
                n.end.clone()
            },
            people: or(&n.people, &o.people),
            seat: or(&n.seat, &o.seat),
            reference: or(&n.reference, &o.reference),
            barcode: or(&n.barcode, &o.barcode),
            ..n.clone()
        }),
        (Fact::Bill(n), Fact::Bill(o)) => Fact::Bill(Bill {
            number: or(&n.number, &o.number),
            ..n.clone()
        }),
        _ => newer.clone(),
    }
}

/// A mail about one leg of several changes that one. Anything else is a new
/// plan.
fn merged_legs(newer: &[Leg], older: &[Leg]) -> Vec<Leg> {
    let known = |leg: &Leg| older.iter().position(|o| o.same_as(leg));
    let filled = |leg: &Leg, o: &Leg| Leg {
        seat: leg.seat.clone().or_else(|| o.seat.clone()),
        coach: leg.coach.clone().or_else(|| o.coach.clone()),
        gate: leg.gate.clone().or_else(|| o.gate.clone()),
        terminal: leg.terminal.clone().or_else(|| o.terminal.clone()),
        platform: leg.platform.clone().or_else(|| o.platform.clone()),
        number: leg.number.clone().or_else(|| o.number.clone()),
        end: leg.end.clone().or_else(|| o.end.clone()),
        ..leg.clone()
    };
    if newer.len() >= older.len() || newer.iter().any(|l| known(l).is_none()) {
        let fill = |l: &Leg| known(l).map_or_else(|| l.clone(), |at| filled(l, &older[at]));
        return newer.iter().map(fill).collect();
    }
    let changed = |o: &Leg| newer.iter().find(|n| o.same_as(n));
    older
        .iter()
        .map(|o| changed(o).map_or_else(|| o.clone(), |n| filled(n, o)))
        .collect()
}

/// The shop a parcel is from: not the carrier, which writes most of the mail
/// about it.
fn shop_of(sender: &str, carrier: &str) -> Option<String> {
    let low = words::plain(sender).to_ascii_lowercase();
    let carrier = words::plain(carrier).to_ascii_lowercase();
    let carriers = [
        "ups",
        "fedex",
        "dhl",
        "usps",
        "dpd",
        "gls",
        "hermes",
        "evri",
        "royal mail",
        "postnord",
        "post",
        "la poste",
        "colissimo",
        "chronopost",
        "tnt",
        "bpost",
        "postnl",
        "inpost",
        "correos",
        "seur",
        "mrw",
        "poste italiane",
        "brt",
        "budbee",
        "instabox",
        "blue dart",
        "delhivery",
        "ekart",
        "india post",
        "canada post",
        "australia post",
        "yamato",
        "sagawa",
        "ontrac",
        "lasership",
    ];
    let is_carrier = words::any(&low, &carriers) || (!carrier.is_empty() && low.contains(&carrier));
    (!is_carrier && !sender.is_empty()).then(|| sender.to_string())
}

pub(crate) fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

/// Whether a code can still be offered.
pub fn works(code: &Code) -> bool {
    code.until > now_ms()
}

#[cfg(test)]
mod tests;
