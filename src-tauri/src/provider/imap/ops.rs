//! Outbox ops over IMAP (Phase 11 task 10).
//!
//! Every row of the spec table is covered; ops stay idempotent so the outbox
//! retry policy can replay them. Missing UIDs resolve via
//! `UID SEARCH X-GM-MSGID` first (messages that arrived via another client
//! since the last sync); a `NO` with `[NONEXISTENT]`-style text maps to
//! `AlreadyApplied`.

use super::{conn::ImapPool, errors, folders::FolderMap, ids, labels};
use crate::db::Db;
use crate::errors::SiftError;
use crate::provider::ApplyOutcome;
use std::collections::HashMap;

fn already_applied(text: &str) -> bool {
    let t = text.to_uppercase();
    t.contains("NONEXISTENT")
        || t.contains("NO SUCH MESSAGE")
        || t.contains("UNKNOWN MESSAGE")
        || t.contains("INVALID MESSAGE")
        || t.contains("NO SUCH UID")
}

/// Whether a CREATE failed because the folder is there, which is what was asked
/// for.
pub(super) fn already_exists(text: &str) -> bool {
    let t = text.to_uppercase();
    t.contains("ALREADYEXISTS") || t.contains("ALREADY EXISTS") || t.contains("DUPLICATE FOLDER")
}

/// A folder and the numbering its UIDs belong to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Place {
    role: String,
    folder: String,
    uidvalidity: u32,
}

/// What a label change means for a message that stays where it is.
#[derive(Debug, Default)]
struct Change {
    /// `(STORE mode, values)`, ready to send.
    stores: Vec<(&'static str, Vec<String>)>,
}

impl Change {
    fn new(add: &[&str], remove: &[&str]) -> Self {
        // A star is a flag, and a message is unread by lacking one.
        let flags = |starred: &[&str], unread: &[&str]| -> Vec<String> {
            let mut flags = vec![];
            if starred.contains(&"STARRED") {
                flags.push("\\Flagged".to_string());
            }
            if unread.contains(&"UNREAD") {
                flags.push("\\Seen".to_string());
            }
            flags
        };
        let labels = |ids: &[&str]| -> Vec<String> {
            ids.iter()
                .filter(|id| !matches!(**id, "STARRED" | "UNREAD"))
                .map(|id| labels::to_wire(id))
                .collect()
        };
        let mut stores = vec![
            ("+FLAGS", flags(add, remove)),
            ("-FLAGS", flags(remove, add)),
            ("+X-GM-LABELS", labels(add)),
            ("-X-GM-LABELS", labels(remove)),
        ];
        stores.retain(|(_, values)| !values.is_empty());
        Self { stores }
    }

    fn is_empty(&self) -> bool {
        self.stores.is_empty()
    }
}

/// One account's mailbox, for operations that address messages.
struct Mailbox<'a> {
    pool: &'a ImapPool,
    db: &'a Db,
    folders: &'a FolderMap,
    account_id: &'a str,
}

