//! Every file in the mailbox, newest first.
//!
//! What counts as a file is decided here, in one place: what somebody attached
//! for the reader to keep. The logo of a signature, an invitation that is shown
//! as a card and the signature of a signed message are not files to anybody.

use crate::attachments::naming::is_executable_like;
use crate::db::Db;
use crate::dto::Address;
use crate::errors::SiftError;
use anyhow::Result;
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};

/// Files in one answer. The list asks for more when its end comes near.
const PAGE: usize = 100;
/// A picture in the text of a message is a logo until it is as big as a photo.
const PHOTO: i64 = 100 * 1024;
/// Smaller than this, an attached picture is an icon or a line.
const TINY: i64 = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Pdf,
    Picture,
    Document,
    Sheet,
    Other,
}

/// Where a file stands in the list. The next page starts after the last one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    // In the order the list is sorted by.
    pub at: i64,
    pub account_id: String,
    pub message_id: String,
    pub attachment_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    #[serde(flatten)]
    pub place: Place,
    pub thread_id: String,
    pub name: Option<String>,
    pub mime: String,
    pub size: i64,
    pub kind: Kind,
    pub subject: String,
    /// Whoever sent it, or the people it was sent to when the user did.
    pub people: Vec<Address>,
    pub sent: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub files: Vec<File>,
    pub more: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Wanted {
    pub account_ids: Vec<String>,
    pub kind: Option<Kind>,
    /// Words of the name or of a person, in any order.
    pub text: String,
    pub after: Option<Place>,
}

pub async fn page(db: &Db, wanted: Wanted) -> Result<Page, SiftError> {
    db.read(move |c| find(c, &wanted, PAGE))
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))
}

fn find(c: &Connection, wanted: &Wanted, limit: usize) -> Result<Page> {
    let words: Vec<String> = wanted
        .text
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut files = vec![];
    // Each account is in order by itself, so none has to give more than a page.
    for account in &wanted.account_ids {
        files.extend(of_account(c, account, wanted, &words, limit + 1)?);
    }
    files.sort_by(|a, b| b.place.cmp(&a.place));
    let more = files.len() > limit;
    files.truncate(limit);
    Ok(Page { files, more })
}

/// Walks the messages with attachments from new to old. The rows come one by
/// one and the walk ends when there are enough, so there is nothing to sort
/// but the files of the same moment.
const WALK: &str = "SELECT m.internal_date, m.account_id, m.id, a.id, m.thread_id, a.filename, a.mime,
        a.size, a.is_inline, a.content_id IS NOT NULL, m.subject, m.is_sent_by_me,
        m.from_name, m.from_email, CASE WHEN m.is_sent_by_me=1 THEN m.to_json ELSE '[]' END
    FROM messages m INDEXED BY messages_attachment_date_idx
    CROSS JOIN threads t ON t.account_id=m.account_id AND t.id=m.thread_id AND t.in_trash=0 AND t.in_spam=0
    CROSS JOIN attachments a ON a.account_id=m.account_id AND a.message_id=m.id
    WHERE m.account_id=?1 AND m.has_attachments=1 AND m.is_draft=0 AND m.internal_date<=?2
      AND m.label_ids NOT LIKE '%\"TRASH\"%' AND m.label_ids NOT LIKE '%\"SPAM\"%'
    ORDER BY m.internal_date DESC, m.id DESC, a.id DESC";

fn of_account(
    c: &Connection,
    account: &str,
    wanted: &Wanted,
    words: &[String],
    limit: usize,
) -> Result<Vec<File>> {
    let from = wanted.after.as_ref().map_or(i64::MAX, |p| p.at);
    let mut statement = c.prepare_cached(WALK)?;
    let mut rows = statement.query(params![account, from])?;
    let mut found = vec![];
    while let Some(row) = rows.next()? {
        let Some(file) = file(row)? else { continue };
        let seen = wanted.after.as_ref().is_some_and(|p| file.place >= *p);
        if seen || wanted.kind.is_some_and(|k| k != file.kind) || !says(&file, words) {
            continue;
        }
        found.push(file);
        if found.len() == limit {
            break;
        }
    }
    Ok(found)
}

