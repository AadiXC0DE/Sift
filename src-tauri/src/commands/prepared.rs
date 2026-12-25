//! Commands for the prepared inbox; the work itself is in `prepared`.

use crate::ai::config::AiConfig;
use crate::app_state::AppState;
use crate::commands::ai::{status, AiStatus};
use crate::dto::GestureTarget;
use crate::errors::SiftError;
use crate::prepared;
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

/// Try again now instead of when the pause is over.
#[tauri::command]
pub async fn prepared_retry(state: State<'_, AppState>) -> Result<AiStatus, SiftError> {
    prepared::resume(&state.db).await?;
    state.prepared.start_now();
    status(&state, AiConfig::load(&state.db).await?).await
}
