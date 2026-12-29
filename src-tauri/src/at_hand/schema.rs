//! What the schema.org types that Gmail knows say about a parcel, a trip, a
//! booking or a bill. A half-filled one is left out.

use super::markup::{get, types};
use super::words::{plain, tidy};
use super::{airports, carriers, dates, shop_of};
use super::{
    Barcode, Bill, Booking, Fact, Leg, Mail, Mode, Moment, Parcel, Place, State, Trip, What,
};
use crate::calendar::zone::Zone;
use chrono::{Duration, NaiveDateTime};
use chrono_tz::Tz;
use serde_json::Value;
use std::collections::HashSet;

/// The mail an item is in, with every time of day a reader sees there.
pub struct Around {
    pub at: i64,
    pub sender: String,
    pub shown: HashSet<(u32, u32)>,
}

impl Around {
    pub fn of(mail: &Mail<'_>) -> Self {
        Self {
            at: mail.at,
            sender: mail.sender(),
            shown: dates::clocks(&plain(mail.text).to_ascii_lowercase()),
        }
    }
}

pub fn read(mail: &Mail<'_>) -> Vec<Fact> {
    if mail.markup.is_empty() {
        return vec![];
    }
    let around = Around::of(mail);
    let mut out: Vec<Fact> = vec![];
    for item in mail.markup {
        for fact in item_facts(item, &around, 0) {
            add(&mut out, fact);
        }
    }
    out.retain(|f| sensible(f, mail.at));
    out
}

/// Whether anything here is worth keeping for better rules later.
pub fn is_of_use(item: &Value) -> bool {
    types(item).iter().any(|t| KNOWN.contains(&t.as_str()))
}

const KNOWN: &[&str] = &[
    "parceldelivery",
    "order",
    "flightreservation",
    "trainreservation",
    "busreservation",
    "boatreservation",
    "lodgingreservation",
    "rentalcarreservation",
    "foodestablishmentreservation",
    "eventreservation",
    "reservationpackage",
    "invoice",
];

fn item_facts(item: &Value, around: &Around, depth: usize) -> Vec<Fact> {
    let one = |fact: Option<Fact>| fact.into_iter().collect::<Vec<_>>();
    for kind in types(item) {
        let found = match kind.as_str() {
            "parceldelivery" => one(parcel(item, None, around)),
            "order" => order(item, around),
            "flightreservation" => one(journey(item, Mode::Flight, around)),
            "trainreservation" => one(journey(item, Mode::Train, around)),
            "busreservation" => one(journey(item, Mode::Bus, around)),
            "boatreservation" => one(journey(item, Mode::Ferry, around)),
            "lodgingreservation" => one(stay(item, around)),
            "rentalcarreservation" => one(car(item, around)),
            "foodestablishmentreservation" => one(booking(item, What::Table, around)),
            "eventreservation" => one(booking(item, What::Event, around)),
            "invoice" => one(invoice(item, around)),
            "reservationpackage" if depth < 3 => {
                let mut parts = list(item, "subReservation");
                // The number stands on the package, and the flights inside.
                let number = text(item, "reservationNumber", 40);
                parts
                    .iter_mut()
                    .for_each(|part| inherit(part, number.as_deref()));
                parts
                    .iter()
                    .flat_map(|p| item_facts(p, around, depth + 1))
                    .collect()
            }
            _ => continue,
        };
        return found;
    }
    vec![]
}

fn inherit(part: &mut Value, number: Option<&str>) {
    let missing = text(part, "reservationNumber", 40).is_none();
    if let (Some(map), Some(number), true) = (part.as_object_mut(), number, missing) {
        map.insert("reservationNumber".into(), number.into());
    }
}

