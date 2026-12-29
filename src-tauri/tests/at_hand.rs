//! Codes, parcels and trips the whole way: from the stand-in for Gmail, through
//! the sync, to the card, the notification and the calendar.
#[path = "support/mod.rs"]
mod support;

use base64::Engine as _;
use sift::at_hand::{arrival, cards, store, Fact};
use sift::db::{now_ms, Db};
use sift::dto::MessageRef;
use sift::notify::{deliver_new_mail, Notice, NotificationRequest};
use sift::provider::imap::{conn::ImapPool, provider::GmailImapProvider};
use sift::provider::{Cursor, DbSink, NewMail, PartialOutcome, Provider};
use sift::runtime::RuntimeHost;
use sift::sync::backfill::{run_backfill_once, BackfillGate};
use std::sync::{Arc, Mutex};
use support::fake_imap::FakeGmail;

/// When everything the stand-in delivers arrives, before its offset.
const DELIVERED: i64 = 1_786_526_400_000;

struct Ctx {
    gmail: FakeGmail,
    db: Db,
    account: String,
    provider: GmailImapProvider,
    _dir: tempfile::TempDir,
}

impl Ctx {
    /// A mailbox that was imported.
    async fn new() -> Self {
        let gmail = FakeGmail::start().await;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let account = db
            .new_account("user@gmail.com", None, None)
            .await
            .unwrap()
            .id;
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
        let provider = GmailImapProvider::new(account.clone(), pool, db.clone());
        let sink = DbSink::new(db.clone());
        provider.full_sync(&sink, Default::default()).await.unwrap();
        Self {
            gmail,
            db,
            account,
            provider,
            _dir: dir,
        }
    }

    /// A message that arrives now, written the way a sender's program does.
    fn deliver(&self, from: &str, subject: &str, content: &str) -> MessageRef {
        let mut st = self.gmail.state.lock().unwrap();
        let id = st.deliver("all", from, subject, vec!["INBOX".into()], true);
        let hours = (now_ms() - DELIVERED).div_euclid(3_600_000);
        st.touch(id, |m| m.date_offset_h = -hours);
        let head = format!(
            "Authentication-Results: mx.google.com; dmarc=pass header.from=example.com\r\n\
             From: {from} <{from}@example.com>\r\nTo: user@gmail.com\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\n"
        );
        let raw = format!("{head}{}", content.replace('\n', "\r\n"));
        st.section_bytes
            .insert((id, String::new()), raw.into_bytes());
        MessageRef::new(self.account.clone(), format!("{id:x}"))
    }

    /// One look at the server: only headers and previews come with it.
    async fn poll(&self) -> Vec<NewMail> {
        let account = self.db.accounts_get(&self.account).await.unwrap().unwrap();
        let cursor = Cursor::parse(&account.history_id.unwrap_or_default());
        let sink = DbSink::new(self.db.clone());
        match self.provider.partial_sync(&cursor, &sink).await.unwrap() {
            PartialOutcome::Synced { new_inbox, .. } => new_inbox,
            PartialOutcome::NeedsFull => panic!("the cursor was lost"),
        }
    }

    async fn thread_of(&self, message: &MessageRef) -> String {
        self.db.message_thread(message).await.unwrap().unwrap()
    }

    async fn card(&self, message: &MessageRef) -> Option<Fact> {
        let thread = self.thread_of(message).await;
        let all = cards::of_thread(&self.db, &self.account, &thread).await;
        all.unwrap().pop().map(|c| c.fact)
    }

    async fn has_body(&self, message: &MessageRef) -> bool {
        self.db.bodies_get(message).await.unwrap().is_some()
    }

    async fn run(&self, sql: &'static str) {
        self.db
            .write(move |c| Ok(c.execute_batch(sql)?))
            .await
            .unwrap();
    }
}

const CODE: &str = "Content-Type: multipart/alternative; boundary=\"b\"

--b
Content-Type: text/plain; charset=utf-8
Content-Transfer-Encoding: quoted-printable

Your sign-in code is=20
482=C2=A0913. It is valid for 2 hours.
--b
Content-Type: text/html; charset=utf-8

<p>Your sign-in code is</p><h1>482&nbsp;913</h1><p>It is valid for 2 hours.</p>
--b--
";

#[tokio::test]
async fn a_code_is_there_with_the_notification_and_the_rest_waits_its_turn() {
    let ctx = Ctx::new().await;
    let news = ctx.deliver(
        "Ann",
        "Lunch on Friday",
        "Content-Type: text/plain\n\nHi!\n",
    );
    let code = ctx.deliver("Bank", "Your sign-in code", CODE);
    let new = ctx.poll().await;
    assert_eq!(new.len(), 2);
    assert!(!ctx.has_body(&code).await, "headers come first");

    arrival::read_codes_now(&ctx.db, &ctx.provider, &new).await;
    assert!(ctx.has_body(&code).await && !ctx.has_body(&news).await);
    let accounts = [ctx.account.clone()];
    let fresh = cards::codes(&ctx.db, &accounts).await.unwrap();
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].code, "482913");
    assert_eq!(fresh[0].from, "Bank");

    let shown: Arc<Mutex<Vec<NotificationRequest>>> = Arc::default();
    let seen = shown.clone();
    let host = RuntimeHost {
        emit: Arc::new(|_, _| {}),
        notify_os: Arc::new(move |request| {
            seen.lock().unwrap().push(request);
            true
        }),
        focused: Arc::new(|| false),
        notifications_available: Arc::new(|| true),
        badge: Arc::new(|_| {}),
    };
    let notice = |message_id: &str, code: Option<String>| Notice {
        account_id: ctx.account.clone(),
        thread_id: "t".into(),
        message_id: message_id.into(),
        from: "Bank".into(),
        subject: "Your sign-in code".into(),
        in_inbox: true,
        is_vip: false,
        code,
    };
    let found = ctx.db.facts_code_of(&code).await.unwrap();
    deliver_new_mail(&ctx.db, &host, &[notice("1", found.clone())]).await;
    ctx.db
        .settings_set(serde_json::json!({ "notificationsHideSubject": true }))
        .await
        .unwrap();
    deliver_new_mail(&ctx.db, &host, &[notice("2", found)]).await;
    let shown = shown.lock().unwrap();
    let said: Vec<_> = shown
        .iter()
        .map(|r| (r.title.as_str(), r.body.as_str()))
        .collect();
    assert_eq!(
        said,
        [("482913", "Your code from Bank"), ("Bank", "New message")],
        "a lock screen that hides subjects hides codes"
    );
}

