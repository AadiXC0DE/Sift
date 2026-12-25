//! The OpenAI chat-completions shape: Gemini, Ollama, LM Studio and others.

use super::{check, client, list_models, offline, read_events, Model};
use crate::ai::{failed, OnText, Request};
use crate::errors::SiftError;
use serde_json::json;

pub async fn run(
    base: &str,
    key: &str,
    model: &str,
    request: &Request,
    on_text: OnText<'_>,
) -> Result<String, SiftError> {
    // Support for `response_format` varies between servers, so the schema goes
    // in the instructions and the answer is parsed leniently.
    let body = json!({
        "model": model,
        "stream": true,
        "messages": [
            { "role": "system", "content": request.instructions_with_schema() },
            { "role": "user", "content": request.input() },
        ],
    });
    let mut call = client(base)?
        .post(format!("{base}/chat/completions"))
        .json(&body);
    if !key.is_empty() {
        call = call.bearer_auth(key);
    }
    let mut text = String::new();
    let mut end = String::new();
    read_events(check(call.send().await.map_err(offline)?).await?, |event| {
        if !event["error"].is_null() {
            return Err(failed(
                "The model stopped before finishing. Try again.",
                true,
            ));
        }
        if event == "[DONE]" && end.is_empty() {
            end = "stop".into();
        }
        if let Some(reason) = event["choices"][0]["finish_reason"].as_str() {
            end = reason.to_lowercase();
        }
        let delta = event["choices"][0]["delta"]["content"]
            .as_str()
            .unwrap_or("");
        text.push_str(delta);
        if !delta.is_empty() {
            on_text(delta);
        }
        Ok(())
    })
    .await?;
    match end.as_str() {
        "stop" => {}
        "length" => {
            return Err(failed(
                "The answer got too long for this model. Try something more specific.",
                false,
            ))
        }
        _ => {
            return Err(failed(
                "The model stopped before finishing. Try again.",
                true,
            ))
        }
    }
    if text.trim().is_empty() {
        return Err(failed(
            "The model returned nothing. Try again or choose another model.",
            true,
        ));
    }
    Ok(text)
}

pub async fn models(base: &str, key: &str) -> Result<Vec<Model>, SiftError> {
    let list = list_models(base, key).await?;
    let mut models: Vec<Model> = list["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        // Gemini prefixes its ids and lists models that cannot write.
        .map(|id| id.strip_prefix("models/").unwrap_or(id))
        .filter(|id| base != super::GEMINI_BASE || id.starts_with("gemini-"))
        .filter(|id| {
            let other = [
                "embed", "imagen", "veo", "tts", "aqa", "image", "live", "audio",
            ];
            !other.iter().any(|x| id.contains(x))
        })
        .map(|id| {
            // Ollama lists models that run on its own servers next to local ones.
            let remote = id.ends_with("-cloud") || id.ends_with(":cloud");
            let name = if remote {
                format!("{id} (runs at Ollama, not here)")
            } else {
                id.to_string()
            };
            Model::new(id, &name)
        })
        .collect();
    models.sort_by(|a, b| {
        let remote = |m: &Model| m.name != m.id;
        remote(a).cmp(&remote(b)).then_with(|| b.id.cmp(&a.id))
    });
    if models.is_empty() {
        return Err(failed("No models found there. Is one downloaded?", false));
    }
    Ok(models)
}
