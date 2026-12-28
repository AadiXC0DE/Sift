//! What Sift has and what Gmail has are the same thing, in both directions.
//!
//! Every test goes the whole way: the fake server, the sync or the outbox, the
//! database, and what the app reads from it.
#[path = "support/mod.rs"]
mod support;

use sift::db::Db;
use sift::dto::{Draft, MessageRef, ThreadsQuery, View};
use sift::provider::imap::{conn::ImapPool, provider::GmailImapProvider};
use sift::provider::{Cursor, DbSink, NewMail, PartialOutcome, Provider};
use std::time::Duration;
use support::fake_imap::{FakeGmail, State};

struct Ctx {
    fake: FakeGmail,
    db: Db,
    account: String,
    provider: GmailImapProvider,
    dir: tempfile::TempDir,
}

fn pool(fake: &FakeGmail) -> ImapPool {
    ImapPool::new(
        "user@gmail.com".into(),
        "goodpassword0000".into(),
        "127.0.0.1".into(),
        fake.addr.port(),
        true,
    )
}

/// A signed-in account that has imported nothing yet.
async fn signed_in() -> Ctx {
    let fake = FakeGmail::start().await;
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db
        .new_account("user@gmail.com", None, None)
        .await
        .unwrap()
        .id;
    db.accounts_set_auth_kind(&account, "app_password")
        .await
        .unwrap();
    Ctx {
        provider: GmailImapProvider::new(account.clone(), pool(&fake), db.clone()),
        fake,
        db,
        account,
        dir,
    }
}

async fn synced() -> Ctx {
    let ctx = signed_in().await;
    ctx.import().await;
    ctx
}

fn hex(id: u64) -> String {
    format!("{id:x}")
}

impl Ctx {
    async fn import(&self) {
        let sink = DbSink::new(self.db.clone());
        self.provider
            .full_sync(&sink, Default::default())
            .await
            .unwrap();
    }

    /// One poll, as the runtime makes it.
    async fn poll(&self) -> PartialOutcome {
        let account = self.db.accounts_get(&self.account).await.unwrap().unwrap();
        let cursor = Cursor::parse(&account.history_id.unwrap_or_default());
        let sink = DbSink::new(self.db.clone());
        self.provider.partial_sync(&cursor, &sink).await.unwrap()
    }

    async fn tick(&self) -> Vec<NewMail> {
        match self.poll().await {
            PartialOutcome::Synced { new_inbox, .. } => new_inbox,
            PartialOutcome::NeedsFull => panic!("unexpected NeedsFull"),
        }
    }

    /// Queue a label change and let the outbox make it.
    async fn change(&self, id: u64, add: &[&str], remove: &[&str]) {
        let payload = serde_json::json!({"ids": [hex(id)], "add": add, "remove": remove});
        let op = self
            .db
            .outbox_enqueue(
                &self.account,
                "modify_labels",
                &payload.to_string(),
                None,
                0,
            )
            .await
            .unwrap();
        self.drain().await;
        let op = self.db.outbox_get(op).await.unwrap().unwrap();
        assert_eq!(op.state, "done", "{:?}", op.last_error);
    }

    async fn drain(&self) {
        while sift::outbox::drain_one(&self.db, &self.provider, &self.account, true)
            .await
            .unwrap()
        {}
    }

    /// A message that is alone in its conversation and has only the Inbox label.
    fn some_mail(&self) -> u64 {
        self.some_mails(1)[0]
    }

    /// The newest ones first.
    fn some_mails(&self, count: usize) -> Vec<u64> {
        let st = self.fake.state.lock().unwrap();
        let mut found: Vec<(u32, u64)> = (st.msgs.values())
            .filter(|m| m.labels == ["INBOX"] && m.flags == ["\\Seen"])
            .filter(|m| st.msgs.values().filter(|o| o.thrid == m.thrid).count() == 1)
            .filter_map(|m| Some((*m.folders.get("all")?, m.msgid)))
            .collect();
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.into_iter().take(count).map(|(_, id)| id).collect()
    }

    fn on_server<T>(&self, read: impl FnOnce(&State) -> T) -> T {
        read(&self.fake.state.lock().unwrap())
    }

    fn server_labels(&self, id: u64) -> Vec<String> {
        self.on_server(|st| st.msgs[&id].labels.clone())
    }

    async fn labels(&self, id: u64) -> Vec<String> {
        let message = MessageRef::new(&self.account, hex(id));
        let sink = DbSink::new(self.db.clone());
        let mut labels = sift::provider::SyncSink::message_labels(&sink, &message)
            .await
            .unwrap();
        labels.sort();
        labels
    }

