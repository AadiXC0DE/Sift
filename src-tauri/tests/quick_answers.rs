//! Lists, counts and searches take short cuts: tables kept by triggers, lists
//! of messages kept in memory, two ways through the mailbox. Here each of them
//! is compared with the slow answer.

#[path = "support/mailbox.rs"]
#[allow(dead_code)] // The benchmark uses the rest.
mod mailbox;

use mailbox::Writer;
use rusqlite::{params_from_iter, types::Value};
use sift::actions::{apply_gesture, undo_gesture};
use sift::db::{now_ms, Db};
use sift::dto::{ActionKind, GestureTarget, MessageRef, ThreadsQuery, View};
use sift::provider::DbSink;
use sift::search::{compile, query};
use sift::tabs::{self, Tab};
use std::collections::BTreeSet;

/// More than a search looks at one by one, so that both ways are taken.
const MESSAGES: usize = 3_000;
const REST: &str = "rest";

type Key = (String, String);

fn page(accounts: &[String], view: View) -> ThreadsQuery {
    ThreadsQuery {
        account_ids: accounts.to_vec(),
        view,
        cursor: None,
        limit: 173,
        unread_only: false,
        has_attachment: false,
        split: None,
    }
}

/// All pages of a list, in its order.
async fn all(db: &Db, accounts: &[String], view: View, tab: Option<&str>) -> Vec<Key> {
    let mut q = page(accounts, view);
    let mut out = Vec::new();
    loop {
        let page = db.threads_query_in(q.clone(), tab.map(str::to_string));
        let page = page.await.unwrap();
        out.extend(page.rows.into_iter().map(|r| (r.account_id, r.id)));
        q.cursor = page.next_cursor;
        if q.cursor.is_none() {
            return out;
        }
    }
}

/// What a search finds when every message is looked at for itself.
async fn slowly(db: &Db, accounts: &[String], text: &str, trash: Option<bool>) -> Vec<Key> {
    let node = query::parse(text).ast;
    let hidden = trash.unwrap_or_else(|| compile::default_mailbox_scope(node.as_ref()));
    let scope = compile::Scope {
        node: node.as_ref(),
        accounts,
        exclude_trash_and_junk: hidden,
        start: None,
        lists: None,
    };
    rows(
        db,
        compile::candidate_query(&scope, None, i64::MAX).unwrap(),
    )
    .await
}

