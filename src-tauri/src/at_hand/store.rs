//! What was found, one row for each fact, and which messages were read by
//! which rules. Both go with their message.

use super::{db_error, markup, merged, pass, same, schema, words, Fact, Mail, State, VERSION};
use crate::db::{bodies::uz, now_ms, Db};
use crate::dto::MessageRef;
use crate::errors::SiftError;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Notify;

const DAY: i64 = 86_400_000;
/// How far back mail from before this feature is read, once.
const BACK_DAYS: i64 = 120;
/// Markup beyond this is not kept for better rules.
const LARGEST_MARKUP: usize = 64 * 1024;

/// Told whenever what is known changed, also from tasks without a window.
pub(super) static CHANGED: Notify = Notify::const_new();
/// Told when the feature was turned on.
pub(super) static LOOK: Notify = Notify::const_new();

/// A message in the inbox or an archive: mail in Spam and Trash says nothing,
/// and neither does what the user wrote.
pub(super) const COUNTS: &str = "m.is_draft=0 AND m.is_sent_by_me=0 AND NOT EXISTS (
    SELECT 1 FROM message_labels l WHERE l.account_id=m.account_id AND l.message_id=m.id
      AND l.label_id IN ('SPAM','TRASH'))";

/// What a transport has in its hands when it stores a message.
#[derive(Default)]
pub struct Source {
    /// The HTML as it was sent. `None` for a message that was stored before.
    pub html: Option<String>,
    pub text: Option<String>,
    pub passes: Vec<Vec<u8>>,
    /// There is a pass that isn't on this computer yet.
    pub pass_elsewhere: bool,
}

/// A stored message, as far as facts are concerned.
#[derive(Default)]
struct Known {
    from_name: String,
    from_email: String,
    subject: String,
    at: i64,
    markup: Option<Vec<u8>>,
}

pub async fn enabled(db: &Db) -> bool {
    db.settings_get().await.is_ok_and(|s| s.at_hand)
}

/// Read a message and keep what it says. Whatever goes wrong here must not
/// keep the message itself from being stored.
pub async fn take(db: &Db, message: &MessageRef, source: Source) {
    if let Err(e) = try_take(db, message, source).await {
        log::warn!("looking for facts in a message failed: {e}");
    }
}

async fn try_take(db: &Db, message: &MessageRef, source: Source) -> Result<()> {
    if !enabled(db).await {
        return Ok(());
    }
    let (account, id) = (message.account_id.clone(), message.message_id.clone());
    let known = db
        .read(move |c| {
            let sql = format!(
                "SELECT COALESCE(m.from_name,''), COALESCE(m.from_email,''), m.subject, m.internal_date, r.markup
                 FROM messages m LEFT JOIN facts_read r ON r.account_id=m.account_id AND r.message_id=m.id
                 WHERE m.account_id=? AND m.id=? AND {COUNTS}"
            );
            let row = |r: &rusqlite::Row<'_>| {
                Ok(Known {
                    from_name: r.get(0)?,
                    from_email: r.get(1)?,
                    subject: r.get(2)?,
                    at: r.get(3)?,
                    markup: r.get(4)?,
                })
            };
            Ok(c.query_row(&sql, params![account, id], row).optional()?)
        })
        .await?;
    let Some(known) = known else {
        return Ok(());
    };
    let read = tokio::task::spawn_blocking(move || read_source(&known, &source)).await?;
    let message = message.clone();
    let changed = db.write(move |c| put(c, &message, &read)).await?;
    if changed {
        CHANGED.notify_one();
    }
    Ok(())
}

/// What a message was found to say, ready to be stored.
struct Read {
    facts: Vec<Fact>,
    markup: Option<Vec<u8>>,
    /// Gmail has more than what is here: the HTML as it was sent, or a pass.
    more: bool,
}

