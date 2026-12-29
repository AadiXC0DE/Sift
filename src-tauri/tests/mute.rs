//! A muted conversation: it leaves the inbox, and so does what comes to it
//! later, once for each message, over IMAP as over the API.
#[path = "support/mod.rs"]
mod support;

use sift::db::messages::MsgUpsert;
use sift::db::Db;
use sift::dto::{GestureTarget, ThreadsQuery, View};
use sift::provider::imap::{folders, full, partial};
use sift::provider::{DbSink, NewMail, PartialOutcome};
use std::collections::HashMap;

async fn mailbox() -> (tempfile::TempDir, Db, String) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db
        .new_account("user@gmail.com", None, None)
        .await
        .unwrap()
        .id;
    (dir, db, account)
}

fn mail(account: &str, thread: &str, id: &str, labels: &[&str]) -> MsgUpsert {
    MsgUpsert {
        id: id.into(),
        account_id: account.into(),
        thread_id: thread.into(),
        internal_date: sift::db::now_ms(),
        from_email: Some("ann@example.com".into()),
        subject: "Lunch".into(),
        is_unread: labels.contains(&"UNREAD"),
        label_ids: labels.iter().map(|l| l.to_string()).collect(),
        ..Default::default()
    }
}

fn target(account: &str, thread: &str) -> [GestureTarget; 1] {
    [GestureTarget {
        account_id: account.into(),
        thread_id: thread.into(),
    }]
}

async fn listed(db: &Db, account: &str, view: View) -> Vec<String> {
    let query = ThreadsQuery {
        account_ids: vec![account.into()],
        view,
        cursor: None,
        limit: 100,
        unread_only: false,
        has_attachment: false,
        split: None,
    };
    let rows = db.threads_query(query).await.unwrap().rows;
    rows.into_iter()
        .map(|r| if r.muted { r.id + " muted" } else { r.id })
        .collect()
}

