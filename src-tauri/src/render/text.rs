//! text/plain -> HTML with auto-links, whitespace, quote collapse.
//!
//! Plain-text mail is rendered with `white-space: pre-wrap`, so authored
//! indentation, code blocks, and ASCII tables survive. URLs are auto-linked
//! without collapsing surrounding whitespace. The first quoted-reply marker
//! (`>` lines, `On … wrote:`, `-----Original Message-----`) starts a collapsed
//! `<details>` block, matching how Apple Mail and Gmail treat replies.

pub fn to_html(text: &str) -> (String, Option<usize>) {
    let mut head = String::new();
    let mut quoted = String::new();
    let mut quoted_from: Option<usize> = None;

    for (i, line) in text.lines().enumerate() {
        let marker = is_quote_marker(line);
        if marker && quoted_from.is_none() {
            quoted_from = Some(i);
        }
        let buf = if quoted_from.is_some() {
            &mut quoted
        } else {
            &mut head
        };
        buf.push_str(&linkify_escaped(line));
        buf.push('\n');
    }

    let mut html = String::from("<div class=\"sift-plain\">");
    html.push_str(&head);
    if quoted_from.is_some() {
        html.push_str(
            "<details class=\"sift-quote\"><summary>Show quoted text</summary><div class=\"sift-quote-body\">",
        );
        html.push_str(&quoted);
        html.push_str("</div></details>");
    }
    html.push_str("</div>");
    (html, quoted_from)
}

/// True when a line begins the quoted history of a reply.
fn is_quote_marker(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with('>')
        || t == "-----Original Message-----"
        || (t.starts_with("On ") && t.ends_with("wrote:"))
        || line.starts_with("From: ")
}

/// Escape a line and wrap bare http(s) URLs in anchors, preserving the exact
/// whitespace and punctuation around them.
fn linkify_escaped(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 16);
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        if rest.starts_with("http://") || rest.starts_with("https://") {
            // A URL runs to the next whitespace or angle bracket.
            let end_rel = rest
                .find(|c: char| c.is_whitespace() || c == '<' || c == '>')
                .unwrap_or(rest.len());
            // Trim common trailing punctuation that is almost never part of a URL.
            let mut url = &rest[..end_rel];
            while let Some(last) = url.chars().last() {
                if ".,;:!?)]}’\"'".contains(last) {
                    url = &url[..url.len() - last.len_utf8()];
                } else {
                    break;
                }
            }
            if url.len() <= "https://".len() {
                // Not actually a URL (e.g. bare scheme); fall through.
                out.push_str(&rest[..end_rel]);
                i += end_rel;
                continue;
            }
            let escaped = html_escape_into_string(url);
            out.push_str("<a href=\"");
            out.push_str(&escaped);
            out.push_str("\" target=\"_blank\" rel=\"noopener noreferrer\">");
            out.push_str(&escaped);
            out.push_str("</a>");
            i += url.len();
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
        i += ch.len_utf8();
    }
    out
}

