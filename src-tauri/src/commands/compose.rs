//! Compose commands (P5.1, P5.3, P5.4, P5.5 backend half).
//!
//! Drafts are saved locally and immediately; remote draft synchronization is
//! debounced through the outbox and never blocks a keystroke. Sending freezes
//! the draft into a prepared MIME file and enqueues one operation, after which
//! the draft still exists: only an acknowledged send may clean it up (P6.2).

use crate::app_state::AppState;
use crate::dto::{Contact, Draft, DraftPage, SendHandle};
use crate::errors::SiftError;
use crate::outgoing::{self, PreparedSend};
use tauri::State;

fn db_error(e: anyhow::Error) -> SiftError {
    // A failed local save is reported as a storage failure, never as
    // "offline": the user must know the text was not written to disk.
    // What the database refused on purpose keeps its own code and words.
    match e.downcast::<SiftError>() {
        Ok(refused) => refused,
        Err(e) => SiftError::app("storage", format!("could not save the draft: {e}"), true),
    }
}

/// Tell the Drafts list, which may be open behind the composer.
fn drafts_changed(state: &AppState, account_id: &str, local_id: &str) {
    state.emit_event(
        "store:drafts",
        serde_json::json!({ "account_id": account_id, "draft_id": local_id }),
    );
}

#[tauri::command]
pub async fn drafts_get(state: State<'_, AppState>, local_id: String) -> Result<Draft, SiftError> {
    state
        .db
        .drafts_get(&local_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| SiftError::NotFound("draft".into()))
}

#[tauri::command]
pub async fn drafts_list(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
    cursor: Option<String>,
    limit: Option<i64>,
) -> Result<DraftPage, SiftError> {
    state
        .db
        .drafts_list(&account_ids, cursor.as_deref(), limit.unwrap_or(50))
        .await
        .map_err(db_error)
}

/// Download the files of a draft that were attached somewhere else, when it is
/// opened. Returns all of its files.
#[tauri::command]
pub async fn drafts_files(
    state: State<'_, AppState>,
    local_id: String,
) -> Result<Vec<crate::dto::AttachmentRef>, SiftError> {
    let draft = state.db.drafts_get(&local_id).await.map_err(db_error)?;
    let draft = draft.ok_or_else(|| SiftError::NotFound("draft".into()))?;
    Ok(with_files(&state, draft).await?.attachments_json)
}

async fn with_files(state: &AppState, draft: Draft) -> Result<Draft, SiftError> {
    if !draft.attachments_json.iter().any(|f| f.is_waiting()) {
        return Ok(draft);
    }
    let provider = state.provider_for(&draft.account_id).await?;
    outgoing::files::bring(&state.db, &*provider, draft).await
}

/// Save a draft. Local commit is immediate; the remote copy is queued behind a
/// 2 second idle debounce so a burst of keystrokes produces one Gmail draft.
///
/// Editing a scheduled message takes its send out of the queue in the same
/// write (P8.1), so half-written text never leaves at the old time. The time
/// stays with the draft, and [`drafts_resume`] schedules the new text for it.
#[tauri::command]
pub async fn drafts_upsert(
    state: State<'_, AppState>,
    draft: Draft,
    expected_revision: Option<i64>,
) -> Result<Draft, SiftError> {
    save(&state, draft, expected_revision).await
}

async fn save(
    state: &AppState,
    draft: Draft,
    expected_revision: Option<i64>,
) -> Result<Draft, SiftError> {
    let saved = state
        .db
        .drafts_upsert(&draft, expected_revision)
        .await
        .map_err(db_error)?;
    drafts_changed(state, &saved.account_id, &saved.local_id);
    // A locally-unsaved revision is what schedules remote synchronization; a
    // no-op save (same content) leaves the queue alone.
    if saved.has_unsaved_revision() {
        if let Err(e) = state
            .db
            .outbox_enqueue_draft_sync(&saved.account_id, &saved.local_id, saved.revision)
            .await
        {
            // The draft is safely on disk; a queue failure must not fail the
            // save, but it must be visible.
            log::warn!(
                "draft {} could not be queued for remote sync: {e}",
                saved.local_id
            );
        }
    }
    Ok(saved)
}

