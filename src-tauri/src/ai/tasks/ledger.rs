//! Questions that every matching message has a part in: “How much did we pay
//! Print Works this year?”, “Which flights did I take?”. The messages are read
//! in parts and become a list, one line for each thing.
//!
//! A model finds the lines; everything that has to be right is Sift's. An
//! amount counts only when it stands in the message or file the line names,
//! what an invoice, its reminder and its receipt say is one line, and the sum
//! is worked out in the interface from the lines the user leaves in.

use super::look_up::{number, words_of};
use super::*;
use futures::StreamExt;

/// Conversations looked at for each search, and messages read for all of them.
const THREADS_EACH: usize = 60;
const MAX_READ: usize = 160;
const BATCH: usize = 16;
const EACH_CHARS: usize = 2_500;
const FILE_CHARS: usize = 2_500;
/// Requests at a time.
const AT_ONCE: usize = 3;
const MAX_WORDS: usize = 14;

/// One thing in the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub what: String,
    pub who: String,
    /// `YYYY-MM-DD`, or when the message was sent.
    pub day: String,
    /// In hundredths, so that adding up is exact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<i64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub currency: String,
    /// Whether the amount stands in the message like that.
    pub sure: bool,
    pub source: Source,
    /// Other messages about the same thing, which don't count again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Source>,
    /// Why it is probably not meant. It stays in sight, and out of the sum.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub out: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ledger {
    pub title: String,
    pub lines: Vec<Line>,
    /// Whether the amounts are to be added up.
    pub sum: bool,
    pub read: usize,
    /// There was more than is read for one question.
    pub more: bool,
}

/// What a model says about one message.
#[derive(Debug, Deserialize)]
struct Found {
    n: usize,
    what: String,
    #[serde(default)]
    who: String,
    #[serde(default)]
    day: String,
    #[serde(default)]
    amount: String,
    #[serde(default)]
    value: f64,
    #[serde(default)]
    currency: String,
}

#[derive(Deserialize)]
struct FoundAll {
    lines: Vec<Found>,
}

/// How the lines belong together.
#[derive(Debug, Default, Deserialize)]
struct Sorted {
    #[serde(default)]
    title: String,
    #[serde(default)]
    same: Vec<Vec<usize>>,
    #[serde(default)]
    out: Vec<Out>,
}

#[derive(Debug, Deserialize)]
struct Out {
    n: usize,
    why: String,
}

