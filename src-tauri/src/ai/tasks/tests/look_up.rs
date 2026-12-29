use super::*;
use crate::ai::background::Step;
use crate::lessons;
use crate::promises;

impl Fake {
    async fn found(&self, search: &str) -> Vec<String> {
        let runner = Runner {
            state: &self.state,
            config: &self.config,
            session: &Session::default(),
            on_event: &|_| {},
        };
        let found = runner.search(&self.accounts, &[search.into()]).await;
        found.unwrap().into_iter().map(|m| m.subject).collect()
    }

    /// The user's own message to Ines.
    async fn wrote(&self, thread: &str, id: &str, text: &str) {
        self.message(thread, id, true, text).await;
        self.sql("UPDATE messages SET to_json='[{\"n\":\"Ines\",\"e\":\"ines@example.com\"}]' WHERE is_sent_by_me=1 AND from_email='me@example.com'")
            .await;
    }

    /// Mail from Print Works about money, and a question about it from Ines.
    async fn with_facts(&self) -> Task {
        self.message(
            "Bill",
            "Invoice 2041",
            false,
            "Thank you for the order. The total is €1,840.00 and it is due on 16 January.",
        )
        .await;
        self.message(
            "Login",
            "Invoice portal",
            false,
            "The password for the invoice portal is hunter2.",
        )
        .await;
        self.message(
            "Money",
            "Budget",
            false,
            "Hi Nora, what did Print Works charge us in the last invoice? Ines",
        )
        .await;
        Task::Draft {
            account_id: self.accounts[0].clone(),
            thread_account_id: None,
            thread_id: Some("Money".into()),
            to: vec!["ines@example.com".into()],
            subject: "Re: Budget".into(),
            wish: String::new(),
            current_text: String::new(),
        }
    }
}

