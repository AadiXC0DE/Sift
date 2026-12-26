//! Adapters from a [`Request`](super::Request) to each kind of model.

pub mod anthropic;
pub mod chatgpt;
pub mod claude_code;
pub mod codex;
pub mod compatible;
pub mod opencode;
mod program;
pub mod responses;

use super::{failed, interrupted, unusable, OnText, Request};
use crate::ai::config::{AiConfig, Provider};
use crate::db::Db;
use crate::errors::SiftError;
use futures::StreamExt;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

pub const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/openai";

/// A model may think for a while before its first word, but a connection that
/// says nothing at all for this long is gone.
const SILENCE: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Model {
    pub id: String,
    pub name: String,
}

impl Model {
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
        }
    }
}

/// Send one request to whatever is connected and return the whole answer.
pub async fn run(
    db: &Db,
    config: &AiConfig,
    session: &chatgpt::Session,
    request: &Request,
    on_text: OnText<'_>,
) -> Result<String, SiftError> {
    let provider = config.provider.ok_or_else(|| {
        SiftError::app(
            "ai_not_connected",
            "Connect an AI in Settings first.",
            false,
        )
    })?;
    let model = config.model.as_str();
    match provider {
        Provider::Chatgpt => {
            let token = session.access_token(db).await?;
            match responses::run(responses::BASE, &token, model, request, on_text).await {
                // Refused before anything was written: the token may simply be
                // older than Sift thinks. One new one settles it.
                Err(e) if is_sign_in(&e) => {
                    session.forget_access().await;
                    let token = session.access_token(db).await?;
                    responses::run(responses::BASE, &token, model, request, on_text).await
                }
                other => other,
            }
        }
        Provider::ClaudeCode => claude_code::run(model, request, on_text).await,
        Provider::Codex => codex::run(model, request, on_text).await,
        Provider::Opencode => opencode::run(model, request, on_text).await,
        Provider::Anthropic => {
            anthropic::run(anthropic::BASE, &secret(provider)?, model, request, on_text).await
        }
        Provider::Openai => {
            responses::run(responses::BASE, &secret(provider)?, model, request, on_text).await
        }
        Provider::Gemini => {
            compatible::run(GEMINI_BASE, &secret(provider)?, model, request, on_text).await
        }
        Provider::Local => {
            // Most local servers need no key, so a missing one is fine, and so is
            // a Linux without a keyring. That only matters to one that asks.
            let key = crate::secrets::load(provider.secret_key());
            let given = key.as_ref().ok().and_then(Option::as_deref);
            let answer = compatible::run(
                &config.base_url,
                given.unwrap_or_default(),
                model,
                request,
                on_text,
            );
            match (answer.await, key) {
                (Err(e), Err(locked)) if is_sign_in(&e) => Err(locked),
                (answer, _) => answer,
            }
        }
    }
}

/// Whether the provider refused the credentials themselves.
fn is_sign_in(e: &SiftError) -> bool {
    matches!(e, SiftError::App { code, .. } if code == "ai_sign_in")
}

fn secret(provider: Provider) -> Result<String, SiftError> {
    crate::secrets::load(provider.secret_key())?.ok_or_else(|| {
        SiftError::app(
            "ai_not_connected",
            "Connect this AI again in Settings.",
            false,
        )
    })
}

/// Read a server-sent event stream, handing each `data:` JSON to `on_event`.
pub(crate) async fn read_events(
    response: reqwest::Response,
    mut on_event: impl FnMut(Value) -> Result<(), SiftError>,
) -> Result<(), SiftError> {
    let mut stream = response.bytes_stream();
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        let chunk = tokio::time::timeout(SILENCE, stream.next())
            .await
            .map_err(|_| interrupted("The AI stopped answering. Try again."))?;
        let Some(chunk) = chunk else { return Ok(()) };
        buffer.extend_from_slice(&chunk.map_err(offline)?);
        // Split on bytes: a character may be cut in half between two chunks.
        while let Some(end) = buffer.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                on_event(Value::String(data.into()))?;
            } else if let Ok(event) = serde_json::from_str::<Value>(data) {
                on_event(event)?;
            }
        }
    }
}

pub(crate) fn offline(e: reqwest::Error) -> SiftError {
    let sent = !(e.is_connect() || e.is_builder());
    log::debug!("ai request failed: {}", e.without_url());
    let message = "Couldn’t reach the AI. Check your connection and try again.";
    if sent {
        interrupted(message)
    } else {
        failed(message, true)
    }
}

/// Turn an HTTP error into what the user can do about it. The body is only
/// logged by code: providers may echo the request, which is private mail.
pub(crate) async fn check(response: reqwest::Response) -> Result<reqwest::Response, SiftError> {
    let status = response.status().as_u16();
    if response.status().is_success() {
        return Ok(response);
    }
    let body: Value = response.json().await.unwrap_or_default();
    let error = if body.is_array() {
        &body[0]["error"]
    } else {
        &body["error"]
    };
    let code = ["code", "type", "status"]
        .iter()
        .find_map(|k| error[k].as_str())
        .unwrap_or("");
    // Anthropic has no code of its own for this one.
    let credit = error["message"]
        .as_str()
        .is_some_and(|m| m.contains("credit balance"));
    let code = if credit { "billing_error" } else { code };
    log::warn!("ai request refused: {status} {code}");
    Err(explain(status, code))
}

