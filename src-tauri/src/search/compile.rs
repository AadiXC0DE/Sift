//! AST -> SQL (P7.1).
//!
//! Every predicate is compiled against the **same message row** `m`, so
//! `from:A has:attachment` can never be satisfied by one message of a thread
//! matching `from:A` and a different message carrying the attachment. The
//! caller wraps this fragment in a grouped candidate query that reduces the
//! matching messages to unique `(account_id, thread_id)` pairs ordered by the
//! newest matching message, so the LIMIT is applied after every filter
//! (account, mailbox, read state, labels, dates) instead of to a cut-down hit
//! list.

use super::found::Lists;
use super::query::{names_mailbox, Mailbox, Node, Pred};
use anyhow::Result;

/// One bound SQL parameter. Values are never interpolated into the SQL text.
#[derive(Debug, Clone, PartialEq)]
pub enum Param {
    Text(String),
    Int(i64),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Compiled {
    pub sql: String,
    pub params: Vec<Param>,
}

/// A query for the ids of messages in the full-text indexes.
type Ids = Compiled;

/// Where words are looked up as words. The names of recipients are only in
/// `names_fts`: this index has them as the JSON they are stored as.
const WORD_COLUMNS: &str = "{subject from_text body}";

/// The id of message `m` in the full-text indexes.
const FTS_ID: &str =
    "(SELECT f.id FROM fts_rows f WHERE f.account_id=m.account_id AND f.message_id=m.id)";

struct Builder {
    sql: String,
    params: Vec<Param>,
    /// Whether words may also be in an attached file.
    files: bool,
    /// Where to look words up. Without it each statement does that itself.
    lists: Option<Lists>,
}

impl Builder {
    fn new() -> Self {
        Self {
            sql: String::with_capacity(256),
            params: Vec::new(),
            files: true,
            lists: None,
        }
    }

    fn with(lists: Option<&Lists>) -> Self {
        Self {
            lists: lists.cloned(),
            ..Self::new()
        }
    }

    fn done(self) -> Compiled {
        Compiled {
            sql: self.sql,
            params: self.params,
        }
    }

    fn raw(&mut self, sql: &str) {
        self.sql.push_str(sql);
    }

    fn text(&mut self, value: impl Into<String>) {
        self.sql.push('?');
        self.params.push(Param::Text(value.into()));
    }

    fn int(&mut self, value: i64) {
        self.sql.push('?');
        self.params.push(Param::Int(value));
    }
}

/// Escape a value for an FTS5 string literal: the only escape inside a quoted
/// FTS string is a doubled double-quote. NUL bytes are dropped (they cannot
/// appear in a token and would truncate the C string in SQLite).
pub fn fts_quote(value: &str) -> String {
    let cleaned: String = value.chars().filter(|c| *c != '\0').collect();
    format!("\"{}\"", cleaned.replace('"', "\"\""))
}

/// FTS5 tokenizes punctuation away, so a token or phrase without a single
/// alphanumeric character can never match an index entry. Those fall back to a
/// literal substring comparison rather than producing a query FTS5 rejects.
fn fts_matchable(value: &str) -> bool {
    value.chars().any(char::is_alphanumeric)
}

/// A token that is a single FTS word may be prefix-matched, so a half-typed
/// word still finds the message. Anything else — `C++`, `100%`, `a@b.com` —
/// must be matched as an exact phrase: prefixing `C++` would become `c*` and
/// match every address ending in `.com`.
fn word_like(value: &str) -> bool {
    !value.is_empty() && value.chars().all(char::is_alphanumeric)
}

/// How a word or phrase is looked up in the full-text indexes. A partly typed
/// word is found by its start. The `*` belongs directly after the quotes.
fn fts_leaf(node: &Node) -> Option<String> {
    match node {
        Node::Term(token) if word_like(token) => Some(format!("{}*", fts_quote(token))),
        Node::Term(text) | Node::Phrase(text) if fts_matchable(text) => Some(fts_quote(text)),
        _ => None,
    }
}

/// What is found in names, addresses and subjects by any part of a word. That
/// index is made of three letters each, so it knows nothing shorter.
fn names_leaf(columns: &str, value: &str) -> Option<String> {
    (value.chars().count() >= 3).then(|| format!("{columns} : {}", fts_quote(value)))
}

/// Too short for `names_leaf`, and still a word: found by its start alone. In
/// the middle of words two letters are everywhere.
fn short_word(value: &str) -> bool {
    value.chars().count() < 3 && value.chars().all(|c| c.is_ascii_alphanumeric())
}

/// A full-text index and what it is asked for.
struct Lookup {
    index: Index,
    leaf: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Index {
    Words,
    Names,
    /// The text of attached files.
    Files,
}

impl Lookup {
    /// All messages it names.
    fn all(self) -> Ids {
        let sql = match self.index {
            Index::Words => "SELECT rowid AS id FROM messages_fts WHERE messages_fts MATCH ?",
            Index::Names => "SELECT rowid AS id FROM names_fts WHERE names_fts MATCH ?",
            Index::Files => {
                "SELECT f.id AS id FROM attachment_text x \
                 JOIN fts_rows f ON f.account_id=x.account_id AND f.message_id=x.message_id \
                 WHERE x.id IN (SELECT rowid FROM attachment_fts WHERE attachment_fts MATCH ?)"
            }
        };
        Compiled {
            sql: sql.into(),
            params: vec![Param::Text(self.leaf)],
        }
    }

