//! Commands for calendars and invitations. See `calendar/mod.rs`.

use crate::app_state::AppState;
use crate::calendar::event::Answer;
use crate::calendar::invite::{self, Invitation};
use crate::calendar::store::{self, CalendarRow, Hours};
use crate::calendar::{feed, slots, user_zone, AgendaEvent};
use crate::dto::{MessageRef, SendHandle};
use crate::errors::SiftError;
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct CalendarStatus {
    calendars: Vec<CalendarRow>,
    hours: Hours,
}

async fn status(state: &AppState) -> Result<CalendarStatus, SiftError> {
    Ok(CalendarStatus {
        calendars: store::calendars(&state.db).await?,
        hours: store::hours(&state.db).await?,
    })
}

#[tauri::command]
pub async fn calendar_status(state: State<'_, AppState>) -> Result<CalendarStatus, SiftError> {
    status(&state).await
}

/// Add a calendar by its private address, which goes to the keychain and is
/// never handed back.
#[tauri::command]
pub async fn calendar_add(
    state: State<'_, AppState>,
    address: String,
    name: String,
    color: String,
) -> Result<CalendarStatus, SiftError> {
    feed::add(&state.db, &address, &name, &color).await?;
    status(&state).await
}

#[tauri::command]
pub async fn calendar_update(
    state: State<'_, AppState>,
    id: String,
    name: Option<String>,
    color: Option<String>,
) -> Result<CalendarStatus, SiftError> {
    store::update(&state.db, &id, name, color).await?;
    status(&state).await
}

#[tauri::command]
pub async fn calendar_remove(
    state: State<'_, AppState>,
    id: String,
) -> Result<CalendarStatus, SiftError> {
    feed::remove(&state.db, &id).await?;
    status(&state).await
}

#[tauri::command]
pub async fn calendar_refresh(state: State<'_, AppState>) -> Result<CalendarStatus, SiftError> {
    feed::refresh(&state.db).await?;
    status(&state).await
}

#[tauri::command]
pub async fn calendar_hours_set(
    state: State<'_, AppState>,
    hours: Hours,
) -> Result<CalendarStatus, SiftError> {
    store::set_hours(&state.db, hours).await?;
    status(&state).await
}

#[tauri::command]
pub async fn calendar_agenda(
    state: State<'_, AppState>,
    from: i64,
    to: i64,
    timezone: String,
) -> Result<Vec<AgendaEvent>, SiftError> {
    const LONGEST: i64 = 62 * 86_400_000;
    let to = to.clamp(from, from.saturating_add(LONGEST));
    feed::agenda(&state.db, from, to, user_zone(&timezone)).await
}

/// Free time within the hours the user works.
#[tauri::command]
pub async fn calendar_free_time(
    state: State<'_, AppState>,
    length: Option<u32>,
    timezone: String,
) -> Result<Vec<slots::FreeDay>, SiftError> {
    let free = feed::free_time(&state.db, length, user_zone(&timezone)).await?;
    free.ok_or_else(|| SiftError::app("calendar", "Add a calendar in Settings first.", false))
}

/// The invitation in a message, or nothing.
#[tauri::command]
pub async fn invitation_get(
    state: State<'_, AppState>,
    account_id: String,
    message_id: String,
    timezone: String,
) -> Result<Option<Invitation>, SiftError> {
    let message = MessageRef::new(account_id, message_id);
    invite::get(&state, &message, user_zone(&timezone)).await
}

#[derive(Serialize)]
pub struct Answered {
    send: SendHandle,
    invitation: Invitation,
}

#[tauri::command]
pub async fn invitation_answer(
    state: State<'_, AppState>,
    account_id: String,
    message_id: String,
    answer: Answer,
    timezone: String,
) -> Result<Answered, SiftError> {
    let message = MessageRef::new(account_id, message_id);
    let (send, invitation) = invite::answer(&state, &message, answer, user_zone(&timezone)).await?;
    let thread = state.db.message_thread(&message).await;
    if let Ok(Some(thread)) = thread {
        crate::prepared::answered(&state, &message.account_id, &thread, send.op_id).await?;
    }
    Ok(Answered { send, invitation })
}

/// Take an answer back. False when it has already left.
#[tauri::command]
pub async fn invitation_undo(state: State<'_, AppState>, op_id: i64) -> Result<bool, SiftError> {
    let back = invite::take_back(&state, op_id).await?;
    if back {
        crate::prepared::taken_back(&state, op_id).await?;
    }
    Ok(back)
}
