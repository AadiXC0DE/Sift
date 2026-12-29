//! The statement for one page of a list of conversations.
//!
//! Each account is read along an index in the order of the list, and SQLite puts
//! them together as it goes: it ends when the page is full. Only the conversations
//! that are shown are then read whole: what a row looks up besides costs more
//! than finding it, and used to be done for the entire inbox.

use crate::tabs::Condition;
use rusqlite::types::Value;

pub(super) struct Page<'a> {
    pub accounts: Vec<String>,
    /// Read the conversations with these labels, and not all of an account.
    pub labels: Vec<Labeled>,
    /// What else is asked of a conversation `t`.
    pub filter: &'a Condition,
    /// A query for the few conversations it can be.
    pub start: Option<&'a Condition>,
    /// By when they come back, the next first. Otherwise the newest first.
    pub snoozed: bool,
    /// The place of the last conversation on the page before.
    pub after: Option<&'a (i64, String, String)>,
    pub limit: i64,
}

/// What `thread_labels` has of one label.
pub(crate) struct Labeled {
    pub account: String,
    pub label: String,
    /// In Trash or Spam: one by one, because both together would be sorted.
    pub away: u8,
}

/// Where a part of a page is read.
struct Source {
    from: &'static str,
    at: &'static str,
    id: &'static str,
    filter: String,
    values: Vec<Value>,
}

impl Page<'_> {
    pub fn statement(&self, columns: &str) -> Condition {
        let way = if self.snoozed { "ASC" } else { "DESC" };
        let mut values = Vec::new();
        let mut parts = Vec::new();
        let start = self.start.map_or(String::new(), |start| {
            values.extend(start.values.iter().cloned());
            format!("start AS MATERIALIZED ({}), ", start.sql)
        });
        for source in self.sources() {
            parts.push(self.part(source, &mut values));
        }
        let sql = format!(
            "WITH {start}page AS MATERIALIZED ({} ORDER BY at {way}, account_id {way}, id {way} LIMIT {})
             SELECT t.*, {columns} FROM page CROSS JOIN threads t ON t.account_id=page.account_id AND t.id=page.id
             ORDER BY page.at {way}, page.account_id {way}, page.id {way}",
            parts.join(" UNION ALL "),
            self.limit
        );
        Condition { sql, values }
    }

    fn sources(&self) -> Vec<Source> {
        let accounts = self.accounts.clone();
        let at = if self.snoozed {
            "t.snoozed_until"
        } else {
            "t.last_message_at"
        };
        let threads = |from, filter: String, values| Source {
            from,
            at,
            id: "t.id",
            filter,
            values,
        };
        if self.start.is_some() {
            let from =
                "start s CROSS JOIN threads t ON t.account_id=s.account_id AND t.id=s.thread_id";
            let holes = vec!["?"; accounts.len()].join(",");
            let accounts = accounts.into_iter().map(Value::Text).collect();
            return vec![threads(
                from,
                format!("t.account_id IN ({holes})"),
                accounts,
            )];
        }
        if self.labels.is_empty() {
            let one = |account| threads("threads t", "t.account_id=?".into(), vec![account]);
            return accounts.into_iter().map(Value::Text).map(one).collect();
        }
        let one = |l: &Labeled| {
            Source {
            from: "thread_labels l CROSS JOIN threads t ON t.account_id=l.account_id AND t.id=l.thread_id",
            at: "l.at",
            id: "l.thread_id",
            filter: format!("l.account_id=? AND l.label_id=? AND l.away={}", l.away),
            values: [&l.account, &l.label].map(|v| Value::Text(v.clone())).into(),
        }
        };
        self.labels.iter().map(one).collect()
    }

    fn part(&self, source: Source, values: &mut Vec<Value>) -> String {
        let Source { from, at, id, .. } = source;
        values.extend(source.values);
        values.extend(self.filter.values.iter().cloned());
        let after = self.after.map_or(String::new(), |(date, account, thread)| {
            // The first half is what an index can follow; the second compares
            // exactly what the list is sorted by.
            values.extend([
                Value::Integer(*date),
                Value::Integer(*date),
                Value::Text(account.clone()),
                Value::Text(thread.clone()),
            ]);
            let beyond = if self.snoozed { ">" } else { "<" };
            format!(" AND {at}{beyond}=? AND ({at}, t.account_id, {id}){beyond}(?,?,?)")
        });
        format!(
            "SELECT t.account_id AS account_id, {id} AS id, {at} AS at FROM {from}
             WHERE {} AND {}{after}",
            source.filter, self.filter.sql
        )
    }
}