    /// Whether it names message `m`. For a few messages that is less work than
    /// all it names.
    fn this_one(self, b: &mut Builder) {
        b.raw(&match self.index {
            Index::Words => format!("EXISTS (SELECT 1 FROM messages_fts WHERE rowid={FTS_ID} AND messages_fts MATCH "),
            Index::Names => format!("EXISTS (SELECT 1 FROM names_fts WHERE rowid={FTS_ID} AND names_fts MATCH "),
            Index::Files => "EXISTS (SELECT 1 FROM attachment_text x CROSS JOIN attachment_fts i ON i.rowid=x.id \
                 WHERE x.account_id=m.account_id AND x.message_id=m.id AND attachment_fts MATCH "
                .into(),
        });
        b.text(self.leaf);
        b.raw(")");
    }
}

/// Where a word or phrase is looked up.
fn lookups(node: &Node, value: &str) -> Vec<Lookup> {
    let words = fts_leaf(node).map(|leaf| Lookup {
        index: Index::Words,
        leaf: format!("{WORD_COLUMNS} : ({leaf})"),
    });
    let names = names_leaf("{subject sender recipients}", value).map(|leaf| Lookup {
        index: Index::Names,
        leaf,
    });
    let files = fts_leaf(node).map(|leaf| Lookup {
        index: Index::Files,
        leaf,
    });
    words.into_iter().chain(names).chain(files).collect()
}

/// The indexes together name every message this can match. Otherwise it is also
/// looked for where no index knows of it.
fn in_index(value: &str) -> bool {
    names_leaf("", value).is_some() || short_word(value)
}

/// The queries whose results together have every message that a word, a phrase
/// or a name matches. `None` for everything else.
pub(super) fn lists_of(node: &Node) -> Option<Vec<Ids>> {
    let lookups = match node {
        Node::Term(value) | Node::Phrase(value) if in_index(value) => lookups(node, value),
        Node::Pred(pred) => vec![name_lookup(pred)?],
        _ => return None,
    };
    Some(lookups.into_iter().map(Lookup::all).collect())
}

fn name_lookup(pred: &Pred) -> Option<Lookup> {
    let (column, value) = field(pred)?;
    let index = Index::Names;
    names_leaf(column, value).map(|leaf| Lookup { index, leaf })
}

/// Some of the messages with a label.
pub(super) fn label_ids(name: &str, limit: usize) -> Ids {
    let mut b = Builder::new();
    b.raw(
        "SELECT f.id AS id FROM labels l \
         CROSS JOIN message_labels ml ON ml.account_id=l.account_id AND ml.label_id=l.id \
         CROSS JOIN fts_rows f ON f.account_id=ml.account_id AND f.message_id=ml.message_id \
         WHERE l.name COLLATE NOCASE = ",
    );
    b.text(name);
    b.raw(" OR l.id COLLATE NOCASE = ");
    b.text(name);
    b.raw(" LIMIT ");
    b.int(limit as i64);
    b.done()
}

/// Message `m` is one that a lookup names.
fn one_of(b: &mut Builder, lookup: Lookup) {
    let Some(lists) = &b.lists else {
        return lookup.this_one(b);
    };
    let number = lists.number(lookup.all());
    b.raw(&format!("sift_found({number}, {FTS_ID})"));
}

/// Literal substring comparison over the message columns that can be reached
/// without the full-text index.
fn substring_any(b: &mut Builder, value: &str, include_to: bool) {
    b.raw("(instr(lower(m.subject), lower(");
    b.text(value.to_string());
    b.raw(
        "))>0 OR instr(lower(COALESCE(m.from_name,'') || ' ' || COALESCE(m.from_email,'')), lower(",
    );
    b.text(value.to_string());
    b.raw("))>0");
    if include_to {
        b.raw(" OR instr(lower(m.to_json), lower(");
        b.text(value.to_string());
        b.raw("))>0");
    }
    b.raw(")");
}

/// A word or a phrase, anywhere in a message or in its files.
fn compile_text(b: &mut Builder, node: &Node, value: &str) {
    let mut first = true;
    b.raw("(");
    for lookup in lookups(node, value) {
        if lookup.index == Index::Files && !b.files {
            continue;
        }
        b.raw(if first { "" } else { " OR " });
        one_of(b, lookup);
        first = false;
    }
    if !in_index(value) {
        b.raw(if first { "" } else { " OR " });
        substring_any(b, value, true);
    }
    b.raw(")");
}

/// The column of `names_fts` for a field, and what is searched for in it.
fn field(pred: &Pred) -> Option<(&'static str, &str)> {
    match pred {
        Pred::From(value) => Some(("{sender}", value)),
        Pred::To(value) => Some(("{recipients}", value)),
        Pred::Cc(value) => Some(("{copied}", value)),
        Pred::Subject(value) => Some(("{subject}", value)),
        _ => None,
    }
}

fn compile_pred(b: &mut Builder, pred: &Pred) {
    if let Some(lookup) = name_lookup(pred) {
        return one_of(b, lookup);
    }
    match pred {
        Pred::From(value) => {
            b.raw(
                "instr(lower(COALESCE(m.from_name,'') || ' ' || COALESCE(m.from_email,'')), lower(",
            );
            b.text(value.clone());
            b.raw("))>0");
        }
        Pred::To(value) => {
            b.raw("instr(lower(m.to_json), lower(");
            b.text(value.clone());
            b.raw("))>0");
        }
        Pred::Cc(value) => {
            b.raw("instr(lower(m.cc_json), lower(");
            b.text(value.clone());
            b.raw("))>0");
        }
        Pred::Subject(value) => {
            b.raw("instr(lower(m.subject), lower(");
            b.text(value.clone());
            b.raw("))>0");
        }
        Pred::Label(value) => {
            // Resolved against the account's own label table, so a user-visible
            // name (including a quoted hierarchical one) matches even when the
            // provider id differs. The id also works, for callers that already
            // hold one.
            b.raw(
                "EXISTS (SELECT 1 FROM message_labels ml JOIN labels l \
                 ON l.account_id=ml.account_id AND l.id=ml.label_id \
                 WHERE ml.account_id=m.account_id AND ml.message_id=m.id \
                 AND (l.name COLLATE NOCASE = ",
            );
            b.text(value.clone());
            b.raw(" OR l.id COLLATE NOCASE = ");
            b.text(value.clone());
            b.raw("))");
        }
        Pred::In(mailbox) => compile_mailbox(b, *mailbox),
        Pred::HasAttachment => b.raw("m.has_attachments=1"),
        Pred::IsUnread(unread) => {
            b.raw(if *unread {
                "m.is_unread=1"
            } else {
                "m.is_unread=0"
            });
        }
        Pred::IsStarred(on) => {
            b.raw(if *on {
                "m.is_starred=1"
            } else {
                "m.is_starred=0"
            });
        }
        Pred::IsMuted => b.raw(
            "EXISTS (SELECT 1 FROM mutes mu WHERE mu.account_id=m.account_id AND mu.thread_id=m.thread_id)",
        ),
        Pred::Before(ts) => {
            b.raw("m.internal_date < ");
            b.int(*ts);
        }
        Pred::After(ts) => {
            b.raw("m.internal_date >= ");
            b.int(*ts);
        }
    }
}

fn label_exists(b: &mut Builder, labels: &[&str]) {
    b.raw(
        "EXISTS (SELECT 1 FROM message_labels ml WHERE ml.account_id=m.account_id \
         AND ml.message_id=m.id AND ml.label_id IN (",
    );
    for (index, label) in labels.iter().enumerate() {
        if index > 0 {
            b.raw(",");
        }
        b.text((*label).to_string());
    }
    b.raw("))");
}

fn compile_mailbox(b: &mut Builder, mailbox: Mailbox) {
    match mailbox {
        Mailbox::Anywhere => b.raw("1=1"),
        Mailbox::Inbox => label_exists(b, &["INBOX"]),
        Mailbox::Sent => label_exists(b, &["SENT"]),
        Mailbox::Drafts => label_exists(b, &["DRAFT"]),
        Mailbox::Trash => label_exists(b, &["TRASH"]),
        Mailbox::Spam => label_exists(b, &["SPAM"]),
        Mailbox::Archive => {
            b.raw("NOT ");
            label_exists(b, &["INBOX"]);
            b.raw(" AND NOT ");
            label_exists(b, &["TRASH", "SPAM"]);
            b.raw(" AND NOT ");
            label_exists(b, &["DRAFT"]);
        }
    }
}

fn compile_node(b: &mut Builder, node: &Node) {
    match node {
        Node::And(items) => {
            if items.is_empty() {
                b.raw("1=1");
                return;
            }
            b.raw("(");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    b.raw(" AND ");
                }
                compile_node(b, item);
            }
            b.raw(")");
        }
        Node::Or(items) => {
            if items.is_empty() {
                b.raw("0");
                return;
            }
            b.raw("(");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    b.raw(" OR ");
                }
                compile_node(b, item);
            }
            b.raw(")");
        }
        Node::Not(inner) => {
            b.raw("NOT (");
            compile_node(b, inner);
            b.raw(")");
        }
        Node::Term(text) | Node::Phrase(text) => compile_text(b, node, text),
        Node::Never => b.raw("0"),
        Node::Pred(pred) => compile_pred(b, pred),
    }
}

