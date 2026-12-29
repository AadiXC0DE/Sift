//! Several addresses in one account, the whole way: from the draft to what the
//! mail server gets, and from the headers of real mail to the address that
//! answers it.
#![allow(clippy::await_holding_lock)] // tests serialize env-var servers via a shared mutex (intentional)
#[path = "support/mod.rs"]
mod support;

use sift::addresses::{self, Change};
use sift::db::drafts::SendSchedule;
use sift::db::Db;
use sift::dto::{Account, Address, AttachmentRef, Draft};
use sift::errors::SiftError;
use sift::provider::imap::{conn::ImapPool, provider::GmailImapProvider};
use sift::provider::{Cursor, DbSink, Provider};
use std::sync::{Mutex, MutexGuard};
use support::fake_imap::FakeGmail;
use support::fake_smtp::FakeSmtp;

/// The SMTP port is handed over in an environment variable of the process.
static ENV_LOCK: Mutex<()> = Mutex::new(());

const MAIN: &str = "user@gmail.com";
const SHOP: &str = "hello@company.example";

struct Ctx {
    imap: FakeGmail,
    smtp: FakeSmtp,
    dir: tempfile::TempDir,
    db: Db,
    account: String,
    provider: GmailImapProvider,
    _env: MutexGuard<'static, ()>,
}

async fn start() -> Ctx {
    let env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let imap = FakeGmail::start().await;
    let smtp = FakeSmtp::start().await;
    std::env::set_var("SIFT_TEST_SMTP_PORT", smtp.addr.port().to_string());
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db.new_account(MAIN, Some("Uma Ser".into()), None).await;
    let account = account.unwrap().id;
    db.accounts_set_auth_kind(&account, "app_password")
        .await
        .unwrap();
    let pool = ImapPool::new(
        MAIN.into(),
        "goodpassword0000".into(),
        "127.0.0.1".into(),
        imap.addr.port(),
        true,
    );
    let provider = GmailImapProvider::new(account.clone(), pool, db.clone());
    let ctx = Ctx {
        imap,
        smtp,
        dir,
        db,
        account,
        provider,
        _env: env,
    };
    let sink = DbSink::new(ctx.db.clone());
    ctx.provider
        .full_sync(&sink, Default::default())
        .await
        .unwrap();
    ctx
}

fn to(email: &str) -> Vec<Address> {
    vec![Address {
        n: None,
        e: email.into(),
        me: None,
    }]
}

impl Ctx {
    async fn add(&self, email: &str, name: &str) {
        let change = Change {
            email: email.into(),
            name: Some(name.into()),
            is_new: true,
            ..Default::default()
        };
        addresses::save(&self.db, &self.account, change)
            .await
            .unwrap();
    }

    async fn known(&self) -> Account {
        self.db.accounts_get(&self.account).await.unwrap().unwrap()
    }

    async fn draft(&self, from: &str, subject: &str) -> Draft {
        let draft = Draft {
            account_id: self.account.clone(),
            from_email: Some(from.into()),
            to_json: to("bob@example.org"),
            subject: subject.into(),
            body_html: "<p>Hello</p>".into(),
            ..Default::default()
        };
        self.db.drafts_upsert(&draft, None).await.unwrap()
    }

    /// What the Send button does.
    async fn send(&self, draft: &Draft, at: SendSchedule) -> Result<i64, SiftError> {
        let identity = addresses::identity_for(&self.db, draft).await?;
        let prepared = sift::outgoing::prepare(self.dir.path(), draft, &identity, 1_700_000_000)?;
        let handle = self.db.drafts_enqueue_send(&prepared, &at, false).await;
        Ok(handle.unwrap().op_id)
    }

    async fn send_now(&self, draft: &Draft) -> i64 {
        let at = SendSchedule::now(sift::db::now_ms());
        let op = self.send(draft, at).await.unwrap();
        self.drain().await.unwrap();
        op
    }

    async fn drain(&self) -> Result<bool, SiftError> {
        sift::outbox::drain_one(&self.db, &self.provider, &self.account, true).await
    }

