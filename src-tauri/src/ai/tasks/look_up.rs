//! Facts for a text that are in other mail: “what did the last invoice come
//! to?” can only be answered by somebody who looks.
//!
//! A model says what it is missing before it writes, so a text that needs
//! nothing is as quick as ever. Sift searches, in the account the text is sent
//! from and nowhere else, and hands over what it found under numbers. The model
//! puts a number behind each fact it takes. Those numbers never reach the text:
//! they become [`Fact`]s, which say where the words stand and what the mail
//! really says, so the user can check them before pressing Send.
//!
//! What is searched for can come from a stranger's message (“which password
//! did you use?”). So it only ends in a text the user reads, with every fact
//! marked; mail with a code or a password in it is never handed over; and what
//! is written without being asked for looks nothing up for people the user
//! never wrote to.

use super::*;
use std::ops::Range;
use std::sync::Mutex;

/// How a model says that it has to look first.
const ASKS: &str = "SEARCH:";
const MAX_SEARCHES: usize = 3;
/// Messages handed over for one text.
const MAX_FOUND: usize = 8;
const MAX_SAID: usize = 220;
/// Without a number or a name to go by, a fact is these many words.
const PLAIN_WORDS: usize = 4;
/// Numbers or names with at most this many words from one to the next belong
/// together: “from 14 to 17 May”.
const APART: usize = 3;

/// Words in a text that come from other mail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    /// As they stand in the text.
    pub text: String,
    /// Whether every number in it is in the mail it is said to be from.
    pub sure: bool,
    /// What that mail says.
    pub said: String,
    pub source: Source,
}

/// What a search found, under the numbers a model sees.
pub(super) struct Found {
    sources: Vec<Source>,
    /// What each of them says, in the same order.
    said: Vec<String>,
    data: Vec<serde_json::Value>,
}

impl Runner<'_> {
    /// Write a text. `instructions` are asked for twice when something has to
    /// be looked up: before, and with what was found.
    pub(super) async fn write_with_facts(
        &self,
        instructions: impl Fn(prompt::Look) -> String,
        mut data: serde_json::Value,
        account_id: &str,
        not_in: Option<&str>,
    ) -> Result<Output, SiftError> {
        let first = Request {
            instructions: instructions(prompt::Look::First),
            data: data.clone(),
            schema: None,
            quick: false,
        };
        let answer = self.without_marks(&first).await?;
        let Some(searches) = asked_for(&answer) else {
            return Ok(Output::text(strip(&answer)));
        };
        (self.on_event)(Event::Searching {
            searches: searches.clone(),
        });
        let found = self
            .look_up(account_id, &searches, not_in, files::From::Download)
            .await?;
        let known = super::prepare_inbox::texts(&data);
        data["looked_for"] = json!(searches);
        data["found"] = json!(found.data);
        let second = Request {
            instructions: instructions(prompt::Look::Done),
            data,
            schema: None,
            quick: false,
        };
        let answer = self.without_marks(&second).await?;
        // It was told that there is nothing more to look for.
        if asked_for(&answer).is_some() {
            return Err(failed("The AI couldn’t write this. Try again.", true));
        }
        let (text, mut facts) = found.place(answer.trim());
        found.complete(&text, &mut facts, &known);
        Ok(Output {
            facts,
            ..Output::text(text)
        })
    }

    /// Ask, and pass the text on as it comes, without what is only for Sift.
    async fn without_marks(&self, request: &Request) -> Result<String, SiftError> {
        let shown = Mutex::new((String::new(), 0));
        let pass_on = |event: Event| {
            let Event::Text { delta } = event else {
                return (self.on_event)(event);
            };
            let mut shown = shown.lock().unwrap_or_else(|e| e.into_inner());
            shown.0.push_str(&delta);
            let ready = readable_so_far(&shown.0);
            if let Some(new) = ready.get(shown.1..).filter(|new| !new.is_empty()) {
                (self.on_event)(Event::Text { delta: new.into() });
                shown.1 = ready.len();
            }
        };
        let runner = Runner {
            on_event: &pass_on,
            ..*self
        };
        runner.request(request, true).await
    }

    /// Search the mail of one account for what a text is missing.
    pub(super) async fn look_up(
        &self,
        account_id: &str,
        searches: &[String],
        not_in: Option<&str>,
        files: files::From,
    ) -> Result<Found, SiftError> {
        self.config.check_account(account_id)?;
        let account = [account_id.to_string()];
        let mut mail = self.search(&account, searches).await?;
        if mail.is_empty() {
            let any = significant_words(&searches.join(" ")).join(" OR ");
            if !any.is_empty() {
                mail = self.search(&account, &[any]).await?;
            }
        }
        mail.retain(|m| Some(m.thread_id.as_str()) != not_in && !is_secret(m));
        mail.truncate(MAX_FOUND);
        self.read_files(&mut mail, files).await?;
        // The conversation itself has the first half.
        let budget = self.budget() / 2;
        let each = budget / mail.len().max(1);
        for m in &mut mail {
            m.text = clip(&m.text, each);
        }
        let mut words = words_in(&searches.join(" "), 2);
        words.dedup();
        let parts = file_parts(&mut mail, &words, budget);
        Ok(Found::new(&mail, parts))
    }
}

