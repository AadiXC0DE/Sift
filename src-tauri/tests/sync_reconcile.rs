#![allow(clippy::await_holding_lock)] // tests serialize env-var servers via a shared mutex (intentional)
static ENV_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
fn lock_env() -> std::sync::MutexGuard<'static, ()> {
    ENV_LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap()
}
use sift::provider::Provider;

// P3-T13: history 404 triggers reconcile
#[tokio::test]
async fn p3_t13_reconcile_on_404() {
    let _g = lock_env();
    let server = wiremock::MockServer::start().await;
    std::env::set_var(
        "SIFT_GMAIL_BASE",
        format!("{}/gmail/v1/users/me", server.uri()),
    );
    std::env::set_var("SIFT_BATCH_URL", format!("{}/batch/gmail/v1", server.uri()));
    let dir = tempfile::tempdir().unwrap();
    let db = sift::db::Db::open(dir.path()).unwrap();
    let acc = db.new_account("a@x", None, None).await.unwrap();
    db.accounts_set_history(&acc.id, "old", 0).await.unwrap();
    // local extra
    db.messages_upsert(sift::db::messages::MsgUpsert {
        id: "mLocal".into(),
        account_id: acc.id.clone(),
        thread_id: "tLocal".into(),
        internal_date: 1,
        label_ids: vec!["INBOX".into()],
        ..Default::default()
    })
    .await
    .unwrap();
    // history 404
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path_regex(".*/history"))
        .respond_with(wiremock::ResponseTemplate::new(404).set_body_string("{}"))
        .mount(&server)
        .await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path_regex(".*/profile"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(
            serde_json::json!({"emailAddress":"a@x","messagesTotal":1,"historyId":"999"}),
        ))
        .mount(&server)
        .await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path_regex(".*/messages$"))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(
            serde_json::json!({"messages": [{"id": "mServer", "threadId": "tServer"}]}),
        ))
        .mount(&server)
        .await;
    wiremock::Mock::given(wiremock::matchers::method("POST"))
    .and(wiremock::matchers::path("/batch/gmail/v1"))
    .respond_with(|req: &wiremock::Request| {
      let ct = req.headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
      let b = ct.split("boundary=").nth(1).unwrap_or("batch").to_string();
      let body = String::from_utf8_lossy(&req.body).to_string();
      let mut out = String::new();
      for line in body.lines() {
        if line.starts_with("GET ") {
          let id = line.split("/messages/").nth(1).unwrap_or("m?").split('?').next().unwrap_or("m?");
          // minimal: metadata returns INBOX for mServer
          out.push_str(&format!("--{b}\r\nContent-Type: application/http\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{{\"id\":\"{id}\",\"threadId\":\"tServer\",\"labelIds\":[\"INBOX\"],\"snippet\":\"s\",\"internalDate\":\"1700000000000\",\"payload\":{{\"headers\":[{{\"name\":\"Subject\",\"value\":\"S\"}}]}}}}\r\n"));
        }
      }
      out.push_str(&format!("--{b}--\r\n"));
      wiremock::ResponseTemplate::new(200).set_body_string(out).insert_header("content-type", format!("multipart/mixed; boundary={b}"))
    })
    .mount(&server).await;
    let provider = sift::provider::gmail::api::GmailApiProvider::new(
        acc.id.clone(),
        sift::provider::gmail::client::GmailClient::new("t".into()),
    );
    let sink = sift::provider::DbSink::new(db.clone());
    let out = provider
        .partial_sync(
            &sift::provider::Cursor::Gmail {
                history_id: "old".into(),
            },
            &sink,
        )
        .await
        .unwrap();
    // Follow-up history 404s on the fresh id; the reconcile's writes must
    // still surface as Synced so the UI can refresh.
    let sift::provider::PartialOutcome::Synced {
        changed_threads, ..
    } = out
    else {
        panic!("expected Synced after reconcile, got NeedsFull");
    };
    assert!(
        changed_threads.iter().any(|(_, t)| t == "tServer"),
        "reconcile insert must be reported even when follow-up history 404s"
    );
    // local extra deleted, server extra inserted
    let has_local: bool = db
        .read(|c| {
            Ok(c.query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE id='mLocal')",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert!(!has_local);
    let has_server: bool = db
        .read(|c| {
            Ok(c.query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE id='mServer')",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert!(has_server);
    std::env::remove_var("SIFT_GMAIL_BASE");
    std::env::remove_var("SIFT_BATCH_URL");
}

async fn mount_batch_metadata(server: &wiremock::MockServer) {
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::path("/batch/gmail/v1"))
        .respond_with(|req: &wiremock::Request| {
            let ct = req
                .headers
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let b = ct.split("boundary=").nth(1).unwrap_or("batch").to_string();
            let body = String::from_utf8_lossy(&req.body).to_string();
            let mut out = String::new();
            for line in body.lines() {
                if line.starts_with("GET ") {
                    let id = line
                        .split("/messages/")
                        .nth(1)
                        .unwrap_or("m?")
                        .split('?')
                        .next()
                        .unwrap_or("m?");
                    let (tid, labels, from, subject) = match id {
                        "mOld" => ("tOld", r#"["INBOX"]"#, "old@x", "Old"),
                        _ => ("tNew", r#"["INBOX","UNREAD"]"#, "new@x", "New"),
                    };
                    out.push_str(&format!(
                        "--{b}\r\nContent-Type: application/http\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{{\"id\":\"{id}\",\"threadId\":\"{tid}\",\"labelIds\":{labels},\"snippet\":\"s\",\"internalDate\":\"1700000000000\",\"payload\":{{\"headers\":[{{\"name\":\"From\",\"value\":\"{from}\"}},{{\"name\":\"Subject\",\"value\":\"{subject}\"}}]}}}}\r\n"
                    ));
                }
            }
            out.push_str(&format!("--{b}--\r\n"));
            wiremock::ResponseTemplate::new(200)
                .set_body_string(out)
                .insert_header("content-type", format!("multipart/mixed; boundary={b}"))
        })
        .mount(server)
        .await;
}

async fn mount_gmail_list(
    server: &wiremock::MockServer,
    messages: serde_json::Value,
    history_id: &str,
) {
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path_regex(".*/profile"))
        .respond_with(
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "emailAddress": "a@x",
                "messagesTotal": 1,
                "historyId": history_id
            })),
        )
        .mount(server)
        .await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path_regex(".*/messages$"))
        .respond_with(
            wiremock::ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "messages": messages })),
        )
        .mount(server)
        .await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path_regex(".*/history"))
        .respond_with(
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "history": [],
                "historyId": history_id
            })),
        )
        .mount(server)
        .await;
}

