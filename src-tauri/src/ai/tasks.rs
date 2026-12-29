//! What Sift asks a model to do. Each one starts with something
//! the user did, and returns text for the user to read or edit.

use super::config::{AiConfig, Provider};
use super::providers::{self, chatgpt::Session};
use super::{failed, files, mail, parse_json, prompt, text::clip, Request};
use crate::app_state::AppState;
use crate::dto::ThreadRow;
use crate::errors::SiftError;
use crate::search::{
    local::{rows_of, search_page},
    query,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

mod calendar;
pub use calendar::EventRef;
mod act;
mod people;
pub use act::Plan;
mod replies;
pub use replies::ReplyIdea;
use replies::Writing;
mod prepare_inbox;
pub use prepare_inbox::prepare_inbox;
mod rules;
pub use rules::{check_rules, reply_for_rule, Asked, Condition, Fit, Verdict};
mod sort_mail;
pub use sort_mail::{sort_mail, usable_reason, Described, Sorted};
mod follow_up;
pub use follow_up::{follow_up, FollowUp};
mod look_up;
pub use look_up::Fact;
mod promises;
pub use promises::promises;
mod ledger;
pub use ledger::Ledger;
mod learn;
pub use learn::learn;

/// Most messages a question may read, and most conversations in a catch-up.
const MAX_SOURCES: usize = 12;
const MAX_CATCH_UP: usize = 25;
const MAX_UNANSWERED: usize = 8;
const STYLE_SAMPLES: usize = 25;
/// Characters a question takes from one file, and the least that is any use.
const MAX_FILE_PART: usize = 6_000;
const MIN_FILE_PART: usize = 400;

#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Task {
    Summary {
        account_id: String,
        thread_id: String,
    },
    Draft {
        /// The account it will be sent from.
        account_id: String,
        /// The account the conversation is in, which can be another one.
        #[serde(default)]
        thread_account_id: Option<String>,
        /// The conversation being answered, if any.
        thread_id: Option<String>,
        to: Vec<String>,
        subject: String,
        wish: String,
        current_text: String,
    },
    /// Ways to answer a conversation, ready before the user asks.
    Replies {
        account_id: String,
        thread_id: String,
    },
    /// Go on from what the user has written so far.
    Continue {
        account_id: String,
        #[serde(default)]
        thread_account_id: Option<String>,
        thread_id: Option<String>,
        to: Vec<String>,
        subject: String,
        current_text: String,
        /// Asked for by a pause in the writing: a few words, and at once.
        #[serde(default)]
        brief: bool,
    },
    Rewrite {
        account_id: String,
        text: String,
        change: String,
    },
    Ask {
        account_ids: Vec<String>,
        question: String,
        #[serde(default)]
        earlier: Vec<Exchange>,
    },
    CatchUp {
        account_ids: Vec<String>,
    },
    /// Find out what a sentence asks for. Reads no mail and changes nothing.
    Act {
        account_ids: Vec<String>,
        wish: String,
        /// Whether a conversation is open that “this” can mean.
        reading: bool,
    },
    /// Describe how the user writes, for them to edit.
    Style {
        account_ids: Vec<String>,
    },
    Translate {
        account_id: String,
        message_id: String,
        language: String,
    },
    /// Turn a sentence into a mail rule. Reads no mail.
    Rule {
        wish: String,
        labels: Vec<String>,
    },
    /// Get ready for a meeting: what is open with the people in it.
    Prepare {
        account_ids: Vec<String>,
        event: EventRef,
    },
    /// What is open between the user and a person.
    OpenWith {
        account_ids: Vec<String>,
        email: String,
    },
    /// Lines for the user's note about a person, for them to take or leave.
    NoteIdeas {
        account_ids: Vec<String>,
        email: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exchange {
    pub question: String,
    pub answer: String,
}

/// Progress while a task runs.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    Text {
        delta: String,
    },
    Searching {
        searches: Vec<String>,
    },
    Sources {
        sources: Vec<Source>,
    },
    /// How far a question that reads many messages has got.
    Reading {
        done: usize,
        total: usize,
    },
}

/// A message, or a file in one, that an answer may point to as `[n]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub n: usize,
    pub account_id: String,
    pub thread_id: String,
    pub message_id: String,
    pub from: String,
    pub subject: String,
    pub at: i64,
    /// The attachment it is, when it is not the message itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatchUpItem {
    pub account_id: String,
    pub thread_id: String,
    pub from: String,
    pub subject: String,
    pub at: i64,
    pub line: String,
    pub needs: Needs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Needs {
    Reply,
    Action,
    FollowUp,
    Nothing,
    /// Only for an unanswered message that needed no answer. Never shown.
    Skip,
}

/// A mail rule the user still has to look at and save.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleIdea {
    pub name: String,
    pub r#match: String,
    pub conditions: Vec<ConditionIdea>,
    pub actions: Vec<ActionIdea>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConditionIdea {
    pub field: String,
    pub op: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionIdea {
    pub kind: String,
    /// The name of a label. One that isn't there yet was in the sentence.
    pub label: String,
    /// See `RuleAction::value`.
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    pub text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    /// For a text to send: what in it is from other mail.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<Fact>,
    /// For a question about many messages: the list it became.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ledger: Option<Ledger>,
    /// For an answer: the conversations it came from, as the list shows them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<ThreadRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<CatchUpItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<RuleIdea>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<ReplyIdea>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
}

impl Output {
    fn text(text: String) -> Self {
        Self {
            text: text.trim().to_string(),
            ..Default::default()
        }
    }
}

pub type OnEvent<'a> = &'a (dyn Fn(Event) + Send + Sync);

struct Runner<'a> {
    state: &'a AppState,
    config: &'a AiConfig,
    session: &'a Session,
    on_event: OnEvent<'a>,
}

