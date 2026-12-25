//! What attached files say, stored once they have been read.

use super::bodies::uz;
use super::{now_ms, Db};
use crate::attachments::text::{Outcome, READER_VERSION};
use crate::dto::AttachmentRefKey;
use anyhow::{Context, Result};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use std::sync::LazyLock;

/// A file on this computer that has not been read.
#[derive(Debug, Clone)]
pub struct Unread {
    pub row: i64,
    pub account_id: String,
    pub message_id: String,
    pub id: String,
    pub filename: Option<String>,
    pub mime: String,
}

/// A file attached to a message, and what is known about its text.
#[derive(Debug, Clone)]
pub struct AttachedFile {
    pub id: String,
    pub message_id: String,
    pub filename: String,
    pub mime: String,
    pub size: i64,
    /// Whether the file is on this computer.
    pub local: bool,
    /// `None` when it was never read.
    pub outcome: Option<Outcome>,
}

/// When this run of the app started reading. Anything older that still says
/// `reading` was not finished, because the app ended with it. That can be a
/// normal quit, so it gets one more try: `retrying`.
static SINCE: LazyLock<i64> = LazyLock::new(now_ms);

fn state(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::Text(_) => "text",
        Outcome::Empty => "empty",
        Outcome::Locked => "locked",
        Outcome::TooLarge => "too_large",
        Outcome::Failed => "failed",
    }
}

fn outcome(state: &str, text: Option<Vec<u8>>, read_at: i64) -> Option<Outcome> {
    Some(match state {
        "text" => Outcome::Text(uz(&text.unwrap_or_default())),
        "empty" => Outcome::Empty,
        "locked" => Outcome::Locked,
        "too_large" => Outcome::TooLarge,
        "reading" | "skipped" => return None,
        "retrying" if read_at >= *SINCE => return None,
        _ => Outcome::Failed,
    })
}

/// Replace what is stored for a file. Does nothing when the file is gone.
fn put(c: &Connection, key: &AttachmentRefKey, state: &str, text: Option<&str>) -> Result<()> {
    let (account, id) = (&key.account_id, &key.attachment_id);
    // Not `INSERT OR REPLACE`: that skips the trigger that clears the index.
    c.execute(
        "DELETE FROM attachment_text WHERE account_id=? AND attachment_id=?",
        params![account, id],
    )?;
    let packed = match text {
        Some(text) => Some(zstd::encode_all(text.as_bytes(), 3).context("compress file text")?),
        None => None,
    };
    let added = c.execute(
        "INSERT INTO attachment_text (account_id,attachment_id,message_id,state,reader,read_at,text_z)
         SELECT account_id,id,message_id,?3,?4,?5,?6 FROM attachments WHERE account_id=?1 AND id=?2",
        params![account, id, state, READER_VERSION, now_ms(), packed],
    )?;
    if let Some(text) = text.filter(|_| added > 0) {
        c.execute(
            "INSERT INTO attachment_fts (rowid,text) VALUES (?,?)",
            params![c.last_insert_rowid(), text],
        )?;
    }
    Ok(())
}

impl Db {
    /// Files on this computer that were not read yet, after row `after`.
    pub async fn attachment_texts_missing(&self, after: i64, limit: i64) -> Result<Vec<Unread>> {
        self.read(move |c| {
            let mut s = c.prepare(
                "SELECT a.rowid, a.account_id, a.message_id, a.id, a.filename, a.mime
                 FROM attachments a INDEXED BY attachments_local_idx
                 WHERE a.cache_state IN ('ready','unverified') AND a.rowid>?1
                   AND NOT EXISTS (SELECT 1 FROM attachment_text x
                     WHERE x.account_id=a.account_id AND x.attachment_id=a.id AND x.reader=?2
                       AND NOT (x.state='reading' AND x.read_at<?4))
                 ORDER BY a.rowid LIMIT ?3",
            )?;
            let rows = s.query_map(params![after, READER_VERSION, limit, *SINCE], |r| {
                Ok(Unread {
                    row: r.get(0)?,
                    account_id: r.get(1)?,
                    message_id: r.get(2)?,
                    id: r.get(3)?,
                    filename: r.get(4)?,
                    mime: r.get(5)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }

    pub async fn attachment_text_begin(&self, key: &AttachmentRefKey) -> Result<()> {
        LazyLock::force(&SINCE);
        let key = key.clone();
        self.write(move |c| {
            let before: Option<String> = c
                .query_row(
                    "SELECT state FROM attachment_text WHERE account_id=? AND attachment_id=?",
                    params![key.account_id, key.attachment_id],
                    |r| r.get(0),
                )
                .optional()?;
            let again = before.as_deref() == Some("reading");
            put(c, &key, if again { "retrying" } else { "reading" }, None)
        })
        .await
    }

    /// A picture or another file without text: not looked at again.
    pub async fn attachment_text_skip(&self, key: &AttachmentRefKey) -> Result<()> {
        let key = key.clone();
        self.write(move |c| put(c, &key, "skipped", None)).await
    }

    pub async fn attachment_text_put(&self, key: &AttachmentRefKey, read: &Outcome) -> Result<()> {
        let (key, read) = (key.clone(), read.clone());
        self.write_tx(move |tx| {
            let text = match &read {
                Outcome::Text(text) => Some(text.as_str()),
                _ => None,
            };
            put(tx, &key, state(&read), text)
        })
        .await
    }

    /// The named files of some messages of one account, in the order in which
    /// their names are shown.
    pub async fn attached_files(
        &self,
        account: &str,
        messages: &[String],
    ) -> Result<Vec<AttachedFile>> {
        if messages.is_empty() {
            return Ok(vec![]);
        }
        let holes = vec!["?"; messages.len()].join(",");
        let mut values = vec![account.to_string()];
        values.extend_from_slice(messages);
        self.read(move |c| {
            LazyLock::force(&SINCE);
            let mut s = c.prepare(&format!(
                "SELECT a.id, a.message_id, a.filename, a.mime, a.size, x.state, x.read_at, x.text_z,
                        a.cache_state IN ('ready','unverified')
                 FROM attachments a
                 LEFT JOIN attachment_text x ON x.account_id=a.account_id AND x.attachment_id=a.id
                 WHERE a.account_id=? AND a.message_id IN ({holes}) AND a.is_inline=0 AND a.filename IS NOT NULL
                 ORDER BY a.rowid"
            ))?;
            let rows = s.query_map(params_from_iter(values.iter()), |r| {
                let state: Option<String> = r.get(5)?;
                Ok(AttachedFile {
                    id: r.get(0)?,
                    message_id: r.get(1)?,
                    filename: r.get(2)?,
                    mime: r.get(3)?,
                    size: r.get(4)?,
                    local: r.get(8)?,
                    outcome: match state {
                        Some(state) => outcome(&state, r.get(7)?, r.get(6)?),
                        None => None,
                    },
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
    }
}
