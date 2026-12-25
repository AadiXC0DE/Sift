//! Files that are downloaded because a summary or a question is about them.
//! One test: the address of the pretend Gmail is a variable of the process.

use sift::ai::files::{attach, From, Said};
use sift::ai::mail::read_thread;
use sift::app_state::{AppState, TokenInfo};
use sift::db::{attachments::AttPut, messages::MsgUpsert, now_ms, Db};
use sift::provider::gmail::{api::GmailApiProvider, client::GmailClient};
use std::sync::Arc;
use wiremock::matchers::path_regex;
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn a_request_downloads_a_few_files_once_and_a_draft_none() {
    let gmail = MockServer::start().await;
    // "Sixty days" in base64.
    Mock::given(path_regex("^/messages/m./attachments/"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "size": 10, "data": "U2l4dHkgZGF5cw==" })),
        )
        .mount(&gmail)
        .await;
    std::env::set_var("SIFT_GMAIL_BASE", gmail.uri());
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db.new_account("a@x.com", None, None).await.unwrap().id;
    for (message, at) in [("m1", 1), ("m2", 2)] {
        db.messages_upsert(MsgUpsert {
            id: message.into(),
            account_id: account.clone(),
            thread_id: "t".into(),
            internal_date: at,
            has_attachments: true,
            ..Default::default()
        })
        .await
        .unwrap();
        let sizes = [("1.txt", 10), ("2.txt", 10), ("3.txt", 10), ("4.txt", 10)];
        let others = [("huge.txt", 11 * 1024 * 1024), ("photo.jpg", 10)];
        for (name, size) in sizes.into_iter().chain(others) {
            db.attachments_put(AttPut {
                id: format!("{message}-{name}"),
                account_id: account.clone(),
                message_id: message.into(),
                gmail_att_id: Some(format!("g-{name}")),
                part_id: name.into(),
                filename: Some(name.into()),
                mime: String::new(),
                size,
                content_id: None,
                is_inline: false,
                data: None,
            })
            .await
            .unwrap();
        }
    }
    let state = AppState::new(db, dir.path().to_path_buf());
    let token = TokenInfo {
        access: "t".into(),
        expires_at: now_ms() + 3_600_000,
    };
    state.tokens.write().await.insert(account.clone(), token);
    let provider = GmailApiProvider::new(account.clone(), GmailClient::new("t".into()));
    let providers = &state.providers;
    providers
        .write()
        .await
        .insert(account.clone(), Arc::new(provider));

    let read = |from: From| {
        let (state, account) = (&state, &account);
        async move {
            let mut mail = read_thread(&state.db, account, "t").await.unwrap();
            attach(state, &mut mail, from).await.unwrap();
            mail.iter()
                .map(|m| {
                    assert_eq!(m.files.len(), 6, "every file is named");
                    assert_eq!(m.files[5].said, Said::Name, "a picture has no text");
                    assert!(matches!(m.files[4].said, Said::Unread(_)), "too large");
                    let text = Said::Text("Sixty days".into());
                    m.files.iter().filter(|f| f.said == text).count()
                })
                .collect::<Vec<_>>()
        }
    };
    let downloads = || async { gmail.received_requests().await.unwrap().len() };

    assert_eq!(read(From::Stored).await, [0, 0]);
    assert_eq!(downloads().await, 0, "a draft uses what is here");
    assert_eq!(read(From::Download).await, [1, 4], "the newest first");
    assert_eq!(downloads().await, 5);
    assert_eq!(read(From::Stored).await, [1, 4], "and then they are here");
    assert_eq!(read(From::Download).await, [4, 4]);
    assert_eq!(downloads().await, 8, "nothing is downloaded twice");
    std::env::remove_var("SIFT_GMAIL_BASE");
}
