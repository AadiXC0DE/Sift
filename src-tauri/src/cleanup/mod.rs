//! Clean up: the senders of bulk mail, how much of it was read, and what can be
//! done about each.
//!
//! The list is made from mail on this computer and needs no connection.
//! Leaving a list goes through [`crate::unsubscribe`], archiving through the
//! gestures every other view uses, and "from now on" through a rule. The one
//! thing stored here is who was left and when, as a value in `settings`.

pub mod classify;
pub mod demo;

use crate::db::{now_ms, Db};
use crate::dto::{MailRule, RuleAction, RuleCondition, UnsubscribeResult};
use crate::errors::SiftError;
use classify::{Headers, Source};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const DAY: i64 = 86_400_000;
/// How far back mail is counted.
const WINDOW: i64 = 90 * DAY;
/// Mail that was already on its way when a list was left does not count
/// against its sender.
const GRACE: i64 = 4 * DAY;
const LEFT_KEY: &str = "cleanup.unsubscribed";

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

/// One row: a mailing list or a sender, in one account.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sender {
    pub account_id: String,
    pub key: String,
    pub name: String,
    pub address: String,
    pub is_list: bool,
    /// Messages in the last 90 days, and how many of them were read.
    pub received: i64,
    pub read: i64,
    /// Messages in the inbox that "Archive" would move.
    pub inbox: i64,
    pub last_at: Option<i64>,
    /// The newest message. Its links are the ones that still work.
    pub message_id: Option<String>,
    /// Also sends receipts, bills, codes or the like.
    pub needed: bool,
    pub unsubscribed_at: Option<i64>,
    /// Still writes, more than a few days after that.
    pub still_writes: bool,
    /// A rule already archives what arrives.
    pub archived_by_rule: bool,
}

/// Who was left, by account and key.
type Left = BTreeMap<String, BTreeMap<String, LeftSender>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LeftSender {
    at: i64,
    name: String,
    address: String,
}

fn read_left(c: &Connection) -> anyhow::Result<Left> {
    let raw: Option<String> = c
        .query_row(
            "SELECT value FROM settings WHERE key=?",
            params![LEFT_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default())
}

fn write_left(c: &Connection, left: &Left) -> anyhow::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO settings (key,value) VALUES (?,?)",
        params![LEFT_KEY, serde_json::to_string(left)?],
    )?;
    Ok(())
}

/// An account was removed from Sift, and what was left in it goes too.
pub(crate) fn forget_account(c: &Connection, account: &str) -> anyhow::Result<()> {
    let mut left = read_left(c)?;
    if left.remove(account).is_some() {
        write_left(c, &left)?;
    }
    Ok(())
}

/// Change what was left in one account, in one transaction.
async fn change_left(
    db: &Db,
    account: String,
    change: impl FnOnce(&mut BTreeMap<String, LeftSender>) + Send + 'static,
) -> Result<(), SiftError> {
    db.write_tx(move |tx| {
        let mut left = read_left(tx)?;
        change(left.entry(account).or_default());
        write_left(tx, &left)
    })
    .await
    .map_err(db_error)
}

/// The columns [`Mail::read`] takes, in order.
const COLUMNS: &str =
    "m.id, m.thread_id, m.internal_date, COALESCE(m.from_name,''), COALESCE(m.from_email,''), \
    m.to_json, m.cc_json, COALESCE(m.reply_to,''), m.subject, COALESCE(m.list_unsubscribe,''), \
    COALESCE(m.list_unsubscribe_post_value,''), m.is_unread";

/// A stored message, borrowed from its row: most of them are only counted.
struct Mail<'a> {
    id: &'a str,
    thread: &'a str,
    at: i64,
    subject: &'a str,
    unread: bool,
    headers: Headers<'a>,
}

impl<'a> Mail<'a> {
    fn read(r: &'a rusqlite::Row<'_>) -> anyhow::Result<Self> {
        let text = |i: usize| -> anyhow::Result<&'a str> { Ok(r.get_ref(i)?.as_str()?) };
        Ok(Self {
            id: text(0)?,
            thread: text(1)?,
            at: r.get(2)?,
            headers: Headers {
                from_name: text(3)?,
                from_email: text(4)?,
                to: text(5)?,
                cc: text(6)?,
                reply_to: text(7)?,
                list_unsubscribe: text(9)?,
                post_value: text(10)?,
            },
            subject: text(8)?,
            unread: r.get::<_, i64>(11)? != 0,
        })
    }
}