/// One card for one trip: every leg has a reservation of its own, and so does
/// every traveller.
fn add(out: &mut Vec<Fact>, fact: Fact) {
    let Fact::Trip(new) = &fact else {
        if !out.contains(&fact) {
            out.push(fact);
        }
        return;
    };
    let known = out.iter_mut().find_map(|f| match f {
        Fact::Trip(t) if t.mode == new.mode && t.reference == new.reference => Some(t),
        _ => None,
    });
    let Some(trip) = known.filter(|_| !matches!(new.mode, Mode::Stay | Mode::Car)) else {
        if !out.contains(&fact) {
            out.push(fact);
        }
        return;
    };
    for leg in &new.legs {
        match trip.legs.iter_mut().find(|l| l.same_as(leg)) {
            // Another traveller in the same train.
            Some(same) => {
                let seats = [&same.seat, &leg.seat]
                    .into_iter()
                    .flatten()
                    .flat_map(|s| s.split(", "));
                let mut all: Vec<&str> = vec![];
                for seat in seats {
                    if !all.contains(&seat) {
                        all.push(seat);
                    }
                }
                let all = all.join(", ");
                same.seat = (!all.is_empty()).then_some(all);
            }
            None => trip.legs.push(leg.clone()),
        }
    }
    trip.legs.sort_by(|a, b| a.start.local.cmp(&b.start.local));
    trip.legs.truncate(8);
    trip.cancelled &= new.cancelled;
}

/// A day that is years away from the mail was not meant.
fn sensible(fact: &Fact, at: i64) -> bool {
    let near = |local: &str| {
        let Some(day) = dates::written(local) else {
            return false;
        };
        let days = (day.local.and_utc().timestamp_millis() - at) / 86_400_000;
        (-60..500).contains(&days)
    };
    match fact {
        Fact::Trip(t) => t.legs.iter().all(|l| near(&l.start.local)),
        Fact::Booking(b) => near(&b.start.local),
        Fact::Bill(b) => near(&b.day),
        Fact::Parcel(p) => p.day.as_deref().is_none_or(near),
        Fact::Code(_) => true,
    }
}

// Values -------------------------------------------------------------------

/// The first value of a property.
fn first<'a>(item: &'a Value, name: &str) -> Option<&'a Value> {
    match get(item, name)? {
        Value::Array(all) => all.first(),
        Value::Null => None,
        one => Some(one),
    }
}

/// Follows a path such as `reservationFor/airline`.
fn at<'a>(item: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('/').try_fold(item, first)
}

/// No honest order has more lines that matter here.
const LONGEST_LIST: usize = 50;

fn list(item: &Value, name: &str) -> Vec<Value> {
    match get(item, name) {
        Some(Value::Array(all)) => all.iter().take(LONGEST_LIST).cloned().collect(),
        Some(Value::Null) | None => vec![],
        Some(one) => vec![one.clone()],
    }
}

/// A value as text: a string, a number, or the name of what stands there.
fn as_text(value: &Value, longest: usize) -> Option<String> {
    let text = match value {
        Value::String(s) => crate::render::text::html_to_text(s),
        Value::Number(n) => n.to_string(),
        Value::Object(_) => {
            return ["@value", "name"]
                .iter()
                .find_map(|k| as_text(first(value, k)?, longest));
        }
        _ => return None,
    };
    let text = tidy(&text, longest);
    let low = text.to_ascii_lowercase();
    let nothing = [
        "",
        "-",
        "--",
        "null",
        "undefined",
        "none",
        "n/a",
        "na",
        "nan",
        "unknown",
        "tba",
        "tbd",
        "[object object]",
    ];
    // A template nobody filled in.
    let template = ["{{", "}}", "%%", "${", "<%", "[["]
        .iter()
        .any(|t| low.contains(t));
    (!nothing.contains(&low.as_str()) && !template).then_some(text)
}

fn text(item: &Value, path: &str, longest: usize) -> Option<String> {
    as_text(at(item, path)?, longest)
}

fn any_text(item: &Value, paths: &[&str], longest: usize) -> Option<String> {
    paths.iter().find_map(|p| text(item, p, longest))
}