#[tauri::command]
pub async fn drafts_delete(state: State<'_, AppState>, local_id: String) -> Result<(), SiftError> {
    // Explicit user discard: the local row and its staged files go away, and
    // the remote copy goes with them, later when Gmail can't be reached now: it
    // would come back as a draft. The send path never calls this.
    let draft = state.db.drafts_get(&local_id).await.map_err(db_error)?;
    if let Some(d) = &draft {
        if let Some(rid) = d.remote_draft_id.clone() {
            match state.provider_for(&d.account_id).await {
                Ok(p) => {
                    crate::outbox::remove_remote_draft(&state.db, &*p, &d.account_id, &rid).await
                }
                Err(_) => {
                    state
                        .db
                        .outbox_enqueue_draft_delete(&d.account_id, &rid)
                        .await
                        .map_err(db_error)?;
                }
            }
        }
        let _ = state
            .db
            .outbox_cancel_draft_sync(&d.account_id, &local_id)
            .await;
    }
    state.db.drafts_delete(&local_id).await.map_err(db_error)?;
    // The staged files are draft-owned, but a recovered copy shares them: only
    // remove the directory when nothing else points into it.
    let dir = outgoing::draft_send_dir(&state.data_dir, &local_id);
    let shared = state
        .db
        .drafts_share_staging_dir(&dir.to_string_lossy(), &local_id)
        .await
        .unwrap_or(true);
    if !shared {
        let _ = tokio::fs::remove_dir_all(dir).await;
    }
    Ok(())
}

/// Queue a send for an exact revision of a draft.
///
/// The MIME snapshot is built and validated here, written to a draft-owned
/// file, and only its path/size/envelope go into the outbox — never megabytes
/// of base64 inside SQLite.
///
/// Two ways to ask for a future send: the structured schedule the Send Later
/// menu produces, or a bare instant, which is the end of the undo window. The
/// structured request wins, and is validated against the clock: a time in the
/// past is a user-visible refusal, never a silent "send now".
#[tauri::command]
pub async fn drafts_send(
    state: State<'_, AppState>,
    local_id: String,
    revision: i64,
    not_before: Option<i64>,
    archive_after_send: Option<bool>,
    schedule: Option<crate::send_later::ScheduleRequest>,
) -> Result<SendHandle, SiftError> {
    let when = match schedule {
        Some(request) => When::Later(crate::send_later::plan(&request, crate::db::now_ms())?),
        None => When::After(undo_window(not_before, crate::db::now_ms())?),
    };
    let archive = archive_after_send.unwrap_or(false);
    queue_send(&state, &local_id, Some(revision), when, archive).await
}

/// Schedule an edited message again for the time it had (P8.1). `None` when the
/// draft holds no time, because nothing was edited or the user took it out.
#[tauri::command]
pub async fn drafts_resume(
    state: State<'_, AppState>,
    local_id: String,
) -> Result<Option<SendHandle>, SiftError> {
    resume(&state, &local_id).await
}

async fn resume(state: &AppState, local_id: &str) -> Result<Option<SendHandle>, SiftError> {
    let held = state.db.drafts_held_schedule(local_id).await;
    let Some((schedule, archive)) = held.map_err(db_error)? else {
        return Ok(None);
    };
    if schedule.not_before < crate::db::now_ms() + crate::send_later::MIN_LEAD_MS {
        return Err(SiftError::app(
            "schedule_passed",
            "Its time has passed.",
            false,
        ));
    }
    queue_send(state, local_id, None, When::Later(schedule), archive)
        .await
        .map(Some)
}

/// Take a message out of Send Later and keep it as a draft (P8.1).
#[tauri::command]
pub async fn drafts_unschedule(
    state: State<'_, AppState>,
    local_id: String,
) -> Result<(), SiftError> {
    match state.db.drafts_unschedule(&local_id).await {
        Ok(true) => {
            drafts_changed(&state, "", &local_id);
            Ok(())
        }
        Ok(false) => Err(SiftError::app(
            "send_already_claimed",
            "Sift already started sending this message.",
            false,
        )),
        Err(e) => Err(db_error(e)),
    }
}

