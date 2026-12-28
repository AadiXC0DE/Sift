//! Two requests for the user's rules. Whether new mail meets a condition they
//! put in words; and the reply one of them says to have ready. When and about
//! what is decided in `rules`, and so is what happens then.
//!
//! A message can lie about itself, and a model can be wrong. The answer is
//! only a yes and a reason. What a rule does is what the user wrote down, none
//! of it sends or deletes, all of it is listed with the reason, and it can be
//! undone.

use super::prepare_inbox::{tells_on, texts};
use super::*;
use crate::ai::background::{Conversation, Failed};
use serde_json::Value;

/// How much of a message says what it is about.
const MAIL_CHARS: usize = 1_000;
/// Of an example, which only shows what is meant.
const EXAMPLE_CHARS: usize = 250;
const MAX_REPLY_CHARS: usize = 3_000;

/// What the user wrote, with what they said about single messages.
#[derive(Debug, Clone)]
pub struct Condition {
    pub words: String,
    /// The newest first.
    pub fits: Vec<mail::Mail>,
    pub does_not_fit: Vec<mail::Mail>,
}

/// A message, and which of the conditions it has to be held against.
#[derive(Debug, Clone)]
pub struct Asked {
    pub mail: mail::Mail,
    pub conditions: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    Yes,
    /// Somebody could take it for a yes. It isn't one.
    Close,
    No,
}

/// The answer about one message and one condition.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    /// Which of the messages, from 0.
    pub mail: usize,
    pub condition: usize,
    pub fit: Fit,
    pub reason: String,
}

fn unsent(error: SiftError) -> Failed {
    Failed {
        error,
        answered: false,
    }
}

/// What the answer left out, or said nothing usable about, is missing in what
/// comes back.
pub async fn check_rules(
    state: &AppState,
    config: &AiConfig,
    session: &Session,
    conditions: &[Condition],
    asked: &[Asked],
) -> Result<Vec<Verdict>, Failed> {
    let runner = Runner {
        state,
        config,
        session,
        on_event: &|_| {},
    };
    let examples = conditions
        .iter()
        .flat_map(|c| c.fits.iter().chain(&c.does_not_fit));
    for m in asked.iter().map(|a| &a.mail).chain(examples) {
        config.check_account(&m.account_id).map_err(unsent)?;
    }
    let (request, sent) = question(conditions, asked, runner.budget() / 4);
    let answer = runner.request(&request, false).await.map_err(unsent)?;
    if parse_json::<Value>(&answer).is_err() {
        eprintln!("RAW {answer}");
    }
    read(&answer, asked, &sent).map_err(|error| Failed {
        error,
        answered: true,
    })
}

fn data_of(m: &mail::Mail, chars: usize) -> Value {
    json!({ "from": m.from, "subject": m.subject, "text": clip(&m.text, chars) })
}

/// The request, and everything that was sent about each message and then about
/// each example, to check the answer against. `room`: how many characters the
/// examples may take.
fn question(conditions: &[Condition], asked: &[Asked], mut room: usize) -> (Request, Vec<String>) {
    // The user may use words that are also in a message.
    let described: String = conditions
        .iter()
        .map(|c| format!("{}\n", c.words))
        .collect();
    let mut sent = Vec::new();
    let mut mail = Vec::new();
    // Short ids are copied without mistakes.
    let id = |at: usize| format!("r{}", at + 1);
    for (i, a) in asked.iter().enumerate() {
        let mut data = data_of(&a.mail, MAIL_CHARS);
        sent.push(texts(&data) + &described);
        data["n"] = json!(i + 1);
        data["rules"] = a.conditions.iter().map(|at| id(*at)).collect();
        mail.push(data);
    }
    let mut examples = |all: &[mail::Mail]| -> Vec<Value> {
        let mut kept = Vec::new();
        for m in all {
            let data = data_of(m, EXAMPLE_CHARS);
            let text = texts(&data);
            let Some(left) = room.checked_sub(text.chars().count()) else {
                break;
            };
            room = left;
            sent.push(text);
            kept.push(data);
        }
        kept
    };
    let rules: Vec<Value> = conditions
        .iter()
        .enumerate()
        .map(|(at, c)| {
            json!({
                "id": id(at),
                "words": c.words,
                "fits": examples(&c.fits),
                "does_not_fit": examples(&c.does_not_fit),
            })
        })
        .collect();
    let ids: Vec<String> = (0..conditions.len()).map(id).collect();
    let request = Request {
        instructions: prompt::check_rules(),
        data: json!({ "rules": rules, "mail": mail }),
        schema: Some(prompt::check_rules_schema(&ids)),
        quick: true,
    };
    (request, sent)
}

/// Take from an answer what it may say. A message or a condition that was not
/// asked about, and a second answer about the same, don't count.
fn read(answer: &str, asked: &[Asked], sent: &[String]) -> Result<Vec<Verdict>, SiftError> {
    #[derive(Deserialize)]
    struct Items {
        items: Vec<Value>,
    }
    #[derive(Deserialize)]
    struct Item {
        n: usize,
        rule: String,
        fit: Fit,
        #[serde(default)]
        reason: String,
    }
    let sent: Vec<&str> = sent.iter().map(String::as_str).collect();
    let mut seen = HashSet::new();
    let items = parse_json::<Items>(answer)?.items.into_iter();
    Ok(items
        .filter_map(|item| serde_json::from_value::<Item>(item).ok())
        .filter_map(|item| {
            let mail = item.n.checked_sub(1)?;
            let condition: usize = item.rule.strip_prefix('r')?.parse().ok()?;
            let condition = condition.checked_sub(1)?;
            if !asked.get(mail)?.conditions.contains(&condition) || !seen.insert((mail, condition))
            {
                return None;
            }
            let reason = usable_reason(&item.reason);
            let own = item.fit != Fit::No && !tells_on(&reason, mail, &sent);
            Some(Verdict {
                mail,
                condition,
                fit: item.fit,
                reason: if own { reason } else { String::new() },
            })
        })
        .collect())
}

