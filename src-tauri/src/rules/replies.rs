//! “Have a reply ready”: the AI writes what a rule says such mail should be
//! answered with, and it waits in “For you” until the user sends it or not.

use super::words::{still_open, ALLOWANCE, LIMIT};
use super::{db_error, log};
use crate::ai::background::{Conversation, Step};
use crate::ai::config::AiConfig;
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks::{self, ReplyIdea};
use crate::app_state::AppState;
use crate::db::rules::message_conn;
use crate::db::{now_ms, Db};
use crate::dto::MailRule;
use crate::errors::SiftError;
use crate::search::local::rows_of;
use rusqlite::{params, params_from_iter, Transaction};

const MAX_TRIES: i64 = 2;
/// The name of a rule, as the label of a reply.
const LABEL_CHARS: usize = 48;

/// Whether reply `p` still counts: nobody wrote since, the user neither
/// answered, dealt with the conversation nor said it isn't needed.
const COUNTS: &str = "p.text<>'' AND t.in_trash=0 AND t.in_spam=0 AND t.snoozed_until IS NULL
   AND (t.in_inbox=1 OR p.archived=1)
   AND p.message_id=(SELECT n.id FROM messages n WHERE n.account_id=t.account_id AND n.thread_id=t.id
     AND n.is_draft=0 ORDER BY n.internal_date DESC, n.id DESC LIMIT 1)
   AND NOT EXISTS (SELECT 1 FROM prepared d WHERE d.account_id=p.account_id AND d.thread_id=p.thread_id
     AND d.message_id=p.message_id AND (d.done_at IS NOT NULL OR EXISTS (
       SELECT 1 FROM outbox_ops o WHERE o.id=d.answer_op AND o.state NOT IN ('failed','cancelled'))))";

/// A reply to write: in which conversation, for which rule.
struct Waiting {
    about: Conversation,
    rule: MailRule,
}

/// The newest one that is still wanted. The others that aren't go.
fn next(tx: &Transaction<'_>, accounts: &[String]) -> anyhow::Result<Option<Waiting>> {
    let holes = vec!["?"; accounts.len()].join(",");
    let mut s = tx.prepare(&format!(
        "SELECT p.account_id, p.thread_id, p.message_id, p.rule_id FROM rule_replies p
         JOIN messages m ON m.account_id=p.account_id AND m.id=p.message_id
         WHERE p.text='' AND p.account_id IN ({holes}) ORDER BY m.internal_date DESC"
    ))?;
    let rows = s.query_map(params_from_iter(accounts), |r| {
        let about = Conversation {
            account_id: r.get(0)?,
            thread_id: r.get(1)?,
            message_id: r.get(2)?,
            settled: false,
        };
        Ok((about, r.get::<_, String>(3)?))
    })?;
    for row in rows {
        let (about, id) = row?;
        let rules = crate::db::rules::enabled_conn(tx, &about.account_id)?;
        let rule = rules
            .into_iter()
            .find(|r| r.id == id && r.reply().is_some());
        let msg = message_conn(tx, &about.account_id, &about.message_id)?;
        let open = msg.is_some_and(|m| still_open(tx, &m, now_ms()).unwrap_or(false));
        match rule {
            Some(rule) if open => return Ok(Some(Waiting { about, rule })),
            _ => give_up(tx, &about, &id, "it wasn’t needed any more")?,
        }
    }
    Ok(None)
}

fn give_up(
    tx: &Transaction<'_>,
    about: &Conversation,
    rule: &str,
    why: &str,
) -> anyhow::Result<()> {
    tx.execute(
        "DELETE FROM rule_replies WHERE account_id=? AND thread_id=? AND rule_id=?",
        [&about.account_id, &about.thread_id, rule],
    )?;
    log::no_reply_conn(tx, &about.account_id, &about.thread_id, rule, why)
}

/// Write one reply, if one is waiting.
pub(super) async fn step(
    state: &AppState,
    config: &AiConfig,
    session: &Session,
    accounts: &[String],
    failures: u32,
) -> Result<Step, SiftError> {
    let db = &state.db;
    if accounts.is_empty() {
        return Ok(Step::Idle);
    }
    let own = accounts.to_vec();
    let found = db.write_tx(move |tx| next(tx, &own)).await;
    let Some(Waiting { about, rule }) = found.map_err(db_error)? else {
        return Ok(Step::Idle);
    };
    if ALLOWANCE.take(db, LIMIT, 1).await? == 0 {
        return Ok(Step::Idle);
    }
    let wish = rule.reply().unwrap_or_default();
    match tasks::reply_for_rule(state, config, session, &about, wish).await {
        Ok(text) => {
            if failures > 0 {
                ALLOWANCE.resume(db).await?;
            }
            let changed = keep(db, about, rule, text).await?;
            Ok(Step::Prepared {
                changed,
                more: true,
            })
        }
        Err(e) => {
            ::log::warn!("writing a reply for a rule failed: {}", e.error.code());
            if ALLOWANCE.failed(db, &e, 1, failures).await? {
                keep(db, about, rule, None).await?;
            }
            Ok(Step::Failed)
        }
    }
}

