//! What the mail on this computer says about one person: since when, who wrote
//! last, about what, with which files, and when the next meeting is.
//!
//! Everything here is looked up, nothing is guessed, and nothing leaves the
//! computer. What the user writes down about somebody is in [`notes`].

pub mod notes;

use crate::calendar::event::{same_address, Answer};
use crate::calendar::{feed, Times};
use crate::db::Db;
use crate::dto::Address;
use crate::errors::SiftError;
use anyhow::Result;
use chrono_tz::Tz;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use std::collections::HashSet;

/// Shown at once. One more conversation is read, because the open one is left out.
const CONVERSATIONS: usize = 5;
const FILES: usize = 4;
/// How far one address is followed back. A robot can have sent thousands.
const LOOK_BACK: usize = 200;
/// Messages with attachments that are looked at for files worth naming.
const LOOK_AT_FILES: usize = 60;
const MAX_OTHERS: usize = 3;
const MAX_NAMESAKES: usize = 6;
const DAY: i64 = 86_400_000;
const MEETINGS_AHEAD: i64 = 56 * DAY;

/// A message, and where to find it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub account_id: String,
    pub thread_id: String,
    pub message_id: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    #[serde(flatten)]
    pub place: Place,
    pub subject: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedFile {
    #[serde(flatten)]
    pub place: Place,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub calendar_id: String,
    pub uid: String,
    pub title: String,
    #[serde(flatten)]
    pub when: Times,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    pub email: String,
    /// Other addresses that are surely theirs.
    pub others: Vec<String>,
    /// The first message between them and the user, from either side.
    pub first: Option<Place>,
    pub they_wrote: Option<Place>,
    pub you_wrote: Option<Place>,
    /// Newest first, each with the last message between them and the user.
    pub conversations: Vec<Conversation>,
    /// Whether there are more conversations than these.
    pub more: bool,
    /// Newest first, each name once.
    pub files: Vec<SharedFile>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    #[serde(flatten)]
    pub facts: Facts,
    pub note: String,
    pub meeting: Option<Meeting>,
}

/// An address as it is looked up.
pub fn plain(email: &str) -> String {
    email.trim().to_lowercase()
}

pub async fn person(db: &Db, email: &str, user: Tz) -> Result<Person, SiftError> {
    let address = plain(email);
    let facts = db.read(move |c| {
        let facts = facts(c, &address)?;
        let note = notes::read(c, &everyone(&facts))?;
        Ok((facts, note))
    });
    let (facts, note) = facts.await.map_err(db_error)?;
    let meeting = next_meeting(db, &everyone(&facts), user).await?;
    Ok(Person {
        facts,
        note,
        meeting,
    })
}