/// When a send leaves.
enum When {
    /// This long after it is queued: the undo window.
    After(i64),
    Later(crate::db::drafts::SendSchedule),
}

/// The undo window in milliseconds, from the instant it was to end when the
/// user pressed Send. The shortest setting is as good as any other: only a time
/// for Send Later has to be some seconds away.
fn undo_window(not_before: Option<i64>, now: i64) -> Result<i64, SiftError> {
    let window = not_before.map_or(0, |end| end - now).max(0);
    if window > crate::send_later::MAX_AHEAD_MS {
        crate::send_later::validate_instant(now + window, now)?;
    }
    Ok(window)
}

async fn queue_send(
    state: &AppState,
    local_id: &str,
    revision: Option<i64>,
    when: When,
    archive_after_send: bool,
) -> Result<SendHandle, SiftError> {
    let draft = state
        .db
        .drafts_get(local_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| SiftError::NotFound("draft".into()))?;
    let conflict = || {
        SiftError::app(
            "draft_conflict",
            "This draft changed since you hit send. Reopen it and send again.",
            false,
        )
    };
    if revision.is_some_and(|r| r != draft.revision) {
        return Err(conflict());
    }
    let pressed_at = draft.revision;
    let draft = with_files(state, draft).await?;
    // Bringing its files takes a while, and it can have changed on the phone.
    if draft.revision != pressed_at {
        return Err(conflict());
    }
    let identity = crate::addresses::identity_for(&state.db, &draft).await?;
    let data_dir = state.data_dir.clone();
    let snapshot = draft.clone();
    // Reading attachment files, encoding MIME and writing the raw file are all
    // blocking: keep them off the async runtime.
    let prepared: PreparedSend = tokio::task::spawn_blocking(move || {
        outgoing::prepare(&data_dir, &snapshot, &identity, crate::db::now_ms() / 1000)
    })
    .await
    .map_err(|e| SiftError::app("storage", format!("send preparation failed: {e}"), true))??;

    let schedule = match when {
        // Counted from here: encoding large files takes seconds, and the user
        // still gets the whole window.
        When::After(window) => crate::db::drafts::SendSchedule::now(crate::db::now_ms() + window),
        When::Later(schedule) => schedule,
    };
    let handle = state
        .db
        .drafts_enqueue_send(&prepared, &schedule, archive_after_send)
        .await
        .map_err(db_error)?;
    // Passing it on to somebody else leaves the sender waiting.
    if let Some(thread) = draft.thread_id.as_ref().filter(|_| draft.mode != "forward") {
        crate::prepared::answered(state, &draft.account_id, thread, handle.op_id).await?;
    }
    drafts_changed(state, &draft.account_id, local_id);
    state.kick_outbox(&draft.account_id).await;
    Ok(handle)
}

/// Answers in one conversation that were begun and not sent.
#[tauri::command]
pub async fn drafts_of_thread(
    state: State<'_, AppState>,
    account_id: String,
    thread_id: String,
) -> Result<Vec<Draft>, SiftError> {
    state
        .db
        .drafts_of_thread(&account_id, &thread_id)
        .await
        .map_err(db_error)
}

/// Messages the user has sent that Gmail does not list yet.
#[tauri::command]
pub async fn on_the_way_list(
    state: State<'_, AppState>,
    account_ids: Vec<String>,
) -> Result<Vec<crate::db::on_the_way::OnTheWay>, SiftError> {
    state.db.on_the_way(&account_ids).await.map_err(db_error)
}

/// The Send Later menu (P8.1). The backend computes "tomorrow 08:00" so the
/// composer and the outbox cannot mean different instants by it.
#[tauri::command]
pub async fn send_later_options(
    timezone: Option<String>,
) -> Result<Vec<crate::dto::SendLaterOption>, SiftError> {
    Ok(crate::send_later::options(
        crate::db::now_ms(),
        timezone.as_deref(),
    ))
}

