//! Tabs described in words, the whole way: mail comes from the stand-in for
//! Gmail, through the sync, to a stand-in for the AI and into the list.
#[path = "support/mod.rs"]
mod support;

use serde_json::{json, Value};
use sift::ai::config::{AiConfig, Provider as Ai};
use sift::ai::providers::chatgpt::Session;
use sift::app_state::AppState;
use sift::db::Db;
use sift::dto::{ThreadsQuery, View};
use sift::notify::{arrived, NotificationRequest};
use sift::provider::imap::{conn::ImapPool, provider::GmailImapProvider};
use sift::provider::{Cursor, DbSink, NewMail, PartialOutcome, Provider};
use sift::runtime::RuntimeHost;
use sift::sorting;
use sift::tabs::{self, Tab, REST};
use std::sync::{Arc, Mutex};
use support::fake_imap::FakeGmail;
use wiremock::{matchers::any, Mock, MockServer, ResponseTemplate};

/// When everything the stand-in delivers arrives.
const DELIVERED: i64 = 1_786_526_400_000;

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
        Mock::given(any())
            .respond_with(ResponseTemplate::new(200).set_body_raw(
                format!("data: {event}\n\ndata: [DONE]\n\n"),
                "text/event-stream",
            ))
            .mount(&ai)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let account = db.new_account("user@gmail.com", None, None).await.unwrap();
        let account = account.id;
        db.accounts_set_auth_kind(&account, "app_password")
            .await
            .unwrap();
        db.write(|c| Ok(c.execute("UPDATE accounts SET created_at=1", [])?))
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
        let state = AppState::new(db, dir.path().to_path_buf());
        let shared: Arc<dyn Provider> = provider.clone();
        state
            .providers
            .write()
            .await
            .insert(account.clone(), shared);
        let ctx = Self {
            gmail,
            ai,
            state,
            account,
            provider,
            _dir: dir,
        };
        ctx.import().await;
        ctx
    }

    async fn import(&self) {
        let sink = DbSink::new(self.state.db.clone());
        self.provider
            .full_sync(&sink, Default::default())
            .await
            .unwrap();
    }

    async fn poll(&self) -> Vec<NewMail> {
        let db = &self.state.db;
        let account = db.accounts_get(&self.account).await.unwrap().unwrap();
        let cursor = Cursor::parse(&account.history_id.unwrap_or_default());
        let sink = DbSink::new(db.clone());
        match self.provider.partial_sync(&cursor, &sink).await.unwrap() {
            PartialOutcome::Synced { new_inbox, .. } => new_inbox,
            PartialOutcome::NeedsFull => panic!("the cursor was good"),
        }
    }

    /// Save a tab in words. It began just before the newest mail arrives.
    async fn sorts_into(&self, name: &str, words: &str) {
        let db = &self.state.db;
        let config = AiConfig {
            provider: Some(Ai::Local),
            model: "test".into(),
            base_url: self.ai.uri(),
            ..Default::default()
        };
        config.save(db).await.unwrap();
        let tab = Tab {
            id: name.into(),
            name: name.into(),
            words: Some(words.into()),
            ..Default::default()
        };
        sorting::save(db, tab, vec![]).await.unwrap();
        let mut config = AiConfig::load(db).await.unwrap();
        config.sort_since = DELIVERED - 1;
        config.save(db).await.unwrap();
    }

    async fn sort(&self) {
        sorting::step(&self.state, &Session::default())
            .await
            .unwrap();
    }

    async fn listed(&self, tab: &str) -> Vec<String> {
        let query = ThreadsQuery {
            account_ids: vec![self.account.clone()],
            view: View::Inbox,
            cursor: None,
            limit: 500,
            unread_only: false,
            has_attachment: false,
            split: None,
        };
        let db = &self.state.db;
        let page = db.threads_query_in(query, Some(tab.into())).await.unwrap();
        page.rows.into_iter().map(|r| r.subject).collect()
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

    fn label(&self, id: u64, labels: &[&str]) {
        let mut st = self.gmail.state.lock().unwrap();
        let labels = labels.iter().map(|l| l.to_string()).collect();
        st.touch(id, |m| m.labels = labels);
    }
}

