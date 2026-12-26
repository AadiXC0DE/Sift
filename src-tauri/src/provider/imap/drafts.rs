//! Drafts that were written somewhere else.
//!
//! The Drafts folder is synced like the others, so listing it costs no request.
//! What takes care is telling whose draft it is: Gmail replaces a draft with a
//! new message every time it is saved, and the id Sift keeps for it (folder
//! numbering, UID, Gmail id) names the copy that is gone. A local draft is
//! therefore followed to its next copy by Message-ID before the lists are
//! compared, and nothing is ever reported that could make the caller delete a
//! copy somebody else wrote.
use super::{conn::ImapPool, ids, ops};
use crate::db::Db;
use crate::dto::{MessageRef, RemoteDraft};
use crate::errors::SiftError;
use crate::outgoing::bare_message_id;
use rusqlite::params;

/// A draft that Gmail has, as the last sync stored it.
#[derive(Debug, Clone)]
pub(super) struct Remote {
    locator: String,
    pub(super) message_id: String,
    rfc: String,
    pub(super) has_body: bool,
    has_files: bool,
}

/// A draft Sift has.
struct Local {
    local_id: String,
    locator: Option<String>,
    rfc: String,
    /// Open for editing, and nothing is on its way to Gmail.
    settled: bool,
    /// Gmail has everything that is in it.
    saved: bool,
}

impl Local {
    /// The Gmail id of the copy this draft was last saved as.
    fn message_id(&self) -> Option<String> {
        let (_, _, id) = ops::decode_draft_locator(self.locator.as_deref()?)?;
        (!id.is_empty()).then_some(id)
    }
}

