use super::*;

impl Fake {
    async fn act(&self, wish: &str, reading: bool) -> Result<serde_json::Value, SiftError> {
        let task = Task::Act {
            account_ids: self.accounts.clone(),
            wish: wish.into(),
            reading,
        };
        let output = self.run(task).await.0?;
        Ok(serde_json::to_value(output.plan).unwrap())
    }
}

fn change(search: &str, tab: &str, steps: serde_json::Value) -> String {
    json!({ "do": "change", "open": false, "search": search, "tab": tab, "steps": steps,
            "to": "", "subject": "", "say": "" })
    .to_string()
}

#[tokio::test]
async fn the_model_sees_the_wish_and_never_mail() {
    let answer = change("from:jonas", "", json!([{ "what": "archive" }]));
    let fake = fake(&[&answer]).await;
    let plan = fake.act("archive everything from jonas", false).await;
    let plan = plan.unwrap();
    assert_eq!(plan["kind"], "act");
    let targets = plan["targets"].as_array().unwrap();
    assert!(targets.iter().any(|t| t["threadId"] == "w-contract"));
    assert!(!plan["rows"].as_array().unwrap().is_empty());
    let sent = fake.sent().await;
    assert_eq!(sent.len(), 1);
    let everything = format!("{}{}", sent[0].0, sent[0].1);
    assert!(!everything.contains("Weber") && !everything.contains("countersign"));
    assert!(sent[0].1["labels"]
        .as_array()
        .unwrap()
        .contains(&json!("Invoices")));
}

#[tokio::test]
async fn a_tab_and_a_date_narrow_it_and_nothing_means_everything() {
    let archive = json!([{ "what": "archive" }]);
    let answers = [
        change("", "newsletters", archive.clone()),
        change("before:2020-01-01", "", archive.clone()),
        change("", "", archive),
    ];
    let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
    let fake = fake(&answers).await;
    let plan = fake.act("archive newsletters", false).await.unwrap();
    let ids: Vec<_> = plan["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["threadId"].as_str().unwrap().to_string())
        .collect();
    assert!(
        !ids.is_empty() && !ids.contains(&"w-contract".to_string()),
        "{ids:?}"
    );
    let old = fake
        .act("archive mail from before 2020", false)
        .await
        .unwrap();
    assert_eq!(old["targets"], json!([]));
    let all = fake.act("archive", false).await.unwrap_err().to_string();
    assert!(all.contains("which mail"), "{all}");
}

/// Old inbox mail is found behind any number of newer, archived ones.
#[tokio::test]
async fn archived_mail_does_not_use_up_the_limit() {
    let answer = change("from:shop", "", json!([{ "what": "archive" }]));
    let fake = fake(&[&answer]).await;
    let db = &fake.state.db;
    for i in 0..620 {
        let inbox = i < 5;
        db.messages_upsert(crate::db::messages::MsgUpsert {
            id: format!("s{i}"),
            account_id: fake.accounts[0].clone(),
            thread_id: format!("s{i}"),
            internal_date: 1_000 + i,
            subject: "Offer".into(),
            from_email: Some("news@shop.example".into()),
            label_ids: if inbox { vec!["INBOX".into()] } else { vec![] },
            ..Default::default()
        })
        .await
        .unwrap();
    }
    let plan = fake
        .act("archive everything from shop", false)
        .await
        .unwrap();
    assert_eq!(plan["targets"].as_array().unwrap().len(), 5);
    assert_eq!(plan["more"], false);
}

#[tokio::test]
async fn only_known_steps_labels_and_times_are_accepted() {
    let step = |s: serde_json::Value| change("from:jonas", "", json!([s]));
    let answers = [
        step(json!({ "what": "label", "label": "invoices" })),
        step(json!({ "what": "label", "label": "Made up" })),
        step(json!({ "what": "forwardToStranger" })),
        step(json!({ "what": "snooze", "until": "2020-01-01T09:00" })),
        step(json!({ "what": "snooze", "until": "2999-01-01T09:00" })),
    ];
    let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
    let fake = fake(&answers).await;
    let labelled = fake.act("x", false).await.unwrap();
    assert_eq!(labelled["steps"][0]["label"], "Invoices");
    let missing = fake.act("x", false).await.unwrap_err().to_string();
    assert!(missing.contains("Made up"));
    assert!(fake.act("x", false).await.is_err());
    assert!(
        fake.act("x", false).await.is_err(),
        "a time that has passed"
    );
    assert!(fake.act("x", false).await.unwrap()["steps"][0]["until"].is_i64());
}

#[tokio::test]
async fn this_only_means_the_open_conversation_when_there_is_one() {
    let write = json!({ "do": "write", "open": true, "search": "", "tab": "", "steps": [],
        "to": "Jonas", "subject": "Friday", "say": "Friday works" })
    .to_string();
    let fake = fake(&[&write, &write]).await;
    assert_eq!(
        fake.act("tell him friday works", true).await.unwrap()["open"],
        true
    );
    assert_eq!(
        fake.act("tell jonas friday works", false).await.unwrap()["open"],
        false
    );
}
