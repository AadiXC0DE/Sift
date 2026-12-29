use crate::addresses::reply::{adds_up, joined};
use crate::provider::gmail::types::{Message, MessagePart};
use base64::{engine::general_purpose::URL_SAFE, Engine};

#[derive(Debug, Clone, Default)]
pub struct ParsedPart {
    pub part_id: String,
    pub filename: Option<String>,
    pub mime: String,
    pub size: i64,
    pub content_id: Option<String>,
    pub is_inline: bool,
    pub data: Vec<u8>,
    pub attachment_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedMessage {
    pub headers: std::collections::HashMap<String, String>,
    pub html: Option<String>,
    pub text: Option<String>,
    pub attachments: Vec<ParsedPart>,
    pub inline: Vec<ParsedPart>,
    pub quoted_from: Option<usize>,
    pub from_name: Option<String>,
    pub from_email: Option<String>,
    pub to: Vec<(Option<String>, String)>,
    pub cc: Vec<(Option<String>, String)>,
    pub subject: String,
    pub rfc_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub list_unsub: Option<String>,
    pub list_unsub_post: bool,
    /// The exact `List-Unsubscribe-Post` field value (P9.4).
    pub list_unsub_post_value: Option<String>,
    /// `Authentication-Results` as the provider returned it, and whether the
    /// provider itself produced it (rather than the sender).
    pub auth_results: Option<String>,
    pub auth_results_trusted: bool,
}

fn b64url(s: &str) -> Vec<u8> {
    URL_SAFE
        .decode(s.replace('-', "+").replace('_', "/"))
        .or_else(|_| URL_SAFE.decode(s))
        .unwrap_or_default()
}

#[allow(dead_code)] // reserved header accessor for future payload paths
fn header(p: &MessagePart, name: &str) -> Option<String> {
    p.headers
        .as_ref()?
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.clone())
}

fn walk<'a>(p: &'a MessagePart, out: &mut Vec<&'a MessagePart>) {
    out.push(p);
    if let Some(subs) = &p.parts {
        for s in subs {
            walk(s, out);
        }
    }
}

/// The value of one header, read by the mail parser: encoded words in any
/// character set, folded lines, comments and groups. These are what strangers'
/// mail programs write, and a small decoder of our own got most of it wrong.
fn read_header<T>(
    name: &str,
    value: &str,
    read: impl Fn(&mail_parser::Message<'_>) -> T,
) -> Option<T> {
    // A line break inside the value would start another header.
    let value = value.replace(['\r', '\n'], " ");
    let raw = format!("{name}: {value}\r\n\r\n");
    mail_parser::MessageParser::default()
        .parse_headers(raw.as_bytes())
        .map(|m| read(&m))
}

/// Readable text from a header such as a subject.
pub fn decode_rfc2047(s: &str) -> String {
    if !s.contains("=?") {
        return s.to_string();
    }
    read_header("Subject", s, |m| m.subject().map(str::to_string))
        .flatten()
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| s.to_string())
}

/// Everybody in an address header, without groups that hide their members.
pub fn parse_addrs(raw: &str) -> Vec<(Option<String>, String)> {
    if raw.trim().is_empty() {
        return vec![];
    }
    let people = read_header("To", raw, |m| {
        let people = m.to().into_iter().flat_map(|to| to.mailboxes());
        people
            .filter_map(|a| {
                let email = a.address()?.trim();
                // “undisclosed-recipients” and other words are nobody.
                email.contains('@').then(|| {
                    let name = a.name().map(str::trim).filter(|n| !n.is_empty());
                    (name.map(str::to_string), email.to_string())
                })
            })
            .collect::<Vec<_>>()
    });
    people.unwrap_or_default()
}

/// The same, the way they are stored with a message.
pub fn addresses_json(raw: &str) -> String {
    let people: Vec<crate::dto::Address> = parse_addrs(raw)
        .into_iter()
        .map(|(n, e)| crate::dto::Address { n, e, me: None })
        .collect();
    serde_json::to_string(&people).unwrap_or_else(|_| "[]".into())
}