pub async fn run(
    state: &AppState,
    config: &AiConfig,
    session: &Session,
    task: Task,
    on_event: OnEvent<'_>,
) -> Result<Output, SiftError> {
    let runner = Runner {
        state,
        config,
        session,
        on_event,
    };
    match task {
        Task::Summary {
            account_id,
            thread_id,
        } => runner.summary(&account_id, &thread_id).await,
        Task::Draft {
            account_id,
            thread_account_id,
            thread_id,
            to,
            subject,
            wish,
            current_text,
        } => {
            let mut data = runner
                .writing(Writing {
                    account_id: &account_id,
                    owner: thread_account_id.as_deref().unwrap_or(&account_id),
                    thread_id: thread_id.as_deref(),
                    to: &to,
                    subject: &subject,
                    by_itself: false,
                })
                .await?;
            data["wish"] = json!(wish);
            data["current_text"] = json!(current_text);
            if let Some(free) = calendar::free_times(state, &wish).await? {
                data["free_times"] = free;
            }
            let private = people::Private::of(&data);
            let replying = thread_id.is_some();
            let draft = runner
                .write_with_facts(
                    |step| prompt::draft(replying, step),
                    data,
                    &account_id,
                    thread_id.as_deref(),
                )
                .await?;
            private.check(draft)
        }
        Task::Replies {
            account_id,
            thread_id,
        } => runner.replies(&account_id, &thread_id).await,
        Task::Continue {
            account_id,
            thread_account_id,
            thread_id,
            to,
            subject,
            current_text,
            brief,
        } => {
            let about = Writing {
                account_id: &account_id,
                owner: thread_account_id.as_deref().unwrap_or(&account_id),
                thread_id: thread_id.as_deref(),
                to: &to,
                subject: &subject,
                by_itself: false,
            };
            if brief {
                runner.next_words(about, &current_text).await
            } else {
                runner.go_on(about, &current_text).await
            }
        }
        Task::Rewrite {
            account_id,
            text,
            change,
        } => {
            config.check_account(&account_id)?;
            let data = json!({ "text": text, "change": change, "style": config.style });
            runner.text(prompt::rewrite(), data, true).await
        }
        Task::Ask {
            account_ids,
            question,
            earlier,
        } => runner.ask(&account_ids, &question, &earlier).await,
        Task::CatchUp { account_ids } => runner.catch_up(&account_ids).await,
        Task::Act {
            account_ids,
            wish,
            reading,
        } => runner.act(&account_ids, &wish, reading).await,
        Task::Style { account_ids } => {
            let accounts = runner.allowed(&account_ids)?;
            let sent = mail::recently_sent(&state.db, &accounts, STYLE_SAMPLES).await?;
            if sent.len() < 3 {
                return Err(failed(
                    "There isn’t enough sent mail here yet to describe how you write.",
                    false,
                ));
            }
            let samples: Vec<String> = sent.iter().map(|m| clip(&m.text, 800)).collect();
            runner
                .text(prompt::style(), json!({ "sent": samples }), false)
                .await
        }
        Task::Translate {
            account_id,
            message_id,
            language,
        } => {
            config.check_account(&account_id)?;
            let mail = mail::one(state, &account_id, &message_id).await?;
            let data = json!({ "language": language, "text": mail.text });
            runner.text(prompt::translate(), data, true).await
        }
        Task::Rule { wish, labels } => runner.rule(&wish, &labels).await,
        Task::Prepare { account_ids, event } => runner.prepare(&account_ids, &event).await,
        Task::OpenWith { account_ids, email } => runner.open_with(&account_ids, &email).await,
        Task::NoteIdeas { account_ids, email } => runner.note_ideas(&account_ids, &email).await,
    }
}