    async fn has(&self, id: u64) -> bool {
        self.count(&format!(
            "SELECT count(*) FROM messages WHERE id='{}'",
            hex(id)
        ))
        .await
            == 1
    }

    async fn count(&self, sql: &str) -> i64 {
        let sql = sql.to_string();
        self.db
            .read(move |c| Ok(c.query_row(&sql, [], |r| r.get(0))?))
            .await
            .unwrap()
    }

    async fn run(&self, sql: &str) {
        let sql = sql.to_string();
        self.db
            .write(move |c| Ok(c.execute_batch(&sql)?))
            .await
            .unwrap();
    }

    /// The conversations in a label's view.
    async fn view(&self, label_id: &str) -> Vec<String> {
        let page = self
            .db
            .threads_query(ThreadsQuery {
                account_ids: vec![self.account.clone()],
                view: View::Label {
                    label_id: label_id.into(),
                },
                cursor: None,
                limit: 100,
                unread_only: false,
                has_attachment: false,
                split: None,
            })
            .await
            .unwrap();
        page.rows.into_iter().map(|r| r.id).collect()
    }

    async fn search(&self, query: &str) -> i64 {
        let parsed = sift::search::query::parse(query);
        sift::search::local::search_count(&self.db, std::slice::from_ref(&self.account), &parsed)
            .await
            .unwrap()
    }

    async fn label_names(&self) -> Vec<String> {
        let labels = self.db.labels_list(&self.account).await.unwrap();
        (labels.into_iter().filter(|l| l.kind == "user"))
            .map(|l| l.name)
            .collect()
    }

    async fn drafts(&self) -> Vec<Draft> {
        self.db
            .drafts_list(std::slice::from_ref(&self.account), None, 50)
            .await
            .unwrap()
            .drafts
    }

    async fn sync_drafts(&self) {
        self.tick().await;
        sift::outbox::sync_remote_drafts(&self.db, &self.provider, &self.account)
            .await
            .unwrap();
    }

    /// Everything Gmail has in these folders is here, and nothing else is.
    async fn assert_same_mail(&self) {
        for role in ["all", "trash", "junk", "drafts"] {
            let here: Vec<(i64, String)> = self.db.imap_uid_map(&self.account, role).await.unwrap();
            let mut there: Vec<(i64, String)> = self.on_server(|st| {
                (st.msgs.values())
                    .filter_map(|m| Some((*m.folders.get(role)? as i64, hex(m.msgid))))
                    .collect()
            });
            there.sort();
            assert_eq!(here, there, "{role}");
        }
        let there = self.on_server(|st| st.msgs.len()) as i64;
        assert_eq!(self.count("SELECT count(*) FROM messages").await, there);
    }
}

// -- mail that arrives while a sync runs -------------------------------------

#[tokio::test]
async fn mail_that_arrives_during_the_import_is_there_after_the_next_poll() {
    let ctx = signed_in().await;
    ctx.fake.before("UID FETCH", |st| {
        st.deliver("all", "Zoe", "Came in between", vec!["INBOX".into()], true);
    });
    ctx.import().await;
    let new = ctx.tick().await;
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].subject, "Came in between");
    ctx.assert_same_mail().await;
}

#[tokio::test]
async fn mail_and_changes_during_a_poll_are_there_after_the_next_one() {
    let ctx = synced().await;
    let read = ctx.some_mail();
    // Right after the poll asked for changes, while it is still in the folder.
    ctx.fake.before("UID FETCH 1:*", move |st| {
        st.before("EXAMINE", move |st| {
            st.deliver("all", "Zoe", "Came in between", vec!["INBOX".into()], true);
            st.touch(read, |m| m.flags.clear());
        });
    });
    let mut new = ctx.tick().await;
    new.extend(ctx.tick().await);
    assert_eq!(new.len(), 1, "announced once");
    assert!(ctx.labels(read).await.contains(&"UNREAD".to_string()));
    ctx.assert_same_mail().await;
}

#[tokio::test]
async fn mail_an_older_version_skipped_comes_back() {
    let ctx = synced().await;
    let lost = ctx.some_mails(3);
    for id in &lost {
        let message = MessageRef::new(&ctx.account, hex(*id));
        ctx.db.messages_delete(&message, &hex(*id)).await.unwrap();
        ctx.run(&format!(
            "DELETE FROM imap_uids WHERE message_id='{}'",
            hex(*id)
        ))
        .await;
    }
    let listings = || {
        ctx.fake
            .commands()
            .iter()
            .filter(|c| *c == "UID SEARCH ALL")
            .count()
    };
    let before = listings();
    ctx.tick().await;
    assert_eq!(listings(), before, "a quiet poll does not list the mailbox");
    for _ in 0..9 {
        ctx.tick().await;
    }
    ctx.assert_same_mail().await;
    assert!(ctx
        .fake
        .commands_with_prefix("UID FETCH")
        .iter()
        .all(|c| !c.contains("BODY.PEEK[]")));
}

