//! The user's own mail that nobody answered: something to send, written before
//! they think of it.
//!
//! Like `prepared` it asks a model by itself, so the same holds: off until the
//! user says yes, within the same daily limit, never for an account they
//! excluded, and it only stores text. Sending it is up to them.

use crate::ai::background::{batch_size, Allowance, Conversation, Step};
use crate::ai::config::AiConfig;
use crate::ai::mail;
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks;
use crate::app_state::AppState;
use crate::db::Db;
use crate::errors::SiftError;
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

const BATCH: usize = 5;
/// Of the ones without an answer, the newest that are looked at.
const LOOKED_AT: usize = 20;
/// An answer that leaves one out twice will not come round to it.
const MAX_TRIES: i64 = 2;
const ALLOWANCE: Allowance = Allowance {
    count: crate::prepared::COUNT,
    pause: "ai_follow_up_pause",
};
const CHANGED: &str = "prepared:changed";

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

/// The newest message of conversation `t`.
const NEWEST: &str =
    "(SELECT n.id FROM messages n WHERE n.account_id=t.account_id AND n.thread_id=t.id
   AND n.is_draft=0 ORDER BY n.internal_date DESC, n.id DESC LIMIT 1)";

const NOT_TOO_EARLY: &str = "(f.not_before IS NULL OR f.not_before<=date('now','localtime'))";

/// Conversations nothing was written for yet, or only for an older message.
async fn next(db: &Db, accounts: &[String]) -> Result<Vec<Conversation>, SiftError> {
    let threads = mail::unanswered(db, accounts, LOOKED_AT, true).await?;
    db.read(move |c| {
        let mut newest = c.prepare(&format!(
            "SELECT m.id, NOT EXISTS (SELECT 1 FROM follow_ups f WHERE f.account_id=t.account_id
                 AND f.thread_id=t.id AND f.message_id=m.id AND (f.tries=0 OR f.tries>={MAX_TRIES}))
             FROM threads t JOIN messages m ON m.account_id=t.account_id AND m.id={NEWEST}
             WHERE t.account_id=? AND t.id=?"
        ))?;
        let mut out = Vec::new();
        for (account_id, thread_id) in threads {
            let row = newest.query_row(params![account_id, thread_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?))
            });
            if let Some((message_id, true)) = row.optional()? {
                out.push(Conversation {
                    account_id,
                    thread_id,
                    message_id,
                    settled: false,
                });
            }
        }
        Ok(out)
    })
    .await
    .map_err(db_error)
}

/// Keep what came back, and note what was left out of it. An answer that
/// arrives after it was turned off is thrown away.
async fn keep(
    db: &Db,
    asked: Vec<Conversation>,
    written: Vec<(Conversation, tasks::FollowUp)>,
) -> Result<Vec<Conversation>, SiftError> {
    db.write(move |c| {
        let config = AiConfig::read(c)?;
        if !config.follows_up() {
            return Ok(vec![]);
        }
        let mut put = c.prepare(
            "INSERT INTO follow_ups (account_id,thread_id,message_id,text,tries,not_before)
             SELECT ?1,?2,?3,?4,?5,?6
             WHERE EXISTS (SELECT 1 FROM messages WHERE account_id=?1 AND id=?3 AND thread_id=?2)
               AND EXISTS (SELECT 1 FROM threads WHERE account_id=?1 AND id=?2)
             ON CONFLICT(account_id,thread_id) DO UPDATE SET
               tries=CASE WHEN excluded.tries=0 THEN 0
                 WHEN message_id=excluded.message_id THEN tries+1 ELSE 1 END,
               message_id=excluded.message_id, text=excluded.text, not_before=excluded.not_before",
        )?;
        let mut changed = Vec::new();
        for one in asked {
            if config.check_account(&one.account_id).is_err() {
                continue;
            }
            let found = written.iter().find(|(about, _)| *about == one);
            let found = found.map(|(_, found)| found);
            put.execute(params![
                one.account_id,
                one.thread_id,
                one.message_id,
                found.map_or("", |f| f.text.as_str()),
                i64::from(found.is_none()),
                found.and_then(|f| f.not_before.as_deref())
            ])?;
            if found.is_some() {
                changed.push(one);
            }
        }
        Ok(changed)
    })
    .await
    .map_err(db_error)
}

