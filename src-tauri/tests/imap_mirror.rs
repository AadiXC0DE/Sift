//! What Sift has and what Gmail has are the same thing, in both directions.
//!
//! Every test goes the whole way: the fake server, the sync or the outbox, the
//! database, and what the app reads from it.
#[path = "support/mod.rs"]
mod support;

use sift::db::Db;
use sift::dto::{ActionKind, Draft, GestureTarget, MessageRef, ThreadsQuery, View};
use sift::outbox::moved::Compared;
use sift::provider::imap::{conn::ImapPool, provider::GmailImapProvider};
use sift::provider::{Cursor, DbSink, NewMail, PartialOutcome, Provider};
use std::time::Duration;
use support::fake_imap::{FakeGmail, State};
use support::real_mail::RealMail;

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
        "ALTER TABLE bodies DROP COLUMN rendered; DROP TABLE mutes; DROP TRIGGER thread_labels_new; DROP TRIGGER thread_labels_changed; DROP TRIGGER thread_labels_gone; DROP TABLE thread_labels; DROP TABLE label_counts; DROP INDEX threads_inbox_unread_idx; DROP INDEX messages_mine_idx; DROP TRIGGER names_new; DROP TRIGGER names_changed; DROP TRIGGER names_moved; DROP TRIGGER names_gone; DROP INDEX fts_rows_thread_idx; ALTER TABLE fts_rows DROP COLUMN thread_id; DROP VIEW message_names; DROP TABLE names_fts; DROP VIEW own_addresses; DROP TABLE addresses; ALTER TABLE messages DROP COLUMN delivered_to; DROP TABLE facts; DROP TABLE facts_read; DROP TABLE faces; DROP TABLE promises; DROP TABLE changed_drafts; DROP TABLE lessons; DROP TABLE rule_asks; DROP TABLE rule_examples; DROP TABLE rule_log; DROP TABLE rule_replies; DROP TABLE body_retries; DROP TABLE sorted; DROP TABLE sort_examples; DROP TABLE follow_ups;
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

// -- drafts with files from elsewhere --------------------------------------------------------

/// What nobody would think of, and what a careless copy changes.
fn every_byte() -> Vec<u8> {
    (0..=255).cycle().take(70_001).collect()
}

/// A list in the character set and with the line ends of another age.
const LIST: &[u8] = b"M\xfcller;12\nStra\xdfe;7\r\n\n";

fn in_lines(bytes: &[u8]) -> String {
    use base64::Engine;
    let text = base64::engine::general_purpose::STANDARD.encode(bytes);
    let lines: Vec<&str> = (text.as_bytes().chunks(76))
        .map(|l| std::str::from_utf8(l).unwrap())
        .collect();
    lines.join("\r\n")
}

/// As the Gmail app writes one.
fn with_files(subject: &str, id: &str, files: &[(&str, &str, &[u8])]) -> Vec<u8> {
    let mut raw = format!(
        "From: Me <user@gmail.com>\r\nTo: bob@example.com\r\nSubject: {subject}\r\nMessage-ID: {id}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"mix\"\r\n\r\n--mix\r\nContent-Type: multipart/alternative; boundary=\"alt\"\r\n\r\n--alt\r\nContent-Type: text/plain; charset=\"UTF-8\"\r\n\r\nHere is the plan.\r\n--alt\r\nContent-Type: text/html; charset=\"UTF-8\"\r\n\r\n<div dir=\"auto\">Here is the plan.</div>\r\n--alt--\r\n"
    );
    for (name, mime, bytes) in files {
        raw.push_str(&format!(
            "--mix\r\nContent-Type: {mime}; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
            in_lines(bytes)
        ));
    }
    raw.push_str("--mix--\r\n");
    raw.into_bytes()
}

impl Ctx {
    fn plan_on_the_phone(&self) -> u64 {
        let every = every_byte();
        let files: [(&str, &str, &[u8]); 3] = [
            ("plan.pdf", "application/pdf", &every),
            ("list.csv", "text/csv", LIST),
            ("empty.txt", "text/plain", b""),
        ];
        let raw = with_files("The plan", "<p@phone>", &files);
        self.fake.save_draft_as(&raw, "The plan", "<p@phone>")
    }

    /// Save a change as the composer does, and let the outbox bring it to Gmail.
    async fn save(&self, draft: &Draft) -> Result<bool, sift::errors::SiftError> {
        let saved = self.db.drafts_upsert(draft, Some(draft.revision)).await;
        let saved = saved.unwrap();
        let op = self
            .db
            .outbox_enqueue_draft_sync(&self.account, &saved.local_id, saved.revision)
            .await
            .unwrap();
        self.db.outbox_set(op, "pending", 0, 0, None).await.unwrap();
        sift::outbox::drain_one(&self.db, &self.provider, &self.account, true).await
    }

