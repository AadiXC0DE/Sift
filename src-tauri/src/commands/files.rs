//! The command behind the Files view. See `files/mod.rs`.

use crate::app_state::AppState;
use crate::errors::SiftError;
use crate::files::{self, Kind, Page, Place, Wanted};
use tauri::State;

/// A page of the files in these accounts, newest first.
#[tauri::command]
pub async fn files_list(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
    kind: Option<Kind>,
    text: String,
    after: Option<Place>,
) -> Result<Page, SiftError> {
    let wanted = Wanted {
        account_ids,
        kind,
        text,
        after,
    };
    files::page(&state.db, wanted).await
}
