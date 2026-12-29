//! The account-qualified action service (P6.3, P6.4).
//!
//! One UI gesture — however many accounts and threads it covers — is one call.
//! Per account it runs exactly one write transaction that
//!
//! 1. captures each touched message's affected label/read/star bits,
//! 2. applies only the *real* diffs (an add for a label that is already there
//!    is not a change, and neither is removing one that is absent),
//! 3. recomputes each affected thread once,
//! 4. queues the exact provider operation, carrying the per-message prior
//!    values an Undo has to restore.
//!
//! The store event is emitted by the command after this returns, i.e. after
//! the commit — never before an inverse has been written.
//!
//! Undo rules (P6.3):
//!
//! * a `pending` operation is cancelled and its prior values applied
//!   atomically — nothing left the machine;
//! * a `done` operation is compensated with a new operation carrying the exact
//!   inverse diffs, computed against the *current* state so a change that
//!   arrived from another client in the meantime is not overwritten;
//! * an `inflight`/`uncertain` operation cannot be compensated yet: the
//!   compensation is queued behind it and waits for its resolution.

use crate::db::outbox::{NewOp, Op, STATE_PENDING};
use crate::db::Db;
use crate::dto::{ActionKind, GestureTarget};
use crate::errors::SiftError;

/// The labels a gesture touches, in the vocabulary the provider understands.
///
/// `add`/`remove` are label ids (or `name:<name>` references resolved at claim
/// time); `trash`/`spam`/`delete` select a different provider path.
#[derive(Debug, Clone, Default)]
pub struct LabelSets {
    pub add: Vec<String>,
    pub remove: Vec<String>,
    pub delete_forever: bool,
}

impl LabelSets {
    /// Labels this gesture may touch, used to bound what an Undo restores.
    pub fn touched(&self) -> Vec<String> {
        let mut out: Vec<String> = self.add.clone();
        for l in &self.remove {
            if !out.contains(l) {
                out.push(l.clone());
            }
        }
        out
    }
}

pub fn label_sets(action: &ActionKind) -> LabelSets {
    let (add, remove, delete) = match action {
        ActionKind::Archive => (vec![], vec!["INBOX".into()], false),
        ActionKind::Unarchive => (vec!["INBOX".into()], vec![], false),
        ActionKind::Trash => (vec!["TRASH".into()], vec!["INBOX".into()], false),
        ActionKind::Untrash => (vec!["INBOX".into()], vec!["TRASH".into()], false),
        ActionKind::Spam => (vec!["SPAM".into()], vec!["INBOX".into()], false),
        ActionKind::Unspam => (vec!["INBOX".into()], vec!["SPAM".into()], false),
        ActionKind::DeleteForever => (vec![], vec![], true),
        ActionKind::Star { on } => (
            if *on { vec!["STARRED".into()] } else { vec![] },
            if *on { vec![] } else { vec!["STARRED".into()] },
            false,
        ),
        ActionKind::Read { on } => (
            if *on { vec![] } else { vec!["UNREAD".into()] },
            if *on { vec!["UNREAD".into()] } else { vec![] },
            false,
        ),
        ActionKind::AddLabel { label_id } => (vec![label_id.clone()], vec![], false),
        ActionKind::RemoveLabel { label_id } => (vec![], vec![label_id.clone()], false),
        ActionKind::MoveTo { label_id } => (vec![label_id.clone()], vec!["INBOX".into()], false),
    };
    LabelSets {
        add,
        remove,
        delete_forever: delete,
    }
}

/// A message's prior affected values, captured before a gesture changed them.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PriorMessage {
    pub id: String,
    /// Its conversation, also when the message is gone by the time it matters.
    #[serde(default)]
    pub thread: String,
    pub labels: Vec<String>,
    pub unread: bool,
    pub starred: bool,
}

/// Per-message previous state for one operation (P6.3). Stored as JSON on the
/// operation, so an Undo restores exactly what the gesture changed instead of
/// a broad inverse.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct PreviousState {
    #[serde(default)]
    pub touched: Vec<String>,
    #[serde(default)]
    pub messages: Vec<PriorMessage>,
}

impl PreviousState {
    pub fn to_json(&self) -> Option<String> {
        if self.messages.is_empty() {
            return None;
        }
        serde_json::to_string(self).ok()
    }

    pub fn parse(raw: Option<&str>) -> Self {
        raw.and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default()
    }

    /// Was `label` present on this message before the gesture?
    pub fn had(label: &str, msg: &PriorMessage) -> bool {
        msg.labels.iter().any(|l| l == label)
    }
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

/// Which messages of a thread a gesture touches (P8.5).
///
/// Starring is per message in Gmail, but the *gesture* is per thread, so the
/// two directions are deliberately different:
///
/// * starring stars the latest non-draft message — "star this conversation";
/// * unstarring clears **every** message that is currently starred, because a
///   thread shown as starred because an older message carries the star must
///   not stay starred after the user unstars it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageScope {
    /// Every message in the thread, oldest first.
    All,
    /// The newest message that is not a draft.
    LatestNonDraft,
    /// Every message that currently carries the star.
    StarredOnly,
}

fn scope_for(action: &ActionKind) -> MessageScope {
    match action {
        ActionKind::Star { on: true } => MessageScope::LatestNonDraft,
        ActionKind::Star { on: false } => MessageScope::StarredOnly,
        _ => MessageScope::All,
    }
}

