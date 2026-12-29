//! What rules did, for the last ninety days, and taking it back.
//!
//! An undo goes through the outbox like that of a gesture. It needs what the
//! operation found before it, which is kept for a week: after that, and when
//! something else came in between, Sift says why it can't.

use super::act::{Did, KEPT};
use super::{db_error, DAY};
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use anyhow::Result;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// As many as anybody scrolls through.
const SHOWN: usize = 200;

/// What a rule did to one message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub rule_id: String,
    /// The name of the rule.
    pub rule: String,
    pub account_id: String,
    pub thread_id: String,
    pub from: String,
    pub subject: String,
    pub at: i64,
    pub did: Vec<Did>,
    pub reason: String,
    pub undone: bool,
    /// Why it can't be undone. Empty when there is nothing to undo.
    pub stays: Option<String>,
}

/// What came of an undo.
#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Undone {
    pub undone: usize,
    /// Why the others stay as they are, each reason once.
    pub stays: Vec<String>,
    /// The accounts and conversations that look different now.
    #[serde(skip)]
    pub changed: Vec<(String, String)>,
}

/// A row of the log, with what decides whether it can be undone.
struct Found {
    entry: Entry,
    gesture: String,
    /// Operations that can be taken back, and those the server refused.
    open: i64,
    refused: i64,
    in_trash: bool,
    snoozed: bool,
    reminder: Option<i64>,
    reply: bool,
}

const COLUMNS: &str = "l.id, l.rule_id, r.name, l.account_id, l.thread_id, COALESCE(NULLIF(m.from_name,''), m.from_email, ''),
   m.subject, l.at, l.did, l.reason, l.undone_at IS NOT NULL, l.gesture,
   (SELECT count(*) FROM outbox_ops o WHERE o.undo_group=l.gesture AND o.previous_state_json IS NOT NULL
      AND o.state IN ('pending','inflight','uncertain','done')),
   (SELECT count(*) FROM outbox_ops o WHERE o.undo_group=l.gesture AND o.state='failed'),
   EXISTS (SELECT 1 FROM message_labels x WHERE x.account_id=l.account_id AND x.message_id=l.message_id AND x.label_id='TRASH'),
   EXISTS (SELECT 1 FROM snoozes z WHERE z.account_id=l.account_id AND z.thread_id=l.thread_id AND z.gesture_id=l.gesture),
   (SELECT remind_at FROM reminders e WHERE e.account_id=l.account_id AND e.thread_id=l.thread_id AND e.completed_at IS NULL),
   EXISTS (SELECT 1 FROM rule_replies p WHERE p.account_id=l.account_id AND p.thread_id=l.thread_id AND p.rule_id=l.rule_id)";
const FROM: &str =
    "FROM rule_log l JOIN mail_rules r ON r.account_id=l.account_id AND r.id=l.rule_id
   JOIN messages m ON m.account_id=l.account_id AND m.id=l.message_id";
/// Not only reasons for doing nothing.
const DID_SOMETHING: &str =
    "EXISTS (SELECT 1 FROM json_each(l.did) d WHERE json_extract(d.value,'$.not') IS NULL)";

fn row(r: &Row<'_>) -> rusqlite::Result<Found> {
    let did: String = r.get(8)?;
    let mut row = Found {
        entry: Entry {
            id: r.get(0)?,
            rule_id: r.get(1)?,
            rule: r.get(2)?,
            account_id: r.get(3)?,
            thread_id: r.get(4)?,
            from: r.get(5)?,
            subject: r.get(6)?,
            at: r.get(7)?,
            did: serde_json::from_str(&did).unwrap_or_default(),
            reason: r.get(9)?,
            undone: r.get(10)?,
            stays: None,
        },
        gesture: r.get(11)?,
        open: r.get(12)?,
        refused: r.get(13)?,
        in_trash: r.get(14)?,
        snoozed: r.get(15)?,
        reminder: r.get(16)?,
        reply: r.get(17)?,
    };
    row.entry.stays = row.stays();
    Ok(row)
}

impl Found {
    fn did(&self, kind: &str) -> Option<&Did> {
        let done = |d: &&Did| d.kind == kind && d.not.is_none();
        self.entry.did.iter().find(done)
    }

    /// Why this can't be undone.
    fn stays(&self) -> Option<String> {
        let why = |s: &str| Some(s.to_string());
        if self.entry.undone {
            return why("");
        }
        let labels = ["addLabel", "archive", "markRead", "star", "junk"];
        let labels = labels.iter().any(|kind| self.did(kind).is_some());
        let snooze = self.did("snooze");
        if labels || snooze.is_some() {
            // Back in the inbox, but in the trash as well: nobody wants that.
            if self.in_trash {
                return why("It is in Trash now.");
            }
            if self.open == 0 {
                return why(if self.refused > 0 {
                    "Gmail hadn’t accepted it."
                } else {
                    "It was more than a week ago."
                });
            }
            if !labels && !self.snoozed {
                return why("It is no longer snoozed.");
            }
            return None;
        }
        let reminds = self.did("remind").and_then(|d| d.until);
        if reminds.is_some() && reminds == self.reminder {
            return None;
        }
        if self.did("draftReply").is_some() && self.reply {
            return None;
        }
        why("")
    }
}