/// An address of the web that may be opened: https and nothing else.
pub fn link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > 2_000 {
        return None;
    }
    let url = url::Url::parse(text).ok()?;
    let host = url.host_str()?;
    let named = url.username().is_empty() && url.password().is_none();
    let domain = host.contains('.') && host.parse::<std::net::IpAddr>().is_err();
    (url.scheme() == "https" && named && domain).then(|| url.to_string())
}

fn address(value: &Value) -> Option<String> {
    if let Value::String(_) = value {
        return as_text(value, 160);
    }
    let parts: Vec<String> = ["streetAddress", "postalCode", "addressLocality"]
        .iter()
        .filter_map(|k| text(value, k, 80))
        .collect();
    match &parts[..] {
        [] => text(value, "name", 160),
        [street, code, town] => Some(format!("{street}, {code} {town}")),
        some => Some(some.join(", ")),
    }
}

/// A reference people type in: `K7PWQX`. Long numbers are the sender's own.
fn reference(item: &Value) -> Option<String> {
    let found = any_text(
        item,
        &["reservationNumber", "reservationId", "confirmationNumber"],
        40,
    )?;
    (found.chars().count() <= 24).then_some(found)
}

fn cancelled(item: &Value) -> bool {
    let status = any_text(item, &["reservationStatus", "status"], 80).unwrap_or_default();
    let action = any_text(item, &["reservationFor/eventStatus"], 80).unwrap_or_default();
    [status, action]
        .iter()
        .any(|s| s.to_ascii_lowercase().contains("cancel"))
}

// Times --------------------------------------------------------------------

fn stamp(local: NaiveDateTime, day_only: bool) -> String {
    let format = if day_only {
        "%Y-%m-%d"
    } else {
        "%Y-%m-%dT%H:%M"
    };
    local.format(format).to_string()
}

/// A time on the clock of its place.
///
/// Senders often write the clock of the place and call it Greenwich, or add
/// their own zone to it. What the mail shows to its reader decides. When that
/// doesn't help either, only the day is kept.
pub fn moment(text: &str, zone: Option<Tz>, around: &Around) -> Option<Moment> {
    let written = dates::written(text)?;
    let clock = |t: NaiveDateTime| {
        use chrono::Timelike;
        (t.hour(), t.minute())
    };
    let day = |local| {
        Some(Moment {
            local: stamp(local, true),
            at: None,
        })
    };
    if written.day_only {
        return day(written.local);
    }
    let known = |local: NaiveDateTime, at: Option<i64>| {
        Some(Moment {
            local: stamp(local, false),
            at,
        })
    };
    let here = |local: NaiveDateTime| zone.map(|z| Zone::Named(z).instant(local, z));
    let shown = |t: NaiveDateTime| around.shown.contains(&clock(t));
    let Some(offset) = written.offset else {
        return known(written.local, here(written.local));
    };
    let instant = (written.local - Duration::minutes(offset.into()))
        .and_utc()
        .timestamp_millis();
    match zone {
        Some(zone) => {
            let local = Zone::Named(zone).local(instant, zone);
            if local == written.local {
                return known(local, Some(instant));
            }
            match (shown(written.local), shown(local)) {
                (true, false) => known(written.local, here(written.local)),
                (false, true) => known(local, Some(instant)),
                _ if local.date() == written.local.date() => day(local),
                _ => None,
            }
        }
        None if offset != 0 => known(written.local, Some(instant)),
        // “Z” with nothing to check it against but the text.
        None if shown(written.local) => known(written.local, None),
        None => day(written.local),
    }
}

/// The later one is only an end when it is one.
fn ending(start: &Moment, end: Option<Moment>, longest_days: i64) -> Option<Moment> {
    let end = end?;
    let (a, b) = (dates::written(&start.local)?, dates::written(&end.local)?);
    let ordered = match (start.at, end.at) {
        (Some(a), Some(b)) => a < b,
        // Without zones a flight to the west can land before it left.
        _ => b.local.date() >= a.local.date() - Duration::days(1) && start.local != end.local,
    };
    (ordered && (b.local - a.local) <= Duration::days(longest_days)).then_some(end)
}

