//! Commands for the addresses of an account. See `addresses/mod.rs`.

use crate::addresses::{self, Change, Suggestion};
use crate::app_state::AppState;
use crate::dto::Account;
use crate::errors::SiftError;
use tauri::State;

async fn account(state: &AppState, id: &str) -> Result<Account, SiftError> {
    let account = state.db.accounts_get(id).await;
    account
        .map_err(|e| SiftError::app("db", e.to_string(), false))?
        .ok_or_else(|| SiftError::NotFound("account".into()))
}

/// Name, signature and use of one address, or a new one.
#[tauri::command]
pub async fn addresses_save(
    state: State<'_, AppState>,
    account_id: String,
    change: Change,
) -> Result<Account, SiftError> {
    addresses::save(&state.db, &account_id, change).await?;
    account(&state, &account_id).await
}

#[tauri::command]
pub async fn addresses_remove(
    state: State<'_, AppState>,
    account_id: String,
    email: String,
) -> Result<Account, SiftError> {
    addresses::remove(&state.db, &account_id, &email).await?;
    account(&state, &account_id).await
}

/// How many messages still wait to leave from it.
#[tauri::command]
pub async fn addresses_scheduled(
    state: State<'_, AppState>,
    account_id: String,
    email: String,
) -> Result<i64, SiftError> {
    addresses::scheduled(&state.db, &account_id, &email).await
}

#[tauri::command]
pub async fn addresses_suggest(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Vec<Suggestion>, SiftError> {
    addresses::suggestions(&state.db, &account_id).await
}

/// Read Gmail's list again. An account with an app password has none.
#[tauri::command]
pub async fn addresses_refresh(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Account, SiftError> {
    if account(&state, &account_id).await?.auth_kind == "oauth" && !crate::demo::is_demo() {
        let provider = state.provider_for(&account_id).await?;
        addresses::gmail::refresh(&state.db, &*provider, &account_id).await?;
    }
    account(&state, &account_id).await
}

/// It was put right in Gmail.
#[tauri::command]
pub async fn addresses_try_again(
    state: State<'_, AppState>,
    account_id: String,
    email: String,
) -> Result<Account, SiftError> {
    addresses::try_again(&state.db, &account_id, &email).await?;
    account(&state, &account_id).await
}

/// The user has read that Gmail changed it.
#[tauri::command]
pub async fn addresses_told(
    state: State<'_, AppState>,
    account_id: String,
    email: String,
) -> Result<(), SiftError> {
    addresses::told(&state.db, &account_id, &email).await
}
