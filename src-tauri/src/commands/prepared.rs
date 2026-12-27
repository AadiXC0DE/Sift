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
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Answer,
    Do,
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

async fn list(db: &Db, account_ids: &[String]) -> Result<ForYou, SiftError> {
    let config = AiConfig::load(db).await?;
    let follow_ups = follow_ups::texts(db, account_ids).await?;
    let mut items = Vec::new();
    for row in prepared::waiting(db, account_ids).await? {
        let key = (row.account_id.clone(), row.id.clone());
        if row.waiting == Some(Waiting::Them) {
            if let Some(text) = follow_ups.get(&key) {
                let label = "Follow up".to_string();
                let text = text.clone();
                items.push(Ready {
                    row,
                    kind: Kind::FollowUp,
                    replies: vec![ReplyIdea { label, text }],
                });
            }
            continue;
        }
        let ready = prepared::of_thread(db, &key.0, &key.1).await?;
        let replies = ready.map(|r| r.replies).unwrap_or_default();
        let kind = if replies.is_empty() {
            Kind::Do
        } else {
            Kind::Answer
        };
        items.push(Ready { row, kind, replies });
    }
    let reading = if config.prepares() {
        prepared::queued(db, account_ids).await?
    } else {
        0
    };
    Ok(ForYou { items, reading })
}

/// Try again now instead of when the pause is over.
#[tauri::command]
pub async fn prepared_retry(state: State<'_, AppState>) -> Result<AiStatus, SiftError> {
    prepared::resume(&state.db).await?;
    state.prepared.start_now();
    follow_ups::resume(&state.db).await?;
    state.follow_ups.start_now();
    status(&state, AiConfig::load(&state.db).await?).await
}