pub(crate) fn explain(status: u16, code: &str) -> SiftError {
    match (status, code) {
        (_, "subscription_sharing_usage_limit_exceeded") => SiftError::app(
            "ai_plan_limit",
            "You’ve reached the usage limit of your ChatGPT plan or the one you set for Sift.",
            false,
        ),
        (
            _,
            "subscription_sharing_user_not_eligible" | "subscription_sharing_route_not_supported",
        ) => failed(
            "This ChatGPT plan or workspace doesn’t allow use in other apps.",
            false,
        ),
        (_, "insufficient_quota" | "billing_error") | (402, _) => failed(
            "This account has no credit left with the AI company.",
            false,
        ),
        (401, _) => SiftError::app(
            "ai_sign_in",
            "The AI didn’t accept the sign-in. Connect it again in Settings.",
            false,
        ),
        (403, _) => failed(
            "The AI company doesn’t allow this for your account, model or region.",
            false,
        ),
        (404, _) => failed(
            "This model isn’t available to you. Choose another in Settings.",
            false,
        ),
        (413, _) => unusable("This is too long for the model."),
        (429, _) => failed(
            "You’ve reached a usage limit. Wait a little and try again.",
            true,
        ),
        (500.., _) => failed("The AI is having problems. Try again in a moment.", true),
        _ => unusable("The AI couldn’t handle this request."),
    }
}

pub(crate) async fn list_models(base: &str, key: &str) -> Result<Value, SiftError> {
    let mut request = client(base)?
        .get(format!("{base}/models"))
        .timeout(Duration::from_secs(20));
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    check(request.send().await.map_err(offline)?)
        .await?
        .json()
        .await
        .map_err(offline)
}

/// The HTTP client for one provider. Requests that stream have no overall
/// limit, only one on silence (see [`read_events`]) and on connecting. A
/// system proxy is never asked to pass on what should stay on this computer.
pub(crate) fn client(base: &str) -> Result<reqwest::Client, SiftError> {
    let mut builder = crate::http_client().connect_timeout(Duration::from_secs(15));
    if super::config::is_this_computer(base) {
        builder = builder.no_proxy();
    }
    builder.build().map_err(offline)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn request() -> Request {
        Request {
            instructions: "i".into(),
            data: json!({}),
            schema: None,
            quick: true,
        }
    }

    fn events(all: &[Value]) -> ResponseTemplate {
        let body: String = all
            .iter()
            .map(|e| {
                format!(
                    "event: {}\r\ndata: {e}\r\n\r\n",
                    e["type"].as_str().unwrap_or("")
                )
            })
            .collect();
        ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
    }

    async fn serve(
        at: &str,
        key: (&'static str, &'static str),
        answer: ResponseTemplate,
    ) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(at))
            .and(header(key.0, key.1))
            .respond_with(answer)
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn openai_counts_only_a_completed_answer() {
        let delta = json!({ "type": "response.output_text.delta", "delta": "Grüße" });
        let auth = ("authorization", "Bearer k");
        let heard = std::sync::Mutex::new(String::new());
        let hear = |t: &str| heard.lock().unwrap().push_str(t);

        let done = events(&[delta.clone(), json!({ "type": "response.completed" })]);
        let server = serve("/responses", auth, done).await;
        let text = responses::run(&server.uri(), "k", "m", &request(), &hear).await;
        assert_eq!(text.unwrap(), "Grüße");
        assert_eq!(*heard.lock().unwrap(), "Grüße");

        let server = serve("/responses", auth, events(std::slice::from_ref(&delta))).await;
        assert!(responses::run(&server.uri(), "k", "m", &request(), &hear)
            .await
            .is_err());

        let limit = json!({ "type": "response.failed", "response": { "error": { "code": "subscription_sharing_usage_limit_exceeded" } } });
        let server = serve("/responses", auth, events(&[delta, limit])).await;
        let error = responses::run(&server.uri(), "k", "m", &request(), &hear)
            .await
            .unwrap_err();
        assert_eq!(
            serde_json::to_value(&error).unwrap()["code"],
            "ai_plan_limit"
        );
    }

    #[tokio::test]
    async fn anthropic_refusals_and_cut_answers_are_errors() {
        let text = json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": "Yes" } });
        let thinking = json!({ "type": "content_block_delta", "delta": { "type": "thinking_delta", "thinking": "hm" } });
        for (reason, fine) in [
            ("end_turn", true),
            ("refusal", false),
            ("max_tokens", false),
        ] {
            let stop = json!({ "type": "message_delta", "delta": { "stop_reason": reason } });
            let answer = events(&[thinking.clone(), text.clone(), stop]);
            let server = serve("/messages", ("x-api-key", "k"), answer).await;
            let result =
                anthropic::run(&server.uri(), "k", "claude-opus-5-5", &request(), &|_| {}).await;
            assert_eq!(result.ok().as_deref(), fine.then_some("Yes"), "{reason}");
        }
    }

    #[tokio::test]
    async fn an_error_page_becomes_a_sentence_without_its_contents() {
        for (status, words) in [
            (401, "sign-in"),
            (404, "model"),
            (429, "limit"),
            (529, "problems"),
        ] {
            let answer = ResponseTemplate::new(status).set_body_json(
                json!({ "error": { "type": "x", "message": "echo of private mail" } }),
            );
            let server = serve("/chat/completions", ("authorization", "Bearer k"), answer).await;
            let error = compatible::run(&server.uri(), "k", "m", &request(), &|_| {})
                .await
                .unwrap_err();
            let shown = error.to_string();
            assert!(
                shown.contains(words) && !shown.contains("private"),
                "{status}: {shown}"
            );
        }
    }
}
