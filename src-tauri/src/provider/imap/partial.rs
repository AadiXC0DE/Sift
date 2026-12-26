//! IMAP incremental sync (Phase 11 task 7): per folder - new messages by
//! UIDNEXT, flag/label deltas by CHANGEDSINCE (newest-2000 diff without
//! CONDSTORE, which Gmail always advertises), deletions by UID-set diff,
//! UIDVALIDITY mismatch → NeedsFull. A quiet poll is one SELECT plus one
//! CHANGEDSINCE fetch.
//!
//! P4.5 hardens the cursor: the new-message interval is resolved with one
//! `UID SEARCH UID <from>:*` (a UIDNEXT jump of a billion with two new
//! messages stays two rows), each batch of at most 500 real UIDs commits its
//! messages, attachment metadata, UID map and folder checkpoint in a single
//! transaction, and Trash/Junk departures take their labels from the server's
//! current \All state instead of inferring INBOX from All Mail membership.
//!
//! What a tick stores as "seen up to here" is what the server said when the
//! tick began. Mail and changes from while it ran are above that and are found
//! by the next one.
use super::{
    conn::ImapPool,
    folders::SYNCED,
    message::{self, MetaItem, Rows},
};
use crate::db::imap::FolderCursor;
use crate::dto::SyncStatus;
use crate::errors::SiftError;
use crate::provider::{Cursor, MetadataBatch, PartialOutcome, SyncSink};
use std::collections::{HashMap, HashSet};

use super::proto::FetchAttr;

const ROLLING_SCAN_UIDS: usize = 2_000;
const FULL_SCAN_INTERVAL_MS: i64 = 6 * 3_600_000;
/// Metadata FETCH width per committed batch (P4.5). Bounded so one batch's
/// transaction stays small and a failure retries a bounded amount of work.
const META_BATCH: usize = 500;
/// The same for flags and labels alone, which are short.
const STATE_BATCH: usize = 1_000;