/// Compile an AST into a SQL boolean expression over the alias `m`.
pub fn compile(node: &Node) -> Compiled {
    let mut b = Builder::new();
    compile_node(&mut b, node);
    b.done()
}

/// The same for a statement that runs within a `found::Search`.
pub(crate) fn compile_with(node: &Node, lists: &Lists) -> Compiled {
    let mut b = Builder::with(Some(lists));
    compile_node(&mut b, node);
    b.done()
}

/// Which messages a query is about: those of some accounts that match a search.
#[derive(Clone, Copy)]
pub struct Scope<'a> {
    pub node: Option<&'a Node>,
    pub accounts: &'a [String],
    pub exclude_trash_and_junk: bool,
    /// Look at these messages only, instead of at the whole mailbox: their ids
    /// in the full-text indexes, as JSON.
    pub start: Option<&'a str>,
    /// See `found`.
    pub lists: Option<&'a Lists>,
}

fn condition(b: &mut Builder, scope: &Scope) {
    if let Some(node) = scope.node {
        b.raw(" AND ");
        compile_node(b, node);
    }
    if scope.exclude_trash_and_junk {
        b.raw(" AND NOT ");
        label_exists(b, &["TRASH", "SPAM"]);
    }
}

/// The grouped candidate CTE: unique `(account_id, thread_id)` pairs with the
/// date of their newest matching message, after every filter.
fn matched_cte(b: &mut Builder, scope: &Scope) {
    b.raw(
        "WITH matched AS (SELECT m.account_id AS account_id, m.thread_id AS thread_id, \
         MAX(m.internal_date) AS matched_date FROM ",
    );
    if let Some(ids) = scope.start {
        b.raw("json_each(");
        b.text(ids);
        b.raw(
            ") s CROSS JOIN fts_rows f ON f.id=s.value \
             CROSS JOIN ",
        );
    }
    b.raw("messages m");
    if scope.start.is_some() {
        b.raw(" ON m.account_id=f.account_id AND m.id=f.message_id");
    }
    b.raw(" WHERE m.account_id IN (");
    for (index, account) in scope.accounts.iter().enumerate() {
        if index > 0 {
            b.raw(",");
        }
        b.text(account.clone());
    }
    b.raw(")");
    condition(b, scope);
    b.raw(" GROUP BY m.account_id, m.thread_id)");
}

