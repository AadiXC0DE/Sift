//! What is known about logos, and which messages may carry one.

use super::domain::{is_public, of_address};
use super::fetch::Outcome;
use super::picture::same;
use super::trust::{confirmed, speaks_for_itself};
use crate::dto::{MessageMeta, ThreadRow};
use anyhow::Result;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

const DAY: i64 = 86_400_000;
/// Organizations that are looked at, by their newest mail. At a few thousand
/// bytes each this is also what keeps the table small.
pub(super) const MOST: usize = 300;
/// A site is asked again after this long, or sooner when it had nothing.
const AGAIN: i64 = 30 * DAY;
const AGAIN_AFTER_NOTHING: i64 = 7 * DAY;
/// Mail that has to be there first, and for how long. Somebody who writes for
/// the first time shows initials, whatever their site looks like.
const KNOWN_FROM: usize = 2;
const KNOWN_FOR: i64 = DAY;
/// Messages of one address, and of one conversation, that are looked at.
const NEWEST: usize = 20;
const OF_THREAD: usize = 50;

/// A logo as the interface gets it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Face {
    pub domain: String,
    /// What to put behind it. See `picture::Look`.
    pub look: String,
    /// A PNG in base64.
    pub png: String,
}

impl Face {
    fn new(domain: String, look: String, png: &[u8]) -> Self {
        Self {
            domain,
            look,
            png: base64::engine::general_purpose::STANDARD.encode(png),
        }
    }
}

/// What a try changed for the interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Change {
    pub found: Vec<Face>,
    pub gone: Vec<String>,
}

/// An organization whose site may be asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Sender {
    pub domain: String,
    /// The oldest mail that is surely from them.
    pub since: i64,
}

fn setting(c: &Connection, path: &str) -> Result<Option<rusqlite::types::Value>> {
    let value = c.query_row(
        "SELECT json_extract(value, ?1) FROM settings WHERE key='settings'",
        [path],
        |r| r.get(0),
    );
    Ok(value.optional()?.flatten())
}

/// Whether logos are shown.
pub fn wanted(c: &Connection) -> Result<bool> {
    let off = rusqlite::types::Value::Integer(0);
    Ok(setting(c, "$.showLogos")? != Some(off))
}

