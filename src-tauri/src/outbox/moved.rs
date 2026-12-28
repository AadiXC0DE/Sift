//! Changes that came too late: another mail app had moved or deleted the
//! conversation first.
//!
//! Gmail answers such a change like any other, so the operation is done and
//! nothing failed. What gives it away is the next sync: the conversation is not
//! where the change left it, although nothing here moved it since. The user is
//! told once, because the list now looks different from what they did.

use super::db_error;
use crate::actions::PreviousState;
use crate::db::Db;
use crate::errors::SiftError;
use rusqlite::{params, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

/// Tells the interface, with the number of conversations.
pub const EVENT: &str = "outbox:moved";

/// Up to when the finished changes of each account were compared with Gmail.
pub struct Compared {
    /// What finished before the app started is no news.
    start: i64,
    until: Mutex<HashMap<String, i64>>,
}

impl Default for Compared {
    fn default() -> Self {
        Self {
            start: crate::db::now_ms(),
            until: Mutex::default(),
        }
    }
}

impl Compared {
    /// How many conversations a sync that began at `began` found moved. Asked
    /// once: the changes before that are compared then.
    pub async fn moved(&self, db: &Db, account_id: &str, began: i64) -> Result<usize, SiftError> {
        let from = {
            let mut until = self.until.lock().unwrap_or_else(|e| e.into_inner());
            let before = until.insert(account_id.into(), began);
            before.unwrap_or(self.start)
        };
        moved_first(db, account_id, from, began).await
    }
}

/// Where a message is: Trash and Spam are places, everything else is All Mail.
fn place(labels: &[String]) -> Option<&str> {
    let place = labels.iter().find(|l| *l == "TRASH" || *l == "SPAM");
    place.map(String::as_str)
}

async fn moved_first(db: &Db, account_id: &str, from: i64, until: i64) -> Result<usize, SiftError> {
    let account = account_id.to_string();
    let count = db.read(move |c| {
        // Only what the user did themselves: a rule that comes too late has
        // surprised nobody.
        let mut finished = c.prepare(
            "SELECT id, payload, previous_state_json FROM outbox_ops
             WHERE account_id=?1 AND kind='modify_labels' AND state='done' AND undo_group IS NOT NULL
               AND completed_at>?2 AND completed_at<=?3",
        )?;
        let changes: Vec<(i64, String, Option<String>)> = finished
            .query_map(params![account, from, until], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut labels = c.prepare("SELECT label_ids FROM messages WHERE account_id=? AND id=?")?;
        let mut later = c.prepare(
            "SELECT EXISTS(SELECT 1 FROM outbox_ops WHERE account_id=?1 AND id>?2 AND instr(payload, ?3)>0)",
        )?;
        // A conversation was moved when everything in it that was changed was.
        let mut conversations: BTreeMap<(i64, String), bool> = BTreeMap::new();
        for (op, payload, previous) in changes {
            let payload: serde_json::Value = serde_json::from_str(&payload).unwrap_or_default();
            let set = |field: &str| -> Vec<String> {
                serde_json::from_value(payload[field].clone()).unwrap_or_default()
            };
            let (add, remove) = (set("add"), set("remove"));
            // Opening a message marks it as read, which nobody waits for.
            if add.iter().chain(&remove).all(|l| l == "UNREAD") {
                continue;
            }
            for message in PreviousState::parse(previous.as_deref()).messages {
                // One that Sift has just sent has another id once Gmail has it.
                let known = crate::provider::imap::ids::from_hex(&message.id).is_some();
                let named = format!("\"{}\"", message.id);
                if !known || later.query_row(params![account, op, named], |r| r.get(0))? {
                    continue;
                }
                let mut wanted = message.labels;
                wanted.retain(|l| !remove.contains(l));
                wanted.extend(add.iter().cloned());
                let found: Option<String> = labels
                    .query_row([&account, &message.id], |r| r.get(0))
                    .optional()?;
                let moved = match found {
                    Some(json) => {
                        let found: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
                        place(&found) != place(&wanted)
                    }
                    // Deleted for good. From Trash and Spam that is no news.
                    None => place(&wanted).is_none(),
                };
                let all = conversations.entry((op, message.thread)).or_insert(true);
                *all &= moved;
            }
        }
        Ok(conversations.into_values().filter(|moved| *moved).count())
    });
    count.await.map_err(db_error)
}