fn read_source(known: &Known, source: &Source) -> Read {
    let kept: Vec<Value> = match (&source.html, &known.markup) {
        (Some(html), _) => markup::read(html)
            .into_iter()
            .filter(schema::is_of_use)
            .collect(),
        (None, Some(packed)) => serde_json::from_str(&uz(packed)).unwrap_or_default(),
        (None, None) => vec![],
    };
    let text = source.text.clone().unwrap_or_default();
    let mail = Mail {
        from_name: &known.from_name,
        from_email: &known.from_email,
        subject: &known.subject,
        at: known.at,
        text: &text,
        markup: &kept,
        passes: source.passes.clone(),
    };
    // One message nobody foresaw must not end the work on all others.
    let facts = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| super::read(&mail)))
        .inspect_err(|_| log::error!("a message could not be searched for facts"))
        .unwrap_or_default();
    let packed = (!kept.is_empty())
        .then(|| serde_json::to_string(&kept).unwrap_or_default())
        .filter(|json| json.len() <= LARGEST_MARKUP)
        .and_then(|json| zstd::encode_all(json.as_bytes(), 3).ok());
    let markup_lost = source.html.is_none() && known.markup.is_none();
    let worth_asking = markup_lost
        && !facts.iter().any(|f| f.kind() == "code")
        && promises_markup(&known.subject, &text);
    Read {
        more: source.pass_elsewhere || worth_asking,
        markup: packed,
        facts,
    }
}

/// Whether a message from before this feature is of the kind that comes with
/// markup. It was thrown away when the message was stored, and only Gmail
/// still has it.
fn promises_markup(subject: &str, text: &str) -> bool {
    #[rustfmt::skip]
    const KINDS: &[&str] = &[
        "itinerary", "boarding pass", "your flight", "flight confirmation", "e-ticket", "booking confirmation",
        "booking confirmed", "booking reference", "reservation confirmed", "reservation confirmation", "check-in",
        "your booking", "your reservation", "your trip", "your stay", "your tickets", "has shipped", "out for delivery",
        "on its way", "track your", "tracking number", "buchungsbestatigung", "ihre buchung", "deine buchung", "bordkarte",
        "reservierung", "ihre reise", "sendungsverfolgung", "versandbestatigung", "confirmation de reservation",
        "votre reservation", "votre voyage", "suivi de colis", "confirmacion de reserva", "tu reserva", "tu vuelo", "tu pedido",
        "confirmacao de reserva", "sua reserva", "conferma di prenotazione", "la tua prenotazione", "boekingsbevestiging",
        "je boeking", "bokningsbekraftelse", "din bokning", "din resa", "potwierdzenie rezerwacji", "twoja rezerwacja", "pnr",
        "बुकिंग", "予約", "预订", "订票",
    ];
    let start: String = text.chars().take(3_000).collect();
    let low = words::plain(&format!("{subject}\n{start}")).to_ascii_lowercase();
    words::any(&low, KINDS)
}

