//! Trying a rule on mail that came lately, before it does anything. The exact
//! conditions are checked here and cost nothing. Only what passes them goes to
//! the AI, and counts for the day. Nothing about the mail changes.

use super::words::{condition, examples, Example, ALLOWANCE, BATCH, LIMIT};
use super::{condition_matches, db_error, passes, why, without};
use crate::ai::config::AiConfig;
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks::{self, Asked, Fit};
use crate::ai::{failed, mail};
use crate::app_state::AppState;
use crate::db::rules::{message_from_row, RuleMessage, MESSAGE_COLUMNS};
use crate::db::Db;
use crate::dto::MailRule;
use crate::errors::SiftError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// The newest messages that are looked at here.
const LOOKED_AT: usize = 1_000;
/// Of those that pass, how many the AI is asked about.
const TRIED: usize = 40;
/// How many are shown, and how many of the near misses.
const SHOWN: usize = 50;
const NEAR: usize = 8;

/// A conversation a rule was tried on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tried {
    pub thread_id: String,
    pub message_id: String,
    pub from: String,
    pub subject: String,
    pub at: i64,
    /// With `Close`: just missed.
    pub fit: Fit,
    pub reason: String,
    /// The user said so, and not the rule.
    pub by_user: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trial {
    /// How many conversations it was tried on.
    pub looked: usize,
    /// How many of them it fits. All of these are in `tried`, up to a limit.
    pub fits: usize,
    /// The newest first.
    pub tried: Vec<Tried>,
}

fn tried(m: &RuleMessage, fit: Fit, reason: String, by_user: bool) -> Tried {
    let named = !m.from_name.trim().is_empty();
    Tried {
        thread_id: m.thread_id.clone(),
        message_id: m.id.clone(),
        from: if named { &m.from_name } else { &m.from_email }.clone(),
        subject: m.subject.clone(),
        at: m.at,
        fit,
        reason,
        by_user,
    }
}

