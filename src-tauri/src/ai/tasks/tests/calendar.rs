use super::*;
use crate::calendar::feed;
use crate::calendar::AgendaEvent;

const ZONE: &str = "Europe/Stockholm";

impl Fake {
    async fn event(&self, title: &str) -> AgendaEvent {
        let now = crate::db::now_ms();
        let user = crate::calendar::user_zone(ZONE);
        let week = feed::agenda(&self.state.db, now - 86_400_000, now + 8 * 86_400_000, user);
        let found = week.await.unwrap().into_iter().find(|e| e.title == title);
        found.unwrap()
    }

    async fn prepare(&self, title: &str) -> Result<Output, SiftError> {
        let event = self.event(title).await;
        self.run(Task::Prepare {
            account_ids: self.accounts.clone(),
            event: EventRef {
                calendar_id: event.calendar_id,
                uid: event.uid,
                start: event.when.start,
                timezone: ZONE.into(),
            },
        })
        .await
        .0
    }

    fn meeting_draft(&self, wish: &str) -> Task {
        Task::Draft {
            account_id: self.accounts[0].clone(),
            thread_account_id: None,
            thread_id: None,
            to: vec!["elin@bergjoinery.example".into()],
            subject: "Shelves".into(),
            wish: wish.into(),
            current_text: String::new(),
        }
    }
}

#[tokio::test]
async fn preparing_reads_recent_mail_with_the_people_and_nothing_else() {
    let fake =
        fake(&["It is about the booking screens [1].\n- Mei: three notes are open [1, 99]"]).await;
    let output = fake.prepare("Booking screens with Tern").await.unwrap();
    assert_eq!(output.sources.len(), 1, "only real, cited messages");
    let sent = fake.sent().await;
    assert_eq!(sent.len(), 1, "the model chooses no search");
    let (instructions, data) = &sent[0];
    assert_eq!(data["event"]["title"], "Booking screens with Tern");
    let people = data["event"]["people"].to_string();
    assert!(
        people.contains("mei@tern.example") && !people.contains("nora@"),
        "{people}"
    );
    let messages = data["messages"].as_array().unwrap();
    assert!(!messages.is_empty());
    for m in messages {
        let with = format!("{}{}", m["from"], m["to"]);
        assert!(with.contains("mei@tern") || with.contains("leila@"), "{m}");
    }
    assert!(!instructions.contains("Mei"), "the event is data too");
}

#[tokio::test]
async fn an_event_of_an_excluded_account_is_not_prepared() {
    let mut fake = fake(&["x"]).await;
    fake.config.excluded_accounts = vec![fake.accounts[0].clone()];
    // The other account may be read, but the event names this one.
    assert!(fake.prepare("Booking screens with Tern").await.is_err());
    fake.config.excluded_accounts = fake.accounts.clone();
    assert!(fake.prepare("Booking screens with Tern").await.is_err());
    assert!(fake.sent().await.is_empty());
}

#[tokio::test]
async fn an_event_without_others_asks_no_model() {
    let fake = fake(&["x"]).await;
    let output = fake.prepare("Choir").await.unwrap();
    assert!(output.text.starts_with("Nobody else"));
    assert!(fake.sent().await.is_empty());
}

#[tokio::test]
async fn free_times_go_along_only_when_the_wish_is_about_meeting() {
    let fake = fake(&["Hi", "Hi"]).await;
    let (first, _) = fake
        .run(fake.meeting_draft("suggest a call next week"))
        .await;
    first.unwrap();
    let (second, _) = fake
        .run(fake.meeting_draft("say thanks for the quote"))
        .await;
    second.unwrap();
    let sent = fake.sent().await;
    let free = &sent[0].1["free_times"];
    assert!(free["zone"].is_string());
    assert!(free["times"].as_array().is_some_and(|t| !t.is_empty()));
    let all = sent[0].1.to_string();
    assert!(
        !all.contains("Quarter numbers") && !all.contains("Choir"),
        "no event is sent: {all}"
    );
    assert!(sent[1].1.get("free_times").is_none());
}

/// Gets ready for a meeting of the demo calendar with a real model:
/// `SIFT_JUDGE_MODEL=opus cargo test --lib judge_prepare -- --ignored --nocapture`
#[tokio::test]
#[ignore = "needs Claude Code or Codex, signed in"]
async fn judge_prepare() {
    let mut fake = fake(&[]).await;
    let model = std::env::var("SIFT_JUDGE_MODEL").unwrap_or("sonnet".into());
    fake.config.provider = Some(if model.starts_with("gpt") {
        Provider::Codex
    } else {
        Provider::ClaudeCode
    });
    fake.config.model = model;
    for title in ["Booking screens with Tern", "Quarter numbers"] {
        let output = fake.prepare(title).await.unwrap();
        println!(
            "
=== {title}
{}
",
            output.text
        );
        for s in &output.sources {
            println!("[{}] {}: {} ({})", s.n, s.from, s.subject, s.thread_id);
        }
    }
}