/// Replace what is known about a message. True when that changed something the
/// user could see.
fn put(c: &Connection, message: &MessageRef, read: &Read) -> Result<bool> {
    let (account, id) = (&message.account_id, &message.message_id);
    let exists: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE account_id=? AND id=?)",
        params![account, id],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(false);
    }
    let data: Vec<String> = read
        .facts
        .iter()
        .map(serde_json::to_string)
        .collect::<Result<_, _>>()?;
    let before: Vec<String> = c
        .prepare_cached("SELECT data FROM facts WHERE account_id=? AND message_id=? ORDER BY n")?
        .query_map(params![account, id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    c.prepare_cached(
        "INSERT INTO facts_read (account_id, message_id, version, markup, more) VALUES (?1,?2,?3,?4,?5)
         ON CONFLICT (account_id, message_id) DO UPDATE SET
           version=excluded.version, more=excluded.more, markup=COALESCE(excluded.markup, markup)",
    )?
    .execute(params![account, id, VERSION, read.markup, read.more])?;
    if before == data {
        return Ok(false);
    }
    c.execute(
        "DELETE FROM facts WHERE account_id=? AND message_id=?",
        params![account, id],
    )?;
    let mut insert = c.prepare_cached(
        "INSERT INTO facts (account_id, message_id, n, kind, key, until, data) VALUES (?,?,?,?,?,?,?)",
    )?;
    for (n, (fact, data)) in read.facts.iter().zip(&data).enumerate() {
        insert.execute(params![
            account,
            id,
            n as i64,
            fact.kind(),
            fact.key(),
            until(fact),
            data
        ])?;
    }
    Ok(true)
}

/// Until when a fact can matter. Only a first sieve for what is coming up, so
/// a day is taken to end where it ends last.
fn until(fact: &Fact) -> Option<i64> {
    let end = |local: &str| {
        let at = super::dates::written(local)?;
        Some(at.local.and_utc().timestamp_millis() + if at.day_only { 2 * DAY } else { DAY })
    };
    match fact {
        Fact::Code(c) => Some(c.until),
        Fact::Parcel(p) => p.day.as_deref().and_then(end),
        Fact::Trip(t) => t
            .legs
            .iter()
            .filter_map(|l| end(&l.end.as_ref().unwrap_or(&l.start).local))
            .max(),
        Fact::Booking(b) => end(&b.end.as_ref().unwrap_or(&b.start).local),
        Fact::Bill(b) => end(&b.day),
    }
}

/// A fact with where it is from.
#[derive(Debug, Clone)]
pub struct Row {
    pub account_id: String,
    pub thread_id: String,
    pub message_id: String,
    pub from: String,
    /// The domain it is from, which nobody can choose like a name.
    pub domain: String,
    /// The user's provider checked that it is from there.
    pub confirmed: bool,
    pub at: i64,
    pub key: Option<String>,
    pub fact: Fact,
}

const ROW: &str =
    "f.account_id, m.thread_id, f.message_id, COALESCE(NULLIF(m.from_name,''), m.from_email, ''),
    m.internal_date, f.key, f.data, COALESCE(m.from_email,''), m.auth_results
    FROM facts f JOIN messages m ON m.account_id=f.account_id AND m.id=f.message_id
    JOIN facts_read r ON r.account_id=f.account_id AND r.message_id=f.message_id AND r.hidden=0";

/// Rows that meet a condition, oldest first.
fn rows(c: &Connection, condition: &str, values: impl rusqlite::Params) -> Result<Vec<Row>> {
    let sql =
        format!("SELECT {ROW} WHERE {condition} AND {COUNTS} ORDER BY m.internal_date, m.id, f.n");
    let mut s = c.prepare_cached(&sql)?;
    let found = s.query_map(values, |r| {
        let data: String = r.get(6)?;
        let address: String = r.get(7)?;
        let results: Option<String> = r.get(8)?;
        let row = |fact| -> rusqlite::Result<Row> {
            Ok(Row {
                domain: crate::unsubscribe::domain_of(&address),
                confirmed: crate::faces::confirmed(results.as_deref(), &address),
                account_id: r.get(0)?,
                thread_id: r.get(1)?,
                message_id: r.get(2)?,
                from: words::tidy(&r.get::<_, String>(3)?, 60),
                at: r.get(4)?,
                key: r.get(5)?,
                fact,
            })
        };
        serde_json::from_str::<Fact>(&data)
            .ok()
            .map(row)
            .transpose()
    })?;
    // One that a later version wrote is skipped.
    Ok(found
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect())
}

/// Everything the account's mail says about one parcel, trip, booking or bill,
/// as the newest state. `newest` is the row it is shown with.
fn whole(c: &Connection, newest: Row) -> Result<Row> {
    let Some(key) = &newest.key else {
        return Ok(newest);
    };
    let all = rows(
        c,
        "f.account_id=? AND f.kind=? AND f.key=?",
        params![newest.account_id, newest.fact.kind(), key],
    )?;
    let state = all
        .into_iter()
        .map(|r| r.fact)
        .reduce(|older, newer| merged(&newer, &older));
    Ok(Row {
        fact: state.unwrap_or_else(|| newest.fact.clone()),
        ..newest
    })
}

/// Rows about the same thing as one row, at the newest mail about it.
fn grouped(all: Vec<Row>) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for row in all {
        let known = out.iter().position(|o| {
            // The same number is the same thing, whoever writes about it: the
            // shop and the carrier. Without one, only the same sender can say so.
            let related = (o.key.is_some() && o.key == row.key) || o.domain == row.domain;
            o.account_id == row.account_id
                && related
                && same(&o.fact, &row.fact)
                && !matches!(row.fact, Fact::Code(_))
        });
        match known {
            Some(at) => {
                let older = out.remove(at);
                let fact = merged(&row.fact, &older.fact);
                out.push(Row {
                    key: row.key.clone().or(older.key),
                    fact,
                    ..row
                });
            }
            None => out.push(row),
        }
    }
    out
}

