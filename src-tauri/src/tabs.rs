//! The user's own inbox tabs. A tab is a name with a search, or with a
//! description in words that the user's AI decides by; see `sorting`.
//!
//! A conversation is in the first tab it matches and in no other, unless the
//! user put it in one themselves. What matches none stays where it was, so
//! nothing in the inbox can disappear.

use crate::db::{pages::Labeled, saved_searches::validate_query, Db};
use crate::errors::SiftError;
use crate::search::found::Search;
use crate::search::query::{Node, Pred};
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
    .map_err(db_error)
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
#[derive(Debug, Default, Clone)]
pub struct Condition {
    pub sql: String,
    pub values: Vec<Value>,
}

impl Condition {
    pub(crate) fn extend(&mut self, more: Condition) {
        self.sql.push_str(&more.sql);
        self.values.extend(more.values);
    }
}

/// Writes a condition. `search`: it is for many rows, so what an index knows is
/// looked up once for all of them.
#[derive(Default)]
struct Writer<'a> {
    out: Condition,
    search: Option<&'a Search<'a>>,
}

impl Writer<'_> {
    /// A conversation that has one of the messages a search finds, asked without
    /// a look at the messages. `false` when that can't be told.
    fn at_once(&mut self, node: &Node) -> anyhow::Result<bool> {
        let Some(search) = self.search else {
            return Ok(false);
        };
        if let Node::Pred(Pred::Label(name)) = node {
            self.out.sql.push_str(
                "EXISTS (SELECT 1 FROM thread_labels l WHERE l.account_id=t.account_id AND l.thread_id=t.id \
                 AND (l.account_id, l.label_id) IN (SELECT account_id, id FROM labels \
                   WHERE name COLLATE NOCASE = ? OR id COLLATE NOCASE = ?))",
            );
            let name = Value::Text(name.clone());
            self.out.values.extend([name.clone(), name]);
            return Ok(true);
        }
        let Some(list) = search.exactly(node)? else {
            return Ok(false);
        };
        self.out.sql.push_str(&format!(
            "EXISTS (SELECT 1 FROM fts_rows f WHERE f.account_id=t.account_id AND f.thread_id=t.id \
             AND sift_found({list}, f.id))"
        ));
        Ok(true)
    }

    fn search(&mut self, query: &str) -> anyhow::Result<()> {
        let Some(node) = query::parse(query).ast else {
            self.out.sql.push('0');
            return Ok(());
        };
        if self.at_once(&node)? {
            return Ok(());
        }
        let compiled = match self.search {
            Some(search) => compile::compile_with(&node, &search.lists),
            None => compile::compile(&node),
        };
        self.out.sql.push_str(
            "EXISTS (SELECT 1 FROM messages m WHERE m.account_id=t.account_id \
             AND m.thread_id=t.id AND (",
        );
        self.out.sql.push_str(&compiled.sql);
        self.out.sql.push_str("))");
        self.out.values.extend(local::values(&compiled));
        Ok(())
    }

    /// Whether `tab` fits. `by_hand`: there are tabs the user can put a
    /// conversation in, and then no search takes it out of there again.
    fn fits(&mut self, tab: &Tab, by_hand: bool) -> anyhow::Result<()> {
        if tab.words.is_some() {
            self.out.sql.push_str(sorting::IN_TAB);
            self.out.values.push(Value::Text(tab.id.clone()));
        } else if by_hand {
            self.out.sql.push('(');
            self.search(&tab.query)?;
            self.out.sql.push_str(" AND NOT ");
            self.out.sql.push_str(sorting::PUT_BY_USER);
            self.out.sql.push(')');
        } else {
            self.search(&tab.query)?;
        }
        Ok(())
    }

    /// What was written. What it looks up is there by then.
    fn done(self) -> anyhow::Result<Condition> {
        if let Some(search) = self.search {
            search.load()?;
        }
        Ok(self.out)
    }
}

fn any_in_words(tabs: &[Tab]) -> bool {
    tabs.iter().any(|t| t.words.is_some())
}

/// What a list shows: ` AND …` for one tab, or for everything in none of them.
pub(crate) fn condition(
    tabs: &[Tab],
    shown: Option<&str>,
    search: Option<&Search>,
) -> anyhow::Result<Condition> {
    let mut writer = Writer {
        search,
        ..Default::default()
    };
    let by_hand = any_in_words(tabs);
    for tab in tabs {
        if shown == Some(&tab.id) {
            writer.out.sql.push_str(" AND ");
            writer.fits(tab, by_hand)?;
            return writer.done();
        }
        writer.out.sql.push_str(" AND NOT ");
        writer.fits(tab, by_hand)?;
    }
    if shown.is_some_and(|id| id != REST) {
        // A tab that is gone has nothing in it.
        writer.out.sql.push_str(" AND 0");
    }
    writer.done()
}