/// Everything known about one sender while its messages are read.
#[derive(Default)]
struct Group {
    source: Option<Source>,
    names: HashMap<String, i64>,
    received: i64,
    read: i64,
    last: Option<(i64, String)>,
    needed: bool,
    /// Conversations in the inbox that only this sender wrote.
    threads: Vec<(String, i64)>,
}

/// A conversation in the inbox: its one sender, or nothing when somebody else
/// is in it too. Archiving moves whole conversations, so those stay.
type InboxThreads = HashMap<String, (Option<usize>, i64)>;

#[derive(Default)]
struct Scan {
    groups: Vec<Group>,
    by_key: HashMap<String, usize>,
}

impl Scan {
    /// The group a message belongs to, created when it is the first one.
    fn group(&mut self, mail: &Mail<'_>, own: &HashSet<String>) -> Option<usize> {
        let source = classify::source(&mail.headers, own)?;
        let index = *self
            .by_key
            .entry(source.key.clone())
            .or_insert(self.groups.len());
        if index == self.groups.len() {
            self.groups.push(Group {
                source: Some(source),
                ..Default::default()
            });
        }
        Some(index)
    }

    fn count(&mut self, index: usize, mail: &Mail<'_>, since: i64) {
        let group = &mut self.groups[index];
        if mail.at >= since {
            group.received += 1;
            group.read += i64::from(!mail.unread);
        }
        if group.last.as_ref().is_none_or(|(at, _)| mail.at > *at) {
            group.last = Some((mail.at, mail.id.to_string()));
        }
        let name = mail.headers.from_name.trim();
        if !name.is_empty() {
            match group.names.get_mut(name) {
                Some(n) => *n += 1,
                None => drop(group.names.insert(name.to_string(), 1)),
            }
        }
        group.needed = group.needed
            || classify::is_needed(
                mail.subject,
                &mail.headers.from_email.to_lowercase(),
                mail.headers.from_name,
            );
    }
}

/// Mail in the inbox, however old, through the label index.
fn scan_inbox(
    c: &Connection,
    scan: &mut Scan,
    account: &str,
    own: &HashSet<String>,
    since: i64,
) -> anyhow::Result<()> {
    let mut threads = InboxThreads::new();
    let mut s = c.prepare(&format!(
        "SELECT {COLUMNS} FROM message_labels l CROSS JOIN messages m ON m.account_id=l.account_id AND m.id=l.message_id \
         WHERE l.account_id=?1 AND l.label_id='INBOX' AND m.is_draft=0"
    ))?;
    let mut rows = s.query(params![account])?;
    while let Some(row) = rows.next()? {
        let mail = Mail::read(row)?;
        let group = scan.group(&mail, own);
        if let Some(index) = group {
            scan.count(index, &mail, since);
        }
        match threads.get_mut(mail.thread) {
            Some((owner, messages)) => {
                *messages += 1;
                if *owner != group {
                    *owner = None;
                }
            }
            None => drop(threads.insert(mail.thread.to_string(), (group, 1))),
        }
    }
    for (thread, (owner, messages)) in threads {
        if let Some(index) = owner {
            scan.groups[index].threads.push((thread, messages));
        }
    }
    Ok(())
}

/// The rest of the last 90 days, through the date index. Junk is left out.
/// What was thrown away unread still says how much somebody writes.
fn scan_window(
    c: &Connection,
    scan: &mut Scan,
    account: &str,
    own: &HashSet<String>,
    since: i64,
) -> anyhow::Result<()> {
    let mut s = c.prepare(&format!(
        "SELECT {COLUMNS} FROM messages m \
         WHERE m.account_id=?1 AND m.internal_date>=?2 AND m.list_unsubscribe<>'' AND m.is_draft=0 \
           AND instr(m.label_ids,'\"INBOX\"')=0 AND instr(m.label_ids,'\"SPAM\"')=0 AND instr(m.label_ids,'\"SENT\"')=0"
    ))?;
    let mut rows = s.query(params![account, since])?;
    while let Some(row) = rows.next()? {
        let mail = Mail::read(row)?;
        if let Some(index) = scan.group(&mail, own) {
            scan.count(index, &mail, since);
        }
    }
    Ok(())
}

