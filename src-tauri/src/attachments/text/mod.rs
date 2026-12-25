//! What an attached file says: the text of PDF, Word, Excel and plain files,
//! for search and for the AI features.
//!
//! The files come from strangers, so nothing here trusts them. Reading happens
//! on this computer, without a network, on a thread of its own with a stack
//! that is large enough, a time limit, and limits on what is unpacked and kept.
//! A file that breaks a limit counts as unreadable; mail is never held up by
//! one. A row is written before the reading starts, so a file that takes the
//! whole app down with it is not tried again at the next start.

mod office;
mod pdf;
mod plain;

use crate::db::Db;
use crate::dto::{AttachmentRefKey, MessageRef};
use crate::errors::SiftError;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, Notify, Semaphore};

/// Raised when files are read in a better way, so they are all read again.
pub const READER_VERSION: i64 = 1;

/// Largest file that is read. Gmail accepts 25 MB for a whole message.
pub const MAX_INPUT: usize = 25 * 1024 * 1024;
/// Characters kept from one file: about 150 full pages.
const MAX_TEXT: usize = 400_000;
/// When a reader stops by itself, keeping what it has.
const TIME_LIMIT: Duration = Duration::from_secs(10);
/// When nobody waits for it any more.
const GIVE_UP: Duration = Duration::from_secs(15);
/// Room for nested structures; memory is only used when they are really there.
const STACK: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    Word,
    Excel,
    Plain,
    Calendar,
}

/// The files that can be read, by name first: many mail apps send everything
/// as `application/octet-stream`.
pub fn kind(filename: Option<&str>, mime: &str) -> Option<Kind> {
    let extension = filename
        .and_then(|n| n.trim().rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase());
    match extension.as_deref() {
        Some("pdf") => return Some(Kind::Pdf),
        Some("docx") => return Some(Kind::Word),
        Some("xlsx") => return Some(Kind::Excel),
        Some("ics") => return Some(Kind::Calendar),
        Some("txt" | "md" | "csv" | "json" | "log") => return Some(Kind::Plain),
        _ => {}
    }
    let mime = mime.split(';').next().unwrap_or_default().trim();
    match mime.to_ascii_lowercase().as_str() {
        "application/pdf" => Some(Kind::Pdf),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            Some(Kind::Word)
        }
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => Some(Kind::Excel),
        "text/calendar" => Some(Kind::Calendar),
        "text/plain" | "text/markdown" | "text/csv" | "application/json" => Some(Kind::Plain),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Text(String),
    /// Readable, but without words: usually a scan.
    Empty,
    /// Needs a password.
    Locked,
    TooLarge,
    Failed,
}

/// Why a reader stopped before the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// Enough text, or no time left. What is there is kept.
    Enough,
    Locked,
    TooLarge,
    Broken,
}

/// Where readers write. It ends the reading when there is enough.
struct Page {
    text: String,
    left: usize,
    until: Instant,
}

impl Page {
    fn new(limit: usize, time: Duration) -> Self {
        Self {
            text: String::new(),
            left: limit,
            until: Instant::now() + time,
        }
    }

    /// Called often, also where nothing is written.
    fn check(&self) -> Result<(), Stop> {
        if self.left == 0 || Instant::now() >= self.until {
            return Err(Stop::Enough);
        }
        Ok(())
    }

    fn push(&mut self, text: &str) -> Result<(), Stop> {
        for c in text.chars() {
            if self.left == 0 {
                return Err(Stop::Enough);
            }
            self.left -= 1;
            // Letters that are drawn as one are searched as two.
            let plain = match c {
                '\u{fb00}' => "ff",
                '\u{fb01}' => "fi",
                '\u{fb02}' => "fl",
                '\u{fb03}' => "ffi",
                '\u{fb04}' => "ffl",
                '\u{fb05}' | '\u{fb06}' => "st",
                '\u{a0}' | '\u{2007}' | '\u{202f}' => " ",
                '\r' | '\u{c}' | '\u{b}' => "\n",
                // Marks where a word may be split, and byte order marks.
                '\u{ad}' | '\u{200b}' | '\u{feff}' => "",
                c if c.is_control() && !matches!(c, '\n' | '\t') => "",
                c => {
                    self.text.push(c);
                    continue;
                }
            };
            self.text.push_str(plain);
        }
        Ok(())
    }

    /// Something between two pieces of text, unless there is a gap already.
    fn gap(&mut self, with: char) {
        let there = match with {
            ' ' => self.text.ends_with([' ', '\n', '\t']),
            _ => self.text.ends_with(with),
        };
        if !self.text.is_empty() && !there {
            self.text.push(with);
        }
    }
}

/// Lines without trailing space, at most one empty line in a row, and no more
/// than three of the dots and dashes that fill the space in a list.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut last, mut run) = ('\0', 0);
    let text: String = text
        .chars()
        .filter(|c| {
            run = if *c == last { run + 1 } else { 1 };
            last = *c;
            run <= 3 || !matches!(c, '.' | '_' | '-' | '=' | '*' | '…')
        })
        .collect();
    let mut empty = true;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            if !empty {
                out.push('\n');
            }
            empty = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
        empty = false;
    }
    out.truncate(out.trim_end().len());
    out
}

