//! What is kept: the calendars without their addresses, the answers that were
//! given, and the hours the user works.

use super::event::Answer;
use super::invite::Delivery;
use crate::db::Db;
use crate::errors::SiftError;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const COLORS: [&str; 8] = [
    "blue", "indigo", "violet", "rose", "orange", "green", "teal", "graphite",
];

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

/// A calendar as the interface sees it. There is no way to read the address
/// back, not even for the interface.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarRow {
    pub id: String,
    pub name: String,
    pub color: String,
    pub fetched_at: Option<i64>,
    pub error: Option<String>,
}

/// What to tell the server, so it only sends what changed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Version {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

pub async fn calendars(db: &Db) -> Result<Vec<CalendarRow>, SiftError> {
    db.read(|c| {
        let mut s = c.prepare(
            "SELECT id, name, color, fetched_at, error FROM calendars ORDER BY created_at, id",
        )?;
        let rows = s.query_map([], |r| {
            Ok(CalendarRow {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                fetched_at: r.get(3)?,
                error: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
    .await
    .map_err(db_error)
}

pub async fn add(db: &Db, id: &str, name: &str, color: &str) -> Result<(), SiftError> {
    let (id, name, color) = (id.to_string(), clean_name(name), clean_color(color));
    db.write(move |c| {
        c.execute(
            "INSERT INTO calendars (id, name, color, created_at) VALUES (?,?,?,?)",
            params![id, name, color, crate::db::now_ms()],
        )?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

pub async fn update(
    db: &Db,
    id: &str,
    name: Option<String>,
    color: Option<String>,
) -> Result<(), SiftError> {
    let id = id.to_string();
    let name = name.map(|n| clean_name(&n)).filter(|n| !n.is_empty());
    let color = color.map(|c| clean_color(&c));
    db.write(move |c| {
        c.execute(
            "UPDATE calendars SET name=COALESCE(?2,name), color=COALESCE(?3,color) WHERE id=?1",
            params![id, name, color],
        )?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

pub async fn remove(db: &Db, id: &str) -> Result<(), SiftError> {
    let id = id.to_string();
    db.write(move |c| {
        c.execute("DELETE FROM calendars WHERE id=?", params![id])?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

fn clean_name(name: &str) -> String {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    name.chars().take(60).collect()
}

fn clean_color(color: &str) -> String {
    let known = COLORS.iter().find(|c| **c == color);
    known.unwrap_or(&COLORS[0]).to_string()
}

pub async fn version(db: &Db, id: &str) -> Result<Version, SiftError> {
    let id = id.to_string();
    db.read(move |c| {
        Ok(c.query_row(
            "SELECT etag, last_modified FROM calendars WHERE id=? AND ics_z IS NOT NULL",
            params![id],
            |r| {
                Ok(Version {
                    etag: r.get(0)?,
                    last_modified: r.get(1)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
    })
    .await
    .map_err(db_error)
}

/// Keep a new copy.
pub async fn save(db: &Db, id: &str, text: String, version: Version) -> Result<(), SiftError> {
    let id = id.to_string();
    db.write(move |c| {
        let packed = zstd::encode_all(text.as_bytes(), 3)?;
        c.execute(
            "UPDATE calendars SET ics_z=?2, etag=?3, last_modified=?4, fetched_at=?5, error=NULL WHERE id=?1",
            params![id, packed, version.etag, version.last_modified, crate::db::now_ms()],
        )?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// The server says the copy is still current, or why it could not be asked.
pub async fn checked(db: &Db, id: &str, error: Option<String>) -> Result<(), SiftError> {
    let id = id.to_string();
    db.write(move |c| {
        match error {
            Some(error) => c.execute(
                "UPDATE calendars SET error=?2 WHERE id=?1",
                params![id, error],
            )?,
            None => c.execute(
                "UPDATE calendars SET error=NULL, fetched_at=?2 WHERE id=?1",
                params![id, crate::db::now_ms()],
            )?,
        };
        Ok(())
    })
    .await
    .map_err(db_error)
}

pub async fn copy(db: &Db, id: &str) -> Result<Option<String>, SiftError> {
    let id = id.to_string();
    db.read(move |c| {
        let packed: Option<Vec<u8>> = c
            .query_row("SELECT ics_z FROM calendars WHERE id=?", params![id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        Ok(match packed {
            Some(packed) => {
                Some(String::from_utf8_lossy(&zstd::decode_all(&*packed)?).into_owned())
            }
            None => None,
        })
    })
    .await
    .map_err(db_error)
}

/// An answer the user gave from here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Given {
    pub answer: Answer,
    pub sequence: i64,
    pub op_id: i64,
    pub delivery: Option<Delivery>,
}

pub struct NewAnswer {
    pub account_id: String,
    pub uid: String,
    pub occurrence: String,
    pub sequence: i64,
    pub answer: Answer,
    pub op_id: i64,
}

pub async fn remember_answer(db: &Db, a: NewAnswer) -> Result<(), SiftError> {
    db.write(move |c| {
        c.execute(
            "INSERT INTO invite_answers (account_id, uid, recurrence_id, sequence, answer, answered_at, op_id)
             VALUES (?,?,?,?,?,?,?)",
            params![
                a.account_id,
                a.uid,
                a.occurrence,
                a.sequence,
                a.answer.as_ics(),
                crate::db::now_ms(),
                a.op_id
            ],
        )?;
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// Give up a message that could not be sent. Returns the draft it was made from.
pub async fn drop_failed(db: &Db, op_id: i64) -> Result<Option<String>, SiftError> {
    db.write(move |c| {
        let changed = c.execute(
            "UPDATE outbox_ops SET state='cancelled', failure_code='undone', operation_key=NULL
             WHERE id=? AND state='failed'",
            params![op_id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        let payload: String = c.query_row(
            "SELECT payload FROM outbox_ops WHERE id=?",
            params![op_id],
            |r| r.get(0),
        )?;
        let payload: serde_json::Value = serde_json::from_str(&payload).unwrap_or_default();
        Ok(payload["localId"].as_str().map(String::from))
    })
    .await
    .map_err(db_error)
}

/// The last answer to an event. Its message may still be waiting, or may have
/// failed; one that was sent long ago is no longer in the outbox at all.
pub async fn answer(
    db: &Db,
    account_id: &str,
    uid: &str,
    occurrence: &str,
) -> Result<Option<Given>, SiftError> {
    let (account, uid, occurrence) = (
        account_id.to_string(),
        uid.to_string(),
        occurrence.to_string(),
    );
    db.read(move |c| {
        Ok(c.query_row(
            "SELECT a.answer, a.sequence, a.op_id, o.state FROM invite_answers a
             LEFT JOIN outbox_ops o ON o.id=a.op_id
             WHERE a.account_id=? AND a.uid=? AND a.recurrence_id=? ORDER BY a.id DESC LIMIT 1",
            params![account, uid, occurrence],
            |r| {
                let state: Option<String> = r.get(3)?;
                Ok(Given {
                    answer: Answer::read(&r.get::<_, String>(0)?),
                    sequence: r.get(1)?,
                    op_id: r.get(2)?,
                    delivery: match state.as_deref() {
                        Some("pending") => Some(Delivery::Waiting),
                        Some("failed") => Some(Delivery::Failed),
                        _ => None,
                    },
                })
            },
        )
        .optional()?)
    })
    .await
    .map_err(db_error)
}

/// When the user can meet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hours {
    /// 1 is Monday, 7 is Sunday.
    pub days: Vec<u32>,
    /// Minutes after midnight.
    pub start: u32,
    pub end: u32,
    /// How long a meeting usually is, in minutes.
    pub length: u32,
}

impl Default for Hours {
    fn default() -> Self {
        Self {
            days: vec![1, 2, 3, 4, 5],
            start: 9 * 60,
            end: 17 * 60,
            length: 30,
        }
    }
}

const HOURS: &str = "calendar_hours";

pub async fn hours(db: &Db) -> Result<Hours, SiftError> {
    let saved = db.setting_get_raw(HOURS).await.map_err(db_error)?;
    Ok(saved
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

pub async fn set_hours(db: &Db, mut hours: Hours) -> Result<(), SiftError> {
    hours.days.retain(|d| (1..=7).contains(d));
    hours.days.sort_unstable();
    hours.days.dedup();
    if hours.start >= hours.end || hours.end > 24 * 60 {
        return Err(SiftError::app(
            "calendar",
            "The day has to end after it starts.",
            false,
        ));
    }
    hours.length = hours.length.clamp(5, 8 * 60);
    let json = serde_json::to_string(&hours)?;
    db.setting_set_raw(HOURS, &json).await.map_err(db_error)
}