/// Every address the user has written to.
fn written_to(c: &Connection, account: &str) -> anyhow::Result<HashSet<String>> {
    #[derive(Deserialize)]
    struct To {
        #[serde(default)]
        e: String,
    }
    let mut out = HashSet::new();
    let mut s = c.prepare(
        "SELECT m.to_json, m.cc_json FROM message_labels l CROSS JOIN messages m ON m.account_id=l.account_id AND m.id=l.message_id \
         WHERE l.account_id=?1 AND l.label_id='SENT' AND m.is_draft=0",
    )?;
    let mut rows = s.query(params![account])?;
    while let Some(row) = rows.next()? {
        for column in 0..2 {
            let raw = row.get_ref(column)?.as_str()?;
            for to in serde_json::from_str::<Vec<To>>(raw).unwrap_or_default() {
                out.insert(to.e.trim().to_lowercase());
            }
        }
    }
    Ok(out)
}

fn addresses(c: &Connection, sql: &str, account: &str) -> anyhow::Result<HashSet<String>> {
    Ok(c.prepare(sql)?
        .query_map(params![account], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// The organizations the user is part of, by their addresses.
fn own_domains(c: &Connection, account: &str) -> anyhow::Result<HashSet<String>> {
    let own = addresses(
        c,
        "SELECT email FROM own_addresses WHERE account_id=?",
        account,
    )?;
    Ok(own
        .iter()
        .map(|a| crate::unsubscribe::domain_of(a))
        .collect())
}

/// What to call a sender: the name it uses most, or its domain when the name
/// changes from message to message.
fn display_name(source: &Source, names: &HashMap<String, i64>) -> String {
    if source.is_list {
        return source
            .address
            .split('@')
            .next()
            .unwrap_or_default()
            .to_string();
    }
    let total: i64 = names.values().sum();
    names
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        .filter(|(_, n)| **n * 3 >= total)
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| crate::unsubscribe::domain_of(&source.address))
}

/// How much a sender deserves to be first: many messages, and few of them read.
fn weight(s: &Sender) -> f64 {
    let unread = (s.received - s.read) as f64;
    if s.received == 0 {
        0.0
    } else {
        unread * unread / s.received as f64
    }
}

fn list_account(
    c: &Connection,
    account: &str,
    left: &BTreeMap<String, LeftSender>,
    now: i64,
) -> anyhow::Result<Vec<Sender>> {
    let since = now - WINDOW;
    let own = own_domains(c, account)?;
    let mut scan = Scan::default();
    scan_inbox(c, &mut scan, account, &own, since)?;
    scan_window(c, &mut scan, account, &own, since)?;
    let written = written_to(c, account)?;
    let vips = addresses(
        c,
        "SELECT lower(email) FROM vip_senders WHERE account_id=?",
        account,
    )?;
    let rules = addresses(
        c,
        "SELECT id FROM mail_rules WHERE account_id=? AND enabled=1",
        account,
    )?;

    let mut out: Vec<Sender> = vec![];
    for group in scan.groups {
        let Some(source) = group.source else { continue };
        let known = written.contains(&source.address) && !source.is_list;
        // Somebody the user writes to is a person, whatever tool they use.
        if known && !classify::is_role_address(&source.address) {
            continue;
        }
        let last_at = group.last.as_ref().map(|(at, _)| *at);
        let unsubscribed_at = left.get(&source.key).map(|l| l.at);
        out.push(Sender {
            account_id: account.to_string(),
            name: display_name(&source, &group.names),
            received: group.received,
            read: group.read,
            inbox: group.threads.iter().map(|(_, n)| n).sum(),
            last_at,
            message_id: group.last.map(|(_, id)| id),
            needed: group.needed || known || vips.contains(&source.address),
            unsubscribed_at,
            still_writes: matches!((last_at, unsubscribed_at), (Some(last), Some(at)) if last > at + GRACE),
            archived_by_rule: rules.contains(&rule_id(account, &source.key)),
            key: source.key,
            address: source.address,
            is_list: source.is_list,
        });
    }
    // Senders that stopped writing are the point of all this: they stay.
    let silent: Vec<Sender> = left
        .iter()
        .filter(|(key, _)| !out.iter().any(|s| s.key == **key))
        .map(|(key, l)| Sender {
            account_id: account.to_string(),
            is_list: key.starts_with("list:"),
            key: key.clone(),
            name: l.name.clone(),
            address: l.address.clone(),
            unsubscribed_at: Some(l.at),
            ..Default::default()
        })
        .collect();
    out.extend(silent);
    Ok(out)
}

/// Every bulk sender of these accounts, the most frequent and least read first.
pub async fn list(db: &Db, account_ids: &[String]) -> Result<Vec<Sender>, SiftError> {
    list_at(db, account_ids, now_ms()).await
}

async fn list_at(db: &Db, account_ids: &[String], now: i64) -> Result<Vec<Sender>, SiftError> {
    let accounts = account_ids.to_vec();
    let mut out = db
        .read(move |c| {
            let left = read_left(c)?;
            let nobody = BTreeMap::new();
            let mut out = vec![];
            for account in &accounts {
                let left = left.get(account).unwrap_or(&nobody);
                out.extend(list_account(c, account, left, now)?);
            }
            Ok(out)
        })
        .await
        .map_err(db_error)?;
    out.sort_by(|a, b| {
        weight(b)
            .total_cmp(&weight(a))
            .then_with(|| b.received.cmp(&a.received))
            .then_with(|| b.inbox.cmp(&a.inbox))
            .then_with(|| b.last_at.cmp(&a.last_at))
            .then_with(|| a.key.cmp(&b.key))
    });
    Ok(out)
}

/// A row, as the view refers to it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SenderRef {
    pub account_id: String,
    pub key: String,
}

/// The inbox conversations of one sender, for the gesture that archives them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxMail {
    pub account_id: String,
    pub key: String,
    pub messages: i64,
    pub thread_ids: Vec<String>,
}