impl Db {
    /// What an open conversation shows, each thing once.
    pub async fn facts_of_thread(&self, account_id: &str, thread_id: &str) -> Result<Vec<Row>> {
        let (account, thread) = (account_id.to_string(), thread_id.to_string());
        self.read(move |c| {
            let own = rows(
                c,
                "f.account_id=?1 AND f.message_id IN (SELECT id FROM messages WHERE account_id=?1 AND thread_id=?2)",
                params![account, thread],
            )?;
            let mut out = vec![];
            for row in grouped(own) {
                // An invitation has a card of its own, with an answer.
                let event = matches!(row.fact, Fact::Booking(_)) && has_invitation(c, &row)?;
                if !event {
                    out.push(whole(c, row)?);
                }
            }
            Ok(out)
        })
        .await
    }

    /// Codes that still work, newest first.
    pub async fn facts_codes(&self, account_ids: &[String]) -> Result<Vec<Row>> {
        let accounts = serde_json::to_string(account_ids)?;
        self.read(move |c| {
            let mut found = rows(
                c,
                "f.kind='code' AND f.until>? AND f.account_id IN (SELECT value FROM json_each(?))",
                params![now_ms(), accounts],
            )?;
            found.retain(|r| r.confirmed);
            found.reverse();
            Ok(found)
        })
        .await
    }

    /// The code in one message, while it works. A notification says it in
    /// Sift's own words, so it has to be known who it is from.
    pub async fn facts_code_of(&self, message: &MessageRef) -> Result<Option<String>> {
        let message = message.clone();
        self.read(move |c| {
            let found = rows(
                c,
                "f.kind='code' AND f.account_id=? AND f.message_id=? AND f.until>?",
                params![message.account_id, message.message_id, now_ms()],
            )?;
            let sure = found.into_iter().filter(|r| r.confirmed);
            Ok(sure.into_iter().find_map(|r| match r.fact {
                Fact::Code(code) => Some(code.code),
                _ => None,
            }))
        })
        .await
    }

    /// Trips, bookings, parcels and bills that are not over at a moment.
    pub async fn facts_ahead(&self, account_ids: &[String], from: i64) -> Result<Vec<Row>> {
        let accounts = serde_json::to_string(account_ids)?;
        self.read(move |c| {
            let found = rows(
                c,
                "f.kind IN ('trip','booking','parcel','bill') AND f.until>=? AND f.account_id IN (SELECT value FROM json_each(?))",
                params![from, accounts],
            )?;
            // In the calendar it no longer looks like a message from somebody.
            let sure = found.into_iter().filter(|r| r.confirmed).collect();
            let mut out: Vec<Row> = vec![];
            for row in grouped(sure) {
                out.push(whole(c, row)?);
            }
            Ok(one_parcel_each(out))
        })
        .await
    }