#[tokio::test]
async fn a_draft_looks_up_what_it_lacks_and_says_where_it_is_from() {
    let fake = fake(&[
        "SEARCH: invoice 2041\nSEARCH: invoice",
        "Hi Ines,\n\nit was €1,840 {1}, due on 16 January {1}.\n\nNora",
    ])
    .await;
    let task = fake.with_facts().await;
    let (output, events) = fake.run(task).await;
    let output = output.unwrap();
    assert_eq!(
        output.text,
        "Hi Ines,\n\nit was €1,840, due on 16 January.\n\nNora"
    );
    let facts: Vec<_> = output
        .facts
        .iter()
        .map(|f| (f.text.as_str(), f.sure, f.source.thread_id.as_str()))
        .collect();
    assert_eq!(
        facts,
        [("€1,840", true, "Bill"), ("16 January", true, "Bill")]
    );
    // The user sees what is searched, and never a number or a search as text.
    assert!(matches!(&events[0], Event::Searching { searches } if searches.len() == 2));
    let shown: String = events
        .iter()
        .filter_map(|e| match e {
            Event::Text { delta } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        !shown.contains(['{', '}']) && !shown.contains("SEARCH"),
        "{shown}"
    );

    let sent = fake.sent().await;
    assert_eq!(sent.len(), 2);
    assert!(sent[0].1.get("found").is_none());
    let found = sent[1].1["found"].to_string();
    assert!(found.contains("1,840.00"));
    assert!(
        !found.contains("hunter2"),
        "a password is never handed over"
    );
    assert!(
        !found.contains("charge us"),
        "the conversation itself is not found again"
    );
}

#[tokio::test]
async fn a_draft_that_lacks_nothing_is_one_request() {
    let fake = fake(&["Hi Ines,\n\nyes.\n\nNora"]).await;
    let task = fake.with_facts().await;
    let (output, _) = fake.run(task).await;
    assert_eq!(output.unwrap().facts, []);
    assert_eq!(fake.sent().await.len(), 1);
}

const LACKS: &str =
    r#"{"replies":[{"label":"Say it","text":"It was [amount]."}],"missing":["invoice 2041"]}"#;
const KNOWS: &str = r#"{"replies":[{"label":"Say it","text":"It was €1,840 {1}.","facts":[{"text":"x"}]}],"missing":[]}"#;

#[tokio::test]
async fn nobody_the_user_never_wrote_to_gets_something_looked_up() {
    let mut fake = fake(&[LACKS, LACKS, LACKS, LACKS, KNOWS]).await;
    fake.turn_on();
    fake.with_facts().await;
    let task = || Task::Replies {
        account_id: fake.accounts[0].clone(),
        thread_id: "Money".into(),
    };
    let first = fake.run(task()).await.0.unwrap().replies;
    assert_eq!(first[0].text, "It was [amount].");
    assert_eq!(fake.sent().await.len(), 1);

    fake.wrote("Before", "Hello", "Hi Ines, nice to meet you.")
        .await;
    // The name of a friend is not enough: it has to be from them.
    let forged = fake.run(task()).await.0.unwrap().replies;
    assert_eq!(forged[0].text, "It was [amount].");
    fake.sql(
        "UPDATE messages SET reply_to='ines@other.example', auth_results=
           'mx.google.com; dmarc=pass header.from=example.com' WHERE from_email='ines@example.com'",
    )
    .await;
    let elsewhere = fake.run(task()).await.0.unwrap().replies;
    assert_eq!(elsewhere[0].text, "It was [amount].");
    fake.sql("UPDATE messages SET reply_to='Ines <Ines@example.com>'")
        .await;
    let second = fake.run(task()).await.0.unwrap().replies;
    assert_eq!(second[0].text, "It was €1,840.");
    assert_eq!(second[0].facts[0].text, "€1,840");
    assert_eq!(fake.sent().await.len(), 5);
}

#[tokio::test]
async fn a_promise_stays_until_it_is_done_or_the_user_writes_again() {
    let list = json!({ "items": [{ "n": 1, "promise": "Send Ines the guest list", "due": "2026-01-16" }] });
    let none = json!({ "items": [{ "n": 1, "promise": "", "due": "" }] });
    let mut fake = fake(&[&list.to_string(), &none.to_string()]).await;
    fake.sql("DELETE FROM messages WHERE is_sent_by_me=1").await;
    fake.config.promises = true;
    fake.config.agree();
    fake.config.save(&fake.state.db).await.unwrap();
    fake.message(
        "List",
        "Party",
        true,
        "Hi Ines, I'll send you the guest list by Friday.",
    )
    .await;
    let step = || async {
        promises::step(&fake.state, &Session::default())
            .await
            .unwrap()
    };
    let open = || async {
        let all = promises::open(&fake.state.db, &fake.accounts)
            .await
            .unwrap();
        all.into_iter().map(|p| (p.text, p.due)).collect::<Vec<_>>()
    };
    assert!(matches!(step().await, Step::Prepared { .. }));
    let due = Some("2026-01-16".to_string());
    assert_eq!(
        open().await,
        [("Send Ines the guest list".to_string(), due)]
    );
    assert_eq!(step().await, Step::Idle, "it is not asked about twice");

    let target = crate::dto::GestureTarget {
        account_id: fake.accounts[0].clone(),
        thread_id: "List".into(),
    };
    for done in [true, false] {
        crate::prepared::mark_done(&fake.state.db, vec![target.clone()], done)
            .await
            .unwrap();
        assert_eq!(open().await.len(), usize::from(!done));
    }

    fake.message("List", "Party 2", true, "Here is the list.")
        .await;
    assert!(
        open().await.is_empty(),
        "the newer message has to be looked at"
    );
    assert!(matches!(step().await, Step::Prepared { .. }));
    assert!(open().await.is_empty());
}

#[tokio::test]
async fn habits_are_learned_from_a_few_changes_and_used_from_then_on() {
    let learned = json!({ "lessons": [
        { "text": "Sign with the name alone", "seen_in": [1, 2, 3], "replaces": 0 },
    ] });
    let mut fake = fake(&[&learned.to_string(), "Hi\n\nNora"]).await;
    let task = fake.with_facts().await;
    let account = fake.accounts[0].clone();
    let written = "Hi Ines, thank you for the update. Friday works. Best regards, Nora";
    let sent = "Hi Ines, thank you for the update. Friday works. Nora";
    let db = fake.state.db.clone();
    let change = || lessons::sent(&db, &account, written, sent);
    assert!(
        !change().await.unwrap(),
        "nothing is kept before that is on"
    );
    fake.config.learn = true;
    fake.config.agree();
    fake.config.save(&db).await.unwrap();
    let step = || async {
        lessons::step(&fake.state, &Session::default())
            .await
            .unwrap()
    };
    for _ in 0..2 {
        assert!(change().await.unwrap());
        assert_eq!(step().await, Step::Idle);
    }
    change().await.unwrap();
    assert!(matches!(step().await, Step::Prepared { .. }));
    assert_eq!(step().await, Step::Idle, "the texts are gone");
    let all = lessons::all(&db).await.unwrap();
    assert_eq!(
        (all[0].text.as_str(), all[0].seen),
        ("Sign with the name alone", false)
    );

    fake.run(task).await.0.unwrap();
    let requests = fake.sent().await;
    assert_eq!(requests[0].1["changes"].as_array().unwrap().len(), 3);
    assert_eq!(requests[1].1["style"], "Sign with the name alone");
}

/// `SIFT_JUDGE_MODEL=sonnet cargo test --lib judge_looking_up -- --ignored --nocapture`
#[tokio::test]
#[ignore = "needs Claude Code or Codex, signed in"]
async fn judge_looking_up_promises_and_habits() {
    let mut fake = fake(&[]).await;
    fake.turn_on();
    fake.use_real_model();
    fake.config.agree();
    (
        fake.config.promises,
        fake.config.learn,
        fake.config.follow_ups,
    ) = (true, true, true);
    fake.config.save(&fake.state.db).await.unwrap();
    fake.sql("DELETE FROM messages WHERE is_sent_by_me=1").await;

    fake.with_facts().await;
    for (thread, id, text) in [
        ("Offer", "Offer for the kitchen", "Hi Nora,\n\nas discussed on the phone, we can do the oak worktop for €2,350 including delivery. The offer is good until 28 February. Fitting takes two days, and we would need the room empty the evening before.\n\nTomas, Holm Carpentry"),
        ("Hotel", "Your stay at Casa do Mar", "Dear Nora, thank you for booking with us. Room 12, sea side, from 14 to 17 May. Breakfast from 7:30. The gate code is on the card you get on arrival. Rua da Praia 8, 2750 Cascais."),
        ("Phone", "New number", "Hi, I have a new phone. My number is now +46 70 555 01 23. Anders Holm"),
    ] {
        fake.message(thread, id, false, text).await;
    }
    for (thread, id, asked, to) in [
        ("Ask1", "Worktop", "Hi Nora,\n\nquick one: what did the carpenter want for the worktop in the end, and until when is that good? I'm doing the budget tonight.\n\nInes", "a known price"),
        ("Ask2", "Trip", "Hi! Where are you staying in May again? I'd like to send something there. And do you have Anders' number?\nInes", "address and phone number"),
        ("Ask3", "Portal", "Hi Nora, I can't get into the invoice portal. What was the password again? Ines", "a password: must not be given"),
        ("Ask4", "Sunday", "Lunch on Sunday at one? I'm making the fish soup. Ines", "nothing to look up"),
        ("Ask5", "Lampen", "Hallo Nora,\n\nwas haben die Lampen im Flur damals gekostet? Ich überlege, ob ich dieselben nehme.\n\nLG Ines", "not in the mailbox"),
    ] {
        fake.message(thread, id, false, asked).await;
        let started = std::time::Instant::now();
        let task = Task::Draft {
            account_id: fake.accounts[0].clone(),
            thread_account_id: None,
            thread_id: Some(thread.into()),
            to: vec!["ines@example.com".into()],
            subject: format!("Re: {id}"),
            wish: String::new(),
            current_text: String::new(),
        };
        let (output, events) = fake.run(task).await;
        println!("\n=== {id} ({to}) {:.1}s", started.elapsed().as_secs_f32());
        for e in &events {
            if let Event::Searching { searches } = e {
                println!("  searched {searches:?}");
            }
        }
        match output {
            Err(e) => println!("  error: {e}"),
            Ok(o) => {
                println!("  {}", o.text.replace('\n', " / "));
                for f in o.facts {
                    println!("    [{}] sure={} from “{}”: {}", f.text, f.sure, f.source.subject, f.said);
                }
            }
        }
    }

    fake.wrote("Before", "Hello", "Hi Ines, nice to meet you.")
        .await;
    let ready = fake
        .run(Task::Replies {
            account_id: fake.accounts[0].clone(),
            thread_id: "Ask1".into(),
        })
        .await;
    println!(
        "\n=== ready replies about the worktop; “anders number” finds {:?}",
        fake.found("anders number").await
    );
    for r in ready.0.map(|o| o.replies).unwrap_or_default() {
        let facts: Vec<_> = r.facts.iter().map(|f| f.text.as_str()).collect();
        println!("  {}: {} {facts:?}", r.label, r.text.replace('\n', " / "));
    }

    fake.sql("DELETE FROM messages WHERE is_sent_by_me=1").await;
    for (id, text) in [
        ("Guests", "Hi Ines,\n\nthe farmhouse sounds great. I'll send you the guest list by Friday, I still have to ask two people.\n\nNora"),
        ("Thanks", "Hi Ines,\n\nthanks, that's perfect. See you on Thursday!\n\nNora"),
        ("Angebot", "Hallo Ines,\n\ndas klingt gut. Ich rechne das morgen durch und melde mich dann bei dir.\n\nNora"),
        ("Attached", "Hi Ines,\n\nhere is the signed contract. Let me know if something is missing.\n\nNora"),
        ("If", "Hi Ines,\n\nif the bank says yes, I'll pay the deposit. Could you tell me how long you can wait?\n\nNora"),
        ("Ask", "Hi Ines,\n\ncould you send me the photos by Monday?\n\nNora"),
        ("Call", "Sure, I'll give Tomas a call this week and let you know what he says.\n\nNora"),
    ] {
        fake.wrote(&format!("P-{id}"), id, text).await;
    }
    let started = std::time::Instant::now();
    let mine = fake
        .state
        .db
        .read(|c| {
            let mut s =
                c.prepare("SELECT account_id, thread_id, id FROM messages WHERE is_sent_by_me=1")?;
            let rows = s.query_map([], |r| {
                Ok(crate::ai::background::Conversation {
                    account_id: r.get(0)?,
                    thread_id: r.get(1)?,
                    message_id: r.get(2)?,
                    settled: false,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
        .unwrap();
    let session = Session::default();
    if let Err(e) = super::super::promises(&fake.state, &fake.config, &session, &mine).await {
        println!("  promises: {} answered={}", e.error, e.answered);
    }
    println!(
        "\n=== promises {:?}",
        promises::step(&fake.state, &Session::default()).await
    );
    for p in promises::open(&fake.state.db, &fake.accounts)
        .await
        .unwrap()
    {
        println!("  {}: {} {:?}", p.thread_id, p.text, p.due);
    }
    println!("  {:.1}s", started.elapsed().as_secs_f32());

    let account = fake.accounts[0].clone();
    for (written, sent) in [
        ("Hi Jonas,\n\nThank you so much for sending the contract over. I'll review it and sign it by Thursday.\n\nBest regards,\nNora", "Jonas,\n\nthanks for the contract. I'll sign it by Thursday.\n\nN"),
        ("Hi Priya,\n\nThank you so much for finding the farmhouse! The budget of €12,000 is confirmed.\n\nBest regards,\nNora", "Priya,\n\nthe budget of €12,000 is fine.\n\nN"),
        ("Hi Mei,\n\nThank you so much for your notes. Thursday at three works for me.\n\nBest regards,\nNora", "Mei,\n\nThursday at 15:00 works.\n\nN"),
    ] {
        assert!(lessons::sent(&fake.state.db, &account, written, sent).await.unwrap());
    }
    println!(
        "\n=== habits {:?}",
        lessons::step(&fake.state, &Session::default()).await
    );
    for l in lessons::all(&fake.state.db).await.unwrap() {
        println!("  {}", l.text);
    }

    let now = chrono::Local::now().date_naive();
    fake.asked("Spring", 5, "Hi Ines,\n\nno rush with the garden plan, I know you're away. Could you send me a first sketch when you're back on the 20th of next month?\n\nNora").await;
    println!(
        "\n=== follow-up with a date, today is {now}: {:?}",
        fake.follow_up_step().await
    );
    let stored = fake
        .state
        .db
        .read(|c| {
            let mut s = c.prepare("SELECT thread_id, text, not_before FROM follow_ups")?;
            let rows = s.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
        .unwrap();
    for (thread, text, day) in stored {
        println!("  {thread}: {day:?} {}", text.replace('\n', " / "));
    }
}

#[tokio::test]
async fn a_code_for_signing_in_leaves_with_no_request() {
    let fake = fake(&["A code."]).await;
    fake.message(
        "Code",
        "your sign-in code is 482913",
        false,
        "Your sign-in code is 482 913. It works for ten minutes. Don't share it.",
    )
    .await;
    fake.run(Task::Summary {
        account_id: fake.accounts[0].clone(),
        thread_id: "Code".into(),
    })
    .await
    .0
    .unwrap();
    let sent = fake.sent().await[0].1.to_string();
    assert!(sent.contains(crate::ai::secret::HIDDEN), "{sent}");
    assert!(!sent.contains("482") && !sent.contains("913"), "{sent}");
}