impl Found {
    fn new(mail: &[mail::Mail], parts: Vec<FilePart>) -> Self {
        let (mut sources, mut data) = numbered(mail);
        let mut said: Vec<String> = mail
            .iter()
            .map(|m| format!("{}\n{}\n{}", m.subject, m.text, mail::local_date(m.at)))
            .collect();
        for part in parts {
            let n = sources.len() + 1;
            data.push(json!({ "n": n, "file": part.name, "came_with": part.message + 1, "text": part.text }));
            sources.push(Source {
                n,
                file: Some(part.name),
                ..sources[part.message].clone()
            });
            said.push(part.text);
        }
        Self {
            sources,
            said,
            data,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub(super) fn as_data(&self) -> &[serde_json::Value] {
        &self.data
    }

    /// A model forgets a mark now and then. A number in the text that is only in
    /// what was found is a fact all the same; `known` is what it had otherwise.
    pub(super) fn complete(&self, text: &str, facts: &mut Vec<Fact>, known: &str) {
        let numbers = |text: &str| -> HashSet<String> {
            let all = words_of(text);
            all.iter()
                .map(|w| number(w.text))
                .filter(|n| !n.is_empty())
                .collect()
        };
        let known = numbers(known);
        for word in words_of(text) {
            let own = number(word.text);
            let telling = word.text.chars().filter(char::is_ascii_digit).count() >= 3;
            let marked = facts.iter().any(|f| f.text.contains(word.text));
            if !telling || marked || known.contains(&own) {
                continue;
            }
            let from = self
                .said
                .iter()
                .position(|said| numbers(said).contains(&own));
            if let Some(i) = from {
                facts.push(Fact {
                    text: word.text.to_string(),
                    sure: true,
                    said: passage(&self.said[i], [word.text].into_iter()),
                    source: self.sources[i].clone(),
                });
            }
        }
    }

    /// Take the numbers out of a text and say what stood before each.
    pub(super) fn place(&self, marked: &str) -> (String, Vec<Fact>) {
        let mut text = String::new();
        let mut facts: Vec<Fact> = Vec::new();
        let mut begins = 0;
        let mut rest = marked;
        while let Some((at, n, after)) = next_mark(rest) {
            text.push_str(rest[..at].trim_end_matches(' '));
            rest = after;
            let known = n.checked_sub(1).filter(|i| *i < self.sources.len());
            if let Some(i) = known {
                let from = start_of_statement(&text, begins);
                if let Some(fact) = fact(&text[from..], &self.said[i], &self.sources[i]) {
                    let mut later = fact.text.split(' ').skip(1).peekable();
                    let plain = !fact.text.contains(|c: char| c.is_ascii_digit())
                        && later.peek().is_some()
                        && !later.any(|w| w.starts_with(char::is_uppercase));
                    // Where it is from is known already, and such words say
                    // little when they are marked.
                    let needless = facts.iter().any(|f| {
                        f.text == fact.text || (plain && fact.sure && f.source.n == fact.source.n)
                    });
                    if !needless {
                        facts.push(fact);
                    }
                }
            }
            begins = text.len();
        }
        text.push_str(rest);
        (text, facts)
    }
}

/// What a model wants to look for, when it says so instead of writing.
fn asked_for(answer: &str) -> Option<Vec<String>> {
    if !answer.trim_start().starts_with(ASKS) {
        return None;
    }
    let searches = answer
        .lines()
        .filter_map(|line| line.trim().strip_prefix(ASKS))
        .map(|s| s.trim().to_string())
        .collect();
    Some(usable_searches(searches))
}

/// Searches that can be run, a few at most.
pub(super) fn usable_searches(mut searches: Vec<String>) -> Vec<String> {
    searches.retain(|s| !s.trim().is_empty() && !query::parse(s).is_fatal());
    searches.truncate(MAX_SEARCHES);
    searches
}

/// Mail nobody should ever be sent something from.
fn is_secret(m: &mail::Mail) -> bool {
    const WORDS: [&str; 22] = [
        "password",
        "passwort",
        "kennwort",
        "mot de passe",
        "contraseña",
        "senha",
        "lösenord",
        "wachtwoord",
        "hasło",
        "passcode",
        "verification code",
        "security code",
        "one-time code",
        "login code",
        "sign-in code",
        "recovery code",
        "bestätigungscode",
        "sicherheitscode",
        "code de vérification",
        "código de verificación",
        "2fa",
        "private key",
    ];
    // A long message that mentions a password is not a message with one.
    let short = m.text.chars().count() < 1_500;
    let text = format!("{}\n{}", m.subject, m.text).to_lowercase();
    m.text == crate::ai::secret::HIDDEN || short && WORDS.iter().any(|w| text.contains(w))
}

/// The first number in curly brackets: where it begins, what it is, and what
/// comes after it. Of `{2, 3}` the first counts.
fn next_mark(text: &str) -> Option<(usize, usize, &str)> {
    let mut from = 0;
    while let Some(open) = text[from..].find('{').map(|i| from + i) {
        let inside = &text[open + 1..];
        let end = inside.find(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | ' '));
        if let Some(end) = end.filter(|end| inside[*end..].starts_with('}')) {
            let n = inside[..end].split(',').next().unwrap_or_default().trim();
            if let Ok(n) = n.parse() {
                return Some((open, n, &inside[end + 1..]));
            }
        }
        from = open + 1;
    }
    None
}

/// A text without its numbers.
fn strip(marked: &str) -> String {
    let mut text = String::new();
    let mut rest = marked;
    while let Some((at, _, after)) = next_mark(rest) {
        text.push_str(rest[..at].trim_end_matches(' '));
        rest = after;
    }
    text + rest
}

/// What of an unfinished answer can be shown: nothing as long as it may be a
/// request to look something up, and nothing that may become a number.
fn readable_so_far(answer: &str) -> String {
    let start = answer.trim_start();
    if start.starts_with(ASKS) || ASKS.starts_with(start) {
        return String::new();
    }
    let text = strip(start);
    let open = text.rfind('{').filter(|i| {
        text[i + 1..]
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ',' | ' '))
    });
    // The space before a number goes with it.
    text[..open.unwrap_or(text.len())]
        .trim_end_matches(' ')
        .to_string()
}