/// A message that was deleted for good is on the server until the queue got
/// there. That is no lost mail.
#[tokio::test]
async fn a_queued_deletion_is_not_undone_by_the_repair() {
    let ctx = synced().await;
    let id = ctx.on_server(|st| {
        let mut all = st.msgs.values();
        all.find(|m| m.folders.contains_key("trash")).unwrap().msgid
    });
    let message = MessageRef::new(&ctx.account, hex(id));
    let thread = ctx.db.message_thread(&message).await.unwrap().unwrap();
    ctx.db.messages_delete(&message, &thread).await.unwrap();
    ctx.db
        .imap_forget_messages(&ctx.account, &[hex(id)])
        .await
        .unwrap();
    let payload = serde_json::json!({"messages": [{"id": hex(id)}]}).to_string();
    ctx.db
        .outbox_enqueue(&ctx.account, "delete", &payload, None, 0)
        .await
        .unwrap();
    for _ in 0..10 {
        ctx.tick().await;
    }
    assert!(!ctx.has(id).await);
    ctx.drain().await;
    ctx.tick().await;
    ctx.assert_same_mail().await;
}

// -- labels ------------------------------------------------------------------

const NAMES: [&str; 9] = [
    "Receipts",
    "Weekly Reports",
    "Clients/Acme",
    "Büro",
    "Kunden/Größe",
    "R&D",
    "the \"best\" one",
    "back\\slash",
    "🧾 Receipts",
];

#[tokio::test]
async fn a_label_set_in_gmail_is_in_its_view_its_count_and_the_search() {
    let ctx = synced().await;
    for name in ["Receipts", "Weekly Reports", "Büro", "🧾 Receipts"] {
        let there = ctx.on_server(|st| {
            let mut threads: Vec<String> = (st.msgs.values())
                .filter(|m| m.folders.contains_key("all") && m.labels.iter().any(|l| l == name))
                .map(|m| hex(m.thrid))
                .collect();
            threads.sort();
            threads.dedup();
            threads
        });
        assert!(!there.is_empty());
        let id = format!("imap:{name}");
        let mut here = ctx.view(&id).await;
        here.sort();
        assert_eq!(here, there, "{name}");
        assert!(ctx.search(&format!("label:\"{name}\"")).await > 0, "{name}");
    }
}

#[tokio::test]
async fn a_label_set_in_sift_has_the_same_name_in_gmail() {
    let ctx = synced().await;
    let id = ctx.some_mail();
    for name in NAMES {
        let label = format!("imap:{name}");
        ctx.change(id, &[&label], &[]).await;
        assert_eq!(ctx.server_labels(id), ["INBOX", name]);
        let same = |st: &State| st.user_labels.iter().filter(|l| *l == name).count();
        assert_eq!(ctx.on_server(same), 1);
        // And it comes back as the label that was set.
        ctx.tick().await;
        assert_eq!(ctx.labels(id).await, ["INBOX".to_string(), label.clone()]);
        assert!(ctx.view(&label).await.contains(&hex(id)), "{name}");

        ctx.change(id, &[], &[&label]).await;
        assert_eq!(ctx.server_labels(id), ["INBOX"]);
        ctx.tick().await;
        assert_eq!(ctx.labels(id).await, ["INBOX"]);
    }
    let made_up = |st: &State| st.user_labels.iter().any(|l| l.starts_with("imap:"));
    assert!(!ctx.on_server(made_up));
}

/// Taking a label off a message is no reason to make it.
#[tokio::test]
async fn removing_a_label_that_is_gone_does_not_bring_it_back() {
    let ctx = synced().await;
    let id = ctx.some_mail();
    ctx.change(id, &[], &["imap:Long gone"]).await;
    assert!(!ctx.on_server(|st| st.user_labels.contains(&"Long gone".to_string())));
}

