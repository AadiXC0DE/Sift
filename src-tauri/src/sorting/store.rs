//! The rows behind it: `sorted` and `sort_examples` (migration 0027).

use super::{in_words, Looked};
use crate::ai::background::Conversation;
use crate::ai::config::AiConfig;
use crate::ai::tasks::{usable_reason, Sorted};
use crate::db::Db;
use crate::dto::{GestureTarget, InTab};
use crate::errors::SiftError;
use crate::tabs::{self, Tab};
use anyhow::Result;
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// An answer that leaves a message out twice will not come round to it.
pub(super) const MAX_TRIES: i64 = 2;

/// Whether conversation `t` is in the tab whose id is the value.
pub(crate) const IN_TAB: &str = "EXISTS (SELECT 1 FROM sorted d \
   WHERE d.account_id=t.account_id AND d.thread_id=t.id AND d.tab_id=?)";
/// Whether the user put conversation `t` in a tab in words themselves.
pub(crate) const PUT_BY_USER: &str = "EXISTS (SELECT 1 FROM sorted d \
   WHERE d.account_id=t.account_id AND d.thread_id=t.id AND d.by_user=1 AND d.tab_id IS NOT NULL)";
/// The newest message of conversation `t` that somebody else wrote.
const NEWEST: &str = "(SELECT n.id FROM messages n \
   WHERE n.account_id=t.account_id AND n.thread_id=t.id AND n.is_draft=0 AND n.is_sent_by_me=0 \
   ORDER BY n.internal_date DESC, n.id DESC LIMIT 1)";
/// Everything known about one conversation.
const TABLES: [&str; 2] = ["sorted", "sort_examples"];

pub(super) fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

fn holes(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// Something the user said about a tab.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Example {
    pub tab_id: String,
    pub account_id: String,
    pub thread_id: String,
    pub message_id: String,
    pub belongs: bool,
}

impl Example {
    pub fn same_thread(&self, other: &Self) -> bool {
        self.account_id == other.account_id && self.thread_id == other.thread_id
    }
}

