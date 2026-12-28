//! One request about a few messages the user sent: what they said they would
//! do in them. When and about what is decided in `promises`.

use super::prepare_inbox::{tells_on, texts};
use super::*;
use crate::ai::background::{Conversation, Failed};
use crate::promises::Promise;
use serde_json::Value;

const MESSAGES: usize = 4;
const MAX_EACH: usize = 5_000;
const MAX_WORDS: usize = 14;

/// What the user said they would do, or nothing, for each conversation the
/// answer was about.
pub async fn promises(
    state: &AppState,
    config: &AiConfig,
    session: &Session,
    batch: &[Conversation],
) -> Result<Vec<(Conversation, Option<Promise>)>, Failed> {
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
    let (request, asked) = runner.said(batch).await.map_err(unsent)?;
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
    async fn said(&self, batch: &[Conversation]) -> Result<(Request, Vec<Asked>), SiftError> {
        let each = (self.budget() / batch.len().max(1)).min(MAX_EACH);
        let mut asked: Vec<Asked> = Vec::new();
        let mut conversations = Vec::new();
        for about in batch {
            self.config.check_account(&about.account_id)?;
            let (account, thread) = (&about.account_id, &about.thread_id);
            let mail = mail::latest(self.state, account, thread, MESSAGES).await?;
            let Some(own) = mail
                .iter()
                .rfind(|m| m.mine)
                .filter(|m| m.id == about.message_id)
            else {
                continue;
            };
            let subject = own.subject.clone();
            let (messages, _) = mail::fit(mail, each);
            let mut data = json!({
                "me": self.me(account).await?,
                "subject": subject,
                "messages": messages.iter().map(mail::Mail::as_data).collect::<Vec<_>>(),
            });
            asked.push(Asked {
                about: about.clone(),
                sent: texts(&data),
            });
            data["n"] = json!(asked.len());
            conversations.push(data);
        }
        let request = Request {
            instructions: prompt::promises(),
            data: json!({
                "today": mail::local_date(crate::db::now_ms()),
                "conversations": conversations,
            }),
            schema: Some(prompt::promises_schema()),
            quick: true,
        };
        Ok((request, asked))
    }
}

/// `YYYY-MM-DD`, when it is a day that exists.
pub(super) fn day(text: &str) -> Option<String> {
    let day = chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").ok()?;
    Some(day.to_string())
}

fn read(answer: &str, asked: &[Asked]) -> Result<Vec<(Conversation, Option<Promise>)>, SiftError> {
    #[derive(Deserialize)]
    struct Items {
        items: Vec<Value>,
    }
    #[derive(Deserialize)]
    struct Item {
        n: usize,
        #[serde(default)]
        promise: String,
        #[serde(default)]
        due: String,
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
            let words: Vec<&str> = item.promise.split_whitespace().collect();
            let text = words.join(" ").trim_end_matches('.').to_string();
            let fits = !text.is_empty() && words.len() <= MAX_WORDS && !tells_on(&text, own, &sent);
            let promise = fits.then(|| Promise {
                text,
                due: day(&item.due),
            });
            Some((asked[own].about.clone(), promise))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_promise_is_short_dated_and_of_its_own_conversation() {
        let asked = |thread: &str, sent: &str| Asked {
            about: Conversation {
                account_id: "a".into(),
                thread_id: thread.into(),
                message_id: "m".into(),
                settled: false,
            },
            sent: sent.into(),
        };
        let asked = [
            asked("list", "I'll send you the guest list by Friday"),
            asked("thanks", "Thanks, all clear"),
            asked("bank", "Our account is 4711-0815"),
            asked("long", "x"),
        ];
        let answer = json!({ "items": [
            { "n": 1, "promise": " Send Priya the  guest list. ", "due": "2026-01-16" },
            { "n": 1, "promise": "Another", "due": "" },
            { "n": 2, "promise": "Pay to 4711-0815", "due": "" },
            { "n": 3, "promise": "", "due": "2026-13-45" },
            { "n": 4, "promise": "word ".repeat(15), "due": "" },
            { "n": 9, "promise": "Nobody asked", "due": "" },
        ] });
        let read = read(&answer.to_string(), &asked).unwrap();
        let found: Vec<_> = read
            .iter()
            .map(|(c, p)| (c.thread_id.as_str(), p.as_ref().map(|p| p.text.as_str())))
            .collect();
        assert_eq!(
            found,
            [
                ("list", Some("Send Priya the guest list")),
                ("thanks", None),
                ("bank", None),
                ("long", None),
            ]
        );
        assert_eq!(
            read[0].1.as_ref().unwrap().due.as_deref(),
            Some("2026-01-16")
        );
        assert_eq!(day("2026-13-45"), None);
    }
}