/// The message ids of a References header, oldest first.
pub fn references_json(raw: &str) -> String {
    let ids: Vec<&str> = raw
        .split_whitespace()
        .filter(|id| id.starts_with('<') && id.ends_with('>'))
        .collect();
    serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into())
}

/// Header fields by their name in lower case. Of several
/// `Authentication-Results` the topmost counts: Gmail puts its own above
/// whatever the sender wrote.
pub fn header_fields(
    headers: Option<Vec<super::types::Header>>,
) -> std::collections::HashMap<String, String> {
    let mut fields = std::collections::HashMap::new();
    for h in headers.unwrap_or_default() {
        let name = h.name.to_lowercase();
        if name != "authentication-results" || !fields.contains_key(&name) {
            let earlier = fields.remove(&name).filter(|_| adds_up(&name));
            fields.insert(name, joined(earlier, h.value));
        }
    }
    fields
}

pub fn parse_full(msg: &Message) -> ParsedMessage {
    let mut pm = ParsedMessage::default();
    let empty = MessagePart {
        part_id: None,
        mime_type: None,
        filename: None,
        headers: None,
        body: None,
        parts: None,
    };
    let root = msg.payload.as_ref().unwrap_or(&empty);
    let mut all = vec![];
    walk(root, &mut all);
    // headers from root
    pm.headers = header_fields(root.headers.clone());
    let get = |n: &str| {
        pm.headers
            .get(&n.to_lowercase())
            .cloned()
            .unwrap_or_default()
    };
    pm.subject = decode_rfc2047(&get("subject"));
    pm.in_reply_to = pm.headers.get("in-reply-to").cloned();
    pm.rfc_id = pm.headers.get("message-id").cloned();
    if let Some(r) = pm.headers.get("references") {
        pm.references = r.split_whitespace().map(|s| s.to_string()).collect();
    }
    pm.list_unsub = pm.headers.get("list-unsubscribe").cloned();
    pm.list_unsub_post_value = pm.headers.get("list-unsubscribe-post").cloned();
    pm.list_unsub_post = crate::unsubscribe::post_is_one_click(pm.list_unsub_post_value.as_deref());
    // Gmail's REST metadata headers are produced by Google, so an
    // `Authentication-Results` field here is provider evidence rather than a
    // header the sender wrote.
    pm.auth_results = pm.headers.get("authentication-results").cloned();
    pm.auth_results_trusted = pm.auth_results.is_some();
    let from_raw = get("from");
    let f = parse_addrs(&from_raw);
    pm.from_name = f.first().and_then(|(n, _)| n.clone());
    pm.from_email = f.first().map(|(_, e)| e.clone());
    pm.to = parse_addrs(&get("to"));
    pm.cc = parse_addrs(&get("cc"));

    let (html, text) = bodies(&all);
    // attachments: filename non-empty OR (has attachmentId and not text part)
    for p in &all {
        let mime = p
            .mime_type
            .as_deref()
            .unwrap_or("application/octet-stream")
            .to_string();
        let filename = p.filename.clone().filter(|f| !f.is_empty());
        let cid = p
            .headers
            .as_ref()
            .and_then(|hs| {
                hs.iter()
                    .find(|h| h.name.eq_ignore_ascii_case("Content-ID"))
            })
            .map(|h| {
                h.value
                    .trim()
                    .trim_matches(|c| c == '<' || c == '>')
                    .to_string()
            });
        let disp: String = p
            .headers
            .as_ref()
            .and_then(|hs| {
                hs.iter()
                    .find(|h| h.name.eq_ignore_ascii_case("Content-Disposition"))
            })
            .map(|h| h.value.to_lowercase())
            .unwrap_or_default();
        let is_att = filename.is_some()
            || disp.contains("attachment")
            || (p
                .body
                .as_ref()
                .and_then(|b| b.attachment_id.clone())
                .is_some()
                && !mime.starts_with("text/"));
        // Outlook sends an invitation as an unnamed form of the text. It is
        // kept, so the reader can show it as one.
        let is_invitation = filename.is_none() && mime.eq_ignore_ascii_case("text/calendar");
        let is_inline = cid.is_some() || disp.contains("inline") || is_invitation;
        // CID/inline parts are renderable email content even when the sender
        // omitted a filename (common for logos and generated newsletters).
        if is_att || is_inline {
            let data = p
                .body
                .as_ref()
                .and_then(|b| b.data.as_deref())
                .map(b64url)
                .unwrap_or_default();
            let pp = ParsedPart {
                part_id: p.part_id.clone().unwrap_or_default(),
                filename,
                mime,
                size: p
                    .body
                    .as_ref()
                    .and_then(|b| b.size)
                    .unwrap_or(data.len() as i64),
                content_id: cid,
                is_inline,
                data,
                attachment_id: p.body.as_ref().and_then(|b| b.attachment_id.clone()),
            };
            if is_inline {
                pm.inline.push(pp);
            } else {
                pm.attachments.push(pp);
            }
        }
    }
    pm.html = html;
    pm.text = text;
    if let Some(t) = &pm.text {
        pm.quoted_from = find_quote(t);
    } else if let Some(h) = &pm.html {
        // extract text-ish for quote detection
        let stripped = strip_tags(h);
        pm.quoted_from = find_quote(&stripped);
    }
    pm
}

