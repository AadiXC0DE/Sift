//! Sending from an app-password account, from the draft to the last byte: the
//! outbox, the IMAP provider and the database, against a fake Gmail and a fake
//! SMTP server.
#![allow(clippy::await_holding_lock)] // tests serialize env-var servers via a shared mutex (intentional)
#[path = "support/mod.rs"]
mod support;

use sift::db::drafts::SendSchedule;
use sift::db::Db;
use sift::dto::{Address, Draft};
use sift::provider::imap::conn::ImapPool;
use sift::provider::imap::provider::GmailImapProvider;
use std::sync::{Mutex, MutexGuard};
use support::fake_imap::FakeGmail;
use support::fake_smtp::{FakeSmtp, SmtpBehavior};

/// The SMTP port is handed over in an environment variable of the process.
static ENV_LOCK: Mutex<()> = Mutex::new(());

struct Ctx {
    imap: FakeGmail,
    smtp: FakeSmtp,
    dir: tempfile::TempDir,
    db: Db,
    account: String,
    provider: GmailImapProvider,
    _env: MutexGuard<'static, ()>,
}

async fn start(behavior: SmtpBehavior) -> Ctx {
    let env = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let imap = FakeGmail::start().await;
    let smtp = FakeSmtp::start_with(behavior).await;
    std::env::set_var("SIFT_TEST_SMTP_PORT", smtp.addr.port().to_string());
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db.new_account("user@gmail.com", None, None).await.unwrap();
    let pool = ImapPool::new(
        "user@gmail.com".into(),
        "goodpassword0000".into(),
        "127.0.0.1".into(),
        imap.addr.port(),
        true,
    );
    let provider = GmailImapProvider::new(account.id.clone(), pool, db.clone());
    Ctx {
        imap,
        smtp,
        dir,
        db,
        account: account.id,
        provider,
        _env: env,
    }
}

fn addr(email: &str) -> Address {
    Address {
        n: None,
        e: email.into(),
        me: None,
    }
}

impl Ctx {
    async fn draft(&self, bcc: &[&str], body: &str) -> Draft {
        self.db
            .drafts_upsert(
                &Draft {
                    account_id: self.account.clone(),
                    to_json: vec![addr("bob@example.com")],
                    bcc_json: bcc.iter().map(|e| addr(e)).collect(),
                    subject: "Numbers".into(),
                    body_html: body.into(),
                    ..Default::default()
                },
                None,
            )
            .await
            .unwrap()
    }

    /// A draft that is in Gmail as well.
    async fn synced_draft(&self, body: &str) -> Draft {
        let draft = self.draft(&[], body).await;
        let sync = self
            .db
            .outbox_enqueue_draft_sync(&self.account, &draft.local_id, draft.revision)
            .await
            .unwrap();
        self.db
            .outbox_set(sync, "pending", 0, 0, None)
            .await
            .unwrap();
        assert!(self.drain().await.unwrap());
        self.db.drafts_get(&draft.local_id).await.unwrap().unwrap()
    }

    fn gmail_id(&self, subject: &str) -> u64 {
        let st = self.imap.state.lock().unwrap();
        st.msgs
            .values()
            .find(|m| m.subject == subject)
            .unwrap()
            .msgid
    }

    async fn send(&self, draft: &Draft) -> i64 {
        let identity = sift::outgoing::Identity {
            email: "user@gmail.com".into(),
            display_name: None,
        };
        let prepared =
            sift::outgoing::prepare(self.dir.path(), draft, &identity, 1_700_000_000).unwrap();
        self.db
            .drafts_enqueue_send(&prepared, &SendSchedule::now(sift::db::now_ms()), false)
            .await
            .unwrap()
            .op_id
    }

    async fn drain(&self) -> Result<bool, sift::errors::SiftError> {
        sift::outbox::drain_one(&self.db, &self.provider, &self.account, true).await
    }

    async fn state(&self, op: i64) -> String {
        self.db.outbox_get(op).await.unwrap().unwrap().state
    }

    /// Bring the next check of an uncertain send forward, and run it.
    async fn check_now(&self, op: i64) {
        self.db
            .write(move |c| {
                c.execute("UPDATE outbox_ops SET reconcile_at=0 WHERE id=?", [op])?;
                Ok(())
            })
            .await
            .unwrap();
        assert!(self.drain().await.unwrap());
    }
}

