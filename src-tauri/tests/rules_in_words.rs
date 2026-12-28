//! A rule in words, the whole way: mail comes from the stand-in for Gmail,
//! through the sync, to a stand-in for the AI. What the rule does goes back to
//! Gmail, and so does the undo.
#[path = "support/mod.rs"]
mod support;

use serde_json::{json, Value};
use sift::ai::config::{AiConfig, Provider as Ai};
use sift::ai::providers::chatgpt::Session;
use sift::app_state::AppState;
use sift::db::Db;
use sift::dto::{MailRule, RuleAction, RuleCondition};
use sift::provider::imap::{conn::ImapPool, provider::GmailImapProvider};
use sift::provider::{Cursor, DbSink, Provider};
use sift::rules::{self, log, words};
use std::sync::Arc;
use support::fake_imap::FakeGmail;
use wiremock::{matchers::any, Mock, MockServer, ResponseTemplate};

struct Ctx {
    gmail: FakeGmail,
    ai: MockServer,
    state: AppState,
    account: String,
    provider: Arc<GmailImapProvider>,
    _dir: tempfile::TempDir,
}

impl Ctx {
    /// A mailbox that was imported, and an AI that says `answer` every time.
    async fn new(answer: Value) -> Self {
        let gmail = FakeGmail::start().await;
        let ai = MockServer::start().await;
        let event = json!({ "choices": [{ "delta": { "content": answer.to_string() } }] });
        let body = format!("data: {event}\n\ndata: [DONE]\n\n");
        Mock::given(any())
            .respond_with(ResponseTemplate::new(200).set_body_raw(body, "text/event-stream"))
            .mount(&ai)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let account = db.new_account("user@gmail.com", None, None).await.unwrap();
        let account = account.id;
        db.accounts_set_auth_kind(&account, "app_password")
            .await
            .unwrap();
        let pool = ImapPool::new(
            "user@gmail.com".into(),
            "goodpassword0000".into(),
            "127.0.0.1".into(),
            gmail.addr.port(),
            true,
        );
        let provider = Arc::new(GmailImapProvider::new(account.clone(), pool, db.clone()));
        let state = AppState::new(db.clone(), dir.path().to_path_buf());
        let shared: Arc<dyn Provider> = provider.clone();
        let mut providers = state.providers.write().await;
        providers.insert(account.clone(), shared);
        drop(providers);
        let sink = DbSink::new(db.clone());
        provider.full_sync(&sink, Default::default()).await.unwrap();
        db.accounts_set_state(&account, "partial").await.unwrap();
        let config = AiConfig {
            provider: Some(Ai::Local),
            model: "test".into(),
            base_url: ai.uri(),
            ..Default::default()
        };
        config.save(&db).await.unwrap();
        Self {
            gmail,
            ai,
            state,
            account,
            provider,
            _dir: dir,
        }
    }

    /// What Gmail delivers is always from the same day: here it is from now.
    async fn poll(&self) {
        let db = &self.state.db;
        let account = db.accounts_get(&self.account).await.unwrap().unwrap();
        let cursor = Cursor::parse(&account.history_id.unwrap_or_default());
        let sink = DbSink::new(db.clone());
        self.provider.partial_sync(&cursor, &sink).await.unwrap();
        db.write(|c| {
            Ok(c.execute(
                "UPDATE messages SET internal_date=? WHERE id IN (SELECT message_id FROM rule_queue)",
                [sift::db::now_ms()],
            )?)
        })
        .await
        .unwrap();
    }

    async fn drain(&self) {
        let db = &self.state.db;
        while sift::outbox::drain_one(db, &*self.provider, &self.account, true)
            .await
            .unwrap()
        {}
    }

    /// The labels Gmail has.
    fn on_gmail(&self, id: u64) -> Vec<String> {
        let mut labels = self.gmail.state.lock().unwrap().msgs[&id].labels.clone();
        labels.sort();
        labels
    }

    async fn requests(&self) -> Vec<Value> {
        let all = self.ai.received_requests().await.unwrap();
        all.iter()
            .map(|r| {
                let body: Value = r.body_json().unwrap();
                serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap()
            })
            .collect()
    }
}

#[tokio::test]
async fn synced_mail_is_labelled_archived_and_put_back_on_the_server_too() {
    let answer = json!({ "items": [{ "n": 1, "rule": "r1", "fit": "yes", "reason": "asks for an invoice" }] });
    let ctx = Ctx::new(answer).await;
    let db = ctx.state.db.clone();
    let label = ctx.provider.create_label("Invoices").await.unwrap();
    db.labels_upsert(&label).await.unwrap();
    let rule = MailRule {
        account_id: ctx.account.clone(),
        name: "Invoices".into(),
        enabled: true,
        match_mode: "all".into(),
        conditions: vec![
            RuleCondition::new("sender", "domain", "example.com"),
            RuleCondition::new("about", "means", "somebody who asks for an invoice"),
        ],
        actions: vec![
            RuleAction::new("addLabel", Some(&label.id)),
            RuleAction::new("archive", None),
        ],
        ..Default::default()
    };
    let rule = rules::save(&db, rule, None, vec![], true).await.unwrap();

    let inbox = vec!["INBOX".to_string()];
    let id = ctx
        .gmail
        .deliver("all", "Zoe", "Invoice for May?", inbox, true);
    ctx.poll().await;
    let report = rules::process_queue(&db, &ctx.account, false)
        .await
        .unwrap();
    assert!(report.wakes_ai && report.applied == 0);
    words::step(&ctx.state, &Session::default()).await.unwrap();
    let requests = ctx.requests().await;
    let mail = requests[0]["mail"].as_array().unwrap();
    assert_eq!(mail.len(), 1, "nothing that was there before");
    assert_eq!(mail[0]["from"], "Zoe <zoe@example.com>");
    let text = mail[0]["text"].as_str().unwrap();
    assert!(!text.is_empty(), "its text was fetched for that");

    ctx.drain().await;
    assert_eq!(ctx.on_gmail(id), ["Invoices"]);
    // The sync that follows changes nothing, and asks nothing.
    ctx.poll().await;
    rules::process_queue(&db, &ctx.account, false)
        .await
        .unwrap();
    words::step(&ctx.state, &Session::default()).await.unwrap();
    assert_eq!(ctx.requests().await.len(), 1);

    let did = log::of_rule(&db, &ctx.account, &rule.id).await.unwrap();
    assert_eq!(
        (did.len(), did[0].reason.as_str()),
        (1, "asks for an invoice")
    );
    assert_eq!(did[0].stays, None);
    assert_eq!(log::undo(&db, vec![did[0].id]).await.unwrap().undone, 1);
    ctx.drain().await;
    assert_eq!(ctx.on_gmail(id), ["INBOX"]);
    ctx.poll().await;
    let message = db
        .rule_message(&ctx.account, &format!("{id:x}"))
        .await
        .unwrap();
    assert!(message.unwrap().label_ids.contains(&"INBOX".to_string()));

    // A label that is renamed over IMAP has another id. The rule goes along.
    sift::labels::rename(&db, &ctx.account, &label.id, "To send", "g")
        .await
        .unwrap();
    let rule = db.rule_get(&ctx.account, &rule.id).await.unwrap().unwrap();
    assert_eq!(rule.actions[0].label_id.as_deref(), Some("imap:To send"));
}