impl Mailbox<'_> {
    /// Where a message is, preferring `\All`. A UID Sift does not know is
    /// searched by the message's Gmail id, folder by folder.
    async fn locate(&self, message_hex: &str) -> Result<Option<(Place, u32)>, SiftError> {
        let known = self
            .db
            .uid_locations(self.account_id, message_hex)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        for (role, uid, uidvalidity) in known {
            if let Some(folder) = self.folders.name_for_role(&role) {
                let place = Place {
                    folder: folder.to_string(),
                    role,
                    uidvalidity,
                };
                return Ok(Some((place, uid)));
            }
        }
        let Some(dec) = ids::from_hex(message_hex) else {
            return Ok(None);
        };
        for role in ["all", "trash", "junk"] {
            let Some(folder) = self.folders.name_for_role(role) else {
                continue;
            };
            // The SELECT and the SEARCH that depends on it share one lease
            // (P4.3). The hit is not recorded: which UIDs are stored is for the
            // sync to say, and it would take a noted one for a stored message.
            let mut w = self
                .pool
                .with_selected_worker(folder, true, &no_cancel())
                .await?;
            if let Some(uid) = w.conn().uid_search_gmmsgid(dec).await?.first() {
                let place = Place {
                    role: role.to_string(),
                    folder: folder.to_string(),
                    uidvalidity: w.info().uidvalidity,
                };
                return Ok(Some((place, *uid)));
            }
        }
        Ok(None)
    }

    /// Open a folder to change it. When Gmail has numbered it anew, the UIDs
    /// Sift knows name other messages now: they are forgotten and nothing is
    /// changed.
    async fn open(&self, place: &Place) -> Result<super::conn::SelectedWorker, SiftError> {
        let w = self
            .pool
            .with_selected_worker(&place.folder, false, &no_cancel())
            .await?;
        if w.info().uidvalidity == place.uidvalidity {
            return Ok(w);
        }
        self.db
            .imap_invalidate_epoch(self.account_id, &place.role)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        Err(errors::uidvalidity_changed(
            "SELECT at change (code=- ref -)",
        ))
    }

    async fn apply(&self, place: &Place, uids: &[u32], change: &Change) -> Result<(), SiftError> {
        if uids.is_empty() || change.is_empty() {
            return Ok(());
        }
        let set = super::message::uid_set(uids, uids.len());
        let mut w = self.open(place).await?;
        for (mode, values) in &change.stores {
            match w.conn().uid_store(&set, mode, values).await {
                Ok(()) => {}
                Err(SiftError::App { message, .. }) if already_applied(&message) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// See [`apply_modify_labels`].
    async fn modify(
        &self,
        ids: &[String],
        add: &[String],
        remove: &[String],
    ) -> Result<ApplyOutcome, SiftError> {
        let has = |list: &[String], id: &str| list.iter().any(|l| l == id);
        // Trash and Spam are places, not labels: a message is moved there and
        // back. Back means All Mail; the Inbox is a label it gets only if that
        // was asked for.
        let dest = if has(add, "TRASH") {
            Some("trash")
        } else if has(add, "SPAM") {
            Some("junk")
        } else if has(remove, "TRASH") || has(remove, "SPAM") {
            Some("all")
        } else {
            None
        };
        // Moving to Trash or Spam takes a message out of the Inbox.
        let away = matches!(dest, Some("trash" | "junk"));
        let rest = |list: &[String], moved_out_of_inbox: bool| -> Vec<String> {
            list.iter()
                .filter(|l| *l != "TRASH" && *l != "SPAM")
                .filter(|l| !(moved_out_of_inbox && *l == "INBOX"))
                .cloned()
                .collect()
        };
        let (put, take) = (rest(add, false), rest(remove, away));
        let change = Change::new(
            &put.iter().map(String::as_str).collect::<Vec<_>>(),
            &take.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        // CREATE the labels first (idempotent).
        for label in add.iter().filter(|l| labels::is_user_label(l)) {
            let _ = ensure_label(self.pool, labels::name_of(label)).await;
        }

        let Some(dest) = dest else {
            // Group UIDs by folder, one SELECT per folder.
            let mut by_place: HashMap<Place, Vec<u32>> = HashMap::new();
            for id in ids {
                if let Some((place, uid)) = self.locate(id).await? {
                    by_place.entry(place).or_default().push(uid);
                }
            }
            if by_place.is_empty() {
                return Ok(ApplyOutcome::AlreadyApplied);
            }
            for (place, uids) in &by_place {
                self.apply(place, uids, &change).await?;
            }
            return Ok(ApplyOutcome::Done);
        };

        let leaves = |role: &str| match dest {
            "all" => {
                (role == "trash" && has(remove, "TRASH")) || (role == "junk" && has(remove, "SPAM"))
            }
            dest => role != dest,
        };
        let mut done = false;
        for id in ids {
            let Some((place, uid)) = self.locate(id).await? else {
                continue; // already gone → idempotent success
            };
            if !leaves(&place.role) {
                self.apply(&place, &[uid], &change).await?;
                done |= !change.is_empty();
                continue;
            }
            if away {
                self.apply(&place, &[uid], &change).await?;
            }
            self.move_to(&place, dest, uid).await?;
            done = true;
            let _ = self
                .db
                .imap_delete_uids(self.account_id, &place.role, &[uid as i64])
                .await;
            // A MOVE assigns a fresh UID, so the message is looked up again.
            if !away && !change.is_empty() {
                if let Some((place, uid)) = self.locate(id).await? {
                    self.apply(&place, &[uid], &change).await?;
                }
            }
        }
        Ok(if done {
            ApplyOutcome::Done
        } else {
            ApplyOutcome::AlreadyApplied
        })
    }
}

/// Ops run under the account generation's own cancellation (the runtime drops
/// the whole future); the mailbox lease itself needs no second token.
fn no_cancel() -> tokio_util::sync::CancellationToken {
    tokio_util::sync::CancellationToken::new()
}

impl Mailbox<'_> {
    /// Move one message. A message that is not there any more is no error.
    async fn move_to(&self, from: &Place, dest_role: &str, uid: u32) -> Result<(), SiftError> {
        let Some(dest) = self.folders.name_for_role(dest_role) else {
            return Err(SiftError::app(
                "imap_protocol",
                "unknown folder role",
                false,
            ));
        };
        let set = uid.to_string();
        let caps = self.pool.caps().await;
        let mut w = self.open(from).await?;
        let conn = w.conn();
        if caps.mov {
            return match conn.uid_move(&set, dest).await {
                Err(SiftError::App { message, .. }) if already_applied(&message) => Ok(()),
                other => other,
            };
        }
        // Fallback when MOVE is missing: COPY + \Deleted + EXPUNGE.
        match conn.uid_copy(&set, dest).await {
            Ok(()) => {}
            Err(SiftError::App { message, .. }) if already_applied(&message) => return Ok(()),
            Err(e) => return Err(e),
        }
        let _ = conn
            .uid_store(&set, "+FLAGS", &["\\Deleted".to_string()])
            .await;
        let _ = conn.uid_expunge(Some(&set)).await;
        Ok(())
    }
}

/// Ensure a user label exists server-side. System labels never reach here.
async fn ensure_label(pool: &ImapPool, name: &str) -> Result<(), SiftError> {
    // CREATE is not selected-state: hold the plain worker lease.
    let mut guard = pool.worker().await?;
    let conn = guard.as_mut().expect("connected");
    match conn.create(name).await {
        Err(SiftError::App { message, .. }) if already_exists(&message) => Ok(()),
        other => other,
    }
}

/// Generic triage mutation from the outbox `modify_labels` shape.
/// Handles archive, trash/spam (MOVE), read/star/labels (STORE) per message,
/// grouped by folder for one SELECT per folder per operation class.
///
/// When a folder turns out to be numbered anew, its UIDs are forgotten and the
/// whole change is made once more: the messages are then looked up by their
/// Gmail id, and repeating what was done already changes nothing.
pub async fn apply_modify_labels(
    pool: &ImapPool,
    db: &Db,
    folders: &FolderMap,
    account_id: &str,
    ids: &[String],
    add: &[String],
    remove: &[String],
) -> Result<ApplyOutcome, SiftError> {
    if ids.is_empty() {
        return Ok(ApplyOutcome::Done);
    }
    let mailbox = Mailbox {
        pool,
        db,
        folders,
        account_id,
    };
    match mailbox.modify(ids, add, remove).await {
        Err(e) if e.code() == errors::codes::UIDVALIDITY_CHANGED => {
            mailbox.modify(ids, add, remove).await
        }
        other => other,
    }
}

/// Thread-based trash: every message in each thread moves to Trash.
pub async fn apply_trash_threads(
    pool: &ImapPool,
    db: &Db,
    folders: &FolderMap,
    account_id: &str,
    threads: &[String],
) -> Result<ApplyOutcome, SiftError> {
    if threads.is_empty() {
        return Ok(ApplyOutcome::Done);
    }
    let db_err = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    let mut messages: Vec<String> = vec![];
    for tid in threads {
        let (a, t) = (account_id.to_string(), tid.clone());
        let mids: Vec<String> = db
            .read(move |c| {
                Ok(
                    c.prepare("SELECT id FROM messages WHERE account_id=? AND thread_id=?")?
                        .query_map(rusqlite::params![a, t], |r| r.get(0))?
                        .collect::<Result<Vec<String>, _>>()?,
                )
            })
            .await
            .map_err(db_err)?;
        messages.extend(mids);
    }
    apply_modify_labels(
        pool,
        db,
        folders,
        account_id,
        &messages,
        &["TRASH".to_string()],
        &["INBOX".to_string()],
    )
    .await
}

/// One message named by an immutable identity, captured *before* its display
/// rows were removed (P6.4).
///
/// The local id is the stable Gmail identity (hex, converted to decimal at the
/// IMAP boundary); `uid`/`uidvalidity`/`folder` are only hints recorded at
/// gesture time, and are used solely when the epoch still matches.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct DeleteTarget {
    pub id: String,
    #[serde(default, rename = "rfcMessageId")]
    pub rfc_message_id: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub uid: Option<u32>,
    #[serde(default)]
    pub uidvalidity: Option<u32>,
}

/// Permanent deletion, addressed by identity rather than by thread (P6.4).
///
/// `DeleteForever` removes the local rows as soon as the user confirms, so the
/// old implementation — which looked the messages up from the thread at drain
/// time — could find nothing and delete nothing remotely. Here the op carries
/// the message identities, the provider resolves each one's *current* locator
/// before deleting, verifies that the message is really in Trash/Junk, and
/// requires UIDPLUS for the targeted `UID EXPUNGE` that removes exactly those
/// messages.
pub async fn apply_delete_messages(
    pool: &ImapPool,
    db: &Db,
    folders: &FolderMap,
    account_id: &str,
    targets: &[DeleteTarget],
) -> Result<ApplyOutcome, SiftError> {
    if targets.is_empty() {
        return Ok(ApplyOutcome::Done);
    }
    // A targeted EXPUNGE is the only safe form: a broad EXPUNGE would take the
    // other client's \Deleted messages with it.
    if !pool.caps().await.uidplus {
        return Err(SiftError::app(
            "unsupported_operation",
            "This Gmail account does not advertise UIDPLUS, so Sift cannot remove exactly the messages you confirmed.",
            false,
        ));
    }
    let mut expunged = 0usize;
    let mut gone = 0usize;
    for target in targets {
        let located = resolve_for_delete(pool, folders, target).await?;
        let Some(located) = located else {
            // Searched by identity in every folder that could hold it and found
            // nothing: it really is already gone.
            gone += 1;
            continue;
        };
        match located {
            DeleteLocation::InTrash { role, folder, uid } => {
                let set = super::message::uid_set(&[uid], 1);
                {
                    let mut w = pool
                        .with_selected_worker(&folder, false, &no_cancel())
                        .await?;
                    // Flag and targeted EXPUNGE errors propagate: a deletion
                    // that did not happen must never be reported as done, and
                    // it stays visible so the user can retry it.
                    match w
                        .conn()
                        .uid_store(&set, "+FLAGS", &["\\Deleted".to_string()])
                        .await
                    {
                        Ok(()) => {}
                        Err(SiftError::App { message, .. }) if already_applied(&message) => {
                            gone += 1;
                            continue;
                        }
                        Err(e) => return Err(e),
                    }
                    match w.conn().uid_expunge(Some(&set)).await {
                        Ok(()) => {}
                        Err(SiftError::App { message, .. }) if already_applied(&message) => {}
                        Err(e) => return Err(e),
                    }
                }
                let _ = db.imap_delete_uids(account_id, &role, &[uid as i64]).await;
                expunged += 1;
            }
            DeleteLocation::OutsideTrash => {
                // Per-message membership, not a thread aggregate. The message
                // is somewhere it must not be permanently deleted from, so it
                // is left alone and the user is told why.
                return Err(SiftError::app(
                    "delete_target_moved",
                    "A message you confirmed for permanent deletion is no longer in Trash or Spam, so Sift left it alone.",
                    false,
                ));
            }
        }
    }
    if expunged == 0 && gone > 0 {
        return Ok(ApplyOutcome::AlreadyApplied);
    }
    Ok(ApplyOutcome::Done)
}

/// Where a message that is being deleted actually is, right now.
enum DeleteLocation {
    InTrash {
        role: String,
        folder: String,
        uid: u32,
    },
    /// It exists, but not where it may be permanently deleted from.
    OutsideTrash,
}

/// Resolve the *current* locator of a message that is being deleted (P6.4).
///
/// The recorded location is only a hint, and it is verified by a search before
/// it is used: a UID from an older epoch, or one whose message was moved by
/// another client, would otherwise be used to expunge whatever now holds it —
/// or, worse, to report a deletion that never happened. Trash and Junk are
/// searched before \All because on Gmail a trashed message is in both.
async fn resolve_for_delete(
    pool: &ImapPool,
    folders: &FolderMap,
    target: &DeleteTarget,
) -> Result<Option<DeleteLocation>, SiftError> {
    let Some(dec) = ids::from_hex(&target.id) else {
        // Not a Gmail identity: fall back to the recorded locator, which is all
        // this payload carries.
        return Ok(match (target.role.clone(), target.uid) {
            (Some(role), Some(uid)) if role == "trash" || role == "junk" => folders
                .name_for_role(&role)
                .map(|folder| DeleteLocation::InTrash {
                    role,
                    folder: folder.to_string(),
                    uid,
                }),
            (Some(_), Some(_)) => Some(DeleteLocation::OutsideTrash),
            _ => None,
        });
    };
    // Trash first, then Junk, then \All: the order is what makes "is it still
    // in Trash?" the question we answer.
    let mut outside = false;
    for role in ["trash", "junk", "all"] {
        let Some(name) = folders.name_for_role(role).map(str::to_string) else {
            continue;
        };
        let uids = {
            let mut w = pool.with_selected_worker(&name, true, &no_cancel()).await?;
            w.conn().uid_search_gmmsgid(dec).await?
        };
        let Some(uid) = uids.first().copied() else {
            continue;
        };
        if role == "all" {
            outside = true;
            continue;
        }
        return Ok(Some(DeleteLocation::InTrash {
            role: role.to_string(),
            folder: name,
            uid,
        }));
    }
    if outside {
        return Ok(Some(DeleteLocation::OutsideTrash));
    }
    Ok(None)
}

/// Targets for a permanent deletion, from an outbox `delete` payload.
///
/// The current shape is the immutable identity list written before the local
/// rows were removed. A payload left by the pre-P6.4 build only has thread
/// ids: those messages (if their rows still exist) are read once, up front, so
/// the operation still names exact messages instead of asking the database
/// during the delete.
pub async fn delete_targets_from_payload(
    db: &Db,
    account_id: &str,
    payload: &serde_json::Value,
) -> Result<Vec<DeleteTarget>, SiftError> {
    if payload.get("messages").and_then(|m| m.as_array()).is_some() {
        return serde_json::from_value(payload["messages"].clone()).map_err(|e| {
            SiftError::app(
                "payload_invalid",
                format!("the deletion list could not be read: {e}"),
                false,
            )
        });
    }
    let threads: Vec<String> =
        serde_json::from_value(payload["threads"].clone()).unwrap_or_default();
    if threads.is_empty() {
        return Ok(Vec::new());
    }
    let db_err = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    let mut out = Vec::new();
    for tid in threads {
        let ids: Vec<String> = db
            .read({
                let (a, t) = (account_id.to_string(), tid.clone());
                move |c| {
                    Ok(
                        c.prepare("SELECT id FROM messages WHERE account_id=? AND thread_id=?")?
                            .query_map(rusqlite::params![a, t], |r| r.get(0))?
                            .collect::<Result<Vec<String>, _>>()?,
                    )
                }
            })
            .await
            .map_err(db_err)?;
        for id in ids {
            out.push(DeleteTarget {
                id,
                ..Default::default()
            });
        }
    }
    Ok(out)
}

/// Reconcile an `uncertain` send against the server's own index (P6.1).
///
/// The prepared message carries a stable RFC Message-ID; when a copy of that
/// message exists in Sent, the operation is provably done. An empty result is
/// *not* proof of non-delivery — the caller keeps the operation uncertain and
/// re-checks on the bounded schedule.
///
/// Its own draft carries the same Message-ID, so only the Sent mailbox is asked
/// (All Mail holds the draft as well), and a copy marked as a draft never
/// counts: taking one for a receipt would report mail as sent that never left.
pub async fn sent_by_rfc_message_id(
    pool: &ImapPool,
    folders: &FolderMap,
    rfc_message_id: &str,
) -> Result<Option<(String, String)>, SiftError> {
    let wanted = crate::outgoing::bare_message_id(rfc_message_id).to_string();
    if wanted.is_empty() {
        return Ok(None);
    }
    let Some(name) = folders.name_for_role("sent").map(str::to_string) else {
        return Ok(None);
    };
    let mut w = pool.with_selected_worker(&name, true, &no_cancel()).await?;
    let uids = w.conn().uid_search_header("Message-ID", &wanted).await?;
    if uids.is_empty() {
        return Ok(None);
    }
    let items = super::conn::FetchItems::new()
        .uid()
        .flags()
        .gmail_labels()
        .gmail_msgid();
    let set = super::message::uid_set(&uids, uids.len());
    for (uid, attrs) in w.conn().uid_fetch_items(&set, &items).await? {
        let mut draft = false;
        let mut hex = String::new();
        for attr in attrs {
            match attr {
                super::proto::FetchAttr::Flags(names)
                | super::proto::FetchAttr::GmailLabels(names) => {
                    draft |= names.iter().any(|n| n.eq_ignore_ascii_case("\\Draft"));
                }
                super::proto::FetchAttr::GmailMsgId(id) => hex = format!("{id:x}"),
                _ => {}
            }
        }
        if draft {
            continue;
        }
        if hex.is_empty() {
            hex = format!("sent:{uid}");
        }
        return Ok(Some((hex, String::new())));
    }
    Ok(None)
}

/// Stable locator for an IMAP draft: `uidvalidity:uid:hex-message-id`.
///
/// A UID is only meaningful inside its UIDVALIDITY epoch, so the epoch travels
/// with it. When the epoch later differs, the draft is re-located by its stable
/// Gmail message id instead of expunging whatever now holds that UID (P1.3/P5.2:
/// an old UID must never address a different message).
pub fn encode_draft_locator(uidvalidity: u32, uid: u32, hex_msgid: &str) -> String {
    format!("{uidvalidity}:{uid}:{hex_msgid}")
}

/// Decode a draft locator. Anything else (an older build stored a bare hex
/// message id) returns `None`, and callers fall back to id-based lookup.
pub fn decode_draft_locator(s: &str) -> Option<(u32, u32, String)> {
    let mut parts = s.splitn(3, ':');
    let uidvalidity = parts.next()?.parse::<u32>().ok()?;
    let uid = parts.next()?.parse::<u32>().ok()?;
    let hex = parts.next().unwrap_or_default().to_string();
    Some((uidvalidity, uid, hex))
}

/// Draft upsert: APPEND to Drafts with (\Draft \Seen), resolve the copy to a
/// stable locator, then delete the previous revision.
///
/// Ordering is deliberate: the replacement is appended **before** the previous
/// draft is deleted, so an interruption can only leave a duplicate, never
/// nothing. An ambiguous APPEND (the connection dropped, or the server
/// completed the transfer without APPENDUID) is reconciled by the Message-ID
/// the message was built with — stable for the draft's lineage — so a retry
/// adopts the copy that already landed instead of appending a second one.
pub async fn draft_upsert(
    pool: &ImapPool,
    db: &Db,
    folders: &FolderMap,
    account_id: &str,
    prev_remote: Option<&str>,
    raw: &[u8],
    rfc_message_id: &str,
) -> Result<crate::dto::RemoteDraft, SiftError> {
    let drafts = folders
        .name_for_role("drafts")
        .unwrap_or(&folders.all)
        .to_string();
    let appended = {
        let mut guard = pool.worker().await?;
        let conn = guard.as_mut().expect("connected");
        conn.append(&drafts, &["\\Draft".to_string(), "\\Seen".to_string()], raw)
            .await
    };
    let (uidvalidity, uid, leftovers) = match appended {
        Ok((uidvalidity, uid)) => (Some(uidvalidity), uid, Vec::new()),
        Err(e) => {
            // The APPEND may or may not have landed. Reconcile by Message-ID
            // before deciding: adopting a landed copy is correct, and if
            // nothing landed the error propagates and the outbox retries.
            log::warn!("IMAP draft APPEND was ambiguous ({e}); reconciling by Message-ID");
            let copies = find_draft_copies(pool, &drafts, rfc_message_id).await;
            match copies.split_first() {
                Some((first, rest)) => (None, *first, rest.to_vec()),
                None => {
                    return Err(SiftError::app(
                        "draft_sync_failed",
                        "Gmail did not confirm saving this draft. Sift will retry.",
                        true,
                    ))
                }
            }
        }
    };
    // One draft per lineage: a copy left behind by an earlier ambiguous APPEND
    // is expunged now that this revision is confirmed.
    for other in leftovers {
        let _ = expunge_uid(pool, db, account_id, &drafts, other).await;
    }

    // The next sync stores the copy with its UID, like any other new message.
    let hex = resolve_hex(pool, &drafts, uid).await;
    if let Some(prev) = prev_remote {
        if let Err(e) = draft_delete(pool, db, folders, account_id, prev).await {
            // Two copies of one draft are a duplicate to whoever looks in Gmail.
            log::info!("the older copy of a draft will be removed later: {e}");
            let _ = db.outbox_enqueue_draft_delete(account_id, prev).await;
        }
    }
    Ok(crate::dto::RemoteDraft {
        remote_draft_id: encode_draft_locator(uidvalidity.unwrap_or_default(), uid, &hex),
        message_id: (!hex.is_empty()).then(|| hex.clone()),
        thread_id: None,
        rfc_message_id: Some(rfc_message_id.to_string()),
    })
}

/// UIDs of draft copies carrying this Message-ID in the Drafts mailbox.
async fn find_draft_copies(pool: &ImapPool, drafts: &str, rfc_message_id: &str) -> Vec<u32> {
    let id = crate::outgoing::bare_message_id(rfc_message_id).to_string();
    if id.is_empty() {
        return Vec::new();
    }
    let Ok(mut w) = pool.with_selected_worker(drafts, true, &no_cancel()).await else {
        return Vec::new();
    };
    w.conn()
        .uid_search_header("Message-ID", &format!("<{id}>"))
        .await
        .unwrap_or_default()
}

/// The Gmail message id of a freshly appended draft, which lets the locator
/// re-locate it after a UIDVALIDITY change. Empty when the server has no
/// X-GM-MSGID (a non-Gmail server); the Message-ID is then the only key.
async fn resolve_hex(pool: &ImapPool, drafts: &str, uid: u32) -> String {
    let Ok(mut w) = pool.with_selected_worker(drafts, true, &no_cancel()).await else {
        return String::new();
    };
    let Ok(fetched) = w
        .conn()
        .uid_fetch_items(
            &uid.to_string(),
            &super::conn::FetchItems::new().gmail_msgid(),
        )
        .await
    else {
        return String::new();
    };
    fetched
        .into_iter()
        .find_map(|(_, attrs)| {
            attrs.into_iter().find_map(|a| match a {
                super::proto::FetchAttr::GmailMsgId(id) => Some(id),
                _ => None,
            })
        })
        .map(|id| format!("{id:x}"))
        .unwrap_or_default()
}

/// Flag and expunge one draft UID in the Drafts mailbox.
async fn expunge_uid(
    pool: &ImapPool,
    db: &Db,
    account_id: &str,
    drafts: &str,
    uid: u32,
) -> Result<(), SiftError> {
    let mut w = pool
        .with_selected_worker(drafts, false, &no_cancel())
        .await?;
    let conn = w.conn();
    let set = super::message::uid_set(&[uid], 1);
    let _ = conn
        .uid_store(&set, "+FLAGS", &["\\Deleted".to_string()])
        .await;
    match conn.uid_expunge(Some(&set)).await {
        Ok(()) => {}
        Err(SiftError::App { message, .. }) if already_applied(&message) => {}
        Err(e) => return Err(e),
    }
    let _ = db
        .imap_delete_uids(account_id, "drafts", &[uid as i64])
        .await;
    Ok(())
}

/// Draft delete: expunge the draft's copy in the Drafts mailbox.
///
/// The locator's UID is used only while its UIDVALIDITY epoch still matches the
/// folder; otherwise the draft is re-located by its stable Gmail message id. A
/// draft that is already gone is a success.
pub async fn draft_delete(
    pool: &ImapPool,
    db: &Db,
    folders: &FolderMap,
    account_id: &str,
    remote_id: &str,
) -> Result<(), SiftError> {
    let drafts = folders
        .name_for_role("drafts")
        .unwrap_or(&folders.all)
        .to_string();
    let locator = decode_draft_locator(remote_id);
    let uid = {
        let mut w = pool
            .with_selected_worker(&drafts, false, &no_cancel())
            .await?;
        // 1. The locator's UID, while its epoch is the one the folder has.
        let known = match &locator {
            Some((uidvalidity, uid, _)) if *uidvalidity == w.info().uidvalidity => Some(*uid),
            _ => None,
        };
        // 2. Re-locate by the stable Gmail message id.
        let hex = locator
            .map(|(_, _, hex)| hex)
            .filter(|h| !h.is_empty())
            .or_else(|| (!remote_id.contains(':')).then(|| remote_id.to_string()));
        match (known, hex.and_then(|h| ids::from_hex(&h))) {
            (Some(uid), _) => Some(uid),
            (None, Some(id)) => w.conn().uid_search_gmmsgid(id).await?.first().copied(),
            (None, None) => None,
        }
    };
    match uid {
        Some(u) => expunge_uid(pool, db, account_id, &drafts, u).await,
        // Already deleted elsewhere: nothing to do, and nothing to report.
        None => Ok(()),
    }
}