    fn drafts_in_gmail(&self) -> Vec<u64> {
        self.on_server(|st| {
            let own = |m: &&support::fake_imap::FMsg| m.folders.contains_key("drafts");
            st.msgs.values().filter(own).map(|m| m.msgid).collect()
        })
    }

    async fn bring(&self, draft: Draft) -> Result<Draft, sift::errors::SiftError> {
        sift::outgoing::files::bring(&self.db, &self.provider, draft).await
    }
}

fn names(draft: &Draft) -> Vec<&str> {
    let all = draft.attachments_json.iter();
    all.map(|f| f.name.as_str()).collect()
}

fn plan_files() -> Vec<(String, Vec<u8>)> {
    vec![
        ("plan.pdf".into(), every_byte()),
        ("list.csv".into(), LIST.to_vec()),
        ("empty.txt".into(), vec![]),
    ]
}

#[tokio::test]
async fn files_attached_on_the_phone_are_in_gmail_after_an_edit_here_byte_for_byte() {
    let ctx = synced().await;
    ctx.plan_on_the_phone();
    ctx.sync_drafts().await;
    let draft = ctx.drafts().await.remove(0);
    assert_eq!(names(&draft), ["plan.pdf", "list.csv", "empty.txt"]);
    assert!(draft.attachments_json.iter().all(|f| f.is_waiting()));
    assert!(draft.body_html.contains("Here is the plan."));

    // Opened: the files are here, and it is still the same draft.
    let mut open = ctx.bring(draft.clone()).await.unwrap();
    assert_eq!(open.revision, draft.revision);
    for (file, (name, bytes)) in open.attachments_json.iter().zip(plan_files()) {
        assert_eq!(std::fs::read(&file.path).unwrap(), bytes, "{name}");
        assert_eq!(file.size, bytes.len() as i64);
    }

    open.body_html = "<p>Here is the better plan.</p>".into();
    ctx.save(&open).await.unwrap();
    let there = ctx.drafts_in_gmail();
    assert_eq!(there.len(), 1, "one draft, and the new one");
    let raw = ctx.fake.content(there[0]);
    assert!(String::from_utf8_lossy(&raw).contains("better plan"));
    assert_eq!(RealMail::files(&raw), plan_files());

    // It is recognized as the same one, and a second edit loses nothing either.
    ctx.sync_drafts().await;
    let mut again = ctx.drafts().await;
    assert_eq!(again.len(), 1);
    let mut again = again.remove(0);
    again.subject = "The better plan".into();
    ctx.save(&again).await.unwrap();
    let there = ctx.drafts_in_gmail();
    assert_eq!(there.len(), 1);
    assert_eq!(RealMail::files(&ctx.fake.content(there[0])), plan_files());
}

/// Edited in a hurry or without a connection: nobody waited for the files.
#[tokio::test]
async fn a_draft_is_never_saved_without_the_files_it_waits_for() {
    let ctx = synced().await;
    let first = ctx.plan_on_the_phone();
    ctx.sync_drafts().await;
    let mut draft = ctx.drafts().await.remove(0);
    let raw = ctx.fake.content(first);

    // Gmail doesn't give one of them. What it has stays as it is.
    let part = (first, "3".to_string());
    let list = {
        let mut st = ctx.fake.state.lock().unwrap();
        st.behavior.omit_section_data = true;
        st.section_bytes.get(&part).cloned()
    };
    assert!(list.is_some());
    draft.subject = "Changed".into();
    assert!(ctx.save(&draft).await.is_err());
    assert_eq!(ctx.drafts_in_gmail(), [first]);
    assert_eq!(ctx.fake.content(first), raw);

    // Then it does. The composer still sends what it opened with.
    ctx.fake.state.lock().unwrap().behavior.omit_section_data = false;
    let mut draft = ctx.drafts().await.remove(0);
    assert_eq!(draft.subject, "Changed");
    ctx.bring(draft.clone()).await.unwrap();
    draft.body_html = "<p>Changed too</p>".into();
    ctx.save(&draft).await.unwrap();
    let there = ctx.drafts_in_gmail();
    assert_eq!(there.len(), 1);
    assert_ne!(there[0], first);
    assert_eq!(RealMail::files(&ctx.fake.content(there[0])), plan_files());

    // A file the user takes out is gone.
    ctx.sync_drafts().await;
    let mut draft = ctx.drafts().await.remove(0);
    draft.attachments_json.remove(1);
    ctx.save(&draft).await.unwrap();
    let there = RealMail::files(&ctx.fake.content(ctx.drafts_in_gmail()[0]));
    let there: Vec<_> = there.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(there, ["plan.pdf", "empty.txt"]);
}