impl Runner<'_> {
    pub(super) async fn ledger(
        &self,
        accounts: &[String],
        question: &str,
        searches: &[String],
        sum: bool,
    ) -> Result<Output, SiftError> {
        let (mail, more) = self.every(accounts, searches).await?;
        if mail.is_empty() {
            return Ok(Output::text("Nothing in your mail matches that.".into()));
        }
        let total = mail.len();
        let read = std::sync::atomic::AtomicUsize::new(0);
        (self.on_event)(Event::Reading { done: 0, total });
        let batches: Vec<Vec<mail::Mail>> = mail.chunks(BATCH).map(<[_]>::to_vec).collect();
        let requests = batches.into_iter().map(|batch| {
            let read = &read;
            async move {
                let size = batch.len();
                let lines = self.lines_in(batch, question, sum).await;
                let done = read.fetch_add(size, std::sync::atomic::Ordering::Relaxed) + size;
                (self.on_event)(Event::Reading { done, total });
                lines
            }
        });
        let mut lines = Vec::new();
        let mut parts = futures::stream::iter(requests).buffered(AT_ONCE);
        while let Some(part) = parts.next().await {
            lines.extend(part?);
        }
        lines.sort_by(|a: &Line, b| a.day.cmp(&b.day).then(a.source.at.cmp(&b.source.at)));
        let sorted = self.sort_lines(question, &lines).await?;
        let ledger = Ledger {
            sum,
            read: total,
            more,
            ..settle(lines, sorted)
        };
        if ledger.lines.is_empty() {
            return Ok(Output::text(
                "I read the mail that matches, and none of it has that.".into(),
            ));
        }
        Ok(Output {
            text: ledger.as_text(),
            ledger: Some(ledger),
            ..Default::default()
        })
    }

    /// Everything some searches find, the newest first.
    async fn every(
        &self,
        accounts: &[String],
        searches: &[String],
    ) -> Result<(Vec<mail::Mail>, bool), SiftError> {
        let mut threads: Vec<(String, String)> = Vec::new();
        let mut more = false;
        for text in searches {
            let parsed = query::parse(text);
            let page = search_page(
                &self.state.db,
                accounts,
                &parsed,
                None,
                "ai",
                THREADS_EACH as i64,
            )
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
            more |= page.next_cursor.is_some();
            for row in page.rows {
                let key = (row.account_id, row.id);
                if !threads.contains(&key) {
                    threads.push(key);
                }
            }
        }
        let words = words_in(&searches.join(" "), 3);
        let mut mail = Vec::new();
        for (account, thread) in &threads {
            if mail.len() >= MAX_READ {
                more = true;
                break;
            }
            mail.extend(mail::best_in_thread(self.state, account, thread, &words).await?);
        }
        mail.truncate(MAX_READ);
        Ok((mail, more))
    }

    async fn lines_in(
        &self,
        mut batch: Vec<mail::Mail>,
        question: &str,
        sum: bool,
    ) -> Result<Vec<Line>, SiftError> {
        self.read_files(&mut batch, files::From::Download).await?;
        let mut said = Vec::new();
        for m in &mut batch {
            m.text = clip(&m.text, EACH_CHARS);
            let mut all = format!("{}\n{}", m.subject, m.text);
            for file in &mut m.files {
                if let files::Said::Text(text) = &mut file.said {
                    *text = clip(text, FILE_CHARS);
                    all.push('\n');
                    all.push_str(text);
                }
            }
            said.push(all);
        }
        let (sources, messages) = numbered(&batch);
        let request = Request {
            instructions: prompt::ledger(),
            data: json!({
                "me": self.me(&batch[0].account_id).await?,
                "today": mail::local_date(crate::db::now_ms()),
                "question": question,
                "amounts": sum,
                "messages": messages,
            }),
            schema: Some(prompt::ledger_schema()),
            quick: true,
        };
        let found: FoundAll = parse_json(&self.request(&request, false).await?)?;
        Ok(found
            .lines
            .into_iter()
            .filter_map(|line| proven_line(line, &sources, &said))
            .collect())
    }

    async fn sort_lines(&self, question: &str, lines: &[Line]) -> Result<Sorted, SiftError> {
        if lines.is_empty() {
            return Ok(Sorted::default());
        }
        let data: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                json!({
                    "n": i + 1, "what": l.what, "who": l.who, "day": l.day,
                    "amount": l.amount.map(|a| format!("{:.2} {}", a as f64 / 100.0, l.currency)),
                    "subject": l.source.subject, "from": l.source.from,
                })
            })
            .collect();
        let request = Request {
            instructions: prompt::sort_lines(),
            data: json!({
                "today": mail::local_date(crate::db::now_ms()),
                "question": question,
                "lines": data,
            }),
            schema: Some(prompt::sort_lines_schema()),
            quick: false,
        };
        parse_json(&self.request(&request, false).await?)
    }
}

/// A line that names a message which was read. The amount has to stand there.
fn proven_line(found: Found, sources: &[Source], said: &[String]) -> Option<Line> {
    let i = found.n.checked_sub(1).filter(|i| *i < sources.len())?;
    let source = sources[i].clone();
    let short = |text: &str| {
        let words: Vec<&str> = text.split_whitespace().take(MAX_WORDS).collect();
        words.join(" ").trim_end_matches('.').to_string()
    };
    let what = short(&found.what);
    if what.is_empty() {
        return None;
    }
    let currency: String = found.currency.trim().to_uppercase();
    let known = currency.len() == 3 && currency.chars().all(|c| c.is_ascii_alphabetic());
    let amount = (!found.amount.trim().is_empty() && known && found.value.is_finite())
        .then(|| (found.value * 100.0).round() as i64);
    let sure = amount.is_none_or(|hundredths| {
        let value = number(&format!("{:.2}", hundredths.abs() as f64 / 100.0));
        let written = words_of(&found.amount);
        let copied = written.iter().any(|w| number(w.text) == value);
        copied && is_money(&said[i], &value, &currency)
    });
    Some(Line {
        what,
        who: short(&found.who),
        day: super::promises::day(&found.day).unwrap_or_else(|| day_of(source.at)),
        currency: if amount.is_some() {
            currency
        } else {
            String::new()
        },
        amount,
        sure,
        source,
        also: vec![],
        out: String::new(),
    })
}