/// `SELECT COUNT(*)` over the same candidate set, for a lazy saved-search
/// count. It never returns the rows themselves.
pub fn count_query(scope: &Scope) -> Result<Compiled> {
    if scope.accounts.is_empty() {
        anyhow::bail!("a count needs at least one account");
    }
    let mut b = Builder::with(scope.lists);
    matched_cte(&mut b, scope);
    b.raw(" SELECT COUNT(*) FROM matched");
    Ok(b.done())
}

/// The bounded, grouped candidate query for one search page.
///
/// * every filter (accounts, mailbox, read state, labels, dates) is applied to
///   `messages` **before** LIMIT;
/// * duplicates collapse to unique `(account_id, thread_id)` pairs in SQL,
///   ordered by the newest matching message;
/// * the keyset predicate uses the same tuple, in the same direction, as the
///   ORDER BY, so a page boundary can never skip or repeat a thread;
/// * there is no OFFSET.
pub fn candidate_query(
    scope: &Scope,
    cursor: Option<&(i64, String, String)>,
    limit: i64,
) -> Result<Compiled> {
    if scope.accounts.is_empty() {
        anyhow::bail!("search needs at least one account");
    }
    let mut b = Builder::with(scope.lists);
    matched_cte(&mut b, scope);
    b.raw(" SELECT account_id, thread_id, matched_date FROM matched");
    if let Some((date, account, thread)) = cursor {
        b.raw(" WHERE (matched_date, account_id, thread_id) < (");
        b.int(*date);
        b.raw(",");
        b.text(account.clone());
        b.raw(",");
        b.text(thread.clone());
        b.raw(")");
    }
    b.raw(" ORDER BY matched_date DESC, account_id DESC, thread_id DESC LIMIT ");
    b.int(limit);
    Ok(b.done())
}