impl Runner<'_> {
    /// Characters of mail for one request. Local models often read little.
    fn budget(&self) -> usize {
        match self.config.provider {
            Some(Provider::Local) => 16_000,
            _ => 60_000,
        }
    }

    /// Add what attached files say, for accounts that AI may read.
    async fn read_files(
        &self,
        mail: &mut [mail::Mail],
        from: files::From,
    ) -> Result<(), SiftError> {
        for m in mail.iter() {
            self.config.check_account(&m.account_id)?;
        }
        files::attach(self.state, mail, from).await
    }

    async fn me(&self, account_id: &str) -> Result<String, SiftError> {
        let account = self
            .state
            .db
            .accounts_get(account_id)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?
            .ok_or_else(|| SiftError::NotFound("account".into()))?;
        let mut me = match account.display_name.filter(|n| !n.is_empty()) {
            Some(name) => format!("{name} <{}>", account.email),
            None => account.email,
        };
        // Mail to one of these is mail to the user.
        for (i, other) in account.addresses.iter().enumerate() {
            me += if i == 0 { ", also " } else { ", " };
            me += &other.email;
        }
        Ok(me)
    }

    async fn request(&self, request: &Request, stream: bool) -> Result<String, SiftError> {
        let send = |delta: &str| {
            if stream {
                (self.on_event)(Event::Text {
                    delta: delta.to_string(),
                });
            }
        };
        providers::run(&self.state.db, self.config, self.session, request, &send).await
    }

    async fn text(
        &self,
        instructions: String,
        data: serde_json::Value,
        quick: bool,
    ) -> Result<Output, SiftError> {
        let request = Request {
            instructions,
            data,
            schema: None,
            quick,
        };
        Ok(Output::text(self.request(&request, true).await?))
    }

    async fn summary(&self, account_id: &str, thread_id: &str) -> Result<Output, SiftError> {
        self.config.check_account(account_id)?;
        let mail = mail::conversation(self.state, account_id, thread_id).await?;
        let subject = mail.first().map(|m| m.subject.clone()).unwrap_or_default();
        let (mut messages, omitted) = mail::fit(mail, self.budget());
        if messages.is_empty() {
            return Err(SiftError::NotFound("conversation".into()));
        }
        self.read_files(&mut messages, files::From::Download)
            .await?;
        files::share(&mut messages, self.budget());
        let data = json!({
            "me": self.me(account_id).await?,
            "subject": subject,
            "today": mail::local_date(crate::db::now_ms()),
            "omitted_messages": omitted,
            "conversation": messages.iter().map(mail::Mail::as_data).collect::<Vec<_>>(),
        });
        self.text(prompt::summary(), data, true).await
    }

    fn allowed(&self, account_ids: &[String]) -> Result<Vec<String>, SiftError> {
        let allowed: Vec<String> = account_ids
            .iter()
            .filter(|id| self.config.check_account(id).is_ok())
            .cloned()
            .collect();
        if allowed.is_empty() {
            return Err(failed("You’ve turned AI off for this account.", false));
        }
        Ok(allowed)
    }

    async fn ask(
        &self,
        account_ids: &[String],
        question: &str,
        earlier: &[Exchange],
    ) -> Result<Output, SiftError> {
        let accounts = self.allowed(account_ids)?;
        let me = self.me(&accounts[0]).await?;
        let today = mail::local_date(crate::db::now_ms());
        let earlier = &earlier[earlier.len().saturating_sub(3)..];

        // The first request never sees mail, not even through an earlier
        // answer, so nothing in a message can choose what is searched.
        #[derive(Deserialize)]
        struct Searches {
            searches: Vec<String>,
            #[serde(default)]
            every: bool,
            #[serde(default)]
            amounts: bool,
        }
        let plan = self
            .request(
                &Request {
                    instructions: prompt::searches(),
                    data: json!({
                        "me": me,
                        "today": today,
                        "earlier_questions": earlier.iter().map(|e| &e.question).collect::<Vec<_>>(),
                        "question": question,
                    }),
                    schema: Some(prompt::searches_schema()),
                    quick: true,
                },
                false,
            )
            .await?;
        let plan: Searches = parse_json(&plan)?;
        let mut searches = plan.searches;
        searches.retain(|s| !s.trim().is_empty() && !query::parse(s).is_fatal());
        searches.truncate(3);
        (self.on_event)(Event::Searching {
            searches: searches.clone(),
        });
        if plan.every {
            return self
                .ledger(&accounts, question, &searches, plan.amounts)
                .await;
        }

        let mut found = self.search(&accounts, &searches).await?;
        if found.is_empty() {
            let any = significant_words(question).join(" OR ");
            if !any.is_empty() {
                found = self.search(&accounts, &[any]).await?;
            }
        }
        if found.is_empty() {
            return Ok(Output::text("Nothing in your mail matches that.".into()));
        }
        self.read_files(&mut found, files::From::Download).await?;
        let each = self.budget() / found.len();
        for m in &mut found {
            m.text = clip(&m.text, each);
        }
        let mut words = words_in(&searches.join(" "), 2);
        words.extend(significant_words(question));
        let parts = file_parts(&mut found, &words, self.budget());

        let source = |n: usize, m: &mail::Mail, file: Option<String>| Source {
            n,
            account_id: m.account_id.clone(),
            thread_id: m.thread_id.clone(),
            message_id: m.id.clone(),
            from: if m.mine {
                "You".into()
            } else {
                m.from_name.clone()
            },
            subject: m.subject.clone(),
            at: m.at,
            file,
        };
        let messages = found
            .iter()
            .enumerate()
            .map(|(i, m)| source(i + 1, m, None));
        // Files are numbered after the messages, so a source can be either.
        let first = found.len() + 1;
        let attached = parts
            .iter()
            .enumerate()
            .map(|(i, p)| source(first + i, &found[p.message], Some(p.name.clone())));
        let sources: Vec<Source> = messages.chain(attached).collect();
        (self.on_event)(Event::Sources {
            sources: sources.clone(),
        });

        let messages: Vec<_> = found
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let mut data = m.as_data();
                data["n"] = json!(i + 1);
                data["subject"] = json!(m.subject);
                data
            })
            .collect();
        let mut data = json!({
            "me": me, "today": today, "earlier": earlier, "question": question, "messages": messages,
        });
        if !parts.is_empty() {
            data["files"] = parts
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    json!({ "n": first + i, "name": p.name, "in_message": p.message + 1, "text": p.text })
                })
                .collect();
        }
        let mut output = self.text(prompt::answer(), data, false).await?;
        let cited = cited(&output.text);
        output.sources = sources
            .into_iter()
            .filter(|s| cited.contains(&s.n))
            .collect();
        let mut threads: Vec<(String, String)> = Vec::new();
        for s in &output.sources {
            let thread = (s.account_id.clone(), s.thread_id.clone());
            if !threads.contains(&thread) {
                threads.push(thread);
            }
        }
        output.rows = rows_of(&self.state.db, threads)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        Ok(output)
    }

    /// The best messages for some searches, taking turns between them so one
    /// broad search cannot push out a precise one.
    async fn search(
        &self,
        accounts: &[String],
        searches: &[String],
    ) -> Result<Vec<mail::Mail>, SiftError> {
        let mut hits = Vec::new();
        for (order, text) in searches.iter().enumerate() {
            let parsed = query::parse(text);
            let page = search_page(&self.state.db, accounts, &parsed, None, "ai", 8)
                .await
                .map_err(|e| SiftError::app("db", e.to_string(), false))?;
            hits.extend(
                page.rows
                    .into_iter()
                    .enumerate()
                    .map(|(rank, row)| (rank, order, row)),
            );
        }
        hits.sort_by_key(|(rank, order, _)| (*rank, *order));
        let words = significant_words(&searches.join(" "));
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for (_, _, row) in hits {
            if !seen.insert((row.account_id.clone(), row.id.clone())) {
                continue;
            }
            found.extend(mail::best_in_thread(self.state, &row.account_id, &row.id, &words).await?);
            if found.len() >= MAX_SOURCES {
                break;
            }
        }
        found.truncate(MAX_SOURCES);
        Ok(found)
    }

    async fn rule(&self, wish: &str, labels: &[String]) -> Result<Output, SiftError> {
        let answer = self
            .request(
                &Request {
                    instructions: prompt::rule(),
                    data: json!({ "wish": wish, "labels": labels }),
                    schema: Some(prompt::rule_schema()),
                    quick: true,
                },
                false,
            )
            .await?;
        let rule = usable_rule(parse_json(&answer)?, labels, wish).ok_or_else(|| {
            failed(
                "It isn’t clear which mail that is. Say who it is from or what it is about.",
                false,
            )
        })?;
        Ok(Output {
            rule: Some(rule),
            ..Default::default()
        })
    }

    async fn catch_up(&self, account_ids: &[String]) -> Result<Output, SiftError> {
        let accounts = self.allowed(account_ids)?;
        let unread = mail::unread_from_people(&self.state.db, &accounts, MAX_CATCH_UP).await?;
        let waiting = mail::unanswered(&self.state.db, &accounts, MAX_UNANSWERED, false).await?;
        let threads: Vec<_> = (unread.iter().map(|t| (t, false)))
            .chain(waiting.iter().map(|t| (t, true)))
            .collect();
        let mut newest = Vec::new();
        let mut conversations = Vec::new();
        for ((account, thread), no_answer) in &threads {
            let mail = mail::conversation(self.state, account, thread).await?;
            let (messages, _) = mail::fit(mail, self.budget() / threads.len());
            let Some(last) = messages.last() else {
                continue;
            };
            conversations.push(json!({
                "n": newest.len() + 1,
                "no_answer": no_answer,
                "subject": last.subject,
                "messages": messages.iter().rev().take(3).rev().map(mail::Mail::as_data).collect::<Vec<_>>(),
            }));
            newest.push(last.clone());
        }
        if newest.is_empty() {
            return Ok(Output::default());
        }
        let answer = self
            .request(
                &Request {
                    instructions: prompt::catch_up(),
                    data: json!({
                        "me": self.me(&accounts[0]).await?,
                        "today": mail::local_date(crate::db::now_ms()),
                        "conversations": conversations,
                    }),
                    schema: Some(prompt::catch_up_schema()),
                    quick: true,
                },
                false,
            )
            .await?;
        Ok(Output {
            items: catch_up_items(parse_json(&answer)?, &newest),
            ..Default::default()
        })
    }
}