/// All of them at once: the list then has them in its first paint, and asks
/// for nothing while it is scrolled.
pub fn known(c: &Connection) -> Result<Vec<Face>> {
    if !wanted(c)? {
        return Ok(vec![]);
    }
    let mut s = c.prepare("SELECT domain, look, png FROM faces WHERE png IS NOT NULL")?;
    let rows = s.query_map([], |r| {
        Ok(Face::new(r.get(0)?, r.get(1)?, r.get_ref(2)?.as_blob()?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Organizations with their addresses, the newest mail first.
fn senders(c: &Connection) -> Result<Vec<(String, Vec<String>)>> {
    let own = crate::addresses::all_own(c)?;
    // Answered from the index alone, so a large mailbox is no trouble.
    let mut s = c.prepare(
        "SELECT lower(from_email) AS address, max(internal_date) FROM messages
         INDEXED BY messages_from_idx WHERE lower(from_email)>'' GROUP BY address",
    )?;
    let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut all: HashMap<String, (i64, Vec<String>)> = HashMap::new();
    for row in rows {
        let (address, at) = row?;
        if own.contains(&address) {
            continue;
        }
        if let Some(domain) = of_address(&address) {
            let entry = all.entry(domain).or_default();
            entry.0 = entry.0.max(at);
            entry.1.push(address);
        }
    }
    let mut all: Vec<_> = all.into_iter().collect();
    all.sort_by_key(|(domain, (at, _))| (std::cmp::Reverse(*at), domain.clone()));
    all.truncate(MOST);
    Ok(all.into_iter().map(|(d, (_, a))| (d, a)).collect())
}

/// Sites to ask now, at most this many.
pub fn due(c: &Connection, now: i64, limit: usize) -> Result<Vec<Sender>> {
    let mut asked = c.prepare("SELECT tried_at, found FROM faces WHERE domain=?")?;
    let mut out = vec![];
    for (domain, addresses) in senders(c)? {
        if out.len() == limit {
            break;
        }
        if !is_public(&domain) {
            continue;
        }
        let before = asked
            .query_row([&domain], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?)))
            .optional()?;
        if before.is_some_and(|(at, found)| {
            let wait = if found { AGAIN } else { AGAIN_AFTER_NOTHING };
            now - at < wait
        }) {
            continue;
        }
        if let Some(since) = known_since(c, &addresses, now)? {
            out.push(Sender { domain, since });
        }
    }
    Ok(out)
}

/// Since when an organization writes to the user, if it is more than a first
/// message, and surely them.
fn known_since(c: &Connection, addresses: &[String], now: i64) -> Result<Option<i64>> {
    // The oldest matter too: somebody can send twenty messages in a day.
    let mut s = c.prepare_cached(&format!(
        "SELECT m.internal_date, m.from_name, m.auth_results, m.list_unsubscribe IS NOT NULL, m.is_unread=0
         FROM (SELECT * FROM (SELECT rowid AS id, internal_date AS at FROM messages
                 INDEXED BY messages_from_idx WHERE lower(from_email)=?1
                 ORDER BY internal_date DESC LIMIT {NEWEST})
               UNION SELECT * FROM (SELECT rowid, internal_date FROM messages
                 INDEXED BY messages_from_idx WHERE lower(from_email)=?1
                 ORDER BY internal_date LIMIT {NEWEST})) x
         CROSS JOIN messages m ON m.rowid=x.id
         CROSS JOIN threads t ON t.account_id=m.account_id AND t.id=m.thread_id
         WHERE m.is_sent_by_me=0 AND m.is_draft=0 AND t.in_spam=0 AND t.in_trash=0
           AND m.label_ids NOT LIKE '%\"SPAM\"%' AND m.label_ids NOT LIKE '%\"TRASH\"%'"
    ))?;
    let (mut count, mut since) = (0, i64::MAX);
    // Asking a site for its logo tells it that somebody is there. Whoever sends
    // to a domain made for one person must not learn that from mail nobody read.
    let mut was_read = false;
    for address in addresses {
        let mut rows = s.query([address])?;
        while let Some(r) = rows.next()? {
            let name: Option<String> = r.get(1)?;
            let results: Option<String> = r.get(2)?;
            if confirmed(results.as_deref(), address)
                && speaks_for_itself(name.as_deref(), address, r.get(3)?)
            {
                count += 1;
                since = since.min(r.get(0)?);
                was_read |= r.get::<_, bool>(4)?;
            }
        }
    }
    let known = count >= KNOWN_FROM && now - since >= KNOWN_FOR && was_read;
    Ok(known.then_some(since))
}

/// Keep what a try brought. An answer that comes after logos were switched off
/// is thrown away.
pub fn keep(c: &Connection, sender: &Sender, outcome: &Outcome, now: i64) -> Result<Change> {
    if !wanted(c)? {
        return Ok(Change::default());
    }
    let Outcome::Found(picture) = outcome else {
        // Nobody there may be the user's own connection: again tomorrow.
        let tried = match outcome {
            Outcome::Unreachable => now - AGAIN_AFTER_NOTHING + DAY,
            _ => now,
        };
        // One that was found earlier stays: a site can be down for a day.
        c.execute(
            "INSERT INTO faces (domain, since, tried_at, found) VALUES (?1,?2,?3,0)
             ON CONFLICT(domain) DO UPDATE SET tried_at=?3, found=0",
            params![sender.domain, sender.since, tried],
        )?;
        return Ok(Change::default());
    };
    let mut change = Change::default();
    // The same picture at two organizations is the sign of a host that gives
    // every site one, or of somebody who dresses up as the other. Whoever has
    // written for longer keeps it.
    let others = lookalikes(c, &sender.domain, &picture.likeness)?;
    let theirs = !(others.iter()).any(|o| o.shown && o.since <= sender.since);
    if theirs {
        for other in others.iter().filter(|o| o.shown) {
            c.execute("UPDATE faces SET png=NULL WHERE domain=?", [&other.domain])?;
            change.gone.push(other.domain.clone());
        }
        // Whoever was refused because of one that has just lost it, such as
        // paypal.de, is asked again.
        if !change.gone.is_empty() {
            for other in others.iter().filter(|o| !o.shown) {
                c.execute(
                    "UPDATE faces SET tried_at=0 WHERE domain=?",
                    [&other.domain],
                )?;
            }
        }
    }
    let png = theirs.then_some(&picture.png);
    let look = picture.look.as_str();
    let had = c
        .query_row(
            "SELECT png FROM faces WHERE domain=?",
            [&sender.domain],
            |r| r.get::<_, Option<Vec<u8>>>(0),
        )
        .optional()?
        .flatten();
    c.execute(
        "INSERT OR REPLACE INTO faces (domain, png, look, likeness, since, tried_at, found)
         VALUES (?,?,?,?,?,?,1)",
        params![
            sender.domain,
            png,
            look,
            picture.likeness,
            sender.since,
            now
        ],
    )?;
    if had.as_ref() != png {
        match png {
            Some(png) => {
                let face = Face::new(sender.domain.clone(), look.into(), png);
                change.found.push(face);
            }
            None => change.gone.push(sender.domain.clone()),
        }
    }
    Ok(change)
}

/// Another organization with the same picture.
struct Lookalike {
    domain: String,
    since: i64,
    shown: bool,
}

fn lookalikes(c: &Connection, domain: &str, likeness: &[u8]) -> Result<Vec<Lookalike>> {
    let mut s = c.prepare(
        "SELECT domain, since, png IS NOT NULL, likeness FROM faces
         WHERE likeness IS NOT NULL AND domain<>?",
    )?;
    let mut rows = s.query([domain])?;
    let mut found = vec![];
    while let Some(r) = rows.next()? {
        let other: String = r.get(0)?;
        if same(r.get_ref(3)?.as_blob()?, likeness) {
            found.push(Lookalike {
                domain: other,
                since: r.get(1)?,
                shown: r.get(2)?,
            });
        }
    }
    Ok(found)
}

/// What no mail is here for any more. The list of these names would say who
/// used to write.
pub fn unused(c: &Connection) -> Result<Vec<String>> {
    let here: HashSet<String> = senders(c)?.into_iter().map(|(d, _)| d).collect();
    let mut s = c.prepare("SELECT domain FROM faces")?;
    let stored = s.query_map([], |r| r.get(0))?;
    let stored: Vec<String> = stored.collect::<rusqlite::Result<_>>()?;
    Ok(stored.into_iter().filter(|d| !here.contains(d)).collect())
}

pub fn forget(c: &Connection, domains: &[String]) -> Result<()> {
    for domain in domains {
        c.execute("DELETE FROM faces WHERE domain=?", [domain])?;
    }
    Ok(())
}

pub fn forget_all(c: &Connection) -> Result<()> {
    c.execute("DELETE FROM faces", [])?;
    Ok(())
}

/// Say on each row whose logo it may carry.
///
/// Only the organization the conversation is with, and only when every message
/// in it that names them is surely from them: one fake among real ones is what
/// a fake would want.
pub fn mark_rows(c: &Connection, rows: &mut [&mut ThreadRow]) -> Result<()> {
    if rows.is_empty() || !wanted(c)? {
        return Ok(());
    }
    let own = crate::addresses::all_own(c)?;
    let mut s = c.prepare_cached(&format!(
        "SELECT from_email, from_name, auth_results, list_unsubscribe IS NOT NULL FROM messages
         WHERE account_id=? AND thread_id=? AND is_sent_by_me=0 AND is_draft=0
           AND label_ids NOT LIKE '%\"TRASH\"%'
         ORDER BY internal_date DESC LIMIT {OF_THREAD}"
    ))?;
    for row in rows {
        // One message in Trash is not the whole conversation, but one in Spam
        // says enough about it.
        if row.label_ids.iter().any(|l| l == "SPAM") {
            continue;
        }
        let who = (row.participants.iter()).find(|p| !own.contains(&p.e.trim().to_lowercase()));
        let Some((who, domain)) = who.and_then(|p| Some((&p.e, of_address(&p.e)?))) else {
            continue;
        };
        let mut mail = s.query(params![row.account_id, row.id])?;
        // Whether their newest message is from a desk or a machine.
        let mut speaks = None;
        let mut sure = true;
        while let Some(r) = mail.next()? {
            let from: String = r.get::<_, Option<String>>(0)?.unwrap_or_default();
            if of_address(&from).as_ref() != Some(&domain) {
                continue;
            }
            let results: Option<String> = r.get(2)?;
            sure &= confirmed(results.as_deref(), &from);
            if !sure {
                break;
            }
            if speaks.is_none() && from.eq_ignore_ascii_case(who) {
                let name: Option<String> = r.get(1)?;
                speaks = Some(speaks_for_itself(name.as_deref(), &from, r.get(3)?));
            }
        }
        if sure && speaks == Some(true) {
            row.face = Some(domain);
        }
    }
    Ok(())
}

/// The same for the messages of an open conversation, each for itself.
pub fn mark_messages(c: &Connection, account: &str, messages: &mut [MessageMeta]) -> Result<()> {
    if messages.is_empty() || !wanted(c)? {
        return Ok(());
    }
    let mut s =
        c.prepare_cached("SELECT auth_results FROM messages WHERE account_id=? AND id=?")?;
    for m in messages.iter_mut().filter(|m| !m.is_sent_by_me) {
        if m.label_ids.iter().any(|l| l == "SPAM" || l == "TRASH") {
            continue;
        }
        let listed = m.list_unsubscribe.is_some();
        if !speaks_for_itself(m.from.n.as_deref(), &m.from.e, listed) {
            continue;
        }
        let results: Option<String> = s
            .query_row(params![account, m.id], |r| r.get(0))
            .optional()?
            .flatten();
        if confirmed(results.as_deref(), &m.from.e) {
            m.face = of_address(&m.from.e);
        }
    }
    Ok(())
}
