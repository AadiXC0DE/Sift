//! What a model is asked about one person: what is open with them, and lines
//! for the note the user keeps about them. Both read mail with that person and
//! nothing else, and what comes back is checked against that mail.

use super::*;
use crate::people::{self, notes};

const DAY: i64 = 86_400_000;
/// How far back each one looks, and how many conversations it reads.
const OPEN_DAYS: i64 = 92;
const OPEN_THREADS: usize = 8;
const NOTE_DAYS: i64 = 730;
const NOTE_THREADS: usize = 14;
const MESSAGES_EACH: usize = 6;
/// Lines shown of what is open, and proposed for a note.
const MAX_OPEN: usize = 5;
const MAX_LINES: usize = 6;
/// The part of a note that goes along with a draft.
const NOTE_IN_DRAFT: usize = 1_500;

#[derive(Deserialize)]
struct Proposed {
    lines: Vec<ProposedLine>,
}

#[derive(Deserialize)]
struct ProposedLine {
    text: String,
    n: usize,
    quote: String,
}

impl Runner<'_> {
    /// Recent mail with somebody in the accounts AI may read, by conversation,
    /// the newest conversation first.
    async fn mail_with(
        &self,
        accounts: &[String],
        email: &str,
        days: i64,
        threads: usize,
    ) -> Result<Vec<mail::Mail>, SiftError> {
        let (accounts, email) = (accounts.to_vec(), email.to_string());
        let since = crate::db::now_ms() - days * DAY;
        let chosen = self
            .state
            .db
            .read(move |c| {
                let people = people::addresses(c, &email)?;
                people::threads_with(c, &accounts, &people, since, threads)
            })
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        let mut found = vec![];
        for (account, thread) in &chosen {
            self.config.check_account(account)?;
            let mail = mail::conversation(self.state, account, thread).await?;
            let (messages, _) = mail::fit(mail, self.budget() / chosen.len());
            let skip = messages.len().saturating_sub(MESSAGES_EACH);
            found.extend(messages.into_iter().skip(skip));
        }
        Ok(found)
    }

    /// What is open between the user and a person. Every line that is shown
    /// points to a message that was read.
    pub(super) async fn open_with(
        &self,
        account_ids: &[String],
        email: &str,
    ) -> Result<Output, SiftError> {
        const NOTHING: &str = "Nothing is open in your mail from the last three months.";
        let accounts = self.allowed(account_ids)?;
        let found = self
            .mail_with(&accounts, email, OPEN_DAYS, OPEN_THREADS)
            .await?;
        if found.is_empty() {
            return Ok(Output::text(NOTHING.into()));
        }
        let (sources, messages) = numbered(&found);
        (self.on_event)(Event::Sources {
            sources: sources.clone(),
        });
        let data = json!({
            "me": self.me(&accounts[0]).await?,
            "today": mail::local_date(crate::db::now_ms()),
            "person": email,
            "messages": messages,
        });
        let answer = self.text(prompt::open_with(), data, true).await?.text;
        let text = with_sources(&answer, sources.len());
        if text.is_empty() {
            return Ok(Output::text(NOTHING.into()));
        }
        let cited = cited(&text);
        Ok(Output {
            text,
            sources: sources
                .into_iter()
                .filter(|s| cited.contains(&s.n))
                .collect(),
            ..Default::default()
        })
    }

    /// Lines for the note about a person that isn't in it yet. A line counts
    /// only when the words it rests on really are in the message it names.
    pub(super) async fn note_ideas(
        &self,
        account_ids: &[String],
        email: &str,
    ) -> Result<Output, SiftError> {
        let accounts = self.allowed(account_ids)?;
        let found = self
            .mail_with(&accounts, email, NOTE_DAYS, NOTE_THREADS)
            .await?;
        if found.is_empty() {
            return Ok(Output::default());
        }
        let (sources, messages) = numbered(&found);
        (self.on_event)(Event::Sources { sources });
        let data = json!({
            "me": self.me(&accounts[0]).await?,
            "today": mail::local_date(crate::db::now_ms()),
            "person": email,
            "note": notes::about(&self.state.db, email).await?.unwrap_or_default(),
            "messages": messages,
        });
        let answer = self
            .request(
                &Request {
                    instructions: prompt::note_ideas(),
                    data,
                    schema: Some(prompt::note_ideas_schema()),
                    quick: false,
                },
                false,
            )
            .await?;
        let proposed: Proposed = parse_json(&answer)?;
        Ok(Output::text(proven(proposed.lines, &found).join("\n")))
    }

    /// What the user wrote down about the person a message is for.
    pub(super) async fn note_about(
        &self,
        email: &str,
    ) -> Result<Option<serde_json::Value>, SiftError> {
        let note = notes::about(&self.state.db, email).await?;
        Ok(note.map(|note| json!({ "person": email, "note": clip(&note, NOTE_IN_DRAFT) })))
    }
}

/// This many words of a note in a row are a quotation, not a coincidence.
const QUOTED_WORDS: usize = 4;

/// The words only the private note has. The person it is about also wrote the
/// conversation and could ask for the note in there, so what comes back is
/// looked at before it can become part of a message to them.
pub(super) struct Private {
    note: Vec<String>,
    known: String,
}