#[tokio::test]
async fn labels_are_made_renamed_and_deleted_under_their_names() {
    let ctx = synced().await;
    let id = ctx.some_mail();
    for name in NAMES {
        let first = format!("Ordner {name}");
        let second = format!("{name} & mehr");
        let label = ctx.provider.create_label(&first).await.unwrap();
        assert_eq!(label.id, format!("imap:{first}"));
        ctx.db.labels_upsert(&label).await.unwrap();
        ctx.change(id, &[&label.id], &[]).await;
        ctx.tick().await;

        let renamed = sift::labels::rename(&ctx.db, &ctx.account, &label.id, &second, "g")
            .await
            .unwrap();
        ctx.drain().await;
        assert_eq!(ctx.server_labels(id), ["INBOX", &second]);
        ctx.tick().await;
        assert_eq!(ctx.labels(id).await, ["INBOX", &format!("imap:{second}")]);

        sift::labels::delete(&ctx.db, &ctx.account, &renamed.id)
            .await
            .unwrap();
        ctx.drain().await;
        assert_eq!(ctx.server_labels(id), ["INBOX"]);
        assert!(!ctx.on_server(|st| st.user_labels.contains(&second)));
        ctx.tick().await;
        assert_eq!(ctx.labels(id).await, ["INBOX"]);
    }
    assert_eq!(
        ctx.count("SELECT count(*) FROM outbox_ops WHERE state='failed'")
            .await,
        0
    );
    // One that is there already is the one that was asked for.
    let label = ctx.provider.create_label("receipts").await.unwrap();
    assert_eq!(label.id, "imap:Receipts");
    // A rename that did not happen is not reported as one.
    assert!(ctx
        .provider
        .rename_label("imap:Nowhere", "Somewhere")
        .await
        .is_err());
}

#[tokio::test]
async fn labels_made_and_deleted_in_gmail_follow() {
    let ctx = synced().await;
    ctx.tick().await;
    ctx.run("UPDATE labels SET color_bg='#abc' WHERE id='imap:Receipts'")
        .await;
    let lists = || ctx.fake.commands_with_prefix("LIST").len();
    let before = lists();
    ctx.tick().await;
    assert_eq!(lists(), before, "the list is not read every time");

    let id = ctx.some_mail();
    {
        let mut st = ctx.fake.state.lock().unwrap();
        st.user_labels.push("Später".into());
        st.touch(id, |m| m.labels.push("Später".into()));
    }
    ctx.tick().await;
    assert!(ctx.label_names().await.contains(&"Später".to_string()));
    assert_eq!(ctx.view("imap:Später").await, [hex(id)]);
    assert_eq!(ctx.search("label:später").await, 1);
    let color = "SELECT count(*) FROM labels WHERE id='imap:Receipts' AND color_bg='#abc'";
    assert_eq!(ctx.count(color).await, 1, "the colour is the user's");
    // Gmail's own folders are no labels of the user's.
    assert!(!ctx
        .label_names()
        .await
        .iter()
        .any(|n| n.starts_with("[Gmail]")));

    // Deleted there, without a word about the messages that had it, and seen
    // when Sift starts the next time.
    {
        let mut st = ctx.fake.state.lock().unwrap();
        st.user_labels.retain(|l| l != "Später");
        let m = st.msgs.get_mut(&id).unwrap();
        m.labels.retain(|l| l != "Später");
    }
    let ctx = Ctx {
        provider: GmailImapProvider::new(ctx.account.clone(), pool(&ctx.fake), ctx.db.clone()),
        ..ctx
    };
    ctx.tick().await;
    assert!(!ctx.label_names().await.contains(&"Später".to_string()));
    assert_eq!(ctx.labels(id).await, ["INBOX"]);
}

/// Another language in Gmail's settings renames its folders.
#[tokio::test]
async fn gmail_in_another_language_goes_on_syncing() {
    let ctx = synced().await;
    ctx.tick().await;
    {
        let mut st = ctx.fake.state.lock().unwrap();
        for (role, name) in [
            ("all", "[Gmail]/Todos"),
            ("trash", "[Gmail]/Papelera"),
            ("drafts", "[Gmail]/Borradores"),
        ] {
            st.folders.insert(role.into(), name.into());
        }
        st.deliver("all", "Zoe", "Hola", vec!["INBOX".into()], true);
    }
    let sink = DbSink::new(ctx.db.clone());
    let cursor = Cursor::Imap { folders: vec![] };
    assert!(ctx.provider.partial_sync(&cursor, &sink).await.is_err());
    assert_eq!(ctx.tick().await.len(), 1);
}

/// A label that is hidden from IMAP is not in the folder list. The messages
/// have it all the same.
#[tokio::test]
async fn a_label_hidden_from_imap_is_shown() {
    let ctx = synced().await;
    let id = ctx.some_mail();
    ctx.fake
        .state
        .lock()
        .unwrap()
        .touch(id, |m| m.labels.push("Versteckt".into()));
    for _ in 0..3 {
        ctx.tick().await;
        assert_eq!(ctx.view("imap:Versteckt").await, [hex(id)]);
        assert!(ctx.label_names().await.contains(&"Versteckt".to_string()));
    }
}