// Parcels ------------------------------------------------------------------

fn parcel(item: &Value, order: Option<&Value>, around: &Around) -> Option<Fact> {
    parcel_of(item, order, None, around)
}

/// `inside` is what the order says was bought, worked out once for all its
/// deliveries: with a thousand of each it would take minutes.
fn parcel_of(
    item: &Value,
    order: Option<&Value>,
    inside: Option<&Option<String>>,
    around: &Around,
) -> Option<Fact> {
    let order = order.or_else(|| first(item, "partOfOrder"));
    let of_order = |paths: &[&str], longest| order.and_then(|o| any_text(o, paths, longest));
    let carrier = any_text(item, &["carrier", "provider", "hasDeliveryMethod"], 60);
    let number = text(item, "trackingNumber", 60);
    let known = number
        .as_deref()
        .and_then(|n| carriers::recognize(n, carrier.as_deref().unwrap_or("")));
    let until = any_text(item, &["expectedArrivalUntil", "expectedArrivalFrom"], 60);
    let from = text(item, "expectedArrivalFrom", 60);
    let until = until.and_then(|t| moment(&t, None, around));
    let from = from.and_then(|t| moment(&t, None, around));
    let day = until.as_ref().map(|m| m.local[..10].to_string());
    let clock = |m: &Option<Moment>| m.as_ref()?.local.get(11..16).map(str::to_string);
    let window = clock(&from).zip(clock(&until)).filter(|(a, b)| {
        a < b
            && a != "00:00"
            && from
                .as_ref()
                .is_some_and(|f| Some(&f.local[..10]) == day.as_deref())
    });
    let state = any_text(item, &["deliveryStatus", "orderStatus"], 80)
        .or_else(|| of_order(&["orderStatus"], 80))
        .and_then(|s| state(&s));
    let shop = of_order(&["merchant", "seller", "broker"], 60)
        .or_else(|| shop_of(&around.sender, carrier.as_deref().unwrap_or("")));
    let of_mail = any_text(item, &["trackingUrl", "url"], 2_000).and_then(|u| link(&u));
    // Nothing to follow and no day: that is a receipt.
    if number.is_none() && day.is_none() && state.is_none_or(|s| s == State::Delivered) {
        return None;
    }
    Some(Fact::Parcel(Parcel {
        what: names(item, "itemShipped").or_else(|| match inside {
            Some(known) => known.clone(),
            None => ordered(order?),
        }),
        shop,
        carrier: known
            .as_ref()
            .map(|k| k.carrier_name().to_string())
            .or(carrier),
        link: known.as_ref().and_then(carriers::Number::page).or(of_mail),
        number: known.map(|k| k.number).or(number),
        day,
        window,
        state,
    }))
}

fn state(status: &str) -> Option<State> {
    let status = status.to_ascii_lowercase();
    let is = |part: &str| status.contains(part);
    match () {
        _ if is("cancel") => Some(State::Cancelled),
        _ if is("outfordelivery") => Some(State::Out),
        _ if is("pickup") => Some(State::Pickup),
        _ if is("delivered") => Some(State::Delivered),
        _ if is("problem") => Some(State::Problem),
        _ if is("transit") || is("shipped") => Some(State::Sent),
        _ => None,
    }
}

/// “Linen tablecloth and 2 more”
fn some_of(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(one.clone()),
        [one, rest @ ..] => Some(format!("{one} and {} more", rest.len())),
    }
}

fn names(item: &Value, property: &str) -> Option<String> {
    let all: Vec<String> = list(item, property)
        .iter()
        .filter_map(|v| as_text(v, 90))
        .collect();
    some_of(&all)
}

fn ordered(order: &Value) -> Option<String> {
    let offers = list(order, "acceptedOffer")
        .into_iter()
        .filter_map(|o| text(&o, "itemOffered", 90));
    let items = list(order, "orderedItem")
        .into_iter()
        .filter_map(|i| any_text(&i, &["orderedItem", "name"], 90));
    let all: Vec<String> = offers.chain(items).collect();
    some_of(&all)
}

