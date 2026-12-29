//! Mail as lines that rules can look through: accents off, full-width digits
//! and the many kinds of spaces and dashes made plain, quoted history gone.

/// More than any mail that carries a fact, and little enough to read at once.
const MOST_LINES: usize = 400;
const LONGEST_LINE: usize = 1_000;

const LETTERS: &[(&str, char)] = &[
    ("àáâãäåāăąæ", 'a'),
    ("çćč", 'c'),
    ("ďđ", 'd'),
    ("èéêëēęěė", 'e'),
    ("ğ", 'g'),
    ("ìíîïīįı", 'i'),
    ("ł", 'l'),
    ("ñńň", 'n'),
    ("òóôõöøōőœ", 'o'),
    ("ř", 'r'),
    ("śşšß", 's'),
    ("ťţ", 't'),
    ("ùúûüūůűų", 'u'),
    ("ýÿ", 'y'),
    ("źżž", 'z'),
];

fn bare(c: char) -> char {
    if c.is_ascii() {
        return c;
    }
    match c {
        // Not the comma: between two numbers it would look like a decimal sign.
        '，' => c,
        // Full-width letters, digits and signs, as in Japanese and Chinese.
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '०'..='९' => char::from(b'0' + (c as u32 - '०' as u32) as u8),
        '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{3000}' => ' ',
        '‐' | '‑' | '‒' | '–' | '—' | '−' => '-',
        '‘' | '’' | '´' => '\'',
        '“' | '”' | '„' | '«' | '»' => '"',
        _ => {
            let mut lower = c.to_lowercase();
            let (Some(one), None) = (lower.next(), lower.next()) else {
                return c;
            };
            let found = LETTERS.iter().find(|(all, _)| all.contains(one));
            match found {
                Some((_, b)) if one != c => b.to_ascii_uppercase(),
                Some((_, b)) => *b,
                None => c,
            }
        }
    }
}

/// Without accents, and with plain digits, spaces and dashes.
pub fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{ad}' | '\u{34f}')
        })
        .map(bare)
        .collect()
}

/// One line, once as written and once in small letters. Both have the same
/// byte offsets.
#[derive(Debug, Clone, Default)]
pub struct Line {
    pub text: String,
    pub low: String,
}

