//! How fast Sift is with a large mailbox.
//!
//! `just bench-100k` fills an empty folder of its own under `target/` with
//! 100,000 made-up messages, once, and measures what the app does all day on a
//! copy of it: lists, counts, opening, archiving, searching, new mail, and what
//! runs when nothing happens. It calls the functions the commands call. Nobody's
//! mail is touched and nothing is sent anywhere.
//!
//! `-- --messages 20000` takes another size, `-- --fresh` fills the folder anew,
//! `-- --only searches` measures one part, and `-- --slow 5` prints every
//! statement that takes longer than 5 ms.

#[path = "../tests/support/mailbox.rs"]
mod mailbox;

use mailbox::Writer;
use sift::actions::{apply_gesture, undo_gesture};
use sift::ai::config::{AiConfig, Provider as Ai};
use sift::ai::providers::chatgpt::Session;
use sift::app_state::AppState;
use sift::db::{now_ms, Db, SCHEMA_VERSION};
use sift::dto::{ActionKind, GestureTarget, InboxSplit, ThreadRow, ThreadsQuery, View};
use sift::dto::{MailRule, RuleAction, RuleCondition};
use sift::provider::{DbSink, NewMail, SyncSink};
use sift::runtime::RuntimeHost;
use sift::tabs::{self, Tab};
use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// How often each thing is done. Before that, a few times for the caches.
const TIMES: usize = 40;
const WARM: usize = 3;

struct Line {
    what: String,
    p50: f64,
    p95: f64,
    budget: Option<f64>,
}

struct Report(Vec<Line>);

impl Report {
    fn heading(&mut self, text: &str) {
        println!("\n{text}");
    }

    /// Do it over and over, with another number each time.
    async fn time<F, Fut>(&mut self, what: &str, budget: Option<f64>, run: F)
    where
        F: Fn(usize) -> Fut,
        Fut: Future<Output = ()>,
    {
        self.time_after(what, budget, async || {}, run).await;
    }