fn order(item: &Value, around: &Around) -> Vec<Fact> {
    let deliveries = list(item, "orderDelivery");
    let inside = ordered(item);
    let own: Vec<Fact> = deliveries
        .iter()
        .take(super::MOST)
        .filter_map(|d| parcel_of(d, Some(item), Some(&inside), around))
        .collect();
    if !own.is_empty() {
        return own;
    }
    // An order says it is on its way without saying how.
    let state = text(item, "orderStatus", 80).and_then(|s| state(&s));
    if !matches!(
        state,
        Some(State::Sent | State::Out | State::Pickup | State::Problem)
    ) {
        return vec![];
    }
    parcel(item, Some(item), around).into_iter().collect()
}

// Trips --------------------------------------------------------------------

/// The names of one end of a journey, in every type of vehicle.
fn stop(what: &Value, end: &str, mode: Mode) -> Option<(Place, Option<Tz>)> {
    let property = match mode {
        Mode::Flight => format!("{end}Airport"),
        Mode::Train => format!("{end}Station"),
        Mode::Bus => format!("{end}BusStop"),
        _ => format!("{end}BoatTerminal"),
    };
    let place = first(what, &property).or_else(|| first(what, &format!("{end}Station")))?;
    let code = text(place, "iataCode", 3)
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| {
            mode == Mode::Flight && c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase())
        });
    let zone = code.as_deref().and_then(airports::zone);
    let name = code
        .as_deref()
        .and_then(airports::city)
        .map(str::to_string)
        .or_else(|| as_text(place, 80))
        .or_else(|| code.clone())?;
    let address = first(place, "address").and_then(address);
    Some((
        Place {
            name,
            code,
            address,
        },
        zone,
    ))
}

fn journey(item: &Value, mode: Mode, around: &Around) -> Option<Fact> {
    let what = first(item, "reservationFor")?;
    let (from, from_zone) = stop(what, "departure", mode)?;
    let (to, to_zone) = stop(what, "arrival", mode)?;
    if from == to {
        return None;
    }
    let start = moment(&text(what, "departureTime", 60)?, from_zone, around)?;
    let end = text(what, "arrivalTime", 60).and_then(|t| moment(&t, to_zone, around));
    let by = any_text(what, &["airline", "provider", "seller"], 60)
        .or_else(|| any_text(item, &["provider", "bookingAgent"], 60));
    let seat = |paths: &[&str]| any_text(item, paths, 12);
    let leg = Leg {
        number: number(what, mode),
        seat: seat(&[
            "reservedTicket/ticketedSeat/seatNumber",
            "ticketedSeat/seatNumber",
            "airplaneSeat",
            "seat",
        ]),
        coach: (mode == Mode::Train)
            .then(|| {
                seat(&[
                    "reservedTicket/ticketedSeat/seatSection",
                    "ticketedSeat/seatSection",
                ])
            })
            .flatten(),
        gate: any_text(what, &["departureGate"], 12),
        terminal: any_text(what, &["departureTerminal"], 12).map(|t| without(&t, "terminal")),
        platform: any_text(what, &["departurePlatform"], 12),
        end: ending(&start, end, 3),
        start,
        from,
        to: Some(to),
    };
    Some(Fact::Trip(Trip {
        mode,
        by,
        reference: reference(item),
        legs: vec![leg],
        cancelled: cancelled(item),
        barcode: barcode(item),
    }))
}

/// “Terminal 2” where the label already says terminal.
fn without(text: &str, word: &str) -> String {
    let low = text.to_ascii_lowercase();
    match low.strip_prefix(word) {
        Some(rest) if !rest.trim().is_empty() => text[word.len()..].trim().to_string(),
        _ => text.to_string(),
    }
}