/// The labels whose conversations are in a tab, when it is a search for one.
pub(crate) fn labels(
    c: &Connection,
    accounts: &[String],
    tab: &Tab,
) -> anyhow::Result<Option<Vec<Labeled>>> {
    let Some(Node::Pred(Pred::Label(name))) = query::parse(&tab.query).ast else {
        return Ok(None);
    };
    let mut s = c.prepare_cached(
        "SELECT account_id, id FROM labels WHERE name COLLATE NOCASE = ?1 OR id COLLATE NOCASE = ?1",
    )?;
    let all = s.query_map([name], |r| {
        Ok(Labeled {
            account: r.get(0)?,
            label: r.get(1)?,
            away: 0,
        })
    })?;
    let mut all: Vec<Labeled> = all.collect::<rusqlite::Result<_>>()?;
    all.retain(|l| accounts.contains(&l.account));
    // Two in one account could both be on a conversation.
    let mut accounts: Vec<&str> = all.iter().map(|l| l.account.as_str()).collect();
    accounts.sort_unstable();
    let twice = accounts.windows(2).any(|w| w[0] == w[1]);
    Ok((!all.is_empty() && !twice).then_some(all))
}

/// Up to so many messages it is quicker to look at each than to go down the
/// inbox until a page is full, or through everything unread.
const FEW: usize = 6_000;

/// Where to look for what is in a tab, when it can only be a few conversations:
/// a query for their accounts and ids.
pub(crate) fn start(found: &Search, tab: &Tab) -> anyhow::Result<Option<Condition>> {
    if tab.words.is_some() {
        return Ok(Some(Condition {
            sql: "SELECT account_id, thread_id FROM sorted WHERE tab_id=?".into(),
            values: vec![Value::Text(tab.id.clone())],
        }));
    }
    let Some(node) = query::parse(&tab.query).ast else {
        return Ok(None);
    };
    let Some(ids) = found.up_to(FEW, &node)? else {
        return Ok(None);
    };
    Ok(Some(Condition {
        sql: "SELECT DISTINCT f.account_id, f.thread_id FROM json_each(?) i \
              CROSS JOIN fts_rows f ON f.id=i.value"
            .into(),
        values: vec![Value::Text(serde_json::to_string(&ids)?)],
    }))
}

/// Where to look for everything unread that is in any of these tabs, when that
/// can only be a few conversations.
fn unread_start(found: &Search, tabs: &[Tab]) -> anyhow::Result<Option<Condition>> {
    let mut all = Condition::default();
    for tab in tabs {
        let one = match query::parse(&tab.query).ast {
            Some(Node::Pred(Pred::Label(name))) if tab.words.is_none() => Condition {
                sql: "SELECT DISTINCT l.account_id, l.thread_id FROM labels n \
                      CROSS JOIN thread_labels l ON l.account_id=n.account_id AND l.label_id=n.id \
                      WHERE (n.name COLLATE NOCASE = ? OR n.id COLLATE NOCASE = ?) \
                        AND l.away=0 AND l.unread=1"
                    .into(),
                values: vec![Value::Text(name.clone()), Value::Text(name)],
            },
            _ => match start(found, tab)? {
                Some(one) => one,
                None => return Ok(None),
            },
        };
        if !all.sql.is_empty() {
            all.sql.push_str(" UNION ");
        }
        all.extend(one);
    }
    Ok((!tabs.is_empty()).then_some(all))
}