/// The connection ends after the message was handed over, and it was never
/// delivered. Its draft is in Gmail with the same Message-ID, which must not be
/// taken for the sent copy: the user would lose the mail and never know.
#[tokio::test]
async fn an_unconfirmed_send_is_not_proved_by_its_own_draft() {
    let ctx = start(SmtpBehavior {
        drop_after_data: true,
        ..Default::default()
    })
    .await;
    let draft = ctx.draft(&[], "<p>Hello</p>").await;
    // The draft reaches Gmail first, where All Mail has it too.
    let sync = ctx
        .db
        .outbox_enqueue_draft_sync(&ctx.account, &draft.local_id, draft.revision)
        .await
        .unwrap();
    ctx.db
        .outbox_set(sync, "pending", 0, 0, None)
        .await
        .unwrap();
    assert!(ctx.drain().await.unwrap());
    let draft = ctx.db.drafts_get(&draft.local_id).await.unwrap().unwrap();
    let remote = draft.remote_draft_id.clone().expect("the draft is synced");
    let copy = {
        let mut st = ctx.imap.state.lock().unwrap();
        let id = st
            .msgs
            .values()
            .find(|m| m.subject == "Numbers")
            .unwrap()
            .msgid;
        st.msgs
            .get_mut(&id)
            .unwrap()
            .folders
            .insert("all".into(), 900_000);
        id
    };

    let op = ctx.send(&draft).await;
    assert!(ctx.drain().await.unwrap());
    assert_eq!(ctx.state(op).await, "uncertain");

    ctx.check_now(op).await;
    assert_eq!(ctx.state(op).await, "uncertain", "a draft is not a receipt");
    let kept = ctx.db.drafts_get(&draft.local_id).await.unwrap().unwrap();
    assert_ne!(kept.state, "sent");
    assert_eq!(kept.remote_draft_id, Some(remote));
    assert!(ctx.imap.state.lock().unwrap().msgs.contains_key(&copy));

    // A copy in Sent is the proof.
    {
        let mut st = ctx.imap.state.lock().unwrap();
        let mut sent = st.msgs[&copy].clone();
        let header = st.headers[&copy].clone();
        sent.msgid += 1;
        sent.flags = vec!["\\Seen".into()];
        sent.labels = vec![];
        sent.folders = [("sent".to_string(), 900_001)].into();
        st.headers.insert(sent.msgid, header);
        st.msgs.insert(sent.msgid, sent);
    }
    ctx.check_now(op).await;
    assert_eq!(ctx.state(op).await, "done");
    let sent = ctx.db.drafts_get(&draft.local_id).await.unwrap().unwrap();
    assert_eq!(sent.state, "sent");
}

/// Gmail showed the message as sent and, for a while, as a draft too. The draft
/// goes as soon as the message is handed over, and until Gmail files the copy
/// the user finds it here.
#[tokio::test]
async fn a_sent_message_is_there_at_once_and_its_draft_is_gone() {
    let ctx = start(SmtpBehavior::default()).await;
    let draft = ctx.synced_draft("<p>Hello Bob</p>").await;
    let copy = ctx.gmail_id("Numbers");
    let accounts = [ctx.account.clone()];

    let op = ctx.send(&draft).await;
    let waiting = ctx.db.on_the_way(&accounts).await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!((waiting[0].op_id, waiting[0].state), (op, "waiting"));
    assert_eq!(waiting[0].to[0].e, "bob@example.com");
    assert_eq!(waiting[0].snippet, "Hello Bob");

    assert!(ctx.drain().await.unwrap());
    assert_eq!(ctx.state(op).await, "done");
    let left = ctx.imap.state.lock().unwrap().msgs.contains_key(&copy);
    assert!(
        !left,
        "the draft is still in Gmail after the message was sent"
    );
    let sent = ctx.db.on_the_way(&accounts).await.unwrap();
    assert_eq!((sent[0].state, &sent[0].arrived_in), ("sent", &None));
    assert!(ctx.db.sent_copy_expected(&ctx.account).await.unwrap());

    // The copy in Sent is found by the ordinary sync and takes its place.
    let rfc = ctx.db.outbox_get(op).await.unwrap().unwrap();
    // Also when a server gave it another id: it must not be listed twice.
    for (id, rfc_message_id) in [
        ("beef", Some("<own@server>".into())),
        ("beef", rfc.rfc_message_id),
    ] {
        ctx.db
            .messages_upsert(sift::db::messages::MsgUpsert {
                id: id.into(),
                account_id: ctx.account.clone(),
                thread_id: "t-sent".into(),
                internal_date: sift::db::now_ms(),
                from_email: Some("user@gmail.com".into()),
                to_json: r#"[{"n":"Bob","e":"bob@example.com"}]"#.into(),
                subject: "Numbers".into(),
                rfc_message_id,
                is_sent_by_me: true,
                label_ids: vec!["SENT".into()],
                ..Default::default()
            })
            .await
            .unwrap();
        let arrived = ctx.db.on_the_way(&accounts).await.unwrap();
        assert_eq!(arrived[0].arrived_in.as_deref(), Some("t-sent"));
        assert!(!ctx.db.sent_copy_expected(&ctx.account).await.unwrap());
    }
}