/// Run one partial tick over the synced folders. `prev` holds the stored folder
/// cursors (one that is not in it is read from the store); `force_uid_diff` forces the UID-set reconciliation (every 10th
/// poll per spec - the caller owns the counter).
pub async fn run_partial_sync(
    pool: &ImapPool,
    sink: &dyn SyncSink,
    account_id: &str,
    folders: &super::folders::FolderMap,
    prev: &HashMap<String, FolderCursor>,
    force_uid_diff: bool,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<PartialOutcome, SiftError> {
    let mut changed: Vec<(String, String)> = vec![];
    let mut new_inbox: Vec<crate::provider::NewMail> = vec![];
    // Messages that left a folder, and where they were: resolved after the last
    // folder, when it is known whether they moved or vanished.
    let mut left: Vec<(&str, i64, String)> = vec![];
    let mut cursors: HashMap<String, FolderCursor> = HashMap::new();
    let db_err = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);

    for (role, folder_label) in SYNCED {
        if cancel.is_cancelled() {
            return Err(SiftError::app("cancelled", "partial sync cancelled", false));
        }
        let Some(name) = folders.name_for_role(role) else {
            continue;
        };
        let stored = match prev.get(role) {
            Some(cursor) => Some(cursor.clone()),
            None => sink
                .imap_get_folder(account_id, role)
                .await
                .map_err(db_err)?,
        };
        let pass = Pass {
            pool,
            sink,
            account_id,
            role,
            folder: name,
            folder_label,
            cancel,
        };
        let Some((cur, mut fc, mut fn_, missing)) =
            pass.run(stored.as_ref(), force_uid_diff).await?
        else {
            // UIDVALIDITY changed: stored UIDs are garbage, rebuild everything.
            return Ok(PartialOutcome::NeedsFull);
        };
        left.extend(missing.into_iter().map(|(uid, mid)| (role, uid, mid)));
        cursors.insert(role.into(), cur);
        changed.append(&mut fc);
        new_inbox.append(&mut fn_);
    }

    let gone: HashSet<(&str, i64)> = left.iter().map(|(role, uid, _)| (*role, *uid)).collect();
    for (role, _, mid) in &left {
        let message = crate::dto::MessageRef::new(account_id, mid);
        let Some(thread) = sink.message_thread(&message).await.map_err(db_err)? else {
            continue;
        };
        let holders: Vec<(String, i64)> = sink
            .uids_for_message(account_id, mid)
            .await
            .map_err(db_err)?
            .into_iter()
            .filter(|(r, uid)| !gone.contains(&(r.as_str(), *uid)))
            .collect();
        let holds = |role: &str| holders.iter().find(|(r, _)| r == role).map(|(_, uid)| *uid);
        // What it lost by leaving, unless it is there again under a new UID.
        let old = SYNCED
            .iter()
            .find(|(r, _)| r == role)
            .and_then(|(_, label)| *label)
            .filter(|_| holds(role).is_none());
        if holders.is_empty() {
            // Deleted forever: drop the row.
            sink.delete_message(&message, &thread)
                .await
                .map_err(db_err)?;
            changed.push((account_id.to_string(), thread));
            continue;
        }
        let (add, remove): (&[&str], Vec<&str>) = if holds("trash").is_some() {
            (&["TRASH"], vec!["INBOX", "SPAM"])
        } else if holds("junk").is_some() {
            (&["SPAM"], vec!["INBOX", "TRASH"])
        } else {
            // P4.5: a departure says nothing about where the message landed.
            // All Mail holds archived mail too, so INBOX must come from the
            // server's authoritative labels, never from membership in \All.
            if let (Some(uid), Some(old), Some(all)) =
                (holds("all"), old, folders.name_for_role("all"))
            {
                if let Some(mut labels) = authoritative_labels(pool, all, uid, cancel).await? {
                    labels.retain(|l| l != old);
                    if let Some(tid) = apply_mapped_state(sink, account_id, mid, &labels).await? {
                        changed.push((account_id.to_string(), tid));
                    }
                    continue;
                }
            }
            // No longer locatable in \All: drop only the old membership
            // instead of guessing a destination.
            (&[], old.into_iter().collect())
        };
        if add.is_empty() && remove.is_empty() {
            continue;
        }
        let own = |labels: &[&str]| labels.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let (a, t) = sink
            .apply_label_change(&message, &own(add), &own(&remove))
            .await
            .map_err(db_err)?;
        changed.push((a, t));
    }
    // Forgotten last: a tick that was interrupted before this finds them gone
    // again, and does not leave mail behind that is on no server.
    for (role, _) in SYNCED {
        let uids: Vec<i64> = gone
            .iter()
            .filter(|(r, _)| *r == role)
            .map(|(_, u)| *u)
            .collect();
        sink.imap_delete_uids(account_id, role, &uids)
            .await
            .map_err(db_err)?;
    }

    // Refresh the portable cursor snapshot (also stamps last_sync_at).
    let ordered = SYNCED
        .iter()
        .filter_map(|(role, _)| cursors.remove(*role))
        .collect();
    let cursor = Cursor::Imap { folders: ordered };
    sink.set_history_id(account_id, &cursor.render())
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(PartialOutcome::Synced {
        changed_threads: changed,
        new_inbox,
    })
}

type FolderPass = (
    FolderCursor,
    Vec<(String, String)>,
    Vec<crate::provider::NewMail>,
    Vec<(i64, String)>,
);

/// One folder in one tick.
struct Pass<'a> {
    pool: &'a ImapPool,
    sink: &'a dyn SyncSink,
    account_id: &'a str,
    role: &'a str,
    folder: &'a str,
    /// What being in this folder means for a message's labels.
    folder_label: Option<&'a str>,
    cancel: &'a tokio_util::sync::CancellationToken,
}