/// Read `(id, thread_id)` for a target thread.
fn message_ids_conn(
    conn: &rusqlite::Connection,
    account_id: &str,
    thread_id: &str,
    scope: MessageScope,
) -> anyhow::Result<Vec<String>> {
    match scope {
        MessageScope::LatestNonDraft => {
            let one: Option<String> = conn
                .query_row(
                    "SELECT id FROM messages WHERE account_id=? AND thread_id=? AND is_draft=0 \
                     ORDER BY internal_date DESC, id DESC LIMIT 1",
                    rusqlite::params![account_id, thread_id],
                    |r| r.get(0),
                )
                .ok();
            Ok(one.into_iter().collect())
        }
        MessageScope::StarredOnly => {
            let mut s = conn.prepare(
                "SELECT id FROM messages WHERE account_id=? AND thread_id=? AND is_starred=1 \
                 ORDER BY internal_date, id",
            )?;
            let rows: Vec<String> = s
                .query_map(rusqlite::params![account_id, thread_id], |r| r.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(rows)
        }
        MessageScope::All => {
            let mut s = conn.prepare(
                "SELECT id FROM messages WHERE account_id=? AND thread_id=? ORDER BY internal_date, id",
            )?;
            let rows: Vec<String> = s
                .query_map(rusqlite::params![account_id, thread_id], |r| r.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(rows)
        }
    }
}

/// Apply one message's label diff and roll its thread up, inside the caller's
/// transaction.
///
/// Shared by the gesture path and the rule engine, so a rule can never reach a
/// state a gesture could not: the same `message_labels` rows, the same derived
/// flags and the same single thread recompute.
pub fn apply_message_diff(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    thread_id: &str,
    message_id: &str,
    add: &[String],
    remove: &[String],
) -> anyhow::Result<()> {
    apply_diff_conn(tx, account_id, message_id, add, remove)?;
    crate::db::threads::recompute_thread_conn(tx, account_id, thread_id)
}

/// Apply a label diff to one message and refresh its denormalized flags.
fn apply_diff_conn(
    conn: &rusqlite::Connection,
    account_id: &str,
    message_id: &str,
    add: &[String],
    remove: &[String],
) -> anyhow::Result<()> {
    for l in add {
        conn.execute(
            "INSERT OR IGNORE INTO message_labels (account_id,message_id,label_id) VALUES (?,?,?)",
            rusqlite::params![account_id, message_id, l],
        )?;
    }
    for l in remove {
        conn.execute(
            "DELETE FROM message_labels WHERE account_id=? AND message_id=? AND label_id=?",
            rusqlite::params![account_id, message_id, l],
        )?;
    }
    refresh_message_flags(conn, account_id, message_id)
}

/// Recompute the denormalized flags and the label list of one message.
pub(crate) fn refresh_message_flags(
    conn: &rusqlite::Connection,
    account_id: &str,
    message_id: &str,
) -> anyhow::Result<()> {
    let has = |lid: &str| -> rusqlite::Result<bool> {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM message_labels WHERE account_id=? AND message_id=? AND label_id=?)",
            rusqlite::params![account_id, message_id, lid],
            |r| r.get(0),
        )
    };
    let unread = has("UNREAD")?;
    let starred = has("STARRED")?;
    let draft = has("DRAFT")?;
    let labels: Vec<String> = conn
        .prepare("SELECT label_id FROM message_labels WHERE account_id=? AND message_id=? ORDER BY label_id")?
        .query_map(rusqlite::params![account_id, message_id], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let lj = serde_json::to_string(&labels).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "UPDATE messages SET is_unread=?, is_starred=?, is_draft=?, label_ids=? \
         WHERE account_id=? AND id=?",
        rusqlite::params![
            unread as i32,
            starred as i32,
            draft as i32,
            lj,
            account_id,
            message_id
        ],
    )?;
    Ok(())
}

