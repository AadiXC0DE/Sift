//! Rules with a condition in words, such as “a client asks for an invoice”:
//! the AI the user connected says whether new mail meets it.
//!
//! A sibling of `sorting`, with the same rules. It starts when the user turns
//! such a rule on, in a form that says what is sent to whom. It stops at a
//! daily limit, never touches an account the user excluded, and asks again
//! before another AI gets the mail. The exact conditions come first: only mail
//! that passes them is ever sent. The answer is yes or no and a reason; what
//! happens then is what the user wrote down, done by Sift.

use super::act::{self, Done, Run};
use super::trial::Tried;
use super::{db_error, passes, replies, run_of, DAY};
use crate::ai::background::{batch_size, Allowance, Conversation, Failed, Step};
use crate::ai::config::{AiConfig, Provider};
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks::{self, Asked, Condition, Fit, Verdict};
use crate::ai::{failed, mail};
use crate::app_state::AppState;
use crate::db::rules::{enabled_conn, message_conn, RuleMessage};
use crate::db::{now_ms, Db};
use crate::dto::MailRule;
use crate::errors::SiftError;
use crate::notify::Notice;
use anyhow::Result;
use futures::StreamExt;
use rusqlite::{params, params_from_iter, Connection, Transaction};
use serde::Serialize;

/// Messages a day. Enough for a busy inbox, and an end to a flood.
pub const LIMIT: u32 = 500;
/// Messages in one request.
pub(super) const BATCH: usize = 15;
/// How many are looked at for each one that is sent, as in `prepared`.
const CANDIDATES: usize = 3;
/// Of the ones that seem to fit, how many are asked about at the same time.
const AT_ONCE: usize = 3;
/// An answer that leaves a message out twice will not come round to it.
const MAX_TRIES: i64 = 2;
/// Examples of each kind that go along with a condition.
const EXAMPLES: usize = 6;

pub(super) const ALLOWANCE: Allowance = Allowance {
    count: "ai_rule_count",
    pause: "ai_rule_pause",
};

/// For Settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub used: u32,
    pub limit: u32,
    /// Why nothing is asked at the moment.
    pub paused: Option<String>,
    /// Whose AI the user agreed to.
    pub with: Option<Provider>,
    /// Whether that is the one that is connected.
    pub agreed: bool,
}

pub async fn status(db: &Db) -> Result<Status, SiftError> {
    let config = AiConfig::load(db).await?;
    let today = ALLOWANCE.today(db).await?;
    Ok(Status {
        used: today.used,
        limit: LIMIT,
        paused: today.paused,
        with: config.rules_with,
        agreed: config.runs_rules(),
    })
}

/// Forget what went wrong, so the next look tries again.
pub async fn resume(db: &Db) -> Result<(), SiftError> {
    ALLOWANCE.resume(db).await
}

/// The AI that is connected now may decide about new mail, from now on.
pub async fn agree(db: &Db) -> Result<(), SiftError> {
    db.write(|c| {
        let mut config = AiConfig::read(c)?;
        if !config.runs_rules() {
            // What waited was meant for another one.
            c.execute("DELETE FROM rule_asks", [])?;
            c.execute("DELETE FROM rule_replies WHERE text=''", [])?;
        }
        config.agree_to_rules();
        config.write(c)
    })
    .await
    .map_err(db_error)?;
    resume(db).await
}

/// Without any rule that needs an AI there is nothing left that the user
/// agreed to.
pub(super) fn settle(c: &Connection) -> Result<()> {
    let mut s = c.prepare("SELECT conditions_json, actions_json FROM mail_rules")?;
    let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (conditions, actions) = row?;
        let rule = MailRule {
            conditions: serde_json::from_str(&conditions).unwrap_or_default(),
            actions: serde_json::from_str(&actions).unwrap_or_default(),
            ..Default::default()
        };
        if rule.needs_ai() {
            return Ok(());
        }
    }
    let mut config = AiConfig::read(c)?;
    if config.rules_with.take().is_some() {
        config.write(c)?;
    }
    Ok(())
}

