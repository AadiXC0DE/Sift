//! Local search execution (P7.1/P7.3).
//!
//! A page is a list of unique `(account_id, thread_id)` pairs, which one
//! hydration statement turns into rows. The pairs are found in one of two ways,
//! so that neither a rare nor a common word reads the whole mailbox:
//!
//! * The indexes know few messages with the words: those are looked at, grouped
//!   and sorted in one statement.
//! * There are many: the mailbox is read from the newest message back, and the
//!   page is full after a small part of it.

use super::compile::{self, Scope};
use super::cursor::{self, Cursor, SortKind};
use super::found::Search;
use super::query::{Node, Parsed};
use crate::db::threads::thread_row_from;
use crate::db::Db;
use crate::dto::ThreadRow;
use anyhow::{Context, Result};
use rusqlite::types::Value;
use std::collections::{HashMap, HashSet};

/// Hard cap on one page of search results.
pub const MAX_SEARCH_LIMIT: i64 = 100;

#[derive(Debug, Default)]
pub struct SearchPage {
    pub rows: Vec<ThreadRow>,
    pub next_cursor: Option<String>,
}

pub(crate) fn values(compiled: &compile::Compiled) -> Vec<Value> {
    compiled
        .params
        .iter()
        .map(|p| match p {
            compile::Param::Text(value) => Value::Text(value.clone()),
            compile::Param::Int(value) => Value::Integer(*value),
        })
        .collect()
}

/// Run one page of a local search.
pub async fn search_page(
    db: &Db,
    account_ids: &[String],
    parsed: &Parsed,
    cursor: Option<&Cursor>,
    scope: &str,
    limit: i64,
) -> Result<SearchPage> {
    if account_ids.is_empty() {
        return Ok(SearchPage::default());
    }
    let limit = limit.clamp(1, MAX_SEARCH_LIMIT);
    let query_fingerprint = parsed.fingerprint();
    let words = parsed.ast.clone();
    let accounts = account_ids.to_vec();
    let after = cursor.map(|c| c.key.clone());
    let scope = scope.to_string();
    db.read(move |conn| {
        let node = words.as_ref();
        let found = Search::new(conn);
        let search = Scope {
            node,
            accounts: &accounts,
            exclude_trash_and_junk: compile::default_mailbox_scope(node),
            start: None,
            lists: Some(&found.lists),
        };
        // One row past the page: its existence is what makes nextCursor real.
        let mut pairs = find(conn, &found, search, after.as_ref(), limit as usize + 1)?;
        let has_more = pairs.len() as i64 > limit;
        if has_more {
            pairs.pop();
        }
        let next_cursor = if has_more {
            pairs.last().map(|(account, thread, date)| {
                cursor::encode(&Cursor {
                    sort: SortKind::Search,
                    scope: scope.clone(),
                    query: query_fingerprint.clone(),
                    key: (*date, account.clone(), thread.clone()),
                })
            })
        } else {
            None
        };
        let mut rows = hydrate(conn, &pairs)?;
        if let Some(node) = node {
            name_files(conn, &found, node, &mut rows)?;
        }
        Ok(SearchPage { rows, next_cursor })
    })
    .await
}

/// The place of a conversation in the results: when its newest matching message
/// is from, and what it is.
type Key = (i64, String, String);

/// Some conversations of a search, in order: `(account, thread, date)`.
fn find(
    conn: &rusqlite::Connection,
    found: &Search,
    search: Scope,
    after: Option<&Key>,
    limit: usize,
) -> Result<Vec<(String, String, i64)>> {
    let Some(start) = few(found, search.node)? else {
        return walk(conn, found, search, after, limit);
    };
    let search = Scope {
        start: Some(&start),
        ..search
    };
    let query = compile::candidate_query(&search, after, limit as i64)?;
    found.load()?;
    let mut statement = conn
        .prepare(&query.sql)
        .context("prepare search candidate query")?;
    let found = statement.query_map(rusqlite::params_from_iter(values(&query)), |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    })?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// The few messages to look at, for `Scope::start`.