#[tokio::test]
async fn files_follow_a_draft_that_goes_on_changing_on_the_phone() {
    let ctx = synced().await;
    let first = ctx.plan_on_the_phone();
    ctx.sync_drafts().await;
    let draft = ctx.drafts().await.remove(0);
    ctx.bring(draft).await.unwrap();

    // Another file over there: the draft here has it, and only what is there.
    let raw = with_files(
        "The plan",
        "<p@phone>",
        &[("map.png", "image/png", b"\x89PNG")],
    );
    let second = ctx.fake.save_draft_as(&raw, "The plan", "<p@phone>");
    ctx.fake.state.lock().unwrap().msgs.remove(&first);
    // It looks and is interrupted before it has read the new version. A change
    // made here in that moment doesn't replace what is there.
    ctx.tick().await;
    ctx.provider.draft_list().await.unwrap();
    let mut early = ctx.drafts().await.remove(0);
    early.subject = "Early".into();
    assert_eq!(ctx.save(&early).await.unwrap_err().code(), "draft_changed");
    assert_eq!(ctx.drafts_in_gmail(), [second]);
    ctx.sync_drafts().await;
    let mut drafts = ctx.drafts().await;
    assert_eq!(drafts.len(), 2);
    let at = drafts.iter().position(|d| d.remote_draft_id.is_none());
    let recovered = drafts.remove(at.unwrap());
    assert!(recovered.subject.contains("Early"));
    assert_eq!(names(&recovered).len(), 3);
    ctx.db.drafts_delete(&recovered.local_id).await.unwrap();
    let id = &drafts[0].local_id;
    let retry = ctx.db.outbox_cancel_draft_sync(&ctx.account, id).await;
    assert_eq!(retry.unwrap(), 1);
    let mut draft = ctx.drafts().await.remove(0);
    assert_eq!(names(&draft), ["map.png"]);

    // Changed in both places before its file came: both versions keep it.
    draft.body_html = "<p>Mine</p>".into();
    ctx.db.drafts_upsert(&draft, None).await.unwrap();
    let raw = with_files(
        "The new plan",
        "<p@phone>",
        &[("map.png", "image/png", b"\x89PNG")],
    );
    ctx.fake.save_draft_as(&raw, "The new plan", "<p@phone>");
    ctx.fake.state.lock().unwrap().msgs.remove(&second);
    ctx.sync_drafts().await;
    let drafts = ctx.drafts().await;
    assert_eq!(drafts.len(), 2);
    for draft in drafts {
        let here = ctx.bring(draft).await.unwrap();
        let path = &here.attachments_json[0].path;
        assert_eq!(std::fs::read(path).unwrap(), b"\x89PNG", "{}", here.subject);
    }

    // Sent from the phone, it is a draft no longer. The copy kept here is.
    let there = ctx.drafts_in_gmail();
    {
        let mut st = ctx.fake.state.lock().unwrap();
        st.msgs.retain(|id, _| !there.contains(id));
    }
    ctx.sync_drafts().await;
    let left = ctx.drafts().await;
    assert_eq!(left.len(), 1);
    assert!(left[0].body_html.contains("Mine"));
}

/// The editor shows no pictures, so one in the text goes on as a file.
#[tokio::test]
async fn a_picture_in_the_text_of_a_draft_is_kept_as_a_file() {
    let ctx = synced().await;
    let raw = b"From: Me <user@gmail.com>\r\nTo: bob@example.com\r\nSubject: Look\r\nMessage-ID: <l@phone>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"rel\"\r\n\r\n--rel\r\nContent-Type: text/html; charset=\"UTF-8\"\r\n\r\n<p>Look: <img src=\"cid:ii_1\"></p>\r\n--rel\r\nContent-Type: image/png; name=\"view.png\"\r\nContent-ID: <ii_1>\r\nContent-Disposition: inline; filename=\"view.png\"\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw==\r\n--rel--\r\n";
    ctx.fake.save_draft_as(raw, "Look", "<l@phone>");
    ctx.sync_drafts().await;
    let mut draft = ctx.drafts().await.remove(0);
    assert_eq!(names(&draft), ["view.png"]);
    draft.body_html = "<p>Look at this</p>".into();
    ctx.save(&draft).await.unwrap();
    let files = RealMail::files(&ctx.fake.content(ctx.drafts_in_gmail()[0]));
    assert_eq!(files, [("view.png".into(), b"\x89PNG".to_vec())]);
}