/// What is in the inbox from these senders right now, which may be more than
/// when the list was drawn.
pub async fn inbox(db: &Db, senders: &[SenderRef]) -> Result<Vec<InboxMail>, SiftError> {
    let mut wanted: BTreeMap<String, HashSet<String>> = BTreeMap::new();
    for s in senders {
        wanted
            .entry(s.account_id.clone())
            .or_default()
            .insert(s.key.clone());
    }
    db.read(move |c| {
        let mut out = vec![];
        for (account, keys) in &wanted {
            let mut scan = Scan::default();
            scan_inbox(c, &mut scan, account, &own_domains(c, account)?, i64::MAX)?;
            for group in scan.groups {
                let Some(source) = group.source.filter(|s| keys.contains(&s.key)) else {
                    continue;
                };
                if group.threads.is_empty() {
                    continue;
                }
                let mut thread_ids: Vec<String> =
                    group.threads.iter().map(|(id, _)| id.clone()).collect();
                thread_ids.sort();
                out.push(InboxMail {
                    account_id: account.clone(),
                    key: source.key,
                    messages: group.threads.iter().map(|(_, n)| n).sum(),
                    thread_ids,
                });
            }
        }
        Ok(out)
    })
    .await
    .map_err(db_error)
}

/// The sender behind one message, with its name.
async fn sender_of(
    db: &Db,
    account_id: &str,
    message_id: &str,
) -> Result<Option<(Source, String)>, SiftError> {
    let (account, message) = (account_id.to_string(), message_id.to_string());
    db.read(move |c| {
        let own = own_domains(c, &account)?;
        let mut s = c.prepare(&format!(
            "SELECT {COLUMNS} FROM messages m WHERE m.account_id=? AND m.id=?"
        ))?;
        let mut rows = s.query(params![account, message])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let mail = Mail::read(row)?;
        let Some(source) = classify::source(&mail.headers, &own) else {
            return Ok(None);
        };
        let name = mail.headers.from_name.trim();
        let names = HashMap::from_iter((!name.is_empty()).then(|| (name.to_string(), 1)));
        let name = display_name(&source, &names);
        Ok(Some((source, name)))
    })
    .await
    .map_err(db_error)
}

fn unknown_sender() -> SiftError {
    SiftError::NotFound("sender of this message".into())
}

/// Remember that the list behind a message was left, or that it was not.
pub async fn mark(
    db: &Db,
    account_id: &str,
    message_id: &str,
    unsubscribed: bool,
) -> Result<(), SiftError> {
    mark_at(
        db,
        account_id,
        message_id,
        unsubscribed.then(crate::db::now_ms),
    )
    .await
}