/// A mailbox as 2.1 left it: bare names on the messages, `imap:` ids in the
/// queue, a change it missed, and labels it made up in Gmail.
#[tokio::test]
async fn a_mailbox_from_before_gets_its_labels_right() {
    let ctx = synced().await;
    let [changed, made_up, queued] = ctx.some_mails(3)[..] else {
        panic!()
    };
    ctx.run(
        "DROP VIEW own_addresses; DROP TABLE addresses; ALTER TABLE messages DROP COLUMN delivered_to; DROP TABLE facts; DROP TABLE facts_read; DROP TABLE faces; DROP TABLE promises; DROP TABLE changed_drafts; DROP TABLE lessons; DROP TABLE rule_asks; DROP TABLE rule_examples; DROP TABLE rule_log; DROP TABLE rule_replies; DROP TABLE body_retries; DROP TABLE sorted; DROP TABLE sort_examples; DROP TABLE follow_ups;
         UPDATE schema_version SET version=24;
         UPDATE OR IGNORE message_labels SET label_id=substr(label_id,6) WHERE label_id LIKE 'imap:%';
         UPDATE messages SET label_ids=replace(label_ids,'\"imap:','\"');
         UPDATE threads SET label_ids=replace(label_ids,'\"imap:','\"');",
    )
    .await;
    {
        let mut st = ctx.fake.state.lock().unwrap();
        st.msgs
            .get_mut(&changed)
            .unwrap()
            .labels
            .push("Büro".into());
        st.user_labels.push("imap:Receipts".into());
        st.touch(made_up, |m| m.labels.push("imap:Receipts".into()));
    }
    let payload =
        serde_json::json!({"ids": [hex(queued)], "add": ["imap:Receipts"], "remove": ["INBOX"]});
    ctx.db
        .outbox_enqueue(&ctx.account, "modify_labels", &payload.to_string(), None, 0)
        .await
        .unwrap();
    let Ctx {
        fake,
        db,
        account,
        provider,
        dir,
    } = ctx;
    drop((provider, db));
    let db = Db::open(dir.path()).unwrap();
    let ctx = Ctx {
        provider: GmailImapProvider::new(account.clone(), pool(&fake), db.clone()),
        fake,
        db,
        account,
        dir,
    };
    // Right at once, also without a connection.
    assert!(!ctx.view("imap:Büro").await.is_empty());
    assert!(ctx.search("label:receipts").await > 0);

    ctx.tick().await;
    assert_eq!(
        ctx.labels(changed).await,
        ["INBOX", "imap:Büro"],
        "a change it missed"
    );
    // What the old version made in Gmail is a label with that name, to be seen
    // and to be deleted.
    assert_eq!(ctx.labels(made_up).await, ["INBOX", "imap:imap:Receipts"]);
    assert!(ctx
        .label_names()
        .await
        .contains(&"imap:Receipts".to_string()));
    ctx.drain().await;
    assert_eq!(ctx.server_labels(queued), ["Receipts"]);
    ctx.tick().await;
    assert_eq!(ctx.labels(queued).await, ["imap:Receipts"]);
    // The long comparison is made once.
    let compared = |ctx: &Ctx| {
        let all = ctx.fake.commands_with_prefix("UID FETCH");
        all.iter()
            .filter(|c| c.ends_with("(UID FLAGS X-GM-LABELS)"))
            .count()
    };
    let before = compared(&ctx);
    ctx.tick().await;
    assert_eq!(compared(&ctx), before);
}

// -- folders numbered anew ----------------------------------------------------

#[tokio::test]
async fn after_a_renumbering_an_action_still_hits_its_message() {
    let ctx = synced().await;
    let id = ctx.some_mail();
    let before = ctx.on_server(|st| st.msgs.clone());
    ctx.fake.renumber("all");
    ctx.change(id, &["STARRED"], &["INBOX"]).await;
    ctx.on_server(|st| {
        for (other, m) in &st.msgs {
            let was = &before[other];
            if *other == id {
                assert!(m.labels.is_empty() && m.flags.contains(&"\\Flagged".to_string()));
            } else {
                assert_eq!((&m.labels, &m.flags), (&was.labels, &was.flags));
            }
        }
    });
}

#[tokio::test]
async fn a_renumbered_folder_is_read_again() {
    let ctx = synced().await;
    let [gone, kept] = ctx.some_mails(2)[..] else {
        panic!()
    };
    let preview = format!(
        "SELECT count(*) FROM messages WHERE id='{}' AND snippet<>''",
        hex(kept)
    );
    assert_eq!(ctx.count(&preview).await, 1);
    ctx.fake.state.lock().unwrap().msgs.remove(&gone);
    ctx.fake.renumber("all");
    assert!(matches!(ctx.poll().await, PartialOutcome::NeedsFull));
    ctx.import().await;
    ctx.assert_same_mail().await;
    assert_eq!(ctx.count(&preview).await, 1);
    // And the numbers are of use again.
    ctx.change(kept, &[], &["INBOX"]).await;
    assert!(ctx.server_labels(kept).is_empty());
}

