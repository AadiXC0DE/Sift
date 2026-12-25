use super::*;
use crate::db::attachments::AttPut;
use crate::db::messages::MsgUpsert;

struct Box {
    db: Db,
    work: String,
    home: String,
    _dir: tempfile::TempDir,
}

type Who<'a> = (&'a str, &'a str);
const NORA: Who = ("Nora Lindqvist", "nora@work.example");
const JONAS: Who = ("Jonas Weber", "jonas@brightline.example");
const PRIVATE: Who = ("Jonas Weber", "jonas.weber@post.example");

async fn mailbox() -> Box {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let work = db.new_account(NORA.1, None, None).await.unwrap().id;
    let home = db.new_account("nora@home.example", None, None).await;
    Box {
        db,
        work,
        home: home.unwrap().id,
        _dir: dir,
    }
}

impl Box {
    /// One message on a day. It is the user's own when it comes from Nora.
    async fn mail(&self, account: &str, thread: &str, day: i64, from: Who<'_>, to: &[Who<'_>]) {
        self.labelled(account, thread, day, from, to, "INBOX").await;
    }

    async fn labelled(
        &self,
        account: &str,
        thread: &str,
        day: i64,
        from: Who<'_>,
        to: &[Who<'_>],
        label: &str,
    ) {
        let list: Vec<_> = to
            .iter()
            .map(|(n, e)| serde_json::json!({ "n": n, "e": e }))
            .collect();
        self.db
            .messages_upsert(MsgUpsert {
                id: format!("{thread}-{day}"),
                account_id: account.into(),
                thread_id: thread.into(),
                internal_date: day * DAY,
                from_name: Some(from.0.into()),
                from_email: Some(from.1.into()),
                to_json: serde_json::to_string(&list[..1]).unwrap(),
                cc_json: serde_json::to_string(&list[1..]).unwrap(),
                subject: format!("About {thread}"),
                is_sent_by_me: from == NORA,
                label_ids: vec![label.into()],
                ..Default::default()
            })
            .await
            .unwrap();
    }

    async fn file(&self, message: &str, name: &str, mime: &str, content_id: Option<&str>) {
        self.db
            .attachments_put(AttPut {
                id: format!("{message}-{name}"),
                account_id: self.work.clone(),
                message_id: message.into(),
                gmail_att_id: None,
                part_id: name.into(),
                filename: Some(name.into()),
                mime: mime.into(),
                size: 1,
                content_id: content_id.map(str::to_string),
                is_inline: false,
                data: None,
            })
            .await
            .unwrap();
        let id = message.to_string();
        let set = move |c: &Connection| {
            Ok(c.execute("UPDATE messages SET has_attachments=1 WHERE id=?", [id])?)
        };
        self.db.write(set).await.unwrap();
    }

    async fn facts(&self, email: &str) -> Facts {
        let email = email.to_string();
        self.db.read(move |c| facts(c, &email)).await.unwrap()
    }

    async fn note(&self, email: &str) -> String {
        notes::about(&self.db, email)
            .await
            .unwrap()
            .unwrap_or_default()
    }
}

fn day(place: &Option<Place>) -> Option<i64> {
    place.as_ref().map(|p| p.at / DAY)
}

#[tokio::test]
async fn the_facts_come_from_both_sides_and_every_account() {
    let b = mailbox().await;
    b.mail(
        &b.work,
        "plan",
        10,
        NORA,
        &[("", "someone@else.example"), JONAS],
    )
    .await;
    b.mail(&b.work, "plan", 12, JONAS, &[NORA]).await;
    b.mail(
        &b.home,
        "dinner",
        20,
        ("Jonas Weber", "Jonas@Brightline.example"),
        &[NORA],
    )
    .await;
    b.mail(&b.work, "bill", 30, NORA, &[JONAS]).await;
    // An address that only contains this one, and mail that was thrown away.
    b.mail(
        &b.work,
        "other",
        40,
        NORA,
        &[("Not Jonas", "not.jonas@brightline.example")],
    )
    .await;
    b.labelled(&b.work, "junk", 5, JONAS, &[NORA], "SPAM").await;
    b.labelled(&b.work, "gone", 50, NORA, &[JONAS], "TRASH")
        .await;

    let f = b.facts(" JONAS@brightline.example").await;
    assert_eq!(f.email, "jonas@brightline.example");
    assert_eq!(day(&f.first), Some(10), "in Cc counts too");
    assert_eq!(day(&f.they_wrote), Some(20));
    assert_eq!(day(&f.you_wrote), Some(30));
    let threads: Vec<_> = f.conversations.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(threads, ["About bill", "About dinner", "About plan"]);
    assert_eq!(f.conversations[1].place.account_id, b.home);
    assert!(!f.more && f.others.is_empty());

    let stranger = b.facts("nobody@x.example").await;
    assert_eq!((stranger.first, stranger.conversations.len()), (None, 0));
}

