//! Reads the headers of stored mail again, once.
//!
//! Before 2.1 Sift kept no recipients and got names and subjects in other
//! character sets than UTF-8 wrong. Mail that is stored already is not
//! fetched again by a sync, so migration 0024 made a list of what to repair,
//! and this works through it in the background, the newest first. 0031 added
//! mail without a word about its sender.

use crate::db::Db;
use crate::provider::gmail::mime::{addresses_json, decode_rfc2047, parse_addrs, references_json};
use crate::provider::Provider;
use crate::sync::backfill::BackfillGate;
use anyhow::Result;
use rusqlite::params;
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::Ordering;

/// Messages in one request, and requests in one go.
const BATCH: usize = 200;
const BATCHES: usize = 5;

/// What the header fields of a message say, the way it is stored.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Headers {
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub to_json: String,
    pub cc_json: String,
    pub bcc_json: String,
    pub references_json: String,
    pub subject: String,
    /// What Gmail found out about the sender. See `faces/trust.rs`.
    pub auth_results: Option<String>,
}

impl Headers {
    /// Who it is from, as a person would say it.
    pub fn sender(&self) -> String {
        let name = self.from_name.as_ref().or(self.from_email.as_ref());
        name.cloned().unwrap_or_default()
    }

    /// From fields by their name in lower case.
    pub fn read(fields: &HashMap<String, String>) -> Self {
        let get = |name: &str| fields.get(name).map(String::as_str).unwrap_or("");
        let from = parse_addrs(get("from")).into_iter().next();
        let (from_name, from_email) = from.map_or((None, None), |(n, e)| (n, Some(e)));
        Self {
            from_name,
            from_email,
            to_json: addresses_json(get("to")),
            cc_json: addresses_json(get("cc")),
            bcc_json: addresses_json(get("bcc")),
            references_json: references_json(get("references")),
            subject: decode_rfc2047(get("subject")),
            auth_results: fields.get("authentication-results").cloned(),
        }
    }
}

/// Repair some of an account's mail. Returns how many are done; 0 at the end,
/// or when somebody is waiting for something else.
pub async fn repair(
    db: &Db,
    account_id: &str,
    provider: &dyn Provider,
    gate: &BackfillGate,
) -> Result<usize> {
    let mut done = 0;
    for _ in 0..BATCHES {
        if gate.foreground.load(Ordering::SeqCst) > 0 {
            break;
        }
        let ids = next(db, account_id).await?;
        if ids.is_empty() {
            break;
        }
        let found = provider
            .read_headers(&ids)
            .await
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        done += ids.len();
        put(db, account_id, ids, found).await?;
    }
    Ok(done)
}

async fn next(db: &Db, account_id: &str) -> Result<Vec<String>> {
    let account = account_id.to_string();
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT message_id FROM headers_to_read WHERE account_id=? ORDER BY at DESC LIMIT {BATCH}"
        ))?;
        let rows = s.query_map([account], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
}

/// Store what was found. A message that wasn't is gone from the server, and
/// asking for it again would not help.
async fn put(
    db: &Db,
    account_id: &str,
    asked: Vec<String>,
    found: Vec<(String, Headers)>,
) -> Result<()> {
    let account = account_id.to_string();
    db.write_tx(move |tx| {
        let mut threads = BTreeSet::new();
        for (id, h) in &found {
            if let Some(results) = &h.auth_results {
                tx.execute(
                    "UPDATE messages SET auth_results=?3 WHERE account_id=?1 AND id=?2",
                    params![account, id, results],
                )?;
            }
            // Most are as they should be, and need no second look at their
            // conversation.
            let changed = tx.execute(
                "UPDATE messages SET to_json=?3, cc_json=?4, bcc_json=?5, references_json=?6,
                   subject=CASE WHEN ?7='' THEN subject ELSE ?7 END,
                   from_name=COALESCE(?8, from_name), from_email=COALESCE(?9, from_email)
                 WHERE account_id=?1 AND id=?2
                   AND (to_json, cc_json, bcc_json, references_json, subject, from_name, from_email)
                     IS NOT (?3, ?4, ?5, ?6, CASE WHEN ?7='' THEN subject ELSE ?7 END,
                       COALESCE(?8, from_name), COALESCE(?9, from_email))",
                params![
                    account,
                    id,
                    h.to_json,
                    h.cc_json,
                    h.bcc_json,
                    h.references_json,
                    h.subject,
                    h.from_name,
                    h.from_email
                ],
            )?;
            if changed == 0 {
                continue;
            }
            tx.execute(
                "UPDATE messages_fts SET (subject, from_text, to_text) =
                   (SELECT subject, COALESCE(from_name,'') || ' ' || COALESCE(from_email,''), to_json
                    FROM messages WHERE account_id=?1 AND id=?2)
                 WHERE rowid=(SELECT id FROM fts_rows WHERE account_id=?1 AND message_id=?2)",
                params![account, id],
            )?;
            threads.insert(tx.query_row(
                "SELECT thread_id FROM messages WHERE account_id=? AND id=?",
                params![account, id],
                |r| r.get::<_, String>(0),
            )?);
        }
        for id in &asked {
            tx.execute(
                "DELETE FROM headers_to_read WHERE account_id=? AND message_id=?",
                params![account, id],
            )?;
        }
        for thread in &threads {
            crate::db::threads::recompute_thread_conn(tx, &account, thread)?;
        }
        Ok(())
    })
    .await
}