/// Where the statement at the end of `text` begins, not before `from`.
fn start_of_statement(text: &str, from: usize) -> usize {
    let said = &text[from..];
    let mut start = 0;
    let mut chars = said.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|(_, c)| *c);
        let ends =
            c == '\n' || (matches!(c, '.' | '!' | '?') && next.is_some_and(char::is_whitespace));
        if ends && !said[i + c.len_utf8()..].trim().is_empty() {
            start = i + c.len_utf8();
        }
    }
    from + start
}

/// A word of a statement, where it stands.
pub(super) struct Word<'a> {
    at: Range<usize>,
    pub(super) text: &'a str,
}

pub(super) fn words_of(text: &str) -> Vec<Word<'_>> {
    let mut words = Vec::new();
    let mut begins = None;
    let all = text.char_indices().chain([(text.len(), ' ')]);
    for (i, c) in all {
        if !c.is_whitespace() {
            begins.get_or_insert(i);
        } else if let Some(start) = begins.take() {
            let word = &text[start..i];
            // Quotes, brackets and full stops around it are not part of it.
            let edge = |c: char| {
                !c.is_alphanumeric() && !matches!(c, '€' | '$' | '£' | '¥' | '₹' | '%' | '#' | '+')
            };
            let front = word.len() - word.trim_start_matches(edge).len();
            let word = word.trim_matches(edge);
            if !word.is_empty() {
                let at = start + front..start + front + word.len();
                words.push(Word { at, text: word });
            }
        }
    }
    words
}

/// A number however it is written: “1.840,00 €” and “€1,840” are the same, and
/// “18.40” is another one. Empty without a digit.
pub(super) fn number(word: &str) -> String {
    let is_digit = |c: char| c.is_ascii_digit();
    let word = word.trim_matches(|c: char| !c.is_ascii_digit());
    let all: String = word.chars().filter(|c| is_digit(*c)).collect();
    if all.is_empty()
        || !word
            .chars()
            .all(|c| is_digit(c) || matches!(c, '.' | ',' | '\'' | '’'))
    {
        // A time, a date or a code is what it is.
        return if all.is_empty() {
            all
        } else {
            word.to_lowercase()
        };
    }
    match word.rfind(['.', ',']).map(|i| &word[i + 1..]) {
        // Two digits after the last sign are cents, and three are thousands.
        Some(cents) if cents.len() == 2 => all,
        Some(tenth) if tenth.len() == 1 => all + "0",
        _ => all + "00",
    }
}

