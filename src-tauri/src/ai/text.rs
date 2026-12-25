//! What a message says, without what it repeats: quoted history, signatures
//! and long tracking links cost plan usage and add nothing.

use crate::render::text::body_text;

/// Longest single message sent to a model, in characters.
const MESSAGE_LIMIT: usize = 12_000;
const LINK_LIMIT: usize = 80;

/// The new text of a message. A forward is about what it carries, so that is
/// kept; `subject` tells one from a reply where the text does not.
pub fn readable(html: Option<&str>, text: Option<&str>, subject: &str) -> String {
    let full = body_text(html, text);
    let subject = subject.trim_start().to_lowercase();
    let forwarded = ["fw:", "fwd:"].iter().any(|p| subject.starts_with(p));
    let own = if forwarded {
        full.clone()
    } else {
        without_history(&full)
    };
    // A message that is nothing but a quote is still about that quote.
    let kept = if own.trim().is_empty() {
        full.trim()
    } else {
        own.trim()
    };
    clip(&shorten_links(kept), MESSAGE_LIMIT)
}

fn without_history(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end();
        let start = line.trim_start();
        if start.contains("Forwarded message") || start.starts_with("Begin forwarded message") {
            kept.extend(&lines[i..]);
            break;
        }
        // The signature separator, and the headers Outlook puts above a reply.
        if line == "--" || lines[i] == "-- " || start == "-----Original Message-----" {
            break;
        }
        if start.starts_with("From: ")
            && lines[i + 1..].iter().take(3).any(|l| {
                l.trim_start().starts_with("Sent: ") || l.trim_start().starts_with("Date: ")
            })
        {
            break;
        }
        if start.starts_with('>') {
            i += 1;
            continue;
        }
        // "On Monday, Ana wrote:", which mail apps often wrap to two lines.
        if start.starts_with("On ") {
            let next = lines.get(i + 1).map_or("", |l| l.trim_end());
            if line.ends_with("wrote:") {
                i += 1;
                continue;
            }
            if next.ends_with("wrote:") && !next.trim_start().starts_with("On ") {
                i += 2;
                continue;
            }
        }
        kept.push(line);
        i += 1;
    }
    kept.join("\n")
}

/// Keep where a long link goes, drop the tracking that makes it long.
fn shorten_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("http") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ')' | ']' | '"'))
            .unwrap_or(rest.len());
        let (link, after) = rest.split_at(end);
        match url::Url::parse(link) {
            Ok(url) if link.len() > LINK_LIMIT && url.host_str().is_some() => {
                out.push_str(&format!(
                    "{}://{}/…",
                    url.scheme(),
                    url.host_str().unwrap_or("")
                ));
            }
            _ => out.push_str(link),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn clip(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((at, _)) => format!("{}… [cut]", &text[..at]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_only_what_was_added() {
        let text = "Friday works.\n\nSam\n-- \nSam Lee\nVP\n\nOn Mon, 3 Mar 2026 at 10:00, Ana <a@x.com>\nwrote:\n> Does Friday work?\n";
        assert_eq!(readable(None, Some(text), ""), "Friday works.\n\nSam");
        let outlook = "Yes.\r\n\r\nFrom: Ana\r\nSent: Monday\r\nTo: Sam\r\n\r\nold";
        assert_eq!(readable(None, Some(outlook), ""), "Yes.");
    }

    #[test]
    fn answers_between_quotes_and_forwards_survive() {
        let inline = "On Monday Ana wrote:\n> Budget?\n20k\n> When?\nMay";
        assert_eq!(readable(None, Some(inline), ""), "20k\nMay");
        let forward = "FYI\n---------- Forwarded message ---------\nFrom: Ana <a@x.com>\nDate: Monday\n\nThe contract is signed.";
        assert!(readable(None, Some(forward), "").contains("contract is signed"));
        assert_eq!(readable(None, Some("> only a quote"), ""), "> only a quote");
    }

    #[test]
    fn long_links_keep_only_their_site() {
        let text = format!(
            "Go to https://click.example.com/{} now, or https://x.com/a",
            "z".repeat(200)
        );
        assert_eq!(
            readable(None, Some(&text), ""),
            "Go to https://click.example.com/… now, or https://x.com/a"
        );
    }
}