/// The markup is gone from the stored body, and the pass is a file.
#[tokio::test]
async fn a_flight_comes_with_its_message_and_its_boarding_pass() {
    let ctx = Ctx::new().await;
    let day = (chrono::Utc::now().date_naive() + chrono::Duration::days(3)).to_string();
    let markup = serde_json::json!({
        "@context": "http://schema.org", "@type": "FlightReservation", "reservationNumber": "K7PWQX",
        "reservationFor": {
            "@type": "Flight", "flightNumber": "1166", "airline": { "iataCode": "LH" },
            "departureAirport": { "iataCode": "FRA" }, "departureTime": format!("{day}T09:05:00+01:00"),
            "arrivalAirport": { "iataCode": "LIS" }, "arrivalTime": format!("{day}T11:05:00Z"),
        }
    });
    let pass = {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("pass.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        let json = serde_json::json!({
            "relevantDate": format!("{day}T09:05+01:00"),
            "boardingPass": {
                "transitType": "PKTransitTypeAir",
                "primaryFields": [{ "key": "from", "value": "FRA" }, { "key": "to", "value": "LIS" }],
                "auxiliaryFields": [{ "key": "seat", "value": "14C" }, { "key": "gate", "value": "B42" }]
            }
        });
        zip.write_all(json.to_string().as_bytes()).unwrap();
        base64::engine::general_purpose::STANDARD.encode(zip.finish().unwrap().into_inner())
    };
    let flight = ctx.deliver(
        "Lufthansa",
        "Your boarding pass",
        &format!(
            "Content-Type: multipart/mixed; boundary=\"b\"

--b
Content-Type: text/html; charset=utf-8

<script type=\"application/ld+json\">{markup}</script><p>Boarding at 08:35</p>
--b
Content-Type: application/vnd.apple.pkpass; name=\"pass.pkpass\"
Content-Transfer-Encoding: base64
Content-Disposition: attachment; filename=\"pass.pkpass\"

{pass}
--b--
"
        ),
    );
    ctx.poll().await;
    let sink = DbSink::new(ctx.db.clone());
    let gate = BackfillGate::new();
    while !ctx.has_body(&flight).await {
        run_backfill_once(&sink, &ctx.account, &ctx.provider, &gate, 365)
            .await
            .unwrap();
    }
    let check = |card: Option<Fact>| {
        let Some(Fact::Trip(trip)) = card else {
            panic!("{card:?}")
        };
        let leg = &trip.legs[0];
        assert_eq!(trip.reference.as_deref(), Some("K7PWQX"));
        assert_eq!(leg.start.local, format!("{day}T09:05"));
        assert_eq!(leg.end.as_ref().unwrap().local, format!("{day}T11:05"));
        assert_eq!(leg.seat.as_deref(), Some("14C"));
        assert_eq!(leg.gate.as_deref(), Some("B42"));
    };
    check(ctx.card(&flight).await);
    let stored = ctx.db.bodies_get(&flight).await.unwrap().unwrap().0;
    assert!(!stored.unwrap().contains("K7PWQX"));

    // A mailbox from before this feature has only that body. Its words say that
    // Gmail has more, which is read again without touching the message.
    ctx.run(
        "DELETE FROM facts; DELETE FROM facts_read; DELETE FROM attachments;
         UPDATE messages SET body_state='fetched';",
    )
    .await;
    let start = (i64::MAX, String::new());
    store::read_older(&ctx.db, &ctx.account, start, 500)
        .await
        .unwrap();
    assert!(ctx.card(&flight).await.is_none());
    arrival::read_more(&ctx.db, &ctx.account, &ctx.provider, &gate)
        .await
        .unwrap();
    check(ctx.card(&flight).await);
    let before = ctx.gmail.commands().len();
    arrival::read_more(&ctx.db, &ctx.account, &ctx.provider, &gate)
        .await
        .unwrap();
    assert_eq!(ctx.gmail.commands().len(), before, "only once");
}

#[tokio::test]
async fn nothing_is_fetched_early_when_it_is_turned_off() {
    let ctx = Ctx::new().await;
    ctx.db
        .settings_set(serde_json::json!({ "atHand": false }))
        .await
        .unwrap();
    let code = ctx.deliver("Bank", "Your sign-in code", CODE);
    let new = ctx.poll().await;
    arrival::read_codes_now(&ctx.db, &ctx.provider, &new).await;
    assert!(!ctx.has_body(&code).await);
}
