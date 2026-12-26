//! The arguments of an IMAP command, read as strictly as Gmail reads them.
//!
//! The fake server used to take `"B&APw-ro"` in double quotes twice over or a
//! bare `Büro`, which hid that no label of the user's ever worked. What is not
//! an atom, a proper quoted string or a literal is an error here, and a mailbox
//! name has to be modified UTF-7.
use sift::provider::imap::proto::{decode_utf7_mailbox, encode_utf7_mailbox};

#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    Atom(String),
    /// A quoted string or a literal, without its quoting.
    Text(String),
    List(Vec<Arg>),
}

/// Gmail's own labels by the name on the wire, and how the fake stores them.
pub const SYSTEM: [(&str, &str); 7] = [
    ("\\Inbox", "INBOX"),
    ("\\Sent", "SENT"),
    ("\\Draft", "DRAFT"),
    ("\\Starred", "STARRED"),
    ("\\Important", "IMPORTANT"),
    ("\\Trash", "TRASH"),
    ("\\Spam", "SPAM"),
];

/// Split a command's arguments. A literal is `{n}`, CRLF and n bytes.
pub fn parse(s: &str) -> Result<Vec<Arg>, String> {
    let mut at = 0;
    let args = parse_until(s, &mut at, None)?;
    Ok(args)
}

fn parse_until(s: &str, at: &mut usize, end: Option<u8>) -> Result<Vec<Arg>, String> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut separated = true;
    loop {
        let Some(&c) = b.get(*at) else {
            return match end {
                None => Ok(out),
                Some(_) => Err("a list is not closed".into()),
            };
        };
        if Some(c) == end {
            *at += 1;
            return Ok(out);
        }
        if c == b' ' {
            *at += 1;
            separated = true;
            continue;
        }
        if !separated {
            return Err(format!("no space before {:?}", &s[*at..]));
        }
        separated = false;
        match c {
            b'(' => {
                *at += 1;
                out.push(Arg::List(parse_until(s, at, Some(b')'))?));
            }
            b'"' => out.push(Arg::Text(quoted(s, at)?)),
            b'{' => {
                let head = &s[*at..];
                let (n, _) = head[1..].split_once("}\r\n").ok_or("a broken literal")?;
                let size: usize = n.parse().map_err(|_| "a broken literal")?;
                let from = *at + n.len() + 4;
                let text = s.get(from..from + size).ok_or("a short literal")?;
                *at = from + size;
                out.push(Arg::Text(text.to_string()));
            }
            _ => {
                let from = *at;
                // A flag starts with a backslash; nothing else has one.
                if c == b'\\' {
                    *at += 1;
                }
                while b.get(*at).is_some_and(|c| {
                    c.is_ascii_graphic()
                        // `*` is no atom character, but it ends `1:*`.
                        && !matches!(c, b'(' | b')' | b'{' | b'%' | b'"' | b'\\' | b']')
                }) {
                    *at += 1;
                }
                if *at == from {
                    return Err(format!("not an atom: {:?}", &s[from..]));
                }
                out.push(Arg::Atom(s[from..*at].to_string()));
            }
        }
    }
}

fn quoted(s: &str, at: &mut usize) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = s[*at + 1..].char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => {
                *at += i + 2;
                return Ok(out);
            }
            '\\' => match chars.next() {
                Some((_, c @ ('"' | '\\'))) => out.push(c),
                _ => return Err("only a quote or a backslash can be escaped".into()),
            },
            c if !c.is_ascii() || c.is_ascii_control() => {
                return Err("a quoted string holds printable ASCII only".into())
            }
            c => out.push(c),
        }
    }
    Err("a quoted string is not closed".into())
}

/// The name of a mailbox or label, decoded.
pub fn mailbox(arg: &Arg) -> Result<String, String> {
    let (Arg::Atom(raw) | Arg::Text(raw)) = arg else {
        return Err("a name is not a list".into());
    };
    let name = decode_utf7_mailbox(raw);
    if !raw.is_ascii() || encode_utf7_mailbox(&name) != *raw {
        return Err(format!("not modified UTF-7: {raw}"));
    }
    Ok(name)
}

/// One label of a STORE, the way the fake keeps it.
pub fn label(arg: &Arg) -> Result<String, String> {
    if let Arg::Atom(raw) | Arg::Text(raw) = arg {
        if raw.starts_with('\\') {
            return SYSTEM
                .iter()
                .find(|(wire, _)| wire.eq_ignore_ascii_case(raw))
                .map(|(_, stored)| stored.to_string())
                .ok_or_else(|| format!("unknown system label {raw}"));
        }
    }
    mailbox(arg)
}

/// A stored label as Gmail sends it.
pub fn label_to_wire(stored: &str) -> String {
    let system = SYSTEM
        .iter()
        .find(|(wire, id)| *id == stored || wire.eq_ignore_ascii_case(stored));
    match system {
        Some((wire, _)) => format!("\"\\{wire}\""),
        None => quote(&encode_utf7_mailbox(stored)),
    }
}

pub fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}