/// Whether an amount stands in a text as money: with cents, or beside a
/// currency. The year 2026 is no sum.
fn is_money(said: &str, value: &str, currency: &str) -> bool {
    const SIGNS: [char; 6] = ['€', '$', '£', '¥', '₹', '₩'];
    let words = words_of(said);
    let names = |w: Option<&super::look_up::Word>| {
        w.is_some_and(|w| {
            let low = w.text.to_uppercase();
            low == currency
                || low.contains(SIGNS)
                || matches!(
                    low.as_str(),
                    "KR" | "EURO" | "EUROS" | "RS" | "INR" | "ZŁ" | "CHF"
                )
        })
    };
    words.iter().enumerate().any(|(i, w)| {
        let has_cents = w
            .text
            .trim_end_matches(|c: char| !c.is_ascii_digit())
            .rsplit_once(['.', ','])
            .is_some_and(|(_, cents)| cents.len() == 2);
        number(w.text) == value
            && (has_cents
                || w.text.contains(SIGNS)
                || w.text.to_uppercase().contains(currency)
                || names(i.checked_sub(1).and_then(|i| words.get(i)))
                || names(words.get(i + 1)))
    })
}

fn day_of(at: i64) -> String {
    use chrono::TimeZone;
    let day = chrono::Local.timestamp_millis_opt(at).single();
    day.map(|d| d.date_naive().to_string()).unwrap_or_default()
}

/// Put together what is about the same thing, and set aside what isn't meant.
/// Lines with different amounts never become one: then nothing would say which
/// of them counts.
fn settle(lines: Vec<Line>, sorted: Sorted) -> Ledger {
    let mut into: Vec<usize> = (0..lines.len()).collect();
    for group in &sorted.same {
        let mut own = group
            .iter()
            .filter_map(|n| n.checked_sub(1))
            .filter(|i| *i < lines.len());
        let Some(first) = own.next() else { continue };
        // What the group comes to so far, also when its first line says nothing.
        let sum = |i: usize| lines[i].amount.map(|a| (a, lines[i].currency.clone()));
        let mut so_far = sum(first);
        for other in own {
            let its = sum(other);
            let agree = so_far.is_none() || its.is_none() || so_far == its;
            if into[first] == first && into[other] == other && other != first && agree {
                into[other] = first;
                so_far = so_far.or(its);
            }
        }
    }
    let mut kept: Vec<(usize, Line)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if into[i] == i {
            kept.push((i, line.clone()));
        }
    }
    for (i, line) in lines.into_iter().enumerate() {
        if into[i] == i {
            continue;
        }
        let Some((_, main)) = kept.iter_mut().find(|(k, _)| *k == into[i]) else {
            continue;
        };
        if main.amount.is_none() && line.amount.is_some() {
            (main.amount, main.currency, main.sure) = (line.amount, line.currency, line.sure);
        }
        if main.source.message_id != line.source.message_id {
            main.also.push(line.source);
        }
    }
    for out in sorted.out {
        if let Some((_, line)) = kept.iter_mut().find(|(i, _)| i + 1 == out.n) {
            let why: Vec<&str> = out.why.split_whitespace().take(MAX_WORDS).collect();
            line.out = why.join(" ").trim_end_matches('.').to_string();
            if line.out.is_empty() {
                line.out = "Probably not meant".into();
            }
        }
    }
    let title: Vec<&str> = sorted.title.split_whitespace().take(MAX_WORDS).collect();
    Ledger {
        title: title.join(" ").trim_end_matches(['.', ':']).to_string(),
        lines: kept.into_iter().map(|(_, line)| line).collect(),
        ..Default::default()
    }
}