fn html_escape_into_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn html_to_text(html: &str) -> String {
    // Strip tags for snippets; insert spacing at block boundaries so words
    // don't run together. Entity decoding is intentionally minimal.
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut tag = String::new();
    for ch in html.chars() {
        match ch {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' => {
                in_tag = false;
                if matches!(
                    tag.trim_start_matches('/').split_whitespace().next(),
                    Some("br" | "p" | "div" | "tr" | "td" | "li" | "h1" | "h2" | "h3" | "table")
                ) {
                    out.push(' ');
                }
            }
            _ if !in_tag => out.push(ch),
            _ => tag.push(ch),
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Deepest quotation that still means something to a reader.
const MAX_QUOTE: usize = 12;

/// HTML as readable plain text: one line per block, list items marked with
/// `-` and quoted blocks with `>`, the way people write plain-text mail.
pub fn html_to_lines(html: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut quote = 0usize;
    // Inside an element whose text is not content.
    let mut hidden: Option<String> = None;
    let mut preformatted = false;
    let mut rest = html;

    fn end_line(out: &mut Vec<String>, line: &mut String, quote: usize) {
        let text = line.trim_end();
        // At most one blank line in a row, and none at the top.
        let blank = text.trim().is_empty();
        let last_blank = out
            .last()
            .is_none_or(|l| l.trim_matches([' ', '>']).is_empty());
        if !(blank && last_blank) {
            let mark = "> ".repeat(quote);
            out.push(format!("{mark}{text}").trim_end().to_string());
        }
        line.clear();
    }

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.split_once("-->").map_or("", |(_, r)| r);
            continue;
        }
        let is_tag = rest.starts_with('<')
            && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        if !is_tag {
            // Text up to the next tag. A lone "<" is text too.
            let end = rest
                .char_indices()
                .skip(1)
                .find(|(_, c)| *c == '<')
                .map_or(rest.len(), |(i, _)| i);
            let (text, after) = rest.split_at(end);
            rest = after;
            if hidden.is_some() {
                continue;
            }
            let text = decode_entities(text);
            if preformatted {
                for (i, part) in text.split('\n').enumerate() {
                    if i > 0 {
                        end_line(&mut out, &mut line, quote);
                    }
                    line.push_str(part);
                }
                continue;
            }
            for c in text.chars() {
                if c.is_whitespace() || c == '\u{a0}' {
                    if !line.is_empty() && !line.ends_with(' ') {
                        line.push(' ');
                    }
                } else if !matches!(
                    c,
                    '\u{200b}'..='\u{200d}' | '\u{feff}' | '\u{ad}' | '\u{34f}'
                ) {
                    line.push(c);
                }
            }
            continue;
        }
        let (tag, after) = rest[1..].split_once('>').unwrap_or((&rest[1..], ""));
        rest = after;
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if let Some(element) = &hidden {
            if closing && *element == name {
                hidden = None;
            }
            continue;
        }
        match name.as_str() {
            "style" | "script" | "title" if !closing => hidden = Some(name),
            "br" => end_line(&mut out, &mut line, quote),
            "blockquote" => {
                if !line.trim().is_empty() {
                    end_line(&mut out, &mut line, quote);
                }
                // Each level is written before every line, so without a limit a
                // small message could ask for gigabytes.
                quote = if closing {
                    quote.saturating_sub(1)
                } else {
                    (quote + 1).min(MAX_QUOTE)
                };
            }
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "table" | "hr"
            | "pre" => {
                if !line.trim().is_empty() {
                    end_line(&mut out, &mut line, quote);
                }
                if closing {
                    end_line(&mut out, &mut line, quote);
                }
                if name == "pre" {
                    preformatted = !closing;
                }
            }
            "div" | "tr" | "li" | "section" | "article" | "header" | "footer" | "details"
            | "summary" => {
                if !line.trim().is_empty() {
                    end_line(&mut out, &mut line, quote);
                }
                if name == "li" && !closing {
                    line.push_str("- ");
                }
            }
            "td" | "th" if closing && !line.is_empty() && !line.ends_with(' ') => line.push(' '),
            _ => {}
        }
    }
    if !line.trim().is_empty() {
        end_line(&mut out, &mut line, quote);
    }
    while out
        .last()
        .is_some_and(|l| l.trim_matches([' ', '>']).is_empty())
    {
        out.pop();
    }
    out.join("\n")
}

