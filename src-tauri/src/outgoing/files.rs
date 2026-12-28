//! Files of a draft that somebody attached on a phone or on the web.
//!
//! Such a draft is listed with the names of its files. The files come when it
//! is opened, and at the latest before Sift writes anything about it to Gmail:
//! saving a draft puts a new message in place of the old one, so whatever isn't
//! in the new one is gone. A file that can't be brought therefore stops the
//! save, and the draft in Gmail stays as it was.

use super::draft_send_dir;
use crate::attachments::{cache, naming};
use crate::db::Db;
use crate::dto::{AttachmentRecord, AttachmentRef, Draft};
use crate::errors::SiftError;
use crate::provider::Provider;
use std::path::Path;

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

/// Download the files of a draft that are only in Gmail so far, and return the
/// draft with all of them. What arrived before one failed is kept.
pub async fn bring(db: &Db, provider: &dyn Provider, draft: Draft) -> Result<Draft, SiftError> {
    let waiting: Vec<AttachmentRef> = draft
        .attachments_json
        .iter()
        .filter(|f| f.is_waiting())
        .cloned()
        .collect();
    if waiting.is_empty() {
        return Ok(draft);
    }
    let data_dir = db.path.parent().unwrap_or(Path::new("."));
    let dir = draft_send_dir(data_dir, &draft.local_id);
    for file in waiting {
        let bytes = download(db, provider, &draft.account_id, &file).await?;
        // Its name comes from a mail: only for the user to see, never a path.
        let name = naming::basename(Some(&file.name), &file.mime, "file");
        // Two files can have the same name, so each has a folder of its own.
        let own = dir.join(uuid::Uuid::now_v7().simple().to_string());
        let stored = async {
            tokio::fs::create_dir_all(&own).await?;
            cache::write_atomic(&own, &name, &bytes).await
        };
        let path = stored.await.map_err(|e| {
            let message = format!("{} couldn’t be written to the disk: {e}", file.name);
            SiftError::app("storage", message, false)
        })?;
        db.drafts_file_arrived(&draft.local_id, &file, &path, bytes.len() as i64)
            .await
            .map_err(db_error)?;
    }
    db.drafts_get(&draft.local_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| SiftError::NotFound("draft".into()))
}

async fn download(
    db: &Db,
    provider: &dyn Provider,
    account_id: &str,
    file: &AttachmentRef,
) -> Result<Vec<u8>, SiftError> {
    let gone = || {
        let message = format!(
            "{} isn’t in Gmail any more. Remove it from the draft or attach it again.",
            file.name
        );
        SiftError::app("attachment_missing", message, false)
    };
    let part = file.gmail.as_ref().ok_or_else(gone)?;
    let record: Option<AttachmentRecord> = db
        .attachment_of_part(account_id, &part.message_id, &part.part_id)
        .await
        .map_err(db_error)?;
    let record = record.ok_or_else(gone)?;
    match record.locator_for(provider.kind()) {
        Some(locator) => provider.fetch_attachment(&part.message_id, locator).await,
        // Gmail's own interface hands over a small file together with the text.
        None => record.data.ok_or_else(gone),
    }
}
