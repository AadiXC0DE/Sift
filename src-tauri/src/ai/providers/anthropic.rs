//! Anthropic's Messages API with the user's own key.

use super::{check, client, offline, read_events, Model};
use crate::ai::{failed, interrupted, unusable, OnText, Request};
use crate::errors::SiftError;
use serde_json::{json, Value};

pub const BASE: &str = "https://api.anthropic.com/v1";
const VERSION: &str = "2026-10-21";
/// On a safety decline, let the API retry on a model it picks.
const FALLBACK: &str = "server-side-fallback-2026-07-01";

pub fn models() -> Vec<Model> {
    vec![
        Model::new("claude-opus-5-5", "Claude Opus 5.5"),
        Model::new("claude-sonnet-5-5", "Claude Sonnet 5.5"),
        Model::new("claude-haiku-5-5", "Claude Haiku 5.5"),
    ]
}

/// Whether the key works, without spending anything.
pub async fn verify(key: &str) -> Result<(), SiftError> {
    let response = client(BASE)?
        .get(format!("{BASE}/models"))
        .header("x-api-key", key)
        .header("anthropic-version", VERSION)
        .send()
        .await
        .map_err(offline)?;
    check(response).await.map(|_| ())
}

pub async fn run(
    base: &str,
    key: &str,
    model: &str,
    request: &Request,
    on_text: OnText<'_>,
) -> Result<String, SiftError> {
    let mut call = client(BASE)?
        .post(format!("{base}/messages"))
        .header("x-api-key", key)
        .header("anthropic-version", VERSION);
    if falls_back(model) {
        call = call.header("anthropic-beta", FALLBACK);
    }
    let response = call
        .json(&body(model, request))
        .send()
        .await
        .map_err(offline)?;
    let mut text = String::new();
    let mut stop = String::new();
    read_events(check(response).await?, |event| {
        match event["type"].as_str() {
            Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                let delta = event["delta"]["text"].as_str().unwrap_or("");
                text.push_str(delta);
                on_text(delta);
            }
            Some("message_delta") => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    stop = reason.to_string();
                }
            }
            Some("error") => {
                return Err(failed(
                    "The AI is having problems. Try again in a moment.",
                    true,
                ))
            }
            _ => {}
        }
        Ok(())
    })
    .await?;
    match stop.as_str() {
        "refusal" => Err(unusable("The AI declined this request.")),
        "max_tokens" => Err(unusable(
            "The answer got too long. Try something more specific.",
        )),
        "" => Err(interrupted("The AI stopped before finishing. Try again.")),
        _ => Ok(text),
    }
}

/// Haiku 5.5 has no server-side fallback.
fn falls_back(model: &str) -> bool {
    !model.contains("haiku")
}

fn body(model: &str, request: &Request) -> Value {
    let mut body = json!({
        "model": model,
        "max_tokens": 16000,
        "stream": true,
        "system": request.instructions,
        "messages": [{ "role": "user", "content": request.input() }],
        "output_config": { "effort": if request.quick { "low" } else { "medium" } },
    });
    if let Some(schema) = &request.schema {
        body["output_config"]["format"] = json!({ "type": "json_schema", "schema": schema });
    }
    if falls_back(model) {
        body["fallbacks"] = json!("default");
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_goes_in_the_user_turn_and_no_tools_are_offered() {
        let request = Request {
            instructions: "Summarize.".into(),
            data: json!({ "text": "secret plan" }),
            schema: None,
            quick: false,
        };
        let opus = body("claude-opus-5-5", &request);
        assert_eq!(opus["system"], "Summarize.");
        assert!(opus["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("secret plan"));
        assert!(opus.get("tools").is_none() && opus.get("thinking").is_none());
        assert_eq!(opus["fallbacks"], "default");
        assert!(body("claude-haiku-5-5", &request)
            .get("fallbacks")
            .is_none());
    }
}
