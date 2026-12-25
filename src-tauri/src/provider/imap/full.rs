//! IMAP full sync (Phase 11 task 6): newest-first metadata from `\All`
//! (+ `\Trash`/`\Junk` for those views), snippet pass for the newest 5,000,
//! progressive `store:threads` per 500-UID chunk. Idempotent: stored UIDs are
//! diffed, so a restart resumes without re-fetching.
use super::{
    conn::ImapPool,
    folders::FolderMap,
    message::{self, section_is_html, MetaItem, SnipTarget},
};
use crate::db::imap::FolderCursor;
use crate::dto::Label;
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
    let mut labels: Vec<Label> = super::provider::sys_labels(account_id);
    for (i, (name, id)) in folders.user.iter().enumerate() {
        labels.push(Label {
            account_id: account_id.into(),
            id: id.clone(),
            name: name.clone(),
            kind: "user".into(),
            color_bg: None,
            color_fg: None,
            visible: true,
            unread_count: 0,
            total_count: 0,
            sort_order: 200 + i as i64,
            ..Default::default()
        });
    }
    sink.upsert_labels(&labels)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    sink.progress(crate::dto::SyncStatus {
        account_id: account_id.into(),
        phase: "listing".into(),
        done: 0,
        total: 0,
        total_known: false,
        last_error: None,
    });

    let mut cursors = vec![];
    // \All first (snippets), then Trash/Junk without snippets.
    for (role, extra) in [
        ("all", vec![]),
        ("trash", vec!["TRASH"]),
        ("junk", vec!["SPAM"]),
    ] {
        if cancel.is_cancelled() {
            return Err(SiftError::app("cancelled", "full sync cancelled", false));
        }
        let name = folders.name_for_role(role).ok_or_else(|| {
            SiftError::app("imap_protocol", format!("no folder for {role}"), true)
        })?;
        let cur = sync_folder(pool, sink, account_id, role, name, &extra, true, &cancel).await?;
        cursors.push(cur);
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
    extra_labels: &[&str],
    with_snippets: bool,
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
        let mut thread_ids = vec![];
        let mut uid_rows = vec![];
        let mut messages = vec![];
        let mut attachments = vec![];
        let mut snip_targets: Vec<SnipTarget> = vec![];
        for item in &items {
            let extra: Vec<String> = extra_labels.iter().map(|s| s.to_string()).collect();
            if let Some(mut up) =
                message::meta_to_upsert(account_id, item, String::new(), &extra, false)
            {
                // Attachment meta rows (content fetched lazily on open).
                // Stored AFTER the message row: attachments.message_id is a
                // foreign key and the write would fail otherwise.
                let mut att_rows = vec![];
                if let Some(bs) = &item.structure {
                    att_rows = message::attachment_rows(account_id, &up.id, bs);
                    if !att_rows.is_empty() {
                        up.has_attachments = true;
                    }
                }
                if with_snippets && snippeted < SNIPPET_BUDGET {
                    if let Some(bs) = &item.structure {
                        if let Some((section, enc, charset)) = message::snippet_section(bs) {
                            snip_targets.push(SnipTarget {
                                uid: item.uid,
                                message_hex: up.id.clone(),
                                section: section.clone(),
                                enc,
                                charset,
                                is_html: section_is_html(bs, &section),
                            });
                            snippeted += 1;
                        }
                    }
                }
                thread_ids.push(up.thread_id.clone());
                uid_rows.push((item.uid as i64, up.id.clone()));
                messages.push(up);
                attachments.append(&mut att_rows);
            }
        }
        // One transaction per chunk. The checkpoint in it is the unchanged
        // frontier; it only advances below, over rows that are really stored.
        let batch = MetadataBatch {
            account_id: account_id.to_string(),
            cursor: cur.clone(),
            messages,
            attachments,
            uid_pairs: uid_rows,
        };
        if let Err(e) = sink.commit_metadata_batch(&batch).await {
            // One unusable row must not hold back its whole chunk.
            log::warn!(target: "sift::imap", "batch failed, storing rows one by one: {e}");
            store_individually(sink, role, batch).await?;
        }
        message::fetch_snippet_groups(pool, folder, account_id, sink, &snip_targets, cancel).await;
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
    // Refresh cursor post-scan (UIDNEXT may have moved). Every UID this pass
    // saw is stored, so the checkpoint may finally be the server's value.
    let end = {
        let w = pool.with_selected_worker(folder, true, cancel).await?;
        w.info().clone()
    };
    cur.uidnext = end.uidnext as i64;
    cur.highestmodseq = end.highestmodseq.map(|v| v as i64);
    cur.exists_count = end.exists as i64;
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
