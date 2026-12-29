//! Attachment filenames (P2.3).
//!
//! Two distinct values come out of here:
//!
//! * the **display name** — the sender's original filename, kept verbatim in
//!   the row (`AttachmentRecord::filename`) and echoed to the UI;
//! * the **basename** — a single safe path component used for the cache file
//!   and offered as the Save As default. Path components, control characters
//!   and separators are removed, `.`/`..` are rejected, and the result is
//!   capped at [`MAX_BASENAME_BYTES`] bytes of UTF-8 without splitting a
//!   character, preserving the extension.

use std::path::Path;

/// Cache/display basename cap. Well below HFS+/APFS's 255-byte component
/// limit so appending `.part-<uuid>` keeps the temp name legal.
pub const MAX_BASENAME_BYTES: usize = 180;

/// Marks that turn the direction of text. They can't be seen, and make
/// "invoice\u{202e}fdp.exe" look like "invoiceexe.pdf".
fn turns_text(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Strip everything that must never reach a filesystem: other path components,
/// NUL, control characters and hidden marks, then separators. Returns `None` when nothing
/// usable is left (empty, `.`, `..`).
pub fn sanitize(raw: &str) -> Option<String> {
    sanitize_for(raw, cfg!(windows))
}

/// Characters Windows refuses in a file name.
const WINDOWS_FORBIDDEN: &[char] = &['<', '>', ':', '"', '|', '?', '*'];

/// Names Windows reserves for devices, with or without an extension.
fn is_windows_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()))
}

fn sanitize_for(raw: &str, windows: bool) -> Option<String> {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let mut cleaned = String::with_capacity(last.len());
    for ch in last.chars() {
        if ch == '\0' || ch.is_control() || turns_text(ch) {
            continue;
        }
        match ch {
            '/' | '\\' => cleaned.push('_'),
            c if windows && WINDOWS_FORBIDDEN.contains(&c) => cleaned.push('_'),
            _ => cleaned.push(ch),
        }
    }
    // Windows silently drops trailing dots and spaces, so the file on disk
    // would not have the name recorded for it.
    let trimmed = if windows {
        cleaned.trim_end_matches([' ', '.'])
    } else {
        cleaned.trim_end_matches(' ')
    };
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    if windows && is_windows_device(trimmed) {
        return Some(format!("_{trimmed}"));
    }
    Some(trimmed.to_string())
}

/// Truncate to `max` bytes on a character boundary, preserving the extension
/// when it fits. Returns an empty string when no usable stem is left.
pub fn cap_bytes(name: &str, max: usize) -> String {
    if name.len() <= max {
        return name.to_string();
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty() && !e.contains('.'))
        .map(|e| format!(".{e}"))
        .filter(|e| e.len() + 1 < max);
    let (stem, ext) = match ext {
        Some(e) => (&name[..name.len() - e.len()], e),
        None => (name, String::new()),
    };
    let budget = max.saturating_sub(ext.len());
    let mut end = stem.len().min(budget);
    while end > 0 && !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{}", &stem[..end], ext)
}

/// The safe single-component name for the cache file, and the default name a
/// Save As prompt should offer. Falls back to `attachment-<short-id>.<ext>`
/// for missing or unusable names.
pub fn basename(filename: Option<&str>, mime: &str, attachment_id: &str) -> String {
    if let Some(name) = filename.and_then(sanitize) {
        let capped = cap_bytes(&name, MAX_BASENAME_BYTES);
        if !capped.is_empty() && capped != "." && capped != ".." {
            return capped;
        }
    }
    let short: String = attachment_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .collect();
    let short = if short.is_empty() {
        "0".to_string()
    } else {
        short
    };
    format!(
        "attachment-{short}.{}",
        known_extension(mime).unwrap_or("bin")
    )
}

/// Lowercased extension of a sanitized name, if any.
pub fn extension(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| !e.is_empty())
}

/// A known extension for a MIME type, used only when the sender gave no name.
pub fn known_extension(mime: &str) -> Option<&'static str> {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or(mime)
        .trim()
        .to_ascii_lowercase();
    Some(match mime.as_str() {
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        "application/gzip" | "application/x-gzip" => "gz",
        "application/x-tar" => "tar",
        "application/json" => "json",
        "application/xml" | "text/xml" => "xml",
        "application/msword" => "doc",
        "application/vnd.ms-excel" => "xls",
        "application/vnd.ms-powerpoint" => "ppt",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
        "message/rfc822" => "eml",
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/heic" => "heic",
        "image/tiff" => "tiff",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        "text/plain" => "txt",
        "text/csv" => "csv",
        "text/html" => "html",
        "text/calendar" => "ics",
        "text/vcard" => "vcf",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "application/vnd.apple.keynote" => "key",
        "application/vnd.apple.pages" => "pages",
        "application/vnd.apple.numbers" => "numbers",
        _ => return None,
    })
}

