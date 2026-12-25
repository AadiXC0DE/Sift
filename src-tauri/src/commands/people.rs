//! Commands for the card about a person. See `people/mod.rs`.

use crate::app_state::AppState;
use crate::calendar::user_zone;
use crate::errors::SiftError;
use crate::people::{self, notes, Person};
use tauri::State;

#[tauri::command]
pub async fn person_get(
    state: State<'_, AppState>,
    email: String,
    timezone: String,
) -> Result<Person, SiftError> {
    people::person(&state.db, &email, user_zone(&timezone)).await
}

/// Save the note about a person, who is known by all of these addresses.
#[tauri::command]
pub async fn person_note_set(
    state: State<'_, AppState>,
    addresses: Vec<String>,
    note: String,
) -> Result<(), SiftError> {
    notes::write(&state.db, &addresses, &note).await
}