enum Piece {
    Html(String),
    Plain(String),
    File,
}

/// What is written in a message, as HTML and as plain text. Apple Mail begins a
/// new part after every picture or file in the text, and all of them count.
fn bodies(parts: &[&MessagePart]) -> (Option<String>, Option<String>) {
    let mut pieces = Vec::new();
    for p in parts {
        let mime = p.mime_type.as_deref().unwrap_or("").to_lowercase();
        if mime.starts_with("multipart/") {
            continue;
        }
        let unnamed = p.filename.as_deref().is_none_or(str::is_empty);
        // Gmail returns the raw body bytes; honor the part's charset. IMAP
        // leaves carry no Content-Type here (mail-parser already decoded to
        // UTF-8), so the UTF-8 default is correct there.
        let text = || {
            let data = b64url(p.body.as_ref()?.data.as_deref()?);
            Some(decode_body_bytes(&data, part_charset(p).as_deref()))
        };
        pieces.push(match mime.as_str() {
            "text/html" if unnamed => text().map_or(Piece::File, Piece::Html),
            "text/plain" if unnamed => text().map_or(Piece::File, Piece::Plain),
            _ => Piece::File,
        });
    }
    let count = |html: bool| {
        let of_kind = |p: &&Piece| match p {
            Piece::Html(_) => html,
            Piece::Plain(_) => !html,
            Piece::File => false,
        };
        pieces.iter().filter(of_kind).count()
    };
    let has_html = count(true) > 0;
    let more_plain = count(false) > count(true);
    let (mut html, mut plain): (Vec<String>, Vec<&str>) = (Vec::new(), Vec::new());
    let mut after_file = false;
    for (i, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Html(text) => html.push(text.clone()),
            Piece::Plain(text) => {
                plain.push(text);
                // Usually it says the same as the HTML that follows it.
                let same = matches!(pieces.get(i + 1), Some(Piece::Html(_)));
                if has_html && !same && (more_plain || after_file) && !text.trim().is_empty() {
                    html.push(crate::render::text::to_html(text).0);
                }
            }
            Piece::File => {}
        }
        after_file = matches!(piece, Piece::File);
    }
    let text = (!plain.is_empty()).then(|| plain.join("\n"));
    (has_html.then(|| html.concat()), text)
}

/// Declared charset for a part, from its Content-Type header. IMAP leaves carry
/// no Content-Type here, so they resolve to None and decode as UTF-8.
fn part_charset(p: &MessagePart) -> Option<String> {
    let ct = p
        .headers
        .as_ref()?
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case("content-type"))?
        .value
        .clone();
    let lower = ct.to_ascii_lowercase();
    let idx = lower.find("charset=")?;
    let rest = ct[idx + "charset=".len()..].trim_start();
    let value = if let Some(s) = rest.strip_prefix('"') {
        s.split('"').next().unwrap_or("").to_string()
    } else if let Some(s) = rest.strip_prefix('\'') {
        s.split('\'').next().unwrap_or("").to_string()
    } else {
        rest.split(|c: char| c == ';' || c.is_whitespace())
            .next()
            .unwrap_or("")
            .to_string()
    };
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