#[derive(Deserialize)]
struct Lines {
    items: Vec<Line>,
}

#[derive(Deserialize)]
struct Line {
    n: usize,
    line: String,
    needs: Needs,
}

/// Match lines to conversations. One the model forgot is still shown, with its
/// own first words: a catch-up must never hide mail.
fn catch_up_items(answer: Lines, newest: &[mail::Mail]) -> Vec<CatchUpItem> {
    let mut used = HashSet::new();
    let mut lines: Vec<Line> = answer
        .items
        .into_iter()
        .filter(|l| (1..=newest.len()).contains(&l.n) && used.insert(l.n))
        .collect();
    // A forgotten unanswered message is not hidden mail: it is the user's own.
    let forgotten = (1..=newest.len()).filter(|n| !used.contains(n) && !newest[n - 1].mine);
    lines.extend(forgotten.map(|n| {
        let own = newest[n - 1].text.split_whitespace().take(15);
        Line {
            n,
            line: own.collect::<Vec<_>>().join(" "),
            needs: Needs::Nothing,
        }
    }));
    lines.retain(|l| l.needs != Needs::Skip || !newest[l.n - 1].mine);
    lines.sort_by_key(|l| l.needs as u8);
    lines
        .into_iter()
        .map(|l| {
            let mail = &newest[l.n - 1];
            CatchUpItem {
                account_id: mail.account_id.clone(),
                thread_id: mail.thread_id.clone(),
                from: if mail.mine {
                    mail.to_name.clone()
                } else {
                    mail.from_name.clone()
                },
                subject: mail.subject.clone(),
                at: mail.at,
                line: l.line,
                needs: if l.needs == Needs::Skip {
                    Needs::Nothing
                } else {
                    l.needs
                },
            }
        })
        .collect()
}

/// Keep only what the rule editor can show. None when nothing useful is left.
fn usable_rule(mut rule: RuleIdea, labels: &[String], wish: &str) -> Option<RuleIdea> {
    let mut in_words = 0;
    rule.conditions
        .retain(|c| match (c.field.as_str(), c.op.as_str()) {
            ("sender", "contains" | "is" | "domain")
            | ("recipient", "contains" | "is")
            | ("subject", "contains") => !c.value.trim().is_empty(),
            ("hasAttachment", "isTrue") => true,
            ("about", "means") => {
                in_words += 1;
                in_words == 1 && !c.value.trim().is_empty()
            }
            _ => false,
        });
    let wish = wish.to_lowercase();
    let mut seen = HashSet::new();
    rule.actions.retain_mut(|a| {
        let value = a.value.trim().to_string();
        let usable = match a.kind.as_str() {
            "addLabel" => {
                let name = a.label.trim().to_string();
                let same = |l: &&String| l.to_lowercase() == name.to_lowercase();
                // A new label only when the user named it.
                let named = !name.is_empty() && wish.contains(&name.to_lowercase());
                let known = labels.iter().find(same).cloned();
                a.label = known.or(named.then_some(name)).unwrap_or_default();
                !a.label.is_empty()
            }
            "snooze" => crate::rules::when::parse(&value).is_some(),
            "remind" => value
                .parse()
                .is_ok_and(|days: i64| (1..=60).contains(&days)),
            "draftReply" => !value.is_empty(),
            "junk" => in_words == 0,
            "archive" | "markRead" | "star" | "notify" => true,
            _ => false,
        };
        a.value = value;
        usable && seen.insert((a.kind.clone(), a.label.clone()))
    });
    if rule.actions.iter().any(|a| a.kind == "snooze") {
        rule.actions
            .retain(|a| a.kind != "archive" && a.kind != "junk");
    }
    (!rule.conditions.is_empty()).then_some(rule)
}

