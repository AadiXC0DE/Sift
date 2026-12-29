//! Boarding passes and tickets as phones keep them: `.pkpass`, a zip with a
//! `pass.json` in it.

use super::schema::{moment, Around};
use super::words::{plain, tidy};
use super::{airports, dates};
use super::{Barcode, Booking, Fact, Leg, Mail, Mode, Place, Trip, What};
use serde_json::Value;
use std::io::{Cursor, Read};

pub const MIME: &str = "application/vnd.apple.pkpass";
/// Pictures make a pass large. What is read of it is small.
pub const LARGEST: usize = 10 * 1024 * 1024;
const LARGEST_JSON: u64 = 512 * 1024;
const MOST_FILES: usize = 500;

/// Whether an attached file is a pass.
pub fn is_pass(filename: Option<&str>, mime: &str) -> bool {
    mime.eq_ignore_ascii_case(MIME)
        || filename.is_some_and(|f| f.to_ascii_lowercase().ends_with(".pkpass"))
}

fn json(bytes: &[u8]) -> Option<Value> {
    if bytes.len() > LARGEST {
        return None;
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    if zip.len() > MOST_FILES {
        return None;
    }
    let mut text = Vec::new();
    // The size in the file is only what the file says.
    zip.by_name("pass.json")
        .ok()?
        .take(LARGEST_JSON + 1)
        .read_to_end(&mut text)
        .ok()?;
    if text.len() as u64 > LARGEST_JSON {
        return None;
    }
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text);
    serde_json::from_slice(text).ok()
}

/// One thing a pass shows: what it calls it, and what it says.
struct Field {
    key: String,
    label: String,
    value: String,
}

