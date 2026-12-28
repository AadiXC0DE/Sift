//! Parcels in mail without markup: a carrier's number that proves itself, and
//! what stands beside it.

use super::carriers::{self, Number};
use super::dates::{dates, day_word};
use super::words::{any, first, Line};
use super::{Parcel, State};
use chrono::{Duration, NaiveDate};

/// What a mail about a parcel says somewhere.
#[rustfmt::skip]
const ABOUT: &[&str] = &[
    "tracking", "track", "shipped", "shipment", "shipping", "parcel", "package", "delivery", "delivered", "courier",
    "waybill", "on its way", "dispatched", "sendung", "sendungsnummer", "paket", "versandt", "versendet", "zustellung",
    "lieferung", "colis", "livraison", "expedie", "suivi", "envio", "paquete", "entrega", "seguimiento", "encomenda",
    "rastreamento", "spedizione", "pacco", "consegna", "tracciamento", "zending", "pakket", "bezorging", "bezorgd",
    "forsandelse", "leverans", "sparning", "przesylka", "przesylki", "paczka", "dostawa", "पार्सल", "डिलीवरी", "शिपमेंट",
    "発送", "配達", "お届け", "荷物", "追跡", "快递", "包裹", "物流", "发货", "配送",
];

/// The parcel goes back, or nobody has sent it: its number says nothing yet.
#[rustfmt::skip]
const NOT_COMING: &[&str] = &[
    "return label", "returns label", "return shipment", "your return", "retoure", "retourenlabel", "etiquette de retour",
    "devolucion", "reso", "retouretiket", "retur", "zwrot", "返品", "退货",
];

/// What stands before the day it comes.
#[rustfmt::skip]
const ARRIVES: &[&str] = &[
    "arriving", "arrives", "arrive", "arrival", "expected delivery", "estimated delivery", "scheduled delivery",
    "delivery date", "delivery day", "will be delivered", "to be delivered", "deliver on", "expected", "estimated",
    "scheduled for", "out for delivery", "delivery on", "delivery by", "voraussichtlich", "liefertermin", "zustellung",
    "wird zugestellt", "wird geliefert", "zugestellt am", "kommt", "lieferung", "livraison prevue", "livraison estimee",
    "sera livre", "arrivera", "arrivee prevue", "entrega prevista", "entrega estimada", "fecha de entrega", "llegara",
    "llega", "sera entregado", "previsao de entrega", "chegara", "chega", "sera entregue", "consegna prevista",
    "consegna stimata", "arrivera", "verwachte levering", "verwachte bezorging", "wordt bezorgd", "bezorgen", "levereras",
    "beraknad leverans", "forvantad", "kommer", "przewidywana dostawa", "planowana dostawa", "dostawa", "doreczenie",
    "डिलीवरी", "पहुंचेगा", "お届け予定", "配達予定", "到着予定", "お届け日", "预计送达", "预计", "送达", "到达",
];

#[rustfmt::skip]
const DELIVERED: &[&str] = &[
    "has been delivered", "was delivered", "is delivered", "delivered today", "delivered at", "we delivered",
    "wurde zugestellt", "wurde geliefert", "a ete livre", "a ete livree", "ha sido entregado", "fue entregado",
    "foi entregue", "e stato consegnato", "e stata consegnata", "is bezorgd", "har levererats", "zostala dostarczona",
    "zostala doreczona", "डिलीवर हो गया", "配達完了", "配達が完了", "已签收", "已送达",
];
/// The same as a heading.
#[rustfmt::skip]
const DELIVERED_SUBJECT: &[&str] = &["delivered", "zugestellt", "geliefert", "livre", "livree", "entregado", "entregue", "consegnato", "bezorgd", "levererat", "dostarczono"];
#[rustfmt::skip]
const OUT: &[&str] = &[
    "out for delivery", "in zustellung", "in der zustellung", "en cours de livraison", "en reparto", "saiu para entrega",
    "in consegna oggi", "wordt vandaag bezorgd", "levereras idag", "wydana do doreczenia", "डिलीवरी के लिए निकल", "配達中", "派送中",
];
#[rustfmt::skip]
const PICKUP: &[&str] = &[
    "ready for pickup", "ready for pick-up", "ready for collection", "ready to collect", "ready to be picked up",
    "abholbereit", "zur abholung bereit", "liegt zur abholung", "pret a etre retire", "disponible en point", "listo para recoger",
    "lista para recoger", "pronto para retirada", "pronto per il ritiro", "ligt voor je klaar", "ligt klaar", "klar att hamta",
    "gotowa do odbioru", "待取件",
];
#[rustfmt::skip]
const SENT: &[&str] = &[
    "has shipped", "have shipped", "was shipped", "has been shipped", "just shipped", "is on its way", "are on their way",
    "on its way", "on the way", "has been dispatched", "was dispatched", "has been sent", "in transit", "ist unterwegs",
    "wurde versandt", "wurde versendet", "wurde verschickt", "haben wir versandt", "a ete expedie", "a ete expediee", "est en route",
    "ha sido enviado", "esta en camino", "va en camino", "foi enviado", "esta a caminho", "e stato spedito", "e in viaggio",
    "is verzonden", "is onderweg", "har skickats", "ar pa vag", "zostala wyslana", "zostala nadana", "jest w drodze",
    "भेज दिया गया", "रास्ते में है", "発送しました", "発送いたしました", "発送されました", "已发货", "运输中", "已寄出",
];