#[tokio::test]
async fn files_are_named_once_without_invitations_and_signatures() {
    let b = mailbox().await;
    b.mail(&b.work, "plan", 10, JONAS, &[NORA]).await;
    b.mail(&b.work, "plan", 12, NORA, &[JONAS]).await;
    b.file("plan-10", "offer.pdf", "application/pdf", None)
        .await;
    b.file("plan-10", "logo.png", "image/png", Some("sig"))
        .await;
    b.file("plan-10", "invite.ics", "text/calendar", None).await;
    b.file("plan-12", "offer.pdf", "application/pdf", None)
        .await;
    b.file("plan-12", "photo.jpg", "image/jpeg", None).await;
    let files = b.facts(JONAS.1).await.files;
    let names: Vec<_> = files
        .iter()
        .map(|f| (f.name.as_str(), f.place.at / DAY))
        .collect();
    assert_eq!(names, [("offer.pdf", 12), ("photo.jpg", 12)]);
}

#[tokio::test]
async fn another_address_counts_when_the_known_one_named_it() {
    let b = mailbox().await;
    b.mail(&b.work, "plan", 10, JONAS, &[NORA]).await;
    b.mail(&b.work, "plan", 11, JONAS, &[NORA, PRIVATE]).await;
    b.mail(&b.home, "beach", 40, PRIVATE, &[NORA]).await;
    b.mail(&b.home, "beach", 41, NORA, &[PRIVATE]).await;
    // The user has not taken part in the conversation that says so.
    assert!(b.facts(JONAS.1).await.others.is_empty());
    b.mail(&b.work, "plan", 12, NORA, &[JONAS, PRIVATE]).await;

    let known = b.facts(JONAS.1).await;
    assert_eq!(known.others, [PRIVATE.1]);
    assert_eq!(day(&known.they_wrote), Some(40), "both addresses count");
    let other = b.facts(PRIVATE.1).await;
    assert_eq!(other.others, [JONAS.1], "and it works from either side");
    assert_eq!(day(&other.first), Some(10));
}

#[tokio::test]
async fn somebody_who_only_uses_the_name_stays_a_stranger() {
    let b = mailbox().await;
    let fake: Who = ("Jonas Weber", "jonas@brightline-pay.example");
    b.mail(&b.work, "plan", 10, JONAS, &[NORA]).await;
    b.mail(&b.work, "plan", 11, NORA, &[JONAS]).await;
    // In the same conversation, naming the real one, and answered.
    b.mail(&b.work, "plan", 20, fake, &[NORA, JONAS]).await;
    b.mail(&b.work, "plan", 21, NORA, &[fake, JONAS]).await;
    notes::write(&b.db, &[JONAS.1.into()], "Pays on time")
        .await
        .unwrap();
    assert!(b.facts(fake.1).await.others.is_empty());
    assert!(b.facts(JONAS.1).await.others.is_empty());
    assert_eq!(b.note(fake.1).await, "");
}