/// Gmail can't be reached just after it took the message. The draft goes when
/// it can be again, and the message is not sent a second time.
#[tokio::test]
async fn a_draft_that_could_not_be_removed_is_removed_later() {
    let ctx = start(SmtpBehavior::default()).await;
    let draft = ctx.synced_draft("<p>Hello</p>").await;
    let copy = ctx.gmail_id("Numbers");
    let op = ctx.send(&draft).await;
    ctx.imap.state.lock().unwrap().behavior.transient_first_n = usize::MAX;
    let _ = ctx.drain().await;
    assert_eq!(ctx.state(op).await, "done");
    assert!(ctx.imap.state.lock().unwrap().msgs.contains_key(&copy));

    // Discarded once more in the meantime, it is still one removal.
    let remote = draft.remote_draft_id.clone().unwrap();
    sift::outbox::remove_remote_draft(&ctx.db, &ctx.provider, &ctx.account, &remote).await;
    let queued = ctx.db.read(|c| {
        let count = "SELECT count(*) FROM outbox_ops WHERE kind='draft_delete' AND state='pending'";
        Ok(c.query_row(count, [], |r| r.get::<_, i64>(0))?)
    });
    assert_eq!(queued.await.unwrap(), 1);

    ctx.imap.state.lock().unwrap().behavior.transient_first_n = 0;
    ctx.db
        .write(|c| {
            c.execute(
                "UPDATE outbox_ops SET not_before=0 WHERE kind='draft_delete'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(ctx.drain().await.unwrap());
    assert!(!ctx.imap.state.lock().unwrap().msgs.contains_key(&copy));
    assert_eq!(ctx.smtp.accepted.lock().unwrap().len(), 1);
}

/// Two blind copies are one header, and the message may well talk about Bcc.
#[tokio::test]
async fn several_blind_copies_are_delivered_and_stay_blind() {
    let ctx = start(SmtpBehavior::default()).await;
    let draft = ctx
        .draft(
            &["carol@example.com", "dan@example.com", "erin@example.com"],
            "<p>Notes:</p><p>Bcc: use it for the list</p>",
        )
        .await;
    let op = ctx.send(&draft).await;
    ctx.drain().await.unwrap();
    assert_eq!(ctx.state(op).await, "done");
    let accepted = ctx.smtp.accepted.lock().unwrap();
    assert_eq!(accepted.len(), 1);
    assert_eq!(
        accepted[0].to,
        [
            "bob@example.com",
            "carol@example.com",
            "dan@example.com",
            "erin@example.com"
        ]
    );
    let raw = String::from_utf8_lossy(&accepted[0].raw);
    for hidden in ["carol", "dan@", "erin"] {
        assert!(!raw.contains(hidden), "{hidden} is visible in {raw}");
    }
    assert!(raw.contains("Bcc: use it for the list"));
}

/// The mail server took the message, and then the mailbox cannot be reached.
#[tokio::test]
async fn an_accepted_message_is_never_sent_again() {
    let ctx = start(SmtpBehavior::default()).await;
    let draft = ctx.draft(&[], "<p>Once</p>").await;
    let op = ctx.send(&draft).await;
    // Every IMAP command fails from here on, also the first one of the session.
    ctx.imap.state.lock().unwrap().behavior.transient_first_n = usize::MAX;
    let _ = ctx.drain().await;
    assert_eq!(ctx.state(op).await, "done");
    assert_eq!(ctx.smtp.accepted.lock().unwrap().len(), 1);
    let _ = ctx.drain().await;
    assert_eq!(ctx.smtp.accepted.lock().unwrap().len(), 1);
}
