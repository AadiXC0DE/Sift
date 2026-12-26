//! The user's own inbox tabs. A tab is a search with a name.
//!
//! A conversation is in the first tab it matches and in no other. What matches
//! none stays where it was, so nothing in the inbox can disappear.

use crate::db::{saved_searches::validate_query, Db};
use crate::errors::SiftError;
use crate::search::{compile, local, query};
use rusqlite::types::Value;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const KEY: &str = "inbox_tabs";
/// More than fit in a window anyway; each one costs a look at every row.
const MOST: usize = 12;
const NAME: usize = 24;
/// What is in none of the tabs, when the inbox isn't split.
pub const REST: &str = "rest";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// Stays the same when the tab is renamed.
    pub id: String,
    pub name: String,
    /// In the words of the search field, such as `from:acme.com`.
    pub query: String,
}

pub async fn load(db: &Db) -> anyhow::Result<Vec<Tab>> {
    let stored = db.setting_get_raw(KEY).await?;
    Ok(stored
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

/// Replace them all, in this order.
pub async fn save(db: &Db, tabs: Vec<Tab>) -> Result<Vec<Tab>, SiftError> {
    let tabs = check(tabs)?;
    let json = serde_json::to_string(&tabs).unwrap_or_default();
    db.setting_set_raw(KEY, &json)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(tabs)
}

fn check(tabs: Vec<Tab>) -> Result<Vec<Tab>, SiftError> {
    let invalid = |message: String| SiftError::app("tab_invalid", message, false);
    if tabs.len() > MOST {
        return Err(invalid(format!("There is room for {MOST} tabs.")));
    }
    let (mut names, mut ids) = (HashSet::new(), HashSet::new());
    tabs.into_iter()
        .map(|tab| {
            let name = tab.name.split_whitespace().collect::<Vec<_>>().join(" ");
            let query = tab.query.trim().to_string();
            if name.is_empty() {
                return Err(invalid("Give the tab a name.".into()));
            }
            if name.chars().count() > NAME {
                return Err(invalid(format!("“{name}” is too long for a tab.")));
            }
            if !names.insert(name.to_lowercase()) {
                return Err(invalid(format!("There are two tabs named “{name}”.")));
            }
            if query.is_empty() {
                return Err(invalid(format!("Say what belongs in “{name}”.")));
            }
            validate_query(&query).map_err(|e| invalid(format!("“{name}”: {e}")))?;
            if tab.id.is_empty() || tab.id == REST || !ids.insert(tab.id.clone()) {
                return Err(invalid("This tab couldn’t be saved. Add it again.".into()));
            }
            Ok(Tab {
                id: tab.id,
                name,
                query,
            })
        })
        .collect()
}

/// A condition on the row `t` of `threads`, and its values.
#[derive(Debug, Default)]
pub struct Condition {
    pub sql: String,
    pub values: Vec<Value>,
}

impl Condition {
    fn add(&mut self, before: &str, query: &str, after: &str) {
        self.sql.push_str(before);
        match query::parse(query).ast {
            Some(node) => {
                let compiled = compile::compile(&node);
                self.sql.push_str(
                    "EXISTS (SELECT 1 FROM messages m WHERE m.account_id=t.account_id \
                     AND m.thread_id=t.id AND (",
                );
                self.sql.push_str(&compiled.sql);
                self.sql.push_str("))");
                self.values.extend(local::values(&compiled));
            }
            None => self.sql.push('0'),
        }
        self.sql.push_str(after);
    }
}

/// What a list shows: ` AND …` for one tab, or for everything in none of them.
pub fn condition(tabs: &[Tab], shown: Option<&str>) -> Condition {
    let mut out = Condition::default();
    for tab in tabs {
        if shown == Some(&tab.id) {
            out.add(" AND ", &tab.query, "");
            return out;
        }
        out.add(" AND NOT ", &tab.query, "");
    }
    if shown.is_some_and(|id| id != REST) {
        // A tab that is gone has nothing in it.
        out.sql.push_str(" AND 0");
    }
    out
}

/// The tab of a row, or `otherwise` (a column) when it is in none.
pub fn placed(tabs: &[Tab], otherwise: &str) -> Condition {
    let mut out = Condition::default();
    if tabs.is_empty() {
        out.sql.push_str(otherwise);
        return out;
    }
    out.sql.push_str("CASE");
    for (index, tab) in tabs.iter().enumerate() {
        // The number, not the id: an id is text that came from outside.
        out.add(" WHEN ", &tab.query, &format!(" THEN {index}"));
    }
    out.sql.push_str(&format!(" ELSE {otherwise} END"));
    out
}

/// How many conversations in the inbox a search for a tab would match, while
/// it is being written.
pub async fn count(db: &Db, account_ids: &[String], query: &str) -> Result<i64, SiftError> {
    validate_query(query).map_err(|e| SiftError::app("tab_invalid", e, false))?;
    if account_ids.is_empty() {
        return Ok(0);
    }
    let mut condition = Condition::default();
    condition.add(" AND ", query, "");
    let holes = vec!["?"; account_ids.len()].join(",");
    let sql = format!(
        "SELECT count(*) FROM threads t WHERE t.account_id IN ({holes}) AND {}{}",
        Db::inbox_condition(),
        condition.sql
    );
    let mut values: Vec<Value> = account_ids.iter().cloned().map(Value::Text).collect();
    values.append(&mut condition.values);
    db.read(move |c| Ok(c.query_row(&sql, rusqlite::params_from_iter(values), |r| r.get(0))?))
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))
}

/// Unread conversations in each tab, by its id.
pub type Counts = BTreeMap<String, i64>;

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str, name: &str, query: &str) -> Tab {
        Tab {
            id: id.into(),
            name: name.into(),
            query: query.into(),
        }
    }

    #[test]
    fn tabs_are_checked_before_they_are_kept() {
        let good = check(vec![tab("1", "  Big   clients ", " from:acme.com ")]).unwrap();
        assert_eq!(good, [tab("1", "Big clients", "from:acme.com")]);
        for (bad, words) in [
            (vec![tab("1", " ", "x")], "name"),
            (vec![tab("1", "A", "")], "what belongs"),
            (vec![tab("1", "A", "x"), tab("2", "a", "y")], "two tabs"),
            (vec![tab("1", "A", "x"), tab("1", "B", "y")], "Add it again"),
            (vec![tab(REST, "A", "x")], "Add it again"),
            (vec![tab("1", "A", "before:never")], "“A”"),
            (vec![tab("1", &"long ".repeat(9), "x")], "too long"),
            (
                (0..13)
                    .map(|n| tab(&n.to_string(), &n.to_string(), "x"))
                    .collect(),
                "room",
            ),
        ] {
            let error = check(bad).unwrap_err().to_string();
            assert!(error.contains(words), "{words}: {error}");
        }
    }

    #[test]
    fn values_stay_out_of_the_statement() {
        let tabs = [tab("1", "A", "from:\"x') OR 1=1\"")];
        let shown = condition(&tabs, Some("1"));
        assert!(!shown.sql.contains("1=1"));
        assert_eq!(shown.sql.matches('?').count(), shown.values.len());
        assert_eq!(condition(&tabs, Some("gone")).sql.ends_with(" AND 0"), true);
    }
}
