use super::*;
use crate::db::messages::MsgUpsert;
use crate::dto::{ActionKind, GestureTarget};

const NOW: i64 = 1_800_000_000_000;

struct Mailbox {
    db: Db,
    account: String,
    _dir: tempfile::TempDir,
}

async fn mailbox() -> Mailbox {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db
        .new_account("nora@harbor.example", None, None)
        .await
        .unwrap()
        .id;
    Mailbox {
        db,
        account,
        _dir: dir,
    }
}

impl Mailbox {
    /// A newsletter in the inbox, `days` old and already read.
    fn mail(&self, id: &str, name: &str, email: &str, days: i64) -> MsgUpsert {
        MsgUpsert {
            id: id.into(),
            account_id: self.account.clone(),
            thread_id: format!("t-{id}"),
            internal_date: NOW - days * DAY,
            from_name: Some(name.into()),
            from_email: Some(email.into()),
            to_json: r#"[{"n":null,"e":"nora@harbor.example"}]"#.into(),
            subject: "News".into(),
            list_unsubscribe: Some("<https://lists.example/leave>".into()),
            list_unsubscribe_post_value: Some("List-Unsubscribe=One-Click".into()),
            label_ids: vec!["INBOX".into()],
            ..Default::default()
        }
    }

    async fn put(&self, mails: impl IntoIterator<Item = MsgUpsert>) {
        for m in mails {
            let thread = m.thread_id.clone();
            self.db.messages_upsert(m).await.unwrap();
            self.db
                .recompute_thread(&self.account, &thread)
                .await
                .unwrap();
        }
    }

    async fn list(&self) -> Vec<Sender> {
        list_at(&self.db, std::slice::from_ref(&self.account), NOW)
            .await
            .unwrap()
    }

    async fn one(&self, key: &str) -> Sender {
        let all = self.list().await;
        all.into_iter().find(|s| s.key == key).expect(key)
    }

    fn sender(&self, key: &str) -> SenderRef {
        SenderRef {
            account_id: self.account.clone(),
            key: key.into(),
        }
    }

    /// As if the list had been left on that day.
    async fn left(&self, key: &str, days_ago: i64) {
        let key = key.to_string();
        change_left(&self.db, self.account.clone(), move |senders| {
            let sender = LeftSender {
                at: NOW - days_ago * DAY,
                name: "Shop".into(),
                address: key.clone(),
            };
            senders.insert(key, sender);
        })
        .await
        .unwrap();
    }
}

fn unread(m: MsgUpsert) -> MsgUpsert {
    MsgUpsert {
        is_unread: true,
        ..labelled(m, &["INBOX", "UNREAD"])
    }
}
fn labelled(m: MsgUpsert, labels: &[&str]) -> MsgUpsert {
    MsgUpsert {
        label_ids: labels.iter().map(|l| l.to_string()).collect(),
        ..m
    }
}

#[tokio::test]
async fn senders_are_counted_over_ninety_days() {
    let b = mailbox().await;
    b.put([
        unread(b.mail("1", "Shop", "news@shop.example", 1)),
        b.mail("2", "Shop", "News@Shop.example", 20),
        labelled(b.mail("3", "Shop", "news@shop.example", 30), &[]),
        // Thrown away: it was still sent, and it is not in the inbox.
        labelled(b.mail("4", "Shop", "news@shop.example", 40), &["TRASH"]),
        // Too old to count, but still in the inbox.
        b.mail("5", "Shop", "news@shop.example", 200),
        // Old and archived, junk, and a draft: none of them count.
        labelled(b.mail("6", "Shop", "news@shop.example", 201), &[]),
        labelled(b.mail("7", "Shop", "news@shop.example", 2), &["SPAM"]),
        MsgUpsert {
            is_draft: true,
            ..b.mail("8", "Shop", "news@shop.example", 2)
        },
        // No header, no bulk mail.
        MsgUpsert {
            list_unsubscribe: None,
            ..b.mail("9", "Accounts", "office@shop.example", 2)
        },
    ])
    .await;
    let all = b.list().await;
    assert_eq!(all.len(), 1, "{all:#?}");
    let s = &all[0];
    assert_eq!((s.received, s.read, s.inbox), (4, 3, 3));
    assert_eq!(s.name, "Shop");
    assert_eq!(s.last_at, Some(NOW - DAY));
    assert_eq!(s.message_id.as_deref(), Some("1"));
    assert!(!s.needed);
}