fn few(found: &Search, node: Option<&Node>) -> Result<Option<String>> {
    let ids = node.map(|node| found.few(node)).transpose()?.flatten();
    Ok(ids.map(|ids| serde_json::to_string(&ids)).transpose()?)
}

/// Read back from the newest message, all accounts side by side, until there are
/// enough conversations.
fn walk(
    conn: &rusqlite::Connection,
    lists: &Search,
    search: Scope,
    after: Option<&Key>,
    limit: usize,
) -> Result<Vec<(String, String, i64)>> {
    let from = after.map_or(i64::MAX, |(date, ..)| *date);
    let queries: Vec<_> = (search.accounts.iter())
        .map(|account| compile::walk_query(&search, account, from, after.is_some()))
        .collect();
    lists.load()?;
    let mut statements = (queries.iter())
        .map(|q| conn.prepare(&q.sql).context("prepare walk"))
        .collect::<Result<Vec<_>>>()?;
    let mut readers = Vec::with_capacity(statements.len());
    for ((statement, query), account) in statements.iter_mut().zip(&queries).zip(search.accounts) {
        let mut rows = statement.query(rusqlite::params_from_iter(values(query)))?;
        let next = message(rows.next()?)?;
        readers.push((account, rows, next));
    }
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut found: Vec<(String, String, i64)> = Vec::new();
    while found.len() < limit {
        let newest = readers.iter().filter_map(|(.., next)| next.as_ref());
        let Some(date) = newest.map(|(_, date)| *date).max() else {
            break;
        };
        // Everything of one moment is put in the order of the list.
        let mut same: Vec<(String, String)> = Vec::new();
        for (account, rows, next) in &mut readers {
            while let Some((thread, _)) = next.take_if(|(_, at)| *at == date) {
                same.push((account.to_string(), thread));
                *next = message(rows.next()?)?;
            }
        }
        same.sort_unstable_by(|a, b| b.cmp(a));
        for (account, thread) in same {
            let key = (date, account.clone(), thread.clone());
            let shown = after.is_some_and(|last| key >= *last);
            if seen.insert((account.clone(), thread.clone())) && !shown {
                found.push((account, thread, date));
            }
        }
    }
    found.truncate(limit);
    Ok(found)
}

/// The conversation and date of a matching message.
fn message(row: Option<&rusqlite::Row<'_>>) -> rusqlite::Result<Option<(String, i64)>> {
    row.map(|r| Ok((r.get(0)?, r.get(1)?))).transpose()
}

/// Conversations as list rows, in the order given.
pub async fn rows_of(db: &Db, threads: Vec<(String, String)>) -> Result<Vec<ThreadRow>> {
    let keys: Vec<_> = threads.into_iter().map(|(a, t)| (a, t, 0)).collect();
    db.read(move |c| hydrate(c, &keys)).await
}