/// How much is unread in the inbox: in each tab, by its place among them, and
/// in what is left of each part of the split inbox, by its name.
pub(crate) fn unread(
    c: &Connection,
    tabs: &[Tab],
    accounts: &[String],
) -> anyhow::Result<(BTreeMap<usize, i64>, BTreeMap<String, i64>)> {
    let found = Search::new(c);
    let start = unread_start(&found, tabs)?;
    let place = placed(tabs, "NULL", Some(&found))?;
    let accounts = accounts.iter().cloned().map(Value::Text);
    let which = format!(
        "t.account_id IN ({}) AND {} AND t.unread_count>0",
        vec!["?"; accounts.len()].join(","),
        Db::inbox_condition()
    );
    // Without the tabs that takes no more than an index. What is in one is
    // counted by itself and taken away.
    let all =
        format!("SELECT NULL, t.split, count(*) FROM threads t WHERE {which} GROUP BY t.split");
    let (sql, mut values) = if tabs.is_empty() {
        (all, vec![])
    } else {
        let (from, start) = match start {
            Some(start) => (
                format!(
                    "({}) s CROSS JOIN threads t ON t.account_id=s.account_id AND t.id=s.thread_id",
                    start.sql
                ),
                start.values,
            ),
            None => ("threads t".to_string(), vec![]),
        };
        let sql = format!(
            "WITH placed AS MATERIALIZED (SELECT {} AS place, t.split AS split FROM {from} WHERE {which})
             SELECT place, split, count(*) FROM placed WHERE place IS NOT NULL GROUP BY place, split
             UNION ALL {all}",
            place.sql
        );
        let accounts = accounts.clone().collect();
        (sql, [place.values, start, accounts].concat())
    };
    values.extend(accounts);
    let (mut each, mut left) = (BTreeMap::new(), BTreeMap::new());
    let mut s = c.prepare(&sql)?;
    let mut rows = s.query(rusqlite::params_from_iter(values))?;
    while let Some(r) = rows.next()? {
        let (place, split, n): (Option<u32>, String, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
        if let Some(place) = place {
            *each.entry(place as usize).or_default() += n;
        }
        *left.entry(split).or_default() += if place.is_some() { -n } else { n };
    }
    Ok((each, left))
}

/// ` AND …` for what is in no tab that stands before this one. One that is new
/// comes last.
pub(crate) fn left_for(tabs: &[Tab], id: &str) -> anyhow::Result<Condition> {
    let at = tabs.iter().position(|t| t.id == id).unwrap_or(tabs.len());
    let mut writer = Writer::default();
    for tab in &tabs[..at] {
        writer.out.sql.push_str(" AND NOT ");
        writer.fits(tab, true)?;
    }
    writer.done()
}

/// The tab of a row, or `otherwise` (a column) when it is in none.
pub(crate) fn placed(
    tabs: &[Tab],
    otherwise: &str,
    search: Option<&Search>,
) -> anyhow::Result<Condition> {
    let mut writer = Writer {
        search,
        ..Default::default()
    };
    if tabs.is_empty() {
        writer.out.sql.push_str(otherwise);
        return writer.done();
    }
    let by_hand = any_in_words(tabs);
    writer.out.sql.push_str("CASE");
    for (index, tab) in tabs.iter().enumerate() {
        writer.out.sql.push_str(" WHEN ");
        writer.fits(tab, by_hand)?;
        // The number, not the id: an id is text that came from outside.
        writer.out.sql.push_str(&format!(" THEN {index}"));
    }
    let otherwise = format!(" ELSE {otherwise} END");
    writer.out.sql.push_str(&otherwise);
    writer.done()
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
    let place = placed(tabs, "NULL", None).map_err(db_error)?;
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
        .map_err(db_error)?;
    Ok(at.and_then(|at| tabs.get(at as usize)))
}

/// How many conversations in the inbox a search for a tab would match, while
/// it is being written.
pub async fn count(db: &Db, account_ids: &[String], query: &str) -> Result<i64, SiftError> {
    validate_query(query).map_err(|e| SiftError::app("tab_invalid", e, false))?;
    if account_ids.is_empty() {
        return Ok(0);
    }
    let (accounts, query) = (account_ids.to_vec(), query.to_string());
    db.read(move |c| {
        let search = Search::new(c);
        let mut writer = Writer {
            search: Some(&search),
            ..Default::default()
        };
        writer.search(&query)?;
        let condition = writer.done()?;
        let holes = vec!["?"; accounts.len()].join(",");
        let sql = format!(
            "SELECT count(*) FROM threads t WHERE t.account_id IN ({holes}) AND {} AND {}",
            Db::inbox_condition(),
            condition.sql
        );
        let values = accounts.into_iter().map(Value::Text);
        let values = rusqlite::params_from_iter(values.chain(condition.values));
        Ok(c.query_row(&sql, values, |r| r.get(0))?)
    })
    .await
    .map_err(db_error)
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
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
        let shown = condition(&tabs, Some("1"), None).unwrap();
        assert!(!shown.sql.contains("1=1"));
        assert_eq!(shown.sql.matches('?').count(), shown.values.len());
        let tabs = [tabs[0].clone(), in_words("' OR 1=1", "B", "' OR 1=1")];
        for all in [
            condition(&tabs, None, None).unwrap(),
            placed(&tabs, "t.split", None).unwrap(),
        ] {
            assert!(!all.sql.contains("1=1"));
            assert_eq!(all.sql.matches('?').count(), all.values.len());
        }
        assert!(condition(&tabs, Some("gone"), None)
            .unwrap()
            .sql
            .ends_with(" AND 0"));
    }
}