    async fn op(&self, op: i64) -> sift::db::outbox::Op {
        self.db.outbox_get(op).await.unwrap().unwrap()
    }

    /// New mail with these header fields arrives, and Sift looks for it.
    async fn arrives(&self, folder: &str, labels: &[&str], headers: &str) -> String {
        let id = {
            let mut st = self.imap.state.lock().unwrap();
            let labels = labels.iter().map(|l| l.to_string()).collect();
            let id = st.deliver(folder, "Bob", "New", labels, true);
            st.headers
                .insert(id, headers.replace('\n', "\r\n") + "\r\n");
            id
        };
        let sink = DbSink::new(self.db.clone());
        let cursor = Cursor::parse(&self.known().await.history_id.unwrap_or_default());
        self.provider.partial_sync(&cursor, &sink).await.unwrap();
        format!("{id:x}")
    }

    /// Gmail files its copy of a message, from the address it chose.
    async fn copy_in_sent(&self, op: i64, from: &str) {
        let rfc = self.op(op).await.rfc_message_id.unwrap();
        let headers = format!("From: Uma Ser <{from}>\nTo: bob@example.org\nMessage-ID: {rfc}\n");
        self.arrives("all", &["\\Sent"], &headers).await;
        // The clock of the fake server stands still.
        let now = "UPDATE messages SET internal_date=? WHERE is_sent_by_me=1";
        self.db
            .write(move |c| {
                c.execute(now, [sift::db::now_ms()])?;
                Ok(())
            })
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a_message_leaves_from_the_chosen_address_in_every_place_that_names_it() {
    let ctx = start().await;
    ctx.add(SHOP, "Company, Inc.").await;
    let file = ctx.dir.path().join("offer.pdf");
    std::fs::write(&file, b"%PDF offer").unwrap();
    let draft = Draft {
        bcc_json: to("carol@example.org"),
        attachments_json: vec![AttachmentRef {
            name: "offer.pdf".into(),
            mime: "application/pdf".into(),
            size: 10,
            path: file.to_string_lossy().into_owned(),
            gmail: None,
        }],
        ..ctx.draft(SHOP, "Offer").await
    };
    let draft = ctx.db.drafts_upsert(&draft, Some(1)).await.unwrap();
    let op = ctx.send_now(&draft).await;
    assert_eq!(ctx.op(op).await.state, "done");

    let sent = ctx.smtp.accepted.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].from, SHOP, "the envelope");
    assert_eq!(sent[0].to, ["bob@example.org", "carol@example.org"]);
    let raw = String::from_utf8_lossy(&sent[0].raw);
    assert!(!raw.contains("carol") && !raw.contains(MAIN), "{raw}");
    let mail = mail_parser::MessageParser::default()
        .parse(&sent[0].raw)
        .unwrap();
    let from = mail.from().unwrap().first().unwrap();
    assert_eq!(from.address(), Some(SHOP));
    assert_eq!(from.name(), Some("Company, Inc."));
    assert!(mail.message_id().unwrap().ends_with("@company.example"));
    assert_eq!(
        mail.attachments().next().unwrap().decoded().as_ref(),
        b"%PDF offer"
    );
}

/// The copy of the draft in Gmail has the address and the name too.
#[tokio::test]
async fn a_draft_in_gmail_is_from_the_chosen_address() {
    let ctx = start().await;
    ctx.add(SHOP, "Company").await;
    let draft = ctx.draft(SHOP, "Half written").await;
    let sync = ctx
        .db
        .outbox_enqueue_draft_sync(&ctx.account, &draft.local_id, 1);
    let sync = sync.await.unwrap();
    ctx.db
        .outbox_set(sync, "pending", 0, 0, None)
        .await
        .unwrap();
    assert!(ctx.drain().await.unwrap());
    let st = ctx.imap.state.lock().unwrap();
    let copy = st.msgs.values().find(|m| m.subject == "Half written");
    let id = copy.expect("in Gmail").msgid;
    let written = format!("{:?} {:?}", st.headers.get(&id), copy);
    assert!(written.contains(SHOP), "{written}");
}

