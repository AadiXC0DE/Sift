//! Which messages say a word, for a search that asks that again and again.
//!
//! A full-text index names all messages with a word in two milliseconds. To
//! have SQLite keep such a list and look things up in it takes five times as
//! long, and a search needs the same list in several statements. So the ids are
//! kept here, one bit each, and statements ask `sift_found(list, id)`.
//!
//! The next page, the next tab and the numbers on the tabs ask for the same
//! words again. So the last lists are kept until an index changes.

use super::compile::{self, Compiled};
use super::local::values;
use super::query::{Node, Pred};
use anyhow::{Context, Result};
use rusqlite::functions::FunctionFlags;
use rusqlite::{params_from_iter, Connection};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

thread_local! {
    /// The lists of the search that runs on this thread. A closure of `Db::read`
    /// stays on one, and SQLite calls back on the same.
    static LISTS: RefCell<Vec<Arc<Bits>>> = const { RefCell::new(Vec::new()) };
}

/// The lists of the last searches. One is 12 KB with 100,000 messages.
static KEPT: Mutex<Kept> = Mutex::new(Kept {
    state: None,
    lists: Vec::new(),
});
const KEEP: usize = 64;

struct Kept {
    state: Option<State>,
    lists: Vec<(Compiled, Arc<Bits>)>,
}

/// Which database, and what each full-text index says about itself. That record
/// counts its writes, so nothing gets into an index or out of it without
/// changing it.
#[derive(Clone, PartialEq)]
struct State(String, [Vec<u8>; 3]);

impl State {
    /// `None` where nothing can be kept: a transaction may be undone.
    fn of(conn: &Connection) -> rusqlite::Result<Option<State>> {
        let Some(path) = conn
            .path()
            .filter(|p| !p.is_empty() && conn.is_autocommit())
        else {
            return Ok(None);
        };
        let of = |index| {
            let sql = format!("SELECT block FROM {index}_data WHERE id=10");
            conn.prepare_cached(&sql)?.query_row([], |r| r.get(0))
        };
        let indexes = [of("messages_fts")?, of("names_fts")?, of("attachment_fts")?];
        Ok(Some(State(path.to_string(), indexes)))
    }

    fn list(&self, ids: &Compiled) -> Option<Arc<Bits>> {
        let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let same = |(known, _): &&(Compiled, _)| known == ids;
        (kept.state.as_ref() == Some(self))
            .then(|| kept.lists.iter().find(same).map(|(_, bits)| bits.clone()))
            .flatten()
    }

    fn keep(&self, ids: &Compiled, bits: &Arc<Bits>) {
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if kept.state.as_ref() != Some(self) {
            kept.state = Some(self.clone());
            kept.lists.clear();
        }
        if kept.lists.len() >= KEEP {
            kept.lists.remove(0);
        }
        kept.lists.push((ids.clone(), bits.clone()));
    }
}

/// A set of small numbers.
#[derive(Debug, Clone, Default, PartialEq)]
struct Bits(Vec<u64>);

impl Bits {
    fn put(&mut self, id: i64) {
        let Ok(id) = usize::try_from(id) else { return };
        if self.0.len() <= id / 64 {
            self.0.resize(id / 64 + 1, 0);
        }
        self.0[id / 64] |= 1 << (id % 64);
    }

    fn has(&self, id: i64) -> bool {
        let id = usize::try_from(id).unwrap_or(usize::MAX);
        self.0
            .get(id / 64)
            .is_some_and(|w| w & (1 << (id % 64)) != 0)
    }

    fn len(&self) -> usize {
        self.0.iter().map(|w| w.count_ones() as usize).sum()
    }

    fn and(mut self, other: &Bits) -> Bits {
        self.0.truncate(other.0.len());
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a &= b);
        self
    }

    fn or(mut self, other: &Bits) -> Bits {
        if self.0.len() < other.0.len() {
            self.0.resize(other.0.len(), 0);
        }
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a |= b);
        self
    }

    fn ids(&self) -> Vec<usize> {
        let word = |(at, word): (usize, &u64)| {
            let word = *word;
            (0..64)
                .filter(move |bit| word & (1 << bit) != 0)
                .map(move |bit| at * 64 + bit)
        };
        self.0.iter().enumerate().flat_map(word).collect()
    }
}

pub(crate) fn register(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "sift_found",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DIRECTONLY,
        |args| {
            let (list, id): (u32, Option<i64>) = (args.get(0)?, args.get(1)?);
            let has =
                |id| LISTS.with_borrow(|all| all.get(list as usize).is_some_and(|l| l.has(id)));
            Ok(id.is_some_and(has))
        },
    )
}

/// The lists that the statements of one search ask for, each once: the query for
/// it, or `None` for one that was made of others.
#[derive(Debug, Clone, Default)]
pub struct Lists(Arc<Mutex<Vec<Option<Compiled>>>>);

impl Lists {
    /// The number of a list, given the query for its ids.
    pub(super) fn number(&self, ids: Compiled) -> usize {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.iter()
            .position(|known| known.as_ref() == Some(&ids))
            .unwrap_or_else(|| {
                all.push(Some(ids));
                all.len() - 1
            })
    }
}

/// One search on one connection.
pub(crate) struct Search<'c> {
    conn: &'c Connection,
    pub lists: Lists,
}

/// Up to here it is quicker to look at every message that has the words than to
/// read back from the newest one until a page is full.
const FEW: usize = 1_500;
/// The same when more is asked of them, such as a star: then most of what is
/// read on the way back doesn't count.
const FEW_OF_MANY: usize = 12_000;