/// Move a scheduled send to a new time (P8.1).
#[tauri::command]
pub async fn send_reschedule(
    state: State<'_, AppState>,
    op_id: i64,
    request: crate::send_later::ScheduleRequest,
) -> Result<SendHandle, SiftError> {
    let schedule = crate::send_later::plan(&request, crate::db::now_ms())?;
    let handle = state
        .db
        .drafts_reschedule_send(op_id, schedule)
        .await
        .map_err(db_error)?;
    state.kick_outbox(&account_of_op(&state, op_id).await).await;
    Ok(handle)
}

/// Send a scheduled message now (P8.1).
#[tauri::command]
pub async fn send_now(state: State<'_, AppState>, op_id: i64) -> Result<SendHandle, SiftError> {
    let handle = state.db.drafts_send_now(op_id).await.map_err(db_error)?;
    state.kick_outbox(&account_of_op(&state, op_id).await).await;
    Ok(handle)
}

/// The account an operation belongs to, so a reschedule nudges the right drain
/// loop. An operation that cannot be read is simply not nudged.
async fn account_of_op(state: &AppState, op_id: i64) -> String {
    state
        .db
        .outbox_get(op_id)
        .await
        .ok()
        .flatten()
        .map(|op| op.account_id)
        .unwrap_or_default()
}

/// Cancel a send that has not been claimed yet and return the reopened draft.
///
/// When the operation already left `pending` the composer gets the state it
/// actually reached: Sift must never imply it pulled back a message the
/// provider may already have accepted.
#[tauri::command]
pub async fn send_cancel(state: State<'_, AppState>, op_id: i64) -> Result<Draft, SiftError> {
    let outcome = state
        .db
        .drafts_cancel_send_detailed(op_id)
        .await
        .map_err(db_error)?;
    match outcome {
        crate::db::drafts::SendCancel::Cancelled(draft) => {
            crate::prepared::taken_back(&state, op_id).await?;
            drafts_changed(&state, &draft.account_id, &draft.local_id);
            state.kick_outbox(&draft.account_id).await;
            Ok(*draft)
        }
        crate::db::drafts::SendCancel::TooLate { state: op_state } => {
            Err(SiftError::typed(
                "send_undo_expired",
                match op_state.as_str() {
                    "inflight" => "Sift is handing this message to Gmail right now, so it cannot be recalled.",
                    "uncertain" => "Sift could not prove whether Gmail accepted this message, so it will not pretend the send was undone.",
                    "done" => "This message was already sent.",
                    "failed" => "This send has already finished with an error; reopen the draft to try again.",
                    _ => "This send is no longer waiting to be sent.",
                },
                serde_json::json!({"state": op_state, "opId": op_id}),
            ))
        }
    }
}

/// Sift's current send limit, so the composer can show the real number
/// instead of a hardcoded claim about Gmail.
#[tauri::command]
pub async fn compose_limits() -> Result<serde_json::Value, SiftError> {
    Ok(serde_json::json!({
        "rawMimeLimitBytes": outgoing::RAW_MIME_LIMIT_BYTES,
    }))
}

#[tauri::command]
pub async fn contacts_suggest(
    state: State<'_, AppState>,
    account_id: String,
    q: String,
    limit: i64,
) -> Result<Vec<Contact>, SiftError> {
    state
        .db
        .contacts_suggest(&account_id, &q, limit.min(20))
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))
}

/// Stage files into a draft-owned directory.
///
/// The whole batch is staged before anything is reported: on failure the files
/// added by this call are removed again, and the caller keeps the attachments
/// it already had.
#[tauri::command]
pub async fn attachments_add_from_paths(
    state: State<'_, AppState>,
    account_id: String,
    draft_id: String,
    paths: Vec<String>,
) -> Result<Vec<crate::dto::AttachmentRef>, SiftError> {
    if draft_id.trim().is_empty() {
        return Err(SiftError::app(
            "bad_id",
            "a staged attachment needs a draft to belong to",
            false,
        ));
    }
    // Drafts belong to an account; a caller that names the wrong one is a bug
    // we refuse rather than file the file under a foreign draft.
    let owner = state.db.drafts_get(&draft_id).await.map_err(db_error)?;
    if let Some(d) = &owner {
        if !account_id.is_empty() && d.account_id != account_id {
            return Err(SiftError::app(
                "bad_id",
                "that draft belongs to a different account",
                false,
            ));
        }
    }
    let dir = outgoing::draft_send_dir(&state.data_dir, &draft_id);
    tokio::task::spawn_blocking(move || stage_paths(&dir, &paths))
        .await
        .map_err(|e| SiftError::app("storage", format!("staging failed: {e}"), true))?
}

