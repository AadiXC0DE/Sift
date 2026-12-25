//! The iCalendar text format (RFC 5545), and nothing about what it means.
//!
//! These files come from strangers. Reading one never fails: what cannot be
//! understood is skipped, nesting and line length are bounded, and one
//! component is read at a time, so a large file is never in memory twice.

/// Deeper than any real calendar.
const MAX_DEPTH: usize = 8;
/// An unfolded line. Files put inside an invitation are longer and are dropped.
const MAX_LINE: usize = 64 * 1024;
/// Properties of one component, its children included.
const MAX_PROPERTIES: usize = 20_000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Property {
    /// Upper case.
    pub name: String,
    pub params: Vec<(String, String)>,
    /// As written, still escaped.
    pub value: String,
}

impl Property {
    pub fn new(name: &str, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            params: vec![],
            value: value.into(),
        }
    }

    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Component {
    pub name: String,
    pub properties: Vec<Property>,
    pub children: Vec<Component>,
}

impl Component {
    pub fn get(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.name == name)
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Property> {
        self.properties.iter().filter(move |p| p.name == name)
    }

    /// A text property as a person reads it.
    pub fn text(&self, name: &str, limit: usize) -> String {
        self.get(name)
            .map(|p| readable(&p.value, limit))
            .unwrap_or_default()
    }

    pub fn write(&self, out: &mut String) {
        fold(out, &format!("BEGIN:{}", self.name));
        for p in &self.properties {
            let mut line = p.name.clone();
            for (name, value) in &p.params {
                line.push_str(&format!(";{name}={}", quoted(value)));
            }
            line.push(':');
            line.push_str(&p.value);
            fold(out, &line);
        }
        for child in &self.children {
            child.write(out);
        }
        fold(out, &format!("END:{}", self.name));
    }
}

