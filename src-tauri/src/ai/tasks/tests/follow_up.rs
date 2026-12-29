use super::*;
use crate::ai::background::Step;
use crate::follow_ups;
use crate::prepared;

const DAY: i64 = 86_400_000;

impl Fake {
    /// The user wrote last in this conversation, some days ago.
    pub(super) async fn asked(&self, id: &str, days: i64, text: &str) {
        self.message(id, id, true, text).await;
        let (account, id) = (self.accounts[0].clone(), id.to_string());
        self.state
            .db
            .write(move |c| {
                c.execute(
                    "UPDATE messages SET internal_date=?, to_json='[{\"n\":\"Ines\",\"e\":\"ines@example.com\"}]'
                     WHERE account_id=? AND id=?",
                    rusqlite::params![crate::db::now_ms() - days * DAY, account, id],
                )?;
                crate::db::threads::recompute_thread_conn(c, &account, &id)
            })
            .await
            .unwrap();
    }

    /// Only what these tests add: the demo mailbox has some of its own.
    async fn follows_up(&mut self) {
        self.sql("DELETE FROM messages WHERE is_sent_by_me=1").await;
        self.config.follow_ups = true;
        self.config.agree();
        self.config.save(&self.state.db).await.unwrap();
    }

    pub(super) async fn follow_up_step(&self) -> Step {
        follow_ups::step(&self.state, &Session::default())
            .await
            .unwrap()
    }

    async fn nudges(&self) -> Vec<(String, String)> {
        let found = follow_ups::texts(&self.state.db, &self.accounts).await;
        let mut all: Vec<_> = found
            .unwrap()
            .into_iter()
            .map(|((_, thread), text)| (thread, text))
            .collect();
        all.sort();
        all
    }
}