fn decode_body_bytes(bytes: &[u8], charset: Option<&str>) -> String {
    let label = charset.unwrap_or("utf-8").trim().to_ascii_lowercase();
    match encoding_rs::Encoding::for_label(label.as_bytes()) {
        Some(enc) => enc.decode_without_bom_handling(bytes).0.into_owned(),
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn find_quote(t: &str) -> Option<usize> {
    for (i, line) in t.lines().enumerate() {
        let l = line.trim();
        if l.starts_with("On ") && l.ends_with("wrote:") {
            return Some(i);
        }
        if l == "-----Original Message-----" {
            return Some(i);
        }
        if l.starts_with("From: ")
            && t.lines()
                .nth(i + 1)
                .map(|n| n.starts_with("Sent: ") || n.starts_with("Date: "))
                .unwrap_or(false)
        {
            return Some(i);
        }
    }
    None
}

fn strip_tags(h: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in h.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p3_t06_rfc2047_and_commas() {
        let addrs = parse_addrs("\"Doe, John\" <john@x.com>, =?UTF-8?B?QWTDpQ==?= <ada@x.com>");
        assert_eq!(addrs.len(), 2);
        assert_eq!(addrs[0].1, "john@x.com");
        assert_eq!(addrs[0].0.as_deref(), Some("Doe, John"));
        assert_eq!(
            decode_rfc2047("=?UTF-8?Q?Referral_Request_=E2=80=93_Intern?="),
            "Referral Request – Intern"
        );
    }

    #[test]
    fn keeps_filename_less_cid_images() {
        use crate::provider::gmail::types::{Body, Header};
        let image_data = URL_SAFE.encode([1_u8, 2, 3]);
        let msg = Message {
            id: "m1".into(),
            thread_id: "t1".into(),
            label_ids: None,
            snippet: None,
            history_id: None,
            internal_date: None,
            size_estimate: None,
            raw: None,
            payload: Some(MessagePart {
                part_id: None,
                mime_type: Some("multipart/related".into()),
                filename: None,
                headers: None,
                body: None,
                parts: Some(vec![MessagePart {
                    part_id: Some("1".into()),
                    mime_type: Some("image/png".into()),
                    filename: None,
                    headers: Some(vec![Header {
                        name: "Content-ID".into(),
                        value: "<logo>".into(),
                    }]),
                    body: Some(Body {
                        attachment_id: None,
                        size: Some(3),
                        data: Some(image_data),
                    }),
                    parts: None,
                }]),
            }),
        };
        let parsed = parse_full(&msg);
        assert_eq!(parsed.inline.len(), 1);
        assert_eq!(parsed.inline[0].content_id.as_deref(), Some("logo"));
        assert_eq!(parsed.inline[0].data, vec![1, 2, 3]);
    }

    #[test]
    fn decodes_body_by_declared_charset() {
        use crate::provider::gmail::types::{Body, Header};
        let latin1 = vec![0xE9_u8]; // "é" in ISO-8859-1
        let msg = Message {
            id: "m1".into(),
            thread_id: "t1".into(),
            label_ids: None,
            snippet: None,
            history_id: None,
            internal_date: None,
            size_estimate: None,
            raw: None,
            payload: Some(MessagePart {
                part_id: Some("1".into()),
                mime_type: Some("text/html".into()),
                filename: None,
                headers: Some(vec![Header {
                    name: "Content-Type".into(),
                    value: "text/html; charset=iso-8859-1".into(),
                }]),
                body: Some(Body {
                    attachment_id: None,
                    size: Some(1),
                    data: Some(URL_SAFE.encode(&latin1)),
                }),
                parts: None,
            }),
        };
        let parsed = parse_full(&msg);
        assert_eq!(parsed.html.as_deref(), Some("é"));
    }

    /// Apple Mail cuts a text in two where a picture is.
    #[test]
    fn everything_around_a_picture_is_read() {
        let of = |parts: &[(&str, &str)]| {
            let mut raw =
                String::from("From: a@x.com\r\nContent-Type: multipart/mixed; boundary=B\r\n\r\n");
            for (head, body) in parts {
                raw.push_str(&format!("--B\r\nContent-Type: {head}\r\n\r\n{body}\r\n"));
            }
            raw.push_str("--B--\r\n");
            let parsed = crate::provider::imap::convert::parse_raw(raw.as_bytes()).unwrap();
            (
                parsed.html.unwrap_or_default(),
                parsed.text.unwrap_or_default(),
            )
        };
        let picture = ("image/png; name=a.png", "png");
        let (html, text) = of(&[("text/plain", "Before"), picture, ("text/plain", "After")]);
        assert_eq!(html, "");
        assert!(text.contains("Before") && text.contains("After"), "{text}");

        let (html, _) = of(&[
            ("text/html", "<p>Before</p>"),
            picture,
            ("text/html", "<p>After</p>"),
        ]);
        assert_eq!(html, "<p>Before</p><p>After</p>");
        let (html, _) = of(&[
            ("text/plain", "Hello"),
            ("text/html", "<p>Hello</p>"),
            ("text/plain", "To unsubscribe, <write> to us"),
        ]);
        assert!(html.starts_with("<p>Hello</p>"), "{html}");
        assert!(html.contains("To unsubscribe, &lt;write&gt;"), "{html}");
        // The same text twice, in either order, is one text.
        for parts in [
            [("text/plain", "Hello"), ("text/html", "<p>Hello</p>")],
            [("text/html", "<p>Hello</p>"), ("text/plain", "Hello")],
        ] {
            assert_eq!(of(&parts).0, "<p>Hello</p>");
        }
    }

    /// What real mail programs write. Each of these came out broken before.
    #[test]
    fn names_and_subjects_survive_every_character_set() {
        for (raw, text) in [
            ("=?iso-8859-1?Q?Caf=E9_M=FCnchen?=", "Café München"),
            ("=?windows-1252?Q?It=92s_ready?=", "It’s ready"),
            ("=?ISO-2022-JP?B?GyRCJDMkcyRLJEEkTxsoQg==?=", "こんにちは"),
            ("=?gb2312?B?xOO6ww==?=", "你好"),
            // A long subject is cut into words, also inside a character's neighbours.
            ("=?utf-8?Q?Gr=C3=BC?= =?utf-8?Q?=C3=9Fe?=", "Grüße"),
            (
                "Re: =?UTF-8?B?w4RuZGVydW5n?= am Freitag",
                "Re: Änderung am Freitag",
            ),
            ("Plain words, 100% = fine", "Plain words, 100% = fine"),
        ] {
            assert_eq!(decode_rfc2047(raw), text, "{raw}");
        }
    }

    #[test]
    fn everybody_in_an_address_header_is_found() {
        let found = parse_addrs(
            "=?iso-8859-1?Q?M=FCller=2C_J=F6rg?= <j@x.de>, \"Doe, Jane\" <d@x.com>,\r\n plain@x.com, team: a@x.com, b@x.com;, undisclosed-recipients:;",
        );
        let found: Vec<_> = (found.iter().map(|(n, e)| (n.as_deref(), e.as_str()))).collect();
        assert_eq!(
            found,
            [
                (Some("Müller, Jörg"), "j@x.de"),
                (Some("Doe, Jane"), "d@x.com"),
                (None, "plain@x.com"),
                (None, "a@x.com"),
                (None, "b@x.com"),
            ]
        );
        assert!(parse_addrs("undisclosed-recipients:;").is_empty());
        assert_eq!(
            addresses_json("Ann <a@x.com>"),
            r#"[{"n":"Ann","e":"a@x.com","me":null}]"#
        );
        assert_eq!(
            references_json("<1@x> <2@x>\r\n <3@x>"),
            r#"["<1@x>","<2@x>","<3@x>"]"#
        );
    }
}