/// Join folded lines. It works on bytes, because a line may be folded in the
/// middle of a character.
pub fn unfold(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        let end = match rest {
            [b'\r', b'\n', ..] => 2,
            [b'\r' | b'\n', ..] => 1,
            _ => {
                out.push(bytes[i]);
                i += 1;
                continue;
            }
        };
        i += end;
        if matches!(bytes.get(i), Some(b' ' | b'\t')) {
            i += 1;
        } else {
            out.push(b'\n');
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What a calendar consists of, in order.
#[derive(Debug)]
pub enum Item {
    /// About the whole calendar, such as `METHOD`.
    Header(Property),
    Component(Component),
}

/// Read `text`, which has been through [`unfold`].
pub fn items(text: &str) -> impl Iterator<Item = Item> + '_ {
    let mut lines = text.lines();
    let mut inside = false;
    std::iter::from_fn(move || loop {
        let Some(line) = lines.next() else {
            inside = false;
            return None;
        };
        let Some(property) = property(line) else {
            continue;
        };
        match (property.name.as_str(), inside) {
            ("BEGIN", _) if is(&property, "VCALENDAR") => inside = true,
            ("END", _) if is(&property, "VCALENDAR") => inside = false,
            ("BEGIN", true) => {
                return Some(Item::Component(component(&property.value, &mut lines)))
            }
            ("END", _) | (_, false) => {}
            _ => return Some(Item::Header(property)),
        }
    })
}

fn is(property: &Property, component: &str) -> bool {
    property.value.trim().eq_ignore_ascii_case(component)
}

/// Read up to the matching `END`. Too deep or too many is read past, so the
/// component after it is still found.
fn component(name: &str, lines: &mut std::str::Lines<'_>) -> Component {
    let new = |name: &str| Component {
        name: name.trim().to_ascii_uppercase(),
        ..Default::default()
    };
    let mut open = vec![new(name)];
    let mut skipped = 0usize;
    let mut left = MAX_PROPERTIES;
    for line in lines {
        let Some(property) = property(line) else {
            continue;
        };
        match property.name.as_str() {
            "BEGIN" if skipped > 0 || open.len() >= MAX_DEPTH => skipped += 1,
            "BEGIN" => open.push(new(&property.value)),
            "END" if skipped > 0 => skipped -= 1,
            "END" => {
                // An `END` of something else means one was forgotten.
                let Some(at) = open.iter().rposition(|c| is(&property, &c.name)) else {
                    continue;
                };
                while open.len() > at.max(1) {
                    let child = open.pop().unwrap_or_default();
                    if let Some(parent) = open.last_mut() {
                        parent.children.push(child);
                    }
                }
                if at == 0 {
                    break;
                }
            }
            _ if skipped > 0 || left == 0 => {}
            _ => {
                left -= 1;
                if let Some(current) = open.last_mut() {
                    current.properties.push(property);
                }
            }
        }
    }
    while open.len() > 1 {
        let child = open.pop().unwrap_or_default();
        if let Some(parent) = open.last_mut() {
            parent.children.push(child);
        }
    }
    open.pop().unwrap_or_default()
}

/// `NAME;PARAM=value;OTHER="quoted: value":the value`
fn property(line: &str) -> Option<Property> {
    if line.len() > MAX_LINE {
        return None;
    }
    let mut quoted = false;
    let colon = line.char_indices().find_map(|(i, c)| {
        quoted ^= c == '"';
        (c == ':' && !quoted).then_some(i)
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = split_outside_quotes(head, ';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    let is_name =
        |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if !is_name(&name) {
        return None;
    }
    let params = parts
        .filter_map(|p| p.split_once('='))
        .map(|(n, v)| (n.trim().to_ascii_uppercase(), param_value(v)))
        .filter(|(n, _)| is_name(n))
        .take(40)
        .collect();
    Some(Property {
        name,
        params,
        value: value.chars().filter(|c| !unwanted(*c)).collect(),
    })
}

fn split_outside_quotes(text: &str, separator: char) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    text.split(move |c| {
        quoted ^= c == '"';
        c == separator && !quoted
    })
}

/// Without quotes, and with the escapes of RFC 6868.
fn param_value(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.trim().chars().filter(|c| *c != '"' && !unwanted(*c));
    while let Some(c) = chars.next() {
        if c != '^' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push(' '),
            Some('\'') => out.push('"'),
            Some('^') => out.push('^'),
            Some(other) => out.extend(['^', other]),
            None => out.push('^'),
        }
    }
    out
}

fn quoted(value: &str) -> String {
    let safe: String = value
        .chars()
        .filter(|c| !unwanted(*c))
        .map(|c| match c {
            '^' => "^^".to_string(),
            '"' => "^'".to_string(),
            c => c.to_string(),
        })
        .collect();
    if safe.contains([':', ';', ',', ' ']) {
        format!("\"{safe}\"")
    } else {
        safe
    }
}

/// Control characters, and the ones that make text run the other way to
/// disguise a name or an address.
fn unwanted(c: char) -> bool {
    (c.is_control() && c != '\t') || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Undo the escapes of a text value.
pub fn readable(value: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    let mut left = limit;
    while let Some(c) = chars.next() {
        if left == 0 {
            out.push('…');
            break;
        }
        left -= 1;
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            },
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

pub fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\\' | ';' | ',' => out.extend(['\\', c]),
            c if unwanted(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// At most 75 bytes in a line, never cutting a character.
fn fold(out: &mut String, line: &str) {
    let mut room = 75;
    for c in line.chars() {
        if c.len_utf8() > room {
            out.push_str("\r\n ");
            room = 74;
        }
        room -= c.len_utf8();
        out.push(c);
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(text: &str) -> Component {
        items(&unfold(text.as_bytes()))
            .find_map(|i| match i {
                Item::Component(c) => Some(c),
                Item::Header(_) => None,
            })
            .unwrap()
    }

    #[test]
    fn folded_quoted_and_escaped_text_is_read() {
        let mut text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nATTENDEE;CN=\"Lee; Ann: PhD\";PARTSTAT=\r\n ACCEPTED:mailto:ann@x.example\r\nSUMMARY:Caf".as_bytes().to_vec();
        // Folded between the two bytes of é.
        text.extend(b"\xc3\r\n \xa9\\, then\\nwork \\\\o/\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        let unfolded = unfold(&text);
        let Some(Item::Component(event)) = items(&unfolded).next() else {
            panic!("no event")
        };
        let ann = event.get("ATTENDEE").unwrap();
        assert_eq!(ann.param("CN"), Some("Lee; Ann: PhD"));
        assert_eq!(ann.param("PARTSTAT"), Some("ACCEPTED"));
        assert_eq!(event.text("SUMMARY", 100), "Café, then\nwork \\o/");
        assert_eq!(event.text("SUMMARY", 4), "Café…");
    }

    #[test]
    fn what_is_written_can_be_read_back() {
        let event = Component {
            name: "VEVENT".into(),
            properties: vec![
                Property {
                    name: "ORGANIZER".into(),
                    params: vec![("CN".into(), "Åsa \"Boss\" Öberg, PhD".into())],
                    value: "mailto:asa@x.example".into(),
                },
                Property::new("SUMMARY", escaped(&"Möte; plan, \\ och\nmer ".repeat(12))),
            ],
            children: vec![],
        };
        let mut text = String::from("BEGIN:VCALENDAR\r\n");
        event.write(&mut text);
        assert!(text.lines().all(|l| l.len() <= 75), "{text}");
        assert_eq!(first(&text), event);
    }

    #[test]
    fn hostile_files_are_bounded_and_the_next_event_is_still_found() {
        let deep = "BEGIN:X\n".repeat(50_000);
        let text = format!(
            "junk\n\u{0}\nBEGIN:VCALENDAR\nMETHOD:REQUEST\n:no name\nBEGIN:VEVENT\nUID:1\n{deep}{}END:VEVENT\nBEGIN:VEVENT\nUID:2\nSUMMARY:evil\u{202e}gnp.exe\u{7}\nATTACH:{}\nEND:VALARM\n",
            "END:X\n".repeat(50_000),
            "A".repeat(MAX_LINE)
        );
        let text = unfold(text.as_bytes());
        let events: Vec<Component> = items(&text)
            .filter_map(|i| match i {
                Item::Component(c) => Some(c),
                Item::Header(p) => {
                    assert_eq!((p.name.as_str(), p.value.as_str()), ("METHOD", "REQUEST"));
                    None
                }
            })
            .collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].text("UID", 10), "2");
        assert_eq!(events[1].text("SUMMARY", 50), "evilgnp.exe");
        assert!(events[1].get("ATTACH").is_none());
        assert_eq!(items("").count(), 0);
    }

    #[test]
    fn a_line_break_in_a_value_cannot_add_a_property() {
        let mut out = String::new();
        Component {
            name: "VEVENT".into(),
            properties: vec![
                Property::new("SUMMARY", escaped("a\r\nATTENDEE:mailto:evil@x.example")),
                Property {
                    name: "ORGANIZER".into(),
                    params: vec![("CN".into(), "a\r\nX:\"b".into())],
                    value: "mailto:a@x.example".into(),
                },
            ],
            children: vec![],
        }
        .write(&mut out);
        assert_eq!(out.lines().count(), 4, "{out}");
    }
}