fn fields(style: &Value) -> Vec<(&'static str, Field)> {
    let text = |v: Option<&Value>| match v {
        Some(Value::String(s)) => tidy(s, 120),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let mut out = vec![];
    for group in [
        "primaryFields",
        "headerFields",
        "secondaryFields",
        "auxiliaryFields",
        "backFields",
    ] {
        for field in style[group].as_array().into_iter().flatten().take(20) {
            let field = Field {
                key: plain(&text(field.get("key"))).to_ascii_lowercase(),
                label: text(field.get("label")),
                value: text(field.get("value")),
            };
            if !field.value.is_empty() {
                out.push((group, field));
            }
        }
    }
    out
}

pub fn read(bytes: &[u8], mail: &Mail<'_>) -> Option<Fact> {
    let pass = json(bytes)?;
    if pass["voided"].as_bool() == Some(true) {
        return None;
    }
    if let Some(style) = pass.get("boardingPass") {
        return boarding(&pass, style, mail);
    }
    pass.get("eventTicket")
        .and_then(|style| ticket(&pass, style, mail))
}

fn barcode(pass: &Value) -> Option<Barcode> {
    let all = pass["barcodes"].as_array().into_iter().flatten();
    all.chain(pass.get("barcode")).find_map(|code| {
        let format = match code["format"].as_str()? {
            "PKBarcodeFormatQR" => "qr",
            "PKBarcodeFormatAztec" => "aztec",
            "PKBarcodeFormatPDF417" => "pdf417",
            _ => return None,
        };
        let message = code["message"]
            .as_str()
            .filter(|m| !m.is_empty() && m.len() <= 2_000)?;
        Some(Barcode {
            format: format.into(),
            message: message.into(),
        })
    })
}

/// A field by what it is called, in its key or its label. Words are given
/// without accents and in small letters.
fn named(all: &[(&str, Field)], names: &[&str]) -> Option<String> {
    let is = |text: &str| names.contains(&plain(text).trim().to_ascii_lowercase().as_str());
    let found = all.iter().find(|(_, f)| is(&f.key) || is(&f.label))?;
    Some(tidy(&found.1.value, 24)).filter(|v| v != "-" && v != "--")
}

const REFERENCE: &[&str] = &[
    "pnr",
    "booking",
    "bookingreference",
    "booking reference",
    "booking ref",
    "booking code",
    "bookingcode",
    "reference",
    "confirmation",
    "confirmation code",
    "confirmationcode",
    "record locator",
    "recordlocator",
    "reservation",
    "buchungscode",
    "buchungsnummer",
    "reference de reservation",
    "localizador",
    "codigo de reserva",
    "codice prenotazione",
    "bokningsnummer",
    "boekingscode",
    "order",
    "order number",
];

fn boarding(pass: &Value, style: &Value, mail: &Mail<'_>) -> Option<Fact> {
    let mode = match style["transitType"].as_str()? {
        "PKTransitTypeAir" => Mode::Flight,
        "PKTransitTypeTrain" => Mode::Train,
        "PKTransitTypeBus" => Mode::Bus,
        "PKTransitTypeBoat" => Mode::Ferry,
        _ => return None,
    };
    let all = fields(style);
    let mut ends = all
        .iter()
        .filter(|(group, _)| *group == "primaryFields")
        .map(|(_, f)| f);
    let (from, to) = (ends.next()?, ends.next()?);
    let place = |f: &Field| {
        let is_code = mode == Mode::Flight
            && f.value.len() == 3
            && f.value.bytes().all(|b| b.is_ascii_uppercase());
        let code = is_code.then(|| f.value.clone());
        let city = code.as_deref().and_then(airports::city).map(str::to_string);
        // Apple shows the city as the label of the three letters.
        let name = city.unwrap_or_else(|| {
            if is_code && !f.label.is_empty() {
                tidy(&f.label, 60)
            } else {
                f.value.clone()
            }
        });
        Place {
            name,
            code,
            address: None,
        }
    };
    let (from, to) = (place(from), place(to));
    let zone = from.code.as_deref().and_then(airports::zone);
    let around = Around::of(mail);
    let start = moment(pass["relevantDate"].as_str()?, zone, &around)?;
    let number = named(
        &all,
        &[
            "flight",
            "flightnumber",
            "flight number",
            "flightno",
            "flight no",
            "flug",
            "flugnummer",
            "vol",
            "vuelo",
            "volo",
            "voo",
            "train",
            "trainnumber",
            "zug",
            "tag",
        ],
    );
    let leg = Leg {
        from,
        to: Some(to),
        start,
        end: None,
        number: number.map(|n| flight_number(&n)),
        seat: named(
            &all,
            &[
                "seat",
                "seatnumber",
                "seat number",
                "seats",
                "sitz",
                "sitzplatz",
                "platz",
                "siege",
                "asiento",
                "posto",
                "assento",
                "stoel",
                "plats",
            ],
        ),
        coach: named(
            &all,
            &[
                "coach", "car", "carriage", "wagen", "voiture", "coche", "carrozza", "vagn",
            ],
        ),
        gate: named(&all, &["gate", "porte", "puerta", "uscita"]),
        terminal: named(&all, &["terminal"]),
        platform: named(
            &all,
            &["platform", "track", "gleis", "voie", "binario", "spar"],
        ),
    };
    Some(Fact::Trip(Trip {
        mode,
        by: by(pass),
        reference: named(&all, REFERENCE),
        legs: vec![leg],
        cancelled: false,
        barcode: barcode(pass),
    }))
}

/// `LH0902` as people say it.
fn flight_number(text: &str) -> String {
    let bare = text.replace([' ', '-'], "").to_ascii_uppercase();
    match bare.split_at_checked(2) {
        Some((code, digits))
            if !digits.is_empty()
                && digits.len() <= 4
                && digits.bytes().all(|b| b.is_ascii_digit()) =>
        {
            format!("{code} {}", digits.trim_start_matches('0'))
        }
        _ => text.to_string(),
    }
}

fn by(pass: &Value) -> Option<String> {
    ["organizationName", "logoText"]
        .iter()
        .find_map(|k| pass[*k].as_str())
        .map(|s| tidy(s, 60))
        .filter(|s| !s.is_empty())
}

fn ticket(pass: &Value, style: &Value, mail: &Mail<'_>) -> Option<Fact> {
    let all = fields(style);
    let around = Around::of(mail);
    let start = moment(pass["relevantDate"].as_str()?, None, &around)?;
    let primary = all
        .iter()
        .find(|(group, _)| *group == "primaryFields")
        .map(|(_, f)| f.value.clone());
    let name = primary.or_else(|| pass["description"].as_str().map(|d| tidy(d, 120)))?;
    // A ticket whose largest word is a day or a time has its name elsewhere.
    let name = match dates::written(&name) {
        Some(_) => by(pass)?,
        None => name,
    };
    let long = |names: &[&str]| {
        let is = |t: &str| names.contains(&plain(t).trim().to_ascii_lowercase().as_str());
        all.iter()
            .find(|(_, f)| is(&f.key) || is(&f.label))
            .map(|(_, f)| f.value.clone())
    };
    Some(Fact::Booking(Booking {
        what: What::Event,
        name,
        place: long(&[
            "location", "venue", "place", "ort", "lieu", "lugar", "luogo", "plats", "locatie",
        ]),
        start,
        end: None,
        people: None,
        seat: named(
            &all,
            &[
                "seat", "seats", "sitz", "platz", "siege", "asiento", "posto", "plats",
            ],
        ),
        reference: named(&all, REFERENCE),
        cancelled: false,
        barcode: barcode(pass),
    }))
}
