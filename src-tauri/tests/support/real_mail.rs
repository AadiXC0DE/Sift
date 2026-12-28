//! A message as its bytes, for the stand-in server: its sections and its
//! BODYSTRUCTURE, cut out of the raw text the way a server does it. On purpose
//! not with the parser Sift uses, so that neither hides a fault of the other.

/// One leaf of the message: its section and its bytes as they are transferred.
pub struct Leaf {
    pub section: String,
    pub bytes: Vec<u8>,
}

pub struct RealMail {
    pub header: String,
    pub structure: String,
    pub leaves: Vec<Leaf>,
}

impl RealMail {
    pub fn read(raw: &[u8]) -> Self {
        let mut leaves = vec![];
        let structure = part(raw, "", &mut leaves);
        let (header, _) = halves(raw);
        Self {
            header: format!("{}\r\n\r\n", String::from_utf8_lossy(header)),
            structure,
            leaves,
        }
    }

    /// The files in it: their names and what is in them, decoded.
    pub fn files(raw: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mail = mail_parser::MessageParser::default().parse(raw).unwrap();
        mail.attachments()
            .map(|a| {
                let name = a.attachment_name().unwrap_or_default().to_string();
                (name, a.decoded().into_owned())
            })
            .collect()
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn halves(raw: &[u8]) -> (&[u8], &[u8]) {
    match find(raw, b"\r\n\r\n") {
        Some(at) => (&raw[..at], &raw[at + 4..]),
        None => (raw, b""),
    }
}

/// The value of a header, unfolded.
fn field(header: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(header)
        .replace("\r\n ", " ")
        .replace("\r\n\t", " ");
    let found = text.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.eq_ignore_ascii_case(name)).then(|| value.trim().to_string())
    });
    found
}

fn parameter(value: &str, name: &str) -> Option<String> {
    value.split(';').skip(1).find_map(|p| {
        let (key, value) = p.split_once('=')?;
        (key.trim().eq_ignore_ascii_case(name)).then(|| value.trim().trim_matches('"').to_string())
    })
}

fn quoted(value: Option<&str>) -> String {
    value.map_or("NIL".into(), |v| format!("\"{v}\""))
}

fn part(raw: &[u8], section: &str, leaves: &mut Vec<Leaf>) -> String {
    let (header, body) = halves(raw);
    let kind = field(header, "Content-Type").unwrap_or("text/plain".into());
    let mime = kind.split(';').next().unwrap().trim().to_lowercase();
    let (main, sub) = mime.split_once('/').unwrap();
    if main == "multipart" {
        let boundary = parameter(&kind, "boundary").expect("a boundary");
        let mark = format!("--{boundary}");
        let mut children = String::new();
        let mut rest = &body[find(body, mark.as_bytes()).expect("a first part")..];
        let mut n = 0;
        loop {
            rest = &rest[mark.len()..];
            if rest.starts_with(b"--") {
                break;
            }
            let next = format!("\r\n{mark}");
            let end = find(rest, next.as_bytes()).expect("an end");
            n += 1;
            let inner = if section.is_empty() {
                n.to_string()
            } else {
                format!("{section}.{n}")
            };
            children.push_str(&part(&rest[2..end], &inner, leaves));
            rest = &rest[end + 2..];
        }
        return format!("({children} \"{sub}\" (\"boundary\" \"{boundary}\") NIL NIL NIL)");
    }
    let section = if section.is_empty() { "1" } else { section };
    leaves.push(Leaf {
        section: section.into(),
        bytes: body.to_vec(),
    });
    let encoding = field(header, "Content-Transfer-Encoding").unwrap_or("7bit".into());
    let name = parameter(&kind, "name").map_or("NIL".into(), |n| format!("(\"name\" \"{n}\")"));
    let id = field(header, "Content-ID");
    let disposition = field(header, "Content-Disposition").map_or("NIL".into(), |d| {
        let how = d.split(';').next().unwrap().trim();
        let named = parameter(&d, "filename");
        let named = named.map_or("NIL".into(), |n| format!("(\"filename\" \"{n}\")"));
        format!("(\"{how}\" {named})")
    });
    let lines = if main == "text" { " 1" } else { "" };
    format!(
        "(\"{main}\" \"{sub}\" {name} {} NIL \"{encoding}\" {}{lines} NIL {disposition} NIL NIL)",
        quoted(id.as_deref()),
        body.len()
    )
}