#[tokio::test]
async fn a_note_is_kept_once_for_a_person_and_goes_when_it_is_emptied() {
    let b = mailbox().await;
    b.mail(&b.work, "plan", 10, JONAS, &[NORA]).await;
    b.mail(&b.work, "plan", 11, JONAS, &[NORA, PRIVATE]).await;
    b.mail(&b.home, "beach", 40, PRIVATE, &[NORA]).await;
    let both = [PRIVATE.1.to_string(), JONAS.1.to_string()];
    // Written for each address before they were known to belong together.
    notes::write(&b.db, &both[..1], "Has a boat").await.unwrap();
    notes::write(&b.db, &both[1..], "Prefers calls\n")
        .await
        .unwrap();
    b.mail(&b.work, "plan", 12, NORA, &[JONAS]).await;
    let note = b.note("JONAS@brightline.example").await;
    assert!(
        note.contains("Has a boat") && note.contains("Prefers calls"),
        "{note}"
    );

    notes::write(&b.db, &both, "Has a boat, prefers calls")
        .await
        .unwrap();
    for email in &both {
        assert_eq!(b.note(email).await, "Has a boat, prefers calls");
    }
    let rows = || {
        b.db.read(|c| {
            Ok(c.query_row("SELECT count(*) FROM person_notes", [], |r| {
                r.get::<_, i64>(0)
            })?)
        })
    };
    assert_eq!(rows().await.unwrap(), 1);
    notes::write(&b.db, &both, " \n").await.unwrap();
    assert_eq!(rows().await.unwrap(), 0);
    assert!(notes::write(&b.db, &both, &"x".repeat(4_001))
        .await
        .is_err());
    assert!(notes::write(&b.db, &["nobody".into()], "x").await.is_err());
}

#[tokio::test]
async fn the_next_meeting_is_one_that_both_go_to() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    crate::demo::seed(&db).await.unwrap();
    let user = crate::calendar::user_zone("Europe/Stockholm");
    let tomas = person(&db, "tomas@harborstudio.example", user)
        .await
        .unwrap();
    let meeting = tomas.meeting.unwrap();
    assert!(meeting.when.end > crate::db::now_ms());
    assert!(["Morning round", "Interview for product designer"].contains(&meeting.title.as_str()));
    let elin = person(&db, "elin@bergjoinery.example", user).await.unwrap();
    assert!(elin.meeting.is_none() && elin.facts.they_wrote.is_none());
    assert!(elin.facts.you_wrote.is_some());
}

#[tokio::test]
async fn who_the_user_wrote_to_follows_the_sent_mail() {
    let b = mailbox().await;
    let rows = || {
        let read = |c: &Connection| {
            let mut s =
                c.prepare("SELECT address || ' ' || (at / 86400000) FROM sent_to ORDER BY 1")?;
            let rows = s.query_map([], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.join(", "))
        };
        b.db.read(read)
    };
    let run = |sql: &'static str| b.db.write(move |c| Ok(c.execute(sql, [])?));
    b.mail(&b.work, "plan", 10, NORA, &[JONAS, PRIVATE]).await;
    b.mail(&b.work, "plan", 11, JONAS, &[NORA]).await;
    let both = "jonas.weber@post.example 10, jonas@brightline.example 10";
    assert_eq!(rows().await.unwrap(), both);
    b.mail(&b.work, "plan", 10, NORA, &[JONAS, PRIVATE]).await;
    assert_eq!(rows().await.unwrap(), both, "written again by a sync");
    b.mail(&b.work, "plan", 10, NORA, &[JONAS]).await;
    assert_eq!(rows().await.unwrap(), "jonas@brightline.example 10");
    // Lists nobody can read never stop a message from being stored.
    run("UPDATE messages SET to_json='[', cc_json='[1,\"x\",{},{\"e\":null}]' WHERE is_sent_by_me=1")
        .await
        .unwrap();
    assert_eq!(rows().await.unwrap(), "");
    b.mail(&b.work, "plan", 10, NORA, &[JONAS]).await;
    run("DELETE FROM messages WHERE is_sent_by_me=1")
        .await
        .unwrap();
    assert_eq!(rows().await.unwrap(), "");
}