fn file(r: &Row<'_>) -> rusqlite::Result<Option<File>> {
    let name: Option<String> = r.get(5)?;
    let name = name.filter(|n| !n.trim().is_empty());
    let mime: String = r.get(6)?;
    let size: i64 = r.get(7)?;
    let kind = kind_of(name.as_deref(), &mime);
    let in_text = r.get::<_, bool>(8)?;
    if !is_file(name.as_deref(), &mime, kind, size, in_text, r.get(9)?) {
        return Ok(None);
    }
    let sent: bool = r.get(11)?;
    let people = if sent {
        serde_json::from_str(&r.get::<_, String>(14)?).unwrap_or_default()
    } else {
        vec![Address {
            n: r.get(12)?,
            e: r.get::<_, Option<String>>(13)?.unwrap_or_default(),
            me: None,
        }]
    };
    Ok(Some(File {
        place: Place {
            at: r.get(0)?,
            account_id: r.get(1)?,
            message_id: r.get(2)?,
            attachment_id: r.get(3)?,
        },
        thread_id: r.get(4)?,
        name,
        mime,
        size,
        kind,
        subject: r.get(10)?,
        people,
        sent,
    }))
}

fn is_file(
    name: Option<&str>,
    mime: &str,
    kind: Kind,
    size: i64,
    in_text: bool,
    has_content_id: bool,
) -> bool {
    let mime = mime.to_lowercase();
    let ending = ending(name.unwrap_or_default());
    if mime.starts_with("text/calendar")
        || matches!(ending.as_str(), "ics" | "p7s" | "asc")
        || mime.contains("pkcs7-signature")
        || mime.contains("pgp-signature")
    {
        return false;
    }
    if kind == Kind::Picture {
        // Apple Mail puts photos in the text too, but only what the text itself
        // shows, like a logo, has a content id.
        return size
            >= if in_text && has_content_id {
                PHOTO
            } else {
                TINY
            };
    }
    // Some programs send every file as part of the text. One with a name is a file.
    !in_text || name.is_some()
}

fn ending(name: &str) -> String {
    match name.trim().rsplit_once('.') {
        Some((_, ending)) => ending.to_lowercase(),
        None => String::new(),
    }
}

/// By the name first: many programs send everything as “octet-stream”.
fn kind_of(name: Option<&str>, mime: &str) -> Kind {
    let name = name.unwrap_or_default();
    match ending(name).as_str() {
        "pdf" => return Kind::Pdf,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "heif" | "tif" | "tiff" | "bmp"
        | "svg" | "avif" => return Kind::Picture,
        "doc" | "docx" | "docm" | "dot" | "dotx" | "odt" | "rtf" | "txt" | "md" | "pages"
        | "ppt" | "pptx" | "pps" | "ppsx" | "odp" | "key" | "epub" => return Kind::Document,
        "xls" | "xlsx" | "xlsm" | "xlsb" | "ods" | "csv" | "tsv" | "numbers" => return Kind::Sheet,
        "zip" | "html" | "htm" | "eml" => return Kind::Other,
        // Says nothing, and many programs give it to everything.
        "bin" => {}
        // A program that says it is a picture is still a program.
        _ if is_executable_like(name) => return Kind::Other,
        _ => {}
    }
    let mime = mime.to_lowercase();
    if mime.starts_with("application/pdf") {
        Kind::Pdf
    } else if mime.starts_with("image/") {
        Kind::Picture
    } else if mime.contains("spreadsheet") || mime.contains("excel") || mime.contains("csv") {
        Kind::Sheet
    } else if mime.contains("word")
        || mime.contains("opendocument.text")
        || mime.contains("presentation")
        || mime.contains("powerpoint")
        || mime.contains("rtf")
        || mime.starts_with("text/plain")
    {
        Kind::Document
    } else {
        Kind::Other
    }
}

fn says(file: &File, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let mut all = file.name.clone().unwrap_or_default();
    for p in &file.people {
        all.push('\n');
        all.push_str(p.n.as_deref().unwrap_or_default());
        all.push('\n');
        all.push_str(&p.e);
    }
    let all = all.to_lowercase();
    words.iter().all(|w| all.contains(w.as_str()))
}

#[cfg(test)]
mod tests;
