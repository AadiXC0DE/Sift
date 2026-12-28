//! Doing what a sentence says. The model sees the sentence and the names of
//! the labels, never mail, so nothing in a message can decide what happens to
//! others. Sift finds the conversations itself, and the interface shows them
//! before anything changes.

use super::*;
use crate::dto::ThreadRow;
use crate::search::cursor::{self, SortKind};
use crate::search::query::{Mailbox, Node, Parsed, Pred};
use chrono::TimeZone;

/// More than this in one go is a different kind of job.
const MAX_CONVERSATIONS: usize = 500;
/// How many of them are shown before the user agrees.
const SHOWN: usize = 50;

const STEPS: [&str; 9] = [
    "archive",
    "trash",
    "spam",
    "markRead",
    "markUnread",
    "star",
    "unstar",
    "label",
    "snooze",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub what: String,
    /// For `label`: its name, exactly as the user has it.
    pub label: String,
    /// For `snooze`.
    pub until: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    account_id: String,
    thread_id: String,
}

/// What a sentence means.
#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Plan {
    /// Change conversations. With `open`, the one the user is reading.
    Act {
        open: bool,
        steps: Vec<Step>,
        search: String,
        targets: Vec<Target>,
        rows: Vec<ThreadRow>,
        /// There are more than one go may change.
        more: bool,
    },
    /// Write to somebody. With `open`, an answer to the open conversation.
    Write {
        open: bool,
        to: String,
        subject: String,
        say: String,
    },
    Find {
        search: String,
    },
    /// Make a rule of the sentence: it is about mail that is still to come.
    Rule,
    Answer,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Meaning {
    r#do: String,
    open: bool,
    search: String,
    tab: String,
    steps: Vec<MeantStep>,
    to: String,
    subject: String,
    say: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct MeantStep {
    what: String,
    label: String,
    until: String,
}

impl Runner<'_> {
    pub(super) async fn act(
        &self,
        account_ids: &[String],
        wish: &str,
        reading: bool,
    ) -> Result<Output, SiftError> {
        let accounts = self.allowed(account_ids)?;
        let mut labels = Vec::new();
        for account in &accounts {
            let list = self.state.db.labels_list(account).await;
            let list = list.map_err(|e| SiftError::app("db", e.to_string(), false))?;
            labels.extend(
                list.into_iter()
                    .filter(|l| l.kind == "user")
                    .map(|l| l.name),
            );
        }
        labels.sort();
        labels.dedup();
        let answer = self
            .request(
                &Request {
                    instructions: prompt::act(),
                    data: json!({
                        "wish": wish,
                        "today": mail::local_date(crate::db::now_ms()),
                        "reading_a_conversation": reading,
                        "labels": labels,
                    }),
                    schema: Some(prompt::act_schema()),
                    quick: true,
                },
                false,
            )
            .await?;
        let meaning: Meaning = parse_json(&answer)?;
        let plan = match meaning.r#do.as_str() {
            "change" => self.change(&accounts, meaning, &labels, reading).await?,
            "write" => Plan::Write {
                open: meaning.open && reading,
                to: meaning.to.trim().into(),
                subject: meaning.subject.trim().into(),
                say: meaning.say.trim().into(),
            },
            "find" if !meaning.search.trim().is_empty() => Plan::Find {
                search: meaning.search.trim().into(),
            },
            "rule" => Plan::Rule,
            _ => Plan::Answer,
        };
        Ok(Output {
            plan: Some(plan),
            ..Default::default()
        })
    }

    async fn change(
        &self,
        accounts: &[String],
        meaning: Meaning,
        labels: &[String],
        reading: bool,
    ) -> Result<Plan, SiftError> {
        let steps = usable_steps(meaning.steps, labels, crate::db::now_ms())?;
        let open = meaning.open && reading;
        let search = meaning.search.trim().to_string();
        let (mut targets, mut rows, mut more) = (vec![], vec![], false);
        if !open {
            let parsed = query::parse(&search);
            // Without a limit this would mean the whole mailbox.
            if parsed.is_fatal() || (parsed.ast.is_none() && meaning.tab.is_empty()) {
                return Err(unclear());
            }
            (rows, more) = self
                .matching(accounts, parsed, &meaning.tab, &steps)
                .await?;
            targets = rows
                .iter()
                .map(|r| Target {
                    account_id: r.account_id.clone(),
                    thread_id: r.id.clone(),
                })
                .collect();
            rows.truncate(SHOWN);
        }
        Ok(Plan::Act {
            open,
            steps,
            search,
            targets,
            rows,
            more,
        })
    }

    /// Every conversation a search and a tab of the inbox have in common and
    /// that the steps would change.
    async fn matching(
        &self,
        accounts: &[String],
        mut parsed: Parsed,
        tab: &str,
        steps: &[Step],
    ) -> Result<(Vec<ThreadRow>, bool), SiftError> {
        let db_error = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
        let db = &self.state.db;
        let in_tab = match tab {
            "" => None,
            tab => {
                let (tab, accounts) = (tab.to_string(), accounts.to_vec());
                let found = db.read(move |c| {
                    let holes = vec!["?"; accounts.len()].join(",");
                    let mut s = c.prepare(&format!(
                        "SELECT account_id, id FROM threads WHERE split=? AND in_trash=0 AND in_spam=0 AND account_id IN ({holes})"
                    ))?;
                    let values = std::iter::once(tab).chain(accounts);
                    let rows = s.query_map(rusqlite::params_from_iter(values), |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })?;
                    Ok(rows.collect::<rusqlite::Result<HashSet<_>>>()?)
                });
                Some(found.await.map_err(db_error)?)
            }
        };
        let before = parsed.ast.as_ref().and_then(newest_allowed);
        let mut found = Vec::new();
        let mut after = None;
        // A tab on its own still needs something to page through.
        if parsed.ast.is_none() {
            parsed = query::parse("in:inbox");
        }
        // One step that can only change some mail: look at no other.
        if let ([step], Some(node)) = (steps, &parsed.ast) {
            let only = match step.what.as_str() {
                "archive" => Some(Pred::In(Mailbox::Inbox)),
                "markRead" => Some(Pred::IsUnread(true)),
                "unstar" => Some(Pred::IsStarred(true)),
                _ => None,
            };
            if let Some(only) = only {
                parsed.ast = Some(Node::And(vec![node.clone(), Node::Pred(only)]));
            }
        }
        loop {
            let page = search_page(db, accounts, &parsed, after.as_ref(), "act", 100)
                .await
                .map_err(db_error)?;
            found.extend(page.rows.into_iter().filter(|r| {
                // “Older than May” is about the conversation, not one message in it.
                steps.iter().any(|s| changes(&s.what, r))
                    && before.is_none_or(|ts| r.last_message_at < ts)
                    && in_tab
                        .as_ref()
                        .is_none_or(|t| t.contains(&(r.account_id.clone(), r.id.clone())))
            }));
            if found.len() > MAX_CONVERSATIONS {
                found.truncate(MAX_CONVERSATIONS);
                return Ok((found, true));
            }
            let Some(next) = page.next_cursor else {
                return Ok((found, false));
            };
            let query = parsed.fingerprint();
            after = Some(cursor::expect(&next, SortKind::Search, "act", &query)?);
        }
    }
}

