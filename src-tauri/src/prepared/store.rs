//! The rows behind it: `prepared` and the view `prepared_now` (migration 0021).

use super::{Conversation, Needs, Ready};
use crate::ai::config::AiConfig;
use crate::ai::mail::{self, BY_A_PERSON};
use crate::ai::tasks::ReplyIdea;
use crate::db::Db;
use crate::dto::{Address, GestureTarget, ThreadRow, Waiting};
use crate::errors::SiftError;
use anyhow::Result;
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};

/// An answer that leaves a conversation out twice will not come round to it.
const MAX_TRIES: i64 = 2;
/// The user's own mail without an answer, at most.
const MAX_UNANSWERED: usize = 8;

/// The newest message of conversation `t`.
const NEWEST: &str = "(SELECT n.id FROM messages n WHERE n.account_id=t.account_id AND n.thread_id=t.id AND n.is_draft=0
   ORDER BY n.internal_date DESC, n.id DESC LIMIT 1)";
const IN_INBOX: &str = "t.in_inbox=1 AND t.in_trash=0 AND t.in_spam=0 AND t.snoozed_until IS NULL
   AND NOT EXISTS (SELECT 1 FROM mutes mu WHERE mu.account_id=t.account_id AND mu.thread_id=t.id)";
/// What a row of the list shows, for a query over `threads t`.
pub(crate) const ROW_COLUMNS: &str = "(SELECT p.line FROM prepared_now p WHERE p.account_id=t.account_id AND p.thread_id=t.id) AS prepared_line,
   (SELECT p.waiting FROM prepared_now p WHERE p.account_id=t.account_id AND p.thread_id=t.id) AS prepared_waiting";

/// The rows that may wait for the user, with their conversations. From the few
/// that were prepared (`CROSS JOIN` keeps that order) and not from the inbox.
const WAITING: &str = "(SELECT * FROM prepared_now WHERE needs<>'nothing') p
   CROSS JOIN threads t ON t.account_id=p.account_id AND t.id=p.thread_id";

pub(super) fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