#[tokio::test]
async fn frequent_and_never_read_comes_first() {
    let b = mailbox().await;
    for (sender, count, read) in [("rare", 1, 0), ("read", 9, 9), ("ignored", 6, 0)] {
        for i in 0..count {
            let m = b.mail(
                &format!("{sender}{i}"),
                sender,
                &format!("news@{sender}.example"),
                i + 1,
            );
            b.put([if i < read { m } else { unread(m) }]).await;
        }
    }
    let names: Vec<String> = b.list().await.into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["ignored", "rare", "read"]);
}

#[tokio::test]
async fn people_are_left_out_and_careful_senders_are_marked() {
    let b = mailbox().await;
    b.put([
        b.mail("1", "Anna Berg", "anna@letters.example", 1),
        b.mail("2", "Shop", "hello@shop.example", 1),
        b.mail("3", "Type Weekly", "hello@type.example", 1),
        MsgUpsert {
            subject: "Your receipt".into(),
            ..b.mail("4", "Rail", "news@rail.example", 1)
        },
        b.mail("5", "Rail", "news@rail.example", 0),
        b.mail("6", "Harbour News", "news@harbour.example", 1),
        // Nora once wrote to Anna, and to the shop's desk.
        MsgUpsert {
            is_sent_by_me: true,
            list_unsubscribe: None,
            to_json: r#"[{"n":"Anna","e":"Anna@letters.example"}]"#.into(),
            cc_json: r#"[{"n":null,"e":"hello@shop.example"}]"#.into(),
            ..labelled(b.mail("7", "Nora", "nora@harbor.example", 400), &["SENT"])
        },
    ])
    .await;
    b.db.vip_set(&b.account, "news@harbour.example", true)
        .await
        .unwrap();
    let mut seen: Vec<(String, bool)> = b
        .list()
        .await
        .into_iter()
        .map(|s| (s.name, s.needed))
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        [
            ("Harbour News".to_string(), true),
            ("Rail".to_string(), true),
            ("Shop".to_string(), true),
            ("Type Weekly".to_string(), false),
        ]
    );
}

#[tokio::test]
async fn accounts_stay_apart() {
    let b = mailbox().await;
    let other =
        b.db.new_account("nora@post.example", None, None)
            .await
            .unwrap()
            .id;
    b.put([b.mail("1", "Shop", "news@shop.example", 1)]).await;
    b.db.messages_upsert(MsgUpsert {
        account_id: other.clone(),
        ..b.mail("2", "Shop", "news@shop.example", 2)
    })
    .await
    .unwrap();
    assert_eq!(b.list().await.len(), 1);
    let both = list_at(&b.db, &[b.account.clone(), other.clone()], NOW)
        .await
        .unwrap();
    assert_eq!(both.len(), 2);
    b.left("news@shop.example", 1).await;
    let both = list_at(&b.db, &[b.account.clone(), other], NOW)
        .await
        .unwrap();
    assert_eq!(
        both.iter().filter(|s| s.unsubscribed_at.is_some()).count(),
        1
    );
}

#[tokio::test]
async fn archiving_takes_only_conversations_the_sender_is_alone_in_and_can_be_undone() {
    let b = mailbox().await;
    b.put([
        b.mail("1", "Shop", "news@shop.example", 1),
        b.mail("2", "Shop", "news@shop.example", 300),
        b.mail("3", "Shop", "news@shop.example", 3),
        // A friend answered in this one.
        MsgUpsert {
            thread_id: "t-3".into(),
            list_unsubscribe: None,
            ..b.mail("4", "Anna", "anna@gmail.com", 2)
        },
        b.mail("5", "Type Weekly", "hello@type.example", 1),
    ])
    .await;
    assert_eq!(b.one("news@shop.example").await.inbox, 2);

    let found = inbox(&b.db, &[b.sender("news@shop.example")])
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].thread_ids, ["t-1", "t-2"]);
    assert_eq!(found[0].messages, 2);

    let targets: Vec<GestureTarget> = found[0]
        .thread_ids
        .iter()
        .map(|id| GestureTarget {
            account_id: b.account.clone(),
            thread_id: id.clone(),
        })
        .collect();
    let (_, failures) = crate::actions::apply_gesture(&b.db, "g1", &targets, &ActionKind::Archive)
        .await
        .unwrap();
    assert!(failures.is_empty());
    assert_eq!(b.one("news@shop.example").await.inbox, 0);
    assert!(inbox(&b.db, &[b.sender("news@shop.example")])
        .await
        .unwrap()
        .is_empty());
    assert_eq!(b.one("hello@type.example").await.inbox, 1);

    crate::actions::undo_gesture(&b.db, "g1").await.unwrap();
    assert_eq!(b.one("news@shop.example").await.inbox, 2);
}

