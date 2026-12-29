//! Split inbox classification and reply-aware reminders.
use sift::db::messages::MsgUpsert;
use sift::db::Db;
use sift::dto::{GestureTarget, InboxSplit, ThreadsQuery, View};

async fn open() -> (Db, String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let id = db.new_account("me@x.com", None, None).await.unwrap().id;
    (db, id, dir)
}

fn message(account: &str, thread: &str, id: &str, from: &str, at: i64) -> MsgUpsert {
    MsgUpsert {
        id: id.into(),
        account_id: account.into(),
        thread_id: thread.into(),
        internal_date: at,
        from_email: Some(from.into()),
        subject: thread.into(),
        is_unread: true,
        label_ids: vec!["INBOX".into(), "UNREAD".into()],
        ..Default::default()
    }
}

async fn threads_in(db: &Db, account: &str, split: Option<InboxSplit>) -> Vec<String> {
    let page = db
        .threads_query(ThreadsQuery {
            account_ids: vec![account.into()],
            view: View::Inbox,
            cursor: None,
            limit: 50,
            unread_only: false,
            has_attachment: false,
            split,
        })
        .await
        .unwrap();
    let mut ids: Vec<_> = page.rows.into_iter().map(|r| r.id).collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn conversations_land_in_the_split_their_newest_message_implies() {
    let (db, a, _dir) = open().await;
    let listed = |mut m: MsgUpsert| {
        m.list_unsubscribe = Some("<https://x.test/u>".into());
        m
    };
    for m in [
        message(&a, "friend", "m1", "maya@home.org", 1),
        listed(message(&a, "digest", "m2", "hello@brand.com", 2)),
        // GitHub sends list headers too, but it is a notification.
        listed(message(&a, "github", "m3", "notifications@github.com", 3)),
        message(&a, "receipt", "m4", "no-reply@shop.com", 4),
        // A list the user answered is a conversation.
        listed(message(&a, "club", "m5", "club@lists.org", 5)),
        MsgUpsert {
            is_sent_by_me: true,
            ..message(&a, "club", "m6", "me@x.com", 6)
        },
    ] {
        db.messages_upsert(m).await.unwrap();
    }
    assert_eq!(
        threads_in(&db, &a, Some(InboxSplit::People)).await,
        ["club", "friend"]
    );
    assert_eq!(
        threads_in(&db, &a, Some(InboxSplit::Newsletters)).await,
        ["digest"]
    );
    assert_eq!(
        threads_in(&db, &a, Some(InboxSplit::Notifications)).await,
        ["github", "receipt"]
    );
    assert_eq!(
        threads_in(&db, &a, None).await.len(),
        5,
        "nothing is hidden overall"
    );
    let counts = db.split_counts(&[a]).await.unwrap();
    assert_eq!(
        (counts.people, counts.notifications, counts.newsletters),
        (2, 2, 1)
    );
}

/// What a tab of the user shows, oldest rule first.
async fn threads_in_tab(db: &sift::db::Db, account: &str, tab: &str) -> Vec<String> {
    let query = ThreadsQuery {
        account_ids: vec![account.into()],
        view: View::Inbox,
        cursor: None,
        limit: 50,
        unread_only: false,
        has_attachment: false,
        split: None,
    };
    let page = db.threads_query_in(query, Some(tab.into())).await.unwrap();
    let mut ids: Vec<_> = page.rows.into_iter().map(|r| r.id).collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn every_conversation_is_in_exactly_one_tab() {
    let (db, a, _dir) = open().await;
    for m in [
        message(&a, "friend", "m1", "maya@home.org", 1),
        message(&a, "client", "m2", "jo@acme.com", 2),
        // Matches both tabs, by two of its messages: the first tab has it.
        message(&a, "both", "m3", "jo@acme.com", 3),
        message(&a, "both", "m4", "no-reply@shop.com", 4),
        message(&a, "receipt", "m5", "no-reply@shop.com", 5),
        message(&a, "alert", "m6", "no-reply@bank.com", 6),
    ] {
        db.messages_upsert(m).await.unwrap();
    }
    let tab = |id: &str, name: &str, query: &str| sift::tabs::Tab {
        id: id.into(),
        name: name.into(),
        query: query.into(),
        ..Default::default()
    };
    let clients = tab("c", "Clients", "from:acme.com");
    let shop = tab("s", "Shop", "from:shop.com");
    sift::tabs::save(&db, vec![clients.clone(), shop.clone()])
        .await
        .unwrap();

    assert_eq!(threads_in_tab(&db, &a, "c").await, ["both", "client"]);
    assert_eq!(threads_in_tab(&db, &a, "s").await, ["receipt"]);
    assert_eq!(threads_in_tab(&db, &a, "rest").await, ["alert", "friend"]);
    assert_eq!(
        threads_in(&db, &a, Some(InboxSplit::People)).await,
        ["friend"]
    );
    assert_eq!(
        threads_in(&db, &a, Some(InboxSplit::Notifications)).await,
        ["alert"]
    );
    assert_eq!(threads_in(&db, &a, None).await.len(), 5);
    let ids = [a.clone()];
    let counts = db.split_counts(&ids).await.unwrap();
    assert_eq!((counts.people, counts.notifications), (1, 1));
    assert_eq!(counts.tabs["c"], 2);
    assert_eq!(counts.tabs["s"], 1);
    assert_eq!(
        sift::tabs::count(&db, &ids, "from:shop.com").await.unwrap(),
        2
    );

    // The order decides, and a tab that is gone gives back what it had.
    sift::tabs::save(&db, vec![shop, clients]).await.unwrap();
    assert_eq!(threads_in_tab(&db, &a, "s").await, ["both", "receipt"]);
    sift::tabs::save(&db, vec![]).await.unwrap();
    assert_eq!(threads_in_tab(&db, &a, "rest").await.len(), 5);
    assert!(threads_in_tab(&db, &a, "c").await.is_empty());
}

#[tokio::test]
async fn a_follow_up_ends_with_a_reply_and_only_with_a_reply() {
    let (db, a, _dir) = open().await;
    let now = sift::db::now_ms();
    let target = |t: &str| GestureTarget {
        account_id: a.clone(),
        thread_id: t.into(),
    };
    for t in ["waiting", "plain"] {
        db.messages_upsert(message(
            &a,
            t,
            &format!("{t}-1"),
            "maya@home.org",
            now - 1000,
        ))
        .await
        .unwrap();
    }
    let at = now + 86_400_000;
    sift::reminders::set(&db, &[target("waiting")], at, true)
        .await
        .unwrap();
    sift::reminders::set(&db, &[target("plain")], at, false)
        .await
        .unwrap();
    let open = || async {
        let rows = db
            .reminders_list(std::slice::from_ref(&a), false)
            .await
            .unwrap();
        let mut ids: Vec<_> = rows.into_iter().map(|r| r.thread_id).collect();
        ids.sort();
        ids
    };

    // The user's own message and old mail arriving late are not answers.
    db.messages_upsert(MsgUpsert {
        is_sent_by_me: true,
        ..message(&a, "waiting", "mine", "me@x.com", now + 5000)
    })
    .await
    .unwrap();
    db.messages_upsert(message(&a, "waiting", "old", "maya@home.org", now - 5000))
        .await
        .unwrap();
    assert_eq!(open().await, ["plain", "waiting"]);

    for t in ["waiting", "plain"] {
        db.messages_upsert(message(
            &a,
            t,
            &format!("{t}-2"),
            "maya@home.org",
            now + 9000,
        ))
        .await
        .unwrap();
    }
    assert_eq!(open().await, ["plain"], "an ordinary reminder stays");
}