/// The matching messages of one account from a moment back, newest first, for a
/// search that finds so many that a page is full long before the end. With
/// `later_pages`, what matched after that moment too was on an earlier page.
pub fn walk_query(scope: &Scope, account: &str, from: i64, later_page: bool) -> Compiled {
    let mut b = Builder::with(scope.lists);
    b.raw("SELECT m.thread_id, m.internal_date FROM messages m WHERE m.account_id=");
    b.text(account.to_string());
    b.raw(" AND m.internal_date<=");
    b.int(from);
    condition(&mut b, scope);
    if later_page {
        let mut newer = Builder::with(scope.lists);
        condition(&mut newer, scope);
        b.raw(
            " AND NOT EXISTS (SELECT 1 FROM messages n WHERE n.account_id=m.account_id \
             AND n.thread_id=m.thread_id AND n.internal_date>",
        );
        b.int(from);
        b.raw(&about(&newer.sql, "n"));
        b.params.extend(newer.params);
        b.raw(")");
    }
    b.raw(" ORDER BY m.internal_date DESC");
    b.done()
}

/// The same condition on a message with another name than `m`. All of the text is
/// written here: what the user typed is in the parameters.
fn about(sql: &str, name: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut before = ' ';
    let mut rest = sql.chars().peekable();
    while let Some(c) = rest.next() {
        let alone = !before.is_alphanumeric() && before != '_' && before != '.';
        if c == 'm' && alone && rest.peek() == Some(&'.') {
            out.push_str(name);
        } else {
            out.push(c);
        }
        before = c;
    }
    out
}

/// The words and phrases that a match can be about; an excluded one cannot.
fn wanted<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
    match node {
        Node::And(items) | Node::Or(items) => items.iter().for_each(|n| wanted(n, out)),
        Node::Term(_) | Node::Phrase(_) => out.push(node),
        Node::Not(_) | Node::Never | Node::Pred(_) => {}
    }
}

/// `(account_id, thread_id)` of some conversations.
type Threads = [(String, String)];