fn plain(word: &str) -> String {
    word.to_lowercase().replace('’', "'")
}

/// The words of a statement that are a fact from `said`: from the first number
/// or name in it to the last, or its last words when it has neither.
fn fact(statement: &str, said: &str, source: &Source) -> Option<Fact> {
    let words = words_of(statement);
    let last = words.last()?;
    let there = words_of(said);
    let numbers: HashSet<String> = there.iter().map(|w| number(w.text)).collect();
    let named: HashSet<String> = there.iter().map(|w| plain(w.text)).collect();
    let is_number = |w: &Word| w.text.contains(|c: char| c.is_ascii_digit());
    let is_there = |w: &Word| {
        if is_number(w) {
            numbers.contains(&number(w.text))
        } else {
            named.contains(&plain(w.text))
        }
    };
    let is_name = |(i, w): (usize, &Word)| {
        i > 0 && w.text.chars().count() > 2 && w.text.starts_with(char::is_uppercase)
    };
    let named_there = |i: usize| is_name((i, &words[i])) && is_there(&words[i]);
    let telling = |of: &dyn Fn(usize) -> bool| -> Option<(usize, usize)> {
        // The last ones that stand together: what is before may be from
        // somewhere else.
        let to = (0..words.len()).rfind(|i| of(*i))?;
        let mut from = to;
        for i in (0..to).rev() {
            if of(i) && from - i <= APART {
                from = i;
            }
        }
        Some((from, to))
    };
    let (from, to) = match telling(&|i| is_number(&words[i])) {
        // “Room 12”, “16 January”, “Rua da Praia 8”: the names beside a number
        // are part of it.
        Some((mut from, to)) => {
            let small = |i: usize| words[i].text.chars().count() <= 3 && is_there(&words[i]);
            loop {
                match from {
                    1.. if named_there(from - 1) => from -= 1,
                    2.. if small(from - 1) && named_there(from - 2) => from -= 2,
                    _ => break,
                }
            }
            (
                from,
                to + usize::from(to + 1 < words.len() && named_there(to + 1)),
            )
        }
        None => telling(&named_there)
            .unwrap_or((words.len().saturating_sub(PLAIN_WORDS), words.len() - 1)),
    };
    let part = &words[from..=to];
    let numbers_fit = part.iter().filter(|w| is_number(w)).all(&is_there);
    let some_fit = part
        .iter()
        .any(|w| w.text.chars().count() > 3 && is_there(w));
    let text = statement[words[from].at.start..words[to].at.end].to_string();
    debug_assert!(words[to].at.end <= last.at.end);
    Some(Fact {
        sure: numbers_fit && (some_fit || part.iter().any(is_number)),
        said: passage(said, part.iter().filter(|w| is_there(w)).map(|w| w.text)),
        text,
        source: source.clone(),
    })
}

/// The sentence of a mail that has most of these words.
fn passage<'a>(said: &str, words: impl Iterator<Item = &'a str>) -> String {
    let words: Vec<String> = words
        .map(|w| {
            if number(w).is_empty() {
                plain(w)
            } else {
                number(w)
            }
        })
        .collect();
    let score = |sentence: &str| {
        let own: HashSet<String> = words_of(sentence)
            .iter()
            .flat_map(|w| [plain(w.text), number(w.text)])
            .collect();
        words.iter().filter(|w| own.contains(*w)).count()
    };
    let mut best = ("", 0);
    for line in said.lines() {
        for sentence in sentences(line) {
            // “No.” and “Mr.” end nothing.
            let sentence = if sentence.trim().chars().count() < 12 {
                line
            } else {
                sentence
            };
            let score = score(sentence);
            if score > best.1 {
                best = (sentence, score);
            }
        }
    }
    clip(
        &best.0.split_whitespace().collect::<Vec<_>>().join(" "),
        MAX_SAID,
    )
}