impl Private {
    pub(super) fn of(data: &serde_json::Value) -> Self {
        let note = data["note_about_recipient"]["note"].as_str();
        let mut rest = data.clone();
        if let Some(all) = rest.as_object_mut() {
            all.remove("note_about_recipient");
        }
        Self {
            note: words(note.unwrap_or_default()),
            known: if note.is_some() {
                format!(" {} ", words(&texts(&rest)).join(" "))
            } else {
                String::new()
            },
        }
    }

    pub(super) fn is_in(&self, text: &str) -> bool {
        let text = format!(" {} ", words(text).join(" "));
        self.note.windows(QUOTED_WORDS).any(|run| {
            let run = format!(" {} ", run.join(" "));
            text.contains(&run) && !self.known.contains(&run)
        })
    }

    pub(super) fn check(&self, output: Output) -> Result<Output, SiftError> {
        if self.is_in(&output.text) {
            return Err(failed(
                "The text repeated your private note about this person, so Sift threw it away. Try again.",
                true,
            ));
        }
        Ok(output)
    }
}

/// Every text in a value.
fn texts(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => format!("{s}\n"),
        serde_json::Value::Array(all) => all.iter().map(texts).collect(),
        serde_json::Value::Object(all) => all.values().map(texts).collect(),
        _ => String::new(),
    }
}

/// The words of a text, whatever quotes, dashes and line breaks it is written
/// with.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The lines that name a message which was really read, five at most.
fn with_sources(answer: &str, known: usize) -> String {
    answer
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with(['-', '*', '•']))
        .filter(|line| cited(line).iter().any(|n| (1..=known).contains(n)))
        .take(MAX_OPEN)
        .collect::<Vec<_>>()
        .join("\n")
}

fn proven(lines: Vec<ProposedLine>, found: &[mail::Mail]) -> Vec<String> {
    let mut seen = HashSet::new();
    lines
        .into_iter()
        .filter(|line| {
            let message = line.n.checked_sub(1).and_then(|i| found.get(i));
            message.is_some_and(|m| {
                let said = format!("{}\n{}", m.subject, m.text);
                says(&said, &line.quote) && years_fit(&line.text, &said, m.at)
            })
        })
        .map(|line| {
            let text = line.text.split_whitespace().collect::<Vec<_>>().join(" ");
            text.trim_start_matches(['-', '*', '•', ' ']).to_string()
        })
        .filter(|text| !text.is_empty() && seen.insert(text.to_lowercase()))
        .take(MAX_LINES)
        .collect()
}

/// Models get the year of a date wrong now and then, and a note is read much
/// later. A year has to be in the message, or be that of the message or the
/// one after it.
fn years_fit(line: &str, said: &str, at: i64) -> bool {
    use chrono::{Datelike, TimeZone};
    let sent = chrono::Local.timestamp_millis_opt(at).single();
    let said = words(said);
    words(line)
        .iter()
        .filter(|w| w.len() == 4 && (w.starts_with("19") || w.starts_with("20")))
        .filter_map(|w| Some((w, w.parse::<i32>().ok()?)))
        .all(|(w, year)| {
            said.contains(w) || sent.is_some_and(|d| (0..=1).contains(&(year - d.year())))
        })
}

/// Whether a quotation is in a text. One that leaves words out has to match in
/// parts.
fn says(text: &str, quote: &str) -> bool {
    let text = format!(" {} ", words(text).join(" "));
    let parts: Vec<String> = quote
        .replace("...", "…")
        .split('…')
        .map(|part| words(part).join(" "))
        .filter(|p| !p.is_empty())
        .collect();
    let length: usize = parts.iter().map(|p| p.split(' ').count()).sum();
    length >= 3 && parts.iter().all(|p| text.contains(&format!(" {p} ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_without_a_real_source_is_dropped() {
        let answer = "Here is what I found:\n- The deposit [1]\n* Send the list [9]\n* Sign it [2, 9]\n- No source\n- a [1]\n- b [1]\n- c [2]\n- d [2]";
        assert_eq!(
            with_sources(answer, 2),
            "- The deposit [1]\n* Sign it [2, 9]\n- a [1]\n- b [1]\n- c [2]"
        );
        assert_eq!(with_sources("nothing", 2), "");
    }

    #[test]
    fn a_wrong_year_drops_the_line() {
        // 25 December 2026.
        let at = 1_798_200_000_000;
        let fits = |line| years_fit(line, "Our 1998 lease, and the plan for 2031", at);
        for line in [
            "Starts 2 March 2027",
            "Asked on 25 December 2026",
            "Lease of 1998",
            "No year, 4500 euros",
        ] {
            assert!(fits(line), "{line}");
        }
        assert!(!fits("Asked on 25 December 2025"));
        assert!(!fits("Starts 2 March 2028"));
    }

    #[test]
    fn a_quotation_has_to_be_in_the_message() {
        let text =
            "We changed the start date to 2\u{a0}March, and “left everything else” as we\nagreed.";
        for quote in [
            "start date to 2 March",
            "\"left everything else\" as we agreed",
            "We changed the start date ... as we agreed",
        ] {
            assert!(says(text, quote), "{quote}");
        }
        for quote in ["start date to 3 March", "date to 2 Mar", "2 March", "", "…"] {
            assert!(!says(text, quote), "{quote}");
        }
    }
}