fn db_err(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

/// The drafts worth comparing: new ones, and ones that changed elsewhere.
/// `has_body` says whether the content is there yet.
pub(super) async fn changed_elsewhere(
    pool: &ImapPool,
    db: &Db,
    drafts_folder: &str,
    account_id: &str,
) -> Result<Vec<Remote>, SiftError> {
    let remotes = remotes(db, account_id).await?;
    let locals = locals(db, account_id).await?;
    let mut report: Vec<Remote> = vec![];
    let mut taken: Vec<String> = vec![];

    for local in &locals {
        let Some(id) = local.message_id() else {
            continue;
        };
        if let Some(copy) = remotes.iter().find(|r| r.message_id == id) {
            // Its own copy. Only the numbering can have changed.
            if local.locator.as_deref() != Some(copy.locator.as_str()) {
                relink(db, local, &copy.locator).await?;
            }
            taken.push(id);
            continue;
        }
        let next = remotes
            .iter()
            .find(|r| !r.rfc.is_empty() && r.rfc == local.rfc);
        if !local.settled || (next.is_none() && !local.saved) {
            continue;
        }
        // Gone, or saved so recently that no sync has seen it: Gmail knows.
        let there = {
            let mut w = pool
                .with_selected_worker(drafts_folder, true, &Default::default())
                .await?;
            match ids::from_hex(&id) {
                Some(id) => !w.conn().uid_search_gmmsgid(id).await?.is_empty(),
                None => true,
            }
        };
        match next {
            _ if there => {}
            // Files are not taken over from Gmail, and saving this draft would
            // drop them there. The two stay apart.
            Some(next) if next.has_files => {}
            Some(next) => {
                relink(db, local, &next.locator).await?;
                taken.push(next.message_id.clone());
                report.push(next.clone());
            }
            // Sent or discarded elsewhere.
            None => forget(db, local).await?,
        }
    }

    for remote in remotes {
        if taken.contains(&remote.message_id) {
            continue;
        }
        let owner = locals
            .iter()
            .find(|l| !remote.rfc.is_empty() && l.rfc == remote.rfc);
        match owner {
            // Saved by Sift, which did not hear that it worked.
            Some(local) if local.settled && local.locator.is_none() => report.push(remote),
            // An older or newer copy of a draft Sift is busy with.
            Some(_) => {}
            None if remote.has_files => {
                log::info!(target: "sift::imap", "a draft with files stays in Gmail only");
            }
            None => report.push(remote),
        }
    }
    Ok(report)
}

impl From<Remote> for RemoteDraft {
    fn from(remote: Remote) -> Self {
        RemoteDraft {
            remote_draft_id: remote.locator,
            message_id: Some(remote.message_id),
            thread_id: None,
            rfc_message_id: (!remote.rfc.is_empty())
                .then(|| crate::outgoing::wrapped_message_id(&remote.rfc)),
        }
    }
}

impl Remote {
    pub(super) fn message(&self, account_id: &str) -> MessageRef {
        MessageRef::new(account_id, &self.message_id)
    }
}

async fn remotes(db: &Db, account_id: &str) -> Result<Vec<Remote>, SiftError> {
    let account = account_id.to_string();
    db.read(move |c| {
        let mut s = c.prepare(
            "SELECT f.uidvalidity, u.uid, m.id, COALESCE(m.rfc_message_id,''),
               EXISTS(SELECT 1 FROM bodies b WHERE b.account_id=m.account_id AND b.message_id=m.id),
               EXISTS(SELECT 1 FROM attachments a WHERE a.account_id=m.account_id AND a.message_id=m.id AND a.is_inline=0)
             FROM imap_uids u
             JOIN imap_folders f ON f.account_id=u.account_id AND f.role=u.role
             JOIN messages m ON m.account_id=u.account_id AND m.id=u.message_id
             WHERE u.account_id=? AND u.role='drafts' ORDER BY u.uid DESC",
        )?;
        let rows = s.query_map([account], |r| {
            let message_id: String = r.get(2)?;
            Ok(Remote {
                locator: ops::encode_draft_locator(r.get(0)?, r.get(1)?, &message_id),
                message_id,
                rfc: bare_message_id(&r.get::<_, String>(3)?).to_string(),
                has_body: r.get(4)?,
                has_files: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_err)
}

/// A draft that is being saved or sent right now. Its row says one thing and
/// Gmail another until that is done.
const BUSY: &str = "EXISTS(SELECT 1 FROM outbox_ops o WHERE o.account_id=drafts.account_id
    AND o.state IN ('pending','inflight','uncertain')
    AND (o.draft_id=drafts.local_id OR (o.kind='draft_sync' AND json_extract(o.payload,'$.localId')=drafts.local_id)))";

async fn locals(db: &Db, account_id: &str) -> Result<Vec<Local>, SiftError> {
    let account = account_id.to_string();
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT local_id, remote_draft_id, COALESCE(rfc_message_id,''),
               state='editing' AND NOT {BUSY}, revision<=saved_revision
             FROM drafts WHERE account_id=?"
        ))?;
        let rows = s.query_map([account], |r| {
            Ok(Local {
                local_id: r.get(0)?,
                locator: r.get(1)?,
                rfc: bare_message_id(&r.get::<_, String>(2)?).to_string(),
                settled: r.get(3)?,
                saved: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_err)
}

/// Point a local draft at the copy Gmail has now. The message id it was saved
/// as stays, which is how the comparison sees that the content changed.
async fn relink(db: &Db, local: &Local, locator: &str) -> Result<(), SiftError> {
    let (id, old, new) = (
        local.local_id.clone(),
        local.locator.clone(),
        locator.to_string(),
    );
    db.write(move |c| {
        c.execute(
            "UPDATE drafts SET remote_draft_id=? WHERE local_id=? AND remote_draft_id=?",
            params![new, id, old],
        )?;
        Ok(())
    })
    .await
    .map_err(db_err)
}

/// Drop a draft that is in Gmail no more, unless something in it is only here:
/// a change since it was saved, or files.
async fn forget(db: &Db, local: &Local) -> Result<(), SiftError> {
    let (id, locator) = (local.local_id.clone(), local.locator.clone());
    db.write(move |c| {
        c.execute(
            &format!(
                "DELETE FROM drafts WHERE local_id=? AND remote_draft_id=? AND state='editing'
                   AND revision<=saved_revision AND attachments_json='[]' AND NOT {BUSY}"
            ),
            params![id, locator],
        )?;
        Ok(())
    })
    .await
    .map_err(db_err)
}
