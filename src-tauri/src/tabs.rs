//! The user's own inbox tabs. A tab is a name with a search, or with a
//! description in words that the user's AI decides by; see `sorting`.
//!
//! A conversation is in the first tab it matches and in no other, unless the
//! user put it in one themselves. What matches none stays where it was, so
//! nothing in the inbox can disappear.

use crate::db::{saved_searches::validate_query, Db};
use crate::errors::SiftError;
use crate::search::{compile, local, query};
use crate::sorting;
use rusqlite::{types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const KEY: &str = "inbox_tabs";
/// More than fit in a window anyway; each one costs a look at every row.
const MOST: usize = 12;
const NAME: usize = 24;
const WORDS: usize = 300;
/// What is in none of the tabs, when the inbox isn't split.
pub const REST: &str = "rest";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// Stays the same when the tab is renamed.
    pub id: String,
    pub name: String,
    /// In the words of the search field, such as `from:acme.com`.
    #[serde(default)]
    pub query: String,
    /// Instead of a search: who or what belongs in it, in the user's own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// New mail in it comes without a notification.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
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
    db.write(move |c| {
        store(c, &tabs)?;
        Ok(tabs)
    })
    .await
    .map_err(|e| SiftError::app("db", e.to_string(), false))
}

/// Write checked tabs. What was decided for one that is gone goes with it.
pub(crate) fn store(c: &Connection, tabs: &[Tab]) -> anyhow::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO settings (key,value) VALUES (?,?)",
        [KEY, &serde_json::to_string(tabs)?],
    )?;
    sorting::keep_only(c, tabs)
}