#[tokio::test]
async fn synced_mail_is_sorted_once_and_stays_sorted_through_later_syncs() {
    let answer = json!({ "items": [{ "n": 1, "tab": "t1", "reason": "asks for your deck" }] });
    let ctx = Ctx::new(answer).await;
    ctx.sorts_into("Investors", "Who wants to invest").await;
    ctx.sort().await;
    assert!(ctx.requests().await.is_empty(), "nothing older is sent");

    let inbox = vec!["INBOX".to_string()];
    let id = ctx
        .gmail
        .deliver("all", "Zoe", "Your deck, please", inbox, true);
    ctx.poll().await;
    assert!(ctx.listed(REST).await.contains(&"Your deck, please".into()));
    ctx.sort().await;
    let requests = ctx.requests().await;
    let mail = requests[0]["mail"].as_array().unwrap();
    assert_eq!(mail.len(), 1);
    assert_eq!(mail[0]["from"], "Zoe <zoe@example.com>");
    assert!(
        !mail[0]["text"].as_str().unwrap().is_empty(),
        "its text was fetched for that"
    );
    assert_eq!(ctx.listed("Investors").await, ["Your deck, please"]);
    assert!(!ctx.listed(REST).await.contains(&"Your deck, please".into()));

    // Read elsewhere, archived, back in the inbox, and imported anew.
    ctx.gmail.set_flag(id, "\\Seen", true);
    ctx.poll().await;
    assert_eq!(ctx.listed("Investors").await.len(), 1);
    ctx.label(id, &[]);
    ctx.poll().await;
    assert!(ctx.listed("Investors").await.is_empty(), "archived");
    ctx.label(id, &["INBOX"]);
    ctx.poll().await;
    ctx.gmail.renumber("all");
    ctx.import().await;
    assert_eq!(ctx.listed("Investors").await, ["Your deck, please"]);
    ctx.sort().await;
    assert_eq!(ctx.requests().await.len(), 1, "it is decided");

    // Deleted for good on the server: nothing about it is left here.
    ctx.gmail.state.lock().unwrap().msgs.remove(&id);
    ctx.gmail.renumber("all");
    ctx.import().await;
    assert!(ctx.listed("Investors").await.is_empty());
}

/// Records what would have been shown.
#[derive(Default, Clone)]
struct Banners(Arc<Mutex<Vec<NotificationRequest>>>);

impl Banners {
    fn host(&self) -> RuntimeHost {
        let shown = self.0.clone();
        RuntimeHost {
            emit: Arc::new(|_, _| {}),
            notify_os: Arc::new(move |request| {
                shown.lock().unwrap().push(request);
                true
            }),
            focused: Arc::new(|| false),
            notifications_available: Arc::new(|| true),
            badge: Arc::new(|_| {}),
        }
    }

    /// The first line of each banner since the last look, in order.
    fn take(&self) -> Vec<String> {
        let shown = std::mem::take(&mut *self.0.lock().unwrap());
        shown.into_iter().map(|r| r.title).collect()
    }
}

impl Ctx {
    async fn quiet(&self, tab: &str) {
        let mut tabs = tabs::load(&self.state.db).await.unwrap();
        tabs.iter_mut().find(|t| t.id == tab).unwrap().quiet = true;
        tabs::save(&self.state.db, tabs).await.unwrap();
    }

    fn arrives(&self, from: &str, subject: &str) -> u64 {
        let inbox = vec!["INBOX".to_string()];
        self.gmail.deliver("all", from, subject, inbox, true)
    }
}