/// The prior values of one message, read inside the gesture transaction.
pub(crate) fn read_prior(
    conn: &rusqlite::Connection,
    account_id: &str,
    message_id: &str,
) -> anyhow::Result<PriorMessage> {
    let (labels_json, unread, starred, thread): (String, i64, i64, String) = conn.query_row(
        "SELECT label_ids, is_unread, is_starred, thread_id FROM messages WHERE account_id=? AND id=?",
        rusqlite::params![account_id, message_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    Ok(PriorMessage {
        id: message_id.to_string(),
        thread,
        labels: serde_json::from_str(&labels_json).unwrap_or_default(),
        unread: unread != 0,
        starred: starred != 0,
    })
}

/// What one account's slice of a gesture did.
pub struct AccountOutcome {
    pub op: Option<Op>,
    pub thread_ids: Vec<String>,
}

/// Apply one gesture for one account inside a single transaction.
fn apply_account_gesture(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    targets: &[GestureTarget],
    sets: &LabelSets,
    gesture_id: &str,
    scope: MessageScope,
) -> anyhow::Result<Option<i64>> {
    let touched = sets.touched();
    let mut real_ids: Vec<String> = vec![];
    let mut previous = PreviousState {
        touched: touched.clone(),
        messages: vec![],
    };
    let mut threads: Vec<String> = vec![];
    for target in targets {
        let ids = message_ids_conn(tx, account_id, &target.thread_id, scope)?;
        let mut changed_thread = false;
        for id in ids {
            let prior = read_prior(tx, account_id, &id)?;
            let mut add: Vec<String> = vec![];
            let mut remove: Vec<String> = vec![];
            for l in &sets.add {
                if !prior.labels.iter().any(|x| x == l) {
                    add.push(l.clone());
                }
            }
            for l in &sets.remove {
                if prior.labels.iter().any(|x| x == l) {
                    remove.push(l.clone());
                }
            }
            if add.is_empty() && remove.is_empty() {
                continue; // already in the requested state: not a change
            }
            apply_diff_conn(tx, account_id, &id, &add, &remove)?;
            if !real_ids.contains(&id) {
                real_ids.push(id.clone());
            }
            previous.messages.push(prior);
            changed_thread = true;
        }
        if changed_thread {
            threads.push(target.thread_id.clone());
        }
    }
    threads.sort();
    threads.dedup();
    for thread_id in &threads {
        crate::db::threads::recompute_thread_conn(tx, account_id, thread_id)?;
    }
    if real_ids.is_empty() {
        return Ok(None);
    }
    // The provider operation names only messages the gesture changed, and a
    // label when it changes for at least one of them. Asking again for what
    // another one already has does nothing.
    let had = |l: &String| {
        previous
            .messages
            .iter()
            .filter(|m| PreviousState::had(l, m))
            .count()
    };
    let mut add = sets.add.clone();
    add.retain(|l| had(l) < previous.messages.len());
    let mut remove = sets.remove.clone();
    remove.retain(|l| had(l) > 0);
    let payload = serde_json::json!({"ids": real_ids, "add": add, "remove": remove}).to_string();
    let op = NewOp {
        account_id: account_id.to_string(),
        kind: "modify_labels".into(),
        payload,
        undo_group: Some(gesture_id.to_string()),
        not_before: 0,
        previous_state_json: previous.to_json(),
        ..Default::default()
    };
    let queued = match crate::db::outbox::coalesce_label_op(tx, &op)? {
        Some(id) => id,
        None => crate::db::outbox::insert_op(tx, &op)?.id,
    };
    Ok(Some(queued))
}

/// The result of one gesture: one operation per account that had real work.
#[derive(Debug, Clone, Default)]
pub struct GestureOutcome {
    pub operations: Vec<Op>,
    pub thread_ids: Vec<String>,
}

/// Apply a multi-account gesture. Every account commits on its own, so one
/// account's failure cannot roll back another's already-committed change; the
/// caller reports the partial failure (P6.3).
pub async fn apply_gesture(
    db: &Db,
    gesture_id: &str,
    targets: &[GestureTarget],
    action: &ActionKind,
) -> Result<(GestureOutcome, Vec<GestureFailure>), SiftError> {
    let sets = label_sets(action);
    let scope = scope_for(action);
    if sets.delete_forever {
        return delete_forever(db, gesture_id, targets).await;
    }
    let mut accounts: Vec<String> = targets.iter().map(|t| t.account_id.clone()).collect();
    accounts.sort();
    accounts.dedup();

    let mut outcome = GestureOutcome::default();
    let mut failures: Vec<GestureFailure> = vec![];
    for account_id in accounts {
        let scoped: Vec<GestureTarget> = targets
            .iter()
            .filter(|t| t.account_id == account_id)
            .cloned()
            .collect();
        let account = account_id.clone();
        let group = gesture_id.to_string();
        let sets = sets.clone();
        let result = db
            .write_tx(move |tx| {
                let ids: Vec<String> = scoped.iter().map(|t| t.thread_id.clone()).collect();
                let op = apply_account_gesture(tx, &account, &scoped, &sets, &group, scope)?;
                Ok((op, ids))
            })
            .await;
        match result {
            Ok((op_id, thread_ids)) => {
                outcome.thread_ids.extend(thread_ids);
                if let Some(op_id) = op_id {
                    if let Some(op) = db.outbox_get(op_id).await.map_err(db_error)? {
                        outcome.operations.push(op);
                    }
                }
            }
            // A database error before the enqueue leaves no optimistic
            // mutation: the transaction rolled back everything it wrote.
            Err(e) => failures.push(GestureFailure {
                account_id,
                code: "db".into(),
                message: e.to_string(),
            }),
        }
    }
    Ok((outcome, failures))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GestureFailure {
    #[serde(rename = "accountId")]
    pub account_id: String,
    pub code: String,
    pub message: String,
}

/// Undo one gesture across every account it touched.
///
/// Returns the compensating/restored operations plus the per-account failures,
/// so the UI can say "undone for 2 of 3 accounts" instead of lying about all
/// of them.
pub async fn undo_gesture(
    db: &Db,
    gesture_id: &str,
) -> Result<(Vec<Op>, Vec<GestureFailure>), SiftError> {
    let open = db.outbox_open_group(gesture_id).await.map_err(db_error)?;
    let done = db.outbox_done_group(gesture_id).await.map_err(db_error)?;

    let mut operations: Vec<Op> = vec![];
    let mut failures: Vec<GestureFailure> = vec![];

    // Pending: cancel and restore the exact previous values, atomically. This
    // also clears any snooze timer the same gesture set, so an undone snooze
    // is fully gone.
    // The newest first, here and below: when two steps changed the same label,
    // what the first one found is what has to come back.
    for op in open.iter().rev().filter(|o| o.state == STATE_PENDING) {
        let op = op.clone();
        let group = gesture_id.to_string();
        let account_id_for_failure = op.account_id.clone();
        let result = db
            .write_tx(move |tx| {
                let changed = tx.execute(
                    "UPDATE outbox_ops SET state='cancelled', completed_at=?1, failure_code='undone' \
                     WHERE id=?2 AND state='pending'",
                    rusqlite::params![crate::db::now_ms(), op.id],
                )?;
                if changed == 0 {
                    // Another actor claimed it first: leave it to the
                    // inflight branch below.
                    return Ok(false);
                }
                restore_previous_state(tx, &op.account_id, op.previous_state_json.as_deref())?;
                tx.execute(
                    "UPDATE outbox_ops SET state='cancelled', completed_at=?1, failure_code='dependency_failed' \
                     WHERE depends_on_op_id=?2 AND state='pending'",
                    rusqlite::params![crate::db::now_ms(), op.id],
                )?;
                let _ = &group;
                Ok(true)
            })
            .await;
        match result {
            Ok(true) => {
                if let Some(row) = db.outbox_get(op.id).await.map_err(db_error)? {
                    operations.push(row);
                }
            }
            Ok(false) => {}
            Err(e) => failures.push(GestureFailure {
                account_id: account_id_for_failure,
                code: "db".into(),
                message: e.to_string(),
            }),
        }
    }

    // In flight or uncertain: the compensation waits for the resolution of the
    // operation it depends on. It is not applied locally yet — the operation
    // may still land, and applying the inverse early would show a state that
    // is not true.
    for op in open
        .iter()
        .rev()
        .filter(|o| o.state == "inflight" || o.state == "uncertain")
    {
        let op = op.clone();
        let prior = PreviousState::parse(op.previous_state_json.as_deref());
        if prior.messages.is_empty() {
            continue;
        }
        for (payload, inverse_previous) in compensations(db, &op.account_id, &prior).await? {
            let queued = NewOp {
                account_id: op.account_id.clone(),
                kind: "modify_labels".into(),
                payload,
                not_before: 0,
                previous_state_json: inverse_previous,
                depends_on_op_id: Some(op.id),
                summary_action: Some("Undoing".into()),
                ..Default::default()
            };
            let id = db
                .outbox_enqueue_label_diff(&queued)
                .await
                .map_err(db_error)?
                .id;
            if let Some(row) = db.outbox_get(id).await.map_err(db_error)? {
                operations.push(row);
            }
        }
    }

    // Done: enqueue the exact inverse diffs and apply them locally in the same
    // transaction. The store event is emitted by the caller, after this commit.
    for op in done.iter().rev() {
        let op = op.clone();
        let prior = PreviousState::parse(op.previous_state_json.as_deref());
        if prior.messages.is_empty() {
            failures.push(GestureFailure {
                account_id: op.account_id.clone(),
                code: "no_previous_state".into(),
                message: "this operation does not record what it changed, so Sift will not guess"
                    .into(),
            });
            continue;
        }
        // Empty when nothing is left to undo: the state already matches.
        let undoing = compensations(db, &op.account_id, &prior).await?;
        let account = op.account_id.clone();
        let result = db
            .write_tx(move |tx| {
                let mut ids = vec![];
                for (payload, inverse_previous) in undoing {
                    apply_payload_locally(tx, &account, &payload)?;
                    let queued = NewOp {
                        account_id: account.clone(),
                        kind: "modify_labels".into(),
                        payload,
                        not_before: 0,
                        previous_state_json: inverse_previous,
                        summary_action: Some("Undoing".into()),
                        ..Default::default()
                    };
                    ids.push(crate::db::outbox::insert_op(tx, &queued)?.id);
                }
                Ok(ids)
            })
            .await;
        match result {
            Ok(ids) => {
                for id in ids {
                    if let Some(row) = db.outbox_get(id).await.map_err(db_error)? {
                        operations.push(row);
                    }
                }
            }
            Err(e) => failures.push(GestureFailure {
                account_id: op.account_id.clone(),
                code: "db".into(),
                message: e.to_string(),
            }),
        }
    }

    // An undone snooze has no timer either.
    clear_gesture_snoozes(db, gesture_id).await?;
    Ok((operations, failures))
}

/// Delete the timers a gesture created (Undo of a snooze).
async fn clear_gesture_snoozes(db: &Db, gesture_id: &str) -> Result<(), SiftError> {
    let group = gesture_id.to_string();
    let _ = db
        .write_tx(move |tx| {
            let threads: Vec<(String, String)> = tx
                .prepare("SELECT account_id,thread_id FROM snoozes WHERE gesture_id=?")?
                .query_map(rusqlite::params![group], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            for (account_id, thread_id) in threads {
                tx.execute(
                    "DELETE FROM snoozes WHERE account_id=? AND thread_id=?",
                    rusqlite::params![account_id, thread_id],
                )?;
                tx.execute(
                    "UPDATE threads SET snoozed_until=NULL WHERE account_id=? AND id=?",
                    rusqlite::params![account_id, thread_id],
                )?;
            }
            Ok(())
        })
        .await;
    Ok(())
}

/// The id a touched label has now. A snooze knows its label only by name
/// (`name:Sift/Snoozed`): the id changes when the label is made on the server.
fn current_label_id(
    conn: &rusqlite::Connection,
    account_id: &str,
    label: &str,
) -> anyhow::Result<String> {
    use rusqlite::OptionalExtension;
    let Some(name) = label.strip_prefix("name:") else {
        return Ok(label.to_string());
    };
    let id: Option<String> = conn
        .query_row(
            "SELECT id FROM labels WHERE account_id=? AND name=? ORDER BY id LIMIT 1",
            rusqlite::params![account_id, name],
            |r| r.get(0),
        )
        .optional()?;
    Ok(id.unwrap_or_else(|| label.to_string()))
}

/// Restore the exact previous values recorded for a cancelled operation.
fn restore_previous_state(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    raw: Option<&str>,
) -> anyhow::Result<()> {
    let prior = PreviousState::parse(raw);
    if prior.messages.is_empty() {
        return Ok(());
    }
    let mut threads: Vec<String> = vec![];
    for msg in &prior.messages {
        let Some(current) = current_labels(tx, account_id, &msg.id)? else {
            continue; // the message is gone: nothing to restore
        };
        let mut add: Vec<String> = vec![];
        let mut remove: Vec<String> = vec![];
        for label in &prior.touched {
            let label = current_label_id(tx, account_id, label)?;
            let had = msg.labels.contains(&label);
            let has = current.contains(&label);
            if had && !has {
                add.push(label);
            } else if !had && has {
                remove.push(label);
            }
        }
        if add.is_empty() && remove.is_empty() {
            continue;
        }
        apply_diff_conn(tx, account_id, &msg.id, &add, &remove)?;
        if let Some(thread) = thread_of(tx, account_id, &msg.id)? {
            threads.push(thread);
        }
    }
    threads.sort();
    threads.dedup();
    for thread in &threads {
        crate::db::threads::recompute_thread_conn(tx, account_id, thread)?;
    }
    Ok(())
}

fn current_labels(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    message_id: &str,
) -> anyhow::Result<Option<Vec<String>>> {
    let raw: Option<String> = tx
        .query_row(
            "SELECT label_ids FROM messages WHERE account_id=? AND id=?",
            rusqlite::params![account_id, message_id],
            |r| r.get(0),
        )
        .ok();
    Ok(raw.map(|s| serde_json::from_str(&s).unwrap_or_default()))
}

fn thread_of(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    message_id: &str,
) -> anyhow::Result<Option<String>> {
    Ok(tx
        .query_row(
            "SELECT thread_id FROM messages WHERE account_id=? AND id=?",
            rusqlite::params![account_id, message_id],
            |r| r.get(0),
        )
        .ok())
}

/// The inverse diffs for one operation, computed against the *current* state:
/// only the labels the gesture actually touched are considered, so a change
/// another client made in the meantime survives (P6.3). Messages that need
/// different labels back get a diff each: one for all of them would put mail
/// that was archived into the inbox.
async fn compensations(
    db: &Db,
    account_id: &str,
    prior: &PreviousState,
) -> Result<Vec<(String, Option<String>)>, SiftError> {
    let account = account_id.to_string();
    let prior = prior.clone();
    db.read(move |c| {
        type Diff = (Vec<String>, Vec<String>);
        let mut groups: std::collections::BTreeMap<Diff, Vec<PriorMessage>> = Default::default();
        for msg in &prior.messages {
            let raw: Option<String> = c
                .query_row(
                    "SELECT label_ids FROM messages WHERE account_id=? AND id=?",
                    rusqlite::params![account, msg.id],
                    |r| r.get(0),
                )
                .ok();
            let Some(raw) = raw else { continue };
            let current: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
            let (mut add, mut remove) = (vec![], vec![]);
            for touched in &prior.touched {
                let label = current_label_id(c, &account, touched)?;
                let had = msg.labels.contains(&label);
                let has = current.contains(&label);
                // A label that is not on the server yet has an id nobody else
                // knows: its name is looked up again when it is.
                let label = match label.starts_with("sift-local:") {
                    true => touched.clone(),
                    false => label,
                };
                if had && !has {
                    add.push(label);
                } else if !had && has {
                    remove.push(label);
                }
            }
            if add.is_empty() && remove.is_empty() {
                continue;
            }
            // The inverse's own previous state is the *current* one, so the
            // compensation is itself accurately undoable.
            groups.entry((add, remove)).or_default().push(PriorMessage {
                id: msg.id.clone(),
                thread: msg.thread.clone(),
                labels: current,
                unread: false,
                starred: false,
            });
        }
        Ok(groups
            .into_iter()
            .map(|((add, remove), messages)| {
                let ids: Vec<&String> = messages.iter().map(|m| &m.id).collect();
                let payload =
                    serde_json::json!({"ids": ids, "add": add, "remove": remove}).to_string();
                let previous = PreviousState {
                    touched: prior.touched.clone(),
                    messages,
                };
                (payload, previous.to_json())
            })
            .collect())
    })
    .await
    .map_err(db_error)
}

/// Apply a `modify_labels` payload to the local rows (used for the optimistic
/// half of a compensation, in the same transaction as its enqueue).
fn apply_payload_locally(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    payload: &str,
) -> anyhow::Result<()> {
    let v: serde_json::Value = serde_json::from_str(payload).unwrap_or_default();
    let ids: Vec<String> = serde_json::from_value(v["ids"].clone()).unwrap_or_default();
    let add: Vec<String> = serde_json::from_value(v["add"].clone()).unwrap_or_default();
    let remove: Vec<String> = serde_json::from_value(v["remove"].clone()).unwrap_or_default();
    let mut threads: Vec<String> = vec![];
    for id in &ids {
        apply_diff_conn(tx, account_id, id, &add, &remove)?;
        if let Some(thread) = thread_of(tx, account_id, id)? {
            threads.push(thread);
        }
    }
    threads.sort();
    threads.dedup();
    for thread in &threads {
        crate::db::threads::recompute_thread_conn(tx, account_id, thread)?;
    }
    Ok(())
}

/// Permanent deletion (P6.4).
///
/// The immutable identity list — every targeted message, its original
/// location and the UIDVALIDITY epoch that location belonged to — is queued
/// *before* the display rows go away. Removing the rows first is exactly how
/// the old implementation lost the remote ids and turned the deletion into a
/// no-op.
async fn delete_forever(
    db: &Db,
    gesture_id: &str,
    targets: &[GestureTarget],
) -> Result<(GestureOutcome, Vec<GestureFailure>), SiftError> {
    let mut accounts: Vec<String> = targets.iter().map(|t| t.account_id.clone()).collect();
    accounts.sort();
    accounts.dedup();
    let mut outcome = GestureOutcome::default();
    let mut failures: Vec<GestureFailure> = vec![];
    for account_id in accounts {
        let scoped: Vec<GestureTarget> = targets
            .iter()
            .filter(|t| t.account_id == account_id)
            .cloned()
            .collect();
        let account = account_id.clone();
        let group = gesture_id.to_string();
        let result = db
            .write_tx(move |tx| delete_forever_account(tx, &account, &scoped, &group))
            .await;
        match result {
            Ok((op_id, thread_ids)) => {
                outcome.thread_ids.extend(thread_ids);
                if let Some(id) = op_id {
                    if let Some(op) = db.outbox_get(id).await.map_err(db_error)? {
                        outcome.operations.push(op);
                    }
                }
            }
            Err(e) => {
                let message = e.to_string();
                let code = if message.contains("not in Trash or Spam") {
                    "not_in_trash".into()
                } else {
                    "db".into()
                };
                failures.push(GestureFailure {
                    account_id,
                    code,
                    message,
                });
            }
        }
    }
    Ok((outcome, failures))
}

/// One message's immutable identity for a permanent deletion (P6.4). The
/// operation owns these, which is why the display rows may only disappear
/// after they are written.
struct DeleteIdentity {
    value: serde_json::Value,
    thread_id: String,
    cache_path: Option<String>,
}

fn delete_identities(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    targets: &[(String, String)],
) -> anyhow::Result<Vec<DeleteIdentity>> {
    let mut out: Vec<DeleteIdentity> = Vec::with_capacity(targets.len());
    for (id, thread_id) in targets {
        out.push(delete_identity(tx, account_id, id, thread_id)?);
    }
    Ok(out)
}

fn delete_identity(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    id: &str,
    thread_id: &str,
) -> anyhow::Result<DeleteIdentity> {
    let labels: Vec<String> = tx
        .query_row(
            "SELECT label_ids FROM messages WHERE account_id=? AND id=?",
            rusqlite::params![account_id, id],
            |r| r.get::<_, String>(0),
        )
        .map(|s| serde_json::from_str(&s).unwrap_or_default())
        .unwrap_or_default();
    // Membership is validated per message: a thread can hold one
    // message in Trash and another in the inbox.
    if !labels.iter().any(|l| l == "TRASH" || l == "SPAM") {
        anyhow::bail!("a message is not in Trash or Spam");
    }
    let rfc: Option<String> = tx
        .query_row(
            "SELECT rfc_message_id FROM messages WHERE account_id=? AND id=?",
            rusqlite::params![account_id, id],
            |r| r.get(0),
        )
        .unwrap_or(None);
    let cache_path: Option<String> = tx
        .query_row(
            "SELECT local_path FROM attachments WHERE account_id=? AND message_id=? \
             AND local_path IS NOT NULL LIMIT 1",
            rusqlite::params![account_id, id],
            |r| r.get(0),
        )
        .ok();
    // Original location and epoch, preferred Trash > Junk > anywhere.
    // These are hints: the provider re-resolves unless the epoch still
    // matches, so a stale UID can never address another message.
    let loc: Option<(String, i64, i64)> = tx
        .query_row(
            "SELECT u.role, u.uid, f.uidvalidity FROM imap_uids u \
             JOIN imap_folders f ON f.account_id=u.account_id AND f.role=u.role \
             WHERE u.account_id=? AND u.message_id=? \
             ORDER BY CASE u.role WHEN 'trash' THEN 0 WHEN 'junk' THEN 1 ELSE 2 END \
             LIMIT 1",
            rusqlite::params![account_id, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let (role, uid, uidvalidity) = match loc {
        Some((role, uid, epoch)) => (
            serde_json::Value::String(role),
            serde_json::Value::from(uid),
            serde_json::Value::from(epoch),
        ),
        None => (
            serde_json::Value::Null,
            serde_json::Value::Null,
            serde_json::Value::Null,
        ),
    };
    Ok(DeleteIdentity {
        value: serde_json::json!({
            "id": id,
            "rfcMessageId": rfc,
            "role": role,
            "uid": uid,
            "uidvalidity": uidvalidity,
        }),
        thread_id: thread_id.to_string(),
        cache_path,
    })
}

/// Write the delete operation(s) and then remove the display rows.
///
/// The identities are chunked: a Trash with thousands of messages becomes
/// several bounded operations, each naming the exact messages it deletes.
/// That is the difference between this and a blind `EXPUNGE`, and it is what
/// makes a failed or uncertain deletion recoverable.
fn enqueue_deletions(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    identities: &[DeleteIdentity],
) -> anyhow::Result<Option<i64>> {
    if identities.is_empty() {
        return Ok(None);
    }
    let mut first: Option<i64> = None;
    for chunk in identities.chunks(EMPTY_TRASH_CHUNK) {
        let messages: Vec<serde_json::Value> = chunk.iter().map(|i| i.value.clone()).collect();
        let cache_paths: Vec<String> = chunk.iter().filter_map(|i| i.cache_path.clone()).collect();
        let payload = serde_json::json!({
            "messages": messages,
            "cachePaths": cache_paths,
        })
        .to_string();
        let queued = NewOp {
            account_id: account_id.to_string(),
            kind: "delete".into(),
            payload,
            undo_group: None, // a confirmed permanent deletion promises no undo
            not_before: 0,
            summary_action: Some("Deleting permanently".into()),
            summary_subject: Some(format!("{} messages", messages.len())),
            ..Default::default()
        };
        let id = crate::db::outbox::insert_op(tx, &queued)?.id;
        if first.is_none() {
            first = Some(id);
        }
    }
    // Only now are the display rows removed: the operations own the identities.
    let mut touched: Vec<(String, String)> = Vec::new();
    for i in identities {
        let id = i.value["id"].as_str().unwrap_or_default();
        // What the tabs and the search know of it goes too.
        for sql in [
            "DELETE FROM messages_fts WHERE rowid IN (SELECT id FROM fts_rows WHERE account_id=? AND message_id=?)",
            "DELETE FROM fts_rows WHERE account_id=? AND message_id=?",
            "DELETE FROM messages WHERE account_id=? AND id=?",
        ] {
            tx.execute(sql, rusqlite::params![account_id, id])?;
        }
        if !touched.iter().any(|(_, t)| t == &i.thread_id) {
            touched.push((account_id.to_string(), i.thread_id.clone()));
        }
    }
    for (account, thread) in touched {
        crate::db::threads::recompute_thread_conn(tx, &account, &thread)?;
    }
    Ok(first)
}

fn delete_forever_account(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    targets: &[GestureTarget],
    _gesture_id: &str,
) -> anyhow::Result<(Option<i64>, Vec<String>)> {
    let mut wanted: Vec<(String, String)> = vec![];
    let mut thread_ids: Vec<String> = vec![];
    for target in targets {
        let ids = message_ids_conn(tx, account_id, &target.thread_id, MessageScope::All)?;
        if ids.is_empty() {
            continue;
        }
        thread_ids.push(target.thread_id.clone());
        for id in ids {
            wanted.push((id, target.thread_id.clone()));
        }
    }
    let identities = delete_identities(tx, account_id, &wanted)?;
    let op_id = enqueue_deletions(tx, account_id, &identities)?;
    Ok((op_id, thread_ids))
}

/// Empty Trash (P8.5).
///
/// The count is previewed first, then every message that is *actually* in
/// Trash is named explicitly in the queued operation. Messages outside Trash
/// are never included, and nothing here issues a folder-wide EXPUNGE.
pub const EMPTY_TRASH_CHUNK: usize = 500;

pub async fn empty_trash(
    db: &Db,
    gesture_id: &str,
    account_ids: &[String],
) -> Result<(GestureOutcome, Vec<GestureFailure>), SiftError> {
    let mut outcome = GestureOutcome::default();
    let mut failures: Vec<GestureFailure> = vec![];
    for account_id in account_ids {
        let account = account_id.clone();
        let group = gesture_id.to_string();
        let result = db
            .write_tx(move |tx| empty_trash_account(tx, &account, &group))
            .await;
        match result {
            Ok((op_id, thread_ids)) => {
                outcome.thread_ids.extend(thread_ids);
                if let Some(id) = op_id {
                    if let Some(op) = db.outbox_get(id).await.map_err(db_error)? {
                        outcome.operations.push(op);
                    }
                }
            }
            Err(e) => failures.push(GestureFailure {
                account_id: account_id.clone(),
                code: "db".into(),
                message: e.to_string(),
            }),
        }
    }
    Ok((outcome, failures))
}

fn empty_trash_account(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
    _gesture_id: &str,
) -> anyhow::Result<(Option<i64>, Vec<String>)> {
    let wanted = trash_message_ids(tx, account_id)?;
    let thread_ids: Vec<String> = {
        let mut t: Vec<String> = wanted.iter().map(|(_, thread)| thread.clone()).collect();
        t.sort();
        t.dedup();
        t
    };
    let identities = delete_identities(tx, account_id, &wanted)?;
    let op_id = enqueue_deletions(tx, account_id, &identities)?;
    Ok((op_id, thread_ids))
}

/// Every message that is genuinely in Trash for one account, with its thread.
/// Membership is read from `message_labels`, not from a thread flag, so a
/// partially trashed thread can never be expanded beyond what is in Trash.
pub(crate) fn trash_message_ids(
    tx: &rusqlite::Transaction<'_>,
    account_id: &str,
) -> anyhow::Result<Vec<(String, String)>> {
    let mut s = tx.prepare(
        "SELECT m.id, m.thread_id FROM messages m          JOIN message_labels ml ON ml.account_id=m.account_id AND ml.message_id=m.id          WHERE m.account_id=? AND ml.label_id='TRASH' AND m.is_draft=0          ORDER BY m.internal_date, m.id",
    )?;
    let rows = s
        .query_map(rusqlite::params![account_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<Vec<(String, String)>, _>>()?;
    Ok(rows)
}

/// Remove the cached attachment files of a completed permanent deletion.
///
/// They were kept until the server acknowledged (P6.4): a failed or uncertain
/// deletion must stay recoverable, and the files are part of that.
pub async fn cleanup_deleted_cache(db: &Db, paths: &[String]) {
    for path in paths {
        let owned = path.clone();
        let referenced = db
            .read(move |c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM attachments WHERE local_path=?",
                    rusqlite::params![owned],
                    |r| r.get::<_, i64>(0),
                )?)
            })
            .await
            .unwrap_or(1);
        if referenced == 0 {
            let _ = tokio::fs::remove_file(path).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::messages::MsgUpsert;
    use crate::dto::ActionKind;

    async fn seed(db: &Db, account: &str, thread: &str, ids: &[(&str, bool)]) {
        for (id, in_inbox) in ids {
            db.messages_upsert(MsgUpsert {
                id: (*id).to_string(),
                account_id: account.to_string(),
                thread_id: thread.to_string(),
                internal_date: 1,
                subject: "s".into(),
                is_unread: true,
                label_ids: if *in_inbox {
                    vec!["INBOX".into(), "UNREAD".into()]
                } else {
                    vec!["UNREAD".into()]
                },
                ..Default::default()
            })
            .await
            .unwrap();
        }
    }

    /// “Label them and archive them” is one thing to the user, so one undo
    /// brings back what was there before the first step.
    #[tokio::test]
    async fn several_steps_of_one_gesture_are_undone_together() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let acc = db.new_account("a@x.com", None, None).await.unwrap();
        seed(&db, &acc.id, "t1", &[("m1", true)]).await;
        let targets = [GestureTarget {
            account_id: acc.id.clone(),
            thread_id: "t1".into(),
        }];
        let label = ActionKind::AddLabel {
            label_id: "L1".into(),
        };
        // Two of them take the message out of the inbox.
        for step in [label, ActionKind::Archive, ActionKind::Trash] {
            apply_gesture(&db, "g1", &targets, &step).await.unwrap();
        }
        let labels = || {
            db.read(|c| {
                let mut s = c.prepare(
                    "SELECT label_id FROM message_labels WHERE message_id='m1' ORDER BY label_id",
                )?;
                let rows = s.query_map([], |r| r.get::<_, String>(0))?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            })
        };
        assert_eq!(labels().await.unwrap(), ["L1", "TRASH", "UNREAD"]);
        undo_gesture(&db, "g1").await.unwrap();
        assert_eq!(labels().await.unwrap(), ["INBOX", "UNREAD"]);
    }

    /// After Gmail has applied it too, each message gets back what it had.
    #[tokio::test]
    async fn undoing_a_finished_trash_keeps_archived_mail_archived() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let acc = db.new_account("a@x.com", None, None).await.unwrap();
        seed(&db, &acc.id, "t1", &[("m1", true), ("m2", false)]).await;
        let targets = [GestureTarget {
            account_id: acc.id.clone(),
            thread_id: "t1".into(),
        }];
        apply_gesture(&db, "g1", &targets, &ActionKind::Trash)
            .await
            .unwrap();
        db.write(|c| {
            c.execute("UPDATE outbox_ops SET state='done'", [])?;
            Ok(())
        })
        .await
        .unwrap();
        let (operations, failures) = undo_gesture(&db, "g1").await.unwrap();
        assert!(failures.is_empty());
        assert_eq!(operations.len(), 2, "Gmail is told the same");
        let labels = db
            .read(|c| {
                let mut s = c.prepare("SELECT id, label_ids FROM messages ORDER BY id")?;
                let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok(rows.collect::<rusqlite::Result<Vec<(String, String)>>>()?)
            })
            .await
            .unwrap();
        assert!(labels[0].1.contains("INBOX"), "{labels:?}");
        assert!(!labels[1].1.contains("INBOX"), "{labels:?}");
        assert!(
            !labels.iter().any(|(_, l)| l.contains("TRASH")),
            "{labels:?}"
        );
    }

    #[tokio::test]
    async fn p6_3_mixed_previous_state_is_restored_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let acc = db.new_account("a@x.com", None, None).await.unwrap();
        seed(
            &db,
            &acc.id,
            "t1",
            &[("m1", true), ("m2", false), ("m3", true)],
        )
        .await;
        let targets = vec![GestureTarget {
            account_id: acc.id.clone(),
            thread_id: "t1".into(),
        }];
        let (outcome, failures) = apply_gesture(&db, "g1", &targets, &ActionKind::Archive)
            .await
            .unwrap();
        assert!(failures.is_empty());
        assert_eq!(outcome.operations.len(), 1);
        // Only the two messages that were in the inbox were changed.
        let payload = outcome.operations[0].payload_value();
        let ids: Vec<String> = serde_json::from_value(payload["ids"].clone()).unwrap();
        assert_eq!(ids.len(), 2);
        assert!(
            !ids.contains(&"m2".to_string()),
            "already archived: no change"
        );

        let (_, failures) = undo_gesture(&db, "g1").await.unwrap();
        assert!(failures.is_empty());
        let labels: String = db
            .read({
                let a = acc.id.clone();
                move |c| {
                    Ok(c.query_row(
                        "SELECT label_ids FROM messages WHERE account_id=? AND id='m1'",
                        rusqlite::params![a],
                        |r| r.get(0),
                    )?)
                }
            })
            .await
            .unwrap();
        let labels: Vec<String> = serde_json::from_str(&labels).unwrap();
        assert!(
            labels.contains(&"INBOX".to_string()),
            "prior state restored"
        );
        // m2 was untouched by the gesture and stays untouched by the undo.
        let labels: String = db
            .read({
                let a = acc.id.clone();
                move |c| {
                    Ok(c.query_row(
                        "SELECT label_ids FROM messages WHERE account_id=? AND id='m2'",
                        rusqlite::params![a],
                        |r| r.get(0),
                    )?)
                }
            })
            .await
            .unwrap();
        assert!(!serde_json::from_str::<Vec<String>>(&labels)
            .unwrap()
            .contains(&"INBOX".to_string()));
    }

    #[tokio::test]
    async fn p6_4_permanent_delete_validates_each_message() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let acc = db.new_account("a@x.com", None, None).await.unwrap();
        seed(&db, &acc.id, "t1", &[("m1", true)]).await;
        let targets = vec![GestureTarget {
            account_id: acc.id.clone(),
            thread_id: "t1".into(),
        }];
        let (_, failures) = apply_gesture(&db, "g2", &targets, &ActionKind::DeleteForever)
            .await
            .unwrap();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].code, "not_in_trash");
        // Nothing was removed locally.
        let count: i64 = db
            .read({
                let a = acc.id.clone();
                move |c| {
                    Ok(c.query_row(
                        "SELECT count(*) FROM messages WHERE account_id=?",
                        rusqlite::params![a],
                        |r| r.get(0),
                    )?)
                }
            })
            .await
            .unwrap();
        assert_eq!(count, 1);
    }
}