/// ` FROM` their messages `m`. `CROSS JOIN` starts with the few conversations:
/// asked with `IN`, SQLite goes through all messages instead.
fn from_messages_of(b: &mut Builder, threads: &Threads) {
    b.raw(" FROM (VALUES ");
    for (index, (account, thread)) in threads.iter().enumerate() {
        b.raw(if index > 0 { ",(" } else { "(" });
        b.text(account.clone());
        b.raw(",");
        b.text(thread.clone());
        b.raw(")");
    }
    b.raw(") v CROSS JOIN messages m ON m.account_id=v.column1 AND m.thread_id=v.column2");
}

/// Which of these conversations have a file that says one of the words.
pub fn with_file_query(node: &Node, threads: &Threads) -> Option<Compiled> {
    let mut words = Vec::new();
    wanted(node, &mut words);
    let leaves: Vec<String> = words.into_iter().filter_map(fts_leaf).collect();
    if leaves.is_empty() {
        return None;
    }
    let mut b = Builder::new();
    b.raw("SELECT DISTINCT m.account_id, m.thread_id");
    from_messages_of(&mut b, threads);
    b.raw(
        " CROSS JOIN attachment_text x ON x.account_id=m.account_id AND x.message_id=m.id \
         WHERE x.id IN (SELECT rowid FROM attachment_fts WHERE attachment_fts MATCH ",
    );
    b.text(leaves.join(" OR "));
    b.raw(")");
    Some(b.done())
}

/// Which of these conversations match by what their messages say, without a
/// look at the files.
pub fn without_files_query(
    node: &Node,
    threads: &Threads,
    no_trash: bool,
    lists: &Lists,
) -> Compiled {
    let mut b = Builder::with(Some(lists));
    b.files = false;
    b.raw("SELECT DISTINCT m.account_id, m.thread_id");
    from_messages_of(&mut b, threads);
    b.raw(" WHERE ");
    compile_node(&mut b, node);
    if no_trash {
        b.raw(" AND NOT ");
        label_exists(&mut b, &["TRASH", "SPAM"]);
    }
    b.done()
}

/// For each word of a search, the files in the matching messages of these
/// conversations that say it, newest message first.
pub fn file_queries(
    node: &Node,
    threads: &Threads,
    no_trash: bool,
    lists: &Lists,
) -> Vec<Compiled> {
    /// More words than this do not make the choice of a file any better.
    const WORDS: usize = 8;
    let mut words = Vec::new();
    wanted(node, &mut words);
    let leaves = words.into_iter().filter_map(fts_leaf).take(WORDS);
    leaves
        .map(|leaf| {
            let mut b = Builder::with(Some(lists));
            b.raw("SELECT m.account_id, m.thread_id, a.filename");
            from_messages_of(&mut b, threads);
            b.raw(
                " CROSS JOIN attachment_text x ON x.account_id=m.account_id AND x.message_id=m.id \
                 CROSS JOIN attachments a ON a.account_id=x.account_id AND a.id=x.attachment_id \
                 WHERE a.filename IS NOT NULL \
                 AND x.id IN (SELECT rowid FROM attachment_fts WHERE attachment_fts MATCH ",
            );
            b.text(leaf);
            b.raw(") AND ");
            compile_node(&mut b, node);
            if no_trash {
                b.raw(" AND NOT ");
                label_exists(&mut b, &["TRASH", "SPAM"]);
            }
            b.raw(" ORDER BY m.internal_date DESC, a.rowid");
            b.done()
        })
        .collect()
}