/// Throw away what is known about the mail of some accounts. What was done
/// stays in the log, without the words an AI took from the mail.
pub async fn forget(db: &Db, accounts: Vec<String>) -> Result<(), SiftError> {
    db.write(move |c| {
        let holes = vec!["?"; accounts.len()].join(",");
        for what in [
            "DELETE FROM rule_asks WHERE",
            "DELETE FROM rule_examples WHERE",
            "DELETE FROM rule_replies WHERE",
            "UPDATE rule_log SET reason='' WHERE by_ai=1 AND",
        ] {
            c.execute(
                &format!("{what} account_id IN ({holes})"),
                params_from_iter(&accounts),
            )?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// Note new mail that a rule in words has to look at: in the inbox, from
/// somebody else, not older than a day, and past its exact conditions. What an
/// exact rule put away is not looked at. Says how many there are.
pub(super) fn queue(
    tx: &Transaction<'_>,
    rules: &[MailRule],
    msg: &RuleMessage,
    run: &Run,
) -> Result<i64> {
    if !run.ai || msg.is_mine || msg.at <= run.now - DAY {
        return Ok(0);
    }
    let wanted: Vec<&MailRule> = rules
        .iter()
        .filter(|r| r.about().is_some() && passes(r, msg))
        .collect();
    if wanted.is_empty() || !is_in_inbox(tx, msg)? {
        return Ok(0);
    }
    for rule in &wanted {
        tx.execute(
            "INSERT OR IGNORE INTO rule_asks (account_id,message_id,thread_id,rule_id) VALUES (?,?,?,?)",
            params![msg.account_id, msg.id, msg.thread_id, rule.id],
        )?;
    }
    Ok(1)
}

/// As it is now, after the exact rules.
fn is_in_inbox(tx: &Transaction<'_>, msg: &RuleMessage) -> Result<bool> {
    let now = message_conn(tx, &msg.account_id, &msg.id)?;
    let has = |labels: &[String], label: &str| labels.iter().any(|l| l == label);
    Ok(now.is_some_and(|m| {
        has(&m.label_ids, "INBOX") && !has(&m.label_ids, "SPAM") && !has(&m.label_ids, "TRASH")
    }))
}

/// Whether the user hasn't dealt with a message yet: it is still where it
/// arrived, or another rule moved it, and they didn't answer.
pub(super) fn still_open(tx: &Transaction<'_>, msg: &RuleMessage, now: i64) -> Result<bool> {
    if msg.at <= now - DAY {
        return Ok(false);
    }
    let key = [&msg.account_id, &msg.thread_id];
    let gone: bool = tx.query_row(
        "SELECT in_trash=1 OR in_spam=1 FROM threads WHERE account_id=? AND id=?",
        key,
        |r| r.get(0),
    )?;
    let answered: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM messages WHERE account_id=? AND thread_id=? AND is_sent_by_me=1
           AND is_draft=0 AND internal_date>=?)",
        params![msg.account_id, msg.thread_id, msg.at],
        |r| r.get(0),
    )?;
    if gone || answered {
        return Ok(false);
    }
    Ok(is_in_inbox(tx, msg)? || act::left_by_rule(tx, &msg.account_id, &msg.id)?)
}

/// A message and the rules that have to look at it, by their place in a list.
struct Question {
    about: Conversation,
    rules: Vec<MailRule>,
}

/// What to ask about now: the newest mail of the account that got some last.
/// What is too old, or whose rule was turned off, is dropped first.
async fn next(db: &Db, accounts: &[String], limit: usize) -> Result<Vec<Question>, SiftError> {
    if accounts.is_empty() {
        return Ok(vec![]);
    }
    let accounts = accounts.to_vec();
    db.write_tx(move |tx| {
        let now = now_ms();
        tx.execute(
            "DELETE FROM rule_asks WHERE NOT EXISTS (SELECT 1 FROM messages m
               WHERE m.account_id=rule_asks.account_id AND m.id=rule_asks.message_id AND m.internal_date>?)",
            [now - DAY],
        )?;
        let holes = vec!["?"; accounts.len()].join(",");
        let mut s = tx.prepare(&format!(
            "SELECT DISTINCT a.account_id, a.message_id, m.internal_date FROM rule_asks a
             JOIN messages m ON m.account_id=a.account_id AND m.id=a.message_id
             WHERE a.account_id IN ({holes}) ORDER BY m.internal_date DESC"
        ))?;
        let rows = s.query_map(params_from_iter(&accounts), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let Some((account, _)) = rows.first().cloned() else {
            return Ok(vec![]);
        };
        let rules = enabled_conn(tx, &account)?;
        let mut asked = Vec::new();
        for (_, message) in rows.into_iter().filter(|(a, _)| *a == account) {
            if asked.len() == limit {
                break;
            }
            let Some(msg) = message_conn(tx, &account, &message)? else {
                continue;
            };
            let mut own = Vec::new();
            let mut s = tx.prepare("SELECT rule_id FROM rule_asks WHERE account_id=? AND message_id=?")?;
            let ids = s.query_map([&account, &message], |r| r.get::<_, String>(0))?;
            for id in ids {
                let id = id?;
                // It may have been changed or turned off since.
                own.extend(rules.iter().find(|r| r.id == id && r.about().is_some() && passes(r, &msg)).cloned());
            }
            if own.is_empty() || !still_open(tx, &msg, now)? {
                drop_asks(tx, &account, &message)?;
                continue;
            }
            own.sort_by_key(|r| rules.iter().position(|x| x.id == r.id));
            asked.push(Question {
                about: Conversation {
                    account_id: account.clone(),
                    thread_id: msg.thread_id,
                    message_id: message,
                    settled: false,
                },
                rules: own,
            });
        }
        Ok(asked)
    })
    .await
    .map_err(db_error)
}

fn drop_asks(tx: &Transaction<'_>, account: &str, message: &str) -> Result<()> {
    tx.execute(
        "DELETE FROM rule_asks WHERE account_id=? AND message_id=?",
        [account, message],
    )?;
    Ok(())
}

/// Something the user said about a rule when they tried it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Example {
    pub account_id: String,
    pub thread_id: String,
    pub message_id: String,
    pub fits: bool,
}

/// All of them for one rule, the newest first.
pub(super) async fn examples(
    db: &Db,
    account: &str,
    rule: &str,
) -> Result<Vec<Example>, SiftError> {
    let key = [account.to_string(), rule.to_string()];
    db.read(move |c| {
        let mut s = c.prepare(
            "SELECT account_id, thread_id, message_id, fits FROM rule_examples
             WHERE account_id=? AND rule_id=? ORDER BY said_at DESC, rowid DESC",
        )?;
        let rows = s.query_map(key, |r| {
            Ok(Example {
                account_id: r.get(0)?,
                thread_id: r.get(1)?,
                message_id: r.get(2)?,
                fits: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// Keep what the user said while they tried a rule. Without a condition in
/// words there is nothing it could be about.
pub(super) async fn say(db: &Db, rule: &MailRule, tried: Vec<Tried>) -> Result<(), SiftError> {
    let rule = rule.clone();
    db.write(move |c| {
        if rule.about().is_none() {
            c.execute(
                "DELETE FROM rule_examples WHERE account_id=? AND rule_id=?",
                [&rule.account_id, &rule.id],
            )?;
            return Ok(());
        }
        for one in tried.into_iter().filter(|t| t.by_user) {
            c.execute(
                "INSERT OR REPLACE INTO rule_examples (account_id,rule_id,thread_id,message_id,fits,said_at)
                 SELECT ?1,?2,m.thread_id,m.id,?4,?5 FROM messages m WHERE m.account_id=?1 AND m.id=?3",
                params![
                    rule.account_id,
                    rule.id,
                    one.message_id,
                    one.fit == Fit::Yes,
                    now_ms()
                ],
            )?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// A condition with the newest of what the user said about it.
pub(super) async fn condition(
    db: &Db,
    words: &str,
    examples: &[Example],
) -> Result<Condition, SiftError> {
    let newest = |fits: bool| {
        let own = examples.iter().filter(|e| e.fits == fits);
        let keys = own.map(|e| (e.account_id.clone(), e.message_id.clone()));
        mail::stored(db, keys.take(EXAMPLES).collect())
    };
    Ok(Condition {
        words: words.to_string(),
        fits: newest(true).await?,
        does_not_fit: newest(false).await?,
    })
}

/// Ask about one batch, if there is something to ask and nothing forbids it,
/// and do what the rules say. Without that, write a reply that is waiting. The
/// notifications are for the caller, who has the window.
pub async fn step(state: &AppState, session: &Session) -> Result<(Step, Vec<Notice>), SiftError> {
    let db = &state.db;
    let idle = || Ok((Step::Idle, vec![]));
    let config = AiConfig::load(db).await?;
    if !config.runs_rules() {
        return idle();
    }
    let Some(failures) = ALLOWANCE.failures(db).await? else {
        return idle();
    };
    if ALLOWANCE.today(db).await?.used >= LIMIT {
        return idle();
    }
    let accounts = config.allowed(db).await?;
    let size = batch_size(BATCH, failures);
    let mut batch: Vec<(Question, mail::Mail)> = Vec::new();
    for question in next(db, &accounts, size * CANDIDATES).await? {
        if batch.len() == size {
            break;
        }
        // Its first words alone say too little. It is tried again later.
        let key = (
            question.about.account_id.clone(),
            question.about.message_id.clone(),
        );
        let found = mail::fetched(state, vec![key]).await?;
        if let Some(m) = found.into_iter().find(mail::Mail::has_text) {
            batch.push((question, m));
        }
    }
    let more = batch.len() == size;
    batch.truncate(ALLOWANCE.take(db, LIMIT, batch.len()).await?);
    if batch.is_empty() {
        let step = replies::step(state, &config, session, &accounts, failures).await?;
        return Ok((step, vec![]));
    }

    // Each rule once, however many messages it has to look at.
    let mut rules: Vec<MailRule> = Vec::new();
    for rule in batch.iter().flat_map(|(q, _)| &q.rules) {
        if !rules.iter().any(|r| r.id == rule.id) {
            rules.push(rule.clone());
        }
    }
    let mut conditions = Vec::new();
    for rule in &rules {
        let said = examples(db, &rule.account_id, &rule.id).await?;
        conditions.push(condition(db, rule.about().unwrap_or_default(), &said).await?);
    }
    let place = |id: &str| rules.iter().position(|r| r.id == id).unwrap_or_default();
    let asked: Vec<Asked> = batch
        .iter()
        .map(|(q, m)| Asked {
            mail: m.clone(),
            conditions: q.rules.iter().map(|r| place(&r.id)).collect(),
        })
        .collect();

    let judge = Judge {
        state,
        config: &config,
        session,
        conditions: &conditions,
    };
    match judge.decide(&asked).await {
        Ok((verdicts, unsure)) => {
            if failures > 0 {
                resume(db).await?;
            }
            let asked = batch.into_iter().map(|(q, _)| q.about).collect();
            let (done, changed) = keep(db, rules, asked, verdicts, unsure).await?;
            if let Some(one) = changed.first() {
                state.kick_outbox(&one.account_id).await;
            }
            let more = more || done.replies;
            Ok((Step::Prepared { changed, more }, done.notices))
        }
        Err(e) => {
            ::log::warn!("asking the AI about rules failed: {}", e.error.code());
            let to_blame = ALLOWANCE.failed(db, &e, batch.len(), failures).await?;
            if size == 1 && to_blame {
                let (one, _) = batch.remove(0);
                db.write_tx(move |tx| drop_asks(tx, &one.about.account_id, &one.about.message_id))
                    .await
                    .map_err(db_error)?;
            }
            Ok((Step::Failed, vec![]))
        }
    }
}

struct Judge<'a> {
    state: &'a AppState,
    config: &'a AiConfig,
    session: &'a Session,
    conditions: &'a [Condition],
}

impl Judge<'_> {
    async fn ask(&self, asked: &[Asked]) -> Result<Vec<Verdict>, Failed> {
        tasks::check_rules(
            self.state,
            self.config,
            self.session,
            self.conditions,
            asked,
        )
        .await
    }

    /// What fits, and which messages there was no room to be sure about today.
    ///
    /// When several messages are in one request, a stranger's could try to say
    /// something about the others. So nothing is done on the word of such a
    /// request: each message that seems to fit is asked about once more, alone.
    async fn decide(&self, asked: &[Asked]) -> Result<(Vec<Verdict>, Vec<usize>), Failed> {
        let verdicts = self.ask(asked).await?;
        if asked.len() < 2 {
            return Ok((verdicts, vec![]));
        }
        let unsent = |error| Failed {
            error,
            answered: false,
        };
        let fits = |v: &&Verdict| v.fit == Fit::Yes;
        let mut mail: Vec<usize> = verdicts.iter().filter(fits).map(|v| v.mail).collect();
        mail.sort_unstable();
        mail.dedup();
        let db = &self.state.db;
        let granted = ALLOWANCE
            .take(db, LIMIT, mail.len())
            .await
            .map_err(unsent)?;
        let unsure = mail.split_off(granted);
        let again: Vec<(usize, Asked)> = mail
            .into_iter()
            .map(|at| {
                let own = verdicts.iter().filter(fits).filter(|v| v.mail == at);
                let conditions = own.map(|v| v.condition).collect();
                let mail = asked[at].mail.clone();
                (at, Asked { mail, conditions })
            })
            .collect();
        let sure = futures::stream::iter(again)
            .map(|(at, one)| async move {
                let alone = self.ask(&[one]).await?;
                Ok::<_, Failed>((at, alone))
            })
            .buffered(AT_ONCE)
            .collect::<Vec<_>>()
            .await;
        let mut all: Vec<Verdict> = verdicts.into_iter().filter(|v| v.fit != Fit::Yes).collect();
        for answer in sure {
            let (at, alone) = answer?;
            all.extend(alone.into_iter().map(|v| Verdict { mail: at, ..v }));
        }
        Ok((all, unsure))
    }
}

/// Do what the rules say about the messages that fit. Everything is read again
/// in the same write: an answer that arrives after an account was excluded,
/// another AI was connected, or the rule was changed or turned off, is thrown
/// away, and nothing happens to mail the user has dealt with.
async fn keep(
    db: &Db,
    asked_for: Vec<MailRule>,
    asked: Vec<Conversation>,
    verdicts: Vec<Verdict>,
    unsure: Vec<usize>,
) -> Result<(Done, Vec<Conversation>), SiftError> {
    let account = asked
        .first()
        .map(|a| a.account_id.clone())
        .unwrap_or_default();
    let run = run_of(db, &account).await?;
    db.write_tx(move |tx| {
        let mut done = Done::default();
        let config = AiConfig::read(tx)?;
        if !config.runs_rules() || config.check_account(&account).is_err() {
            return Ok((done, vec![]));
        }
        let rules = enabled_conn(tx, &account)?;
        for (index, one) in asked.iter().enumerate() {
            let Some(msg) = message_conn(tx, &account, &one.message_id)? else {
                continue;
            };
            let open = still_open(tx, &msg, run.now)?;
            // In the order of the list, so the first one has its say first.
            for rule in &rules {
                let Some(at) = asked_for.iter().position(|r| r.id == rule.id) else {
                    continue;
                };
                // It is another rule now, and is asked about anew.
                if asked_for[at].revision != rule.revision || unsure.contains(&index) {
                    continue;
                }
                let verdict = verdicts.iter().find(|v| v.mail == index && v.condition == at);
                let key = params![account, one.message_id, rule.id];
                let Some(verdict) = verdict else {
                    tx.execute(
                        "UPDATE rule_asks SET tries=tries+1 WHERE account_id=? AND message_id=? AND rule_id=?",
                        key,
                    )?;
                    continue;
                };
                let was_asked = tx.execute(
                    "DELETE FROM rule_asks WHERE account_id=? AND message_id=? AND rule_id=?",
                    key,
                )?;
                if was_asked == 1 && open && verdict.fit == Fit::Yes {
                    act::act(tx, rule, &msg, Some(&verdict.reason), &run, &mut done)?;
                }
            }
        }
        tx.execute("DELETE FROM rule_asks WHERE tries>=?", [MAX_TRIES])?;
        let changed = asked.into_iter().filter(|a| done.threads.contains(&a.thread_id));
        let changed = changed.collect();
        Ok((done, changed))
    })
    .await
    .map_err(db_error)
}

/// What stands in the way of a rule that needs an AI, before it is saved.
pub(super) async fn check(db: &Db, rule: &MailRule) -> Result<AiConfig, SiftError> {
    let config = AiConfig::load(db).await?;
    if config.provider.is_none() {
        return Err(failed("Connect an AI in Settings first.", false));
    }
    config.check_account(&rule.account_id)?;
    Ok(config)
}