/// How many lines may belong to one sentence about the parcel.
const OPENING: usize = 12;
const MOST: usize = 4;

pub fn read(subject: &str, lines: &[Line], from: &str, today: NaiveDate) -> Vec<Parcel> {
    let subject = Line::new(subject);
    let mail: String = std::iter::once(&subject)
        .chain(lines)
        .flat_map(|l| [l.low.as_str(), "\n"])
        .collect();
    let opening = || lines.iter().take(OPENING);
    if !any(&mail, ABOUT)
        || any(&subject.low, NOT_COMING)
        || opening().any(|l| any(&l.low, NOT_COMING))
    {
        return vec![];
    }
    let mut found: Vec<Number> = vec![];
    for line in std::iter::once(&subject).chain(lines) {
        for number in carriers::numbers(line, &mail) {
            if !found.contains(&number) {
                found.push(number);
            }
        }
    }
    let state = state(&subject, lines);
    let day = arrives(&subject, lines, today).filter(|_| state != Some(State::Delivered));
    found
        .into_iter()
        .take(MOST)
        .map(|number| Parcel {
            what: None,
            shop: super::shop_of(from, number.carrier_name()),
            carrier: Some(number.carrier_name().to_string()),
            link: number.page(),
            number: Some(number.number),
            day: day.map(|d| d.to_string()),
            window: None,
            state,
        })
        .collect()
}

/// Where the parcel is. The subject knows best.
fn state(subject: &Line, lines: &[Line]) -> Option<State> {
    let of = |low: &str| {
        // “Out for delivery” before “on its way”, which such a mail also says.
        [
            (DELIVERED, State::Delivered),
            (OUT, State::Out),
            (PICKUP, State::Pickup),
            (SENT, State::Sent),
        ]
        .into_iter()
        .find(|(phrases, _)| any(low, phrases))
        .map(|(_, state)| state)
    };
    if let Some(state) = of(&subject.low) {
        return Some(state);
    }
    if first(&subject.low, DELIVERED_SUBJECT).is_some_and(|(at, _)| at == 0) {
        return Some(State::Delivered);
    }
    lines.iter().take(OPENING).find_map(|l| of(&l.low))
}

/// The day beside a word for arriving, in the same line or the one below.
fn arrives(subject: &Line, lines: &[Line], today: NaiveDate) -> Option<NaiveDate> {
    let likely = |day: &NaiveDate| (-1..60).contains(&(*day - today).num_days());
    let all: Vec<&Line> = std::iter::once(subject).chain(lines).collect();
    let mut days: Vec<NaiveDate> = vec![];
    for (i, line) in all.iter().enumerate() {
        let Some((_, end)) = first(&line.low, ARRIVES) else {
            continue;
        };
        let after = &line.low[end..];
        let below = || {
            let label = !after.contains(char::is_alphanumeric);
            all.get(i + 1)
                .filter(|_| label)
                .and_then(|l| promised(&l.low, today))
        };
        days.extend(promised(after, today).or_else(below).filter(likely));
    }
    days.dedup();
    match days[..] {
        [day] => Some(day),
        _ => None,
    }
}

/// The day a text names. Of “4 March to 6 March” the later one: that is the
/// one that is promised.
fn promised(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    match &dates(text, today)[..] {
        [] => day_word(text, today),
        [one] => Some(one.date),
        [from, to, ..] => (from.date..=from.date + Duration::days(8))
            .contains(&to.date)
            .then_some(to.date),
    }
}
