//! Commands for the prepared inbox; the work itself is in `prepared`.

use crate::ai::config::AiConfig;
use crate::ai::tasks::ReplyIdea;
use crate::app_state::AppState;
use crate::commands::ai::{status, AiStatus};
use crate::db::Db;
use crate::dto::{GestureTarget, ThreadRow, Waiting};
use crate::errors::SiftError;
use crate::follow_ups;
use crate::prepared;
use crate::promises;
use crate::rules;
use crate::search::local::rows_of;
use serde::Serialize;
use tauri::State;

/// Conversations need nothing more from the user, or do so again.
#[tauri::command]
pub async fn prepared_done(
    state: State<'_, AppState>,
    targets: Vec<GestureTarget>,
    done: bool,
) -> Result<(), SiftError> {
    prepared::mark_done(&state.db, targets.clone(), done).await?;
    for target in targets {
        state.emit_event(
            "store:threads",
            serde_json::json!({ "account_id": target.account_id, "thread_ids": [target.thread_id] }),
        );
    }
    Ok(())
}

/// One thing the AI has ready, and what it is about.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ready {
    row: ThreadRow,
    kind: Kind,
    /// What can be sent, the most likely first. For something else that has to
    /// be done there is none.
    replies: Vec<ReplyIdea>,
    #[serde(skip_serializing_if = "Option::is_none")]
    promise: Option<Said>,
    /// How many of the replies, from the first on, are there because a rule
    /// says so. Their label is the name of the rule.
    by_rules: usize,
}

/// What the user said they would do.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    text: String,
    /// `YYYY-MM-DD`
    due: Option<String>,
    said_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Answer,
    Do,
    Promise,
    FollowUp,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForYou {
    items: Vec<Ready>,
    /// Conversations that are still being read.
    reading: i64,
}

/// Everything that waits for a word from the user: answers to send, things to
/// do, and what to write to people who haven't answered.
#[tauri::command]
pub async fn for_you(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
) -> Result<ForYou, SiftError> {
    list(&state.db, &account_ids).await
}

pub async fn list(db: &Db, account_ids: &[String]) -> Result<ForYou, SiftError> {
    let config = AiConfig::load(db).await?;
    let follow_ups = follow_ups::texts(db, account_ids).await?;
    let mut items = Vec::new();
    let waiting = prepared::waiting(db, account_ids).await?;
    let threads = waiting.iter().map(|r| (r.account_id.clone(), r.id.clone()));
    let replies = prepared::replies(db, threads.collect()).await?;
    for (row, replies) in waiting.into_iter().zip(replies) {
        let key = (row.account_id.clone(), row.id.clone());
        if row.waiting == Some(Waiting::Them) {
            if let Some(text) = follow_ups.get(&key) {
                let label = "Follow up".to_string();
                let text = text.clone();
                items.push(Ready {
                    row,
                    kind: Kind::FollowUp,
                    replies: vec![ReplyIdea {
                        label,
                        text,
                        facts: vec![],
                    }],
                    promise: None,
                    by_rules: 0,
                });
            }
            continue;
        }
        let kind = if replies.is_empty() {
            Kind::Do
        } else {
            Kind::Answer
        };
        items.push(Ready {
            row,
            kind,
            replies,
            promise: None,
            by_rules: 0,
        });
    }
    add_rules(db, account_ids, &mut items).await?;
    add_promises(db, account_ids, &mut items).await?;
    crate::faces::mark(db, items.iter_mut().map(|i| &mut i.row)).await;
    let reading = if config.prepares() {
        prepared::queued(db, account_ids).await?
    } else {
        0
    };
    Ok(ForYou { items, reading })
}

/// What rules had written. It comes before what the AI thought of itself.
async fn add_rules(
    db: &Db,
    account_ids: &[String],
    items: &mut Vec<Ready>,
) -> Result<(), SiftError> {
    let waiting = rules::replies::waiting(db, account_ids).await?;
    if waiting.is_empty() {
        return Ok(());
    }
    for (row, own) in waiting {
        let by_rules = own.len();
        let mut replies: Vec<ReplyIdea> = own.into_iter().map(|r| r.idea()).collect();
        let same = |i: &&mut Ready| i.row.account_id == row.account_id && i.row.id == row.id;
        match items.iter_mut().find(same) {
            Some(item) => {
                replies.append(&mut item.replies);
                item.kind = Kind::Answer;
                (item.replies, item.by_rules) = (replies, by_rules);
            }
            None => items.push(Ready {
                row,
                kind: Kind::Answer,
                replies,
                promise: None,
                by_rules,
            }),
        }
    }
    // Who waits longest comes first.
    items.sort_by_key(|i| i.row.last_message_at);
    Ok(())
}

/// What the user said they would do. Somebody who waits for an answer in the
/// same conversation comes first, and a reminder of it would only be in the
/// way of a nudge to the others.
async fn add_promises(
    db: &Db,
    account_ids: &[String],
    items: &mut Vec<Ready>,
) -> Result<(), SiftError> {
    let mut open = promises::open(db, account_ids).await?;
    let is = |item: &Ready, p: &promises::Open| {
        item.row.account_id == p.account_id && item.row.id == p.thread_id
    };
    open.retain(|p| !items.iter().any(|i| is(i, p) && i.kind != Kind::FollowUp));
    items.retain(|i| !open.iter().any(|p| is(i, p)));
    let threads = open
        .iter()
        .map(|p| (p.account_id.clone(), p.thread_id.clone()))
        .collect();
    let mut rows = rows_of(db, threads)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    for p in open {
        let Some(at) = rows
            .iter()
            .position(|r| r.account_id == p.account_id && r.id == p.thread_id)
        else {
            continue;
        };
        items.push(Ready {
            row: rows.swap_remove(at),
            kind: Kind::Promise,
            replies: vec![],
            promise: Some(Said {
                text: p.text,
                due: p.due,
                said_at: p.said_at,
            }),
            by_rules: 0,
        });
    }
    Ok(())
}

/// Try again now instead of when the pause is over.
#[tauri::command]
pub async fn prepared_retry(state: State<'_, AppState>) -> Result<AiStatus, SiftError> {
    prepared::resume(&state.db).await?;
    state.prepared.start_now();
    follow_ups::resume(&state.db).await?;
    state.follow_ups.start_now();
    promises::resume(&state.db).await?;
    state.promises.start_now();
    status(&state, AiConfig::load(&state.db).await?).await
}