// -- bodies --------------------------------------------------------------------

#[tokio::test]
async fn one_bad_message_does_not_hold_up_the_older_ones() {
    let ctx = synced().await;
    let gate = sift::sync::backfill::BackfillGate::new();
    let sink = DbSink::new(ctx.db.clone());
    let years = 100 * 365;
    let next = |n: i64| {
        let db = ctx.db.clone();
        let account = ctx.account.clone();
        async move { db.next_bodies_to_fetch(&account, n, 0).await.unwrap() }
    };
    let newest = next(1).await.remove(0).message_id;
    let bad = u64::from_str_radix(&newest, 16).unwrap();
    ctx.fake
        .state
        .lock()
        .unwrap()
        .behavior
        .broken_bodies
        .insert(bad);
    let pass = || {
        sift::sync::backfill::run_backfill_once(&sink, &ctx.account, &ctx.provider, &gate, years)
    };
    assert_eq!(pass().await.unwrap(), 19);
    assert_eq!(
        pass().await.unwrap(),
        20,
        "it is not asked for again at once"
    );
    assert!(!next(500).await.iter().any(|m| m.message_id == newest));

    // Its time comes, and it works.
    ctx.fake
        .state
        .lock()
        .unwrap()
        .behavior
        .broken_bodies
        .clear();
    ctx.run("UPDATE body_retries SET not_before=0").await;
    assert_eq!(pass().await.unwrap(), 20);
    let stored = format!("SELECT count(*) FROM bodies WHERE message_id='{newest}'");
    assert_eq!(ctx.count(&stored).await, 1);
}

/// The time limit is on silence. A message that takes longer than that in all
/// arrives, and a server that says nothing any more is noticed.
#[tokio::test]
async fn a_slow_message_arrives() {
    let ctx = synced().await;
    let id = hex(ctx.some_mail());
    let slow = pool(&ctx.fake).with_read_timeout(Duration::from_millis(400));
    let provider = GmailImapProvider::new(ctx.account.clone(), slow, ctx.db.clone());
    {
        let mut st = ctx.fake.state.lock().unwrap();
        st.behavior.fragmented_literals = 12;
        st.behavior.fragment_delay_ms = 60;
    }
    let started = std::time::Instant::now();
    provider.fetch_body(&id).await.unwrap();
    assert!(started.elapsed() > Duration::from_millis(700));
    ctx.fake.state.lock().unwrap().behavior.fragment_delay_ms = 2_000;
    assert!(provider.fetch_body(&id).await.is_err());
}

// -- what arrives ----------------------------------------------------------------

#[tokio::test]
async fn new_mail_with_a_file_says_so() {
    let ctx = synced().await;
    let id = ctx
        .fake
        .deliver("all", "Zoe", "Pflaumenkuchen", vec!["INBOX".into()], true);
    ctx.fake
        .state
        .lock()
        .unwrap()
        .touch(id, |m| m.has_att = true);
    ctx.tick().await;
    let marked = format!("SELECT has_attachments FROM threads WHERE id='{}'", hex(id));
    assert_eq!(ctx.count(&marked).await, 1);
    assert_eq!(ctx.search("has:attachment subject:pflaumenkuchen").await, 1);
}

#[tokio::test]
async fn a_message_with_unreadable_parts_does_not_stop_the_others() {
    let ctx = synced().await;
    let deliver = |subject: &str| {
        ctx.fake
            .deliver("all", "Zoe", subject, vec!["INBOX".into()], true)
    };
    let ids: Vec<u64> = ["one", "two", "three", "four"].map(deliver).to_vec();
    // Nonsense in itself, and a list that is never closed.
    ctx.fake.set_bodystructure(ids[0], "(\"text\" 7 (7) ((((");
    ctx.fake
        .set_bodystructure(ids[2], "(NIL (\"a\" . \"b\") oops)");
    assert_eq!(ctx.tick().await.len(), 4);
    ctx.assert_same_mail().await;
}

#[tokio::test]
async fn a_change_on_trashed_mail_leaves_it_in_trash() {
    let ctx = synced().await;
    for (folder, label) in [("trash", "TRASH"), ("junk", "SPAM")] {
        let id = ctx.on_server(|st| {
            let mut all = st.msgs.values();
            all.find(|m| m.folders.contains_key(folder)).unwrap().msgid
        });
        ctx.fake.state.lock().unwrap().touch(id, |m| {
            m.flags = vec!["\\Seen".into(), "\\Flagged".into()];
        });
        ctx.tick().await;
        let labels = ctx.labels(id).await;
        assert!(labels.contains(&label.to_string()), "{labels:?}");
        assert!(labels.contains(&"STARRED".to_string()), "{labels:?}");
    }
}

