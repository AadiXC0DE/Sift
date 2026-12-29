//! The rows behind it: `promises`, one for each conversation, about the user's
//! newest message there.

use super::Promise;
use crate::ai::background::Conversation;
use crate::ai::config::AiConfig;
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use rusqlite::{params, params_from_iter, Connection};

const DAY: i64 = 86_400_000;
/// What was said longer ago than this is not looked at.
const LOOK_BACK: i64 = 10 * DAY;
/// And this long it is kept in sight.
const KEEP: i64 = 45 * DAY;
const MAX_TRIES: i64 = 2;

/// The user's own newest message in conversation `t`.
const MINE: &str =
    "(SELECT n.id FROM messages n WHERE n.account_id=t.account_id AND n.thread_id=t.id
   AND n.is_draft=0 AND n.is_sent_by_me=1 ORDER BY n.internal_date DESC, n.id DESC LIMIT 1)";

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

fn holes(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// Messages of the user that nobody looked at yet, newest first.
pub(super) async fn next(
    db: &Db,
    accounts: &[String],
    limit: usize,
) -> Result<Vec<Conversation>, SiftError> {
    let accounts = accounts.to_vec();
    let since = now_ms() - LOOK_BACK;
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT t.account_id, t.id, m.id FROM threads t
             JOIN messages m ON m.account_id=t.account_id AND m.id={MINE}
             WHERE t.account_id IN ({}) AND t.last_message_at>{since} AND m.internal_date>{since}
               AND t.in_trash=0 AND t.in_spam=0
               AND NOT EXISTS (SELECT 1 FROM promises p WHERE p.account_id=t.account_id AND p.thread_id=t.id
                 AND p.message_id=m.id AND (p.tries=0 OR p.tries>={MAX_TRIES}))
             ORDER BY m.internal_date DESC LIMIT {limit}",
            holes(accounts.len())
        ))?;
        let rows = s.query_map(params_from_iter(accounts), |r| {
            Ok(Conversation {
                account_id: r.get(0)?,
                thread_id: r.get(1)?,
                message_id: r.get(2)?,
                settled: false,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// Keep what came back, and note what was left out of it. An answer that
/// arrives after it was turned off is thrown away.
pub(super) async fn keep(
    db: &Db,
    asked: Vec<Conversation>,
    found: Vec<(Conversation, Option<Promise>)>,
) -> Result<Vec<Conversation>, SiftError> {
    db.write(move |c| {
        let config = AiConfig::read(c)?;
        if !config.keeps_promises() {
            return Ok(vec![]);
        }
        let mut put = c.prepare(
            "INSERT INTO promises (account_id,thread_id,message_id,text,due,tries)
             SELECT ?1,?2,?3,?4,?5,?6
             WHERE EXISTS (SELECT 1 FROM messages WHERE account_id=?1 AND id=?3 AND thread_id=?2)
               AND EXISTS (SELECT 1 FROM threads WHERE account_id=?1 AND id=?2)
             ON CONFLICT(account_id,thread_id) DO UPDATE SET
               tries=CASE WHEN excluded.tries=0 THEN 0
                 WHEN message_id=excluded.message_id THEN tries+1 ELSE 1 END,
               done_at=CASE WHEN message_id=excluded.message_id THEN done_at END,
               message_id=excluded.message_id, text=excluded.text, due=excluded.due",
        )?;
        let mut changed = Vec::new();
        for one in asked {
            if config.check_account(&one.account_id).is_err() {
                continue;
            }
            let answer = found.iter().find(|(about, _)| *about == one);
            let promise = answer.and_then(|(_, p)| p.as_ref());
            put.execute(params![
                one.account_id,
                one.thread_id,
                one.message_id,
                promise.map_or("", |p| p.text.as_str()),
                promise.and_then(|p| p.due.as_deref()),
                i64::from(answer.is_none()),
            ])?;
            if answer.is_some() {
                changed.push(one);
            }
        }
        Ok(changed)
    })
    .await
    .map_err(db_error)
}

pub(super) async fn give_up(db: &Db, asked: Vec<Conversation>) -> Result<(), SiftError> {
    for _ in 0..MAX_TRIES {
        keep(db, asked.clone(), vec![]).await?;
    }
    Ok(())
}

/// Something the user still has to do, as far as Sift can tell.
#[derive(Debug, Clone, PartialEq)]
pub struct Open {
    pub account_id: String,
    pub thread_id: String,
    pub text: String,
    /// `YYYY-MM-DD`
    pub due: Option<String>,
    pub said_at: i64,
}

/// What is open, the most pressing first.
pub async fn open(db: &Db, accounts: &[String]) -> Result<Vec<Open>, SiftError> {
    let accounts = accounts.to_vec();
    let since = now_ms() - KEEP;
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT p.account_id, p.thread_id, p.text, p.due, m.internal_date FROM promises p
             JOIN threads t ON t.account_id=p.account_id AND t.id=p.thread_id
             JOIN messages m ON m.account_id=p.account_id AND m.id=p.message_id
             WHERE p.account_id IN ({}) AND p.text<>'' AND p.done_at IS NULL AND p.message_id={MINE}
               AND m.internal_date>{since} AND t.in_trash=0 AND t.in_spam=0
             ORDER BY p.due IS NULL, p.due, m.internal_date",
            holes(accounts.len())
        ))?;
        let rows = s.query_map(params_from_iter(accounts), |r| {
            Ok(Open {
                account_id: r.get(0)?,
                thread_id: r.get(1)?,
                text: r.get(2)?,
                due: r.get(3)?,
                said_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// The user did it, or did not after all.
pub(crate) fn mark_done(
    c: &Connection,
    account_id: &str,
    thread_id: &str,
    done: bool,
) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE promises SET done_at=? WHERE account_id=? AND thread_id=?",
        params![done.then(now_ms), account_id, thread_id],
    )?;
    Ok(())
}

/// Throw away what is known, for some accounts or for all.
pub async fn forget(db: &Db, accounts: Option<Vec<String>>) -> Result<(), SiftError> {
    db.write(move |c| {
        match accounts {
            None => {
                c.execute("DELETE FROM promises", [])?;
            }
            Some(ids) => {
                for id in ids {
                    c.execute("DELETE FROM promises WHERE account_id=?", [id])?;
                }
            }
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}