/// 100,000 messages: a quarter sent, a colleague in thousands of them, a robot
/// that wrote 30,000, and hundreds of other people.
async fn large() -> Box {
    let b = mailbox().await;
    let (work, home) = (b.work.clone(), b.home.clone());
    b.db.write(move |c| {
        let mut message = c.prepare(
            "INSERT INTO messages (id,account_id,thread_id,internal_date,from_name,from_email,to_json,cc_json,subject,snippet,has_attachments,is_sent_by_me)
             VALUES (?,?,?,?,?,?,?,?,'About things','words words words words words words words words words words',?,?)",
        )?;
        for i in 0..100_000i64 {
            let account = if i % 5 == 0 { &home } else { &work };
            let other = i * 7919 % 900;
            let person = match i % 10 {
                0..=2 => ("Build Robot".to_string(), "notifications@robot.example".to_string()),
                3 => (JONAS.0.to_string(), JONAS.1.to_string()),
                _ => (format!("Person Number{other}"), format!("person{other}@firm{}.example", other % 40)),
            };
            let mine = i % 4 == 1;
            let (from, to) = if mine {
                ((NORA.0.to_string(), NORA.1.to_string()), person)
            } else {
                (person, (NORA.0.to_string(), NORA.1.to_string()))
            };
            let to = serde_json::json!([{ "n": to.0, "e": to.1, "me": null }]).to_string();
            let cc = serde_json::json!([
                { "n": format!("Person Number{}", i % 700), "e": format!("person{}@firm1.example", i % 700), "me": null },
                { "n": "Somebody Else", "e": "somebody.else@another-firm.example", "me": null }
            ])
            .to_string();
            message.execute(params![
                format!("m{i}"), account, format!("t{}", i / 3), i * 600_000, from.0, from.1, to, cc,
                i % 8 == 0, mine
            ])?;
        }
        c.execute_batch(
            "INSERT INTO threads (account_id,id,last_message_at,first_message_at)
             SELECT account_id, thread_id, max(internal_date), min(internal_date) FROM messages GROUP BY account_id, thread_id;",
        )?;
        Ok(())
    })
    .await
    .unwrap();
    b
}

/// `cargo test --lib people::tests::a_card_opens -- --ignored --nocapture`
#[tokio::test]
#[ignore = "fills a large mailbox to measure"]
async fn a_card_opens_fast_in_a_large_mailbox() {
    let b = large().await;
    for email in [
        JONAS.1,
        "notifications@robot.example",
        "person5@firm5.example",
        "nobody@x.example",
    ] {
        let mut times = vec![];
        for _ in 0..20 {
            let started = std::time::Instant::now();
            let found = person(&b.db, email, Tz::UTC).await.unwrap();
            times.push(started.elapsed().as_secs_f64() * 1_000.0);
            assert_eq!(found.facts.first.is_none(), email.starts_with("nobody"));
        }
        let first = times[0];
        times.sort_by(f64::total_cmp);
        println!(
            "{email}: first {first:.1} ms, median {:.1} ms, worst {:.1} ms",
            times[10], times[19]
        );
    }
    let started = std::time::Instant::now();
    b.db.write(|c| {
        let sql = include_str!("../db/migrations/0022_people.sql");
        c.execute_batch("DROP TABLE person_notes; DROP INDEX messages_from_idx; DROP VIEW sent_recipients; DROP TRIGGER sent_to_new; DROP TRIGGER sent_to_changed; DROP TABLE sent_to;")?;
        Ok(c.execute_batch(sql)?)
    })
    .await
    .unwrap();
    println!("migration: {} ms", started.elapsed().as_millis());
    let size = b.db.read(|c| {
        let mut s = c.prepare("SELECT name, sum(pgsize)/1024 FROM dbstat WHERE name LIKE 'messages_from%' OR name LIKE 'sent_to%' GROUP BY name")?;
        let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    });
    println!("KB: {:?}", size.await);
}

#[tokio::test]
async fn the_lookups_use_their_indexes_alone() {
    let b = mailbox().await;
    let plans = b.db.read(|c| {
        let plan = |sql: &str| -> Result<String> {
            let mut s = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
            let rows = s.query_map([], |r| r.get::<_, String>(3))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.join("; "))
        };
        let from = plan(&format!(
            "SELECT m.id FROM messages m INDEXED BY messages_from_idx {KEPT} WHERE lower(m.from_email)='a' ORDER BY m.internal_date DESC"
        ))?;
        let sent = plan(&format!(
            "SELECT m.id FROM sent_to x CROSS JOIN messages m ON m.account_id=x.account_id AND m.id=x.message_id {KEPT} WHERE x.address='a' ORDER BY x.at DESC"
        ))?;
        Ok([from, sent])
    });
    let [from, sent] = plans.await.unwrap();
    assert!(
        from.starts_with("SEARCH m USING INDEX messages_from_idx (<expr>=?)"),
        "{from}"
    );
    assert!(
        sent.starts_with("SEARCH x USING PRIMARY KEY (address=?)"),
        "{sent}"
    );
    for plan in [from, sent] {
        assert!(!plan.contains("TEMP B-TREE"), "{plan}");
    }
}
