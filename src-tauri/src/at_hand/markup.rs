//! schema.org in the HTML of a mail, before cleaning throws it away: JSON-LD in
//! a script, and microdata on the elements themselves. Both become the same
//! JSON. Senders write it sloppily, and strangers write it on purpose, so
//! everything here has a limit.

use serde_json::{Map, Value};

const MOST_SCRIPTS: usize = 20;
const LARGEST_SCRIPT: usize = 256 * 1024;
const MOST_ITEMS: usize = 200;
const MOST_PROPERTIES: usize = 4_000;
const DEEPEST: usize = 256;
const LONGEST_VALUE: usize = 1_000;
/// HTML beyond this is not looked at.
const LARGEST_HTML: usize = 4 * 1024 * 1024;
/// How deep things may stand in each other when they are looked for.
const NESTED: usize = 8;

/// Everything of a type somebody could use, in the order it was found.
pub fn read(html: &str) -> Vec<Value> {
    let html = &html[..floor(html, LARGEST_HTML)];
    let mut out = vec![];
    if holds(html, "ld+json") {
        for text in scripts(html) {
            for value in parse(text) {
                collect(value, 0, &mut out);
            }
        }
    }
    if holds(html, "itemscope") {
        out.extend(microdata(html));
    }
    out.truncate(MOST_ITEMS);
    out
}

/// The type of an item without the address in front of it, in small letters.
pub fn types(item: &Value) -> Vec<String> {
    let one = |v: &Value| {
        let name = v.as_str()?.trim().trim_end_matches('/');
        Some(name.rsplit(['/', '#', ':']).next()?.to_ascii_lowercase())
    };
    match get(item, "@type") {
        Some(Value::Array(all)) => all.iter().filter_map(one).collect(),
        Some(v) => one(v).into_iter().collect(),
        None => vec![],
    }
}

/// A property, in whatever case it was written.
pub fn get<'a>(item: &'a Value, name: &str) -> Option<&'a Value> {
    let map = item.as_object()?;
    map.get(name).or_else(|| {
        let found = map.iter().find(|(k, _)| k.eq_ignore_ascii_case(name));
        found.map(|(_, v)| v)
    })
}

fn floor(text: &str, at: usize) -> usize {
    if text.len() <= at {
        return text.len();
    }
    (0..=at)
        .rev()
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(0)
}

/// `find` that doesn't mind capitals. `wanted` is in small letters.
fn position(text: &str, wanted: &str, from: usize) -> Option<usize> {
    let (text, wanted) = (text.as_bytes(), wanted.as_bytes());
    let last = text.len().checked_sub(wanted.len())?;
    (from..=last).find(|at| {
        text[*at].eq_ignore_ascii_case(&wanted[0])
            && text[*at..at + wanted.len()].eq_ignore_ascii_case(wanted)
    })
}

fn holds(text: &str, wanted: &str) -> bool {
    position(text, wanted, 0).is_some()
}

fn scripts(html: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(start) = position(html, "<script", at) {
        let Some(open) = html[start..].find('>').map(|i| start + i + 1) else {
            break;
        };
        let end = position(html, "</script", open).unwrap_or(html.len());
        if holds(&html[start..open], "ld+json") && end - open <= LARGEST_SCRIPT {
            out.push(&html[open..end]);
        }
        at = end.max(open);
        if out.len() == MOST_SCRIPTS {
            break;
        }
    }
    out
}

/// Every JSON value in a script, as written or, if that fails, mended.
fn parse(text: &str) -> Vec<Value> {
    let all = |text: &str| {
        let values = serde_json::Deserializer::from_str(text).into_iter::<Value>();
        values.collect::<Result<Vec<_>, _>>().ok()
    };
    all(text).or_else(|| all(&mended(text))).unwrap_or_default()
}

/// Without comments around it, commas before a closing bracket and raw line
/// breaks in a text.
fn mended(text: &str) -> String {
    let mut text = text.replace(['\u{feff}', '\u{a0}'], " ");
    for wrapper in ["<!--", "-->", "//<![CDATA[", "<![CDATA[", "//]]>", "]]>"] {
        text = text.replace(wrapper, " ");
    }
    if !text.contains('"') && text.contains("&quot;") {
        text = text.replace("&quot;", "\"").replace("&amp;", "&");
    }
    let mut out = String::with_capacity(text.len());
    let (mut quoted, mut escaped) = (false, false);
    for c in text.chars() {
        if quoted {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            out.push(if c.is_control() { ' ' } else { c });
            continue;
        }
        match c {
            '"' => quoted = true,
            '}' | ']' => {
                let kept = out.trim_end().trim_end_matches(',').len();
                if out.trim_end().ends_with(',') {
                    out.truncate(kept);
                }
            }
            // Statements that belong to a script and not to the data.
            ';' => continue,
            _ => {}
        }
        out.push(c);
    }
    out
}