    /// Conversations in the inbox that hold nothing but codes that stopped
    /// working a day ago or longer.
    pub async fn facts_old_codes(&self, account_ids: &[String]) -> Result<Vec<Row>> {
        let accounts = serde_json::to_string(account_ids)?;
        self.read(move |c| {
            let sql = format!(
                "f.kind='code' AND f.until<? AND f.account_id IN (SELECT value FROM json_each(?))
                 AND EXISTS (SELECT 1 FROM threads t WHERE t.account_id=m.account_id AND t.id=m.thread_id
                   AND {} AND t.is_starred=0)
                 AND NOT EXISTS (SELECT 1 FROM messages o WHERE o.account_id=m.account_id AND o.thread_id=m.thread_id
                   AND NOT EXISTS (SELECT 1 FROM facts x WHERE x.account_id=o.account_id AND x.message_id=o.id
                     AND x.kind='code' AND x.until<?))",
                Db::inbox_condition()
            );
            let old = now_ms() - DAY;
            let mut found = rows(c, &sql, params![old, accounts, old])?;
            found.reverse();
            let mut seen = std::collections::HashSet::new();
            found.retain(|r| seen.insert((r.account_id.clone(), r.thread_id.clone())));
            Ok(found)
        })
        .await
    }

    /// The card on a message is wrong, or was not after all. In the same
    /// conversation older mail about the same thing goes with it.
    pub async fn facts_hide(&self, message: &MessageRef, hidden: bool) -> Result<()> {
        let message = message.clone();
        self.write(move |c| {
            c.execute(
                "UPDATE facts_read SET hidden=?3 WHERE account_id=?1 AND message_id IN (
                   SELECT ?2 UNION
                   SELECT o.message_id FROM facts f
                     JOIN messages m ON m.account_id=f.account_id AND m.id=f.message_id
                     JOIN facts o ON o.account_id=f.account_id AND o.kind=f.kind AND o.key=f.key
                     JOIN messages p ON p.account_id=o.account_id AND p.id=o.message_id AND p.thread_id=m.thread_id
                   WHERE f.account_id=?1 AND f.message_id=?2)",
                params![message.account_id, message.message_id, hidden],
            )?;
            Ok(())
        })
        .await?;
        CHANGED.notify_one();
        Ok(())
    }

    /// Forget everything, except what the user said was wrong.
    pub async fn facts_forget(&self) -> Result<()> {
        self.write(|c| {
            c.execute_batch(
                "DELETE FROM facts; DELETE FROM facts_read WHERE hidden=0;
                 UPDATE facts_read SET version=0, more=0, markup=NULL;",
            )?;
            Ok(())
        })
        .await?;
        CHANGED.notify_one();
        Ok(())
    }

    /// Messages of which Gmail has more than what is here, newest first.
    pub(super) async fn facts_more(&self, account_id: &str, limit: i64) -> Result<Vec<MessageRef>> {
        let account = account_id.to_string();
        self.read(move |c| {
            let sql = format!(
                "SELECT m.id FROM facts_read r JOIN messages m ON m.account_id=r.account_id AND m.id=r.message_id
                 WHERE r.account_id=? AND r.more=1 AND {COUNTS} ORDER BY m.internal_date DESC LIMIT ?"
            );
            let mut s = c.prepare(&sql)?;
            let ids = s.query_map(params![account, limit], |r| r.get::<_, String>(0))?;
            Ok(ids.map(|id| Ok(MessageRef::new(account.clone(), id?))).collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    pub(super) async fn facts_more_done(&self, message: &MessageRef) -> Result<()> {
        let message = message.clone();
        self.write(move |c| {
            c.execute(
                "UPDATE facts_read SET more=0 WHERE account_id=? AND message_id=?",
                params![message.account_id, message.message_id],
            )?;
            Ok(())
        })
        .await
    }
}

fn has_invitation(c: &Connection, row: &Row) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM attachments WHERE account_id=? AND message_id=? AND lower(mime) LIKE 'text/calendar%')",
        params![row.account_id, row.message_id],
        |r| r.get(0),
    )?)
}

