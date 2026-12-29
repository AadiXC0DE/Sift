//! Keeps lists, counts and searches from reading the whole mailbox.
//!
//! What is counted is work and not time: the steps SQLite takes for one page.
//! They are the same on every computer and don't depend on what else it does.
//! With 12,000 messages a query that reads all of them takes more than a hundred
//! thousand steps, and a page of 100 rows that follows an index some ten
//! thousand. When this
//! fails, look at `EXPLAIN QUERY PLAN` for the query, and at `just bench-100k`
//! for what it means in milliseconds.

#[path = "support/mailbox.rs"]
#[allow(dead_code)] // The benchmark uses the rest.
mod mailbox;

use sift::actions::{apply_gesture, undo_gesture};
use sift::db::{now_ms, Db};
use sift::dto::{ActionKind, GestureTarget, InboxSplit, ThreadsQuery, View};
use sift::provider::DbSink;
use sift::tabs::{self, Tab};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const MESSAGES: usize = 12_000;
/// The counter is asked every so many steps.
const EVERY: u64 = 50;

struct Work {
    db: Db,
    steps: Arc<AtomicU64>,
    over: std::sync::Mutex<Vec<String>>,
}

impl Work {
    fn new(db: Db) -> Self {
        let steps = Arc::new(AtomicU64::new(0));
        // Every connection there is counts into the same number.
        let mut all: Vec<_> = (0..db.pool().max_size())
            .map(|_| db.pool().get().unwrap())
            .collect();
        for connection in &mut all {
            let steps = steps.clone();
            let count = move || {
                steps.fetch_add(EVERY, Ordering::Relaxed);
                false
            };
            connection
                .progress_handler(EVERY as i32, Some(count))
                .unwrap();
        }
        drop(all);
        Self {
            db,
            steps,
            over: Default::default(),
        }
    }

    async fn at_most<T>(&self, limit: u64, what: &str, run: impl Future<Output = T>) -> T {
        self.steps.store(0, Ordering::Relaxed);
        let out = run.await;
        let steps = self.steps.load(Ordering::Relaxed);
        println!("{what}: {steps} steps of {limit}");
        if steps > limit {
            let line = format!("{what} took {steps} steps, more than {limit}");
            self.over.lock().unwrap().push(line);
        }
        out
    }
}

fn query(accounts: &[String], view: View) -> ThreadsQuery {
    ThreadsQuery {
        account_ids: accounts.to_vec(),
        view,
        cursor: None,
        limit: 100,
        unread_only: false,
        has_attachment: false,
        split: None,
    }
}

#[tokio::test]
async fn a_page_costs_the_same_however_much_mail_there_is() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let accounts = mailbox::fill(&db, MESSAGES, false, |_| {}).await;
    let search = |id: &str, query: &str| Tab {
        id: id.into(),
        name: id.into(),
        query: query.into(),
        ..Default::default()
    };
    let own = vec![
        search("one", "from:northwind.example"),
        search("two", "subject:terracotta"),
        search("three", "label:Travel"),
    ];
    tabs::save(&db, own).await.unwrap();
    let work = Work::new(db);
    let db = &work.db;

    let label = |id: &str| View::Label {
        label_id: id.into(),
    };
    for (name, view) in [
        ("Inbox", View::Inbox),
        ("All Mail", View::AllMail),
        ("Archive", View::Archive),
        ("Sent", View::Sent),
        ("Drafts", View::Drafts),
        ("Starred", View::Starred),
        ("Trash", View::Trash),
        ("Spam", View::Spam),
        ("a label", label("Label_3")),
        ("a label nobody has", label("Label_99")),
    ] {
        let mut q = query(&accounts, view);
        let page = db.threads_query(q.clone());
        let first = work.at_most(20_000, name, page).await.unwrap();
        q.cursor = first.next_cursor;
        if q.cursor.is_some() {
            let what = format!("{name}, second page");
            let page = db.threads_query(q);
            work.at_most(20_000, &what, page).await.unwrap();
        }
    }
    for split in [
        InboxSplit::People,
        InboxSplit::Notifications,
        InboxSplit::Newsletters,
    ] {
        let mut q = query(&accounts, View::Inbox);
        q.split = Some(split);
        let what = format!("tab {split:?}");
        let page = db.threads_query(q);
        work.at_most(40_000, &what, page).await.unwrap();
    }
    for tab in ["one", "two", "three"] {
        let page = db.threads_query_in(query(&accounts, View::Inbox), Some(tab.into()));
        work.at_most(40_000, &format!("own tab {tab}"), page)
            .await
            .unwrap();
    }

    for text in [
        "meeting",
        "terracotta",
        "meeting budget",
        "from:maya",
        "from:maya.chen",
        "\"quarterly report\"",
        "me",
        "zzyzx",
        "has:attachment",
        "before:2024-01-01",
        "label:Travel meeting",
        "from:northwind.example invoice is:unread",
    ] {
        let q = query(&accounts, View::Search { q: text.into() });
        let what = format!("search {text}");
        work.at_most(60_000, &what, db.threads_query(q))
            .await
            .unwrap();
    }

    for account in &accounts {
        let counts = db.labels_with_counts(account);
        work.at_most(5_000, "numbers in the sidebar", counts)
            .await
            .unwrap();
    }
    let counts = db.split_counts(&accounts);
    work.at_most(60_000, "numbers on the tabs", counts)
        .await
        .unwrap();
    let count = db.unread_inbox_count(&accounts, &[]);
    work.at_most(1_000, "number on the icon", count)
        .await
        .unwrap();

    let sink = DbSink::new(db.clone());
    let mut writer = mailbox::Writer::new(accounts.clone(), 2);
    let mut uid = 10_000_000;
    for n in 0..5 {
        let mail = writer.write(now_ms() + n, 0.0);
        let account = mail.meta.account_id.clone();
        let new = [&mail];
        let store = async {
            mailbox::store_headers(&sink, &account, &new, &mut uid).await;
            mailbox::store_texts(&sink, &account, &new).await;
        };
        work.at_most(5_000, "a new message", store).await;
    }
    let inbox = db.threads_query(query(&accounts, View::Inbox)).await;
    let row = &inbox.unwrap().rows[3];
    let target = [GestureTarget {
        account_id: row.account_id.clone(),
        thread_id: row.id.clone(),
    }];
    let archive = apply_gesture(db, "one", &target, &ActionKind::Archive);
    work.at_most(5_000, "archiving", archive).await.unwrap();
    let undo = undo_gesture(db, "one");
    work.at_most(5_000, "taking it back", undo).await.unwrap();

    let over = work.over.lock().unwrap();
    assert!(over.is_empty(), "{}", over.join("\n"));
}
