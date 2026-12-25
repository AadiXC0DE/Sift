//! Commands for AI on the user's own plan. See `docs/ai.md`.

use crate::ai::config::{check_base_url, is_this_computer, AiConfig, Provider};
use crate::ai::providers::{
    anthropic, chatgpt, claude_code, codex, compatible, responses, Model, GEMINI_BASE,
};
use crate::ai::tasks::{self, Event, Output, Task};
use crate::app_state::AppState;
use crate::errors::SiftError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use tauri::ipc::Channel;
use tauri::State;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct AiState {
    chatgpt: chatgpt::Session,
    /// What is running, by the id the interface gave it.
    running: Mutex<HashMap<String, CancellationToken>>,
    /// One change to the settings at a time: two that overlap would each write
    /// back what the other had just changed.
    settings: tokio::sync::Mutex<()>,
}

impl AiState {
    /// Run something the interface can cancel. Dropping the future closes the
    /// connection or ends the program behind it.
    async fn cancellable<T>(
        &self,
        id: &str,
        work: impl Future<Output = Result<T, SiftError>>,
    ) -> Result<T, SiftError> {
        let lock = || self.running.lock().unwrap_or_else(|e| e.into_inner());
        // A cancel can overtake the request it is for; it left its mark then.
        let token = lock().entry(id.to_string()).or_default().clone();
        let result = tokio::select! {
            biased;
            _ = token.cancelled() => Err(SiftError::app("ai_cancelled", "Stopped.", false)),
            result = work => result,
        };
        lock().remove(id);
        result
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    #[serde(flatten)]
    config: AiConfig,
    /// Whether the Claude Code program is on this computer.
    has_claude_code: bool,
    /// Whether the Codex program is.
    has_codex: bool,
    /// ChatGPT accounts used before, to offer them again. The last one first.
    chatgpt_accounts: Vec<String>,
    /// Whether a local model's address really is on this computer.
    on_this_computer: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    provider: Provider,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    base_url: String,
    /// ChatGPT only.
    #[serde(default)]
    account: chatgpt::Account,
}

async fn status(state: &AppState, config: AiConfig) -> Result<AiStatus, SiftError> {
    Ok(AiStatus {
        on_this_computer: is_this_computer(&config.base_url),
        config,
        has_claude_code: claude_code::find().is_some(),
        has_codex: codex::find().is_some(),
        chatgpt_accounts: chatgpt::Registrations::load(&state.db).await?.emails(),
    })
}

#[tauri::command]
pub async fn ai_status(state: State<'_, AppState>) -> Result<AiStatus, SiftError> {
    let config = AiConfig::load(&state.db).await?;
    status(&state, config).await
}

/// Connect a provider. It is checked first, so a saved choice always works.
#[tauri::command]
pub async fn ai_connect(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    id: String,
    connection: Connection,
) -> Result<AiStatus, SiftError> {
    let provider = connection.provider;
    let key = connection.api_key.trim().to_string();
    let (mut account, mut base_url) = (String::new(), String::new());
    let models = ai
        .cancellable(&id, async {
            Ok(match provider {
                Provider::Chatgpt => {
                    let open = |url: &str| {
                        crate::opener::open(&app, url).map_err(|e| SiftError::Oauth(e.to_string()))
                    };
                    account = ai
                        .chatgpt
                        .sign_in(&state.db, connection.account, open)
                        .await?;
                    let token = ai.chatgpt.access_token(&state.db).await?;
                    responses::models(&token).await?
                }
                Provider::ClaudeCode => {
                    account = claude_code::account().await?;
                    claude_code::models()
                }
                Provider::Codex => {
                    let models;
                    (account, models) = codex::account_and_models().await?;
                    models
                }
                Provider::Anthropic => {
                    anthropic::verify(&key).await?;
                    anthropic::models()
                }
                Provider::Openai => responses::models(&key).await?,
                Provider::Gemini => compatible::models(GEMINI_BASE, &key).await?,
                Provider::Local => {
                    base_url = check_base_url(&connection.base_url)?;
                    compatible::models(&base_url, &key).await?
                }
            })
        })
        .await?;
    if key.is_empty() {
        // A local model that no longer needs a key must not keep an old one.
        if provider == Provider::Local {
            crate::secrets::remove(provider.secret_key())?;
        }
    } else {
        crate::secrets::store(provider.secret_key(), &key)?;
    }
    let _one_at_a_time = ai.settings.lock().await;
    let mut config = AiConfig::load(&state.db).await?;
    config.account = account;
    config.base_url = base_url;
    if config.provider != Some(provider) || !models.iter().any(|m| m.id == config.model) {
        config.model = default_model(provider, &models);
    }
    config.provider = Some(provider);
    config.save(&state.db).await?;
    status(&state, config).await
}

/// The first model that is meant for everyday work: lists start with the best
/// one, but “pro” models are slow and use a plan up quickly. Gemini's list is
/// in no useful order, so its everyday family is picked by name.
fn default_model(provider: Provider, models: &[Model]) -> String {
    let everyday = |m: &&Model| match provider {
        Provider::Gemini => {
            m.id.contains("flash") && !m.id.contains("lite") && !m.id.contains("preview")
        }
        _ => !m.id.contains("pro"),
    };
    models
        .iter()
        .find(everyday)
        .or(models.first())
        .map(|m| m.id.clone())
        .unwrap_or_default()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Disconnected {
    status: AiStatus,
    /// False when OpenAI could not be told; the user can do it on their site.
    confirmed: bool,
}

#[tauri::command]
pub async fn ai_disconnect(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
) -> Result<Disconnected, SiftError> {
    let _one_at_a_time = ai.settings.lock().await;
    let mut config = AiConfig::load(&state.db).await?;
    let mut confirmed = true;
    match config.provider {
        Some(Provider::Chatgpt) => confirmed = ai.chatgpt.sign_out(&state.db).await?,
        Some(provider) => crate::secrets::remove(provider.secret_key())?,
        None => {}
    }
    config.provider = None;
    config.model.clear();
    config.account.clear();
    config.base_url.clear();
    config.save(&state.db).await?;
    Ok(Disconnected {
        status: status(&state, config).await?,
        confirmed,
    })
}

#[tauri::command]
pub async fn ai_models(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
) -> Result<Vec<Model>, SiftError> {
    let config = AiConfig::load(&state.db).await?;
    let Some(provider) = config.provider else {
        return Ok(vec![]);
    };
    let key = || crate::secrets::load(provider.secret_key()).map(Option::unwrap_or_default);
    match provider {
        Provider::Chatgpt => responses::models(&ai.chatgpt.access_token(&state.db).await?).await,
        Provider::ClaudeCode => Ok(claude_code::models()),
        Provider::Codex => codex::models().await,
        Provider::Anthropic => Ok(anthropic::models()),
        Provider::Openai => responses::models(&key()?).await,
        Provider::Gemini => compatible::models(GEMINI_BASE, &key()?).await,
        Provider::Local => compatible::models(&config.base_url, &key()?).await,
    }
}

/// The choices that do not need a connection check.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    model: Option<String>,
    style: Option<String>,
    excluded_accounts: Option<Vec<String>>,
    ready_replies: Option<bool>,
}

#[tauri::command]
pub async fn ai_update(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    preferences: Preferences,
) -> Result<AiStatus, SiftError> {
    let _one_at_a_time = ai.settings.lock().await;
    let mut config = AiConfig::load(&state.db).await?;
    if let Some(model) = preferences.model {
        config.model = model;
    }
    if let Some(style) = preferences.style {
        config.style = crate::ai::text::clip(style.trim(), 1_000);
    }
    if let Some(excluded) = preferences.excluded_accounts {
        config.excluded_accounts = excluded;
    }
    if let Some(ready) = preferences.ready_replies {
        config.ready_replies = ready;
    }
    config.save(&state.db).await?;
    status(&state, config).await
}

#[tauri::command]
pub async fn ai_run(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    id: String,
    task: Task,
    on_event: Channel<Event>,
) -> Result<Output, SiftError> {
    let send = |event: Event| {
        let _ = on_event.send(event);
    };
    ai.cancellable(&id, async {
        let config = AiConfig::load(&state.db).await?;
        tasks::run(&state, &config, &ai.chatgpt, task, &send).await
    })
    .await
}

#[tauri::command]
pub fn ai_cancel(ai: State<'_, AiState>, id: String) {
    let mut running = ai.running.lock().unwrap_or_else(|e| e.into_inner());
    // Marks for requests that never came are few, but they are not kept for ever.
    if running.len() > 100 {
        running.retain(|_, token| !token.is_cancelled());
    }
    running.entry(id).or_default().cancel();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_not_the_most_expensive_model() {
        let models = [
            Model::new("gpt-6-pro", "Pro"),
            Model::new("gpt-6", "GPT-6"),
            Model::new("gpt-5", "GPT-5"),
        ];
        assert_eq!(default_model(Provider::Openai, &models), "gpt-6");
        assert_eq!(default_model(Provider::Openai, &models[..1]), "gpt-6-pro");
        assert_eq!(default_model(Provider::Openai, &[]), "");
        let gemini = [
            "gemini-pro-latest",
            "gemini-flash-lite-latest",
            "gemini-flash-latest",
        ]
        .map(|id| Model::new(id, id));
        assert_eq!(
            default_model(Provider::Gemini, &gemini),
            "gemini-flash-latest"
        );
    }

    #[tokio::test]
    async fn cancelling_drops_the_work_and_forgets_it() {
        struct Dropped<'a>(&'a std::sync::atomic::AtomicBool);
        impl Drop for Dropped<'_> {
            fn drop(&mut self) {
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let ai = AiState::default();
        let gone = std::sync::atomic::AtomicBool::new(false);
        let guard = Dropped(&gone);
        let work = async {
            let _guard = guard;
            std::future::pending::<Result<(), SiftError>>().await
        };
        let cancel = async {
            tokio::task::yield_now().await;
            ai.running.lock().unwrap()["1"].cancel();
        };
        let (result, ()) = tokio::join!(ai.cancellable("1", work), cancel);
        assert!(result.is_err());
        assert!(gone.load(std::sync::atomic::Ordering::SeqCst));
        assert!(ai.running.lock().unwrap().is_empty());

        // The cancel arrives before the request it is for.
        ai.running
            .lock()
            .unwrap()
            .entry("2".into())
            .or_default()
            .cancel();
        let work = async { Ok::<_, SiftError>("sent anyway") };
        assert!(ai.cancellable("2", work).await.is_err());
    }
}