/// Keep the text, unless the rule, the AI or the account changed meanwhile.
/// Without a usable one it is tried once more. Says what changed.
async fn keep(
    db: &Db,
    about: Conversation,
    rule: MailRule,
    text: Option<String>,
) -> Result<Vec<Conversation>, SiftError> {
    db.write_tx(move |tx| {
        let config = AiConfig::read(tx)?;
        if !config.runs_rules() || config.check_account(&about.account_id).is_err() {
            return Ok(vec![]);
        }
        let key = params![about.account_id, about.thread_id, rule.id, about.message_id];
        if let Some(text) = text {
            tx.execute(
                "UPDATE rule_replies SET text=?5 WHERE account_id=?1 AND thread_id=?2 AND rule_id=?3 AND message_id=?4",
                params![about.account_id, about.thread_id, rule.id, about.message_id, text],
            )?;
            return Ok(vec![about]);
        }
        tx.execute(
            "UPDATE rule_replies SET tries=tries+1 WHERE account_id=?1 AND thread_id=?2 AND rule_id=?3 AND message_id=?4",
            key,
        )?;
        let over: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM rule_replies WHERE account_id=?1 AND thread_id=?2 AND rule_id=?3 AND tries>=?4)",
            params![about.account_id, about.thread_id, rule.id, MAX_TRIES],
            |r| r.get(0),
        )?;
        if over {
            give_up(tx, &about, &rule.id, "the AI had no text for it")?;
        }
        Ok(vec![])
    })
    .await
    .map_err(db_error)
}

/// A reply of a rule, under the name of the rule.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleReply {
    pub account_id: String,
    pub thread_id: String,
    pub rule: String,
    pub text: String,
}

impl RuleReply {
    pub fn idea(self) -> ReplyIdea {
        ReplyIdea {
            label: self.rule.chars().take(LABEL_CHARS).collect(),
            text: self.text,
            facts: vec![],
        }
    }
}

async fn read(db: &Db, which: String, values: Vec<String>) -> Result<Vec<RuleReply>, SiftError> {
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT p.account_id, p.thread_id, r.name, p.text FROM rule_replies p
             JOIN threads t ON t.account_id=p.account_id AND t.id=p.thread_id
             JOIN mail_rules r ON r.account_id=p.account_id AND r.id=p.rule_id
             WHERE {COUNTS} AND {which} ORDER BY t.last_message_at, r.sort_order, r.id"
        ))?;
        let rows = s.query_map(params_from_iter(values), |r| {
            Ok(RuleReply {
                account_id: r.get(0)?,
                thread_id: r.get(1)?,
                rule: r.get(2)?,
                text: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// The replies that wait for the user, the longest first, each with its row.
pub async fn waiting(
    db: &Db,
    accounts: &[String],
) -> Result<Vec<(crate::dto::ThreadRow, Vec<RuleReply>)>, SiftError> {
    if accounts.is_empty() {
        return Ok(vec![]);
    }
    let holes = vec!["?"; accounts.len()].join(",");
    let all = read(db, format!("p.account_id IN ({holes})"), accounts.to_vec()).await?;
    let mut threads: Vec<(String, String)> = Vec::new();
    for one in &all {
        let key = (one.account_id.clone(), one.thread_id.clone());
        if !threads.contains(&key) {
            threads.push(key);
        }
    }
    let rows = rows_of(db, threads).await.map_err(db_error)?;
    Ok(rows
        .into_iter()
        .filter(|row| !row.muted)
        .map(|row| {
            let own = all
                .iter()
                .filter(|r| r.account_id == row.account_id && r.thread_id == row.id);
            let own = own.cloned().collect();
            (row, own)
        })
        .collect())
}

/// Those for an open conversation.
pub async fn of_thread(db: &Db, account: &str, thread: &str) -> Result<Vec<RuleReply>, SiftError> {
    let which = "p.account_id=? AND p.thread_id=?".to_string();
    read(db, which, vec![account.into(), thread.into()]).await
}