#[tokio::test]
async fn gmail_changing_the_address_is_noticed_said_once_and_stops_the_next_one() {
    let ctx = start().await;
    ctx.add(SHOP, "").await;
    let later = ctx.draft(SHOP, "For later").await;
    let hour = SendSchedule {
        not_before: sift::db::now_ms() + 3_600_000,
        scheduled_at: Some(sift::db::now_ms() + 3_600_000),
        ..Default::default()
    };
    let waiting = ctx.send(&later, hour).await.unwrap();
    let op = ctx.send_now(&ctx.draft(SHOP, "First").await).await;
    // Nothing is known until the copy is here.
    assert!(!addresses::sent::check(&ctx.db, &ctx.account).await.unwrap());
    ctx.copy_in_sent(op, MAIN).await;
    assert!(addresses::sent::check(&ctx.db, &ctx.account).await.unwrap());
    let shop = ctx.known().await.addresses[0].clone();
    assert_eq!((shop.sent_as.as_deref(), shop.told), (Some(MAIN), false));
    assert!(!addresses::sent::check(&ctx.db, &ctx.account).await.unwrap());
    addresses::told(&ctx.db, &ctx.account, SHOP).await.unwrap();

    // The next one is stopped before it leaves, also one from before.
    let next = ctx.draft(SHOP, "Second").await;
    let now = || SendSchedule::now(sift::db::now_ms());
    let e = ctx.send(&next, now()).await.unwrap_err();
    assert!(e.to_string().contains("Send mail as"), "{e}");
    ctx.db.drafts_send_now(waiting).await.unwrap();
    assert!(ctx.drain().await.is_err());
    let stopped = ctx.op(waiting).await;
    assert_eq!(stopped.state, "failed");
    assert_eq!(stopped.failure_code.as_deref(), Some("from_changed"));
    assert_eq!(ctx.smtp.accepted.lock().unwrap().len(), 1);

    // Put right in Gmail.
    addresses::try_again(&ctx.db, &ctx.account, SHOP)
        .await
        .unwrap();
    let op = ctx.send_now(&next).await;
    ctx.copy_in_sent(op, SHOP).await;
    assert!(!addresses::sent::check(&ctx.db, &ctx.account).await.unwrap());
    assert_eq!(ctx.known().await.addresses[0].sent_as, None);
}

/// It was shown with this address, so that is what it leaves with.
#[tokio::test]
async fn a_scheduled_message_keeps_the_address_that_was_taken_out() {
    let ctx = start().await;
    ctx.add(SHOP, "Company").await;
    let at = SendSchedule {
        not_before: sift::db::now_ms() + 3_600_000,
        scheduled_at: Some(sift::db::now_ms() + 3_600_000),
        ..Default::default()
    };
    let draft = ctx.draft(SHOP, "On Monday").await;
    let op = ctx.send(&draft, at).await.unwrap();
    let count = addresses::scheduled(&ctx.db, &ctx.account, "Hello@Company.example").await;
    assert_eq!(count.unwrap(), 1);
    addresses::remove(&ctx.db, &ctx.account, SHOP)
        .await
        .unwrap();
    ctx.db.drafts_send_now(op).await.unwrap();
    ctx.drain().await.unwrap();
    let sent = ctx.smtp.accepted.lock().unwrap().clone();
    assert_eq!(sent[0].from, SHOP);
    assert!(
        String::from_utf8_lossy(&sent[0].raw).contains("From: \"Company\" <hello@company.example>")
    );
}