/// The next meeting with somebody.
pub async fn meeting_with(db: &Db, email: &str, user: Tz) -> Result<Option<Meeting>, SiftError> {
    let address = plain(email);
    let people = db.read(move |c| addresses(c, &address));
    next_meeting(db, &people.await.map_err(db_error)?, user).await
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

fn everyone(facts: &Facts) -> Vec<String> {
    let mut all = vec![facts.email.clone()];
    all.extend(facts.others.iter().cloned());
    all
}

/// The address and the others that are surely the same person's.
pub fn addresses(c: &Connection, email: &str) -> Result<Vec<String>> {
    let email = plain(email);
    let others = others(c, &email)?;
    Ok([vec![email], others].concat())
}

/// Conversations with somebody in some accounts, newest first.
pub fn threads_with(
    c: &Connection,
    accounts: &[String],
    people: &[String],
    since: i64,
    limit: usize,
) -> Result<Vec<(String, String)>> {
    let mut all = vec![];
    for address in people {
        all.extend(sent_to(c, address, false)?);
        all.extend(from(c, address, false)?);
    }
    all.retain(|m| m.place.at >= since && accounts.contains(&m.place.account_id));
    all.sort_by_key(|m| std::cmp::Reverse(m.place.at));
    let mut seen = HashSet::new();
    Ok(all
        .into_iter()
        .map(|m| (m.place.account_id, m.place.thread_id))
        .filter(|t| seen.insert(t.clone()))
        .take(limit)
        .collect())
}

/// A message as far as it matters here.
#[derive(Clone)]
struct Mail {
    place: Place,
    files: bool,
}

fn mail(r: &Row<'_>) -> rusqlite::Result<Mail> {
    Ok(Mail {
        place: Place {
            account_id: r.get(0)?,
            thread_id: r.get(1)?,
            message_id: r.get(2)?,
            at: r.get(3)?,
        },
        files: r.get::<_, i64>(4)? != 0,
    })
}

pub fn facts(c: &Connection, email: &str) -> Result<Facts> {
    let people = addresses(c, email)?;
    let (mut received, mut sent) = (vec![], vec![]);
    let mut first: Option<Place> = None;
    for address in &people {
        received.extend(from(c, address, false)?);
        sent.extend(sent_to(c, address, false)?);
        let oldest = [from(c, address, true)?, sent_to(c, address, true)?].concat();
        first = (oldest.into_iter().map(|m| m.place))
            .chain(first)
            .min_by_key(|p| p.at);
    }
    received.sort_by_key(|m| std::cmp::Reverse(m.place.at));
    sent.sort_by_key(|m| std::cmp::Reverse(m.place.at));

    let newest = |mail: &[Mail]| mail.first().map(|m| m.place.clone());
    let (they_wrote, you_wrote) = (newest(&received), newest(&sent));
    let mut all = received;
    all.extend(sent);
    all.sort_by_key(|m| std::cmp::Reverse(m.place.at));
    let mut seen = HashSet::new();
    let mut threads = all
        .iter()
        .map(|m| &m.place)
        .filter(|p| seen.insert((p.account_id.as_str(), p.thread_id.as_str())));
    let mut conversations = vec![];
    for place in threads.by_ref().take(CONVERSATIONS) {
        conversations.push(Conversation {
            place: place.clone(),
            subject: c.query_row(
                "SELECT subject FROM threads WHERE account_id=? AND id=?",
                params![place.account_id, place.thread_id],
                |r| r.get(0),
            )?,
        });
    }
    let more = threads.next().is_some();
    Ok(Facts {
        files: files(c, &all)?,
        email: people[0].clone(),
        others: people[1..].to_vec(),
        first,
        they_wrote,
        you_wrote,
        conversations,
        more,
    })
}

/// Mail in Trash and Junk says nothing about where one stands with somebody.
const KEPT: &str = "CROSS JOIN threads t ON t.account_id=m.account_id AND t.id=m.thread_id AND t.in_trash=0 AND t.in_spam=0";

/// The end to start at, and how far to go.
fn walk(oldest: bool) -> (&'static str, usize) {
    if oldest {
        ("ASC", 1)
    } else {
        ("DESC", LOOK_BACK)
    }
}

/// What came from an address, newest first, or only the oldest.
fn from(c: &Connection, address: &str, oldest: bool) -> Result<Vec<Mail>> {
    let (order, limit) = walk(oldest);
    let mut s = c.prepare_cached(&format!(
        "SELECT m.account_id, m.thread_id, m.id, m.internal_date, m.has_attachments
         FROM messages m INDEXED BY messages_from_idx {KEPT}
         WHERE lower(m.from_email)=?1 AND m.is_draft=0 AND m.is_sent_by_me=0
         ORDER BY m.internal_date {order} LIMIT {limit}"
    ))?;
    let rows = s.query_map([address], mail)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What the user sent to an address, in To or Cc, newest first, or only the
/// oldest.
fn sent_to(c: &Connection, address: &str, oldest: bool) -> Result<Vec<Mail>> {
    let (order, limit) = walk(oldest);
    let mut s = c.prepare_cached(&format!(
        "SELECT m.account_id, m.thread_id, m.id, m.internal_date, m.has_attachments
         FROM sent_to x CROSS JOIN messages m ON m.account_id=x.account_id AND m.id=x.message_id {KEPT}
         WHERE x.address=?1 ORDER BY x.at {order} LIMIT {limit}"
    ))?;
    let rows = s.query_map([address], mail)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// To and Cc, which are stored as lists in two columns.
fn recipients(r: &Row<'_>, column: usize) -> rusqlite::Result<Vec<Address>> {
    let list = |column: usize| -> rusqlite::Result<Vec<Address>> {
        let json: String = r.get(column)?;
        Ok(serde_json::from_str(&json).unwrap_or_default())
    };
    let mut all = list(column)?;
    all.extend(list(column + 1)?);
    Ok(all)
}

fn same_name(a: Option<&str>, b: &str) -> bool {
    a.is_some_and(|a| a.trim().to_lowercase() == b.trim().to_lowercase())
}

/// What somebody calls themselves, if it is a name that says who they are:
/// “Jonas” or “Support” does not.
fn full_name(c: &Connection, address: &str) -> Result<Option<String>> {
    let name: Option<Option<String>> = c
        .query_row(
            "SELECT from_name FROM messages INDEXED BY messages_from_idx
             WHERE lower(from_email)=? AND is_draft=0 ORDER BY internal_date DESC LIMIT 1",
            [address],
            |r| r.get(0),
        )
        .optional()?;
    Ok(name
        .flatten()
        .map(|n| n.trim().to_string())
        .filter(|n| n.split_whitespace().count() >= 2 && !n.contains('@')))
}

/// Other addresses of the same person, only when that is sure.
///
/// A name proves nothing: anybody can write as “Jonas Weber”. What does is
/// that Jonas himself, from an address the user knew first and in a
/// conversation the user took part in, put his other address in To or Cc. A
/// newer address that claims to belong to an older one is how somebody would
/// pretend to be him, so that direction counts for nothing.
fn others(c: &Connection, email: &str) -> Result<Vec<String>> {
    let Some(name) = full_name(c, email)? else {
        return Ok(vec![]);
    };
    let mine: HashSet<String> = c
        .prepare_cached("SELECT email FROM accounts")?
        .query_map([], |r| Ok(plain(&r.get::<_, String>(0)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let since = |address: &str| -> Result<i64> {
        let first = from(c, address, true)?.into_iter().next();
        Ok(first.map_or(i64::MAX, |m| m.place.at))
    };
    let known = since(email)?;
    let mut found: Vec<String> = vec![];
    for other in claimed(c, email, &name)? {
        if other != email && !mine.contains(&other) && known < since(&other)? {
            found.push(other);
        }
    }
    // The other way round: whoever claimed this address, the user wrote to.
    let namesakes = c
        .prepare_cached(&format!(
            "SELECT DISTINCT address FROM sent_to WHERE name=?1 COLLATE NOCASE AND address<>?2 LIMIT {MAX_NAMESAKES}"
        ))?
        .query_map([name.as_str(), email], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for other in namesakes {
        if mine.contains(&other) || found.contains(&other) {
            continue;
        }
        if since(&other)? < known && claimed(c, &other, &name)?.iter().any(|a| a == email) {
            found.push(other);
        }
    }
    found.truncate(MAX_OTHERS);
    Ok(found)
}

/// Addresses under their own name that somebody put in To or Cc, in
/// conversations the user wrote in.
fn claimed(c: &Connection, address: &str, name: &str) -> Result<Vec<String>> {
    let mut s = c.prepare_cached(&format!(
        "SELECT to_json, cc_json, from_name FROM (
           SELECT m.to_json, m.cc_json, m.from_name, m.account_id, m.thread_id
           FROM messages m INDEXED BY messages_from_idx {KEPT}
           WHERE lower(m.from_email)=?1 AND m.is_draft=0 AND m.is_sent_by_me=0
           ORDER BY m.internal_date DESC LIMIT {LOOK_BACK}
         ) x WHERE EXISTS (SELECT 1 FROM messages s WHERE s.account_id=x.account_id
           AND s.thread_id=x.thread_id AND s.is_sent_by_me=1 AND s.is_draft=0)"
    ))?;
    let rows = s.query_map([address], |r| {
        Ok((recipients(r, 0)?, r.get::<_, Option<String>>(2)?))
    })?;
    let mut found: Vec<String> = vec![];
    for row in rows {
        let (to, own) = row?;
        if !same_name(own.as_deref(), name) {
            continue;
        }
        for a in to.iter().filter(|a| same_name(a.n.as_deref(), name)) {
            let other = plain(&a.e);
            if other.contains('@') && !found.contains(&other) {
                found.push(other);
            }
        }
    }
    Ok(found)
}

/// The newest files that went back and forth. Invitations and the pictures of
/// a signature are not files anybody shared.
fn files(c: &Connection, all: &[Mail]) -> Result<Vec<SharedFile>> {
    let mut s = c.prepare_cached(
        "SELECT filename FROM attachments
         WHERE account_id=? AND message_id=? AND is_inline=0 AND trim(COALESCE(filename,''))<>''
           AND lower(mime) NOT LIKE 'text/calendar%' AND lower(filename) NOT LIKE '%.ics'
           AND NOT (lower(mime) LIKE 'image/%' AND content_id IS NOT NULL)
         ORDER BY part_id",
    )?;
    let mut found: Vec<SharedFile> = vec![];
    for m in all.iter().filter(|m| m.files).take(LOOK_AT_FILES) {
        let names = s.query_map(params![m.place.account_id, m.place.message_id], |r| {
            r.get::<_, String>(0)
        })?;
        for name in names {
            let name = name?;
            if found.len() < FILES && !found.iter().any(|f| f.name == name) {
                found.push(SharedFile {
                    place: m.place.clone(),
                    name,
                });
            }
        }
        if found.len() == FILES {
            break;
        }
    }
    Ok(found)
}

/// The next meeting that both the user and the person still go to.
async fn next_meeting(db: &Db, people: &[String], user: Tz) -> Result<Option<Meeting>, SiftError> {
    let now = crate::db::now_ms();
    let is_them = |email: &str| people.iter().any(|p| same_address(p, email));
    let events = feed::agenda(db, now, now + MEETINGS_AHEAD, user).await?;
    Ok(events
        .into_iter()
        .filter(|e| e.when.end > now && e.answer != Some(Answer::Declined))
        .find(|e| {
            let guest = e.people.iter().find(|p| is_them(&p.email));
            match guest {
                Some(guest) => guest.answer != Answer::Declined,
                None => e.organizer.as_ref().is_some_and(|o| is_them(&o.email)),
            }
        })
        .map(|e| Meeting {
            calendar_id: e.calendar_id,
            uid: e.uid,
            title: e.title,
            when: e.when,
        }))
}

#[cfg(test)]
mod tests;