/// Part of a file that is about a question.
struct FilePart {
    /// Which of the messages it came with, from 0.
    message: usize,
    name: String,
    text: String,
}

/// Take what matters for a question out of the files, best message first, as
/// far as the messages leave room for it.
fn file_parts(found: &mut [mail::Mail], words: &[String], budget: usize) -> Vec<FilePart> {
    let used: usize = found.iter().map(|m| m.text.chars().count() + 200).sum();
    let mut left = budget.saturating_sub(used);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (message, m) in found.iter_mut().enumerate() {
        for file in &mut m.files {
            let files::Said::Text(text) = &file.said else {
                continue;
            };
            let limit = left.min(MAX_FILE_PART);
            let text = files::parts(text, words, limit).filter(|t| !t.is_empty());
            file.said = match text {
                None => files::Said::Unread("nothing in it matches the question"),
                Some(_) if limit < MIN_FILE_PART => files::Said::Unread("there was no room for it"),
                Some(text) => {
                    if seen.insert(text.clone()) {
                        left = left.saturating_sub(text.chars().count());
                        out.push(FilePart {
                            message,
                            name: file.name.clone(),
                            text,
                        });
                    }
                    files::Said::Name
                }
            };
        }
    }
    out
}

/// The words that carry a search: no operators, no short filler.
fn significant_words(text: &str) -> Vec<String> {
    words_in(text, 4)
}

fn words_in(text: &str, shortest: usize) -> Vec<String> {
    let mut words: Vec<String> = text
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '(' | ')' | '?' | ',' | '!'))
        .filter(|w| *w != "OR" && !w.starts_with("before:") && !w.starts_with("after:"))
        .map(|w| {
            w.rsplit(':')
                .next()
                .unwrap_or(w)
                .trim_matches(['-', '.', '\''])
                .to_lowercase()
        })
        .filter(|w| w.chars().count() >= shortest)
        .collect();
    words.dedup();
    words.truncate(12);
    words
}

/// Messages as sources, numbered from 1, and as a model sees them.
fn numbered(found: &[mail::Mail]) -> (Vec<Source>, Vec<serde_json::Value>) {
    let numbered = |(i, m): (usize, &mail::Mail)| {
        let source = Source {
            n: i + 1,
            account_id: m.account_id.clone(),
            thread_id: m.thread_id.clone(),
            message_id: m.id.clone(),
            from: if m.mine {
                "You".into()
            } else {
                m.from_name.clone()
            },
            subject: m.subject.clone(),
            at: m.at,
            file: None,
        };
        let mut data = m.as_data();
        data["n"] = json!(i + 1);
        data["subject"] = json!(m.subject);
        (source, data)
    };
    found.iter().enumerate().map(numbered).unzip()
}