async fn rows(db: &Db, q: compile::Compiled) -> Vec<Key> {
    db.read(move |c| {
        let mut s = c.prepare(&q.sql)?;
        let values = q.params.into_iter().map(|p| match p {
            compile::Param::Text(text) => Value::Text(text),
            compile::Param::Int(n) => Value::Integer(n),
        });
        let rows = s.query_map(params_from_iter(values), |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .unwrap()
}

async fn select(db: &Db, sql: &str) -> Vec<Key> {
    let sql = sql.to_string();
    rows(
        db,
        compile::Compiled {
            sql,
            params: vec![],
        },
    )
    .await
}

const SEARCHES: [&str; 20] = [
    "meeting",
    "terracotta",
    "meeting budget",
    "from:maya",
    "from:northwind.example",
    "to:maya",
    "subject:invoice",
    "\"quarterly report\"",
    "me",
    "a",
    "example",
    "zzyzx",
    "has:attachment",
    "before:2024-01-01",
    "label:Travel",
    "label:Travel meeting",
    "is:unread from:maya",
    "from:maya -meeting",
    "-example",
    "in:trash example",
];

#[tokio::test]
async fn quick_searches_and_tabs_find_what_the_slow_way_finds() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let accounts = mailbox::fill(&db, MESSAGES, false, |_| {}).await;
    let some = &accounts[..2];
    for text in SEARCHES {
        let view = || View::Search { q: text.into() };
        for accounts in [&accounts[..], some] {
            let slow = slowly(&db, accounts, text, None).await;
            assert_eq!(all(&db, accounts, view(), None).await, slow, "{text}");
        }
        // Again, with what was kept from before.
        let slow = slowly(&db, &accounts, text, None).await;
        assert_eq!(all(&db, &accounts, view(), None).await, slow, "{text}");
    }

    let of = |id: &str, query: &str| Tab {
        id: id.into(),
        name: id.into(),
        query: query.into(),
        ..Default::default()
    };
    let words = Tab {
        words: Some("Money".into()),
        ..of("money", "")
    };
    for own in [
        vec![of("few", "subject:invoice"), of("label", "label:Travel")],
        vec![
            of("label", "label:Travel OR label:Work"),
            of("many", "example"),
        ],
        vec![of("label", "label:Travel"), words, of("not", "-from:maya")],
    ] {
        tabs::save(&db, own.clone()).await.unwrap();
        db.write(|c| Ok(c.execute("DELETE FROM prepared", [])?))
            .await
            .unwrap();
        if own.iter().any(|t| t.words.is_some()) {
            mailbox::work_on(&db, "money").await;
        }
        // The first tab that has a conversation keeps it.
        let inbox = all(&db, some, View::Inbox, None).await;
        let unread = select(
            &db,
            "SELECT account_id, id FROM threads WHERE unread_count>0",
        );
        let unread: BTreeSet<Key> = unread.await.into_iter().collect();
        let mut left = inbox.clone();
        let mut counts = std::collections::BTreeMap::new();
        for tab in &own {
            let has: BTreeSet<Key> = if tab.words.is_some() {
                let sql = "SELECT account_id, thread_id FROM sorted WHERE tab_id='money'";
                select(&db, sql).await.into_iter().collect()
            } else {
                let found = slowly(&db, some, &tab.query, Some(false)).await;
                found.into_iter().collect()
            };
            let (in_it, not): (Vec<Key>, Vec<Key>) =
                left.into_iter().partition(|key| has.contains(key));
            assert!(!in_it.is_empty(), "{}", tab.query);
            left = not;
            let shown = all(&db, some, View::Inbox, Some(&tab.id)).await;
            assert_eq!(shown, in_it, "{}", tab.query);
            let n = in_it.iter().filter(|key| unread.contains(key)).count() as i64;
            counts.extend((n > 0).then(|| (tab.id.clone(), n)));
        }
        assert_eq!(all(&db, some, View::Inbox, Some(REST)).await, left);
        let shown = db.split_counts(some).await.unwrap();
        assert_eq!(shown.tabs, counts);
        let rest = shown.people + shown.notifications + shown.newsletters;
        let n = left.iter().filter(|key| unread.contains(key)).count() as i64;
        assert_eq!(rest, n);
    }
}

/// What triggers keep, and what it is made of. Nothing may be in only one.
const DERIVED: [(&str, &str); 4] = [
    (
        "SELECT account_id, label_id || ' ' || thread_id || ' ' || at || ' ' || unread || ' ' || away FROM thread_labels",
        "SELECT DISTINCT t.account_id, l.value || ' ' || t.id || ' ' || t.last_message_at || ' ' || (t.unread_count>0) || ' ' || (t.in_trash OR t.in_spam)
         FROM threads t, json_each(t.label_ids) l",
    ),
    (
        "SELECT account_id, label_id || ' ' || total || ' ' || unread FROM label_counts WHERE total<>0",
        "SELECT account_id, label_id || ' ' || count(*) || ' ' || sum(unread) FROM thread_labels WHERE away=0 GROUP BY account_id, label_id",
    ),
    (
        "SELECT account_id, message_id || ' ' || thread_id FROM fts_rows",
        "SELECT account_id, id || ' ' || thread_id FROM messages",
    ),
    (
        "SELECT f.account_id, f.message_id FROM names_fts n JOIN fts_rows f ON f.id=n.rowid WHERE names_fts MATCH 'subject : \"budget\"'",
        "SELECT account_id, id FROM messages WHERE instr(lower(subject), 'budget')>0",
    ),
];

async fn nothing_differs(db: &Db, when: &str) {
    for (kept, made_of) in DERIVED {
        for (one, other) in [(kept, made_of), (made_of, kept)] {
            let only = format!("SELECT * FROM ({one}) EXCEPT SELECT * FROM ({other})");
            assert_eq!(select(db, &only).await, [], "{when}: {one}");
        }
    }
    let ids = |table| {
        format!("SELECT count(*), '' FROM {table}").replace("count(*)", "CAST(count(*) AS TEXT)")
    };
    assert_eq!(
        select(db, &ids("names_fts")).await,
        select(db, &ids("messages")).await,
        "{when}"
    );
}

#[tokio::test]
async fn what_triggers_keep_never_differs() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let accounts = mailbox::fill(&db, 600, false, |_| {}).await;
    nothing_differs(&db, "filled").await;

    let inbox = db
        .threads_query(page(&accounts, View::Inbox))
        .await
        .unwrap();
    let targets: Vec<GestureTarget> = (inbox.rows.iter().take(20))
        .map(|r| GestureTarget {
            account_id: r.account_id.clone(),
            thread_id: r.id.clone(),
        })
        .collect();
    for (id, kind) in [
        ("archive", ActionKind::Archive),
        ("trash", ActionKind::Trash),
        ("read", ActionKind::Read { on: true }),
    ] {
        apply_gesture(&db, id, &targets, &kind).await.unwrap();
        nothing_differs(&db, id).await;
    }
    undo_gesture(&db, "trash").await.unwrap();
    nothing_differs(&db, "taken back").await;

    // A sync stores a message again, with another subject and conversation.
    let sink = DbSink::new(db.clone());
    let mut mail = Writer::new(accounts.clone(), 5).write(now_ms(), 0.0);
    let mut uid = 1_000_000;
    let account = mail.meta.account_id.clone();
    for subject in ["Lunch", "The budget"] {
        mail.meta.subject = subject.into();
        mail.meta.thread_id = subject.to_lowercase();
        mailbox::store_headers(&sink, &account, &[&mail], &mut uid).await;
        nothing_differs(&db, subject).await;
    }
    db.messages_delete(
        &MessageRef::new(&account, &mail.meta.id),
        &mail.meta.thread_id,
    )
    .await
    .unwrap();
    nothing_differs(&db, "deleted").await;
    db.accounts_remove(&account).await.unwrap();
    nothing_differs(&db, "without an account").await;
    let left = format!("SELECT account_id, '' FROM thread_labels WHERE account_id='{account}'");
    assert_eq!(select(&db, &left).await, []);
}