/// The newest mail from others, whatever became of it since: somebody who
/// archives everything has nothing in the inbox to try a rule on.
async fn recent(db: &Db, account: &str) -> Result<Vec<RuleMessage>, SiftError> {
    let account = account.to_string();
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages m JOIN threads t ON t.account_id=m.account_id AND t.id=m.thread_id
             WHERE m.account_id=? AND m.is_draft=0 AND m.is_sent_by_me=0 AND t.in_trash=0 AND t.in_spam=0
             ORDER BY m.internal_date DESC, m.id DESC LIMIT {LOOKED_AT}"
        ))?;
        let rows = s.query_map([account], message_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// `said` is what the user answered so far in the form.
pub async fn run(
    state: &AppState,
    session: &Session,
    rule: MailRule,
    said: Vec<Tried>,
) -> Result<Trial, SiftError> {
    let mail = recent(&state.db, &rule.account_id).await?;
    match rule.about() {
        None => Ok(exact(&rule, &mail)),
        Some(words) => in_words(state, session, &rule, words, &mail, said).await,
    }
}

/// Only what Sift checks itself.
fn exact(rule: &MailRule, mail: &[RuleMessage]) -> Trial {
    let mut fits: Vec<Tried> = Vec::new();
    let mut near: Vec<Tried> = Vec::new();
    let mut seen = HashSet::new();
    for m in mail.iter().filter(|m| passes(rule, m)) {
        if seen.insert(&m.thread_id) {
            fits.push(tried(m, Fit::Yes, why(rule, m), false));
        }
    }
    for m in mail {
        if near.len() == NEAR || seen.contains(&m.thread_id) {
            continue;
        }
        if let Some(missing) = missed(rule, m) {
            seen.insert(&m.thread_id);
            near.push(tried(m, Fit::Close, missing, false));
        }
    }
    let threads: HashSet<&String> = mail.iter().map(|m| &m.thread_id).collect();
    let count = fits.len();
    fits.truncate(SHOWN);
    fits.append(&mut near);
    fits.sort_by_key(|t| std::cmp::Reverse(t.at));
    Trial {
        looked: threads.len(),
        fits: count,
        tried: fits,
    }
}

/// The one condition a message doesn't meet, when it meets all the others.
fn missed(rule: &MailRule, m: &RuleMessage) -> Option<String> {
    if rule.match_mode == "any" || rule.conditions.len() < 2 {
        return None;
    }
    let mut missing = rule.conditions.iter().filter(|c| !condition_matches(c, m));
    let one = missing.next()?;
    missing.next().is_none().then(|| without(one))
}

async fn in_words(
    state: &AppState,
    session: &Session,
    rule: &MailRule,
    words: &str,
    mail: &[RuleMessage],
    said: Vec<Tried>,
) -> Result<Trial, SiftError> {
    let db = &state.db;
    let config = AiConfig::load(db).await?;
    if config.provider.is_none() {
        return Err(failed("Connect an AI in Settings first.", false));
    }
    config.check_account(&rule.account_id)?;
    let mut seen = HashSet::new();
    let passing: Vec<&RuleMessage> = mail
        .iter()
        .filter(|m| passes(rule, m) && seen.insert(&m.thread_id))
        .take(TRIED)
        .collect();

    // What was said in this form counts before what was said when it was saved.
    let mut known: Vec<Example> = said
        .into_iter()
        .filter(|t| t.by_user)
        .map(|t| Example {
            account_id: rule.account_id.clone(),
            thread_id: t.thread_id,
            message_id: t.message_id,
            fits: t.fit == Fit::Yes,
        })
        .collect();
    for older in examples(db, &rule.account_id, &rule.id).await? {
        if !known.iter().any(|e| e.thread_id == older.thread_id) {
            known.push(older);
        }
    }
    let mut all = Vec::new();
    let mut ask = Vec::new();
    for m in passing {
        match known.iter().find(|e| e.thread_id == m.thread_id) {
            Some(e) => {
                let fit = if e.fits { Fit::Yes } else { Fit::No };
                all.push(tried(m, fit, String::new(), true));
            }
            None => ask.push(m),
        }
    }
    if !ask.is_empty() {
        ask.truncate(ALLOWANCE.take(db, LIMIT, ask.len()).await?);
        if ask.is_empty() {
            return Err(failed(
                format!("The {LIMIT} messages for today are used up. Try again tomorrow."),
                false,
            ));
        }
    }

    let about = [condition(db, words, &known).await?];
    let keys = ask.iter().map(|m| (m.account_id.clone(), m.id.clone()));
    let asked: Vec<Asked> = mail::fetched(state, keys.collect())
        .await?
        .into_iter()
        .map(|mail| Asked {
            mail,
            conditions: vec![0],
        })
        .collect();
    let requests = asked
        .chunks(BATCH)
        .map(|batch| tasks::check_rules(state, &config, session, &about, batch));
    let answers = futures::future::join_all(requests).await;
    let mut problem = None;
    for (batch, answer) in asked.chunks(BATCH).zip(answers) {
        match answer {
            Ok(verdicts) => {
                for (i, one) in batch.iter().enumerate() {
                    let Some(m) = ask.iter().find(|m| m.id == one.mail.id) else {
                        continue;
                    };
                    let verdict = verdicts.iter().find(|v| v.mail == i);
                    let fit = verdict.map_or(Fit::No, |v| v.fit);
                    let reason = verdict.map(|v| v.reason.clone()).unwrap_or_default();
                    all.push(tried(m, fit, reason, false));
                }
            }
            Err(e) => {
                ALLOWANCE.give_back(db, &e, batch.len()).await?;
                problem = Some(e.error);
            }
        }
    }
    if let Some(e) = problem {
        return Err(e);
    }
    all.sort_by_key(|t| std::cmp::Reverse(t.at));
    Ok(Trial {
        looked: all.len(),
        fits: all.iter().filter(|t| t.fit == Fit::Yes).count(),
        tried: all,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{RuleAction, RuleCondition};

    fn message(id: &str, from: &str, subject: &str) -> RuleMessage {
        RuleMessage {
            id: id.into(),
            thread_id: format!("t{id}"),
            from_email: from.into(),
            subject: subject.into(),
            at: id.parse().unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn exact_conditions_say_what_fits_and_what_is_missing() {
        let mut rule = MailRule {
            match_mode: "all".into(),
            conditions: vec![
                RuleCondition::new("sender", "domain", "acme.com"),
                RuleCondition::new("subject", "contains", "invoice"),
            ],
            actions: vec![RuleAction::new("star", None)],
            ..Default::default()
        };
        let mut again = message("5", "bo@acme.com", "Invoice 7, once more");
        again.thread_id = "t4".into();
        let mail = [
            again,
            message("4", "bo@acme.com", "Invoice 7"),
            message("3", "bo@acme.com", "Lunch?"),
            message("2", "al@globex.com", "Invoice"),
            message("1", "al@globex.com", "Hello"),
        ];
        let trial = exact(&rule, &mail);
        assert_eq!((trial.looked, trial.fits), (4, 1));
        let all: Vec<_> = trial
            .tried
            .iter()
            .map(|t| (t.message_id.as_str(), t.fit, t.reason.as_str()))
            .collect();
        assert_eq!(
            all,
            [
                ("5", Fit::Yes, "from acme.com, “invoice” in the subject"),
                ("3", Fit::Close, "no “invoice” in the subject"),
                ("2", Fit::Close, "not from acme.com"),
            ]
        );
        rule.match_mode = "any".into();
        let trial = exact(&rule, &mail);
        assert_eq!((trial.fits, trial.tried.len()), (3, 3));
        assert_eq!(trial.tried[1].reason, "from acme.com");
    }
}