/// All of them for mail of these accounts, the newest first.
pub(super) async fn examples(db: &Db, accounts: &[String]) -> Result<Vec<Example>, SiftError> {
    let accounts = accounts.to_vec();
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT tab_id, account_id, thread_id, message_id, belongs FROM sort_examples
             WHERE account_id IN ({}) ORDER BY said_at DESC, rowid DESC",
            holes(accounts.len())
        ))?;
        let rows = s.query_map(params_from_iter(accounts), |r| {
            Ok(Example {
                tab_id: r.get(0)?,
                account_id: r.get(1)?,
                thread_id: r.get(2)?,
                message_id: r.get(3)?,
                belongs: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// `sql` selects an account, a conversation and a message.
async fn conversations(
    db: &Db,
    sql: String,
    values: Vec<Value>,
) -> Result<Vec<Conversation>, SiftError> {
    db.read(move |c| {
        let mut s = c.prepare(&sql)?;
        let rows = s.query_map(params_from_iter(values), |r| {
            Ok(Conversation {
                account_id: r.get(0)?,
                thread_id: r.get(1)?,
                message_id: r.get(2)?,
                settled: false,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .map_err(db_error)
}

/// The newest conversations in the inbox that a tab could have: not what a tab
/// before it has, or what the user put in another one.
pub(super) async fn recent(
    db: &Db,
    accounts: &[String],
    tabs: &[Tab],
    tab: &str,
    limit: usize,
) -> Result<Vec<Conversation>, SiftError> {
    let mut left = tabs::left_for(tabs, tab).map_err(db_error)?;
    let mut values: Vec<Value> = accounts.iter().cloned().map(Value::Text).collect();
    values.append(&mut left.values);
    values.push(Value::Text(tab.into()));
    let sql = format!(
        "SELECT t.account_id, t.id, m.id FROM threads t
         JOIN messages m ON m.account_id=t.account_id AND m.id={NEWEST}
         WHERE t.account_id IN ({}) AND {}{} AND NOT ({PUT_BY_USER} AND NOT {IN_TAB})
         ORDER BY t.last_message_at DESC LIMIT {limit}",
        holes(accounts.len()),
        Db::inbox_condition(),
        left.sql,
    );
    conversations(db, sql, values).await
}

/// What to sort now, newest first: mail in the inbox that arrived after the
/// time that counts for its account and that nothing was decided about yet.
/// What a search in front of all tabs in words has anyway isn't sent, nor what
/// the user put in a tab or kept out of every one.
pub(super) async fn next(
    db: &Db,
    accounts: Vec<(i64, String)>,
    tabs: &[Tab],
    limit: usize,
) -> Result<Vec<Conversation>, SiftError> {
    unsorted(db, accounts, tabs, limit, None).await
}

/// Whether one conversation is among them.
pub(super) async fn is_next(
    db: &Db,
    account: (i64, String),
    tabs: &[Tab],
    thread: &str,
) -> Result<bool, SiftError> {
    let found = unsorted(db, vec![account], tabs, 1, Some(thread)).await?;
    Ok(!found.is_empty())
}

async fn unsorted(
    db: &Db,
    accounts: Vec<(i64, String)>,
    tabs: &[Tab],
    limit: usize,
    only: Option<&str>,
) -> Result<Vec<Conversation>, SiftError> {
    let own = in_words(tabs);
    let Some(first) = own.first().filter(|_| !accounts.is_empty()) else {
        return Ok(vec![]);
    };
    let mut left = tabs::left_for(tabs, &first.id).map_err(db_error)?;
    let since = vec!["(?,?)"; accounts.len()].join(",");
    let values = accounts
        .into_iter()
        .flat_map(|(since, id)| [Value::Text(id), Value::Integer(since)]);
    let mut values: Vec<Value> = values.collect();
    values.append(&mut left.values);
    values.extend(only.map(|id| Value::Text(id.into())));
    let only = only.map_or("", |_| " AND t.id=?");
    // An account that was added later brings old mail with it.
    let sql = format!(
        "WITH since (account_id, at) AS (VALUES {since})
         SELECT t.account_id, t.id, m.id
         FROM since s CROSS JOIN accounts a ON a.id=s.account_id CROSS JOIN threads t ON t.account_id=s.account_id
         CROSS JOIN messages m ON m.account_id=t.account_id AND m.id={NEWEST}
         WHERE {} AND t.last_message_at>max(s.at, a.created_at) AND m.internal_date>max(s.at, a.created_at)
           AND NOT {PUT_BY_USER}
           AND NOT EXISTS (SELECT 1 FROM sorted d WHERE d.account_id=t.account_id AND d.thread_id=t.id
             AND d.message_id=m.id AND (d.tries=0 OR d.tries>={MAX_TRIES}))
           AND (SELECT count(*) FROM sort_examples e WHERE e.account_id=t.account_id AND e.thread_id=t.id
             AND e.belongs=0)<{}{}{only}
         ORDER BY m.internal_date DESC LIMIT {limit}",
        Db::inbox_condition(),
        own.len(),
        left.sql,
    );
    conversations(db, sql, values).await
}

/// Whether a message is still there, in that conversation.
fn exists(c: &Connection, account: &str, thread: &str, message: &str) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM messages m JOIN threads t ON t.account_id=m.account_id AND t.id=m.thread_id
           WHERE m.account_id=? AND t.id=? AND m.id=?)",
        [account, thread, message],
        |r| r.get(0),
    )?)
}

/// What the AI decided. It never takes a conversation out of the tab the user
/// put it in.
fn decide(c: &Connection, one: &Conversation, tab: Option<&str>, reason: &str) -> Result<()> {
    c.execute(
        "INSERT INTO sorted (account_id,thread_id,message_id,tab_id,reason) VALUES (?,?,?,?,?)
         ON CONFLICT(account_id,thread_id) DO UPDATE SET message_id=excluded.message_id,
           tab_id=excluded.tab_id, reason=excluded.reason, by_user=0, tries=0
         WHERE NOT (by_user=1 AND tab_id IS NOT NULL)",
        params![
            one.account_id,
            one.thread_id,
            one.message_id,
            tab,
            usable_reason(reason)
        ],
    )?;
    Ok(())
}

/// What the user decided. It goes along as an example from then on.
fn say(c: &Connection, tab: &str, one: &Conversation, belongs: bool) -> Result<()> {
    if belongs {
        // It can be in one tab only.
        c.execute(
            "DELETE FROM sort_examples WHERE account_id=? AND thread_id=? AND belongs=1",
            [&one.account_id, &one.thread_id],
        )?;
        c.execute(
            "INSERT OR REPLACE INTO sorted (account_id,thread_id,message_id,tab_id,by_user) VALUES (?,?,?,?,1)",
            params![one.account_id, one.thread_id, one.message_id, tab],
        )?;
    } else {
        c.execute(
            "UPDATE sorted SET tab_id=NULL, reason='', by_user=1
             WHERE account_id=? AND thread_id=? AND tab_id=?",
            [&one.account_id, &one.thread_id, tab],
        )?;
    }
    c.execute(
        "INSERT OR REPLACE INTO sort_examples (tab_id,account_id,thread_id,message_id,belongs,said_at)
         VALUES (?,?,?,?,?,?)",
        params![
            tab,
            one.account_id,
            one.thread_id,
            one.message_id,
            belongs,
            crate::db::now_ms()
        ],
    )?;
    Ok(())
}

/// Save the tabs, whose AI may sort, and what a tab was tried on.
pub(super) async fn save(
    db: &Db,
    config: AiConfig,
    tabs: Vec<Tab>,
    tab: String,
    looked: Vec<Looked>,
) -> Result<Vec<Tab>, SiftError> {
    db.write(move |c| {
        tabs::store(c, &tabs)?;
        config.write(c)?;
        for l in looked {
            let one = Conversation {
                account_id: l.account_id,
                thread_id: l.thread_id,
                message_id: l.message_id,
                settled: false,
            };
            if config.check_account(&one.account_id).is_err()
                || !exists(c, &one.account_id, &one.thread_id, &one.message_id)?
            {
                continue;
            }
            if l.by_user {
                say(c, &tab, &one, l.belongs)?;
            } else if l.belongs {
                decide(c, &one, Some(&tab), &l.reason)?;
            } else {
                // Only this tab was asked about: another one keeps what it has.
                c.execute(
                    "UPDATE sorted SET tab_id=NULL, reason=''
                     WHERE account_id=? AND thread_id=? AND tab_id=? AND by_user=0",
                    [&one.account_id, &one.thread_id, &tab],
                )?;
            }
        }
        Ok(tabs)
    })
    .await
    .map_err(db_error)
}

/// Keep what came back, and note what was left out of it. Everything is read
/// again in the same write: an answer that arrives after an account was
/// excluded, another AI was connected or a description was changed is thrown
/// away. Says which rows changed.
pub(super) async fn keep(
    db: &Db,
    asked_for: Vec<Tab>,
    asked: Vec<Conversation>,
    sorted: Vec<Sorted>,
) -> Result<Vec<Conversation>, SiftError> {
    db.write(move |c| {
        let config = AiConfig::read(c)?;
        if !config.sorts() || in_words(&tabs::read(c)?) != asked_for {
            return Ok(vec![]);
        }
        let mut changed = Vec::new();
        for (index, one) in asked.into_iter().enumerate() {
            let (account, thread) = (&one.account_id, &one.thread_id);
            if config.check_account(account).is_err()
                || !exists(c, account, thread, &one.message_id)?
            {
                continue;
            }
            let Some(answer) = sorted.iter().find(|s| s.index == index) else {
                // The tab it is in goes on counting.
                c.execute(
                    "INSERT INTO sorted (account_id,thread_id,message_id,tries) VALUES (?,?,?,1)
                     ON CONFLICT(account_id,thread_id) DO UPDATE SET
                       tries=CASE WHEN message_id=excluded.message_id THEN tries ELSE 0 END + 1,
                       message_id=excluded.message_id",
                    [account, thread, &one.message_id],
                )?;
                continue;
            };
            // Where the user said that it doesn't belong, it doesn't come back.
            let refused = match &answer.tab {
                None => true,
                Some(tab) => c.query_row(
                    "SELECT EXISTS (SELECT 1 FROM sort_examples
                       WHERE tab_id=? AND account_id=? AND thread_id=? AND belongs=0)",
                    [tab, account, thread],
                    |r| r.get(0),
                )?,
            };
            if refused {
                decide(c, &one, None, "")?;
            } else {
                decide(c, &one, answer.tab.as_deref(), &answer.reason)?;
            }
            changed.push(one);
        }
        Ok(changed)
    })
    .await
    .map_err(db_error)
}

/// Throw away what was decided about the mail of some accounts.
pub async fn forget(db: &Db, accounts: Vec<String>) -> Result<(), SiftError> {
    db.write(move |c| {
        let holes = holes(accounts.len());
        for table in TABLES {
            c.execute(
                &format!("DELETE FROM {table} WHERE account_id IN ({holes})"),
                params_from_iter(&accounts),
            )?;
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// Throw away what belongs to a tab that is gone, or is a search now. Without
/// any tab in words there is nothing left that the user agreed to: the next one
/// starts anew, with the mail that arrives from then on.
pub(crate) fn keep_only(c: &Connection, tabs: &[Tab]) -> Result<()> {
    let own = in_words(tabs);
    let holes = holes(own.len());
    for table in TABLES {
        c.execute(
            &format!("DELETE FROM {table} WHERE tab_id NOT IN ({holes})"),
            params_from_iter(own.iter().map(|t| &t.id)),
        )?;
    }
    if own.is_empty() {
        c.execute("DELETE FROM sorted", [])?;
        let mut config = AiConfig::read(c)?;
        if config.sort_with.take().is_some() {
            config.write(c)?;
        }
    }
    Ok(())
}

/// What was known about a conversation before the user moved it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Before {
    row: Option<Row>,
    examples: Vec<Said>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    message_id: String,
    tab_id: Option<String>,
    reason: String,
    by_user: bool,
    tries: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    tab_id: String,
    message_id: String,
    belongs: bool,
    said_at: i64,
}

fn before(c: &Connection, account: &str, thread: &str) -> Result<Before> {
    let row = c.query_row(
        "SELECT message_id, tab_id, reason, by_user, tries FROM sorted WHERE account_id=? AND thread_id=?",
        [account, thread],
        |r| {
            Ok(Row {
                message_id: r.get(0)?,
                tab_id: r.get(1)?,
                reason: r.get(2)?,
                by_user: r.get(3)?,
                tries: r.get(4)?,
            })
        },
    );
    let mut s = c.prepare(
        "SELECT tab_id, message_id, belongs, said_at FROM sort_examples WHERE account_id=? AND thread_id=?",
    )?;
    let examples = s.query_map([account, thread], |r| {
        Ok(Said {
            tab_id: r.get(0)?,
            message_id: r.get(1)?,
            belongs: r.get(2)?,
            said_at: r.get(3)?,
        })
    })?;
    Ok(Before {
        row: row.optional()?,
        examples: examples.collect::<rusqlite::Result<_>>()?,
    })
}

/// Put a conversation in a tab in words, or without one take it out of the tab
/// it is in. Returns what `undo` needs, or `None` when the tab is gone.
pub async fn place(
    db: &Db,
    target: GestureTarget,
    tab: Option<String>,
) -> Result<Option<Before>, SiftError> {
    AiConfig::load(db)
        .await?
        .check_account(&target.account_id)?;
    db.write(move |c| {
        let (account, thread) = (&target.account_id, &target.thread_id);
        let before = before(c, account, thread)?;
        let belongs = tab.is_some();
        let tab = tab.or_else(|| before.row.as_ref()?.tab_id.clone());
        let own = in_words(&tabs::read(c)?);
        let Some(tab) = tab.filter(|id| own.iter().any(|t| t.id == *id)) else {
            return Ok(None);
        };
        // When nobody else wrote in it, the user's own message has to do.
        let message_id: Option<String> = c
            .query_row(
                &format!(
                    "SELECT coalesce({NEWEST}, (SELECT n.id FROM messages n
                       WHERE n.account_id=t.account_id AND n.thread_id=t.id
                       ORDER BY n.internal_date DESC LIMIT 1))
                     FROM threads t WHERE t.account_id=? AND t.id=?"
                ),
                [account, thread],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let Some(message_id) = message_id else {
            return Ok(None);
        };
        let one = Conversation {
            account_id: target.account_id,
            thread_id: target.thread_id,
            message_id,
            settled: false,
        };
        say(c, &tab, &one, belongs)?;
        Ok(Some(before))
    })
    .await
    .map_err(db_error)
}

/// Take that back.
pub async fn undo(db: &Db, target: GestureTarget, before: Before) -> Result<(), SiftError> {
    db.write(move |c| {
        let (account, thread) = (&target.account_id, &target.thread_id);
        for table in TABLES {
            c.execute(
                &format!("DELETE FROM {table} WHERE account_id=? AND thread_id=?"),
                [account, thread],
            )?;
        }
        // The account, a tab or a message may be gone by now.
        if AiConfig::read(c)?.check_account(account).is_err() {
            return Ok(());
        }
        let own = in_words(&tabs::read(c)?);
        let valid = |tab: Option<&String>, message: &str| {
            let tab = tab.is_none_or(|id| own.iter().any(|t| t.id == *id));
            anyhow::Ok(tab && exists(c, account, thread, message)?)
        };
        if let Some(row) = before.row {
            if valid(row.tab_id.as_ref(), &row.message_id)? {
                c.execute(
                    "INSERT INTO sorted (account_id,thread_id,message_id,tab_id,reason,by_user,tries)
                     VALUES (?,?,?,?,?,?,?)",
                    params![
                        account,
                        thread,
                        row.message_id,
                        row.tab_id,
                        usable_reason(&row.reason),
                        row.by_user,
                        row.tries
                    ],
                )?;
            }
        }
        for said in before.examples {
            if valid(Some(&said.tab_id), &said.message_id)? {
                c.execute(
                    "INSERT INTO sort_examples (tab_id,account_id,thread_id,message_id,belongs,said_at)
                     VALUES (?,?,?,?,?,?)",
                    params![
                        said.tab_id,
                        account,
                        thread,
                        said.message_id,
                        said.belongs,
                        said.said_at
                    ],
                )?;
            }
        }
        Ok(())
    })
    .await
    .map_err(db_error)
}

/// The tab in words an open conversation is shown in, and why. Nothing when a
/// tab in front of it has it, or when it isn't in the inbox.
pub async fn of_thread(db: &Db, account: &str, thread: &str) -> Result<Option<InTab>, SiftError> {
    let tabs = tabs::load(db).await.map_err(db_error)?;
    if in_words(&tabs).is_empty() {
        return Ok(None);
    }
    let place = tabs::placed(&tabs, "NULL", None).map_err(db_error)?;
    let mut values = place.values;
    values.extend([account, thread].map(|id| Value::Text(id.into())));
    let sql = format!(
        "SELECT {}, coalesce(d.reason,''), coalesce(d.by_user,0) FROM threads t
         LEFT JOIN sorted d ON d.account_id=t.account_id AND d.thread_id=t.id
         WHERE t.account_id=? AND t.id=? AND {}",
        place.sql,
        Db::inbox_condition()
    );
    let found: Option<(Option<u32>, String, bool)> = db
        .read(move |c| {
            let row = c.query_row(&sql, params_from_iter(values), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            });
            Ok(row.optional()?)
        })
        .await
        .map_err(db_error)?;
    let Some((Some(at), reason, by_user)) = found else {
        return Ok(None);
    };
    let tab = tabs
        .into_iter()
        .nth(at as usize)
        .filter(|t| t.words.is_some());
    Ok(tab.map(|tab| InTab {
        tab_id: tab.id,
        name: tab.name,
        reason,
        by_user,
    }))
}
