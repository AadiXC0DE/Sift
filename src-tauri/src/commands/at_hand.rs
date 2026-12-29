//! Commands for codes, parcels, trips, bookings and bills. See `at_hand/mod.rs`.

use crate::app_state::AppState;
use crate::at_hand::cards::{self, Card, Coming, FreshCode, OldCode};
use crate::calendar::user_zone;
use crate::dto::MessageRef;
use crate::errors::SiftError;
use tauri::State;

/// Codes that work right now, newest first.
#[tauri::command]
pub async fn at_hand_codes(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
) -> Result<Vec<FreshCode>, SiftError> {
    cards::codes(&state.db, &account_ids).await
}

/// The cards of a conversation, for when they change while it is open.
#[tauri::command]
pub async fn at_hand_of_thread(
    state: State<'_, AppState>,
    account_id: String,
    thread_id: String,
) -> Result<Vec<Card>, SiftError> {
    cards::of_thread(&state.db, &account_id, &thread_id).await
}

/// Trips, bookings, parcels and bills between two moments.
#[tauri::command]
pub async fn at_hand_coming(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
    from: i64,
    to: i64,
    timezone: String,
) -> Result<Vec<Coming>, SiftError> {
    cards::coming(&state.db, &account_ids, from, to, user_zone(&timezone)).await
}

/// Conversations with nothing but a code that no longer works.
#[tauri::command]
pub async fn at_hand_old_codes(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
) -> Result<Vec<OldCode>, SiftError> {
    cards::old_codes(&state.db, &account_ids).await
}

/// “Not right?” on a card, and taking that back.
#[tauri::command]
pub async fn at_hand_hide(
    state: State<'_, AppState>,
    account_id: String,
    message_id: String,
    hidden: bool,
) -> Result<(), SiftError> {
    let message = MessageRef::new(account_id, message_id);
    let hide = state.db.facts_hide(&message, hidden).await;
    hide.map_err(|e| SiftError::app("db", e.to_string(), false))
}