impl Line {
    pub fn new(text: &str) -> Self {
        let text: String = plain(text).chars().take(LONGEST_LINE).collect();
        let text = text.trim().to_string();
        let low = text.to_ascii_lowercase();
        Self { text, low }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// The lines of a message somebody wrote for this mail, without empty ones and
/// without what they quote. Addresses of web pages are left out: they are full
/// of numbers that mean nothing.
pub fn lines(body: &str) -> Vec<Line> {
    let mut out: Vec<Line> = vec![];
    for raw in body.lines() {
        let trimmed = raw.trim();
        if begins_history(trimmed) {
            break;
        }
        if trimmed.starts_with('>') {
            continue;
        }
        let line = Line::new(&without_links(trimmed));
        if !line.is_empty() {
            out.push(line);
        }
        if out.len() == MOST_LINES {
            break;
        }
    }
    joined_digits(out)
}

pub(crate) fn begins_history(line: &str) -> bool {
    line == "-----Original Message-----"
        || (line.starts_with("On ") && line.ends_with("wrote:"))
        || (line.starts_with("Am ") && line.ends_with("schrieb:"))
        || (line.starts_with("Le ") && line.ends_with("écrit :"))
        || line.starts_with("---------- Forwarded message")
}

fn without_links(line: &str) -> String {
    if !line.contains("://") && !line.contains("www.") {
        return line.to_string();
    }
    let is_link = |word: &str| word.contains("://") || word.contains("www.");
    let words = line
        .split(' ')
        .map(|word| if is_link(word) { "" } else { word });
    words.collect::<Vec<_>>().join(" ")
}

/// A code with every digit in a box of its own comes as one line for each.
fn joined_digits(lines: Vec<Line>) -> Vec<Line> {
    let single = |l: &Line| l.text.len() == 1 && l.text.as_bytes()[0].is_ascii_alphanumeric();
    let mut out: Vec<Line> = vec![];
    let mut at = 0;
    while at < lines.len() {
        let run = lines[at..].iter().take_while(|l| single(l)).count();
        if (4..=8).contains(&run) {
            let all: Vec<&str> = lines[at..at + run].iter().map(|l| &*l.text).collect();
            out.push(Line::new(&all.join(" ")));
            at += run;
        } else {
            out.push(lines[at].clone());
            at += 1;
        }
    }
    out
}

/// Where a phrase stands in a text, as whole words. Phrases are written
/// without accents and in small letters.
pub fn find(low: &str, phrase: &str) -> Option<usize> {
    find_from(low, phrase, 0)
}

pub fn find_from(low: &str, phrase: &str, from: usize) -> Option<usize> {
    let word = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
    let (bytes, wanted) = (low.as_bytes(), phrase.as_bytes());
    let mut at = from;
    while let Some(found) = low.get(at..)?.find(phrase) {
        let start = at + found;
        let end = start + phrase.len();
        let open = start > 0 && word(bytes.get(start - 1)) && word(wanted.first());
        let closed = word(bytes.get(end)) && word(wanted.last());
        if !open && !closed {
            return Some(start);
        }
        at = end;
    }
    None
}

pub fn has(low: &str, phrase: &str) -> bool {
    find(low, phrase).is_some()
}

pub fn any(low: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| has(low, p))
}

/// The first of some phrases in a text: where it begins and where it ends.
/// Of two that begin together the longer one.
pub fn first(low: &str, phrases: &[&str]) -> Option<(usize, usize)> {
    phrases
        .iter()
        .filter_map(|p| find(low, p).map(|at| (at, at + p.len())))
        .min_by_key(|(start, end)| (*start, usize::MAX - end))
}

/// Text from a mail for one line of the interface.
pub fn tidy(text: &str, longest: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::new();
    for c in words.join(" ").chars() {
        let hidden = matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{ad}');
        if !hidden && !c.is_control() {
            out.push(c);
        }
    }
    if out.chars().count() > longest {
        let cut: String = out.chars().take(longest.saturating_sub(1)).collect();
        out = format!("{}…", cut.trim_end());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_accent_has_its_letter() {
        assert_eq!(plain("Bestätigungscode"), "Bestatigungscode");
        assert_eq!(plain("Código de Verificación"), "Codigo de Verificacion");
        assert_eq!(plain("Hasło: ４８２９１３"), "Haslo: 482913");
        assert_eq!(plain("ÉCHÉANCE Łódź"), "ECHEANCE Lodz");
        assert_eq!(plain("१२३४५६"), "123456");
        assert_eq!(plain("4\u{200b}8\u{a0}2–9"), "48 2-9");
    }

    #[test]
    fn lines_leave_out_links_quotes_and_history() {
        let got = lines(
            "Hello\n\nsee https://a.example/x/123456 now\n> 482913\nOn Monday Ann wrote:\n999999",
        );
        let got: Vec<&str> = got.iter().map(|l| &*l.text).collect();
        assert_eq!(got, ["Hello", "see  now"]);
    }

    #[test]
    fn digits_in_boxes_become_one_line() {
        let got = lines("Your code\n4\n8\n2\n9\n1\n3\nThanks");
        let got: Vec<&str> = got.iter().map(|l| &*l.text).collect();
        assert_eq!(got, ["Your code", "4 8 2 9 1 3", "Thanks"]);
    }

    #[test]
    fn phrases_are_whole_words() {
        assert!(has("your code is", "code"));
        assert!(!has("your codebase is", "code"));
        assert!(!has("barcode", "code"));
        assert!(has("验证码是482913", "验证码"));
        assert_eq!(find("decode code", "code"), Some(7));
    }

    #[test]
    fn long_text_is_cut_and_directions_are_taken_out() {
        assert_eq!(tidy("  a \n b\u{202e}c ", 10), "a bc");
        assert_eq!(tidy("abcdefghij", 5), "abcd…");
    }
}