impl Pass<'_> {
    /// Sync the folder. Returns None on UIDVALIDITY mismatch (caller →
    /// NeedsFull). What to do about messages that left the folder is decided by
    /// the caller, which sees all folders.
    async fn run(
        &self,
        prev: Option<&FolderCursor>,
        force_uid_diff: bool,
    ) -> Result<Option<FolderPass>, SiftError> {
        let Pass {
            pool,
            sink,
            account_id,
            role,
            folder,
            cancel,
            ..
        } = *self;
        let mut changed = vec![];
        let mut new_inbox = vec![];
        let mut missing: Vec<(i64, String)> = vec![];
        let db_err = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
        let caps = pool.caps().await;

        // SELECT inside the lease; the lease is released only after the values
        // it reported have been used (P4.3).
        let info = {
            let w = pool.with_selected_worker(folder, true, cancel).await?;
            w.info().clone()
        };
        if let Some(p) = prev {
            if p.uidvalidity != info.uidvalidity as i64 {
                return Ok(None);
            }
        }
        let prev_uidnext = prev.map(|p| p.uidnext).unwrap_or(1);
        let prev_modseq = prev.and_then(|p| p.highestmodseq);
        // The MODSEQ only moves at the end: a tick that stops half way has not
        // applied the changes up to it.
        let mut cur = FolderCursor {
            role: role.into(),
            name: folder.into(),
            uidvalidity: info.uidvalidity as i64,
            uidnext: info.uidnext as i64,
            highestmodseq: prev_modseq,
            exists_count: info.exists as i64,
            last_full_scan: prev.and_then(|p| p.last_full_scan),
        };

        // Stored map: uid -> message hex.
        let stored: HashMap<i64, String> = sink
            .imap_uid_map(account_id, role)
            .await
            .map_err(db_err)?
            .into_iter()
            .collect();

        // --- new messages --------------------------------------------------
        // `committed_uidnext` only advances after a batch is durably
        // committed, so a failed batch keeps the checkpoint before it and is
        // retried (P4.5).
        let mut committed_uidnext = prev_uidnext;
        let mut batch_error: Option<String> = None;
        if info.uidnext as i64 > committed_uidnext {
            let from = committed_uidnext.max(1) as u32;
            // The ACTUAL UIDs at or above the checkpoint: one SEARCH, bounded
            // by the number of new messages, never by the gap in UID space.
            let new_uids: Vec<u32> = {
                let mut w = pool.with_selected_worker(folder, true, cancel).await?;
                w.conn().uid_search_range(from, None).await?
            }
            .into_iter()
            // A UID already in the map was committed (message row and UID row
            // share one transaction); only unknown UIDs are new work.
            .filter(|u| !stored.contains_key(&(*u as i64)))
            .collect();
            for chunk in new_uids.chunks(META_BATCH) {
                let last_uid = chunk.last().copied().unwrap_or(from);
                let mut checkpoint = cur.clone();
                checkpoint.uidnext = last_uid as i64 + 1;
                match self.store(chunk, checkpoint).await? {
                    Ok(messages) => {
                        committed_uidnext = last_uid as i64 + 1;
                        for m in messages {
                            changed.push((account_id.to_string(), m.thread_id.clone()));
                            let in_inbox = m.label_ids.iter().any(|l| l == "INBOX");
                            if role == "all" && in_inbox && m.is_unread {
                                new_inbox.push(crate::provider::NewMail {
                                    account_id: account_id.to_string(),
                                    thread_id: m.thread_id,
                                    message_id: m.id,
                                    from: m.from_name.or(m.from_email).unwrap_or_default(),
                                    subject: m.subject,
                                });
                            }
                        }
                    }
                    Err(e) => {
                        // Nothing from this batch was written: keep the
                        // checkpoint before it, record a recoverable error and
                        // stop scanning further (later batches must not be
                        // committed ahead of it).
                        batch_error = Some(e.to_string());
                        break;
                    }
                }
            }
        }
        if let Some(err) = &batch_error {
            log::warn!(target: "sift::imap", "partial batch failed for {role}: {err}");
            let detail = format!("{role} batch at uid {committed_uidnext}: {err}");
            let _ = sink.log_sync(account_id, "partial-error", &detail).await;
            sink.progress(SyncStatus {
                account_id: account_id.to_string(),
                phase: "error".into(),
                done: 0,
                total: 0,
                total_known: true,
                last_error: Some(err.clone()),
            });
        }
        // Everything below this was listed, by this tick or an earlier one.
        let seen_below = match batch_error {
            Some(_) => committed_uidnext,
            None => committed_uidnext.max(info.uidnext as i64),
        };

        // --- flag/label deltas ---------------------------------------------
        match (prev_modseq, info.highestmodseq) {
            (Some(since), _) if caps.condstore => {
                let deltas = {
                    let mut w = pool.with_selected_worker(folder, true, cancel).await?;
                    w.conn().uid_fetch_changed(since.max(0) as u64).await?
                };
                self.apply_state(&deltas, &stored, &mut changed).await?;
            }
            // No MODSEQ to compare with: every stored message is compared once.
            // Migration 0025 asks for this, because older versions could miss
            // a change and stored label names Sift could not match.
            (None, Some(_)) if caps.condstore => {
                let uids: Vec<u32> = stored.keys().map(|u| *u as u32).collect();
                self.compare_state(uids, &stored, &mut changed).await?;
            }
            // Fallback (never expected on Gmail): newest-2000 flag compare.
            _ => {
                let mut newest: Vec<u32> = {
                    let mut w = pool.with_selected_worker(folder, true, cancel).await?;
                    w.conn().uid_search_all().await?
                };
                newest.sort_unstable_by(|a, b| b.cmp(a));
                newest.truncate(ROLLING_SCAN_UIDS);
                self.compare_state(newest, &stored, &mut changed).await?;
            }
        }

        // --- what the folder holds -----------------------------------------
        // The two sides are compared when the number of messages differs and
        // the folder is not simply as the last tick left it, and now and then
        // in any case.
        let stored_now: HashMap<i64, String> = sink
            .imap_uid_map(account_id, role)
            .await
            .map_err(db_err)?
            .into_iter()
            .collect();
        let moved = prev.is_none_or(|p| {
            p.exists_count != info.exists as i64 || p.uidnext != info.uidnext as i64
        });
        let need_diff = force_uid_diff
            || (moved && info.exists as usize != stored_now.len())
            || cur
                .last_full_scan
                .map(|t| crate::db::now_ms() - t > FULL_SCAN_INTERVAL_MS)
                .unwrap_or(true);
        if need_diff {
            let server: HashSet<i64> = {
                let mut w = pool.with_selected_worker(folder, true, cancel).await?;
                w.conn()
                    .uid_search_all()
                    .await?
                    .into_iter()
                    .map(|u| u as i64)
                    .collect()
            };
            missing.extend(
                stored_now
                    .iter()
                    .filter(|(uid, _)| !server.contains(uid))
                    .map(|(uid, mid)| (*uid, mid.clone())),
            );
            // Messages below the checkpoint that were never stored. Versions
            // before 2.2 skipped mail that came in while they were syncing.
            // Mail the user deleted for good is on the server until the queue
            // got there, and is not stored again.
            let mut skipped: Vec<u32> = server
                .iter()
                .filter(|uid| **uid < seen_below && !stored_now.contains_key(uid))
                .map(|uid| *uid as u32)
                .collect();
            skipped.sort_unstable_by(|a, b| b.cmp(a));
            for chunk in skipped.chunks(META_BATCH) {
                let mut checkpoint = cur.clone();
                checkpoint.uidnext = seen_below;
                match self.store(chunk, checkpoint).await? {
                    Ok(messages) => changed.extend(
                        messages
                            .into_iter()
                            .map(|m| (account_id.to_string(), m.thread_id)),
                    ),
                    Err(e) => {
                        log::warn!(target: "sift::imap", "skipped mail not stored for {role}: {e}");
                        break;
                    }
                }
            }
            cur.last_full_scan = Some(crate::db::now_ms());
        }

        // --- persist cursor ------------------------------------------------
        cur.uidnext = seen_below;
        cur.highestmodseq = info.highestmodseq.map(|v| v as i64);
        sink.imap_set_folder(account_id, &cur)
            .await
            .map_err(db_err)?;
        Ok(Some((cur, changed, new_inbox, missing)))
    }

    /// Fetch and store one chunk of messages. The outer error is the
    /// connection's; the inner one means that the database wrote nothing.
    async fn store(
        &self,
        chunk: &[u32],
        checkpoint: FolderCursor,
    ) -> Result<anyhow::Result<Vec<crate::db::messages::MsgUpsert>>, SiftError> {
        if self.cancel.is_cancelled() {
            return Err(SiftError::app("cancelled", "partial sync cancelled", false));
        }
        let items: Vec<MetaItem> = {
            let mut w = self
                .pool
                .with_selected_worker(self.folder, true, self.cancel)
                .await?;
            message::fetch_meta(w.conn(), chunk).await?
        };
        let deleted = self
            .sink
            .queued_deletes(self.account_id)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        let items: Vec<MetaItem> = items
            .into_iter()
            .filter(|i| !(i.meta.msgid).is_some_and(|id| deleted.contains(&format!("{id:x}"))))
            .collect();
        let rows = Rows::read(self.sink, self.account_id, &items, self.folder_label).await?;
        let thread_ids = rows.thread_ids();
        let batch = MetadataBatch {
            account_id: self.account_id.to_string(),
            cursor: checkpoint,
            messages: rows.messages,
            attachments: rows.attachments,
            uid_pairs: rows.uid_pairs,
        };
        if let Err(e) = self.sink.commit_metadata_batch(&batch).await {
            return Ok(Err(e));
        }
        // Snippets after the commit: the network read may never sit inside the
        // batch transaction.
        message::fetch_snippet_groups(
            self.pool,
            self.folder,
            self.account_id,
            self.sink,
            &rows.snippets,
            self.cancel,
        )
        .await;
        self.sink.threads_changed(self.account_id, &thread_ids);
        Ok(Ok(batch.messages))
    }

    /// Fetch the flags and labels of these messages and apply them.
    async fn compare_state(
        &self,
        mut uids: Vec<u32>,
        stored: &HashMap<i64, String>,
        changed: &mut Vec<(String, String)>,
    ) -> Result<(), SiftError> {
        uids.sort_unstable();
        let items = super::conn::FetchItems::new().uid().flags().gmail_labels();
        for chunk in uids.chunks(STATE_BATCH) {
            if self.cancel.is_cancelled() {
                return Err(SiftError::app("cancelled", "partial sync cancelled", false));
            }
            let rows = {
                let mut w = self
                    .pool
                    .with_selected_worker(self.folder, true, self.cancel)
                    .await?;
                w.conn()
                    .uid_fetch_items(&message::uid_set(chunk, chunk.len()), &items)
                    .await?
            };
            self.apply_state(&rows, stored, changed).await?;
        }
        Ok(())
    }

    /// Apply FETCH rows that carry flags and labels to the stored messages.
    async fn apply_state(
        &self,
        rows: &[(u32, Vec<FetchAttr>)],
        stored: &HashMap<i64, String>,
        changed: &mut Vec<(String, String)>,
    ) -> Result<(), SiftError> {
        for (_seq, attrs) in rows {
            let uid = attrs.iter().find_map(|a| match a {
                FetchAttr::Uid(u) => Some(*u as i64),
                _ => None,
            });
            let Some(mid) = uid.and_then(|u| stored.get(&u)) else {
                continue;
            };
            let Some(mut labels) = server_labels(attrs) else {
                continue;
            };
            if let Some(own) = self.folder_label {
                if !labels.iter().any(|l| l == own) {
                    labels.push(own.to_string());
                }
            }
            if let Some(tid) = apply_mapped_state(self.sink, self.account_id, mid, &labels).await? {
                changed.push((self.account_id.to_string(), tid));
            }
        }
        Ok(())
    }
}