/// The copy that a conflict leaves shares its files with the draft it is from.
#[tokio::test]
async fn files_another_draft_needs_are_known_by_their_folder() {
    let ctx = signed_in().await;
    let dir = sift::outgoing::draft_send_dir(ctx.dir.path(), "d1");
    let draft = |id: &str| Draft {
        account_id: ctx.account.clone(),
        local_id: id.into(),
        attachments_json: vec![sift::dto::AttachmentRef {
            name: "a.txt".into(),
            mime: "text/plain".into(),
            size: 1,
            path: dir.join("a.txt").to_string_lossy().into_owned(),
            gmail: None,
        }],
        ..Default::default()
    };
    ctx.db.drafts_upsert(&draft("d1"), None).await.unwrap();
    let shared = || {
        let dir = dir.to_string_lossy().into_owned();
        async { ctx.db.drafts_share_staging_dir(&{ dir }, "d1").await }
    };
    assert!(!shared().await.unwrap());
    ctx.db.drafts_upsert(&draft("d2"), None).await.unwrap();
    assert!(shared().await.unwrap());
}

// -- somebody else was first -----------------------------------------------------------------

impl Ctx {
    /// The user does something with these conversations.
    async fn gesture(&self, ids: &[u64], action: ActionKind) {
        let mut targets = vec![];
        for id in ids {
            let message = MessageRef::new(&self.account, hex(*id));
            targets.push(GestureTarget {
                account_id: self.account.clone(),
                thread_id: self.db.message_thread(&message).await.unwrap().unwrap(),
            });
        }
        let id = uuid::Uuid::now_v7().to_string();
        let (_, failed) = sift::actions::apply_gesture(&self.db, &id, &targets, &action)
            .await
            .unwrap();
        assert!(failed.is_empty());
    }

    /// The outbox runs, then the sync that follows it: how many were moved?
    async fn moved(&self, compared: &Compared) -> usize {
        self.drain().await;
        // The clock counts in milliseconds.
        tokio::time::sleep(Duration::from_millis(5)).await;
        let began = sift::db::now_ms();
        self.tick().await;
        let moved = compared.moved(&self.db, &self.account, began).await;
        moved.unwrap()
    }

    fn put_in_trash_elsewhere(&self, id: u64) {
        let mut st = self.fake.state.lock().unwrap();
        let uid = st.next_uid["trash"];
        st.next_uid.insert("trash".into(), uid + 1);
        st.touch(id, |m| {
            m.folders = [("trash".to_string(), uid)].into();
            m.labels.retain(|l| l != "INBOX");
        });
    }
}

#[tokio::test]
async fn a_change_that_found_nothing_says_that_somebody_was_first() {
    let ctx = synced().await;
    let compared = Compared::default();
    let mail = ctx.some_mails(7);
    let archive = || ActionKind::Archive;

    // Trashed on the phone a moment before it is archived here.
    ctx.put_in_trash_elsewhere(mail[0]);
    ctx.gesture(&[mail[0], mail[1]], archive()).await;
    assert_eq!(ctx.moved(&compared).await, 1);
    assert!(ctx.labels(mail[0]).await.contains(&"TRASH".into()));
    assert_eq!(ctx.moved(&compared).await, 0, "said once");

    // Deleted for good.
    ctx.fake.state.lock().unwrap().msgs.remove(&mail[2]);
    ctx.gesture(&[mail[2]], ActionKind::Star { on: true }).await;
    assert_eq!(ctx.moved(&compared).await, 1);
    assert!(!ctx.has(mail[2]).await);

    // Nothing to say when it is where the user wanted it, whoever put it there,
    // and when they moved it on themselves.
    ctx.put_in_trash_elsewhere(mail[3]);
    ctx.gesture(&[mail[3]], ActionKind::Trash).await;
    ctx.fake
        .state
        .lock()
        .unwrap()
        .touch(mail[4], |m| m.labels.clear());
    ctx.gesture(&[mail[4]], archive()).await;
    ctx.gesture(&[mail[5]], archive()).await;
    ctx.drain().await;
    ctx.gesture(&[mail[5]], ActionKind::Trash).await;
    assert_eq!(ctx.moved(&compared).await, 0);

    // Reading is no change anybody waits for.
    ctx.change(mail[6], &["UNREAD"], &[]).await;
    ctx.tick().await;
    ctx.put_in_trash_elsewhere(mail[6]);
    ctx.gesture(&[mail[6]], ActionKind::Read { on: true }).await;
    assert_eq!(ctx.moved(&compared).await, 0);
}