fn stage_paths(
    dir: &std::path::Path,
    paths: &[String],
) -> Result<Vec<crate::dto::AttachmentRef>, SiftError> {
    std::fs::create_dir_all(dir).map_err(|e| {
        SiftError::app(
            "storage",
            format!("could not create the draft folder: {e}"),
            false,
        )
    })?;
    let mut staged: Vec<std::path::PathBuf> = Vec::new();
    let mut out = Vec::with_capacity(paths.len());
    let result = (|| -> Result<(), SiftError> {
        for p in paths {
            let src = std::path::Path::new(p);
            let meta = std::fs::metadata(src).map_err(|e| {
                SiftError::app(
                    "attachment_missing",
                    format!("{p} could not be read: {e}"),
                    false,
                )
            })?;
            if !meta.is_file() {
                return Err(SiftError::app(
                    "attachment_missing",
                    format!("{p} is not a regular file"),
                    false,
                ));
            }
            let name = src
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| SiftError::app("bad_id", "attachment has no file name", false))?
                .to_string();
            let dest = crate::attachments::service::unique_destination(dir, &name);
            std::fs::copy(src, &dest).map_err(|e| {
                SiftError::app("storage", format!("{name} could not be staged: {e}"), false)
            })?;
            staged.push(dest.clone());
            out.push(crate::dto::AttachmentRef {
                mime: mime_guess(&name),
                name,
                size: meta.len() as i64,
                path: dest.to_string_lossy().into_owned(),
                gmail: None,
            });
        }
        Ok(())
    })();
    if let Err(e) = result {
        // Roll back only what this call staged; earlier attachments stay.
        for f in staged {
            let _ = std::fs::remove_file(f);
        }
        return Err(e);
    }
    Ok(out)
}

/// Stage one attachment of an existing message into a draft (forwarding).
#[tauri::command]
pub async fn attachments_stage_from_message(
    state: State<'_, AppState>,
    account_id: String,
    message_id: String,
    attachment_id: String,
    draft_id: String,
) -> Result<crate::dto::AttachmentRef, SiftError> {
    use crate::attachments::service;
    use crate::dto::{AttachmentRef, AttachmentRefKey, MessageRef};

    let key = AttachmentRefKey {
        account_id: account_id.clone(),
        attachment_id: attachment_id.clone(),
    };
    let rec = service::owned_record(&state.db, &key).await?;
    let message = MessageRef::new(account_id, message_id);
    if rec.message_id != message.message_id {
        return Err(SiftError::app(
            "bad_id",
            "that attachment belongs to a different message",
            false,
        ));
    }
    // `AppState` is the transport source: it resolves the account's provider,
    // so staging a forward uses the same cache/verified-file path as Save As.
    let source: &dyn service::TransportSource = &*state;
    let rt = service::AttachmentRuntime::new(state.db.clone(), state.data_dir.clone());
    let info = service::ensure_local(&rt, source, &rec).await?;
    let path = info
        .path
        .ok_or_else(|| SiftError::app("attachment_failed", "no verified local copy", true))?;
    let dir = outgoing::draft_send_dir(&state.data_dir, &draft_id);
    tokio::fs::create_dir_all(&dir).await.map_err(|e| {
        SiftError::app(
            "storage",
            format!("could not create the draft folder: {e}"),
            false,
        )
    })?;
    let name = info.display_name.clone().unwrap_or_else(|| rec.id.clone());
    let dest = service::unique_destination(&dir, &name);
    crate::attachments::cache::copy_atomic(std::path::Path::new(&path), &dest)
        .await
        .map_err(|e| SiftError::app("storage", format!("{name} could not be staged: {e}"), true))?;
    let size = tokio::fs::metadata(&dest)
        .await
        .map_err(|e| SiftError::app("storage", format!("{name} vanished: {e}"), true))?
        .len() as i64;
    Ok(AttachmentRef {
        name,
        mime: info.mime,
        size,
        path: dest.to_string_lossy().into_owned(),
        gmail: None,
    })
}