/// Items in lists and in `@graph`.
fn collect(value: Value, depth: usize, out: &mut Vec<Value>) {
    if depth > NESTED || out.len() >= MOST_ITEMS {
        return;
    }
    match value {
        Value::Array(all) => all.into_iter().for_each(|v| collect(v, depth + 1, out)),
        Value::Object(map) => {
            if let Some(graph) = map.get("@graph") {
                collect(graph.clone(), depth + 1, out);
            }
            if map.keys().any(|k| k.eq_ignore_ascii_case("@type")) {
                out.push(Value::Object(map));
            }
        }
        _ => {}
    }
}

/// An open element.
struct Open<'a> {
    name: &'a str,
    /// The item it began.
    item: Option<usize>,
    /// The property its text is the value of.
    text_of: Option<Text>,
}

struct Text {
    item: usize,
    name: String,
    value: String,
}

/// An item and where it hangs: in a property of another one, or nowhere.
struct Item {
    map: Map<String, Value>,
    parent: Option<(usize, String)>,
}

const VOID: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

fn microdata(html: &str) -> Vec<Value> {
    let mut items: Vec<Item> = vec![];
    let mut open: Vec<Open<'_>> = vec![];
    let mut properties = 0;
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.split_once("-->").map_or("", |(_, r)| r);
            continue;
        }
        let tag = rest.starts_with('<')
            && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        if !tag {
            let first = rest.chars().next().map_or(1, char::len_utf8);
            let end = rest[first..].find('<').map_or(rest.len(), |i| i + first);
            let innermost = open.iter_mut().rev().find_map(|o| o.text_of.as_mut());
            if let Some(text) = innermost.filter(|t| t.value.len() < LONGEST_VALUE) {
                text.value
                    .push_str(&rest[..floor(rest, end.min(LONGEST_VALUE))]);
            }
            rest = &rest[end..];
            continue;
        }
        let end = tag_end(rest);
        let inside = rest[1..end].trim_end_matches('>');
        rest = &rest[end..];
        if let Some(name) = inside.strip_prefix('/') {
            let name = name.trim();
            if let Some(at) = open.iter().rposition(|o| o.name.eq_ignore_ascii_case(name)) {
                for closed in open.drain(at..).rev() {
                    if let Some(text) = closed.text_of {
                        put(&mut items, text.item, &text.name, text.value.into());
                    }
                }
            }
            continue;
        }
        let name_end = inside
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(inside.len());
        let (name, attributes) = inside.split_at(name_end);
        let attributes = attributes_of(attributes);
        let attribute = |wanted: &str| {
            let found = attributes
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(wanted));
            found.map(|(_, v)| v.as_str())
        };
        let around = open.iter().rev().find_map(|o| o.item);
        let property = attribute("itemprop")
            .and_then(|p| p.split_whitespace().next())
            .map(str::to_string)
            .filter(|_| properties < MOST_PROPERTIES);
        properties += usize::from(property.is_some());
        let mut this = Open {
            name,
            item: None,
            text_of: None,
        };
        let new_item = attribute("itemscope").is_some() && items.len() < MOST_ITEMS;
        if new_item {
            let mut map = Map::new();
            if let Some(kind) = attribute("itemtype") {
                map.insert("@type".into(), kind.into());
            }
            this.item = Some(items.len());
            let parent = around.zip(property);
            items.push(Item { map, parent });
        } else if let Some((item, property)) = around.zip(property) {
            let given = match name.to_ascii_lowercase().as_str() {
                "a" | "link" | "area" => attribute("href"),
                "img" | "iframe" | "embed" | "source" => attribute("src"),
                "time" => attribute("datetime"),
                "data" | "meter" => attribute("value"),
                _ => None,
            };
            match attribute("content").or(given) {
                Some(value) => put(&mut items, item, &property, value.into()),
                None => {
                    this.text_of = Some(Text {
                        item,
                        name: property,
                        value: String::new(),
                    });
                }
            }
        }
        let empty = inside.ends_with('/') || VOID.iter().any(|v| name.eq_ignore_ascii_case(v));
        if !empty && open.len() < DEEPEST {
            open.push(this);
        }
    }
    for left in open.into_iter().rev() {
        if let Some(text) = left.text_of {
            put(&mut items, text.item, &text.name, text.value.into());
        }
    }
    // An item is complete before the one around it, which came first.
    let mut out = vec![];
    while let Some(item) = items.pop() {
        let value = Value::Object(item.map);
        match item.parent {
            None => out.push(value),
            Some((parent, name)) => match items[parent].map.get_mut(&name) {
                // They are taken from the last one to the first.
                Some(Value::Array(all)) => all.insert(0, value),
                Some(one) => *one = Value::Array(vec![value, one.take()]),
                None => put(&mut items, parent, &name, value),
            },
        }
    }
    out.reverse();
    out
}

/// Several values of one property become a list.
fn put(items: &mut [Item], at: usize, name: &str, value: Value) {
    let value = match value {
        Value::String(text) => {
            let text = crate::render::text::html_to_text(&text);
            Value::String(text)
        }
        other => other,
    };
    let map = &mut items[at].map;
    match map.get_mut(name) {
        None => {
            map.insert(name.to_string(), value);
        }
        Some(Value::Array(all)) => all.push(value),
        Some(one) => *one = Value::Array(vec![one.take(), value]),
    }
}

