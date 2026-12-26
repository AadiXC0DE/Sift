//! Commands for inbox tabs described in words; the work itself is in `sorting`.

use crate::app_state::AppState;
use crate::commands::ai::AiState;
use crate::dto::GestureTarget;
use crate::errors::SiftError;
use crate::sorting::{self, Before, Looked, Status};
use crate::tabs::Tab;
use serde_json::json;
use tauri::State;

#[tauri::command]
pub async fn sorting_status(state: State<'_, AppState>) -> Result<Status, SiftError> {
    sorting::status(&state.db).await
}

/// Let the AI that is connected now sort new mail.
#[tauri::command]
pub async fn sorting_agree(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
) -> Result<Status, SiftError> {
    let _one_at_a_time = ai.settings.lock().await;
    sorting::agree(&state.db).await?;
    state.sorting.start_now();
    sorting::status(&state.db).await
}

/// Try again now instead of when the pause is over.
#[tauri::command]
pub async fn sorting_retry(state: State<'_, AppState>) -> Result<Status, SiftError> {
    sorting::resume(&state.db).await?;
    state.sorting.start_now();
    sorting::status(&state.db).await
}

/// What a tab would have in it. `id` is for `ai_cancel`.
#[tauri::command]
pub async fn sorting_try(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    id: String,
    tab: Tab,
    said: Vec<Looked>,
) -> Result<Vec<Looked>, SiftError> {
    let work = sorting::try_on_recent(&state, ai.session(), tab, said);
    ai.cancellable(&id, work).await
}

#[tauri::command]
pub async fn sorting_save(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    tab: Tab,
    looked: Vec<Looked>,
) -> Result<Vec<Tab>, SiftError> {
    let _one_at_a_time = ai.settings.lock().await;
    let tabs = sorting::save(&state.db, tab, looked).await?;
    state.sorting.start_now();
    state.emit_event(
        "store:threads",
        json!({ "account_id": "", "thread_ids": [] }),
    );
    Ok(tabs)
}

fn show(state: &AppState, target: &GestureTarget) {
    state.emit_event(
        "store:threads",
        json!({ "account_id": target.account_id, "thread_ids": [target.thread_id] }),
    );
}

/// The user puts a conversation in a tab, or with none takes it out of the one
/// it is in.
#[tauri::command]
pub async fn sorting_move(
    state: State<'_, AppState>,
    target: GestureTarget,
    tab: Option<String>,
) -> Result<Before, SiftError> {
    let before = sorting::place(&state.db, target.clone(), tab).await?;
    show(&state, &target);
    before.ok_or_else(|| SiftError::app("tab_gone", "This tab isn’t there any more.", false))
}

#[tauri::command]
pub async fn sorting_undo(
    state: State<'_, AppState>,
    target: GestureTarget,
    before: Before,
) -> Result<(), SiftError> {
    sorting::undo(&state.db, target.clone(), before).await?;
    show(&state, &target);
    Ok(())
}
