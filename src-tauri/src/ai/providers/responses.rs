//! OpenAI's Responses API: an API key or a ChatGPT plan token.

use super::{check, client, explain, list_models, offline, read_events, Model};
use crate::ai::{interrupted, unusable, OnText, Request};
use crate::errors::SiftError;
use serde_json::{json, Value};

pub const BASE: &str = "https://api.openai.com/v1";

pub async fn run(
    base: &str,
    token: &str,
    model: &str,
    request: &Request,
    on_text: OnText<'_>,
) -> Result<String, SiftError> {
    let response = client(base)?
        .post(format!("{base}/responses"))
        .bearer_auth(token)
        .json(&body(model, request))
        .send()
        .await
        .map_err(offline)?;
    let mut text = String::new();
    let mut done = false;
    read_events(check(response).await?, |event| {
        match event["type"].as_str() {
            Some("response.output_text.delta") => {
                let delta = event["delta"].as_str().unwrap_or("");
                text.push_str(delta);
                on_text(delta);
            }
            Some("response.completed") => done = true,
            Some("response.refusal.delta") => {
                return Err(unusable("The AI declined this request."))
            }
            Some("response.failed") => {
                let code = event["response"]["error"]["code"].as_str().unwrap_or("");
                return Err(match code {
                    "rate_limit_exceeded" => explain(429, code),
                    code if code.starts_with("subscription_") => explain(500, code),
                    _ => interrupted("The AI stopped before finishing. Try again."),
                });
            }
            Some("response.incomplete" | "error") => {
                return Err(interrupted("The AI stopped before finishing. Try again."))
            }
            _ => {}
        }
        Ok(())
    })
    .await?;
    if !done {
        return Err(interrupted("The AI stopped before finishing. Try again."));
    }
    Ok(text)
}

/// Models before GPT-5, and the plain chat ones, reject a reasoning setting.
fn reasons(model: &str) -> bool {
    let generation = model
        .strip_prefix("gpt-")
        .and_then(|rest| rest.split(['.', '-']).next())
        .and_then(|n| n.parse::<u32>().ok());
    generation.is_some_and(|n| n >= 5) && !model.contains("chat")
}

/// `store: false` and `stream: true` are required for plan usage, and the only
/// optional fields sent are ones that route accepts.
fn body(model: &str, request: &Request) -> Value {
    let mut body = json!({
        "model": model,
        "instructions": request.instructions,
        "input": [{ "role": "user", "content": request.input() }],
        "store": false,
        "stream": true,
    });
    if reasons(model) {
        body["reasoning"] = json!({ "effort": if request.quick { "low" } else { "medium" } });
    }
    if let Some(schema) = &request.schema {
        body["text"] = json!({
            "format": { "type": "json_schema", "name": "answer", "strict": true, "schema": schema }
        });
    }
    body
}

/// Plan tokens get a catalog with display names; API keys get bare ids.
pub async fn models(token: &str) -> Result<Vec<Model>, SiftError> {
    let list = list_models(BASE, token).await?;
    Ok(parse_models(&list))
}

fn parse_models(list: &Value) -> Vec<Model> {
    if let Some(models) = list["models"].as_array() {
        return models
            .iter()
            .filter(|m| m["visibility"] == "list")
            .filter_map(|m| {
                let id = m["slug"].as_str()?;
                Some(Model::new(id, m["display_name"].as_str().unwrap_or(id)))
            })
            .collect();
    }
    let mut models: Vec<(i64, Model)> = list["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["id"].as_str()?;
            let other = [
                "audio",
                "image",
                "realtime",
                "transcribe",
                "tts",
                "search",
                "embedding",
                "moderation",
            ];
            let writes = id.starts_with("gpt-") && !other.iter().any(|o| id.contains(o));
            writes.then(|| (m["created"].as_i64().unwrap_or(0), Model::new(id, id)))
        })
        .collect();
    models.sort_by_key(|(created, _)| std::cmp::Reverse(*created));
    models.into_iter().map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_never_ask_openai_to_keep_mail() {
        let request = Request {
            instructions: "Summarize.".into(),
            data: json!({ "text": "hi" }),
            schema: Some(json!({ "type": "object" })),
            quick: true,
        };
        let body = body("gpt-x", &request);
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert_eq!(body["text"]["format"]["strict"], true);
        assert!(body.get("tools").is_none());
        assert!(!body["instructions"].as_str().unwrap().contains("hi"));
    }

    #[test]
    fn only_reasoning_models_are_told_how_hard_to_think() {
        for (model, expected) in [
            ("gpt-6.2-sol", true),
            ("gpt-5-mini", true),
            ("gpt-5-chat-latest", false),
            ("gpt-4o", false),
            ("gpt-4.1", false),
        ] {
            assert_eq!(reasons(model), expected, "{model}");
        }
    }

    #[test]
    fn both_model_lists_are_understood() {
        let plan = json!({ "models": [
            { "slug": "gpt-a", "display_name": "GPT A", "visibility": "list" },
            { "slug": "hidden", "display_name": "H", "visibility": "hide" },
        ]});
        assert_eq!(parse_models(&plan), vec![Model::new("gpt-a", "GPT A")]);
        let key = json!({ "data": [
            { "id": "gpt-old", "created": 1 }, { "id": "gpt-new", "created": 2 },
            { "id": "gpt-4o-audio-preview", "created": 3 }, { "id": "whisper-1", "created": 4 },
        ]});
        let ids: Vec<_> = parse_models(&key).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["gpt-new", "gpt-old"]);
    }
}