async fn mark_at(
    db: &Db,
    account_id: &str,
    message_id: &str,
    at: Option<i64>,
) -> Result<(), SiftError> {
    let (source, name) = sender_of(db, account_id, message_id)
        .await?
        .ok_or_else(unknown_sender)?;
    change_left(db, account_id.to_string(), move |senders| {
        if let Some(at) = at {
            let address = source.address;
            senders.insert(source.key, LeftSender { at, name, address });
        } else {
            senders.remove(&source.key);
        }
    })
    .await
}

/// A list was left with one click, here or in the reader. The request has
/// already been accepted, so failing to write that down is not a failure.
pub async fn note_unsubscribed(db: &Db, account_id: &str, message_id: &str) {
    match mark(db, account_id, message_id, true).await {
        Ok(()) | Err(SiftError::NotFound(_)) => {}
        Err(e) => log::warn!("could not remember an unsubscribe: {e}"),
    }
}

/// What became of one unsubscribe, in the words of the view.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Outcome {
    Done,
    /// The sender only accepts it on its website. The user opens it.
    Website {
        url: String,
        /// The answer to a request that was tried first.
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// The sender only accepts it by email. The user sends it.
    Email {
        mailto: String,
    },
    #[serde(rename_all = "camelCase")]
    Failed {
        detail: String,
        /// Trying again could work.
        retry: bool,
    },
}

fn outcome(result: UnsubscribeResult) -> Outcome {
    if result.done {
        return Outcome::Done;
    }
    let failed = |detail: &str, retry| Outcome::Failed {
        detail: detail.into(),
        retry,
    };
    match (result.reason.as_deref(), result.status) {
        (Some("unresolved"), _) | (Some("post_failed"), None) => {
            return failed("Not reached. Check your connection.", true)
        }
        (Some("blocked_target"), _) => {
            return failed(
                "Its link points into a private network, so Sift did not use it.",
                false,
            )
        }
        _ => {}
    }
    if let Some(url) = result.url {
        let detail = result
            .status
            .filter(|s| *s >= 400)
            .map(|s| format!("It answered with error {s}."));
        return Outcome::Website { url, detail };
    }
    match result.mailto {
        Some(mailto) => Outcome::Email { mailto },
        None => failed("It has no unsubscribe link that works.", false),
    }
}

/// Leave the list behind a message, by the same path as the reader's button.
pub async fn unsubscribe(
    db: &Db,
    account_id: &str,
    message_id: &str,
) -> Result<Outcome, SiftError> {
    crate::commands::search::unsubscribe_for(db, account_id, message_id)
        .await
        .map(outcome)
}

/// The same sender always gets the same rule.
fn rule_id(account_id: &str, key: &str) -> String {
    format!("cleanup-{}", crate::rules::digest(&[account_id, key]))
}

/// Archive what this sender sends from now on, with an ordinary rule. Returns
/// it with the one that was there before: the user may have changed or turned
/// that off, so it is only turned on again.
pub async fn archive_from_now_on(
    db: &Db,
    account_id: &str,
    message_id: &str,
) -> Result<(MailRule, Option<MailRule>), SiftError> {
    let (source, name) = sender_of(db, account_id, message_id)
        .await?
        .ok_or_else(unknown_sender)?;
    let field = if source.is_list {
        "recipient"
    } else {
        "sender"
    };
    let id = rule_id(account_id, &source.key);
    if let Some(before) = db.rule_get(account_id, &id).await.map_err(db_error)? {
        let on = MailRule {
            enabled: true,
            last_error: None,
            ..before.clone()
        };
        let on = db.rule_upsert(on, None).await.map_err(db_error)?;
        return Ok((on, Some(before)));
    }
    let rule = MailRule {
        account_id: account_id.to_string(),
        id,
        name: format!("Archive mail from {name}"),
        enabled: true,
        match_mode: "all".into(),
        conditions: vec![RuleCondition::new(field, "is", &source.address)],
        actions: vec![RuleAction::new("archive", None)],
        sort_order: 0,
        revision: 0,
        last_error: None,
    };
    crate::db::rules::validate(&rule).map_err(|m| SiftError::app("rule_invalid", m, false))?;
    let rule = db.rule_upsert(rule, None).await.map_err(db_error)?;
    Ok((rule, None))
}

#[cfg(test)]
mod tests;