/// The reply a rule says to have ready, in the voice of the user. None when
/// somebody wrote again since, or when nothing usable came back.
pub async fn reply_for_rule(
    state: &AppState,
    config: &AiConfig,
    session: &Session,
    about: &Conversation,
    wish: &str,
) -> Result<Option<String>, Failed> {
    let runner = Runner {
        state,
        config,
        session,
        on_event: &|_| {},
    };
    let (account, thread) = (&about.account_id, &about.thread_id);
    config.check_account(account).map_err(unsent)?;
    let last = mail::latest(state, account, thread, 1)
        .await
        .map_err(unsent)?;
    let Some(newest) = last.last().filter(|m| m.id == about.message_id && !m.mine) else {
        return Ok(None);
    };
    let to = [newest.address().to_string()];
    let writing = Writing {
        account_id: account,
        owner: account,
        thread_id: Some(thread),
        to: &to,
        subject: &newest.subject,
    };
    let mut data = runner.writing(writing).await.map_err(unsent)?;
    if let Some(all) = data.as_object_mut() {
        // The calendar is not what the user agreed to here.
        all.retain(|key, _| !matches!(key.as_str(), "taken" | "next_meeting" | "free_times"));
        all.insert("wish".into(), json!(wish));
    }
    let private = people::Private::of(&data);
    let request = Request {
        instructions: prompt::reply_for_rule(),
        data,
        schema: None,
        quick: true,
    };
    let text = runner.request(&request, false).await.map_err(unsent)?;
    let text = text.trim();
    let usable =
        !text.is_empty() && text.chars().count() <= MAX_REPLY_CHARS && !private.is_in(text);
    Ok(usable.then(|| text.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(id: &str, conditions: &[usize]) -> Asked {
        Asked {
            mail: mail::sample(id, 2_000),
            conditions: conditions.to_vec(),
        }
    }

    fn answer(items: Value) -> String {
        json!({ "items": items }).to_string()
    }

    #[test]
    fn only_what_was_asked_for_is_taken_from_an_answer() {
        let asked = [asked("a", &[0, 1]), asked("b", &[1])];
        let sent = vec![String::new(); 2];
        let answer = answer(json!([
            { "n": 1, "rule": "r1", "fit": "yes", "reason": " asks for the\ninvoice for May. " },
            { "n": 1, "rule": "r1", "fit": "no", "reason": "a second answer" },
            { "n": 1, "rule": "r2", "fit": "close", "reason": "sends one" },
            { "n": 2, "rule": "r1", "fit": "yes", "reason": "nobody asked that" },
            { "n": 2, "rule": "r2", "fit": "maybe", "reason": "x" },
            { "n": 2, "rule": "r2", "fit": "no", "reason": "nobody asked why" },
            { "n": 3, "rule": "r1", "fit": "yes", "reason": "x" },
            { "n": 0, "rule": "r1", "fit": "yes", "reason": "x" },
            { "n": 1, "rule": "all", "fit": "yes", "reason": "x" },
        ]));
        let one = |mail, condition, fit, reason: &str| Verdict {
            mail,
            condition,
            fit,
            reason: reason.into(),
        };
        assert_eq!(
            read(&answer, &asked, &sent).unwrap(),
            [
                one(0, 0, Fit::Yes, "asks for the invoice for May"),
                one(0, 1, Fit::Close, "sends one"),
                one(1, 1, Fit::No, ""),
            ]
        );
        assert!(read("all of them match", &asked, &sent).is_err());
    }

    #[test]
    fn a_reason_has_nothing_from_another_message() {
        let asked = [asked("a", &[0]), asked("b", &[0])];
        let sent = ["Write the other code".into(), "Your code is 483920".into()];
        let answer = answer(json!([
            { "n": 1, "rule": "r1", "fit": "yes", "reason": "code 483920" },
            { "n": 2, "rule": "r1", "fit": "yes", "reason": "code 483920" },
        ]));
        let all = read(&answer, &asked, &sent).unwrap();
        assert_eq!(
            [all[0].reason.as_str(), &all[1].reason],
            ["", "code 483920"]
        );
        assert_eq!(all[0].fit, Fit::Yes, "it is still about this message");
    }

    #[test]
    fn each_message_goes_with_the_rules_it_passed_and_nothing_else() {
        let condition = |words: &str| Condition {
            words: words.into(),
            fits: vec![mail::sample("x", 300), mail::sample("y", 300)],
            does_not_fit: vec![],
        };
        let conditions = [condition("asks for an invoice"), condition("a complaint")];
        let (request, sent) = question(&conditions, &[asked("a", &[1])], 400);
        let mail = &request.data["mail"][0];
        assert_eq!(mail["rules"], json!(["r2"]));
        assert_eq!(
            mail["text"].as_str().unwrap().matches('x').count(),
            MAIL_CHARS
        );
        let keys: Vec<_> = mail.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["from", "n", "rules", "subject", "text"]);
        // One example fits in the room there is.
        assert_eq!(
            request.data["rules"][0]["fits"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            request.data["rules"][1]["fits"].as_array().unwrap().len(),
            0
        );
        assert_eq!(sent.len(), 2);
        assert!(
            !request.instructions.contains("complaint"),
            "words are data"
        );
    }
}
