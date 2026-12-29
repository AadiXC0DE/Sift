//! One request about a few of the user's own messages that nobody answered:
//! whether an answer is still expected, and what to write. When and about what
//! is decided in `follow_ups`.

use super::prepare_inbox::{tells_on, texts};
use super::*;
use crate::ai::background::{Conversation, Failed};
use serde_json::Value;

const MESSAGES: usize = 4;
const MAX_EACH: usize = 8_000;
const EARLIER: usize = 2;
const EARLIER_CHARS: usize = 600;
const MAX_CHARS: usize = 1_500;
const DAY: i64 = 86_400_000;

/// What to write, and from which day on that makes sense.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FollowUp {
    /// Empty when nobody owes an answer.
    pub text: String,
    /// `YYYY-MM-DD`
    pub not_before: Option<String>,
}

/// What to write, for each conversation the answer was about.
pub async fn follow_up(
    state: &AppState,
    config: &AiConfig,
    session: &Session,
    batch: &[Conversation],
) -> Result<Vec<(Conversation, FollowUp)>, Failed> {
    let runner = Runner {
        state,
        config,
        session,
        on_event: &|_| {},
    };
    let unsent = |error| Failed {
        error,
        answered: false,
    };
    let (request, asked) = runner.unanswered(batch).await.map_err(unsent)?;
    if asked.is_empty() {
        return Ok(vec![]);
    }
    let answer = runner.request(&request, false).await.map_err(unsent)?;
    read(&answer, &asked).map_err(|error| Failed {
        error,
        answered: true,
    })
}

struct Asked {
    about: Conversation,
    sent: String,
}

impl Runner<'_> {
    async fn unanswered(&self, batch: &[Conversation]) -> Result<(Request, Vec<Asked>), SiftError> {
        let db = &self.state.db;
        let now = crate::db::now_ms();
        let each = (self.budget() / batch.len().max(1)).min(MAX_EACH);
        let mut asked: Vec<Asked> = Vec::new();
        let mut conversations = Vec::new();
        for about in batch {
            self.config.check_account(&about.account_id)?;
            let (account, thread) = (&about.account_id, &about.thread_id);
            let mail = mail::latest(self.state, account, thread, MESSAGES).await?;
            // Somebody may have answered since it was looked up.
            let Some(last) = mail
                .last()
                .filter(|m| m.id == about.message_id && m.mine)
                .cloned()
            else {
                continue;
            };
            let to = last.to.split(',').next().unwrap_or_default();
            let to = to
                .rsplit_once('<')
                .map_or(to, |(_, email)| email.trim_end_matches('>'));
            let mut earlier = mail::sent_to(db, account, to, Some(thread)).await?;
            earlier.truncate(EARLIER);
            let (messages, _) = mail::fit(mail, each);
            let mut data = json!({
                "me": self.me(account).await?,
                "subject": last.subject,
                "messages": messages.iter().map(mail::Mail::as_data).collect::<Vec<_>>(),
                "earlier_mail": earlier.iter().map(|m| clip(&m.text, EARLIER_CHARS)).collect::<Vec<_>>(),
            });
            asked.push(Asked {
                about: about.clone(),
                sent: texts(&data),
            });
            data["n"] = json!(asked.len());
            data["days"] = json!((now - last.at) / DAY);
            conversations.push(data);
        }
        let request = Request {
            instructions: prompt::follow_up(),
            data: json!({
                "today": mail::local_date(now),
                "style": self.voice().await?,
                "conversations": conversations,
            }),
            schema: Some(prompt::follow_up_schema()),
            quick: true,
        };
        Ok((request, asked))
    }
}

/// An item with a number that was not sent and a second one for the same
/// conversation don't count. A text that is too long, has a gap in it or has
/// something from another conversation is as good as none.
fn read(answer: &str, asked: &[Asked]) -> Result<Vec<(Conversation, FollowUp)>, SiftError> {
    #[derive(Deserialize)]
    struct Items {
        items: Vec<Value>,
    }
    #[derive(Deserialize)]
    struct Item {
        n: usize,
        expects: bool,
        #[serde(default)]
        text: String,
        #[serde(default)]
        not_before: String,
    }
    let sent: Vec<&str> = asked.iter().map(|a| a.sent.as_str()).collect();
    let mut seen = HashSet::new();
    let items = parse_json::<Items>(answer)?.items.into_iter();
    Ok(items
        .filter_map(|item| serde_json::from_value::<Item>(item).ok())
        .filter_map(|item| {
            let own = item.n.checked_sub(1).filter(|i| *i < asked.len())?;
            if !seen.insert(own) {
                return None;
            }
            let text = item.text.trim();
            let fits = item.expects
                && text.chars().count() <= MAX_CHARS
                && !text.contains(['[', ']'])
                && !tells_on(text, own, &sent);
            let found = FollowUp {
                text: text.to_string(),
                not_before: super::promises::day(&item.not_before),
            };
            Some((
                asked[own].about.clone(),
                if fits { found } else { FollowUp::default() },
            ))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(thread: &str, sent: &str) -> Asked {
        Asked {
            about: Conversation {
                account_id: "a".into(),
                thread_id: thread.into(),
                message_id: "m".into(),
                settled: false,
            },
            sent: sent.into(),
        }
    }

    #[test]
    fn only_what_can_be_sent_as_it_is_counts() {
        let asked = [
            asked("quote", "Could you send the quote?"),
            asked("thanks", "Thanks, all clear"),
            asked("bank", "Our account is 4711-0815 at the bank"),
            asked("gap", "When can you come?"),
        ];
        let answer = json!({ "items": [
            { "n": 1, "expects": true, "text": " Hi Ben, is the quote ready? Ana " },
            { "n": 1, "expects": true, "text": "A second one" },
            { "n": 2, "expects": false, "text": "Nobody waits for this" },
            { "n": 3, "expects": true, "text": "Is it settled?" },
            { "n": 4, "expects": true, "text": "Is [date] fine?" },
            { "n": 9, "expects": true, "text": "Nobody asked" },
        ] });
        let read = read(&answer.to_string(), &asked).unwrap();
        let texts: Vec<_> = read
            .iter()
            .map(|(c, found)| (c.thread_id.as_str(), found.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                ("quote", "Hi Ben, is the quote ready? Ana"),
                ("thanks", ""),
                ("bank", "Is it settled?"),
                ("gap", ""),
            ]
        );
    }

    #[test]
    fn nothing_from_another_conversation_goes_out() {
        let asked = [
            asked("quote", "Could you send the quote?"),
            asked("bank", "Our account is 4711-0815 at the bank"),
        ];
        let answer = json!({ "items": [
            { "n": 1, "expects": true, "text": "Please pay to 4711-0815." },
        ] });
        let read = read(&answer.to_string(), &asked).unwrap();
        assert_eq!(read[0].1.text, "");
    }
}
