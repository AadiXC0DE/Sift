//! Text files, and calendar files without their machinery.

use super::{Page, Stop};
use std::borrow::Cow;

/// Longer files are cut before decoding: four bytes are the longest letter.
fn decode<'a>(bytes: &'a [u8], page: &Page) -> Result<Cow<'a, str>, Stop> {
    let kept = bytes.len().min(page.left.saturating_mul(4));
    let (bytes, cut) = (&bytes[..kept], kept < bytes.len());
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return Ok(encoding.decode(bytes).0);
    }
    if bytes.iter().take(8_192).any(|b| *b == 0) {
        return Err(Stop::Broken);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.into()),
        // The last letter may have been cut in half.
        Err(e) if cut && e.error_len().is_none() => {
            Ok(String::from_utf8_lossy(&bytes[..e.valid_up_to()]))
        }
        Err(_) => Ok(encoding_rs::WINDOWS_1252.decode(bytes).0),
    }
}

pub fn text(bytes: &[u8], page: &mut Page) -> Result<(), Stop> {
    let text = decode(bytes, page)?;
    page.push(&text.replace("\r\n", "\n"))
}

/// What a person would want to know from an `.ics` file: names, times, places.
pub fn calendar(bytes: &[u8], page: &mut Page) -> Result<(), Stop> {
    const KEPT: [&str; 7] = [
        "SUMMARY",
        "DESCRIPTION",
        "LOCATION",
        "ORGANIZER",
        "ATTENDEE",
        "DTSTART",
        "DTEND",
    ];
    let text = decode(bytes, page)?.replace("\r\n", "\n");
    // A long line goes on in the next one, after a space.
    let whole = text.replace("\n ", "").replace("\n\t", "");
    for line in whole.lines() {
        let Some((name, value)) = split(line) else {
            continue;
        };
        let (name, details) = name.split_once(';').unwrap_or((name, ""));
        if !KEPT.contains(&name.to_ascii_uppercase().as_str()) {
            continue;
        }
        page.push(name)?;
        page.push(": ")?;
        if let Some((_, person)) = details.split_once("CN=") {
            let person = match person.strip_prefix('"') {
                Some(quoted) => quoted.split('"').next(),
                None => person.split(';').next(),
            };
            page.push(person.unwrap_or_default())?;
            page.push(" ")?;
        }
        let value = value
            .replace("\\n", "\n")
            .replace("\\N", "\n")
            .replace("\\,", ",")
            .replace("\\;", ";");
        page.push(value.strip_prefix("mailto:").unwrap_or(&value))?;
        page.push("\n")?;
    }
    Ok(())
}

/// The name and the value of a line; a colon inside quotes belongs to the name.
fn split(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let at = line.find(|c| {
        if c == '"' {
            quoted = !quoted;
        }
        c == ':' && !quoted
    })?;
    Some((&line[..at], &line[at + 1..]))
}
