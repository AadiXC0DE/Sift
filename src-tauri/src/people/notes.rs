//! What the user wrote down about a person. It is theirs alone: it is never
//! synced, and goes to an AI only where `docs/ai.md` says so.

use super::plain;
use crate::db::Db;
use crate::errors::SiftError;
use anyhow::Result;
use rusqlite::{params, params_from_iter, Connection};

const LONGEST: usize = 4_000;

fn kept(c: &Connection, people: &[String]) -> Result<Vec<(String, String)>> {
    let holes = vec!["?"; people.len()].join(",");
    let mut s = c.prepare(&format!(
        "SELECT address, note FROM person_notes WHERE address IN ({holes}) ORDER BY updated_at DESC"
    ))?;
    let rows = s.query_map(params_from_iter(people.iter()), |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The note about the person with these addresses, or nothing. Two that were
/// written before the addresses were known to belong together are both shown.
pub(super) fn read(c: &Connection, people: &[String]) -> Result<String> {
    let notes: Vec<String> = kept(c, people)?.into_iter().map(|(_, n)| n).collect();
    Ok(notes.join("\n\n"))
}

/// Replace the note about a person. An empty one is removed.
pub async fn write(db: &Db, people: &[String], note: &str) -> Result<(), SiftError> {
    let people: Vec<String> = people.iter().map(|p| plain(p)).collect();
    if people.is_empty() || people.iter().any(|p| !p.contains('@')) {
        return Err(SiftError::NotFound("person".into()));
    }
    let note = note.trim_end().to_string();
    if note.chars().count() > LONGEST {
        return Err(SiftError::app(
            "note",
            "This note is too long. Keep it under 4,000 characters.",
            false,
        ));
    }
    db.write(move |c| {
        let kept = kept(c, &people)?;
        let holes = vec!["?"; people.len()].join(",");
        c.execute(
            &format!("DELETE FROM person_notes WHERE address IN ({holes})"),
            params_from_iter(people.iter()),
        )?;
        if !note.trim().is_empty() {
            // It stays with the address it was written for.
            let address = kept.first().map_or(&people[0], |(address, _)| address);
            c.execute(
                "INSERT INTO person_notes (address, note, updated_at) VALUES (?,?,?)",
                params![address, note, crate::db::now_ms()],
            )?;
        }
        Ok(())
    })
    .await
    .map_err(|e| SiftError::app("db", e.to_string(), false))
}

/// The note about whoever has this address, for a message to them.
pub async fn about(db: &Db, email: &str) -> Result<Option<String>, SiftError> {
    let email = plain(email);
    let note = db.read(move |c| {
        // Most people have no note, and then nothing else is looked up.
        let any: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM person_notes)", [], |r| {
            r.get(0)
        })?;
        if !any {
            return Ok(String::new());
        }
        read(c, &super::addresses(c, &email)?)
    });
    let note = note
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(Some(note).filter(|n| !n.is_empty()))
}
