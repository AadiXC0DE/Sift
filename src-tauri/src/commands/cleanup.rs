//! Commands behind "Clean up". Archiving is not here: the view takes the
//! conversations from `cleanup_inbox` and runs the same gesture as every other
//! list, so it is queued and undone in the same way.

use crate::app_state::AppState;
use crate::cleanup::{self, InboxMail, Outcome, Sender, SenderRef};
use crate::dto::MailRule;
use crate::errors::SiftError;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn cleanup_list(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
) -> Result<Vec<Sender>, SiftError> {
    cleanup::list(&state.db, &account_ids).await
}

#[tauri::command]
pub async fn cleanup_inbox(
    state: State<'_, AppState>,
    senders: Vec<SenderRef>,
) -> Result<Vec<InboxMail>, SiftError> {
    cleanup::inbox(&state.db, &senders).await
}

/// Leave one list. Runs only when the user pressed Unsubscribe for it.
#[tauri::command]
pub async fn cleanup_unsubscribe(
    state: State<'_, AppState>,
    account_id: String,
    message_id: String,
) -> Result<Outcome, SiftError> {
    cleanup::unsubscribe(&state.db, &account_id, &message_id).await
}

/// The user finished it on a website or by email, or takes that back.
#[tauri::command]
pub async fn cleanup_mark(
    state: State<'_, AppState>,
    account_id: String,
    message_id: String,
    unsubscribed: bool,
) -> Result<(), SiftError> {
    cleanup::mark(&state.db, &account_id, &message_id, unsubscribed).await
}

#[derive(serde::Serialize)]
pub struct ArchiveRule {
    rule: MailRule,
    /// As it was, when there was one: what undo brings back.
    before: Option<MailRule>,
}

#[tauri::command]
pub async fn cleanup_archive_from_now_on(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    message_id: String,
) -> Result<ArchiveRule, SiftError> {
    let (rule, before) = cleanup::archive_from_now_on(&state.db, &account_id, &message_id).await?;
    let _ = app.emit(
        "rules:state",
        serde_json::json!({ "account_id": account_id }),
    );
    Ok(ArchiveRule { rule, before })
}
