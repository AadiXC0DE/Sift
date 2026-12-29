//! What the files in a conversation say, for one request. Files are read on
//! this computer; the model gets text under the name of the file, as data.

use super::mail::Mail;
use super::text::clip;
use crate::app_state::AppState;
use crate::attachments::text::{kind, read_and_keep, Kind, Outcome, MAX_INPUT};
use crate::db::attachment_text::AttachedFile;
use crate::dto::MessageRef;
use crate::errors::SiftError;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Duration;

/// Most files one request downloads, their size, and how long it waits.
const DOWNLOADS: usize = 5;
const DOWNLOAD_EACH: i64 = 10 * 1024 * 1024;
const DOWNLOAD_ALL: i64 = 25 * 1024 * 1024;
const DOWNLOAD_TIME: Duration = Duration::from_secs(20);
/// Less room than this is not worth starting a file.
const LEAST: usize = 400;

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub name: String,
    pub said: Said,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Text(String),
    /// Why there is no text, for the model.
    Unread(&'static str),
    /// Only the name counts: a picture, or a file whose text is elsewhere.
    Name,
}

impl File {
    pub fn as_data(&self) -> Value {
        match &self.said {
            Said::Text(text) => json!({ "name": self.name, "text": text }),
            Said::Unread(why) => json!({ "name": self.name, "not_read": why }),
            Said::Name => json!({ "name": self.name }),
        }
    }
}

/// Where the text of a file may come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// Files that are on this computer.
    Stored,
    /// Also files that have to be downloaded for this request.
    Download,
}

fn said(outcome: Outcome) -> Said {
    match outcome {
        Outcome::Text(text) => Said::Text(super::secret::without_codes("", &text).1),
        Outcome::Empty => Said::Unread("it has no text, so it is probably a scan"),
        Outcome::Locked => Said::Unread("it needs a password"),
        Outcome::TooLarge => Said::Unread("it is too large"),
        Outcome::Failed => Said::Unread("it could not be read"),
    }
}

/// Fill in what the files of these messages say. The newest messages come
/// first when not everything can be downloaded.
pub async fn attach(state: &AppState, mail: &mut [Mail], from: From) -> Result<(), SiftError> {
    let mut order: Vec<usize> = (0..mail.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(mail[*i].at));
    let (mut downloads, mut bytes) = (0, 0);
    let mut work = Vec::new();
    for i in order {
        let message = MessageRef::new(&mail[i].account_id, &mail[i].id);
        let ids = std::slice::from_ref(&message.message_id);
        let files = state.db.attached_files(&message.account_id, ids).await;
        for file in files.map_err(|e| SiftError::app("db", e.to_string(), false))? {
            let small = file.size > 0 && file.size <= DOWNLOAD_EACH;
            let room = downloads < DOWNLOADS && bytes + file.size <= DOWNLOAD_ALL;
            let wanted = file.outcome.is_none() && !file.local && readable(&file).is_some();
            let download = from == From::Download && wanted && small && room;
            if download {
                downloads += 1;
                bytes += file.size;
            }
            let message = message.clone();
            work.push(async move { (i, read(state, &message, file, download).await) });
        }
    }
    for m in mail.iter_mut() {
        m.files.clear();
    }
    for (i, file) in futures::future::join_all(work).await {
        mail[i].files.push(file);
    }
    Ok(())
}

fn readable(file: &AttachedFile) -> Option<Kind> {
    kind(Some(&file.filename), &file.mime)
}

async fn read(state: &AppState, message: &MessageRef, file: AttachedFile, download: bool) -> File {
    let kind = readable(&file);
    let said = match (kind, file.outcome) {
        (None, _) => Said::Name,
        (_, Some(outcome)) => said(outcome),
        (Some(kind), None) => match bytes(state, message, &file.id, download).await {
            Ok(bytes) => match read_and_keep(&state.db, message, &file.id, kind, bytes).await {
                Ok(outcome) => said(outcome),
                Err(_) => said(Outcome::Failed),
            },
            Err(_) if file.size > MAX_INPUT as i64 => said(Outcome::TooLarge),
            Err(why) => Said::Unread(why),
        },
    };
    File {
        name: file.filename,
        said,
    }
}

async fn bytes(
    state: &AppState,
    message: &MessageRef,
    id: &str,
    download: bool,
) -> Result<Vec<u8>, &'static str> {
    if let Ok(Some((bytes, _))) = crate::attachments::stored_bytes(&state.db, message, id).await {
        return Ok(bytes);
    }
    if !download {
        return Err("it is not downloaded");
    }
    let fetch = async {
        let provider = state.provider_for(&message.account_id).await?;
        crate::attachments::resolve_bytes(&state.db, &*provider, message, id).await
    };
    match tokio::time::timeout(DOWNLOAD_TIME, fetch).await {
        Ok(Ok((bytes, _))) => Ok(bytes),
        _ => Err("it could not be downloaded"),
    }
}

/// Give the files the room that the messages leave in `budget` characters.
/// Short files stay whole, long ones share the rest and keep their start.
pub fn share(mail: &mut [Mail], budget: usize) {
    let used: usize = mail.iter().map(|m| m.text.chars().count() + 200).sum();
    let mut left = budget.saturating_sub(used);
    // The same file often travels along with every reply.
    let mut seen = HashSet::new();
    let mut texts = Vec::new();
    for file in mail.iter_mut().rev().flat_map(|m| &mut m.files) {
        let Said::Text(text) = &file.said else {
            continue;
        };
        if seen.insert(text.clone()) {
            texts.push((text.chars().count(), file));
        } else {
            file.said = Said::Unread("the same file is in a newer message");
        }
    }
    texts.sort_by_key(|(length, _)| *length);
    let mut waiting = texts.len();
    for (length, file) in texts {
        let own = left / waiting;
        waiting -= 1;
        if own < length.min(LEAST) {
            file.said = Said::Unread("there was no room for it");
            continue;
        }
        if let Said::Text(text) = &mut file.said {
            *text = clip(text, own);
        }
        left -= own.min(length);
    }
}