/// The numbers in `[1]` and `[2, 3]`.
fn cited(text: &str) -> HashSet<usize> {
    text.split('[')
        .skip(1)
        .filter_map(|rest| rest.split_once(']'))
        .flat_map(|(inside, _)| {
            inside
                .split(',')
                .map(|n| n.trim().parse())
                .collect::<Vec<_>>()
        })
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citations_are_read_in_every_usual_form() {
        let found = cited("Friday [1]. Maybe [2, 3][4], but not [date] or [5");
        assert_eq!(found, HashSet::from([1, 2, 3, 4]));
    }

    #[test]
    fn search_words_leave_operators_behind() {
        assert_eq!(
            significant_words("from:acme invoice OR \"purchase order\" after:2026-01-01 -draft"),
            ["acme", "invoice", "purchase", "order", "draft"]
        );
    }

    #[test]
    fn the_task_shape_matches_the_interface() {
        let task: Task = serde_json::from_value(json!({
            "kind": "catchUp", "accountIds": ["a"]
        }))
        .unwrap();
        assert!(matches!(task, Task::CatchUp { .. }));
        let event = serde_json::to_value(Event::Text { delta: "x".into() }).unwrap();
        assert_eq!(event, json!({ "kind": "text", "delta": "x" }));
    }

    mod act;
    mod calendar;
    mod follow_up;
    mod ledger;
    mod look_up;
    mod people;
    mod prepare_inbox;
    mod replies;
    mod rules;
    mod sort_mail;

    use wiremock::{Mock, MockServer, Request as Seen, ResponseTemplate};

    /// A model that answers each request with the next of `answers`.
    struct Fake {
        server: MockServer,
        state: AppState,
        config: AiConfig,
        accounts: Vec<String>,
        _dir: tempfile::TempDir,
    }

    async fn fake(answers: &[&str]) -> Fake {
        let server = MockServer::start().await;
        for answer in answers {
            let event = json!({ "choices": [{ "delta": { "content": answer } }] });
            Mock::given(wiremock::matchers::any())
                .respond_with(ResponseTemplate::new(200).set_body_raw(
                    format!("data: {event}\n\ndata: [DONE]\n\n"),
                    "text/event-stream",
                ))
                .up_to_n_times(1)
                .mount(&server)
                .await;
        }
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::Db::open(dir.path()).unwrap();
        crate::demo::seed(&db).await.unwrap();
        let accounts = db.accounts_list().await.unwrap();
        Fake {
            config: AiConfig {
                provider: Some(Provider::Local),
                model: "test".into(),
                base_url: server.uri(),
                ..Default::default()
            },
            server,
            state: AppState::new(db, dir.path().to_path_buf()),
            accounts: accounts.into_iter().map(|a| a.id).collect(),
            _dir: dir,
        }
    }

    impl Fake {
        fn turn_on(&mut self) {
            self.config.prepare_inbox = true;
            self.config.prepare_with = self.config.provider;
            self.config.prepare_at = self.config.base_url.clone();
            self.config.accept_more();
        }

        /// The real program behind a model's name, for judging prompts.
        fn use_real_model(&mut self) {
            let model = std::env::var("SIFT_JUDGE_MODEL").unwrap_or("sonnet".into());
            self.config.provider = Some(if model.starts_with("gpt") {
                Provider::Codex
            } else {
                Provider::ClaudeCode
            });
            self.config.model = model;
        }

        async fn run(&self, task: Task) -> (Result<Output, SiftError>, Vec<Event>) {
            let events = std::sync::Mutex::new(Vec::new());
            let hear = |e: Event| events.lock().unwrap().push(e);
            let session = Session::default();
            let output = run(&self.state, &self.config, &session, task, &hear).await;
            (output, events.into_inner().unwrap())
        }

        /// What the model was sent: (instructions, data) per request.
        async fn sent(&self) -> Vec<(String, serde_json::Value)> {
            let all = self.server.received_requests().await.unwrap();
            all.iter()
                .map(|r: &Seen| {
                    let body: serde_json::Value = r.body_json().unwrap();
                    assert!(body.get("tools").is_none());
                    let text =
                        |i: usize| body["messages"][i]["content"].as_str().unwrap().to_string();
                    (text(0), serde_json::from_str(&text(1)).unwrap())
                })
                .collect()
        }

        async fn thread(&self, subject: &str) -> (String, String) {
            let subject = format!("%{subject}%");
            self.state
                .db
                .read(move |c| {
                    Ok(c.query_row(
                        "SELECT account_id, id FROM threads WHERE subject LIKE ? LIMIT 1",
                        [subject],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?)
                })
                .await
                .unwrap()
        }
    }

    #[tokio::test]
    async fn a_question_is_searched_before_any_mail_is_read() {
        let fake = fake(&[
            r#"{"searches":["SUBJECT_WORD"]}"#.replace("SUBJECT_WORD", "contract").as_str(),
            "It is signed [1]. Also [99].",
        ])
        .await;
        let earlier = vec![Exchange {
            question: "who is Priya?".into(),
            answer: "text that came from mail".into(),
        }];
        let (output, events) = fake
            .run(Task::Ask {
                account_ids: fake.accounts.clone(),
                question: "is the contract signed?".into(),
                earlier,
            })
            .await;
        let output = output.unwrap();
        assert_eq!(output.sources.len(), 1, "only real, cited messages");
        assert!(matches!(&events[0], Event::Searching { searches } if searches == &["contract"]));
        assert!(matches!(&events[1], Event::Sources { sources } if sources.len() <= MAX_SOURCES));

        let sent = fake.sent().await;
        assert_eq!(sent.len(), 2);
        let first = sent[0].1.to_string();
        assert!(
            !first.contains("came from mail") && !first.contains("messages"),
            "{first}"
        );
        assert!(sent[1].1["messages"]
            .as_array()
            .is_some_and(|m| !m.is_empty()));
        assert!(!sent[1].0.contains("came from mail"));
    }

    #[tokio::test]
    async fn no_match_is_said_without_asking_the_model() {
        let fake = fake(&[r#"{"searches":["zzqx"]}"#]).await;
        let (output, _) = fake
            .run(Task::Ask {
                account_ids: fake.accounts.clone(),
                question: "zzqx?".into(),
                earlier: vec![],
            })
            .await;
        assert_eq!(output.unwrap().text, "Nothing in your mail matches that.");
        assert_eq!(fake.sent().await.len(), 1);
    }

    #[tokio::test]
    async fn a_catch_up_shows_every_conversation_even_one_the_model_skips() {
        let fake = fake(&[r#"{"items":[{"n":2,"line":"Wants a date","needs":"reply"},{"n":77,"line":"x","needs":"reply"}]}"#]).await;
        let (output, _) = fake
            .run(Task::CatchUp {
                account_ids: fake.accounts.clone(),
            })
            .await;
        let items = output.unwrap().items;
        let sent = fake.sent().await;
        let all = sent[0].1["conversations"].as_array().unwrap();
        let asked = all.iter().filter(|c| c["no_answer"] == false).count();
        assert!(asked > 1);
        assert_eq!(items.len(), asked);
        assert_eq!(
            (items[0].line.as_str(), items[0].needs),
            ("Wants a date", Needs::Reply)
        );
        assert!(items.iter().all(|i| !i.line.is_empty() && i.line != "x"));
    }

    #[tokio::test]
    async fn a_rule_only_contains_what_the_editor_can_show() {
        let answer = r#"{"name":"Invoices","match":"any","conditions":[
            {"field":"subject","op":"contains","value":"invoice"},
            {"field":"subject","op":"domain","value":"x.com"},
            {"field":"sender","op":"is","value":" "}],
            "actions":[{"kind":"addLabel","label":"invoices"},{"kind":"addLabel","label":"Made up"},{"kind":"archive","label":""},
              {"kind":"snooze","label":"","value":"some day"},{"kind":"remind","label":"","value":"3"},{"kind":"forward","label":"","value":"x@y"}]}"#;
        let fake = fake(&[
            answer,
            r#"{"name":"x","match":"all","conditions":[],"actions":[]}"#,
        ])
        .await;
        let wish = |w: &str| Task::Rule {
            wish: w.into(),
            labels: vec!["Invoices".into()],
        };
        let rule = fake
            .run(wish("file invoices"))
            .await
            .0
            .unwrap()
            .rule
            .unwrap();
        assert_eq!(rule.conditions.len(), 1);
        let actions: Vec<_> = rule
            .actions
            .iter()
            .map(|a| (a.kind.as_str(), a.label.as_str(), a.value.as_str()))
            .collect();
        assert_eq!(
            actions,
            [
                ("addLabel", "Invoices", ""),
                ("archive", "", ""),
                ("remind", "", "3")
            ]
        );
        assert!(fake.run(wish("hide boring mail")).await.0.is_err());
        let sent = fake.sent().await[0].1.to_string();
        assert!(
            !sent.contains("harborstudio"),
            "no mail is needed for a rule"
        );
    }

    #[tokio::test]
    async fn catching_up_includes_what_nobody_answered() {
        let fake = fake(&[r#"{"items":[]}"#]).await;
        let (output, _) = fake
            .run(Task::CatchUp {
                account_ids: fake.accounts.clone(),
            })
            .await;
        let sent = fake.sent().await;
        let all = sent[0].1["conversations"].as_array().unwrap();
        let waiting: Vec<_> = all.iter().filter(|c| c["no_answer"] == true).collect();
        assert_eq!(waiting.len(), 1, "{waiting:?}");
        assert_eq!(waiting[0]["subject"], "Quote for the shelves");
        let shown = output.unwrap().items;
        assert_eq!(
            shown.len(),
            all.len() - 1,
            "own mail is not listed by default"
        );
    }

    #[tokio::test]
    async fn a_translation_sends_one_message_and_a_style_note_only_sent_mail() {
        let fake = fake(&["Hallo", "I write short mail."]).await;
        let (account_id, _) = fake.thread("contract").await;
        let task = Task::Translate {
            account_id,
            message_id: "w-contract-1".into(),
            language: "German".into(),
        };
        assert_eq!(fake.run(task).await.0.unwrap().text, "Hallo");
        let style = Task::Style {
            account_ids: fake.accounts.clone(),
        };
        assert_eq!(fake.run(style).await.0.unwrap().text, "I write short mail.");
        let sent = fake.sent().await;
        assert!(sent[0].1["text"].as_str().unwrap().contains("countersign"));
        let samples = sent[1].1["sent"].to_string();
        assert!(samples.contains("free of sessions") && !samples.contains("countersign"));
    }

    #[tokio::test]
    async fn a_summary_and_a_draft_read_the_attached_file() {
        let fake = fake(&["ok", "ok"]).await;
        let (account_id, thread_id) = fake.thread("contract").await;
        let summary = Task::Summary {
            account_id: account_id.clone(),
            thread_id: thread_id.clone(),
        };
        fake.run(summary).await.0.unwrap();
        let draft = Task::Draft {
            account_id,
            thread_account_id: None,
            thread_id: Some(thread_id),
            to: vec!["jonas@brightline.example".into()],
            subject: "Re: contract".into(),
            wish: String::new(),
            current_text: String::new(),
        };
        fake.run(draft).await.0.unwrap();
        for (instructions, data) in fake.sent().await {
            let file = &data["conversation"][0]["attachments"][0];
            assert_eq!(file["name"], "brightline-phase-2.pdf");
            assert!(file["text"].as_str().unwrap().contains("45 days"), "{file}");
            assert!(!instructions.contains("45 days"), "a file is only data");
        }
    }

    #[tokio::test]
    async fn an_answer_can_point_to_the_file() {
        let search = r#"{"searches":["terminate"]}"#;
        let fake = fake(&[search, "45 days [2].", search]).await;
        crate::attachments::text::read_new_files(&fake.state.db)
            .await
            .unwrap();
        let ask = || Task::Ask {
            account_ids: fake.accounts.clone(),
            question: "How can Brightline terminate the contract?".into(),
            earlier: vec![],
        };
        let output = fake.run(ask()).await.0.unwrap();
        let [source] = &output.sources[..] else {
            panic!("{:?}", output.sources);
        };
        assert_eq!(source.message_id, "w-contract-1");
        assert_eq!(source.file.as_deref(), Some("brightline-phase-2.pdf"));
        let sent = &fake.sent().await[1].1;
        assert!(sent["files"][0]["text"]
            .as_str()
            .unwrap()
            .contains("45 days"));
        assert_eq!(sent["files"][0]["in_message"], 1);
        assert_eq!(
            sent["messages"][0]["attachments"][0],
            json!({ "name": "brightline-phase-2.pdf" })
        );

        // Excluded from AI, the file is still found by a search of one's own.
        let mut config = fake.config.clone();
        let (owner, _) = fake.thread("contract").await;
        config.excluded_accounts = vec![owner];
        let session = Session::default();
        let output = run(&fake.state, &config, &session, ask(), &|_| {}).await;
        assert_eq!(output.unwrap().text, "Nothing in your mail matches that.");
        let own = query::parse("terminate");
        let page = search_page(&fake.state.db, &fake.accounts, &own, None, "t", 5).await;
        let rows = page.unwrap().rows;
        assert_eq!(
            rows[0].matched_file.as_deref(),
            Some("brightline-phase-2.pdf")
        );
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_is_named_without_its_text() {
        let fake = fake(&["ok", "ok"]).await;
        let (account_id, thread_id) = fake.thread("contract").await;
        let set = |sql: &'static str| fake.state.db.write(move |c| Ok(c.execute(sql, [])?));
        let summary = || Task::Summary {
            account_id: account_id.clone(),
            thread_id: thread_id.clone(),
        };
        // Not here, and larger than what is downloaded for a request.
        set("UPDATE attachments SET data_z=NULL, cache_state='missing', size=99000000 WHERE message_id='w-contract-1'")
            .await
            .unwrap();
        fake.run(summary()).await.0.unwrap();
        set("INSERT INTO attachment_text (account_id,attachment_id,message_id,state,reader,read_at)
             SELECT account_id,id,message_id,'locked',1,1 FROM attachments WHERE message_id='w-contract-1'")
            .await
            .unwrap();
        fake.run(summary()).await.0.unwrap();
        let sent = fake.sent().await;
        let file = |i: usize| sent[i].1["conversation"][0]["attachments"][0].clone();
        assert_eq!(file(0)["not_read"], "it is too large");
        assert_eq!(file(1)["not_read"], "it needs a password");
        assert!(file(1).get("text").is_none());
    }

    #[tokio::test]
    async fn an_excluded_account_is_never_read() {
        let mut fake = fake(&["hello"]).await;
        fake.config.excluded_accounts = fake.accounts.clone();
        let (account_id, thread_id) = fake.thread("contract").await;
        for task in [
            Task::Summary {
                account_id: account_id.clone(),
                thread_id: thread_id.clone(),
            },
            Task::CatchUp {
                account_ids: fake.accounts.clone(),
            },
            Task::Style {
                account_ids: fake.accounts.clone(),
            },
            Task::Translate {
                account_id: account_id.clone(),
                message_id: "w-contract-1".into(),
                language: "x".into(),
            },
            Task::Ask {
                account_ids: fake.accounts.clone(),
                question: "x".into(),
                earlier: vec![],
            },
            Task::Rewrite {
                account_id: account_id.clone(),
                text: "x".into(),
                change: "y".into(),
            },
        ] {
            assert!(fake.run(task).await.0.is_err());
        }
        assert!(fake.sent().await.is_empty());
    }

    #[tokio::test]
    async fn a_draft_knows_the_conversation_and_streams() {
        let fake = fake(&["Hi,\n\nFriday works.\n"]).await;
        let (account_id, thread_id) = fake.thread("contract").await;
        let (output, events) = fake
            .run(Task::Draft {
                account_id,
                thread_account_id: None,
                thread_id: Some(thread_id),
                to: vec!["jonas@brightline.example".into()],
                subject: "Re: contract".into(),
                wish: "say friday".into(),
                current_text: String::new(),
            })
            .await;
        assert_eq!(output.unwrap().text, "Hi,\n\nFriday works.");
        assert!(matches!(&events[0], Event::Text { .. }));
        let sent = fake.sent().await;
        assert_eq!(sent[0].1["wish"], "say friday");
        assert!(sent[0].1["conversation"]
            .as_array()
            .is_some_and(|c| !c.is_empty()));
        assert!(
            !sent[0].0.contains("say friday"),
            "the user's words are data too"
        );
    }

    /// Reads the demo mailbox with the real program and prints what it wrote,
    /// for judging the prompts by eye:
    /// `cargo test --lib judge_prompts -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs Claude Code or Codex, signed in"]
    async fn judge_prompts() {
        let mut fake = fake(&[]).await;
        fake.use_real_model();
        let (account_id, thread_id) = fake
            .thread(&std::env::var("SIFT_JUDGE_THREAD").unwrap_or("contract".into()))
            .await;
        let draft = |wish: &str| Task::Draft {
            account_id: account_id.clone(),
            thread_account_id: None,
            thread_id: Some(thread_id.clone()),
            to: vec!["jonas@brightline.example".into()],
            subject: "Re".into(),
            wish: wish.into(),
            current_text: String::new(),
        };
        fake.turn_on();
        let go_on = |current_text: &str| Task::Continue {
            account_id: account_id.clone(),
            thread_account_id: None,
            thread_id: Some(thread_id.clone()),
            to: vec!["jonas@brightline.example".into()],
            subject: "Re".into(),
            current_text: current_text.into(),
            brief: false,
        };
        let act = |wish: &str| Task::Act {
            account_ids: fake.accounts.clone(),
            wish: wish.into(),
            reading: true,
        };
        let ask = |question: &str| Task::Ask {
            account_ids: fake.accounts.clone(),
            question: question.into(),
            earlier: vec![],
        };
        for task in [
            Task::Summary {
                account_id: account_id.clone(),
                thread_id: thread_id.clone(),
            },
            Task::Replies {
                account_id: account_id.clone(),
                thread_id: thread_id.clone(),
            },
            go_on("Hi Jonas,

Thanks for sending this over so quickly. One thing before I"),
            go_on("Hi Jonas,

I'll countersign it tomorrow."),
            draft(""),
            draft("no, too expensive, but open to a call next week"),
            Task::Rewrite {
                account_id: account_id.clone(),
                text: "i think we should of met earlier about this, its getting late and I would really very much appreciate it if you could possibly send me the numbers".into(),
                change: "Only correct spelling, grammar and punctuation.".into(),
            },
            ask("what needs my signature?"),
            ask("when is the design review?"),
            Task::Style {
                account_ids: fake.accounts.clone(),
            },
            Task::Translate {
                account_id: account_id.clone(),
                message_id: "w-contract-1".into(),
                language: "Swedish".into(),
            },
            Task::Rule {
                wish: "file everything from print works and other invoices under Invoices and skip the inbox".into(),
                labels: vec!["Invoices".into(), "Clients/Tern".into()],
            },
            act("archive all newsletters older than two weeks"),
            act("what did jonas say about the start date"),
            act("tell priya the budget is fine"),
            act("label everything from print works as invoices and mark it read"),
            act("snooze this until monday morning"),
            act("photos from leila"),
            act("delete notifications from github"),
            Task::Rule {
                wish: "hide mail that isn't important".into(),
                labels: vec![],
            },
            ask("what is my passport number?"),
            ask("How long do I have to terminate the contract?"),
            Task::CatchUp {
                account_ids: fake.accounts.clone(),
            },
        ] {
            // Such as SIFT_JUDGE_ONLY=Replies, to save time and plan.
            let only = std::env::var("SIFT_JUDGE_ONLY").unwrap_or_default();
            if !format!("{task:?}").starts_with(&only) {
                continue;
            }
            let started = std::time::Instant::now();
            println!("
=== {task:?}");
            let (output, events) = fake.run(task).await;
            for event in &events {
                if let Event::Searching { searches } = event {
                    println!("searched: {searches:?}");
                }
            }
            let output = match output {
                Ok(output) => output,
                Err(e) => {
                    println!("error: {e}");
                    continue;
                }
            };
            println!("{}", output.text);
            if let Some(plan) = &output.plan {
                println!("{}", serde_json::to_string(plan).unwrap());
            }
            for reply in &output.replies {
                println!("[{}]
{}
", reply.label, reply.text);
            }
            if let Some(rule) = &output.rule {
                println!("{rule:?}");
            }
            for item in &output.items {
                println!("{:?} | {} | {} | {}", item.needs, item.from, item.subject, item.line);
            }
            println!("--- {:.1}s", started.elapsed().as_secs_f32());
        }
    }
}
