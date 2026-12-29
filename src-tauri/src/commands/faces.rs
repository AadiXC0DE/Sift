//! Command for logos in lists. See `faces/mod.rs`.

use crate::app_state::AppState;
use crate::errors::SiftError;
use crate::faces::{self, Face};
use tauri::State;

/// Every logo there is. New ones come with the event `faces:changed`.
#[tauri::command]
pub async fn faces_known(state: State<'_, AppState>) -> Result<Vec<Face>, SiftError> {
    faces::known(&state.db)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))
}