/// The messages that are to leave the inbox on the server, one entry for each
/// time that is asked for.
async fn sent_out(db: &Db) -> Vec<String> {
    db.read(|c| {
        let mut s = c.prepare(
            "SELECT j.value FROM outbox_ops o, json_each(o.payload,'$.ids') j
             WHERE o.payload LIKE '%\"remove\":[\"INBOX\"]%' AND o.state<>'cancelled' ORDER BY o.id",
        )?;
        let ids = s.query_map([], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn new_mail_in_a_muted_conversation_skips_the_inbox_once() {
    let (_dir, db, a) = mailbox().await;
    for (thread, id) in [("t1", "m1"), ("t2", "x1")] {
        db.messages_upsert(mail(&a, thread, id, &["INBOX"]))
            .await
            .unwrap();
    }
    sift::mute::mute(&db, "g1", &target(&a, "t1"))
        .await
        .unwrap();
    assert_eq!(listed(&db, &a, View::Inbox).await, ["t2"]);
    assert_eq!(sent_out(&db).await, ["m1"]);

    let new = mail(&a, "t1", "m2", &["INBOX", "UNREAD"]);
    db.messages_upsert(new.clone()).await.unwrap();
    assert_eq!(listed(&db, &a, View::Inbox).await, ["t2"]);
    let found = View::Search {
        q: "is:muted".into(),
    };
    assert_eq!(listed(&db, &a, found).await, ["t1 muted"]);
    // Still unread, only not in the way.
    let (_, in_inbox) = db.notify_context(&a, "m2").await.unwrap();
    assert!(!in_inbox, "nothing announces it");

    // The server names it again before it has heard of the change.
    db.messages_upsert(new.clone()).await.unwrap();
    assert_eq!(listed(&db, &a, View::Inbox).await, ["t2"]);
    assert_eq!(sent_out(&db).await, ["m1", "m2"]);

    // Once it has, a message the user moves back to the inbox stays there.
    db.write(|c| {
        c.execute("UPDATE outbox_ops SET state='done'", [])?;
        Ok(())
    })
    .await
    .unwrap();
    db.messages_upsert(new).await.unwrap();
    assert_eq!(listed(&db, &a, View::Inbox).await.len(), 2);
    assert_eq!(sent_out(&db).await, ["m1", "m2"]);
}

#[tokio::test]
async fn unmuting_lets_new_mail_in_and_undo_takes_all_of_it_back() {
    let (_dir, db, a) = mailbox().await;
    let up = |id: &str, labels: &[&str]| db.messages_upsert(mail(&a, "t1", id, labels));
    up("m1", &["INBOX"]).await.unwrap();
    sift::mute::mute(&db, "g1", &target(&a, "t1"))
        .await
        .unwrap();
    up("m2", &["INBOX"]).await.unwrap();
    // Mail in Trash is none of its business.
    up("m3", &["TRASH", "INBOX"]).await.unwrap();
    assert_eq!(sent_out(&db).await, ["m1", "m2"]);

    assert_eq!(
        sift::mute::undo(&db, "g1").await.unwrap(),
        std::slice::from_ref(&a)
    );
    sift::actions::undo_gesture(&db, "g1").await.unwrap();
    for id in ["m1", "m2"] {
        let (_, in_inbox) = db.notify_context(&a, id).await.unwrap();
        assert!(in_inbox, "{id} is back");
    }

    sift::mute::mute(&db, "g2", &target(&a, "t1"))
        .await
        .unwrap();
    sift::mute::unmute(&db, &target(&a, "t1")).await.unwrap();
    assert!(listed(&db, &a, View::Inbox).await.is_empty());
    up("m4", &["INBOX"]).await.unwrap();
    assert_eq!(listed(&db, &a, View::Inbox).await, ["t1"]);
}

#[tokio::test]
async fn mail_does_not_wake_a_muted_conversation_that_is_snoozed() {
    let (_dir, db, a) = mailbox().await;
    db.messages_upsert(mail(&a, "t1", "m1", &["INBOX"]))
        .await
        .unwrap();
    sift::snooze::snooze_set(&db, "s1", &target(&a, "t1"), i64::MAX / 2, false)
        .await
        .unwrap();
    sift::mute::mute(&db, "g1", &target(&a, "t1"))
        .await
        .unwrap();
    let mut later = mail(&a, "t1", "m2", &["INBOX"]);
    later.internal_date += 60_000;
    db.messages_upsert(later).await.unwrap();
    let woken = sift::snooze::wake_threads_with_new_mail(&db, &a, &["t1".into()]).await;
    assert!(woken.unwrap().is_empty());
}

/// The same over IMAP, down to what the server has in the end.
#[tokio::test]
async fn over_imap_the_server_archives_it_too() {
    let fake = support::fake_imap::FakeGmail::start().await;
    let pool = sift::provider::imap::conn::ImapPool::new(
        "user@gmail.com".into(),
        "goodpassword0000".into(),
        "127.0.0.1".into(),
        fake.addr.port(),
        true,
    );
    let (_dir, db, a) = mailbox().await;
    let folders = {
        let mut guard = pool.worker().await.unwrap();
        folders::discover(guard.as_mut().unwrap()).await.unwrap()
    };
    let sink = DbSink::new(db.clone());
    let cancel = tokio_util::sync::CancellationToken::new();
    full::run_full_sync(&pool, &sink, &a, &folders, cancel.clone())
        .await
        .unwrap();
    let tick = || async {
        let mut before = HashMap::new();
        for role in ["all", "trash", "junk"] {
            if let Some(c) = db.imap_get_folder(&a, role).await.unwrap() {
                before.insert(role.to_string(), c);
            }
        }
        let out = partial::run_partial_sync(&pool, &sink, &a, &folders, &before, false, &cancel);
        match out.await.unwrap() {
            PartialOutcome::Synced { new_inbox, .. } => new_inbox,
            PartialOutcome::NeedsFull => panic!("unexpected NeedsFull"),
        }
    };
    let in_inbox = |id: String| {
        let (db, a) = (db.clone(), a.clone());
        async move { db.notify_context(&a, &id).await.unwrap().1 }
    };

    let first = fake.deliver("all", "Zoe", "Lunch", vec!["INBOX".into()], true);
    tick().await;
    let thread = format!("{first:x}");
    assert!(in_inbox(thread.clone()).await);
    sift::mute::mute(&db, "g1", &target(&a, &thread))
        .await
        .unwrap();

    let second = fake.deliver("all", "Zoe", "Lunch", vec!["INBOX".into()], true);
    let other = fake.deliver("all", "Bob", "Else", vec!["INBOX".into()], true);
    fake.state
        .lock()
        .unwrap()
        .msgs
        .get_mut(&second)
        .unwrap()
        .thrid = first;
    let new: Vec<NewMail> = tick().await;
    assert!(new.iter().any(|m| m.message_id == format!("{other:x}")));
    assert!(!in_inbox(format!("{second:x}")).await);
    assert!(in_inbox(format!("{other:x}")).await);
    tick().await;
    assert!(!in_inbox(format!("{second:x}")).await);
    assert_eq!(sent_out(&db).await, [thread, format!("{second:x}")]);
}
