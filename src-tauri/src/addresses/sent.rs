//! Did Gmail send a message from the address the user chose?
//!
//! Gmail puts the address of the account in place of a From it doesn't know.
//! Its SMTP server takes the message all the same, so the only sign is the copy
//! it files in Sent. That has the Message-ID Sift gave it, or the id Gmail's
//! interface returned, so nothing here is a guess.

use super::same;
use crate::db::{now_ms, Db};
use anyhow::Result;
use rusqlite::{params, OptionalExtension};

/// How long ago a message may have left. Its copy is there within seconds,
/// unless the computer was off.
const LOOK_BACK_MS: i64 = 7 * 86_400_000;
const DAY_MS: i64 = 86_400_000;

/// A message that left and whose copy has arrived.
struct Copy {
    email: String,
    before: Option<String>,
    sent_as: Option<String>,
    left_at: i64,
}

/// Compare the copies that have arrived since the last look. Returns whether
/// what is known about an address changed.
pub async fn check(db: &Db, account_id: &str) -> Result<bool> {
    let account = account_id.to_string();
    let copies = db.read(move |c| arrived(c, &account)).await?;
    if copies.is_empty() {
        return Ok(false);
    }
    let changed = copies.iter().any(|c| c.before != c.sent_as);
    let account = account_id.to_string();
    db.write_tx(move |tx| {
        for c in &copies {
            // Said once, until one left the way it was written again.
            tx.execute(
                "UPDATE addresses SET told=(told AND sent_as IS NOT NULL), sent_as=?3, checked_at=?4
                 WHERE account_id=?1 AND email=?2",
                params![account, c.email, c.sent_as, c.left_at],
            )?;
        }
        Ok(())
    })
    .await?;
    Ok(changed)
}

fn arrived(c: &rusqlite::Connection, account: &str) -> Result<Vec<Copy>> {
    let mut left = c.prepare_cached(
        "SELECT a.email, a.sent_as, o.completed_at, COALESCE(o.rfc_message_id,''),
           COALESCE(json_extract(o.result_json,'$.providerId'),'')
         FROM addresses a JOIN outbox_ops o ON o.account_id=a.account_id AND o.kind='send'
           AND o.state='done' AND o.completed_at>max(a.checked_at, ?2)
           AND lower(json_extract(o.payload,'$.from'))=lower(a.email)
         WHERE a.account_id=?1 ORDER BY o.completed_at",
    )?;
    let mut copy = c.prepare_cached(
        "SELECT from_email FROM messages WHERE account_id=?1 AND is_sent_by_me=1 AND is_draft=0
           AND internal_date>?2 AND from_email LIKE '%_@_%'
           AND (id=?3 OR (?4<>'' AND trim(rfc_message_id,'<>')=trim(?4,'<>'))) LIMIT 1",
    )?;
    let rows = left.query_map(params![account, now_ms() - LOOK_BACK_MS], |r| {
        let found = Copy {
            email: r.get(0)?,
            before: r.get(1)?,
            sent_as: None,
            left_at: r.get(2)?,
        };
        Ok((found, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
    })?;
    let mut found = vec![];
    for row in rows {
        let (mut sent, rfc, id) = row?;
        let from: Option<String> = copy
            .query_row(params![account, sent.left_at - DAY_MS, id, rfc], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(from) = from {
            sent.sent_as = (!same(&from, &sent.email)).then_some(from);
            found.push(sent);
        }
    }
    Ok(found)
}