/// The same as `load`, inside a write.
pub(crate) fn read(c: &Connection) -> anyhow::Result<Vec<Tab>> {
    let stored: Option<String> = c
        .query_row("SELECT value FROM settings WHERE key=?", [KEY], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(stored
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

/// A description as it is kept.
pub(crate) fn check_words(words: &str) -> Result<String, String> {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.chars().count() {
        0 => Err("Say in a few words what belongs in it.".into()),
        n if n > WORDS => Err(format!("Describe it in at most {WORDS} characters.")),
        _ => Ok(words),
    }
}

pub(crate) fn check(tabs: Vec<Tab>) -> Result<Vec<Tab>, SiftError> {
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
            let words = match (tab.words.as_deref(), query.is_empty()) {
                (Some(words), true) => Some(check_words(words)),
                (None, false) => validate_query(&query).err().map(Err),
                _ => return Err(invalid(format!("Say what belongs in “{name}”."))),
            };
            let words = words
                .transpose()
                .map_err(|e| invalid(format!("“{name}”: {e}")))?;
            if tab.id.is_empty() || tab.id == REST || !ids.insert(tab.id.clone()) {
                return Err(invalid("This tab couldn’t be saved. Add it again.".into()));
            }
            Ok(Tab {
                id: tab.id,
                name,
                query,
                words,
                quiet: tab.quiet,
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
    fn search(&mut self, query: &str) {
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
    }

    /// Whether `tab` fits. `by_hand`: there are tabs the user can put a
    /// conversation in, and then no search takes it out of there again.
    fn fits(&mut self, tab: &Tab, by_hand: bool) {
        if tab.words.is_some() {
            self.sql.push_str(sorting::IN_TAB);
            self.values.push(Value::Text(tab.id.clone()));
        } else if by_hand {
            self.sql.push('(');
            self.search(&tab.query);
            self.sql.push_str(" AND NOT ");
            self.sql.push_str(sorting::PUT_BY_USER);
            self.sql.push(')');
        } else {
            self.search(&tab.query);
        }
    }
}

fn any_in_words(tabs: &[Tab]) -> bool {
    tabs.iter().any(|t| t.words.is_some())
}

/// What a list shows: ` AND …` for one tab, or for everything in none of them.
pub fn condition(tabs: &[Tab], shown: Option<&str>) -> Condition {
    let mut out = Condition::default();
    let by_hand = any_in_words(tabs);
    for tab in tabs {
        if shown == Some(&tab.id) {
            out.sql.push_str(" AND ");
            out.fits(tab, by_hand);
            return out;
        }
        out.sql.push_str(" AND NOT ");
        out.fits(tab, by_hand);
    }
    if shown.is_some_and(|id| id != REST) {
        // A tab that is gone has nothing in it.
        out.sql.push_str(" AND 0");
    }
    out
}

/// ` AND …` for what is in no tab that stands before this one. One that is new
/// comes last.
pub(crate) fn left_for(tabs: &[Tab], id: &str) -> Condition {
    let at = tabs.iter().position(|t| t.id == id).unwrap_or(tabs.len());
    let mut out = Condition::default();
    for tab in &tabs[..at] {
        out.sql.push_str(" AND NOT ");
        out.fits(tab, true);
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
    let by_hand = any_in_words(tabs);
    out.sql.push_str("CASE");
    for (index, tab) in tabs.iter().enumerate() {
        out.sql.push_str(" WHEN ");
        out.fits(tab, by_hand);
        // The number, not the id: an id is text that came from outside.
        out.sql.push_str(&format!(" THEN {index}"));
    }
    out.sql.push_str(&format!(" ELSE {otherwise} END"));
    out
}

/// The tab a conversation is in, if it is in one.
pub async fn of_thread<'a>(
    db: &Db,
    tabs: &'a [Tab],
    account: &str,
    thread: &str,
) -> Result<Option<&'a Tab>, SiftError> {
    if tabs.is_empty() {
        return Ok(None);
    }
    let place = placed(tabs, "NULL");
    let sql = format!(
        "SELECT {} FROM threads t WHERE t.account_id=? AND t.id=?",
        place.sql
    );
    let mut values = place.values;
    values.extend([account, thread].map(|id| Value::Text(id.into())));
    let at: Option<u32> = db
        .read(move |c| {
            let row = c.query_row(&sql, rusqlite::params_from_iter(values), |r| r.get(0));
            Ok(row.optional()?.flatten())
        })
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(at.and_then(|at| tabs.get(at as usize)))
}

/// How many conversations in the inbox a search for a tab would match, while
/// it is being written.
pub async fn count(db: &Db, account_ids: &[String], query: &str) -> Result<i64, SiftError> {
    validate_query(query).map_err(|e| SiftError::app("tab_invalid", e, false))?;
    if account_ids.is_empty() {
        return Ok(0);
    }
    let mut condition = Condition::default();
    condition.search(query);
    let holes = vec!["?"; account_ids.len()].join(",");
    let sql = format!(
        "SELECT count(*) FROM threads t WHERE t.account_id IN ({holes}) AND {} AND {}",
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
            ..Default::default()
        }
    }

    fn in_words(id: &str, name: &str, words: &str) -> Tab {
        Tab {
            query: String::new(),
            words: Some(words.into()),
            ..tab(id, name, "")
        }
    }

    #[test]
    fn tabs_are_checked_before_they_are_kept() {
        let good = check(vec![tab("1", "  Big   clients ", " from:acme.com ")]).unwrap();
        assert_eq!(good, [tab("1", "Big clients", "from:acme.com")]);
        for (bad, words) in [
            (vec![tab("1", " ", "x")], "name"),
            (vec![tab("1", "A", "")], "what belongs"),
            (vec![in_words("1", "A", "  ")], "what belongs"),
            (vec![in_words("1", "A", &"x".repeat(301))], "300"),
            (
                vec![Tab {
                    query: "x".into(),
                    ..in_words("1", "A", "y")
                }],
                "what belongs",
            ),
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
    fn tabs_from_before_there_were_words_still_load() {
        let old = r#"[{"id":"1","name":"A","query":"from:acme.com"}]"#;
        let tabs: Vec<Tab> = serde_json::from_str(old).unwrap();
        assert_eq!(tabs, [tab("1", "A", "from:acme.com")]);
        assert_eq!(serde_json::to_string(&tabs).unwrap(), old);
        let tabs = check(vec![in_words("2", "B", " Who  wants\nto invest ")]).unwrap();
        assert_eq!(tabs[0].words.as_deref(), Some("Who wants to invest"));
    }

    #[test]
    fn values_stay_out_of_the_statement() {
        let tabs = [tab("1", "A", "from:\"x') OR 1=1\"")];
        let shown = condition(&tabs, Some("1"));
        assert!(!shown.sql.contains("1=1"));
        assert_eq!(shown.sql.matches('?').count(), shown.values.len());
        let tabs = [tabs[0].clone(), in_words("' OR 1=1", "B", "' OR 1=1")];
        for all in [condition(&tabs, None), placed(&tabs, "t.split")] {
            assert!(!all.sql.contains("1=1"));
            assert_eq!(all.sql.matches('?').count(), all.values.len());
        }
        assert!(condition(&tabs, Some("gone")).sql.ends_with(" AND 0"));
    }
}