/// Whether this is language rather than the leftovers of a font without a
/// table of its letters.
fn has_words(text: &str) -> bool {
    let (mut good, mut bad) = (0usize, 0usize);
    for c in text.chars() {
        if c.is_alphanumeric() {
            good += 1;
        } else if matches!(c, '\u{fffd}' | '\u{e000}'..='\u{f8ff}') {
            bad += 1;
        }
    }
    good > bad
}

fn read_with(kind: Kind, bytes: &[u8], limit: usize, time: Duration) -> Outcome {
    let mut page = Page::new(limit, time);
    let result = match kind {
        Kind::Pdf => pdf::read(bytes, &mut page),
        Kind::Word => office::word(bytes, &mut page),
        Kind::Excel => office::excel(bytes, &mut page),
        Kind::Plain => plain::text(bytes, &mut page),
        Kind::Calendar => plain::calendar(bytes, &mut page),
    };
    match result {
        Ok(()) | Err(Stop::Enough) => {
            let text = tidy(&page.text);
            if has_words(&text) {
                Outcome::Text(text)
            } else if result.is_err() {
                Outcome::Failed
            } else {
                Outcome::Empty
            }
        }
        Err(Stop::Locked) => Outcome::Locked,
        Err(Stop::TooLarge) => Outcome::TooLarge,
        Err(Stop::Broken) => Outcome::Failed,
    }
}

/// Read one file. At most two at a time, so a mailbox full of them does not
/// take the computer over.
pub async fn read(kind: Kind, bytes: Vec<u8>) -> Outcome {
    static TURNS: Semaphore = Semaphore::const_new(2);
    if bytes.len() > MAX_INPUT {
        return Outcome::TooLarge;
    }
    let _turn = TURNS.acquire().await;
    let (done, result) = oneshot::channel();
    // Not `spawn_blocking`: its threads have a small stack that cannot be
    // chosen, and one that never comes back would be missing from the pool.
    let thread = std::thread::Builder::new()
        .name("read-attachment".into())
        .stack_size(STACK)
        .spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                read_with(kind, &bytes, MAX_TEXT, TIME_LIMIT)
            }));
            let _ = done.send(outcome.unwrap_or(Outcome::Failed));
        });
    if thread.is_err() {
        return Outcome::Failed;
    }
    match tokio::time::timeout(GIVE_UP, result).await {
        Ok(Ok(outcome)) => outcome,
        _ => Outcome::Failed,
    }
}

/// Read a file and keep what it says.
pub async fn read_and_keep(
    db: &Db,
    message: &MessageRef,
    attachment_id: &str,
    kind: Kind,
    bytes: Vec<u8>,
) -> Result<Outcome, SiftError> {
    let key = AttachmentRefKey {
        account_id: message.account_id.clone(),
        attachment_id: attachment_id.to_string(),
    };
    let failed = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    db.attachment_text_begin(&key).await.map_err(failed)?;
    let outcome = read(kind, bytes).await;
    db.attachment_text_put(&key, &outcome)
        .await
        .map_err(failed)?;
    Ok(outcome)
}

// ----------------------------------------------------------- in the background

static ARRIVED: LazyLock<Notify> = LazyLock::new(Notify::new);

/// A file was stored on this computer. Cheap, and safe to call too often.
pub fn file_arrived() {
    ARRIVED.notify_one();
}

/// Read every file that is on this computer and has not been read. Never
/// downloads one.
pub async fn read_new_files(db: &Db) -> anyhow::Result<usize> {
    let (mut after, mut total) = (0, 0);
    loop {
        let batch = db.attachment_texts_missing(after, 50).await?;
        let Some(last) = batch.last() else { break };
        after = last.row;
        for file in batch {
            let Some(kind) = kind(file.filename.as_deref(), &file.mime) else {
                let key = AttachmentRefKey {
                    account_id: file.account_id,
                    attachment_id: file.id,
                };
                db.attachment_text_skip(&key).await?;
                continue;
            };
            let message = MessageRef::new(file.account_id, file.message_id);
            let stored = super::stored_bytes(db, &message, &file.id).await;
            // Gone since, or on a disk that is not there now: next time.
            let Ok(Some((bytes, _))) = stored else {
                continue;
            };
            read_and_keep(db, &message, &file.id, kind, bytes).await?;
            total += 1;
        }
    }
    Ok(total)
}

/// Keep search up to date with the files on this computer, while Sift runs.
pub async fn run_reader(db: Db) {
    // The first seconds belong to the inbox.
    tokio::time::sleep(Duration::from_secs(5)).await;
    loop {
        if let Err(e) = read_new_files(&db).await {
            log::warn!("reading attachments failed: {e}");
        }
        ARRIVED.notified().await;
        // Files arrive in groups.
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
mod tests;
