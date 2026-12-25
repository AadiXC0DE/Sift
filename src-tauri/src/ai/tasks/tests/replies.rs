use super::*;

const TWO: &str = r#"{"replies":[{"label":"I'll sign it","text":"Hi Jonas,\n\nI'll sign it today.\n\nNora"},{"label":"Not yet","text":"Not yet."}]}"#;

impl Fake {
    async fn replies(&self, name: &str) -> Result<Vec<ReplyIdea>, SiftError> {
        let (account_id, thread_id) = self.thread(name).await;
        let task = Task::Replies {
            account_id,
            thread_id,
        };
        Ok(self.run(task).await.0?.replies)
    }
}

#[tokio::test]
async fn replies_are_only_prepared_when_that_is_turned_on() {
    let mut fake = fake(&[TWO]).await;
    assert!(fake.replies("contract").await.is_err());
    assert!(fake.sent().await.is_empty(), "nothing leaves before that");
    fake.config.ready_replies = true;
    let ready = fake.replies("contract").await.unwrap();
    assert_eq!(ready[0].label, "I'll sign it");
    let (instructions, data) = &fake.sent().await[0];
    assert_eq!(data["to"][0], "jonas@brightline.example");
    assert!(data["conversation"][0]["text"]
        .as_str()
        .unwrap()
        .contains("countersign"));
    assert!(!instructions.contains("countersign"));
}

#[tokio::test]
async fn nothing_is_prepared_after_the_users_own_message_or_past_the_daily_limit() {
    let mut fake = fake(&[TWO]).await;
    fake.config.ready_replies = true;
    // The user wrote last here.
    assert!(fake.replies("shelves").await.unwrap().is_empty());
    let today = chrono::Local::now().date_naive();
    let db = &fake.state.db;
    db.setting_set_raw("ai_ready_count", &format!("{today} 50"))
        .await
        .unwrap();
    assert!(fake.replies("contract").await.unwrap().is_empty());
    assert!(fake.sent().await.is_empty());
    // Another day starts again.
    db.setting_set_raw("ai_ready_count", "2020-01-01 50")
        .await
        .unwrap();
    assert_eq!(fake.replies("contract").await.unwrap().len(), 2);
}

#[tokio::test]
async fn going_on_keeps_the_break_before_a_new_paragraph() {
    let fake = fake(&["\n\nBest,\nNora\n"]).await;
    let (account_id, thread_id) = fake.thread("contract").await;
    let (output, events) = fake
        .run(Task::Continue {
            account_id,
            thread_account_id: None,
            thread_id: Some(thread_id),
            to: vec!["jonas@brightline.example".into()],
            subject: "Re: contract".into(),
            current_text: "I'll sign it tomorrow.".into(),
        })
        .await;
    assert_eq!(output.unwrap().text, "\n\nBest,\nNora");
    assert!(matches!(&events[0], Event::Text { .. }));
    let sent = fake.sent().await;
    assert_eq!(sent[0].1["current_text"], "I'll sign it tomorrow.");
}