#[tokio::test]
async fn a_list_that_was_left_stays_visible_and_says_when_it_still_writes() {
    let b = mailbox().await;
    b.put([b.mail("1", "Shop", "news@shop.example", 7)]).await;
    b.left("news@shop.example", 10).await;
    b.left("news@quiet.example", 100).await;

    let s = b.one("news@shop.example").await;
    assert_eq!(s.unsubscribed_at, Some(NOW - 10 * DAY));
    assert!(!s.still_writes, "three days later may have been on its way");
    b.put([b.mail("2", "Shop", "news@shop.example", 1)]).await;
    assert!(b.one("news@shop.example").await.still_writes);

    let quiet = b.one("news@quiet.example").await;
    assert_eq!((quiet.received, quiet.last_at), (0, None));
    assert!(quiet.unsubscribed_at.is_some() && !quiet.still_writes);
}

#[tokio::test]
async fn marking_by_hand_can_be_taken_back_and_forgets_removed_accounts() {
    let b = mailbox().await;
    b.put([b.mail("1", "Shop", "news@shop.example", 1)]).await;
    mark(&b.db, &b.account, "1", true).await.unwrap();
    assert!(b.one("news@shop.example").await.unsubscribed_at.is_some());
    mark(&b.db, &b.account, "1", false).await.unwrap();
    assert_eq!(b.one("news@shop.example").await.unsubscribed_at, None);
    assert!(mark(&b.db, &b.account, "nope", true).await.is_err());

    note_unsubscribed(&b.db, &b.account, "1").await;
    b.db.accounts_remove(&b.account).await.unwrap();
    let left = b.db.read(read_left).await.unwrap();
    assert!(left.is_empty());
}

#[tokio::test]
async fn a_rule_archives_what_a_sender_sends_from_now_on() {
    let b = mailbox().await;
    let list = r#"[{"n":"Sailors","e":"sailors@lists.example"}]"#;
    b.put([
        b.mail("1", "Shop", "news@shop.example", 1),
        MsgUpsert {
            to_json: list.into(),
            list_unsubscribe: Some("<mailto:sailors-request@lists.example>".into()),
            ..b.mail("2", "Tom Rey", "tom@rey.example", 1)
        },
    ])
    .await;
    let (rule, before) = archive_from_now_on(&b.db, &b.account, "1").await.unwrap();
    assert!(before.is_none());
    assert_eq!(rule.name, "Archive mail from Shop");
    let next = b.db.rule_message(&b.account, "1").await.unwrap().unwrap();
    assert!(crate::rules::matches(&rule, &next));
    assert!(b.one("news@shop.example").await.archived_by_rule);

    // Asking twice keeps one rule; a list is matched by its own address.
    let changed = crate::dto::MailRule {
        name: "Mine".into(),
        enabled: false,
        ..rule
    };
    b.db.rule_upsert(changed, None).await.unwrap();
    let (rule, before) = archive_from_now_on(&b.db, &b.account, "1").await.unwrap();
    assert!(
        rule.enabled && rule.name == "Mine",
        "what the user changed stays"
    );
    assert!(!before.unwrap().enabled);
    let (rule, _) = archive_from_now_on(&b.db, &b.account, "2").await.unwrap();
    assert_eq!(b.db.rules_list(&b.account).await.unwrap().len(), 2);
    assert_eq!(rule.name, "Archive mail from sailors");
    let next = b.db.rule_message(&b.account, "2").await.unwrap().unwrap();
    assert!(crate::rules::matches(&rule, &next));
    assert!(b.one("list:sailors@lists.example").await.archived_by_rule);
}