/// `LH 902`: the airline in front when the sender left it out.
fn number(what: &Value, mode: Mode) -> Option<String> {
    let own = any_text(what, &["flightNumber", "trainNumber", "busNumber"], 20);
    if mode != Mode::Flight {
        let name = any_text(what, &["trainName", "busName"], 30);
        return match (name, own) {
            (Some(name), Some(number)) if !name.contains(&number) => {
                Some(format!("{name} {number}"))
            }
            (name, number) => name.or(number),
        };
    }
    let own = own?.to_ascii_uppercase().replace([' ', '-'], "");
    let airline = any_text(what, &["airline/iataCode"], 3).map(|c| c.to_ascii_uppercase());
    if own.bytes().all(|b| b.is_ascii_digit()) {
        let digits = own.trim_start_matches('0');
        return airline
            .map(|a| format!("{a} {digits}"))
            .filter(|_| !digits.is_empty());
    }
    // Two signs for the airline, of which one may be a digit.
    let (code, digits) = own.split_at_checked(2)?;
    let plausible = digits.bytes().all(|b| b.is_ascii_digit()) && (1..=4).contains(&digits.len());
    Some(if plausible {
        format!("{code} {}", digits.trim_start_matches('0'))
    } else {
        own
    })
}

/// Google's own way to say what a ticket's code is: `qrCode:…`.
fn barcode(item: &Value) -> Option<Barcode> {
    let token = any_text(item, &["reservedTicket/ticketToken", "ticketToken"], 1_500)?;
    let (kind, message) = token.split_once(':')?;
    let format = match kind.to_ascii_lowercase().as_str() {
        "qrcode" | "qr" => "qr",
        "azteccode" | "aztec" => "aztec",
        "barcodepdf417" | "pdf417" => "pdf417",
        _ => return None,
    };
    // A link to a picture is not what the picture says.
    let picture = message.starts_with("//") || message.starts_with("http");
    (!message.is_empty() && !picture).then(|| Barcode {
        format: format.into(),
        message: message.into(),
    })
}

fn place(value: &Value) -> Option<Place> {
    Some(Place {
        name: as_text(value, 90)?,
        code: None,
        address: first(value, "address").and_then(address),
    })
}

/// Midnight stands for “no time given” where nobody checks in at midnight.
fn unless_midnight(text: String) -> String {
    let at = text.get(10..16).unwrap_or_default();
    if at.ends_with("00:00") {
        text[..10].to_string()
    } else {
        text
    }
}

fn stay(item: &Value, around: &Around) -> Option<Fact> {
    let hotel = first(item, "reservationFor").or_else(|| first(item, "lodgingUnit"))?;
    let time = |names: &[&str]| {
        let text = any_text(item, names, 60).or_else(|| any_text(hotel, names, 60))?;
        moment(&unless_midnight(text), None, around)
    };
    let start = time(&["checkinTime", "checkinDate"])?;
    let end = time(&["checkoutTime", "checkoutDate"]);
    let leg = Leg {
        from: place(hotel)?,
        to: None,
        end: ending(&start, end, 120),
        start,
        number: None,
        seat: None,
        coach: None,
        gate: None,
        terminal: None,
        platform: None,
    };
    Some(Fact::Trip(Trip {
        mode: Mode::Stay,
        by: any_text(item, &["provider", "bookingAgent"], 60),
        reference: reference(item),
        legs: vec![leg],
        cancelled: cancelled(item),
        barcode: None,
    }))
}

fn car(item: &Value, around: &Around) -> Option<Fact> {
    let from = first(item, "pickupLocation").and_then(place)?;
    let to = first(item, "dropoffLocation")
        .and_then(place)
        .filter(|to| *to != from);
    let start = moment(&text(item, "pickupTime", 60)?, None, around)?;
    let end = text(item, "dropoffTime", 60).and_then(|t| moment(&t, None, around));
    let leg = Leg {
        from,
        to,
        end: ending(&start, end, 120),
        start,
        number: any_text(item, &["reservationFor/name", "reservationFor/model"], 60),
        seat: None,
        coach: None,
        gate: None,
        terminal: None,
        platform: None,
    };
    Some(Fact::Trip(Trip {
        mode: Mode::Car,
        by: any_text(item, &["reservationFor/rentalCompany", "provider"], 60),
        reference: reference(item),
        legs: vec![leg],
        cancelled: cancelled(item),
        barcode: None,
    }))
}