/// What a message says in words. The plain part is used unless it is missing
/// or only a stub such as “This message needs HTML”.
pub fn body_text(html: Option<&str>, text: Option<&str>) -> String {
    let plain = text.map(str::trim).unwrap_or_default();
    let from_html = html.map(html_to_lines).unwrap_or_default();
    if !plain.is_empty() && plain.len() * 3 >= from_html.len() {
        plain.replace("\r\n", "\n")
    } else {
        from_html
    }
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // Names are short, and looking further would make a run of "&" slow.
        let near = rest.as_bytes().iter().take(11).position(|b| *b == b';');
        let entity = near.map(|end| &rest[1..end]);
        let decoded = entity.and_then(|name| match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            "hellip" => Some('…'),
            "lsquo" => Some('‘'),
            "rsquo" => Some('’'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            _ => {
                let number = name.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(code)
            }
        });
        match (decoded, entity) {
            (Some(c), Some(name)) => {
                out.push(c);
                rest = &rest[name.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_the_lines_a_person_would_type() {
        let html = "<style>p{color:red}</style><p>Hi Ana,</p><p>Two things:</p><ul><li>the <b>plan</b></li><li>5 &lt; 6 &amp; &#8364;20</li></ul><div>Thanks</div><div><br></div><blockquote>On Monday you wrote:<br>old text</blockquote>";
        assert_eq!(
            html_to_lines(html),
            "Hi Ana,\n\nTwo things:\n\n- the plan\n- 5 < 6 & €20\n\nThanks\n\n> On Monday you wrote:\n> old text"
        );
    }

    #[test]
    fn hostile_nesting_stays_small() {
        let nested = "<blockquote>x".repeat(20_000);
        assert!(html_to_lines(&nested).len() < nested.len() * 3);
        let entities = "&".repeat(400_000);
        let started = std::time::Instant::now();
        assert_eq!(html_to_lines(&entities).len(), entities.len());
        assert!(started.elapsed().as_secs() < 5);
    }

    #[test]
    fn a_stub_plain_part_does_not_hide_the_message() {
        let html = "<p>The parcel arrives on Monday between nine and eleven.</p>";
        assert!(body_text(Some(html), Some("Needs HTML.")).contains("Monday"));
        assert_eq!(
            body_text(Some("<p>Hi there</p>"), Some("Hi there")),
            "Hi there"
        );
        assert_eq!(body_text(None, Some("only plain")), "only plain");
    }

    #[test]
    fn odd_html_never_panics_or_loses_text() {
        assert_eq!(html_to_lines("1 < 2 & é <b>ok"), "1 < 2 & é ok");
        assert_eq!(
            html_to_lines("é<br>ü &bogus; &#xZZ;"),
            "é\nü &bogus; &#xZZ;"
        );
        assert_eq!(html_to_lines("<p"), "");
        assert_eq!(html_to_lines("<pre>a\n  b</pre>"), "a\n  b");
        assert_eq!(html_to_lines(""), "");
    }

    #[test]
    fn quote_lines_keep_their_marker() {
        let (html, quoted) = to_html("Hello there.\n> quoted reply\n> second line\n");
        assert_eq!(quoted, Some(1));
        assert!(html.contains("&gt; quoted reply"), "{html}");
        assert!(!html.contains("&gt;gt;"));
        assert!(html.contains("sift-quote"));
    }

    #[test]
    fn preserves_indentation_and_blank_lines() {
        let (html, _) = to_html("Indented:\n    one\n    two\n\nEnd\n");
        assert!(html.contains("    one"));
        assert!(html.contains("    two"));
        assert!(html.contains("sift-plain"));
    }

    #[test]
    fn linkifies_without_collapsing_whitespace() {
        let (html, _) = to_html("see https://example.com/a?x=1&y=2, then stop\n");
        assert!(html.contains("href=\"https://example.com/a?x=1&amp;y=2\""));
        assert!(html.contains("</a>, then stop"));
    }

    #[test]
    fn escapes_dangerous_content() {
        let (html, _) = to_html("<script>alert(1)</script> & <b>x</b>");
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("&amp;"));
    }

    #[test]
    fn detects_original_message_marker() {
        let (html, quoted) = to_html("Hi\n\n-----Original Message-----\nold\n");
        assert_eq!(quoted, Some(2));
        assert!(html.contains("Show quoted text"));
    }
}