    /// The same with something before each that isn't measured.
    async fn time_after<F, Fut>(
        &mut self,
        what: &str,
        budget: Option<f64>,
        before: impl AsyncFn(),
        run: F,
    ) where
        F: Fn(usize) -> Fut,
        Fut: Future<Output = ()>,
    {
        let mut took = Vec::with_capacity(TIMES);
        for n in 0..WARM + TIMES {
            before().await;
            let start = Instant::now();
            run(n).await;
            if n >= WARM {
                took.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        self.add(what, budget, took);
    }

    fn add(&mut self, what: &str, budget: Option<f64>, mut took: Vec<f64>) {
        took.sort_by(f64::total_cmp);
        let at = |p: f64| took[((took.len() as f64 * p).ceil() as usize).clamp(1, took.len()) - 1];
        let line = Line {
            what: what.into(),
            p50: at(0.5),
            p95: at(0.95),
            budget,
        };
        println!(
            "  {:<44} {:>8.2} {:>8.2} ms {}",
            line.what,
            line.p50,
            line.p95,
            match budget {
                Some(b) if line.p95 > b => format!("over {b}"),
                Some(b) => format!("of {b}"),
                None => String::new(),
            }
        );
        self.0.push(line);
    }

    /// The table for `docs/perf.md`.
    fn table(&self) {
        println!("\n| What | p50 | p95 | Budget |\n| --- | --- | --- | --- |");
        for l in &self.0 {
            let budget = l.budget.map_or("–".into(), |b| format!("{b} ms"));
            let p95 = match l.budget {
                Some(b) if l.p95 > b => format!("**{:.1} ms**", l.p95),
                _ => format!("{:.1} ms", l.p95),
            };
            println!("| {} | {:.1} ms | {p95} | {budget} |", l.what, l.p50);
        }
    }
}

fn option(name: &str) -> Option<String> {
    let mut args = std::env::args().skip_while(|a| a != name);
    args.next()?;
    Some(args.next().unwrap_or_default())
}

/// Print the statements that take long, once each.
fn print_slow(db: &Db, ms: u64) {
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    static LIMIT: AtomicU64 = AtomicU64::new(0);
    static SEEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    LIMIT.store(ms, Ordering::Relaxed);
    let mut all: Vec<_> = (0..db.pool().max_size())
        .map(|_| db.pool().get().unwrap())
        .collect();
    for connection in &mut all {
        let print = |event: TraceEvent<'_>| {
            if let TraceEvent::Profile(statement, took) = event {
                let sql = statement.sql().to_string();
                if took.as_millis() as u64 >= LIMIT.load(Ordering::Relaxed)
                    && SEEN.lock().unwrap().insert(sql.clone())
                {
                    println!("    {took:?}: {sql}");
                }
            }
        };
        let profile = TraceEventCodes::SQLITE_TRACE_PROFILE;
        connection.trace_v2(profile, Some(print)).unwrap();
    }
}

/// The filled folder. It is ours: it lies in the build folder and has a name
/// that says what is in it.
async fn filled(messages: usize) -> PathBuf {
    let name = format!("mailbox-{messages}-{}-{SCHEMA_VERSION}", mailbox::VERSION);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let finished = dir.join("finished");
    if finished.exists() && option("--fresh").is_none() {
        return dir;
    }
    let _ = std::fs::remove_dir_all(&dir);
    println!("Filling {} with {messages} messages.", dir.display());
    let start = Instant::now();
    let db = Db::open(&dir).unwrap();
    mailbox::fill(&db, messages, true, |done| {
        if done % 10_000 == 0 {
            println!("  {done} after {} s", start.elapsed().as_secs());
        }
    })
    .await;
    db.write_manual(|c| Ok(c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?))
        .await
        .unwrap();
    std::fs::write(finished, "").unwrap();
    dir
}

fn quiet_host() -> RuntimeHost {
    RuntimeHost {
        emit: Arc::new(|_, _| {}),
        notify_os: Arc::new(|_| true),
        focused: Arc::new(|| false),
        notifications_available: Arc::new(|| true),
        badge: Arc::new(|_| {}),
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

/// What the command returns for one page of a list.
async fn page(state: &AppState, q: ThreadsQuery, tab: Option<&str>) -> Vec<ThreadRow> {
    let mut page = state
        .db
        .threads_query_in(q, tab.map(str::to_string))
        .await
        .unwrap();
    sift::faces::mark(&state.db, &mut page.rows).await;
    page.rows
}

/// The cursor of the page so many pages further down.
async fn cursor(state: &AppState, q: &ThreadsQuery, pages: usize) -> Option<String> {
    let mut q = q.clone();
    for _ in 0..pages {
        let page = state.db.threads_query(q.clone()).await.unwrap();
        q.cursor = Some(page.next_cursor?);
    }
    q.cursor
}

async fn set_up(state: &AppState, accounts: &[String]) {
    let db = &state.db;
    let search = |id: &str, query: &str| Tab {
        id: id.into(),
        name: id.into(),
        query: query.into(),
        ..Default::default()
    };
    let words = Tab {
        words: Some("Anybody who writes about money".into()),
        ..search("money", "")
    };
    let tabs = vec![
        search("northwind", "from:northwind.example"),
        search("invoices", "subject:invoice"),
        words,
        search("travel", "label:Travel"),
    ];
    let mut config = AiConfig {
        provider: Some(Ai::Local),
        model: "none".into(),
        // Nothing answers there, and with nothing new nothing is asked.
        base_url: "http://127.0.0.1:9".into(),
        prepare_inbox: true,
        prepare_since: now_ms(),
        follow_ups: false,
        promises: true,
        learn: true,
        ..Default::default()
    };
    config.agree();
    config.agree_to_sort(now_ms());
    config.agree_to_rules();
    config.save(db).await.unwrap();
    tabs::save(db, tabs).await.unwrap();
    db.settings_set(serde_json::json!({ "splitInbox": true }))
        .await
        .unwrap();
    for account in accounts {
        for (n, field, value) in [
            (0, "from", "railways.example"),
            (1, "subject", "invoice"),
            (2, "from", "news@"),
            (3, "subject", "terracotta"),
            (4, "from", "maya"),
        ] {
            let rule = MailRule {
                id: format!("bench-{n}"),
                account_id: account.clone(),
                name: format!("Rule {n}"),
                enabled: true,
                match_mode: "all".into(),
                conditions: vec![RuleCondition::new(field, "contains", value)],
                actions: vec![RuleAction {
                    kind: "addLabel".into(),
                    label_id: Some(format!("Label_{n}")),
                    value: None,
                }],
                ..Default::default()
            };
            db.rule_upsert(rule, None).await.unwrap();
        }
    }
    mailbox::work_on(db, "money").await;
}

async fn lists(state: &AppState, accounts: &[String], report: &mut Report) {
    report.heading("Lists: a page of 100 conversations");
    let all = |view: View| query(accounts, view);
    let budget = Some(3.0);
    let views = [
        ("Inbox", View::Inbox),
        ("All Mail", View::AllMail),
        ("Archive", View::Archive),
        ("Sent", View::Sent),
        ("Starred", View::Starred),
        ("Trash", View::Trash),
        (
            "A label",
            View::Label {
                label_id: "Label_3".into(),
            },
        ),
    ];
    for (name, view) in views {
        let q = all(view);
        report
            .time(name, budget, |_| async {
                assert!(!page(state, q.clone(), None).await.is_empty());
            })
            .await;
    }
    let mut deep = all(View::Inbox);
    deep.cursor = cursor(state, &deep, 20).await;
    report
        .time("Inbox, 20 pages down", budget, |_| async {
            page(state, deep.clone(), None).await;
        })
        .await;
    let mut unread = all(View::Inbox);
    unread.unread_only = true;
    report
        .time("Inbox, unread only", budget, |_| async {
            page(state, unread.clone(), None).await;
        })
        .await;
    for (name, split) in [
        ("Tab: People", InboxSplit::People),
        ("Tab: Notifications", InboxSplit::Notifications),
        ("Tab: Newsletters", InboxSplit::Newsletters),
    ] {
        let mut q = all(View::Inbox);
        q.split = Some(split);
        report
            .time(name, budget, |_| async {
                assert!(!page(state, q.clone(), None).await.is_empty());
            })
            .await;
    }
    for (name, tab) in [
        ("Tab: from:northwind.example", "northwind"),
        ("Tab: subject:invoice", "invoices"),
        ("Tab in words", "money"),
        ("Tab: label:Travel", "travel"),
        ("Tab: everything else", "rest"),
    ] {
        report
            .time(name, budget, |_| async {
                let rows = page(state, all(View::Inbox), Some(tab)).await;
                assert!(!rows.is_empty(), "{tab}");
            })
            .await;
    }
    let news = async || text_arrives(state).await;
    report
        .time_after("The first tab after new mail", budget, news, |_| async {
            page(state, all(View::Inbox), Some("rest")).await;
        })
        .await;
}

async fn counts(state: &AppState, accounts: &[String], report: &mut Report) {
    report.heading("Counts");
    let db = &state.db;
    report
        .time("Tabs", Some(10.0), |_| async {
            db.split_counts(accounts).await.unwrap();
        })
        .await;
    let news = async || text_arrives(state).await;
    report
        .time_after("Tabs, after new mail", Some(10.0), news, |_| async {
            db.split_counts(accounts).await.unwrap();
        })
        .await;
    report
        .time("Sidebar, three accounts", Some(10.0), |_| async {
            for account in accounts {
                db.labels_with_counts(account).await.unwrap();
            }
        })
        .await;
    report
        .time("The number on the icon", Some(10.0), |_| async {
            db.unread_inbox_count(accounts, &[]).await.unwrap();
        })
        .await;
    report
        .time("For you", Some(10.0), |_| async {
            sift::commands::prepared::list(db, accounts).await.unwrap();
        })
        .await;
    report
        .time("At hand", Some(10.0), |_| async {
            sift::at_hand::cards::codes(db, accounts).await.unwrap();
        })
        .await;
}

async fn reading(state: &AppState, accounts: &[String], report: &mut Report) {
    report.heading("Opening and archiving");
    let mut rows = Vec::new();
    let mut q = query(accounts, View::Inbox);
    q.cursor = cursor(state, &q, 3).await;
    rows.extend(page(state, q, None).await);
    let rows = &rows;
    report
        .time("Open a stored conversation", Some(20.0), |n| async move {
            let row = &rows[n * 2];
            let (account, thread) = (row.account_id.clone(), row.id.clone());
            let detail = sift::commands::threads::thread_detail(state, account, thread)
                .await
                .unwrap();
            let last = &detail.messages.last().unwrap().id;
            let body = sift::commands::threads::message_body_for(state, &row.account_id, last)
                .await
                .unwrap();
            assert_eq!(body.state, "ready");
        })
        .await;
    let target = |n: usize| {
        vec![GestureTarget {
            account_id: rows[n].account_id.clone(),
            thread_id: rows[n].id.clone(),
        }]
    };
    let gesture = |n: usize| format!("bench-{n}");
    report
        .time("Archive", Some(10.0), |n| async move {
            apply_gesture(&state.db, &gesture(n), &target(n), &ActionKind::Archive)
                .await
                .unwrap();
        })
        .await;
    report
        .time("Undo", Some(10.0), |n| async move {
            undo_gesture(&state.db, &gesture(n)).await.unwrap();
        })
        .await;
}

/// A text arrives, so what was looked up before is looked up again.
async fn text_arrives(state: &AppState) {
    let sql = "UPDATE messages_fts SET body=body WHERE rowid=(SELECT max(id) FROM fts_rows)";
    let changed = state.db.write(|c| Ok(c.execute(sql, [])?)).await.unwrap();
    assert_eq!(changed, 1);
}

async fn searches(state: &AppState, accounts: &[String], report: &mut Report) {
    report.heading("Searches: the first page, and the third");
    for (name, text) in [
        ("One word", "meeting"),
        ("A rare word", "terracotta"),
        ("Two words", "meeting budget"),
        ("A sender", "from:maya"),
        ("A phrase", "\"quarterly report\""),
        ("Typing: me", "me"),
        ("Typing: meet", "meet"),
        ("No match", "zzyzx"),
        ("With files", "has:attachment"),
        ("Before a day", "before:2024-01-01"),
        ("A word in a file", "blueprint"),
        (
            "A sender, a word, unread",
            "from:northwind.example invoice is:unread",
        ),
        ("A label and a word", "label:Travel meeting"),
        ("Not a word", "from:maya -meeting"),
    ] {
        let first = query(accounts, View::Search { q: text.into() });
        let news = async || text_arrives(state).await;
        report
            .time_after(name, Some(30.0), news, |_| async {
                let rows = page(state, first.clone(), None).await;
                assert_eq!(rows.is_empty(), text == "zzyzx", "{text}");
            })
            .await;
        let third = cursor(state, &first, 2).await;
        if third.is_some() {
            let mut later = first.clone();
            later.cursor = third;
            let what = format!("{name}, third page");
            report
                .time_after(&what, Some(30.0), news, |_| async {
                    page(state, later.clone(), None).await;
                })
                .await;
        }
    }
}

async fn arriving(state: &AppState, accounts: &[String], report: &mut Report) {
    report.heading("One new message, with everything that looks at it");
    let sink = DbSink::new(state.db.clone());
    let host = quiet_host();
    let mut writer = Writer::new(accounts.to_vec(), 2);
    let mut uid = 10_000_000;
    let (mut stored, mut ruled, mut told) = (vec![], vec![], vec![]);
    for n in 0..WARM + TIMES {
        let mail = writer.write(now_ms() + n as i64, 0.0);
        let (account, id) = (mail.meta.account_id.clone(), mail.meta.id.clone());
        let mut times = [0.0; 3];
        let mut start = Instant::now();
        let mut lap = |at: usize| {
            times[at] = start.elapsed().as_secs_f64() * 1000.0;
            start = Instant::now();
        };
        mailbox::store_headers(&sink, &account, &[&mail], &mut uid).await;
        mailbox::store_texts(&sink, &account, &[&mail]).await;
        lap(0);
        sift::rules::process_queue(&state.db, &account, false)
            .await
            .unwrap();
        lap(1);
        let new = [NewMail {
            account_id: account.clone(),
            thread_id: mail.meta.thread_id.clone(),
            message_id: id,
            from: String::new(),
            subject: String::new(),
        }];
        let changed = [(account.clone(), mail.meta.thread_id.clone())];
        let began = now_ms();
        sift::runtime::on_partial_synced(state, &host, &account, &changed, &new, began).await;
        lap(2);
        if n >= WARM {
            stored.push(times[0]);
            ruled.push(times[1]);
            told.push(times[2]);
        }
    }
    let all = (0..TIMES).map(|i| stored[i] + ruled[i] + told[i]).collect();
    report.add("Store it, read it for codes and dates", None, stored);
    report.add("Five rules", None, ruled);
    report.add("Tab, notification, icon", None, told);
    report.add("All of it", Some(50.0), all);
}

/// Everything that wakes up by itself, when there is nothing for it to do.
async fn idle(state: &AppState, accounts: &[String], report: &mut Report) {
    report.heading("When nothing happens: one look each");
    // What the test just brought is dealt with.
    let mut config = AiConfig::load(&state.db).await.unwrap();
    config.prepare_since = now_ms() + 3_600_000;
    config.sort_since = config.prepare_since;
    config.save(&state.db).await.unwrap();
    state
        .db
        .write(|c| Ok(c.execute_batch("DELETE FROM outbox_ops; DELETE FROM rule_asks;")?))
        .await
        .unwrap();
    let (db, session) = (&state.db, &Session::default());
    let sink = DbSink::new(db.clone());
    let sink = &sink;
    // With how often it looks in a minute.
    let mut load = 0.0;
    macro_rules! look {
        ($what:expr, $often:expr, $run:expr) => {
            report
                .time($what, None, |_| async {
                    let _ = $run;
                })
                .await;
            load += report.0.last().unwrap().p50 * $often as f64;
        };
    }
    look!("Prepare replies", 1, prepared(state, session).await);
    look!(
        "Sort into tabs",
        1,
        sift::sorting::step(state, session).await.unwrap()
    );
    look!(
        "Promises",
        1,
        sift::promises::step(state, session).await.unwrap()
    );
    look!(
        "Lessons",
        1,
        sift::lessons::step(state, session).await.unwrap()
    );
    look!(
        "Follow-ups",
        1,
        sift::follow_ups::after_a_long_wait(db, accounts)
            .await
            .unwrap()
    );
    look!(
        "Rules in words",
        1,
        sift::rules::words::step(state, session).await.unwrap()
    );
    look!("Rules, three accounts", 12, {
        for a in accounts {
            sift::rules::process_queue(db, a, false).await.unwrap();
        }
    });
    look!("Texts to download, three accounts", 3, {
        for a in accounts {
            let since = now_ms() - 730 * 86_400_000;
            sink.next_bodies_to_fetch(a, 20, since).await.unwrap();
        }
    });
    look!("Outbox, three accounts", 1, {
        for a in accounts {
            db.outbox_claim(a).await.unwrap();
            db.outbox_next_deadline(Some(a.clone()), 0).await.unwrap();
        }
    });
    look!(
        "Reminders and snoozes",
        1,
        sift::scheduler::next_deadline(db, now_ms()).await.unwrap()
    );
    look!("Older mail read for facts", 1, {
        for a in accounts {
            sift::at_hand::store::read_older(db, a, (i64::MAX, String::new()), 20)
                .await
                .unwrap();
        }
    });
    let percent = load / 60_000.0 * 100.0;
    println!("  Together {load:.1} ms of every minute, {percent:.3} % of one core.");
}

async fn prepared(state: &AppState, session: &Session) {
    sift::prepared::step(state, session).await.unwrap();
}

#[tokio::main]
async fn main() {
    let messages = option("--messages").map_or(100_000, |n| n.parse().expect("a number"));
    let filled = filled(messages).await;
    // A folder of its own for this run, so that every run finds the same.
    let work = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    std::fs::copy(filled.join("sift.db"), work.path().join("sift.db")).unwrap();
    let db = Db::open(work.path()).unwrap();
    let size = std::fs::metadata(work.path().join("sift.db"))
        .unwrap()
        .len()
        >> 20;
    let (threads, inbox): (i64, i64) = db
        .read(|c| {
            let sql = "SELECT count(*), sum(in_inbox) FROM threads";
            Ok(c.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?)))?)
        })
        .await
        .unwrap();
    println!(
        "{messages} messages, {threads} conversations, {inbox} of them in the inbox, {size} MB. {} {}, {} threads.",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(0, |n| n.get()),
    );
    let accounts: Vec<String> = db
        .accounts_list()
        .await
        .unwrap()
        .into_iter()
        .map(|a| a.id)
        .collect();
    let state = AppState::new(db, work.path().to_path_buf());
    set_up(&state, &accounts).await;

    let mut report = Report(vec![]);
    println!("\n  {:<44} {:>8} {:>8}", "", "p50", "p95");
    if let Some(ms) = option("--slow") {
        print_slow(&state.db, ms.parse().expect("milliseconds"));
    }
    let only = option("--only");
    macro_rules! part {
        ($($name:ident),*) => {
            $(if only.as_deref().is_none_or(|o| o == stringify!($name)) {
                $name(&state, &accounts, &mut report).await;
            })*
        };
    }
    part!(lists, counts, reading, searches, arriving, idle);
    report.table();
}