/// True when the query should keep the default "everything except Trash and
/// Junk" scope: an explicit `in:` replaces it.
pub fn default_mailbox_scope(node: Option<&Node>) -> bool {
    match node {
        Some(node) => !names_mailbox(node),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::query::parse;

    fn sql_of(q: &str) -> Compiled {
        let parsed = parse(q);
        compile(parsed.ast.as_ref().unwrap())
    }

    #[test]
    fn p7_t11_punctuation_tokens_skip_fts() {
        let compiled = sql_of("--");
        assert!(!compiled.sql.contains("MATCH"), "{}", compiled.sql);
        assert!(compiled.sql.contains("instr("));
    }

    #[test]
    fn p7_t12_every_predicate_is_bound() {
        let compiled = sql_of("from:a to:b cc:c subject:d label:e in:trash has:attachment is:unread before:2026-01-01");
        // No literal user text can appear in the SQL string.
        for needle in ["'a'", "'b'", "'c'", "'d'", "'e'", "2026-01-01"] {
            assert!(
                !compiled.sql.contains(needle),
                "{} in {}",
                needle,
                compiled.sql
            );
        }
        assert_eq!(compiled.sql.matches('?').count(), compiled.params.len());
    }

    #[test]
    fn p7_t13_fts_operators_and_metacharacters_are_quoted() {
        // `AND` is a word here, not the FTS operator: every text leaf is a
        // fully quoted FTS string, so nothing the user types can change the
        // shape of the expression.
        let compiled = sql_of(r#"hello AND world (c)"#);
        let expressions: Vec<&str> = compiled
            .params
            .iter()
            .filter_map(|p| match p {
                Param::Text(value) if value.starts_with('{') => Some(value.as_str()),
                _ => None,
            })
            .collect();
        // Each word as a word and, from three letters on, as a part of a name.
        assert_eq!(expressions.len(), 7, "{expressions:?}");
        for expected in [
            r#"{subject from_text body} : ("AND"*)"#,
            r#"{subject from_text body} : ("hello"*)"#,
            r#"{subject from_text body} : ("world"*)"#,
            r#"{subject from_text body} : ("c"*)"#,
        ] {
            assert!(expressions.contains(&expected), "{expected} missing");
        }
        assert!(!compiled.sql.contains("MATCH AND"), "{}", compiled.sql);
    }

    #[test]
    fn p7_t13b_punctuation_terms_are_never_prefix_matched() {
        // `C++` must not become the prefix `c*`: every address ending in
        // `.com` would match. It is an exact phrase plus a literal substring.
        let compiled = sql_of("C++");
        let Param::Text(expression) = compiled
            .params
            .iter()
            .find(|p| matches!(p, Param::Text(v) if v.starts_with('{')))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(expression, r#"{subject from_text body} : ("C++")"#);
        assert!(!expression.contains('*'));
        let names = Param::Text(r#"{subject sender recipients} : "C++""#.into());
        assert!(compiled.params.contains(&names));
    }

    #[test]
    fn p7_t14_candidate_query_puts_one_message_under_all_predicates() {
        let parsed = parse("from:a has:attachment");
        let accounts = vec!["a1".to_string()];
        let scope = Scope {
            node: parsed.ast.as_ref(),
            accounts: &accounts,
            exclude_trash_and_junk: true,
            start: None,
            lists: None,
        };
        let compiled = candidate_query(&scope, None, 51).unwrap();
        assert!(compiled.sql.contains("GROUP BY m.account_id, m.thread_id"));
        assert!(!compiled.sql.contains("HAVING"));
        assert!(compiled.sql.contains("m.has_attachments=1"));
        assert!(compiled.sql.contains("instr(lower(COALESCE(m.from_name"));
        assert!(!compiled.sql.contains("OFFSET"));
        // Both predicates live in the same WHERE over one alias.
        let where_at = compiled.sql.find("WHERE m.account_id IN").unwrap();
        let group_at = compiled.sql.find("GROUP BY").unwrap();
        assert!(compiled.sql[where_at..group_at].contains("has_attachments=1"));
        assert!(compiled.sql[where_at..group_at].contains("instr(lower(COALESCE(m.from_name"));
    }

    #[test]
    fn p7_t15_explicit_mailbox_replaces_the_default() {
        assert!(!default_mailbox_scope(parse("in:trash").ast.as_ref()));
        assert!(default_mailbox_scope(parse("from:a").ast.as_ref()));
        let parsed = parse("in:inbox");
        let scope = Scope {
            node: parsed.ast.as_ref(),
            accounts: &["a1".to_string()],
            exclude_trash_and_junk: default_mailbox_scope(parsed.ast.as_ref()),
            start: None,
            lists: None,
        };
        let compiled = candidate_query(&scope, None, 10).unwrap();
        assert!(!compiled.sql.contains("'TRASH','SPAM'"));
    }
}