// Bookings and bills -------------------------------------------------------

fn booking(item: &Value, what: What, around: &Around) -> Option<Fact> {
    let about = first(item, "reservationFor")?;
    let start = any_text(item, &["startTime", "startDate"], 60)
        .or_else(|| any_text(about, &["startDate", "startTime"], 60));
    let start = moment(&start?, None, around)?;
    let end = any_text(item, &["endTime", "endDate"], 60)
        .or_else(|| any_text(about, &["endDate", "endTime"], 60));
    let end = end.and_then(|t| moment(&t, None, around));
    let location = match what {
        What::Table => Some(about),
        _ => first(about, "location"),
    };
    let address = location.and_then(|l| first(l, "address")).and_then(address);
    let place = match what {
        What::Table => address,
        // “Kulturhuset, Sergels torg 3”
        _ => match (location.and_then(|l| as_text(l, 90)), address) {
            (Some(name), Some(address)) if !address.contains(&name) => {
                Some(format!("{name}, {address}"))
            }
            (name, address) => address.or(name),
        },
    };
    let people = any_text(item, &["partySize", "numSeats"], 10).and_then(|n| n.parse().ok());
    let seat = any_text(
        item,
        &[
            "reservedTicket/ticketedSeat/seatNumber",
            "ticketedSeat/seatNumber",
        ],
        20,
    );
    let row = any_text(
        item,
        &[
            "reservedTicket/ticketedSeat/seatRow",
            "ticketedSeat/seatRow",
        ],
        20,
    );
    Some(Fact::Booking(Booking {
        what,
        name: as_text(about, 120)?,
        place,
        end: ending(&start, end, 31),
        start,
        people: people.filter(|n| (1..=200).contains(n)),
        seat: match (row, seat) {
            (Some(row), Some(seat)) => Some(format!("{seat}, row {row}")),
            (_, seat) => seat,
        },
        reference: reference(item),
        cancelled: cancelled(item),
        barcode: barcode(item),
    }))
}

fn invoice(item: &Value, around: &Around) -> Option<Fact> {
    let status = text(item, "paymentStatus", 80)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let sum = first(item, "totalPaymentDue")?;
    let amount = any_text(sum, &["price", "value"], 30).or_else(|| as_text(sum, 30))?;
    let currency = any_text(sum, &["priceCurrency", "currency"], 3).map(|c| c.to_ascii_uppercase());
    let amount: String = amount
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
        .collect();
    // A comma is only the point of a number when it stands where one does.
    let amount = match amount.rsplit_once(',') {
        Some((whole, cents)) if cents.len() == 2 => {
            format!("{}.{cents}", whole.replace(['.', ','], ""))
        }
        _ => amount.replace(',', ""),
    };
    let value: f64 = amount.parse().ok()?;
    let currency =
        currency.filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()))?;
    let day =
        any_text(item, &["paymentDueDate", "paymentDue"], 60).and_then(|t| dates::written(&t))?;
    if !(0.005..10_000_000.0).contains(&value) {
        return None;
    }
    Some(Fact::Bill(Bill {
        // Not whom the markup names: anybody can write “Halden Energy” there.
        who: around.sender.clone(),
        amount,
        currency: Some(currency),
        day: day.local.date().to_string(),
        number: any_text(
            item,
            &[
                "confirmationNumber",
                "identifier",
                "invoiceNumber",
                "accountId",
            ],
            40,
        ),
        // Taken from the account by itself: nothing to do for the user.
        paid: status.contains("complete") || status.contains("automatic"),
    }))
}