#[tokio::test]
async fn unsubscribing_without_a_safe_request_opens_nothing_and_stores_nothing() {
    let b = mailbox().await;
    b.put([
        // No trusted proof of who sent it, so Sift must not send a request.
        b.mail("1", "Shop", "news@shop.example", 1),
        MsgUpsert {
            list_unsubscribe: Some("<mailto:leave@type.example?subject=stop>".into()),
            list_unsubscribe_post_value: None,
            ..b.mail("2", "Type", "hello@type.example", 1)
        },
    ])
    .await;
    assert_eq!(
        unsubscribe(&b.db, &b.account, "1").await.unwrap(),
        Outcome::Website {
            url: "https://lists.example/leave".into(),
            detail: None
        }
    );
    assert_eq!(
        unsubscribe(&b.db, &b.account, "2").await.unwrap(),
        Outcome::Email {
            mailto: "mailto:leave@type.example?subject=stop".into()
        }
    );
    assert!(b.list().await.iter().all(|s| s.unsubscribed_at.is_none()));
}

#[test]
fn every_answer_becomes_an_honest_result() {
    let result = |url: Option<&str>, reason: Option<&str>, status| UnsubscribeResult {
        method: "open_link".into(),
        done: false,
        url: url.map(Into::into),
        mailto: None,
        reason: reason.map(Into::into),
        status,
        detail: None,
        targets: vec![],
    };
    let link = Some("https://a.example/u");
    let retry = |o: Outcome| match o {
        Outcome::Failed { retry, .. } => Some(retry),
        _ => None,
    };
    assert_eq!(
        outcome(UnsubscribeResult {
            done: true,
            ..result(None, None, Some(200))
        }),
        Outcome::Done
    );
    assert_eq!(
        retry(outcome(result(link, Some("unresolved"), None))),
        Some(true)
    );
    assert_eq!(
        retry(outcome(result(link, Some("post_failed"), None))),
        Some(true)
    );
    assert_eq!(
        retry(outcome(result(link, Some("blocked_target"), None))),
        Some(false)
    );
    assert_eq!(
        retry(outcome(result(None, Some("no_targets"), None))),
        Some(false)
    );
    for (reason, status, detail) in [
        (
            "post_failed",
            Some(410),
            Some("It answered with error 410."),
        ),
        ("redirected", Some(302), None),
        ("missing_post_value", None, None),
    ] {
        assert_eq!(
            outcome(result(link, Some(reason), status)),
            Outcome::Website {
                url: "https://a.example/u".into(),
                detail: detail.map(Into::into)
            }
        );
    }
}