impl Ledger {
    /// The same in a sentence, for the next question.
    fn as_text(&self) -> String {
        let counted = || self.lines.iter().filter(|l| l.out.is_empty());
        let mut sums: Vec<(String, i64)> = Vec::new();
        for line in counted().filter(|l| l.sure) {
            let Some(amount) = line.amount else { continue };
            match sums.iter_mut().find(|(c, _)| *c == line.currency) {
                Some((_, sum)) => *sum += amount,
                None => sums.push((line.currency.clone(), amount)),
            }
        }
        let title = if self.title.is_empty() {
            "Found"
        } else {
            &self.title
        };
        let sums: Vec<String> = sums
            .iter()
            .map(|(currency, sum)| format!("{:.2} {currency}", *sum as f64 / 100.0))
            .collect();
        let sums = match (self.sum, sums.is_empty()) {
            (true, false) => format!("{} in ", sums.join(" and ")),
            _ => String::new(),
        };
        format!("{title}: {sums}{}", counted().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(i: usize) -> Source {
        Source {
            n: i,
            account_id: "a".into(),
            thread_id: format!("t{i}"),
            message_id: format!("m{i}"),
            from: "Print Works".into(),
            subject: "Invoice".into(),
            at: 1_768_478_400_000,
            file: None,
        }
    }

    fn found(n: usize, amount: &str, value: f64) -> Found {
        Found {
            n,
            what: format!(" Posters  {n}. "),
            who: "Print Works".into(),
            day: "2026-01-16".into(),
            amount: amount.into(),
            value,
            currency: "eur".into(),
        }
    }

    #[test]
    fn an_amount_has_to_stand_in_the_message() {
        let sources = [source(1), source(2)];
        let said = [
            "The total is 1.840,00 € for order 77".to_string(),
            "It was 38.40 EUR".to_string(),
        ];
        let line = |f| proven_line(f, &sources, &said);
        let first = line(found(1, "1.840,00 €", 1840.0)).unwrap();
        assert_eq!(
            (first.what.as_str(), first.amount),
            ("Posters 1", Some(184_000))
        );
        assert_eq!((first.currency.as_str(), first.sure), ("EUR", true));
        assert!(line(found(2, "38.40", 38.4)).unwrap().sure);
        // Another amount, one that was misread, one from elsewhere, and a
        // number that is no money.
        for wrong in [
            found(1, "€1,480", 1480.0),
            found(1, "€1,840.00", 18.40),
            found(2, "38.40", 3840.0),
            found(1, "77", 77.0),
            found(1, "1.840,00 €", 1.84),
            found(2, "€1,840", 1840.0),
        ] {
            assert!(!line(wrong).unwrap().sure);
        }
        assert_eq!(line(found(3, "€5", 5.0)), None);
        assert_eq!(line(found(0, "€5", 5.0)), None);
        let none = line(found(2, "", 0.0)).unwrap();
        assert_eq!(
            (none.amount, none.sure, none.currency.as_str()),
            (None, true, "")
        );
    }

    #[test]
    fn a_line_without_an_amount_joins_only_one_that_has_one() {
        let line = |amount: Option<i64>| Line {
            what: "x".into(),
            who: String::new(),
            day: "2026-01-16".into(),
            amount,
            currency: "EUR".into(),
            sure: true,
            source: source(1),
            also: vec![],
            out: String::new(),
        };
        let lines = vec![line(None), line(Some(100)), line(Some(200))];
        let sorted = Sorted {
            same: vec![vec![1, 2, 3]],
            ..Default::default()
        };
        let left: Vec<_> = settle(lines, sorted)
            .lines
            .iter()
            .map(|l| l.amount)
            .collect();
        assert_eq!(left, [Some(100), Some(200)]);
    }

    #[test]
    fn an_invoice_its_reminder_and_its_receipt_count_once() {
        let line = |n: usize, amount: Option<i64>| Line {
            what: format!("Line {n}"),
            who: String::new(),
            day: "2026-01-16".into(),
            amount,
            currency: "EUR".into(),
            sure: true,
            source: source(n),
            also: vec![],
            out: String::new(),
        };
        let lines = vec![
            line(1, Some(184_000)),
            line(2, Some(184_000)),
            line(3, None),
            line(4, Some(5_000)),
            line(5, Some(9_900)),
        ];
        let sorted = Sorted {
            title: "Paid to Print Works in 2026:".into(),
            // The fourth has another amount, so it can't be the same.
            same: vec![vec![1, 2, 3, 4], vec![9, 1], vec![2, 5]],
            out: vec![Out {
                n: 5,
                why: "Only a quote, nothing was paid.".into(),
            }],
        };
        let mut ledger = settle(lines, sorted);
        ledger.sum = true;
        let short: Vec<_> = ledger
            .lines
            .iter()
            .map(|l| (l.what.as_str(), l.also.len(), l.out.as_str()))
            .collect();
        assert_eq!(
            short,
            [
                ("Line 1", 2, ""),
                ("Line 4", 0, ""),
                ("Line 5", 0, "Only a quote, nothing was paid"),
            ]
        );
        assert_eq!(
            ledger.as_text(),
            "Paid to Print Works in 2026: 1890.00 EUR in 2"
        );
    }
}
