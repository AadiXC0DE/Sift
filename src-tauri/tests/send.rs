//! P5.3 — what actually leaves the machine on a send: the frozen MIME, the
//! explicit envelope, and the refusal to guess a recipient.
#![allow(clippy::await_holding_lock)] // tests serialize env-var servers via a shared mutex (intentional)
static ENV_LOCK: std::sync::LazyLock<std::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(()));

fn lock_env() -> std::sync::MutexGuard<'static, ()> {
    // A panic in a sibling test poisons the lock; the env vars are still ours
    // to serialize, so recover the guard instead of failing every later test.
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

use sift::dto::{Address, Draft};
use sift::provider::gmail::api::GmailApiProvider;
use sift::provider::gmail::client::GmailClient;

fn addr(email: &str) -> Address {
    Address {
        n: None,
        e: email.into(),
        me: None,
    }
}

fn identity() -> sift::outgoing::Identity {
    sift::outgoing::Identity {
        email: "ada@x.com".into(),
        display_name: Some("Ada".into()),
    }
}

/// P5.3: the send is deferred until its deadline, then delivered as the exact
/// prepared bytes, with the prepared envelope and the draft's threadId.
#[tokio::test]
async fn p53_send_is_deferred_then_delivered_with_the_prepared_envelope() {
    let _g = lock_env();
    let server = wiremock::MockServer::start().await;
    std::env::set_var(
        "SIFT_GMAIL_BASE",
        format!("{}/gmail/v1/users/me", server.uri()),
    );
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::path("/gmail/v1/users/me/messages/send"))
        .respond_with(|req: &wiremock::Request| {
            use base64::Engine;
            let body: serde_json::Value =
                serde_json::from_str(&String::from_utf8_lossy(&req.body)).unwrap_or_default();
            assert_eq!(body["threadId"], "t1");
            let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(body["raw"].as_str().unwrap())
                .unwrap();
            let text = String::from_utf8_lossy(&raw);
            // The REST message keeps Bcc: Gmail derives the delivery list from
            // the message headers.
            assert!(text.contains("Bcc: <dan@y.org>"), "got {text:.200}");
            // mail-builder quotes the display name (RFC 5322).
            assert!(
                text.contains("From: \"Ada\" <ada@x.com>"),
                "got {text:.200}"
            );
            wiremock::ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"id": "mSent", "threadId": "t1"}))
        })
        .expect(1)
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let db = sift::db::Db::open(dir.path()).unwrap();
    let acc = db.new_account("ada@x.com", None, None).await.unwrap();
    let draft = db
        .drafts_upsert(
            &Draft {
                account_id: acc.id.clone(),
                thread_id: Some("t1".into()),
                to_json: vec![addr("bob@y.org"), addr("bob@y.org")],
                bcc_json: vec![addr("dan@y.org")],
                subject: "Deferred".into(),
                body_html: "<p>hello</p>".into(),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    let prepared = sift::outgoing::prepare(dir.path(), &draft, &identity(), 1_700_000_000).unwrap();
    // The envelope de-duplicates and keeps the blind recipient.
    assert_eq!(
        prepared.envelope_recipients,
        vec!["bob@y.org".to_string(), "dan@y.org".to_string()]
    );
    assert_eq!(prepared.bcc_recipients, vec!["dan@y.org".to_string()]);

    let provider = GmailApiProvider::new(acc.id.clone(), GmailClient::new("t".into()));
    let handle = db
        .drafts_enqueue_send(
            &prepared,
            &sift::db::drafts::SendSchedule::now(sift::db::now_ms() + 60_000),
            false,
        )
        .await
        .unwrap();
    assert!(
        !sift::outbox::drain_one(&db, &provider, &acc.id, true)
            .await
            .unwrap(),
        "an op before its deadline is not drained"
    );
    db.outbox_set(handle.op_id, "pending", 0, 0, None)
        .await
        .unwrap();
    assert!(sift::outbox::drain_one(&db, &provider, &acc.id, true)
        .await
        .unwrap());
    let state: String = db
        .read(move |c| {
            Ok(c.query_row(
                "SELECT state FROM outbox_ops WHERE id=?",
                rusqlite::params![handle.op_id],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(state, "done");
    std::env::remove_var("SIFT_GMAIL_BASE");
}

/// Gmail refuses the first message and takes the ones after it. Returns what it
/// took, decoded.
async fn gmail_that_refuses_once() -> (wiremock::MockServer, Taken) {
    let server = wiremock::MockServer::start().await;
    std::env::set_var(
        "SIFT_GMAIL_BASE",
        format!("{}/gmail/v1/users/me", server.uri()),
    );
    let path = || wiremock::matchers::path("/gmail/v1/users/me/messages/send");
    wiremock::Mock::given(path())
        .respond_with(wiremock::ResponseTemplate::new(400).set_body_string("not today"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let taken: Taken = Default::default();
    let keep = taken.clone();
    wiremock::Mock::given(path())
        .respond_with(move |req: &wiremock::Request| {
            use base64::Engine;
            let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
            let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(body["raw"].as_str().unwrap())
                .unwrap();
            keep.lock().unwrap().push(raw);
            wiremock::ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"id": "mSent", "threadId": "t1"}))
        })
        .mount(&server)
        .await;
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .mount(&server)
        .await;
    (server, taken)
}

type Taken = std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>;

/// A send that failed, tried again from the unchanged draft: it leaves, and with
/// it what was to happen after it. The failed one can not go out beside it. In
/// between, the user takes one back and an old one is cleaned up, which must
/// leave the file of the new one alone.
#[tokio::test]
async fn an_unchanged_draft_can_be_sent_again() {
    let _g = lock_env();
    let (_server, taken) = gmail_that_refuses_once().await;
    let dir = tempfile::tempdir().unwrap();
    let db = sift::db::Db::open(dir.path()).unwrap();
    let acc = db.new_account("ada@x.com", None, None).await.unwrap();
    db.messages_upsert(sift::db::messages::MsgUpsert {
        id: "m1".into(),
        account_id: acc.id.clone(),
        thread_id: "t1".into(),
        label_ids: vec!["INBOX".into()],
        ..Default::default()
    })
    .await
    .unwrap();
    let draft = db
        .drafts_upsert(
            &Draft {
                account_id: acc.id.clone(),
                thread_id: Some("t1".into()),
                to_json: vec![addr("bob@y.org")],
                subject: "Again".into(),
                body_html: "<p>hello</p>".into(),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    let send = || async {
        let draft = db.drafts_get(&draft.local_id).await.unwrap().unwrap();
        // Written on 9 September 2001, when the date was a byte shorter.
        let prepared =
            sift::outgoing::prepare(dir.path(), &draft, &identity(), 1_000_000_000).unwrap();
        let now = sift::db::drafts::SendSchedule::now(sift::db::now_ms());
        db.drafts_enqueue_send(&prepared, &now, true)
            .await
            .unwrap()
            .op_id
    };
    let state = |op: i64| {
        let db = db.clone();
        async move { db.outbox_get(op).await.unwrap().unwrap().state }
    };
    let provider = GmailApiProvider::new(acc.id.clone(), GmailClient::new("t".into()));

    let first = send().await;
    sift::outbox::drain_one(&db, &provider, &acc.id, true)
        .await
        .unwrap_err();
    assert_eq!(state(first).await, "failed");

    let second = send().await;
    assert_ne!(first, second);
    assert_eq!(state(first).await, "cancelled", "it cannot be retried too");
    assert_eq!(db.outbox_failed_count(&acc.id).await.unwrap(), 0);
    db.drafts_cancel_send_detailed(second).await.unwrap();

    let third = send().await;
    // Eight days later the two that are over are cleaned up.
    db.write(|c| {
        c.execute(
            "UPDATE outbox_ops SET completed_at=1 WHERE completed_at>0",
            [],
        )?;
        Ok(())
    })
    .await
    .unwrap();
    for file in db
        .outbox_prune(sift::db::outbox::OP_PAYLOAD_RETENTION_MS)
        .await
        .unwrap()
    {
        std::fs::remove_file(file).unwrap();
    }
    while sift::outbox::drain_one(&db, &provider, &acc.id, true)
        .await
        .unwrap()
    {}
    assert_eq!(state(third).await, "done");
    let archived = db
        .outbox_list(std::slice::from_ref(&acc.id), &[], None, 1)
        .await;
    let archived = &archived.unwrap().operations[0];
    assert_eq!(
        (archived.kind.as_str(), archived.state.as_str()),
        ("modify_labels", "done")
    );
    let taken = taken.lock().unwrap();
    assert_eq!(taken.len(), 1, "delivered once");
    // It says when it left, not when it was written.
    let text = String::from_utf8_lossy(&taken[0]);
    let date = text.lines().find(|l| l.starts_with("Date: ")).unwrap();
    let parsed = chrono::DateTime::parse_from_rfc2822(&date[6..]).unwrap();
    assert!((sift::db::now_ms() / 1000 - parsed.timestamp()).abs() < 60);
    std::env::remove_var("SIFT_GMAIL_BASE");
}

/// P5.3: a queued message with no usable recipient fails before any network
/// work — it is never redirected to the sender.
#[tokio::test]
async fn p53_send_without_recipients_fails_and_sends_nothing() {
    let _g = lock_env();
    let server = wiremock::MockServer::start().await;
    std::env::set_var(
        "SIFT_GMAIL_BASE",
        format!("{}/gmail/v1/users/me", server.uri()),
    );
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::path("/gmail/v1/users/me/messages/send"))
        .respond_with(
            wiremock::ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"id": "mSent", "threadId": "t1"})),
        )
        .expect(0)
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let db = sift::db::Db::open(dir.path()).unwrap();
    let acc = db.new_account("ada@x.com", None, None).await.unwrap();
    // A legacy payload (queued before the envelope was stored) whose message
    // names nobody: the old code sent it to ada@x.com.
    use base64::Engine;
    let raw = b"From: ada@x.com\r\nSubject: nobody\r\n\r\nbody";
    let payload = serde_json::json!({
        "raw": base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw),
    })
    .to_string();
    let op = db
        .outbox_enqueue(&acc.id, "send", &payload, None, 0)
        .await
        .unwrap();
    let provider = GmailApiProvider::new(acc.id.clone(), GmailClient::new("t".into()));
    let err = sift::outbox::drain_one(&db, &provider, &acc.id, true)
        .await
        .unwrap_err();
    assert_eq!(
        serde_json::to_value(&err).unwrap()["code"],
        "bad_recipient",
        "no recipient must be a hard failure"
    );
    let state: String = db
        .read(move |c| {
            Ok(c.query_row(
                "SELECT state FROM outbox_ops WHERE id=?",
                rusqlite::params![op],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(state, "failed", "a non-retryable send failure is terminal");
    std::env::remove_var("SIFT_GMAIL_BASE");
}
