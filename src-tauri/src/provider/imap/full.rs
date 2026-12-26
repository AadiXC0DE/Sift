//! IMAP full sync (Phase 11 task 6): newest-first metadata from `\All`
//! (+ `\Trash`/`\Junk`/`\Drafts` for those views), snippet pass for the newest 5,000,
//! progressive `store:threads` per 500-UID chunk. Idempotent: stored UIDs are
//! diffed, so a restart resumes without re-fetching.
use super::{
    conn::ImapPool,
    folders::{FolderMap, SYNCED},
    message::{self, MetaItem, Rows},
};
use crate::db::imap::FolderCursor;
use crate::errors::SiftError;
use crate::provider::{Cursor, MetadataBatch, SyncSink};
use std::collections::HashSet;

const CHUNK: usize = 500;
const SNIPPET_BUDGET: usize = 5_000;

pub async fn run_full_sync(
    pool: &ImapPool,
    sink: &dyn SyncSink,
    account_id: &str,
    folders: &FolderMap,
    cancel: tokio_util::sync::CancellationToken,
) -> Result<Cursor, SiftError> {
    // System labels keep their REST ids: every sidebar query works unchanged.
    let db_err = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    sink.upsert_labels(&super::provider::sys_labels(account_id))
        .await
        .map_err(db_err)?;
    sink.imap_sync_labels(account_id, &folders.user)
        .await
        .map_err(db_err)?;
    sink.progress(crate::dto::SyncStatus {
        account_id: account_id.into(),
        phase: "listing".into(),
        done: 0,
        total: 0,
        total_known: false,
        last_error: None,
    });

    let mut cursors = vec![];
    // Messages known from a folder that Gmail has numbered anew since.
    let mut forgotten: Vec<String> = vec![];
    for (role, label) in SYNCED {
        if cancel.is_cancelled() {
            return Err(SiftError::app("cancelled", "full sync cancelled", false));
        }
        let name = folders.name_for_role(role).ok_or_else(|| {
            SiftError::app("imap_protocol", format!("no folder for {role}"), true)
        })?;
        let cur = sync_folder(
            pool,
            sink,
            account_id,
            role,
            name,
            label,
            &mut forgotten,
            &cancel,
        )
        .await?;
        cursors.push(cur);
    }
    // Their numbers could not be compared, so what was deleted in the meantime
    // shows only now: it is in no folder any more.
    for id in forgotten {
        let message = crate::dto::MessageRef::new(account_id, &id);
        let holders = sink
            .uids_for_message(account_id, &id)
            .await
            .map_err(db_err)?;
        if !holders.is_empty() {
            continue;
        }
        if let Some(thread) = sink.message_thread(&message).await.map_err(db_err)? {
            sink.delete_message(&message, &thread)
                .await
                .map_err(db_err)?;
        }
    }
    sink.set_sync_state(account_id, "partial")
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    sink.log_sync(account_id, "full", "done")
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    let cursor = Cursor::Imap { folders: cursors };
    sink.set_history_id(account_id, &cursor.render())
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(cursor)
}