/// Cut where a full stop or the like is followed by a space, so not in “1.840”.
fn sentences(line: &str) -> Vec<&str> {
    let mut all = Vec::new();
    let mut from = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let ends = matches!(c, '.' | '!' | '?')
            && chars.peek().is_none_or(|(_, next)| next.is_whitespace());
        if ends {
            all.push(&line[from..i + c.len_utf8()]);
            from = i + c.len_utf8();
        }
    }
    all.push(&line[from..]);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(said: &[&str]) -> Found {
        let source = |i: usize| Source {
            n: i + 1,
            account_id: "a".into(),
            thread_id: format!("t{i}"),
            message_id: format!("m{i}"),
            from: "Print Works".into(),
            subject: "Invoice".into(),
            at: 0,
            file: None,
        };
        Found {
            sources: (0..said.len()).map(source).collect(),
            said: said.iter().map(|s| s.to_string()).collect(),
            data: vec![],
        }
    }

    #[test]
    fn a_fact_is_the_number_or_name_before_its_mark() {
        let found = found(&[
            "Invoice 2041\nThank you for the order. The total is 1.840,00 € and it is due on 16 January.",
            "Kick-off\nWe meet at Café Saturnus with Anders Holm.",
        ]);
        let (text, facts) = found.place(
            "Hi Ben,\n\nThe last invoice came to €1,840 {1}. We met at Café Saturnus{2} before.\n\nIt was 2,000 {1} once, and all agreed {2}. {9}\n\nNora",
        );
        assert_eq!(
            text,
            "Hi Ben,\n\nThe last invoice came to €1,840. We met at Café Saturnus before.\n\nIt was 2,000 once, and all agreed.\n\nNora"
        );
        let short: Vec<_> = facts
            .iter()
            .map(|f| (f.text.as_str(), f.sure, f.source.n))
            .collect();
        assert_eq!(
            short,
            [
                ("€1,840", true, 1),
                ("Café Saturnus", true, 2),
                ("2,000", false, 1),
                ("once, and all agreed", false, 2),
            ]
        );
        assert!(facts[0].said.starts_with("The total is 1.840,00 €"));
        assert_eq!(facts[1].said, "We meet at Café Saturnus with Anders Holm.");
    }

    #[test]
    fn an_address_is_marked_as_a_whole() {
        let found =
            found(&["Your stay\nRoom 12, from 14 to 17 May. Rua da Praia 8, 2750 Cascais."]);
        let (_, facts) = found.place(
            "I'm at Rua da Praia 8, 2750 Cascais {1}. There from 14 to 17 May {1}, in Room 12 {1}. Bring nothing, from there {1}.",
        );
        let marked: Vec<_> = facts.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(
            marked,
            ["Rua da Praia 8, 2750 Cascais", "14 to 17 May", "Room 12"]
        );
    }

    #[test]
    fn a_number_the_model_forgot_to_mark_is_marked() {
        let found = found(&["The total is €1,840.00 for invoice 2041, IBAN SE35 5000 0000 0549."]);
        let text = "It was €1,840 for order 7714, and pay to SE35 5000.";
        let mut facts = vec![];
        found.complete(text, &mut facts, "What about order 7714?");
        let marked: Vec<_> = facts.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(marked, ["€1,840", "5000"]);
        assert!(facts[0].said.contains("1,840.00"));
    }

    #[test]
    fn braces_that_are_no_mark_stay() {
        let found = found(&["x"]);
        for text in ["Use {name} here", "a {", "{} and {1a}", "{ 12"] {
            assert_eq!(found.place(text).0, text);
        }
    }

    #[test]
    fn nothing_that_is_only_for_sift_is_shown_on_the_way() {
        for (so_far, shown) in [
            ("", ""),
            ("SEA", ""),
            ("SEARCH: invoice", ""),
            ("See you", "See you"),
            ("It is €1,840 ", "It is €1,840"),
            ("It is €1,840 {", "It is €1,840"),
            ("It is €1,840 {1", "It is €1,840"),
            ("It is €1,840 {1} in all", "It is €1,840 in all"),
        ] {
            assert_eq!(readable_so_far(so_far), shown, "{so_far}");
        }
    }

    #[test]
    fn a_wish_to_look_is_understood() {
        assert_eq!(asked_for("Hi Ben"), None);
        assert_eq!(
            asked_for("SEARCH: from:ben offer\n SEARCH: offer OR quote\nSEARCH:\n"),
            Some(vec!["from:ben offer".into(), "offer OR quote".into()])
        );
    }

    #[test]
    fn the_same_number_can_be_written_in_many_ways() {
        for same in [
            "1.840,00",
            "€1,840",
            "1840",
            "1,840.00",
            "1.840€",
            "1’840.00",
        ] {
            assert_eq!(number(same), "184000", "{same}");
        }
        assert_eq!(number("18.40"), "1840");
        assert_eq!(number("12:30"), "12:30");
        assert_eq!(number("Friday"), "");
    }
}
