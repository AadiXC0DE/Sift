//! The rows behind it: `changed_drafts` and `lessons`.

use super::{Pair, KEPT, MAX_CHARS, MOST};
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use rusqlite::params;
use serde::Serialize;

/// Something Sift learned, in a sentence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lesson {
    pub id: i64,
    pub text: String,
    /// The user has looked at it.
    pub seen: bool,
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

pub(super) async fn add_pair(
    db: &Db,
    account_id: &str,
    written: String,
    sent: String,
) -> Result<(), SiftError> {
    let account_id = account_id.to_string();
    db.write(move |c| {
        c.execute(
            "INSERT INTO changed_drafts (account_id,written,sent,at) VALUES (?,?,?,?)",
            params![account_id, written, sent, now_ms()],
        )?;
        c.execute(
            "DELETE FROM changed_drafts WHERE id NOT IN (SELECT id FROM changed_drafts ORDER BY id DESC LIMIT ?)",
            [KEPT as i64],
        )?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// The newest first.
pub(super) async fn pairs(db: &Db, limit: usize) -> Result<Vec<Pair>, SiftError> {
    db.read(move |c| {
        let mut s = c.prepare(
            "SELECT id,account_id,written,sent,at FROM changed_drafts ORDER BY id DESC LIMIT ?",
        )?;
        let rows = s.query_map([limit as i64], |r| {
            Ok(Pair {
                id: r.get(0)?,
                account_id: r.get(1)?,
                written: r.get(2)?,
                sent: r.get(3)?,
                at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

pub async fn forget_pairs(db: &Db) -> Result<(), SiftError> {
    db.write(|c| {
        c.execute("DELETE FROM changed_drafts", [])?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// Forget what came from accounts that are kept away from AI from now on.
pub async fn forget_accounts(db: &Db, accounts: Vec<String>) -> Result<(), SiftError> {
    db.write(move |c| {
        for id in accounts {
            c.execute("DELETE FROM changed_drafts WHERE account_id=?", [&id])?;
            c.execute("DELETE FROM lessons WHERE account_id=?", [&id])?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

pub async fn all(db: &Db) -> Result<Vec<Lesson>, SiftError> {
    db.read(|c| {
        let mut s = c.prepare("SELECT id,text,seen FROM lessons ORDER BY id DESC")?;
        let rows = s.query_map([], |r| {
            Ok(Lesson {
                id: r.get(0)?,
                text: r.get(1)?,
                seen: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// For whoever writes as the user: one sentence per line.
pub async fn texts(db: &Db) -> Result<String, SiftError> {
    let all = all(db).await?;
    Ok(all.into_iter().map(|l| l.text + "\n").collect())
}

/// What came out of some pairs. They have said what they can, so they go.
pub(super) async fn learned(
    db: &Db,
    pairs: &[Pair],
    lessons: Vec<(String, Option<i64>)>,
) -> Result<(), SiftError> {
    let account = pairs.first().map(|p| p.account_id.clone());
    let pairs: Vec<i64> = pairs.iter().map(|p| p.id).collect();
    db.write(move |c| {
        for (text, instead_of) in lessons {
            if let Some(id) = instead_of {
                c.execute(
                    "UPDATE OR IGNORE lessons SET text=?, account_id=?, seen=0 WHERE id=?",
                    params![text, account, id],
                )?;
                continue;
            }
            let full: bool =
                c.query_row("SELECT count(*)>=? FROM lessons", [MOST as i64], |r| {
                    r.get(0)
                })?;
            if !full {
                c.execute(
                    "INSERT OR IGNORE INTO lessons (text,account_id,at) VALUES (?,?,?)",
                    params![text, account, now_ms()],
                )?;
            }
        }
        for id in pairs {
            c.execute("DELETE FROM changed_drafts WHERE id=?", [id])?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// The user writes one down, or puts one right.
pub async fn put(db: &Db, id: Option<i64>, text: &str) -> Result<(), SiftError> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = crate::ai::text::clip(&text, MAX_CHARS);
    db.write(move |c| {
        match (id, text.is_empty()) {
            (Some(id), true) => c.execute("DELETE FROM lessons WHERE id=?", [id])?,
            (None, true) => 0,
            (Some(id), false) => c.execute(
                "UPDATE OR IGNORE lessons SET text=?, seen=1 WHERE id=?",
                params![text, id],
            )?,
            (None, false) => c.execute(
                "INSERT OR IGNORE INTO lessons (text,at,seen) VALUES (?,?,1)",
                params![text, now_ms()],
            )?,
        };
        Ok(())
    })
    .await
    .map_err(db_error)
}

pub async fn remove(db: &Db, id: i64) -> Result<(), SiftError> {
    put(db, Some(id), "").await
}

pub async fn seen(db: &Db) -> Result<(), SiftError> {
    db.write(|c| {
        c.execute("UPDATE lessons SET seen=1 WHERE seen=0", [])?;
        Ok(())
    })
    .await
    .map_err(db_error)
}