/// Emptying Trash somewhere else empties it here.
#[tokio::test]
async fn mail_deleted_for_good_elsewhere_goes() {
    let ctx = synced().await;
    ctx.fake
        .state
        .lock()
        .unwrap()
        .msgs
        .retain(|_, m| !m.folders.contains_key("trash"));
    ctx.tick().await;
    ctx.assert_same_mail().await;
}

// -- out of Trash and Spam --------------------------------------------------------

#[tokio::test]
async fn undoing_trash_puts_a_message_back_where_it_was() {
    let ctx = synced().await;
    for (label, folder) in [("TRASH", "trash"), ("SPAM", "junk")] {
        let [inbox, archived] = ctx.some_mails(2)[..] else {
            panic!()
        };
        ctx.change(archived, &["imap:Receipts"], &["INBOX"]).await;
        for id in [inbox, archived] {
            ctx.change(id, &[label], &["INBOX"]).await;
            assert!(ctx.on_server(|st| st.msgs[&id].folders.contains_key(folder)));
        }
        ctx.change(inbox, &["INBOX", "UNREAD"], &[label]).await;
        ctx.change(archived, &[], &[label]).await;
        for id in [inbox, archived] {
            assert!(ctx.on_server(|st| st.msgs[&id].folders.contains_key("all")));
        }
        assert_eq!(ctx.server_labels(inbox), ["INBOX"]);
        assert!(
            ctx.on_server(|st| st.msgs[&inbox].flags.is_empty()),
            "unread"
        );
        assert_eq!(ctx.server_labels(archived), ["Receipts"]);
        // Somebody else was faster: nothing is left to do, and no other
        // message is moved.
        let trash = ctx.fake.uids_in(folder);
        ctx.tick().await;
        ctx.change(archived, &[], &[label]).await;
        assert_eq!(ctx.fake.uids_in(folder), trash);
        ctx.tick().await;
        ctx.assert_same_mail().await;
        assert_eq!(ctx.labels(archived).await, ["imap:Receipts"]);
        ctx.change(archived, &["INBOX"], &["imap:Receipts"]).await;
        ctx.change(inbox, &[], &["UNREAD"]).await;
        ctx.tick().await;
    }
}

// -- push ----------------------------------------------------------------------------