#[tokio::test]
async fn mail_in_a_quiet_tab_is_not_announced_also_after_a_restart() {
    let ctx = Ctx::new(json!({ "items": [] })).await;
    let search = |id: &str, query: &str, quiet: bool| Tab {
        id: id.into(),
        name: id.into(),
        query: query.into(),
        quiet,
        ..Default::default()
    };
    let tabs = vec![
        search("Bills", "subject:invoice", true),
        search("Family", "from:maya", false),
    ];
    tabs::save(&ctx.state.db, tabs.clone()).await.unwrap();
    // Closed and opened again.
    let again = Db::open(ctx._dir.path()).unwrap();
    assert_eq!(tabs::load(&again).await.unwrap(), tabs);
    let state = AppState::new(again, ctx._dir.path().to_path_buf());

    let banners = Banners::default();
    ctx.arrives("Power", "Your invoice for June");
    ctx.arrives("Maya", "Dinner on Friday");
    ctx.arrives("Zoe", "Hello");
    let new = ctx.poll().await;
    assert_eq!(new.len(), 3);
    arrived::new_mail(&state, &banners.host(), &new).await;
    let mut shown = banners.take();
    shown.sort();
    assert_eq!(shown, ["Maya", "Zoe"]);

    // Its own switch, and not the order of the tabs, decides.
    ctx.quiet("Family").await;
    ctx.arrives("Maya", "And bring bread");
    let new = ctx.poll().await;
    arrived::new_mail(&state, &banners.host(), &new).await;
    assert!(banners.take().is_empty());
}

#[tokio::test]
async fn a_quiet_tab_in_words_never_announces_its_mail_first() {
    let answer = json!({ "items": [
        { "n": 1, "tab": "t1", "reason": "asks for your deck" },
        { "n": 2, "tab": "none", "reason": "" },
    ] });
    let ctx = Ctx::new(answer).await;
    ctx.sorts_into("Investors", "Who wants to invest").await;
    ctx.quiet("Investors").await;
    let (banners, state) = (Banners::default(), &ctx.state);

    ctx.arrives("Zoe", "Your deck, please");
    ctx.arrives("Maya", "Dinner on Friday");
    let new = ctx.poll().await;
    arrived::new_mail(state, &banners.host(), &new).await;
    assert!(banners.take().is_empty(), "nobody knows yet");
    arrived::sorted(state, &banners.host()).await;
    assert!(banners.take().is_empty(), "still not");
    ctx.sort().await;
    arrived::sorted(state, &banners.host()).await;
    assert_eq!(ctx.listed("Investors").await, ["Your deck, please"]);
    assert_eq!(banners.take(), ["Maya"]);
    arrived::sorted(state, &banners.host()).await;
    assert!(banners.take().is_empty(), "once");

    // Read on the phone before the answer came: no news any more.
    let id = ctx.arrives("Ada", "Lunch?");
    let new = ctx.poll().await;
    arrived::new_mail(state, &banners.host(), &new).await;
    ctx.gmail.set_flag(id, "\\Seen", true);
    ctx.poll().await;
    ctx.sort().await;
    arrived::sorted(state, &banners.host()).await;
    assert!(banners.take().is_empty());

    // When the AI can't answer, the mail stays in the inbox and is announced.
    ctx.arrives("Bo", "Still on for Monday?");
    let new = ctx.poll().await;
    arrived::new_mail(state, &banners.host(), &new).await;
    ctx.ai.reset().await;
    ctx.sort().await;
    arrived::sorted(state, &banners.host()).await;
    assert_eq!(banners.take(), ["Bo"]);
}

#[tokio::test]
async fn a_loud_tab_in_words_and_a_search_in_front_wait_for_nobody() {
    let ctx = Ctx::new(json!({ "items": [] })).await;
    ctx.sorts_into("Investors", "Who wants to invest").await;
    let banners = Banners::default();
    ctx.arrives("Zoe", "Your deck, please");
    let new = ctx.poll().await;
    arrived::new_mail(&ctx.state, &banners.host(), &new).await;
    assert_eq!(banners.take(), ["Zoe"], "no tab is quiet");

    ctx.quiet("Investors").await;
    let mut tabs = tabs::load(&ctx.state.db).await.unwrap();
    let family = Tab {
        id: "f".into(),
        name: "Family".into(),
        query: "from:maya".into(),
        ..Default::default()
    };
    tabs.insert(0, family);
    tabs::save(&ctx.state.db, tabs).await.unwrap();
    ctx.arrives("Maya", "Dinner on Friday");
    let new = ctx.poll().await;
    arrived::new_mail(&ctx.state, &banners.host(), &new).await;
    assert_eq!(banners.take(), ["Maya"], "the AI is never asked about it");
}