/// Say which file it was, for conversations that are only found because of one.
fn name_files(
    conn: &rusqlite::Connection,
    lists: &Search,
    node: &Node,
    rows: &mut [ThreadRow],
) -> Result<()> {
    type Thread = (String, String);
    let any = "SELECT EXISTS (SELECT 1 FROM attachment_text WHERE state='text')";
    if rows.is_empty() || !conn.query_row(any, [], |r| r.get::<_, bool>(0))? {
        return Ok(());
    }
    let no_trash = compile::default_mailbox_scope(Some(node));
    let mut threads: Vec<Thread> = rows
        .iter()
        .filter(|r| r.has_attachments)
        .map(|r| (r.account_id.clone(), r.id.clone()))
        .collect();
    if threads.is_empty() {
        return Ok(());
    }
    let threads_of = |query: &compile::Compiled| -> Result<HashSet<Thread>> {
        let mut statement = conn
            .prepare(&query.sql)
            .context("prepare search of conversations")?;
        let found = statement.query_map(rusqlite::params_from_iter(values(query)), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    };
    let Some(query) = compile::with_file_query(node, &threads) else {
        return Ok(());
    };
    let with_file = threads_of(&query)?;
    threads.retain(|t| with_file.contains(t));
    if threads.is_empty() {
        return Ok(());
    }
    let query = compile::without_files_query(node, &threads, no_trash, &lists.lists);
    lists.load()?;
    let by_mail = threads_of(&query)?;
    threads.retain(|t| !by_mail.contains(t));
    if threads.is_empty() {
        return Ok(());
    }
    // The file with the most of the words; the newest of equals.
    let mut found: HashMap<Thread, Vec<(String, usize)>> = HashMap::new();
    let queries = compile::file_queries(node, &threads, no_trash, &lists.lists);
    lists.load()?;
    for query in queries {
        let mut statement = conn.prepare(&query.sql).context("prepare file names")?;
        let mut files = statement.query(rusqlite::params_from_iter(values(&query)))?;
        while let Some(r) = files.next()? {
            let (key, name): (Thread, String) = ((r.get(0)?, r.get(1)?), r.get(2)?);
            let names = found.entry(key).or_default();
            match names.iter_mut().find(|(n, _)| *n == name) {
                Some((_, words)) => *words += 1,
                None => names.push((name, 1)),
            }
        }
    }
    for row in rows {
        let names = found.get(&(row.account_id.clone(), row.id.clone()));
        row.matched_file = names.and_then(|names| {
            let most = names.iter().map(|(_, words)| *words).max()?;
            names
                .iter()
                .find(|(_, words)| *words == most)
                .map(|(n, _)| n.clone())
        });
    }
    Ok(())
}

/// Count the conversations one query matches. Used by saved-search counts so
/// a visible mailbox never materialises its rows just to show a number.
pub async fn search_count(db: &Db, account_ids: &[String], parsed: &Parsed) -> Result<i64> {
    if account_ids.is_empty() {
        return Ok(0);
    }
    let (node, accounts) = (parsed.ast.clone(), account_ids.to_vec());
    db.read(move |conn| {
        let found = Search::new(conn);
        let start = few(&found, node.as_ref())?;
        let compiled = compile::count_query(&Scope {
            node: node.as_ref(),
            accounts: &accounts,
            exclude_trash_and_junk: compile::default_mailbox_scope(node.as_ref()),
            start: start.as_deref(),
            lists: Some(&found.lists),
        })?;
        found.load()?;
        let mut statement = conn
            .prepare(&compiled.sql)
            .context("prepare search count query")?;
        let params = values(&compiled);
        Ok(statement.query_row(rusqlite::params_from_iter(params.iter()), |row| row.get(0))?)
    })
    .await
}

/// Fetch up to 100 thread rows in one statement, in the order the candidate
/// query produced them.
///
/// `(account_id, id) IN (VALUES …)` uses the composite primary key rather than
/// a text `OR` chain, and the requested order is restored explicitly because
/// SQLite is free to return the rows in any order.
pub(crate) fn hydrate(
    conn: &rusqlite::Connection,
    pairs: &[(String, String, i64)],
) -> Result<Vec<ThreadRow>> {
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let mut sql = format!(
        "SELECT t.*, {} AS muted, (SELECT r.remind_at FROM reminders r WHERE r.account_id=t.account_id \
         AND r.thread_id=t.id AND r.completed_at IS NULL) AS reminder_at \
         FROM threads t WHERE (account_id, id) IN (VALUES ",
        crate::mute::IS_MUTED
    );
    for index in 0..pairs.len() {
        if index > 0 {
            sql.push(',');
        }
        sql.push_str("(?,?)");
    }
    sql.push(')');
    let mut statement = conn.prepare(&sql).context("prepare thread hydration")?;
    let mut params: Vec<Value> = Vec::with_capacity(pairs.len() * 2);
    for (account, thread, _) in pairs {
        params.push(Value::Text(account.clone()));
        params.push(Value::Text(thread.clone()));
    }
    let mut found: std::collections::HashMap<(String, String), ThreadRow> =
        std::collections::HashMap::with_capacity(pairs.len());
    let rows = statement
        .query_map(rusqlite::params_from_iter(params.iter()), thread_row_from)?
        .collect::<Result<Vec<_>, _>>()?;
    for row in rows {
        found.insert((row.account_id.clone(), row.id.clone()), row);
    }
    Ok(pairs
        .iter()
        .filter_map(|(account, thread, _)| found.remove(&(account.clone(), thread.clone())))
        .collect())
}