/// First Gmail OAuth poll reconciles an empty local store: the list must
/// refresh, but historical unread Inbox mail must not notify.
#[tokio::test]
async fn first_reconcile_is_quiet_for_notifications() {
    let _g = lock_env();
    let server = wiremock::MockServer::start().await;
    std::env::set_var(
        "SIFT_GMAIL_BASE",
        format!("{}/gmail/v1/users/me", server.uri()),
    );
    std::env::set_var("SIFT_BATCH_URL", format!("{}/batch/gmail/v1", server.uri()));
    mount_gmail_list(
        &server,
        serde_json::json!([{"id": "mNew", "threadId": "tNew"}]),
        "999",
    )
    .await;
    mount_batch_metadata(&server).await;
    let dir = tempfile::tempdir().unwrap();
    let db = sift::db::Db::open(dir.path()).unwrap();
    let acc = db.new_account("a@x", None, None).await.unwrap();
    let provider = sift::provider::gmail::api::GmailApiProvider::new(
        acc.id.clone(),
        sift::provider::gmail::client::GmailClient::new("t".into()),
    );
    let sink = sift::provider::DbSink::new(db.clone());
    let out = provider
        .partial_sync(
            &sift::provider::Cursor::Gmail {
                history_id: String::new(),
            },
            &sink,
        )
        .await
        .unwrap();
    let sift::provider::PartialOutcome::Synced {
        changed_threads,
        new_inbox,
    } = out
    else {
        panic!("expected Synced");
    };
    assert!(
        changed_threads.iter().any(|(_, t)| t == "tNew"),
        "first ingest must still refresh the list"
    );
    assert!(
        new_inbox.is_empty(),
        "first ingest must not notify for historical unread"
    );
    std::env::remove_var("SIFT_GMAIL_BASE");
    std::env::remove_var("SIFT_BATCH_URL");
}

/// Lost-history gap fill on a mailbox that already has local mail: the
/// missing INBOX+UNREAD message is live new mail.
#[tokio::test]
async fn gap_fill_reconcile_reports_new_inbox() {
    let _g = lock_env();
    let server = wiremock::MockServer::start().await;
    std::env::set_var(
        "SIFT_GMAIL_BASE",
        format!("{}/gmail/v1/users/me", server.uri()),
    );
    std::env::set_var("SIFT_BATCH_URL", format!("{}/batch/gmail/v1", server.uri()));
    mount_gmail_list(
        &server,
        serde_json::json!([
            {"id": "mOld", "threadId": "tOld"},
            {"id": "mNew", "threadId": "tNew"}
        ]),
        "999",
    )
    .await;
    mount_batch_metadata(&server).await;
    let dir = tempfile::tempdir().unwrap();
    let db = sift::db::Db::open(dir.path()).unwrap();
    let acc = db.new_account("a@x", None, None).await.unwrap();
    db.messages_upsert(sift::db::messages::MsgUpsert {
        id: "mOld".into(),
        account_id: acc.id.clone(),
        thread_id: "tOld".into(),
        internal_date: 1,
        label_ids: vec!["INBOX".into()],
        ..Default::default()
    })
    .await
    .unwrap();
    let provider = sift::provider::gmail::api::GmailApiProvider::new(
        acc.id.clone(),
        sift::provider::gmail::client::GmailClient::new("t".into()),
    );
    let sink = sift::provider::DbSink::new(db.clone());
    let out = provider
        .partial_sync(
            &sift::provider::Cursor::Gmail {
                history_id: String::new(),
            },
            &sink,
        )
        .await
        .unwrap();
    let sift::provider::PartialOutcome::Synced { new_inbox, .. } = out else {
        panic!("expected Synced");
    };
    assert_eq!(new_inbox.len(), 1);
    assert_eq!(new_inbox[0].message_id, "mNew");
    assert_eq!(new_inbox[0].thread_id, "tNew");
    std::env::remove_var("SIFT_GMAIL_BASE");
    std::env::remove_var("SIFT_BATCH_URL");
}