#[allow(clippy::too_many_arguments)]
async fn sync_folder(
    pool: &ImapPool,
    sink: &dyn SyncSink,
    account_id: &str,
    role: &str,
    folder: &str,
    folder_label: Option<&str>,
    forgotten: &mut Vec<String>,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<FolderCursor, SiftError> {
    // EXAMINE is read-only; label/flag writes use their own SELECT in ops.
    // The lease covers the SELECT and the commands that depend on it (P4.3).
    let (info, all_uids) = {
        let mut w = pool.with_selected_worker(folder, true, cancel).await?;
        let info = w.info().clone();
        let uids = w.conn().uid_search_all().await?;
        (info, uids)
    };
    let db_err = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    let mut before = sink
        .imap_get_folder(account_id, role)
        .await
        .map_err(db_err)?;
    if before
        .as_ref()
        .is_some_and(|b| b.uidvalidity != info.uidvalidity as i64)
    {
        // The same numbers name other messages now. Mail stays, but which UID
        // it has must be learned again.
        let known = sink.imap_uid_map(account_id, role).await.map_err(db_err)?;
        forgotten.extend(known.into_iter().map(|(_, id)| id));
        sink.imap_clear_folder(account_id, role)
            .await
            .map_err(db_err)?;
        before = None;
    }
    let mut cur = FolderCursor {
        role: role.into(),
        name: folder.into(),
        uidvalidity: info.uidvalidity as i64,
        uidnext: info.uidnext as i64,
        highestmodseq: info.highestmodseq.map(|v| v as i64),
        exists_count: info.exists as i64,
        last_full_scan: Some(crate::db::now_ms()),
    };
    sink.progress(crate::dto::SyncStatus {
        account_id: account_id.into(),
        phase: "listing".into(),
        done: 0,
        total: all_uids.len() as i64,
        total_known: true,
        last_error: None,
    });
    // Resume: skip UIDs already stored.
    let stored: HashSet<i64> = sink
        .imap_uid_map(account_id, role)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?
        .into_iter()
        .map(|(u, _)| u)
        .collect();
    let mut missing: Vec<u32> = all_uids
        .into_iter()
        .filter(|u| !stored.contains(&(*u as i64)))
        .collect();
    missing.sort_unstable_by(|a, b| b.cmp(a));
    // Messages from an earlier pass were read when the server was at that
    // pass's MODSEQ. Keeping it makes the next tick fetch what changed on them.
    if !stored.is_empty() {
        cur.highestmodseq = before.and_then(|b| b.highestmodseq);
    }
    // The checkpoint is the LOWEST UID not yet fetched, never the server's
    // UIDNEXT: chunks commit newest-first, so a checkpoint taken from the
    // server would let a later partial tick skip everything this interrupted
    // pass left behind (P4.5).
    let mut frontier = missing
        .last()
        .map(|u| *u as i64)
        .unwrap_or(info.uidnext as i64);
    cur.uidnext = frontier;
    sink.imap_set_folder(account_id, &cur)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    let total = missing.len() as i64;
    let mut done = 0i64;
    let mut snippeted = 0usize;

    for chunk in missing.chunks(CHUNK) {
        if cancel.is_cancelled() {
            return Err(SiftError::app("cancelled", "full sync cancelled", false));
        }
        let items: Vec<MetaItem> = {
            let mut w = pool.with_selected_worker(folder, true, cancel).await?;
            message::fetch_meta(w.conn(), chunk).await?
        };
        let mut rows = Rows::read(sink, account_id, &items, folder_label).await?;
        let thread_ids = rows.thread_ids();
        rows.snippets.truncate(SNIPPET_BUDGET - snippeted);
        snippeted += rows.snippets.len();
        // One transaction per chunk. The checkpoint in it is the unchanged
        // frontier; it only advances below, over rows that are really stored.
        let batch = MetadataBatch {
            account_id: account_id.to_string(),
            cursor: cur.clone(),
            messages: rows.messages,
            attachments: rows.attachments,
            uid_pairs: rows.uid_pairs,
        };
        if let Err(e) = sink.commit_metadata_batch(&batch).await {
            // One unusable row must not hold back its whole chunk.
            log::warn!(target: "sift::imap", "batch failed, storing rows one by one: {e}");
            store_individually(sink, role, batch).await?;
        }
        message::fetch_snippet_groups(pool, folder, account_id, sink, &rows.snippets, cancel).await;
        done += chunk.len() as i64;
        // Advance the frontier only over rows that are now stored: a UID whose
        // upsert failed stays in `missing` and is retried, never skipped.
        let stored_now: HashSet<i64> = sink
            .imap_uid_map(account_id, role)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?
            .into_iter()
            .map(|(u, _)| u)
            .collect();
        frontier = missing
            .iter()
            .map(|u| *u as i64)
            .filter(|u| !stored_now.contains(u))
            .min()
            .unwrap_or(info.uidnext as i64);
        cur.uidnext = frontier;
        sink.imap_set_folder(account_id, &cur)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        sink.progress(crate::dto::SyncStatus {
            account_id: account_id.into(),
            phase: "metadata".into(),
            done,
            total,
            total_known: true,
            last_error: None,
        });
        sink.threads_changed(account_id, &thread_ids);
    }
    // The checkpoint is what the server said before the listing. Mail that came
    // in since is above it, and a change that was made since has a higher
    // MODSEQ, so the next tick finds both.
    cur.uidnext = info.uidnext as i64;
    cur.last_full_scan = Some(crate::db::now_ms());
    sink.imap_set_folder(account_id, &cur)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(cur)
}

/// The slow path for a chunk whose batch was refused: every row that can be
/// stored is, and only those are recorded as present.
async fn store_individually(
    sink: &dyn SyncSink,
    role: &str,
    batch: MetadataBatch,
) -> Result<(), SiftError> {
    let mut stored = vec![];
    for (message, pair) in batch.messages.into_iter().zip(batch.uid_pairs) {
        match sink.upsert_message(message).await {
            Ok(()) => stored.push(pair),
            Err(e) => log::warn!(target: "sift::imap", "upsert failed: {e}"),
        }
    }
    let ids: HashSet<&str> = stored.iter().map(|(_, id)| id.as_str()).collect();
    for attachment in batch.attachments {
        if !ids.contains(attachment.message_id.as_str()) {
            continue;
        }
        if let Err(e) = sink.store_attachment(attachment).await {
            log::warn!(target: "sift::imap", "attachment row failed: {e}");
        }
    }
    sink.imap_put_uids(&batch.account_id, role, &stored)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))
}