fn holes(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// Put the newest unread conversations with people first in the queue.
pub(super) async fn queue_unread(
    db: &Db,
    accounts: &[String],
    limit: usize,
) -> Result<(), SiftError> {
    let threads = mail::unread_from_people(db, accounts, limit).await?;
    db.write(move |c| {
        let mut add = c.prepare(&format!(
            "INSERT OR REPLACE INTO prepared (account_id,thread_id,message_id,state)
             SELECT t.account_id, t.id, m.id, 'waiting' FROM threads t
             JOIN messages m ON m.account_id=t.account_id AND m.id={NEWEST}
             WHERE t.account_id=? AND t.id=? AND m.is_sent_by_me=0 AND {BY_A_PERSON}"
        ))?;
        for (account, thread) in &threads {
            add.execute(params![account, thread])?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// What to prepare now, newest first: mail from people that arrived after the
/// time that counts for its account and that nothing was said about yet, and
/// what is queued.
pub(super) async fn next(
    db: &Db,
    accounts: Vec<(i64, String)>,
    limit: usize,
) -> Result<Vec<Conversation>, SiftError> {
    if accounts.is_empty() {
        return Ok(vec![]);
    }
    let since = vec!["(?,?)"; accounts.len()].join(",");
    let values = accounts
        .into_iter()
        .flat_map(|(since, id)| [Value::Text(id), Value::Integer(since)]);
    let values: Vec<Value> = values.collect();
    // An account that was added later brings old mail with it.
    let sql = format!(
        "WITH since (account_id, at) AS (VALUES {since})
         SELECT account_id, thread_id, message_id, EXISTS (
             SELECT 1 FROM prepared p WHERE p.account_id=x.account_id AND p.thread_id=x.thread_id
               AND (p.done_at IS NOT NULL OR p.answer_op IS NOT NULL)) AS settled
         FROM (
           SELECT t.account_id, t.id AS thread_id, m.id AS message_id, m.internal_date AS at
           FROM since s CROSS JOIN accounts a ON a.id=s.account_id CROSS JOIN threads t ON t.account_id=s.account_id
           CROSS JOIN messages m ON m.account_id=t.account_id AND m.id={NEWEST}
           WHERE {IN_INBOX} AND t.split='people' AND t.last_message_at>max(s.at, a.created_at)
             AND m.internal_date>max(s.at, a.created_at) AND m.is_sent_by_me=0 AND {BY_A_PERSON}
             AND NOT EXISTS (SELECT 1 FROM prepared p
               WHERE p.account_id=t.account_id AND p.thread_id=t.id AND p.message_id=m.id)
           UNION ALL
           SELECT t.account_id, t.id, m.id, m.internal_date
           FROM since s CROSS JOIN prepared p ON p.account_id=s.account_id
           CROSS JOIN threads t ON t.account_id=p.account_id AND t.id=p.thread_id
           CROSS JOIN messages m ON m.account_id=p.account_id AND m.id=p.message_id
           WHERE p.state='waiting' AND p.tries<{MAX_TRIES}
             AND {IN_INBOX} AND t.split='people' AND m.is_sent_by_me=0 AND {BY_A_PERSON} AND m.id={NEWEST}
         ) x ORDER BY at DESC LIMIT {limit}"
    );
    db.read(move |c| {
        let mut s = c.prepare(&sql)?;
        let rows = s.query_map(params_from_iter(values), |r| {
            Ok(Conversation {
                account_id: r.get(0)?,
                thread_id: r.get(1)?,
                message_id: r.get(2)?,
                settled: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// Keep what came back, and note what was left out of it. The switch is read
/// again in the same write: an answer that arrives after it was turned off, or
/// after an account was excluded, is thrown away. Says which rows changed.
pub(super) async fn keep(
    db: &Db,
    asked: Vec<Conversation>,
    ready: Vec<Ready>,
) -> Result<Vec<Conversation>, SiftError> {
    db.write(move |c| {
        let config = AiConfig::read(c)?;
        if !config.prepares() {
            return Ok(vec![]);
        }
        let mut put = c.prepare(
            "INSERT INTO prepared (account_id,thread_id,message_id,state,line,needs,replies,tries)
             SELECT ?1,?2,?3,?4,?5,?6,?7,?8
             WHERE EXISTS (SELECT 1 FROM messages WHERE account_id=?1 AND id=?3 AND thread_id=?2)
               AND EXISTS (SELECT 1 FROM threads WHERE account_id=?1 AND id=?2)
             ON CONFLICT(account_id,thread_id) DO UPDATE SET
               needs=CASE WHEN excluded.state='ready' THEN excluded.needs
                 WHEN done_at IS NULL AND answer_op IS NULL THEN needs ELSE 'nothing' END,
               done_at=CASE WHEN message_id=excluded.message_id THEN done_at END,
               answer_op=CASE WHEN message_id=excluded.message_id THEN answer_op END,
               tries=CASE WHEN message_id=excluded.message_id THEN tries ELSE 0 END + excluded.tries,
               message_id=excluded.message_id, state=excluded.state, line=excluded.line,
               replies=excluded.replies",
        )?;
        let mut changed = Vec::new();
        for one in asked {
            if config.check_account(&one.account_id).is_err() {
                continue;
            }
            let about = (&one.account_id, &one.thread_id, &one.message_id);
            match ready.iter().find(|r| r.about == one) {
                Some(r) => {
                    let replies = serde_json::to_string(&r.replies)?;
                    let needs = r.needs.as_str();
                    put.execute(params![about.0, about.1, about.2, "ready", r.line, needs, replies, 0])?;
                    changed.push(one);
                }
                None => {
                    // What it needed before this message it still does.
                    put.execute(params![about.0, about.1, about.2, "waiting", "", "nothing", "[]", 1])?;
                }
            }
        }
        Ok(changed)
    })
    .await
    .map_err(db_error)
}

/// Don't ask about this one again.
pub(super) async fn give_up(db: &Db, one: Conversation) -> Result<(), SiftError> {
    for _ in 0..MAX_TRIES {
        keep(db, vec![one.clone()], vec![]).await?;
    }
    Ok(())
}

/// Throw away what is known, for some accounts or for all.
pub async fn forget(db: &Db, accounts: Option<Vec<String>>) -> Result<(), SiftError> {
    db.write(move |c| {
        match accounts {
            None => c.execute("DELETE FROM prepared", [])?,
            Some(ids) => c.execute(
                &format!(
                    "DELETE FROM prepared WHERE account_id IN ({})",
                    holes(ids.len())
                ),
                params_from_iter(ids),
            )?,
        };
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// Take back what was queued and never prepared.
pub async fn forget_queue(db: &Db) -> Result<(), SiftError> {
    db.write(|c| {
        c.execute("DELETE FROM prepared WHERE state='waiting'", [])?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// Take conversations off the list of what waits, or put them back.
pub async fn mark_done(db: &Db, targets: Vec<GestureTarget>, done: bool) -> Result<(), SiftError> {
    let now = crate::db::now_ms();
    db.write(move |c| {
        for GestureTarget {
            account_id,
            thread_id,
        } in &targets
        {
            crate::promises::mark_done(c, account_id, thread_id, done)?;
            if !done {
                c.execute(
                    "UPDATE prepared SET done_at=NULL WHERE account_id=? AND thread_id=?",
                    params![account_id, thread_id],
                )?;
                c.execute(
                    "DELETE FROM prepared WHERE account_id=? AND thread_id=? AND state='seen'",
                    params![account_id, thread_id],
                )?;
                continue;
            }
            // What is known about an older message says nothing about this one.
            c.execute(
                &format!(
                    "DELETE FROM prepared WHERE account_id=?1 AND thread_id=?2 AND message_id<>(
                       SELECT {NEWEST} FROM threads t WHERE t.account_id=?1 AND t.id=?2)"
                ),
                params![account_id, thread_id],
            )?;
            c.execute(
                &format!(
                    "INSERT INTO prepared (account_id,thread_id,message_id,state,done_at)
                     SELECT t.account_id, t.id, {NEWEST}, 'seen', ?3 FROM threads t
                     WHERE t.account_id=?1 AND t.id=?2 AND {NEWEST} IS NOT NULL
                     ON CONFLICT(account_id,thread_id) DO UPDATE SET done_at=excluded.done_at"
                ),
                params![account_id, thread_id, now],
            )?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

pub(super) async fn answered(
    db: &Db,
    account: &str,
    thread: &str,
    op: i64,
) -> Result<(), SiftError> {
    let (account, thread) = (account.to_string(), thread.to_string());
    db.write(move |c| {
        c.execute(
            "UPDATE prepared SET answer_op=? WHERE account_id=? AND thread_id=?",
            params![op, account, thread],
        )?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// Says which conversation it was, if it was one of these.
pub(super) async fn taken_back(db: &Db, op: i64) -> Result<Option<(String, String)>, SiftError> {
    db.write(move |c| {
        let back =
            "UPDATE prepared SET answer_op=NULL WHERE answer_op=? RETURNING account_id, thread_id";
        Ok(c.query_row(back, [op], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    })
    .await
    .map_err(db_error)
}

const OF_THREAD: &str =
    "SELECT replies, waiting FROM prepared_now WHERE account_id=? AND thread_id=?";

fn prepared(r: &rusqlite::Row) -> rusqlite::Result<crate::dto::Prepared> {
    let replies: String = r.get(0)?;
    Ok(crate::dto::Prepared {
        replies: serde_json::from_str::<Vec<ReplyIdea>>(&replies).unwrap_or_default(),
        waiting: r.get(1)?,
    })
}

/// What was prepared for a conversation. When somebody wrote again since, only
/// whether it still waits for the user.
pub async fn of_thread(
    db: &Db,
    account: &str,
    thread: &str,
) -> Result<Option<crate::dto::Prepared>, SiftError> {
    let (account, thread) = (account.to_string(), thread.to_string());
    db.read(move |c| {
        let found = c.query_row(OF_THREAD, params![account, thread], prepared);
        Ok(found.optional()?)
    })
    .await
    .map_err(db_error)
}

/// The replies for each of these conversations, in their order.
pub async fn replies(
    db: &Db,
    threads: Vec<(String, String)>,
) -> Result<Vec<Vec<ReplyIdea>>, SiftError> {
    db.read(move |c| {
        let mut s = c.prepare(OF_THREAD)?;
        let mut out = Vec::with_capacity(threads.len());
        for (account, thread) in &threads {
            let found = s.query_row([account, thread], prepared).optional()?;
            out.push(found.map(|p| p.replies).unwrap_or_default());
        }
        Ok(out)
    })
    .await
    .map_err(db_error)
}

/// How many conversations wait for the user.
pub(crate) fn count_waiting(c: &Connection, accounts: &[String]) -> Result<i64> {
    Ok(c.query_row(
        &format!(
            "SELECT count(*) FROM {WAITING}
             WHERE p.waiting AND p.account_id IN ({}) AND {IN_INBOX}",
            holes(accounts.len())
        ),
        params_from_iter(accounts),
        |r| r.get(0),
    )?)
}

/// How many conversations are still to be read.
pub async fn queued(db: &Db, accounts: &[String]) -> Result<i64, SiftError> {
    let accounts = accounts.to_vec();
    db.read(move |c| {
        Ok(c.query_row(
            &format!(
                "SELECT count(*) FROM prepared WHERE state='waiting' AND tries<{MAX_TRIES} AND account_id IN ({})",
                holes(accounts.len())
            ),
            params_from_iter(accounts),
            |r| r.get(0),
        )?)
    })
    .await
    .map_err(db_error)
}

/// What waits for the user, the longest first, and then their own mail that
/// nobody answered.
pub async fn waiting(db: &Db, accounts: &[String]) -> Result<Vec<ThreadRow>, SiftError> {
    if accounts.is_empty() {
        return Ok(vec![]);
    }
    let mut unanswered = mail::unanswered(db, accounts, MAX_UNANSWERED, true).await?;
    for one in crate::follow_ups::after_a_long_wait(db, accounts).await? {
        if !unanswered.contains(&one) {
            unanswered.push(one);
        }
    }
    let accounts = accounts.to_vec();
    db.read(move |c| {
        let row = crate::db::threads::thread_row_from;
        let columns = "t.*, (SELECT r.remind_at FROM reminders r WHERE r.account_id=t.account_id
               AND r.thread_id=t.id AND r.completed_at IS NULL) AS reminder_at";
        let mut s = c.prepare(&format!(
            "SELECT {columns}, p.line AS prepared_line, p.waiting AS prepared_waiting FROM {WAITING}
             WHERE p.waiting AND p.account_id IN ({}) AND {IN_INBOX}
             ORDER BY t.last_message_at, t.account_id, t.id",
            holes(accounts.len())
        ))?;
        let mut rows = s
            .query_map(params_from_iter(&accounts), row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut s = c.prepare(&format!(
            "SELECT {columns}, {ROW_COLUMNS}, m.to_json AS sent_to FROM threads t
             JOIN messages m ON m.account_id=t.account_id AND m.id={NEWEST}
             WHERE t.account_id=? AND t.id=? AND NOT {}",
            crate::mute::IS_MUTED
        ))?;
        for (account, thread) in unanswered.iter().rev() {
            let found = s.query_row(params![account, thread], |r| {
                let to: Vec<Address> =
                    serde_json::from_str(&r.get::<_, String>("sent_to")?).unwrap_or_default();
                Ok(ThreadRow {
                    // The row is about who hasn't answered, not about its sender.
                    participants: to,
                    waiting: Some(Waiting::Them),
                    ..row(r)?
                })
            });
            rows.extend(found.optional()?);
        }
        Ok(rows)
    })
    .await
    .map_err(db_error)
}

impl Needs {
    fn as_str(self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::Action => "action",
            Self::Nothing => "nothing",
        }
    }
}