/// 100 000 messages in one account: a fifth of them in the inbox, a third in
/// the last 90 days, two in three from 400 lists. Run with
/// `cargo test --release --lib cleanup -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "a measurement, not a check"]
async fn measure_a_large_mailbox() {
    let b = mailbox().await;
    let account = b.account.clone();
    b.db.write_manual(move |c| {
        let tx = c.unchecked_transaction()?;
        let mut message = tx.prepare(
            "INSERT INTO messages (id,account_id,thread_id,internal_date,from_name,from_email,to_json,subject,snippet,\
               list_unsubscribe,list_unsubscribe_post_value,auth_results,is_unread,is_sent_by_me,label_ids) \
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        )?;
        let mut label = tx.prepare("INSERT INTO message_labels VALUES (?,?,?)")?;
        let snippet = "A line of what the message says, as long as snippets are. ".repeat(3);
        let auth = "mx.example; dkim=pass header.d=lists.example header.s=s1; spf=pass; dmarc=pass ".repeat(5);
        for i in 0..100_000i64 {
            let id = format!("m{i:06}");
            let (sent, listed) = (i % 10 == 0, i % 3 != 0);
            let sender = i % 401;
            let mut labels = vec![];
            if sent { labels.push("SENT") }
            if !sent && i % 5 == 1 { labels.push("INBOX") }
            if i % 2 == 0 { labels.push("UNREAD") }
            let from = if listed { format!("news@list{sender}.example") } else { format!("person{sender}@work.example") };
            let link = format!("<https://click.list{sender}.example/u/{}>, <mailto:u-{i}-unsubscribe@bounce.example>", "x".repeat(180));
            message.execute(params![
                id, account, format!("t{}", i / 2 * 2 + i % 2), NOW - i * 270 * DAY / 100_000,
                format!("Sender {sender}"), from,
                format!(r#"[{{"n":"Someone","e":"person{}@work.example"}}]"#, i % 900),
                format!("Subject of message {i}"), snippet,
                (listed && !sent).then_some(link), listed.then_some("List-Unsubscribe=One-Click"), auth,
                (i % 2 == 0) as i32, sent as i32, serde_json::to_string(&labels)?,
            ])?;
            for l in labels { label.execute(params![account, id, l])?; }
        }
        drop((message, label));
        tx.commit()?;
        Ok(())
    }).await.unwrap();

    let account = b.account.clone();
    b.db.read(move |c| {
        for sql in [
            "SELECT m.id FROM message_labels l CROSS JOIN messages m ON m.account_id=l.account_id AND m.id=l.message_id WHERE l.account_id=?1 AND l.label_id='INBOX' AND m.is_draft=0",
            "SELECT m.id FROM messages m WHERE m.account_id=?1 AND m.internal_date>=5 AND m.list_unsubscribe<>'' AND m.is_draft=0",
        ] {
            let plan: Vec<String> = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?
                .query_map(params![account], |r| r.get(3))?
                .collect::<Result<_, _>>()?;
            println!("{plan:?}");
        }
        Ok(())
    }).await.unwrap();
    let account = b.account.clone();
    b.db.read(move |c| {
        let time = |what: &str, run: &mut dyn FnMut() -> usize| {
            let start = std::time::Instant::now();
            let n = run();
            println!("{what}: {n} in {:?}", start.elapsed());
        };
        for _ in 0..2 {
            let mut scan = Scan::default();
            time("inbox part", &mut || { scan_inbox(c, &mut scan, &account, &HashSet::from(["harbor.example".to_string()]), NOW - WINDOW).unwrap(); scan.groups.len() });
            time("window part", &mut || { scan_window(c, &mut scan, &account, &HashSet::from(["harbor.example".to_string()]), NOW - WINDOW).unwrap(); scan.groups.len() });
            time("written to", &mut || written_to(c, &account).unwrap().len());
            time("SQL only", &mut || c.query_row(
                "SELECT sum(length(m.to_json)+length(m.list_unsubscribe)+length(m.label_ids)) FROM messages m WHERE m.account_id=?1 AND m.internal_date>=?2",
                params![account, NOW - WINDOW], |r| r.get::<_, i64>(0)).unwrap() as usize);
        }
        Ok(())
    }).await.unwrap();
    for _ in 0..4 {
        let start = std::time::Instant::now();
        let rows = b.list().await;
        println!("list: {} senders in {:?}", rows.len(), start.elapsed());
        let all: Vec<SenderRef> = rows.iter().map(|s| b.sender(&s.key)).collect();
        let start = std::time::Instant::now();
        let found = inbox(&b.db, &all).await.unwrap();
        let threads: usize = found.iter().map(|f| f.thread_ids.len()).sum();
        println!("inbox: {threads} conversations in {:?}", start.elapsed());
    }
}

#[tokio::test]
async fn the_demo_mailbox_has_something_to_clean_up() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    crate::demo::seed(&db).await.unwrap();
    let accounts: Vec<String> = db
        .accounts_list()
        .await
        .unwrap()
        .into_iter()
        .map(|a| a.id)
        .collect();
    let all = list(&db, &accounts).await.unwrap();
    let names = |keep: fn(&&Sender) -> bool| -> Vec<&str> {
        all.iter().filter(keep).map(|s| s.name.as_str()).collect()
    };
    assert_eq!(
        names(|s| !s.needed && s.unsubscribed_at.is_none()),
        [
            "Cedar & Co",
            "Meridian Hotels",
            "Plotline Webinars",
            "Framework Digest",
            "Kettle Records",
            "Type Weekly",
            "runners",
            "The Slow Letter"
        ]
    );
    assert_eq!(names(|s| s.needed), ["Fjord Bank", "Print Works"]);
    assert_eq!(names(|s| s.still_writes), ["Halden Outdoor"]);
    assert_eq!(names(|s| s.unsubscribed_at.is_some()).len(), 2);
}