#[tokio::test]
async fn idle_survives_silence_and_notices_the_end() {
    let ctx = signed_in().await;
    let quick = pool(&ctx.fake).with_read_timeout(Duration::from_millis(200));
    let (tx, mut events) = futures::channel::mpsc::unbounded();
    let task = tokio::spawn(sift::provider::imap::idle::idle_loop(
        quick,
        tx,
        Duration::from_secs(60),
        Duration::from_millis(100),
    ));
    let idles = || ctx.fake.commands_with_prefix("IDLE").len();
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert_eq!((idles(), ctx.on_server(|st| st.connections)), (1, 1));
    ctx.fake
        .deliver("all", "Zoe", "Knock", vec!["INBOX".into()], true);
    use futures::StreamExt;
    tokio::time::timeout(Duration::from_secs(2), events.next())
        .await
        .expect("still listening after the silence");

    // The connection goes away.
    ctx.fake.state.lock().unwrap().idle_txs.clear();
    tokio::time::timeout(Duration::from_secs(5), async {
        while idles() < 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("it listens again");
    task.abort();
}

// -- search in Gmail --------------------------------------------------------------------

#[tokio::test]
async fn searching_gmail_gives_the_newest_and_changes_nothing() {
    let ctx = synced().await;
    let known = ctx.some_mail();
    // Archived here; Gmail has not heard of it.
    let message = MessageRef::new(&ctx.account, hex(known));
    ctx.db
        .apply_label_change(&message, &[], &["INBOX".into()])
        .await
        .unwrap();
    let payload = serde_json::json!({"ids": [hex(known)], "add": [], "remove": ["INBOX"]});
    ctx.db
        .outbox_enqueue(&ctx.account, "modify_labels", &payload.to_string(), None, 0)
        .await
        .unwrap();
    ctx.fake
        .state
        .lock()
        .unwrap()
        .touch(known, |m| m.subject = "Grüße zum Kochbuch".into());
    let newest: Vec<u64> = (0..60)
        .map(|i| {
            let subject = format!("Grüße aus dem Kochkurs {i}");
            ctx.fake
                .deliver("all", "Zoe", &subject, vec!["INBOX".into()], true)
        })
        .collect();

    let sink = DbSink::new(ctx.db.clone());
    let search = |q: &'static str, limit| ctx.provider.server_search(q, limit, &sink);
    let hits = search("grüße", 5).await.unwrap();
    let want: Vec<String> = newest.iter().rev().take(5).map(|id| hex(*id)).collect();
    let ids: Vec<String> = hits.into_iter().map(|h| h.message_id).collect();
    assert_eq!(ids, want);
    let blank = "SELECT count(*) FROM messages WHERE snippet=''";
    assert_eq!(ctx.count(blank).await, 0, "every hit has its preview");

    let hits = search("kochbuch", 50).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert!(ctx.labels(known).await.is_empty(), "still archived");
    assert_eq!(ctx.count(blank).await, 0);
    assert!(search("say \"grüße\" \\ to", 50).await.unwrap().is_empty());
    assert!(search("say \"hello\" \\ to", 50).await.unwrap().is_empty());

    // What the search found first is still announced as new mail.
    assert_eq!(ctx.tick().await.len(), 60);
}

// -- drafts from elsewhere ------------------------------------------------------------------

#[tokio::test]
async fn a_draft_written_on_the_phone_can_be_finished_here() {
    let ctx = synced().await;
    let first = ctx.fake.save_draft("Ideas", "<a@phone>");
    ctx.sync_drafts().await;
    let drafts = ctx.drafts().await;
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].subject, "Ideas");
    assert_eq!(drafts[0].to_json[0].e, "bob@example.com");
    assert!(
        drafts[0].body_html.contains("version"),
        "{:?}",
        drafts[0].body_html
    );
    let local = drafts[0].local_id.clone();

    // Saved again over there: Gmail has another message for it now.
    let second = ctx.fake.save_draft("Better ideas", "<a@phone>");
    ctx.fake.state.lock().unwrap().msgs.remove(&first);
    ctx.sync_drafts().await;
    let drafts = ctx.drafts().await;
    assert_eq!(drafts.len(), 1);
    assert_eq!(
        (&drafts[0].local_id, drafts[0].subject.as_str()),
        (&local, "Better ideas")
    );
    assert!(
        ctx.on_server(|st| st.msgs.contains_key(&second)),
        "never deleted there"
    );

    // The folder is numbered anew. It is the same draft.
    ctx.fake.renumber("drafts");
    assert!(matches!(ctx.poll().await, PartialOutcome::NeedsFull));
    ctx.import().await;
    ctx.sync_drafts().await;
    assert_eq!(ctx.drafts().await.len(), 1);
    assert!(ctx.on_server(|st| st.msgs.contains_key(&second)));

    // Changed here, it replaces the copy in Gmail.
    let mut draft = ctx.drafts().await.remove(0);
    draft.subject = "The best ideas".into();
    let draft = ctx.db.drafts_upsert(&draft, None).await.unwrap();
    let op = ctx
        .db
        .outbox_enqueue_draft_sync(&ctx.account, &draft.local_id, draft.revision)
        .await
        .unwrap();
    // Not while it is on its way.
    ctx.sync_drafts().await;
    assert_eq!(ctx.drafts().await[0].subject, "The best ideas");
    ctx.db.outbox_set(op, "pending", 0, 0, None).await.unwrap();
    ctx.drain().await;
    // Until the next poll only Gmail knows the new copy.
    sift::outbox::sync_remote_drafts(&ctx.db, &ctx.provider, &ctx.account)
        .await
        .unwrap();
    ctx.sync_drafts().await;
    let drafts = ctx.drafts().await;
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].subject, "The best ideas");
    let copies = |st: &State| {
        let mut all = st
            .msgs
            .values()
            .filter(|m| m.folders.contains_key("drafts"));
        (all.next().map(|m| m.subject.clone()), all.count())
    };
    assert_eq!(ctx.on_server(copies), (Some("The best ideas".into()), 0));

    // Sent from the phone.
    ctx.fake
        .state
        .lock()
        .unwrap()
        .msgs
        .retain(|_, m| !m.folders.contains_key("drafts"));
    ctx.sync_drafts().await;
    assert!(ctx.drafts().await.is_empty());
}

/// Work that is only here is never dropped because the copy in Gmail is gone.
#[tokio::test]
async fn an_unsaved_change_outlives_the_draft_in_gmail() {
    let ctx = synced().await;
    let id = ctx.fake.save_draft("Ideas", "<a@phone>");
    ctx.sync_drafts().await;
    let mut draft = ctx.drafts().await.remove(0);
    draft.body_html = "<p>Mine</p>".into();
    ctx.db.drafts_upsert(&draft, None).await.unwrap();
    ctx.fake.state.lock().unwrap().msgs.remove(&id);
    ctx.sync_drafts().await;
    assert_eq!(ctx.drafts().await[0].body_html, "<p>Mine</p>");
}