fn read(c: &Connection, which: &str, values: Vec<String>) -> Result<Vec<Found>> {
    let mut s = c.prepare(&format!("SELECT {COLUMNS} {FROM} WHERE {which}"))?;
    let rows = s.query_map(params_from_iter(values), row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Everything one rule did, the newest first.
pub async fn of_rule(db: &Db, account: &str, rule: &str) -> Result<Vec<Entry>, SiftError> {
    let values = vec![account.to_string(), rule.to_string()];
    let since = now_ms() - KEPT;
    db.read(move |c| {
        let which =
            format!("l.account_id=? AND l.rule_id=? AND l.at>{since} ORDER BY l.at DESC, l.id DESC LIMIT {SHOWN}");
        let rows = read(c, &which, values)?;
        Ok(rows.into_iter().map(|r| r.entry).collect())
    })
    .await
    .map_err(db_error)
}

/// What rules did to an open conversation: the last thing each of them did, in
/// the order it happened.
pub async fn of_thread(db: &Db, account: &str, thread: &str) -> Result<Vec<Entry>, SiftError> {
    let values = vec![account.to_string(), thread.to_string()];
    let since = now_ms() - KEPT;
    db.read(move |c| {
        let which = format!(
            "l.account_id=? AND l.thread_id=? AND l.at>{since} AND l.undone_at IS NULL AND {DID_SOMETHING}
             ORDER BY l.id DESC"
        );
        let mut seen = std::collections::HashSet::new();
        let rows = read(c, &which, values)?.into_iter().map(|r| r.entry);
        let mut last: Vec<Entry> = rows.filter(|e| seen.insert(e.rule_id.clone())).collect();
        last.reverse();
        Ok(last)
    })
    .await
    .map_err(db_error)
}

/// How many things each rule did in the last week, by its id.
pub async fn this_week(db: &Db, account: &str) -> Result<HashMap<String, i64>, SiftError> {
    let account = account.to_string();
    let since = now_ms() - 7 * DAY;
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT l.rule_id, count(*) FROM rule_log l
             WHERE l.account_id=? AND l.at>? AND l.undone_at IS NULL AND {DID_SOMETHING} GROUP BY l.rule_id"
        ))?;
        let rows = s.query_map(params![account, since], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// Take these back, the newest first.
pub async fn undo(db: &Db, mut ids: Vec<i64>) -> Result<Undone, SiftError> {
    ids.sort_unstable();
    ids.dedup();
    let mut out = Undone::default();
    for id in ids.into_iter().rev() {
        let found = db.read(move |c| Ok(read(c, "l.id=?", vec![id.to_string()])?.pop()));
        let Some(row) = found.await.map_err(db_error)? else {
            continue;
        };
        if let Some(why) = row.entry.stays.clone() {
            if !why.is_empty() && !out.stays.contains(&why) {
                out.stays.push(why);
            }
            continue;
        }
        let (_, failures) = crate::actions::undo_gesture(db, &row.gesture).await?;
        if let Some(failure) = failures.into_iter().next() {
            ::log::warn!("undoing what a rule did: {}", failure.message);
            let why = "Something changed in the meantime.".to_string();
            if !out.stays.contains(&why) {
                out.stays.push(why);
            }
            continue;
        }
        let thread = (row.entry.account_id.clone(), row.entry.thread_id.clone());
        db.write(move |c| forget_rest(c, &row))
            .await
            .map_err(db_error)?;
        out.undone += 1;
        out.changed.push(thread);
    }
    Ok(out)
}

/// What a rule did that isn't an operation, and the note in the log.
fn forget_rest(c: &Connection, row: &Found) -> Result<()> {
    let e = &row.entry;
    if let Some(at) = row.did("remind").and_then(|d| d.until) {
        // Only the one it set: the user may have moved it.
        c.execute(
            "DELETE FROM reminders WHERE account_id=? AND thread_id=? AND remind_at=? AND completed_at IS NULL",
            params![e.account_id, e.thread_id, at],
        )?;
    }
    if row.did("draftReply").is_some() {
        c.execute(
            "DELETE FROM rule_replies WHERE account_id=? AND thread_id=? AND rule_id=?",
            params![e.account_id, e.thread_id, e.rule_id],
        )?;
    }
    c.execute(
        "UPDATE rule_log SET undone_at=? WHERE id=?",
        params![now_ms(), e.id],
    )?;
    Ok(())
}

/// Note that a reply didn't come to be.
pub(super) fn no_reply_conn(
    c: &Connection,
    account: &str,
    thread: &str,
    rule: &str,
    why: &str,
) -> Result<()> {
    let last: Option<(i64, String)> = c
        .query_row(
            "SELECT id, did FROM rule_log WHERE account_id=? AND thread_id=? AND rule_id=? ORDER BY id DESC LIMIT 1",
            [account, thread, rule],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((id, did)) = last else {
        return Ok(());
    };
    let mut did: Vec<Did> = serde_json::from_str(&did).unwrap_or_default();
    for one in did.iter_mut().filter(|d| d.kind == "draftReply") {
        one.not = Some(why.into());
    }
    c.execute(
        "UPDATE rule_log SET did=? WHERE id=?",
        params![serde_json::to_string(&did)?, id],
    )?;
    Ok(())
}

/// Throw away what is too old to show.
pub(super) async fn prune(db: &Db) -> Result<(), SiftError> {
    db.write(|c| {
        c.execute("DELETE FROM rule_log WHERE at<?", [now_ms() - KEPT])?;
        Ok(())
    })
    .await
    .map_err(db_error)
}