#[tokio::test]
async fn an_answer_goes_out_from_the_address_the_mail_came_to() {
    let ctx = start().await;
    ctx.add(SHOP, "Company").await;
    ctx.add("user+shop@gmail.com", "").await;
    ctx.add("sales@company.example", "").await;
    let change = Change {
        email: "sales@company.example".into(),
        is_default: true,
        ..Default::default()
    };
    addresses::save(&ctx.db, &ctx.account, change)
        .await
        .unwrap();
    // Every message in Gmail says that it was delivered to the account.
    let gmail =
        "Delivered-To: user@gmail.com\nReceived: by 2002:a05 with SMTP id x;\n Tue, 1 Dec 2026\n";
    let bob = "From: Bob <bob@example.org>\nSubject: New\n";
    for (what, headers, expected) in [
        ("To", "To: \"Company\" <Hello@Company.example>\n", SHOP),
        ("the main address in To", "To: user@gmail.com\n", MAIN),
        ("a plus", "To: user+shop@gmail.com\n", "user+shop@gmail.com"),
        ("Cc", "To: tom@example.org\nCc: Ann <ann@example.org>,\n hello@company.example\n", SHOP),
        ("the first of two", "To: hello@company.example, user@gmail.com\n", SHOP),
        ("a blind copy", "To: undisclosed-recipients:;\nX-Original-To: hello@company.example\n", SHOP),
        ("a second Delivered-To", "To: list@club.example\nDelivered-To: hello@company.example\n", SHOP),
        (
            "forwarded by Gmail",
            "To: list@club.example\nX-Forwarded-To: user@gmail.com\nX-Forwarded-For: hello@company.example user@gmail.com\n",
            SHOP,
        ),
        ("a list", "To: list@club.example\n", "sales@company.example"),
        ("a plus nobody added", "To: user+other@gmail.com\n", "sales@company.example"),
    ] {
        let id = ctx.arrives("all", &["\\Inbox"], &format!("{gmail}{bob}{headers}")).await;
        let from = addresses::reply::of_message(&ctx.db, &ctx.known().await, &id).await;
        assert_eq!(from.unwrap(), expected, "{what}");
    }
    // An own message is followed up from where it was sent.
    let own = "From: hello@company.example\nTo: bob@example.org\nSubject: Offer\n";
    let id = ctx.arrives("all", &["\\Sent"], own).await;
    let from = addresses::reply::of_message(&ctx.db, &ctx.known().await, &id).await;
    assert_eq!(from.unwrap(), SHOP);
}

/// "Sign in with Google" can read the list. Only what the user confirmed counts.
#[tokio::test]
async fn gmails_own_list_is_read_with_the_access_sift_has() {
    use sift::provider::gmail::{api::GmailApiProvider, client::GmailClient};
    use wiremock::{matchers::method, Mock, MockServer, ResponseTemplate};
    let ctx = start().await;
    let gmail = MockServer::start().await;
    // The shape in https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.settings.sendAs
    let list = serde_json::json!({ "sendAs": [
        { "sendAsEmail": MAIN, "displayName": "", "replyToAddress": "", "signature": "",
          "isPrimary": true, "isDefault": true },
        { "sendAsEmail": SHOP, "displayName": "Company", "replyToAddress": "", "signature": "<div>x</div>",
          "treatAsAlias": true, "verificationStatus": "accepted" },
        { "sendAsEmail": "later@company.example", "displayName": "", "treatAsAlias": true,
          "verificationStatus": "pending" },
    ]});
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(list))
        .mount(&gmail)
        .await;
    std::env::set_var("SIFT_SETTINGS_URL", gmail.uri());
    let provider = GmailApiProvider::new(ctx.account.clone(), GmailClient::new("t".into()));
    // With an app password there is nothing to read.
    let refreshed = addresses::gmail::refresh(&ctx.db, &provider, &ctx.account).await;
    assert!(!refreshed.unwrap());
    ctx.db
        .accounts_set_auth_kind(&ctx.account, "oauth")
        .await
        .unwrap();
    let refreshed = addresses::gmail::refresh(&ctx.db, &provider, &ctx.account).await;
    std::env::remove_var("SIFT_SETTINGS_URL");
    assert!(refreshed.unwrap());
    let known = ctx.known().await.addresses;
    assert_eq!(known.len(), 1);
    assert_eq!(
        (known[0].email.as_str(), known[0].name.as_deref()),
        (SHOP, Some("Company"))
    );
}