/// The parts of a file that are about `words`, in their order, at most `limit`
/// characters. `None` when no word is in it.
pub fn parts(text: &str, words: &[String], limit: usize) -> Option<String> {
    let pieces = pieces(text);
    let lower: Vec<String> = pieces.iter().map(|p| p.to_lowercase()).collect();
    let mut scores = vec![0.0; pieces.len()];
    for word in words {
        let with: Vec<usize> = (0..lower.len())
            .filter(|i| lower[*i].contains(word.as_str()))
            .collect();
        // A word that is everywhere says little about where to look.
        for i in &with {
            scores[*i] += 1.0 / (with.len() as f64).sqrt();
        }
    }
    let mut best: Vec<usize> = (0..pieces.len()).filter(|i| scores[*i] > 0.0).collect();
    best.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]));
    best.first()?;
    // The first lines name the document, or the columns of a table.
    let title = clip(pieces[0], 200);
    let mut left = limit.saturating_sub(title.chars().count());
    let mut kept = Vec::new();
    for i in best {
        let length = pieces[i].chars().count();
        if length <= left {
            left -= length;
            kept.push(i);
        }
    }
    kept.sort_unstable();
    let mut out = if kept.first() == Some(&0) {
        String::new()
    } else {
        title
    };
    let mut before = None;
    for i in kept {
        if i > 0 && before != Some(i - 1) {
            out.push_str("\n…\n");
        }
        out.push_str(pieces[i]);
        before = Some(i);
    }
    Some(out)
}

/// Pieces of about a paragraph, cut at the end of a line where there is one.
fn pieces(text: &str) -> Vec<&str> {
    const LENGTH: usize = 800;
    let (mut out, mut start, mut end, mut length) = (Vec::new(), 0, 0, 0);
    for line in text.split_inclusive('\n') {
        let chars = line.chars().count();
        if length > 0 && length + chars > LENGTH {
            out.push(&text[start..end]);
            (start, length) = (end, 0);
        }
        if chars > LENGTH {
            // One endless line, as in some JSON and CSV files.
            let mut rest = line;
            while let Some((at, _)) = rest.char_indices().nth(LENGTH) {
                out.push(&rest[..at]);
                rest = &rest[at..];
                start += at;
            }
            length = rest.chars().count();
        } else {
            length += chars;
        }
        end += line.len();
    }
    if end > start {
        out.push(&text[start..end]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(text: usize, files: &[&str]) -> Mail {
        let mut mail = super::super::mail::sample("m", text);
        mail.files = files
            .iter()
            .enumerate()
            .map(|(i, text)| File {
                name: format!("{i}.txt"),
                said: Said::Text(text.to_string()),
            })
            .collect();
        mail
    }

    fn lengths(mail: &[Mail]) -> Vec<Option<usize>> {
        mail.iter()
            .flat_map(|m| &m.files)
            .map(|f| match &f.said {
                Said::Text(text) => Some(text.replace("… [cut]", "").len()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn files_only_get_the_room_the_mail_leaves() {
        let (long, short) = ("a".repeat(50_000), "b".repeat(100));
        let mut mail = [with(800, &[&long, &short]), with(800, &["cc"])];
        share(&mut mail, 12_000);
        assert_eq!(lengths(&mail), [Some(9_898), Some(100), Some(2)]);
        assert_eq!(mail[0].text.len(), 800, "the mail is untouched");

        let mut mail = [with(11_900, &[&long, &short])];
        share(&mut mail, 12_000);
        assert_eq!(lengths(&mail), [None, None]);
        assert!(mail[0].files[0].as_data()["not_read"].is_string());

        let mut mail = [with(10, &[&short]), with(10, &[&short])];
        share(&mut mail, 12_000);
        assert_eq!(lengths(&mail), [None, Some(100)], "once, with the newest");
    }

    #[test]
    fn a_question_gets_the_parts_that_match_it() {
        let filler = "Nothing of interest is said in this line of the agreement.\n".repeat(200);
        let text = format!("Master agreement\n{filler}Notice period: 60 days.\n{filler}Fees are due monthly.\n{filler}");
        let words = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let found = parts(&text, &words(&["notice", "agreement"]), 2_000).unwrap();
        assert!(found.starts_with("Master agreement"), "{found}");
        assert!(found.contains("60 days") && found.contains("\n…\n"));
        assert!(!found.contains("Fees") && found.chars().count() < 2_100);
        assert_eq!(parts(&text, &words(&["passport"]), 2_000), None);
        assert_eq!(parts("", &words(&["x"]), 2_000), None);
        assert_eq!(
            parts("Notice: 60 days", &words(&["notice"]), 2_000).unwrap(),
            "Notice: 60 days"
        );
    }

    #[test]
    fn pieces_lose_nothing() {
        for text in [
            "é".repeat(2_500),
            format!("a\n{}\nb\n{}", "x".repeat(1_700), "y\n".repeat(900)),
            "short".to_string(),
        ] {
            let all = pieces(&text);
            assert_eq!(all.concat(), text);
            assert!(all.iter().all(|p| p.chars().count() <= 800));
        }
    }
}