/// Extensions some desktop hands to an interpreter or installer. One list for
/// every platform: a warning too many is cheaper than one too few.
/// These require an explicit confirmation result before a system open.
const EXECUTABLE_EXTENSIONS: &[&str] = &[
    "action",
    "app",
    "appimage",
    "application",
    "appref-ms",
    "appx",
    "appxbundle",
    "bash",
    "bat",
    "bin",
    "chm",
    "cmd",
    "com",
    "command",
    "cpl",
    "csh",
    "deb",
    "desktop",
    "dmg",
    "dylib",
    "exe",
    "fish",
    "flatpakref",
    "gadget",
    "hta",
    "img",
    "inf",
    "iso",
    "jar",
    "js",
    "jsc",
    "jse",
    "ksh",
    "library-ms",
    "lnk",
    "mpkg",
    "msc",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "osa",
    "php",
    "pif",
    "pkg",
    "pl",
    "ps1",
    "psm1",
    "py",
    "rb",
    "reg",
    "rpm",
    "run",
    "scf",
    "scpt",
    "scptd",
    "scr",
    "sct",
    "search-ms",
    "settingcontent-ms",
    "sh",
    "snap",
    "so",
    "terminal",
    "tool",
    "url",
    "vb",
    "vbe",
    "vbs",
    "vhd",
    "vhdx",
    "wdgt",
    "workflow",
    "ws",
    "wsf",
    "wsh",
    "xip",
    "xll",
    "zsh",
];

/// True when opening this name would execute code or run an installer.
pub fn is_executable_like(name: &str) -> bool {
    extension(name).is_some_and(|e| EXECUTABLE_EXTENSIONS.contains(&e.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_ordinary_names() {
        assert_eq!(
            basename(Some("invoice.pdf"), "application/pdf", "x"),
            "invoice.pdf"
        );
    }

    #[test]
    fn strips_path_components() {
        assert_eq!(basename(Some("../../x"), "", "x"), "x");
        assert_eq!(basename(Some("/etc/passwd"), "", "x"), "passwd");
        assert_eq!(basename(Some("..\\..\\evil.exe"), "", "x"), "evil.exe");
    }

    #[test]
    fn rejects_dot_names_and_controls() {
        assert_eq!(
            basename(Some(".."), "image/png", "abcd1234"),
            "attachment-abcd1234.png"
        );
        assert_eq!(
            basename(Some("."), "image/png", "abcd1234"),
            "attachment-abcd1234.png"
        );
        assert_eq!(
            basename(Some("re\u{1}port\u{0}.pdf"), "", "x"),
            "report.pdf"
        );
        assert_eq!(
            basename(None, "application/pdf", "abcd1234"),
            "attachment-abcd1234.pdf"
        );
        assert_eq!(
            basename(Some("   "), "application/zip", "abcd1234"),
            "attachment-abcd1234.zip"
        );
        assert_eq!(
            basename(None, "application/x-weird", "abcd1234"),
            "attachment-abcd1234.bin"
        );
    }

    #[test]
    fn a_name_cannot_hide_what_it_ends_in() {
        let shown = basename(Some("invoice\u{202e}fdp.exe"), "", "x");
        assert_eq!(shown, "invoicefdp.exe");
        assert!(is_executable_like(&shown));
        let marked = basename(Some("setup.exe\u{200f}"), "", "x");
        assert!(is_executable_like(&marked), "{marked:?}");
    }

    #[test]
    fn keeps_unicode_and_quotes() {
        // Quotes are legal everywhere but on Windows, which has its own test.
        assert_eq!(
            sanitize_for("Résumé \"final\".pdf", false).as_deref(),
            Some("Résumé \"final\".pdf")
        );
    }

    #[test]
    fn trims_unusable_trailing_spaces() {
        assert_eq!(basename(Some("trailing.pdf   "), "", "x"), "trailing.pdf");
    }

    #[test]
    fn caps_without_splitting_a_character_and_keeps_extension() {
        let long = format!("{}.pdf", "é".repeat(200));
        let out = basename(Some(&long), "", "x");
        assert!(out.len() <= MAX_BASENAME_BYTES, "{}", out.len());
        assert!(out.ends_with(".pdf"));
        assert!(out.is_char_boundary(out.len()));
        // no extension to preserve: still a valid capped name
        let long = "a".repeat(400);
        let out = basename(Some(&long), "", "x");
        assert_eq!(out.len(), MAX_BASENAME_BYTES);
    }

    #[test]
    fn detects_executables() {
        assert!(is_executable_like("Installer.DMG"));
        assert!(is_executable_like("run.command"));
        assert!(is_executable_like("script.sh"));
        assert!(!is_executable_like("invoice.pdf"));
        assert!(!is_executable_like("photo.jpeg"));
    }

    #[test]
    fn windows_names_are_legal_and_keep_their_extension() {
        let win = |raw: &str| sanitize_for(raw, true);
        assert_eq!(win("\"Q1\": plan?.pdf").as_deref(), Some("_Q1__ plan_.pdf"));
        assert_eq!(win("notes. .").as_deref(), Some("notes"));
        assert_eq!(win("con.txt").as_deref(), Some("_con.txt"));
        assert_eq!(win("COM1").as_deref(), Some("_COM1"));
        assert_eq!(win("comet.txt").as_deref(), Some("comet.txt"));
        assert_eq!(win("...").as_deref(), None);
        // Elsewhere these are ordinary characters.
        assert_eq!(
            sanitize_for("\"Q1\": plan?.pdf", false).as_deref(),
            Some("\"Q1\": plan?.pdf")
        );
    }

    #[test]
    fn executables_of_every_desktop_are_recognised() {
        for name in [
            "setup.EXE",
            "run.cmd",
            "Sift.AppImage",
            "x.desktop",
            "a.dmg",
        ] {
            assert!(is_executable_like(name), "{name}");
        }
        assert!(!is_executable_like("report.pdf"));
    }
}