/// What to send, by account and conversation, where the user still wrote last.
pub async fn texts(
    db: &Db,
    accounts: &[String],
) -> Result<HashMap<(String, String), String>, SiftError> {
    let accounts = accounts.to_vec();
    db.read(move |c| {
        let holes = vec!["?"; accounts.len()].join(",");
        let mut s = c.prepare(&format!(
            "SELECT f.account_id, f.thread_id, f.text FROM follow_ups f
             JOIN threads t ON t.account_id=f.account_id AND t.id=f.thread_id
             WHERE f.account_id IN ({holes}) AND f.text<>'' AND f.message_id={NEWEST} AND {NOT_TOO_EARLY}"
        ))?;
        let rows = s.query_map(rusqlite::params_from_iter(accounts), |r| {
            Ok(((r.get(0)?, r.get(1)?), r.get(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// Conversations whose time has come after a longer wait than the usual three
/// weeks: “not before spring”.
pub async fn after_a_long_wait(
    db: &Db,
    accounts: &[String],
) -> Result<Vec<(String, String)>, SiftError> {
    let accounts = accounts.to_vec();
    db.read(move |c| {
        let holes = vec!["?"; accounts.len()].join(",");
        let mut s = c.prepare(&format!(
            "SELECT f.account_id, f.thread_id FROM follow_ups f
             CROSS JOIN threads t ON t.account_id=f.account_id AND t.id=f.thread_id
             WHERE f.account_id IN ({holes}) AND f.text<>'' AND f.message_id={NEWEST}
               AND t.in_trash=0 AND t.in_spam=0
               AND f.not_before BETWEEN date('now','localtime','-14 days') AND date('now','localtime')
               AND NOT EXISTS (SELECT 1 FROM prepared p WHERE p.account_id=f.account_id
                 AND p.thread_id=f.thread_id AND p.message_id=f.message_id AND p.done_at IS NOT NULL)"
        ))?;
        let rows = s.query_map(rusqlite::params_from_iter(accounts), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// Throw away what was written, for some accounts or for all.
pub async fn forget(db: &Db, accounts: Option<Vec<String>>) -> Result<(), SiftError> {
    db.write(move |c| {
        match accounts {
            None => {
                c.execute("DELETE FROM follow_ups", [])?;
            }
            Some(ids) => {
                for id in ids {
                    c.execute("DELETE FROM follow_ups WHERE account_id=?", [id])?;
                }
            }
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

pub async fn resume(db: &Db) -> Result<(), SiftError> {
    ALLOWANCE.resume(db).await
}

pub async fn step(state: &AppState, session: &Session) -> Result<Step, SiftError> {
    let db = &state.db;
    let config = AiConfig::load(db).await?;
    if !config.follows_up() {
        return Ok(Step::Idle);
    }
    let Some(failures) = ALLOWANCE.failures(db).await? else {
        return Ok(Step::Idle);
    };
    let accounts = config.allowed(db).await?;
    let mut waiting = next(db, &accounts).await?;
    let size = batch_size(BATCH, failures);
    let more = waiting.len() > size;
    waiting.truncate(size);
    if waiting.is_empty() {
        return Ok(Step::Idle);
    }
    let granted = ALLOWANCE
        .take(db, config.prepare_limit, waiting.len())
        .await?;
    waiting.truncate(granted);
    if waiting.is_empty() {
        return Ok(Step::Idle);
    }
    match tasks::follow_up(state, &config, session, &waiting).await {
        Ok(written) => {
            if failures > 0 {
                resume(db).await?;
            }
            let changed = keep(db, waiting, written).await?;
            Ok(Step::Prepared { changed, more })
        }
        Err(failed) => {
            log::warn!("writing follow-ups failed: {}", failed.error.code());
            let to_blame = ALLOWANCE
                .failed(db, &failed, waiting.len(), failures)
                .await?;
            if size == 1 && to_blame {
                for _ in 0..MAX_TRIES {
                    keep(db, waiting.clone(), vec![]).await?;
                }
            }
            Ok(Step::Failed)
        }
    }
}

/// Runs as long as the app does.
pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let ai = app.state::<crate::commands::ai::AiState>();
    let next = || -> futures::future::BoxFuture<_> { Box::pin(step(&state, ai.session())) };
    state.follow_ups.run(&app, CHANGED, next).await;
}