/// The labels a FETCH row gives a message. A row that lacks the flags or the
/// labels says nothing about them.
fn server_labels(attrs: &[FetchAttr]) -> Option<Vec<String>> {
    let flags = attrs.iter().find_map(|a| match a {
        FetchAttr::Flags(f) => Some(f),
        _ => None,
    })?;
    let labels = attrs.iter().find_map(|a| match a {
        FetchAttr::GmailLabels(l) => Some(l),
        _ => None,
    })?;
    Some(message::map_labels(labels, flags).0)
}

/// Read the labels of these messages again and apply them: after a label
/// disappeared from the folder list, to see which messages really lost it.
pub(crate) async fn refresh_messages(
    pool: &ImapPool,
    sink: &dyn SyncSink,
    account_id: &str,
    all_folder: &str,
    message_ids: &HashSet<String>,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<Vec<(String, String)>, SiftError> {
    let stored: HashMap<i64, String> = sink
        .imap_uid_map(account_id, "all")
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?
        .into_iter()
        .filter(|(_, id)| message_ids.contains(id))
        .collect();
    let mut changed = vec![];
    let pass = Pass {
        pool,
        sink,
        account_id,
        role: "all",
        folder: all_folder,
        folder_label: None,
        cancel,
    };
    let uids = stored.keys().map(|u| *u as u32).collect();
    pass.compare_state(uids, &stored, &mut changed).await?;
    Ok(changed)
}

/// Authoritative label set for a message, read from its current \All locator
/// (P4.5).
///
/// Returns `None` when the message is no longer in \All (deleted, or still
/// moving): the caller then changes only the stale membership instead of
/// guessing a destination.
async fn authoritative_labels(
    pool: &ImapPool,
    all_folder: &str,
    uid: i64,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<Option<Vec<String>>, SiftError> {
    let items = super::conn::FetchItems::new().uid().gmail_labels().flags();
    let rows = {
        let mut w = pool.with_selected_worker(all_folder, true, cancel).await?;
        w.conn().uid_fetch_items(&uid.to_string(), &items).await?
    };
    for (_seq, attrs) in rows {
        let row_uid = attrs.iter().find_map(|a| match a {
            FetchAttr::Uid(u) => Some(*u as i64),
            _ => None,
        });
        if row_uid != Some(uid) {
            continue;
        }
        return Ok(server_labels(&attrs));
    }
    Ok(None)
}

/// Diff helper: returns the thread id when the row changed.
///
/// The server snapshot is a *base*: local label intents the outbox still owes
/// the server are re-applied over it in queue order (P4.5), so an old snapshot
/// can never undo a change that is queued but not yet acknowledged.
async fn apply_mapped_state(
    sink: &dyn SyncSink,
    account_id: &str,
    mid: &str,
    mapped: &[String],
) -> Result<Option<String>, SiftError> {
    let db_err = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    let cur: HashSet<String> = sink
        .message_labels(&crate::dto::MessageRef::new(account_id, mid))
        .await
        .map_err(db_err)?
        .into_iter()
        .collect();
    let mut want: HashSet<String> =
        message::with_queued_changes(sink, account_id, mid, mapped.to_vec())
            .await?
            .into_iter()
            .collect();
    // A label that waits to be created exists only here; Gmail cannot name it.
    want.extend(cur.iter().filter(|l| l.starts_with("sift-local:")).cloned());
    if cur == want {
        return Ok(None);
    }
    let message = crate::dto::MessageRef::new(account_id, mid);
    if sink
        .message_thread(&message)
        .await
        .map_err(db_err)?
        .is_none()
    {
        // Deleted here for good; Gmail is told about it by the queue.
        return Ok(None);
    }
    let add: Vec<String> = want.difference(&cur).cloned().collect();
    let remove: Vec<String> = cur.difference(&want).cloned().collect();
    let (_, tid) = sink
        .apply_label_change(&message, &add, &remove)
        .await
        .map_err(db_err)?;
    Ok(Some(tid))
}
