//! Replies that are there before the user asks, and finishing what they began.

use super::*;
use serde_json::Value;

/// One way to answer: what it does, in a few words, and the whole message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplyIdea {
    pub label: String,
    pub text: String,
}

/// The message being written, as far as the user has got.
pub(super) struct Writing<'a> {
    pub account_id: &'a str,
    /// The account the conversation is in, which can be another one.
    pub owner: &'a str,
    pub thread_id: Option<&'a str>,
    pub to: &'a [String],
    pub subject: &'a str,
}

impl Runner<'_> {
    /// Everything a model needs to write as the user would.
    pub(super) async fn writing(&self, about: Writing<'_>) -> Result<Value, SiftError> {
        let state = self.state;
        self.config.check_account(about.account_id)?;
        let mut data = json!({
            "me": self.me(about.account_id).await?,
            "to": about.to,
            "subject": about.subject,
            "style": self.config.style,
            "today": mail::local_date(crate::db::now_ms()),
        });
        if let Some(thread) = about.thread_id {
            self.config.check_account(about.owner)?;
            let mail = mail::conversation(state, about.owner, thread).await?;
            if mail.is_empty() {
                return Err(SiftError::NotFound("conversation".into()));
            }
            let (mut messages, omitted) = mail::fit(mail, self.budget());
            self.read_files(&mut messages, files::From::Stored).await?;
            files::share(&mut messages, self.budget());
            data["conversation"] = messages.iter().map(mail::Mail::as_data).collect();
            data["omitted_messages"] = json!(omitted);
        }
        if let Some(person) = about.to.first() {
            let earlier =
                mail::sent_to(&state.db, about.account_id, person, about.thread_id).await?;
            data["earlier_mail"] = earlier.iter().map(|m| clip(&m.text, 1_500)).collect();
            if let Some(note) = self.note_about(person).await? {
                data["note_about_recipient"] = note;
            }
        }
        Ok(data)
    }

    /// Two or three ways to answer the newest message, or none when nobody
    /// waits for an answer. This one runs without being asked each time, so
    /// it checks for itself that the user turned it on.
    pub(super) async fn replies(
        &self,
        account_id: &str,
        thread_id: &str,
    ) -> Result<Output, SiftError> {
        self.config.check_account(account_id)?;
        if !self.config.prepares() {
            return Err(failed("Ready replies are turned off.", false));
        }
        // The user agreed to this for mail from people.
        if !mail::is_from_people(&self.state.db, account_id, thread_id).await? {
            return Ok(Output::default());
        }
        let conversation = mail::read_thread(&self.state.db, account_id, thread_id).await?;
        let Some(newest) = conversation.last().filter(|m| !m.mine) else {
            return Ok(Output::default());
        };
        if crate::prepared::take(&self.state.db, self.config.prepare_limit, 1).await? == 0 {
            return Ok(Output::default());
        }
        let to = [newest.address().to_string()];
        let data = self
            .writing(Writing {
                account_id,
                owner: account_id,
                thread_id: Some(thread_id),
                to: &to,
                subject: &newest.subject,
            })
            .await?;
        let private = people::Private::of(&data);
        #[derive(Deserialize)]
        struct Replies {
            replies: Vec<ReplyIdea>,
        }
        let answer = self
            .request(
                &Request {
                    instructions: prompt::replies(),
                    data,
                    schema: Some(prompt::replies_schema()),
                    quick: true,
                },
                false,
            )
            .await?;
        let mut replies = usable(parse_json::<Replies>(&answer)?.replies);
        replies.retain(|r| !private.is_in(&r.label) && !private.is_in(&r.text));
        Ok(Output {
            replies,
            ..Default::default()
        })
    }

    /// The next few words, while the user is writing. This one is asked for by
    /// a pause and not by a key, so it checks for itself that the user turned
    /// it on, reads little, and goes to the quickest model. Older mail stays
    /// out: a small model takes its facts along with its tone.
    pub(super) async fn next_words(
        &self,
        about: Writing<'_>,
        current_text: &str,
    ) -> Result<Output, SiftError> {
        self.config.check_account(about.account_id)?;
        if !self.config.complete || !self.config.agreed() {
            return Err(failed("Suggestions while you write are turned off.", false));
        }
        let (before, line) = current_text.rsplit_once('\n').unwrap_or(("", current_text));
        let mut data = json!({
            "me": self.me(about.account_id).await?,
            "to": about.to,
            "subject": about.subject,
            "style": self.config.style,
            "today": mail::local_date(crate::db::now_ms()),
            "before": tail(before, WRITTEN_CHARS),
            "line": line,
            "conversation": [],
        });
        let db = &self.state.db;
        if let Some(thread) = about.thread_id {
            self.config.check_account(about.owner)?;
            let mut mail = mail::read_thread(db, about.owner, thread).await?;
            let mail = mail.split_off(mail.len().saturating_sub(READ_BEFORE));
            data["conversation"] = mail
                .iter()
                .map(|m| json!({ "from": if m.mine { "me" } else { &m.from }, "text": clip(&m.text, READ_CHARS) }))
                .collect();
        }
        let request = Request {
            instructions: prompt::next_words(),
            data,
            schema: None,
            quick: true,
        };
        let quickest = self.config.quickest();
        let runner = Runner {
            config: &quickest,
            ..*self
        };
        Ok(Output {
            text: few_words(&runner.request(&request, false).await?, line),
            ..Default::default()
        })
    }

    /// What comes after the text the user has written so far.
    pub(super) async fn go_on(
        &self,
        about: Writing<'_>,
        current_text: &str,
    ) -> Result<Output, SiftError> {
        let mut data = self.writing(about).await?;
        data["current_text"] = json!(current_text);
        let private = people::Private::of(&data);
        let request = Request {
            instructions: prompt::go_on(),
            data,
            schema: None,
            quick: true,
        };
        let text = self.request(&request, true).await?;
        // A line break at the start is part of the answer.
        private.check(Output {
            text: text.trim_end().to_string(),
            ..Default::default()
        })
    }
}