fn mime_guess(name: &str) -> String {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "txt" => "text/plain",
        "html" => "text/html",
        "ics" => "text/calendar",
        "eml" => "message/rfc822",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn with_draft(dir: &std::path::Path) -> (AppState, Draft) {
        let db = crate::db::Db::open(dir).unwrap();
        let account = db.new_account("ada@x.com", None, None).await.unwrap();
        let state = AppState::new(db, dir.to_path_buf());
        let draft = Draft {
            account_id: account.id,
            to_json: vec![crate::dto::Address {
                n: None,
                e: "bob@y.org".into(),
                me: None,
            }],
            subject: "Numbers".into(),
            body_html: "<p>First</p>".into(),
            ..Default::default()
        };
        let draft = save(&state, draft, None).await.unwrap();
        (state, draft)
    }

    async fn sends(state: &AppState) -> Vec<(i64, String, i64)> {
        state
            .db
            .read(|c| {
                Ok(c.prepare(
                    "SELECT id,state,not_before FROM outbox_ops WHERE kind='send' ORDER BY id",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?)
            })
            .await
            .unwrap()
    }

    /// The shortest setting is five seconds, which is also the least that Send
    /// Later accepts: the message left at once and Undo came too late.
    #[tokio::test]
    async fn every_undo_window_can_be_used() {
        let dir = tempfile::tempdir().unwrap();
        let (state, draft) = with_draft(dir.path()).await;
        let asked = crate::db::now_ms();
        for seconds in [5, 10, 30] {
            let window = undo_window(Some(asked + seconds * 1000), asked).unwrap();
            assert_eq!(window, seconds * 1000);
        }
        assert_eq!(undo_window(None, asked).unwrap(), 0);
        assert_eq!(undo_window(Some(asked - 1), asked).unwrap(), 0);

        let window = undo_window(Some(crate::db::now_ms() + 4_990), crate::db::now_ms()).unwrap();
        let handle = queue_send(&state, &draft.local_id, Some(1), When::After(window), false)
            .await
            .unwrap();
        assert!(handle.not_before >= asked + 4_000);
        let claimed = state.db.outbox_claim(&draft.account_id).await.unwrap();
        assert!(claimed.is_none(), "still in the undo window");
        assert!(matches!(
            state.db.drafts_cancel_send_detailed(handle.op_id).await,
            Ok(crate::db::drafts::SendCancel::Cancelled(_))
        ));
    }

    fn at(when: i64) -> When {
        When::Later(crate::db::drafts::SendSchedule {
            not_before: when,
            scheduled_at: Some(when),
            scheduled_local_time: Some("2030-01-01T08:00".into()),
            scheduled_timezone: Some("Europe/Berlin".into()),
        })
    }

    #[tokio::test]
    async fn an_edited_message_keeps_the_time_it_was_scheduled_for() {
        let dir = tempfile::tempdir().unwrap();
        let (state, draft) = with_draft(dir.path()).await;
        let id = draft.local_id.clone();
        let when = crate::db::now_ms() + 3_600_000;
        let first = queue_send(&state, &id, Some(draft.revision), at(when), true)
            .await
            .unwrap();
        // Opened and closed without a change: nothing to do.
        assert!(resume(&state, &id).await.unwrap().is_none());

        let mut edited = state.db.drafts_get(&id).await.unwrap().unwrap();
        edited.body_html = "<p>Second</p>".into();
        // What the composer sends back knows nothing of the schedule.
        edited.scheduled_at = None;
        edited.scheduled_local_time = None;
        edited.scheduled_timezone = None;
        let saved = save(&state, edited, Some(draft.revision)).await.unwrap();
        assert_eq!(
            sends(&state).await,
            [(first.op_id, "cancelled".into(), when)]
        );
        assert_eq!(saved.state, "editing");
        assert_eq!(saved.scheduled_at, Some(when));

        let again = resume(&state, &id).await.unwrap().expect("held");
        assert_eq!(again.scheduled_at, Some(when));
        assert_eq!(again.scheduled_timezone.as_deref(), Some("Europe/Berlin"));
        let op = state.db.outbox_get(again.op_id).await.unwrap().unwrap();
        assert_eq!((op.state.as_str(), op.not_before), ("pending", when));
        let payload = op.payload_value();
        assert_eq!(payload["archiveAfterSend"], true);
        let raw = std::fs::read_to_string(payload["rawPath"].as_str().unwrap()).unwrap();
        assert!(raw.contains("Second") && !raw.contains("First"));

        // A second edit, and by the time it is closed the time has passed.
        let mut edited = state.db.drafts_get(&id).await.unwrap().unwrap();
        edited.subject = "Numbers, again".into();
        save(&state, edited, None).await.unwrap();
        state
            .db
            .write(|c| {
                c.execute("UPDATE drafts SET scheduled_at=1000", [])?;
                Ok(())
            })
            .await
            .unwrap();
        let err = resume(&state, &id).await.unwrap_err();
        assert_eq!(err.code(), "schedule_passed");
        // The user takes it out, and it is an ordinary draft.
        assert!(state.db.drafts_unschedule(&id).await.unwrap());
        assert!(resume(&state, &id).await.unwrap().is_none());
        assert!(sends(&state).await.iter().all(|s| s.1 == "cancelled"));
    }

    /// Send, on a message that waits for its time: the user means now.
    #[tokio::test]
    async fn a_new_time_replaces_the_old_one_for_the_same_text() {
        let dir = tempfile::tempdir().unwrap();
        let (state, draft) = with_draft(dir.path()).await;
        let when = crate::db::now_ms() + 3_600_000;
        for next in [at(when), at(when + 60_000), When::After(0)] {
            queue_send(&state, &draft.local_id, Some(1), next, true)
                .await
                .unwrap();
        }
        let all = sends(&state).await;
        let states: Vec<&str> = all.iter().map(|s| s.1.as_str()).collect();
        assert_eq!(states, ["cancelled", "cancelled", "pending"]);
        assert!(all[2].2 <= crate::db::now_ms());
        let stored = state.db.drafts_get(&draft.local_id).await.unwrap().unwrap();
        assert_eq!(
            (stored.state.as_str(), stored.scheduled_at),
            ("queued", None)
        );
    }

    #[test]
    fn p53_staging_rolls_back_a_failed_batch() {
        let dir = tempfile::tempdir().unwrap();
        let src = tempfile::tempdir().unwrap();
        let good = src.path().join("invoice.pdf");
        std::fs::write(&good, b"pdf").unwrap();
        let dest = dir.path().join("draft-1");
        let err = stage_paths(
            &dest,
            &[
                good.to_string_lossy().into_owned(),
                src.path()
                    .join("missing.pdf")
                    .to_string_lossy()
                    .into_owned(),
            ],
        )
        .unwrap_err();
        assert_eq!(
            serde_json::to_value(&err).unwrap()["code"],
            "attachment_missing"
        );
        // Nothing from the failed batch is left behind.
        assert!(!dest.join("invoice.pdf").exists());
    }

    #[test]
    fn p53_staging_copies_real_bytes_and_rejects_directories() {
        let dir = tempfile::tempdir().unwrap();
        let src = tempfile::tempdir().unwrap();
        let good = src.path().join("note.txt");
        std::fs::write(&good, b"hello").unwrap();
        let dest = dir.path().join("draft-1");
        let staged = stage_paths(&dest, &[good.to_string_lossy().into_owned()]).unwrap();
        assert_eq!(staged[0].name, "note.txt");
        assert_eq!(staged[0].mime, "text/plain");
        assert_eq!(staged[0].size, 5);
        assert_eq!(std::fs::read(&staged[0].path).unwrap(), b"hello");

        let err = stage_paths(&dest, &[src.path().to_string_lossy().into_owned()]).unwrap_err();
        assert_eq!(
            serde_json::to_value(&err).unwrap()["code"],
            "attachment_missing"
        );
    }
}