impl<'c> Search<'c> {
    pub fn new(conn: &'c Connection) -> Self {
        LISTS.with_borrow_mut(Vec::clear);
        Self {
            conn,
            lists: Lists::default(),
        }
    }

    /// Look up what statements that were written since need.
    pub fn load(&self) -> Result<()> {
        let wanted = self.lists.0.lock().unwrap_or_else(|e| e.into_inner());
        let wanted = &wanted[LISTS.with_borrow(Vec::len)..];
        if wanted.is_empty() {
            return Ok(());
        }
        // Read before the lists: one that is newer than this isn't found again.
        let state = State::of(self.conn)?;
        for ids in wanted.iter().flatten() {
            let bits = match state.as_ref().and_then(|state| state.list(ids)) {
                Some(bits) => bits,
                None => {
                    let bits = Arc::new(self.look_up(ids)?);
                    if let Some(state) = &state {
                        state.keep(ids, &bits);
                    }
                    bits
                }
            };
            LISTS.with_borrow_mut(|all| all.push(bits));
        }
        Ok(())
    }

    fn look_up(&self, ids: &Compiled) -> Result<Bits> {
        let mut statement = self
            .conn
            .prepare_cached(&ids.sql)
            .context("prepare the messages with a word")?;
        let mut rows = statement.query(params_from_iter(values(ids)))?;
        let mut bits = Bits::default();
        while let Some(row) = rows.next()? {
            bits.put(row.get(0)?);
        }
        Ok(bits)
    }

    /// The ids of the few messages a search can find, and maybe some more.
    /// `None` when there are many, or when no index knows.
    pub fn few(&self, node: &Node) -> Result<Option<Vec<usize>>> {
        let limit = if only_words(node) { FEW } else { FEW_OF_MANY };
        self.up_to(limit, node)
    }

    /// The same with a limit of its own.
    pub fn up_to(&self, limit: usize, node: &Node) -> Result<Option<Vec<usize>>> {
        // Asks for the same lists as the conditions do.
        compile::compile_with(node, &self.lists);
        self.load()?;
        let Some(bits) = self.at_most(node)? else {
            return Ok(None);
        };
        Ok((bits.len() <= limit).then(|| bits.ids()))
    }

    /// A list of exactly the messages a node matches, when it is made of words
    /// and names only. Then it says so for a conversation too, without a look at
    /// its messages.
    pub fn exactly(&self, node: &Node) -> Result<Option<usize>> {
        if !only_words(node) {
            return Ok(None);
        }
        compile::compile_with(node, &self.lists);
        self.load()?;
        let Some(bits) = self.at_most(node)? else {
            return Ok(None);
        };
        LISTS.with_borrow_mut(|all| all.push(Arc::new(bits)));
        let mut lists = self.lists.0.lock().unwrap_or_else(|e| e.into_inner());
        lists.push(None);
        Ok(Some(lists.len() - 1))
    }

    /// A set that has every message the node can match.
    fn at_most(&self, node: &Node) -> Result<Option<Bits>> {
        Ok(match node {
            Node::And(items) => {
                let mut all: Option<Bits> = None;
                for item in items {
                    if let Some(one) = self.at_most(item)? {
                        all = Some(match all {
                            Some(before) => before.and(&one),
                            None => one,
                        });
                    }
                }
                all
            }
            Node::Or(items) => {
                let mut all = Bits::default();
                for item in items {
                    let Some(one) = self.at_most(item)? else {
                        return Ok(None);
                    };
                    all = all.or(&one);
                }
                Some(all)
            }
            Node::Never => Some(Bits::default()),
            Node::Not(_) => None,
            Node::Pred(Pred::Label(name)) => {
                let ids = compile::label_ids(name, FEW_OF_MANY + 1);
                let mut statement = self.conn.prepare_cached(&ids.sql)?;
                let found = statement.query_map(params_from_iter(values(&ids)), |r| r.get(0))?;
                let mut bits = Bits::default();
                for id in found {
                    bits.put(id?);
                }
                (bits.len() <= FEW_OF_MANY).then_some(bits)
            }
            Node::Term(_) | Node::Phrase(_) | Node::Pred(_) => {
                let Some(lists) = compile::lists_of(node) else {
                    return Ok(None);
                };
                let numbers = lists.into_iter().map(|ids| self.lists.number(ids));
                LISTS.with_borrow(|all| {
                    let bits =
                        numbers.map(|n| all.get(n).map(|b| Bits::clone(b)).unwrap_or_default());
                    bits.reduce(|a, b| a.or(&b))
                })
            }
        })
    }
}

impl Drop for Search<'_> {
    fn drop(&mut self) {
        LISTS.with_borrow_mut(Vec::clear);
    }
}

/// Whether a search is nothing but words and names.
fn only_words(node: &Node) -> bool {
    match node {
        Node::And(items) | Node::Or(items) => items.iter().all(only_words),
        node => compile::lists_of(node).is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_of_numbers() {
        let of = |ids: &[i64]| {
            let mut bits = Bits::default();
            ids.iter().for_each(|id| bits.put(*id));
            bits
        };
        let a = of(&[1, 63, 64, 500]);
        assert!(a.has(64) && !a.has(65) && !a.has(-1) && !a.has(i64::MAX));
        assert_eq!((a.len(), a.ids()), (4, vec![1, 63, 64, 500]));
        assert_eq!(a.clone().and(&of(&[63, 65])).ids(), [63]);
        assert_eq!(of(&[2]).or(&a).ids(), [1, 2, 63, 64, 500]);
        assert_eq!(of(&[2, 900]).or(&a).len(), 6);
    }
}