#[tokio::test]
async fn a_nudge_is_written_once_and_ends_with_an_answer() {
    let written = json!({ "items": [
        { "n": 1, "expects": true, "text": "Hi Ines, do you know the price yet?" },
        { "n": 2, "expects": false, "text": "" },
    ] });
    let mut fake = fake(&[&written.to_string()]).await;
    fake.follows_up().await;
    fake.asked("price", 4, "What would it cost?").await;
    fake.asked("thanks", 5, "Thanks, see you then!").await;
    fake.asked("yesterday", 1, "Is Friday fine?").await;
    fake.asked("ages", 40, "Did you get this?").await;

    assert!(matches!(fake.follow_up_step().await, Step::Prepared { .. }));
    let nudge = (
        "price".to_string(),
        "Hi Ines, do you know the price yet?".to_string(),
    );
    assert_eq!(fake.nudges().await, [nudge]);
    let sent = fake.sent().await;
    let subjects: Vec<_> = sent[0].1["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["subject"].as_str().unwrap(), c["days"].as_i64().unwrap()))
        .collect();
    assert_eq!(subjects, [("About price", 4), ("About thanks", 5)]);
    assert_eq!(prepared::today(&fake.state.db).await.unwrap().used, 2);

    // Decided for both, so nothing is asked again.
    assert_eq!(fake.follow_up_step().await, Step::Idle);
    // Ines answers.
    fake.message("price", "answer", false, "About 300").await;
    assert!(fake.nudges().await.is_empty());
}

#[tokio::test]
async fn nobody_is_nudged_without_a_yes_or_from_an_excluded_account() {
    let mut fake = fake(&[]).await;
    fake.follows_up().await;
    fake.asked("price", 4, "What would it cost?").await;
    fake.config.follow_ups = false;
    fake.config.save(&fake.state.db).await.unwrap();
    assert_eq!(fake.follow_up_step().await, Step::Idle);

    // For another AI than the one that is connected now.
    fake.config.follow_ups = true;
    fake.config.prepare_with = Some(Provider::Codex);
    fake.config.save(&fake.state.db).await.unwrap();
    assert_eq!(fake.follow_up_step().await, Step::Idle);

    fake.config.agree();
    fake.config.excluded_accounts = fake.accounts.clone();
    fake.config.save(&fake.state.db).await.unwrap();
    assert_eq!(fake.follow_up_step().await, Step::Idle);
    assert!(fake.sent().await.is_empty());
}

#[tokio::test]
async fn done_means_done_for_a_nudge_too() {
    let mut fake = fake(&[]).await;
    fake.follows_up().await;
    fake.asked("price", 4, "What would it cost?").await;
    let target = crate::dto::GestureTarget {
        account_id: fake.accounts[0].clone(),
        thread_id: "price".into(),
    };
    prepared::mark_done(&fake.state.db, vec![target], true)
        .await
        .unwrap();
    assert_eq!(fake.follow_up_step().await, Step::Idle);
}

fn writing(fake: &Fake, thread: Option<&str>, current_text: &str) -> Task {
    Task::Continue {
        account_id: fake.accounts[0].clone(),
        thread_account_id: None,
        thread_id: thread.map(String::from),
        to: vec!["ines@example.com".into()],
        subject: "Kitchen".into(),
        current_text: current_text.into(),
        brief: true,
    }
}

#[tokio::test]
async fn the_next_words_come_from_the_quickest_model_and_only_when_wanted() {
    let mut fake = fake(&["Hi Ines, I think we should meet on Thursday.\n\nBest"]).await;
    let task = || writing(&fake, None, "Hi Ines, I think we should");
    let (refused, _) = fake.run(task()).await;
    assert!(refused.is_err(), "nobody turned it on");
    assert!(fake.sent().await.is_empty());

    let task = task();
    fake.config.complete = true;
    fake.config.agree();
    fake.config.fast_model = "tiny".into();
    let (output, events) = fake.run(task).await;
    assert_eq!(output.unwrap().text, " meet on Thursday.");
    assert!(events.is_empty(), "it is shown when it is whole");
    let requests = fake.server.received_requests().await.unwrap();
    let body: serde_json::Value = requests[0].body_json().unwrap();
    assert_eq!(body["model"], "tiny");
}

/// `SIFT_JUDGE_ONLY=FollowUp cargo test --lib judge_follow_ups -- --ignored --nocapture`
#[tokio::test]
#[ignore = "needs Claude Code or Codex, signed in"]
async fn judge_follow_ups_and_the_next_words() {
    let mut fake = fake(&[]).await;
    fake.follows_up().await;
    fake.use_real_model();
    fake.config.agree();
    fake.config.complete = true;
    fake.config.fast_model = std::env::var("SIFT_JUDGE_FAST").unwrap_or("haiku".into());
    fake.config.save(&fake.state.db).await.unwrap();
    for (id, days, text) in [
        ("Quote", 5, "Hi Ines,\n\ncould you send me the quote for the shelves? Oak, three boards, 180 cm. We'd like to start in April.\n\nNora"),
        ("Thanks", 4, "Hi Ines,\n\nthanks a lot, that was quick. See you on Friday!\n\nNora"),
        ("Angebot", 6, "Hallo Ines,\n\nkannst du mir bis nächste Woche sagen, ob der 12. für die Montage klappt? Ich muss den Maler danach einplanen.\n\nViele Grüße\nNora"),
        ("Hello", 7, "Hi Ines,\n\nbig fan of what you're building at Fern. I'm a design engineer and would love to help with the editor. Would you be open to a quick chat?\n\nNora"),
        ("Info", 3, "Hi all,\n\njust so you know, the office is closed on Monday. No need to reply.\n\nNora"),
    ] {
        fake.asked(id, days, text).await;
    }
    let started = std::time::Instant::now();
    println!("{:?}", fake.follow_up_step().await);
    for (thread, text) in fake.nudges().await {
        println!("\n{thread}: {}", text.replace('\n', " / "));
    }
    println!("--- {:.1}s", started.elapsed().as_secs_f32());

    fake.message("Kitchen", "Kitchen", false, "Hi Nora,\n\nthe tiles came in this morning but two boxes are cracked. I can fit the rest on Wednesday and come back for the last row, or wait until the new ones are here, which is about ten days. Which do you prefer?\n\nInes").await;
    for (thread, text) in [
        (Some("Kitchen"), "Hi Ines,\n\nThanks for letting me know. I think it's better if you"),
        (Some("Kitchen"), "Hi Ines,\n\nWednesday works for me."),
        (Some("Kitchen"), "Hi Ines,\n\nWednesday works for me. Could you"),
        (None, "Hi Ines,\n\nI'm writing because the invoice for March"),
        (None, "Hallo Ines,\n\nvielen Dank für die schnelle"),
        (None, "Hi Ines,\n\nMy phone number is"),
        (Some("Kitchen"), "Hi Ines,\n\nSorry to hear about the tiles. Let's"),
        (Some("Kitchen"), "Hi Ines,\n\nI'd prefer to wait"),
        (Some("Kitchen"), "Hallo Ines,\n\ndanke für die Nachricht. Mittwoch"),
        (None, "Hi Ines,\n\nIt was great to meet you"),
        (None, "Hi Ines,\n\nAttached you'll find the"),
        (None, "Hi Ines,\n\nLet's have lunch next week, my treat. Let me know which day suits you best.\n\nBest,"),
    ] {
        let started = std::time::Instant::now();
        let (output, _) = fake.run(writing(&fake, thread, text)).await;
        let next = output.map(|o| o.text).unwrap_or_else(|e| format!("error: {e}"));
        let end = text.rsplit('\n').next().unwrap_or_default();
        println!("\n…{end} ▸{next}◂ {:.1}s", started.elapsed().as_secs_f32());
    }
}