/// An order says when it comes before anybody knows its number, and the
/// carrier says so again. That is one parcel.
fn one_parcel_each(all: Vec<Row>) -> Vec<Row> {
    let numbered: Vec<(Option<String>, Option<String>)> = all
        .iter()
        .filter_map(|r| match &r.fact {
            Fact::Parcel(p) if p.number.is_some() => Some((p.shop.clone(), p.day.clone())),
            _ => None,
        })
        .collect();
    let kept = |r: &Row| match &r.fact {
        Fact::Parcel(p) if p.state == Some(State::Delivered) => false,
        Fact::Parcel(p) if p.number.is_none() => !numbered
            .iter()
            .any(|(shop, day)| *day == p.day && (shop.is_none() || *shop == p.shop)),
        _ => true,
    };
    all.into_iter().filter(|r| kept(r)).collect()
}

/// Read the next messages of an account that these rules haven't seen, newest
/// first. `before` is where the last call ended. `None` when none are left.
pub async fn read_older(
    db: &Db,
    account_id: &str,
    before: (i64, String),
    most: i64,
) -> Result<Option<(i64, String)>> {
    let since = now_ms() - BACK_DAYS * DAY;
    let account = account_id.to_string();
    let batch = db
        .read(move |c| {
            // One account at a time follows its index, without sorting.
            let sql = format!(
                "SELECT m.id, m.internal_date FROM messages m
                 LEFT JOIN facts_read r ON r.account_id=m.account_id AND r.message_id=m.id
                 WHERE m.account_id=?1 AND m.internal_date BETWEEN ?2 AND ?3
                   AND (m.internal_date, m.id)<(?3, ?4) AND m.body_state='fetched'
                   AND COALESCE(r.version,0)<?5 AND {COUNTS}
                 ORDER BY m.internal_date DESC, m.id DESC LIMIT ?6"
            );
            let mut s = c.prepare(&sql)?;
            let values = params![account, since, before.0, before.1, VERSION, most];
            let rows = s.query_map(values, |r| {
                let id: String = r.get(0)?;
                Ok((MessageRef::new(account.clone(), id), r.get::<_, i64>(1)?))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    let Some(last) = batch.last().map(|(m, at)| (*at, m.message_id.clone())) else {
        return Ok(None);
    };
    for (message, _) in batch {
        let Some((html, text, ..)) = db.bodies_get(&message).await? else {
            continue;
        };
        let source = Source {
            text: Some(crate::render::text::body_text(
                html.as_deref(),
                text.as_deref(),
            )),
            ..passes_here(db, &message).await?
        };
        try_take(db, &message, source).await?;
    }
    Ok(Some(last))
}

/// The passes attached to a stored message.
async fn passes_here(db: &Db, message: &MessageRef) -> Result<Source> {
    let mut source = Source::default();
    for file in db.attachments_for_message(message).await? {
        if !pass::is_pass(file.filename.as_deref(), &file.mime) || file.size > pass::LARGEST as i64
        {
            continue;
        }
        match crate::attachments::stored_bytes(db, message, &file.id).await {
            Ok(Some((bytes, _))) => source.passes.push(bytes),
            _ => source.pass_elsewhere = true,
        }
    }
    Ok(source)
}

/// Go through the mail from before this feature, slowly: other work goes
/// first. It goes on where it ended when Sift is started again, because every
/// message remembers which rules read it.
pub(super) async fn read_all_older(db: &Db, busy: &AtomicUsize) -> Result<(), SiftError> {
    use std::time::Duration;
    for account in db.accounts_list().await.map_err(db_error)? {
        let mut before = (i64::MAX, String::new());
        while enabled(db).await {
            if busy.load(Ordering::SeqCst) > 0 {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
            let next = read_older(db, &account.id, before, 20).await;
            match next.map_err(db_error)? {
                Some(next) => before = next,
                None => break,
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
    Ok(())
}

/// Do what the setting says, after it may have changed: turned off, nothing is
/// kept.
pub async fn follow_setting(db: &Db) -> Result<(), SiftError> {
    if enabled(db).await {
        LOOK.notify_one();
        return Ok(());
    }
    db.facts_forget().await.map_err(db_error)
}