/// Of a message being written, of the ones before it, and how many of those.
const WRITTEN_CHARS: usize = 1_500;
const READ_CHARS: usize = 1_200;
const READ_BEFORE: usize = 2;
const MOST_WORDS: usize = 24;

fn tail(text: &str, chars: usize) -> String {
    let skip = text.chars().count().saturating_sub(chars);
    text.chars().skip(skip).collect()
}

/// What may be offered in the middle of writing: what an answer adds to the
/// line, up to the end of a sentence. An answer that is about something else,
/// and a gap to fill in, are no such thing.
fn few_words(answer: &str, line: &str) -> String {
    let answer = answer.trim_start_matches(['"', '“', '\n', ' ']);
    let answer = answer.lines().next().unwrap_or_default();
    let Some(added) = after(answer, line.trim_end()) else {
        return String::new();
    };
    let added = added.trim_end_matches(['"', '”', ' ']);
    let sentence = added
        .char_indices()
        // Not at a number or an abbreviation: a space and a capital follow.
        .find(|(i, c)| {
            let mut rest = added[i + c.len_utf8()..].chars();
            matches!(c, '.' | '!' | '?')
                && rest.next() == Some(' ')
                && rest.next().is_some_and(char::is_uppercase)
        })
        .map_or(added, |(i, c)| &added[..i + c.len_utf8()]);
    // The whole of a short sentence when the line had ended with one.
    let words = sentence.split_whitespace().count();
    if words == 0 || words > MOST_WORDS || sentence.contains(['[', ']', '{', '}']) {
        return String::new();
    }
    sentence.to_string()
}

/// What stands after `line` in `text`, however its spaces and quotes are
/// written.
fn after<'a>(text: &'a str, line: &str) -> Option<&'a str> {
    let plain = |c: char| match c {
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        '\u{a0}' => ' ',
        c => c.to_lowercase().next().unwrap_or(c),
    };
    let mut rest = text.char_indices();
    for wanted in line.chars() {
        let (_, found) = rest.next()?;
        if plain(found) != plain(wanted) {
            return None;
        }
    }
    let at = rest.next().map_or(text.len(), |(i, _)| i);
    let added = &text[at..];
    // “I thin” is not finished by “I think”: only whole words are added.
    let cut = added.starts_with(char::is_alphanumeric) && line.ends_with(char::is_alphanumeric);
    (!cut).then_some(added)
}

pub(super) fn usable(ideas: Vec<ReplyIdea>) -> Vec<ReplyIdea> {
    let mut seen = HashSet::new();
    ideas
        .into_iter()
        .map(|idea| ReplyIdea {
            label: idea.label.trim().trim_end_matches('.').to_string(),
            text: idea.text.trim().to_string(),
        })
        .filter(|i| !i.label.is_empty() && !i.text.is_empty() && i.label.chars().count() <= 48)
        .filter(|i| seen.insert(i.label.to_lowercase()))
        .take(3)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rest_of_a_sentence_is_offered_while_writing() {
        let line = "Thanks. I don't think we";
        for (answer, offered) in [
            ("Thanks. I don’t think we should wait.", " should wait."),
            ("“Thanks. I don't think we should wait.”", " should wait."),
            (
                "Thanks. I don't think we need 2.5 m. Best, Ana",
                " need 2.5 m.",
            ),
            (
                "Thanks. I don't think we should wait.\n\nAna",
                " should wait.",
            ),
            ("Thanks. I don't think we", ""),
            ("Thanks. I don't think wells are dry.", ""),
            ("should wait.", ""),
            ("Thanks. I don't think we meet on [date].", ""),
            ("Sure! Here is the line:", ""),
            ("", ""),
        ] {
            assert_eq!(few_words(answer, line), offered, "{answer}");
        }
        let long = format!("{line} {}", "word ".repeat(30));
        assert_eq!(few_words(&long, line), "");
        assert_eq!(
            few_words("That works. See you then.", "That works."),
            " See you then."
        );
        assert_eq!(tail("grüße", 2), "ße");
    }

    #[test]
    fn choices_are_short_different_and_at_most_three() {
        let idea = |label: &str, text: &str| ReplyIdea {
            label: label.into(),
            text: text.into(),
        };
        let long = "x".repeat(49);
        let all = usable(vec![
            idea("Yes, Friday works.", " Hi "),
            idea("yes, friday works", "Hello"),
            idea("", "Hi"),
            idea("No text", " "),
            idea(&long, "Hi"),
            idea("Ask for the price", "a"),
            idea("Not yet", "b"),
            idea("A fourth", "c"),
        ]);
        let labels: Vec<_> = all.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Yes, Friday works", "Ask for the price", "Not yet"]
        );
        assert_eq!(all[0].text, "Hi");
    }
}