/// Where a tag ends: at the first `>` that isn't in quotes.
fn tag_end(text: &str) -> usize {
    let mut quote = None;
    for (i, b) in text.bytes().enumerate() {
        match (quote, b) {
            (Some(q), _) if q == b => quote = None,
            (Some(_), _) => {}
            // A quote only opens a value.
            (None, b'"' | b'\'') if text[..i].trim_end().ends_with('=') => quote = Some(b),
            (None, b'>') => return i + 1,
            _ => {}
        }
    }
    // A quote that never closes: the tag ends at its first bracket.
    text.find('>').map_or(text.len(), |i| i + 1)
}

fn attributes_of(text: &str) -> Vec<(&str, String)> {
    let mut out = vec![];
    let mut rest = text.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
    while !rest.is_empty() && out.len() < 60 {
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        let after = after.trim_start();
        let (value, left) = match after.strip_prefix('=') {
            None => ("", after),
            Some(after) => {
                let after = after.trim_start();
                match after.chars().next() {
                    Some(q @ ('"' | '\'')) => after[1..].split_once(q).unwrap_or((&after[1..], "")),
                    _ => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
                }
            }
        };
        if !name.is_empty() {
            out.push((name, crate::render::text::html_to_text(value)));
        }
        let left = left.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        // Always at least one step, whatever is written there.
        rest = if left.len() < rest.len() {
            left
        } else {
            &rest[rest.chars().next().map_or(1, char::len_utf8)..]
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ld(text: &str) -> Vec<Value> {
        read(&format!(
            "<p>Hi</p><SCRIPT type='application/ld+json'>{text}</SCRIPT>"
        ))
    }

    #[test]
    fn json_as_senders_write_it() {
        let wanted = json!({"@type": "Order", "orderNumber": "7"});
        for text in [
            r#"{"@type":"Order","orderNumber":"7"}"#,
            r#"[{"@type":"Order","orderNumber":"7",},]"#,
            r#"<!-- {"@context":"x","@graph":[{"@type":"Order","orderNumber":"7"}]} -->"#,
            "//<![CDATA[\n{\"@type\":\"Order\",\n\"orderNumber\":\"7\"};\n//]]>",
            "{&quot;@type&quot;:&quot;Order&quot;,&quot;orderNumber&quot;:&quot;7&quot;}",
        ] {
            assert_eq!(ld(text), std::slice::from_ref(&wanted), "{text}");
        }
        assert_eq!(
            ld("{\"@type\":\"Order\",\"name\":\"a\nb\"}")[0]["name"],
            "a b"
        );
        assert_eq!(ld("not json"), Vec::<Value>::new());
    }

    #[test]
    fn names_and_types_in_any_case() {
        let item =
            json!({"@TYPE": ["http://schema.org/FlightReservation"], "ReservationNumber": "K7"});
        assert_eq!(types(&item), ["flightreservation"]);
        assert_eq!(get(&item, "reservationNumber"), Some(&json!("K7")));
    }

    #[test]
    fn microdata_becomes_the_same_json() {
        let html = r#"<div itemscope itemtype="http://schema.org/ParcelDelivery">
          <meta itemprop="trackingNumber" content="1Z &amp; 2"/>
          <link itemprop="trackingUrl" href="https://a.example/t?a=1&amp;b=2">
          <div itemprop="carrier" itemscope itemtype="http://schema.org/Organization">
            By <b itemprop="name">Swift <i>Parcels</i></b></div>
          <time itemprop="expectedArrivalUntil" datetime="2027-03-04">Thursday</time>
          <p itemprop="itemShipped" itemscope><span itemprop="name">Lamp</span></p>
          <p itemprop="itemShipped" itemscope><span itemprop="name">Bulb</span></p>
        </div>"#;
        assert_eq!(
            read(html),
            [json!({
                "@type": "http://schema.org/ParcelDelivery",
                "trackingNumber": "1Z & 2",
                "trackingUrl": "https://a.example/t?a=1&b=2",
                "carrier": {"@type": "http://schema.org/Organization", "name": "Swift Parcels"},
                "expectedArrivalUntil": "2027-03-04",
                "itemShipped": [{"name": "Lamp"}, {"name": "Bulb"}],
            })]
        );
    }

    #[test]
    fn hostile_markup_ends() {
        let started = std::time::Instant::now();
        read(&"<div itemscope itemprop=a>".repeat(60_000));
        read(&"<a b='".repeat(60_000));
        read(&"<script type=ld+json>".repeat(60_000));
        read(&format!("itemscope {}", "<".repeat(400_000)));
        read(&format!("itemscope <p {}>", "=".repeat(200_000)));
        ld(&"[".repeat(100_000));
        ld(&",".repeat(200_000));
        ld(&", ]".repeat(60_000));
        // Far more than it takes, also on a busy computer.
        assert!(started.elapsed().as_secs() < 40, "{:?}", started.elapsed());
    }
}
