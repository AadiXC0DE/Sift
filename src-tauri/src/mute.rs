//! Muted conversations.
//!
//! Gmail's own mute can't be set over IMAP, so this one is Sift's: muting
//! archives the conversation, and each message that comes to it later leaves
//! the inbox in the same write that stores it. It never shows up there, so
//! nothing announces it. The server hears of it through the outbox.

use crate::actions::{self, GestureFailure, GestureOutcome, PreviousState};
use crate::db::messages::MsgUpsert;
use crate::db::outbox::NewOp;
use crate::db::{now_ms, Db};
use crate::dto::{ActionKind, GestureTarget};
use crate::errors::SiftError;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// Whether a conversation `t` is muted, as a column or a condition.
pub(crate) const IS_MUTED: &str =
    "EXISTS (SELECT 1 FROM mutes mu WHERE mu.account_id=t.account_id AND mu.thread_id=t.id)";

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

pub(crate) fn is_muted_conn(c: &Connection, account: &str, thread: &str) -> Result<bool> {
    Ok(gesture_of(c, account, thread)?.is_some())
}

fn gesture_of(c: &Connection, account: &str, thread: &str) -> Result<Option<String>> {
    Ok(
        c.prepare_cached("SELECT gesture_id FROM mutes WHERE account_id=? AND thread_id=?")?
            .query_row([account, thread], |r| r.get(0))
            .optional()?,
    )
}

pub async fn is_muted(db: &Db, account: &str, thread: &str) -> Result<bool, SiftError> {
    let (account, thread) = (account.to_string(), thread.to_string());
    db.read(move |c| is_muted_conn(c, &account, &thread))
        .await
        .map_err(db_error)
}

/// Mute conversations and take them out of the inbox, as one gesture.
pub async fn mute(
    db: &Db,
    gesture_id: &str,
    targets: &[GestureTarget],
) -> Result<(GestureOutcome, Vec<GestureFailure>), SiftError> {
    let (gesture, muted) = (gesture_id.to_string(), targets.to_vec());
    // First, so that what arrives in between stays out too.
    db.write_tx(move |tx| {
        for t in &muted {
            tx.execute(
                "INSERT OR IGNORE INTO mutes (account_id,thread_id,gesture_id,muted_at) VALUES (?,?,?,?)",
                params![t.account_id, t.thread_id, gesture, now_ms()],
            )?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)?;
    actions::apply_gesture(db, gesture_id, targets, &ActionKind::Archive).await
}

/// New messages come to the inbox again. What is archived stays there.
pub async fn unmute(db: &Db, targets: &[GestureTarget]) -> Result<(), SiftError> {
    let targets = targets.to_vec();
    db.write_tx(move |tx| {
        for t in &targets {
            tx.execute(
                "DELETE FROM mutes WHERE account_id=? AND thread_id=?",
                params![t.account_id, t.thread_id],
            )?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// Take back the muting half of a gesture. Returns the accounts it was in.
pub async fn undo(db: &Db, gesture_id: &str) -> Result<Vec<String>, SiftError> {
    let gesture = gesture_id.to_string();
    db.write_tx(move |tx| {
        let accounts: Vec<String> = tx
            .prepare("SELECT DISTINCT account_id FROM mutes WHERE gesture_id=?")?
            .query_map([&gesture], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        tx.execute("DELETE FROM mutes WHERE gesture_id=?", [&gesture])?;
        Ok(accounts)
    })
    .await
    .map_err(db_error)
}

/// A message was just stored: when its conversation is muted, take it out of
/// the inbox. Once for each message, so one the user moves back stays.
pub(crate) fn keep_out_conn(c: &Connection, m: &MsgUpsert, was_known: bool) -> Result<()> {
    let has = |label: &str| m.label_ids.iter().any(|l| l == label);
    if !has("INBOX") || has("DRAFT") || has("TRASH") || has("SPAM") {
        return Ok(());
    }
    let Some(gesture) = gesture_of(c, &m.account_id, &m.thread_id)? else {
        return Ok(());
    };
    let key = format!("mute:{}:{}", m.account_id, m.id);
    let state: Option<String> = c
        .query_row(
            "SELECT state FROM outbox_ops WHERE operation_key=?",
            [&key],
            |r| r.get(0),
        )
        .optional()?;
    // The server may name it once more before it has heard of the change.
    let on_its_way = matches!(state.as_deref(), Some("pending" | "inflight"));
    if !on_its_way && (was_known || state.is_some()) {
        return Ok(());
    }
    let prior = actions::read_prior(c, &m.account_id, &m.id)?;
    c.execute(
        "DELETE FROM message_labels WHERE account_id=? AND message_id=? AND label_id='INBOX'",
        params![m.account_id, m.id],
    )?;
    actions::refresh_message_flags(c, &m.account_id, &m.id)?;
    if on_its_way {
        return Ok(());
    }
    let previous = PreviousState {
        touched: vec!["INBOX".into()],
        messages: vec![prior],
    };
    let op = NewOp {
        account_id: m.account_id.clone(),
        kind: "modify_labels".into(),
        payload: serde_json::json!({"ids": [m.id], "add": [], "remove": ["INBOX"]}).to_string(),
        // Undoing the mute brings back what it kept out meanwhile.
        undo_group: Some(gesture),
        operation_key: Some(key),
        previous_state_json: previous.to_json(),
        summary_action: Some("Archiving muted mail".into()),
        ..Default::default()
    };
    crate::db::outbox::insert_op(c, &op)?;
    Ok(())
}