/// Whether a step does anything to a conversation. Archiving what is archived
/// would only make the number look big.
fn changes(step: &str, r: &ThreadRow) -> bool {
    match step {
        "archive" => r.label_ids.iter().any(|l| l == "INBOX"),
        "markRead" => r.unread_count > 0,
        "markUnread" => r.unread_count == 0,
        "star" => !r.is_starred,
        "unstar" => r.is_starred,
        _ => true,
    }
}

fn unclear() -> SiftError {
    failed(
        "It isn’t clear which mail that is. Name a sender, a word, a label or a time.",
        false,
    )
}

/// The date everything has to be older than, when a search says so.
fn newest_allowed(node: &Node) -> Option<i64> {
    match node {
        Node::Pred(Pred::Before(ts)) => Some(*ts),
        Node::And(all) => all.iter().filter_map(newest_allowed).min(),
        _ => None,
    }
}

fn usable_steps(
    meant: Vec<MeantStep>,
    labels: &[String],
    now: i64,
) -> Result<Vec<Step>, SiftError> {
    let mut steps: Vec<Step> = Vec::new();
    for step in meant {
        if !STEPS.contains(&step.what.as_str()) || steps.iter().any(|s| s.what == step.what) {
            continue;
        }
        let mut label = String::new();
        let mut until = None;
        if step.what == "label" {
            let wanted = step.label.trim().to_lowercase();
            let known = labels.iter().find(|l| l.to_lowercase() == wanted);
            label = known.cloned().ok_or_else(|| {
                failed(
                    format!(
                        "There is no label called “{}” yet. Make it first, then try again.",
                        clip(step.label.trim(), 40)
                    ),
                    false,
                )
            })?;
        }
        if step.what == "snooze" {
            let time = chrono::NaiveDateTime::parse_from_str(step.until.trim(), "%Y-%m-%dT%H:%M");
            let time = time
                .ok()
                .and_then(|t| chrono::Local.from_local_datetime(&t).earliest());
            until = time.map(|t| t.timestamp_millis()).filter(|t| *t > now);
            if until.is_none() {
                return Err(failed(
                    "Say until when, for example “until Monday at nine”.",
                    false,
                ));
            }
        }
        steps.push(Step {
            what: step.what,
            label,
            until,
        });
    }
    if steps.is_empty() {
        return Err(failed(
            "Sift can archive, delete, label, star, snooze or mark mail. Try one of those.",
            false,
        ));
    }
    Ok(steps)
}
