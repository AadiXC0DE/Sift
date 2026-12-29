//! Commands for AI on the user's own plan. See `docs/ai.md`.

use crate::ai::config::{check_base_url, is_this_computer, AiConfig, Provider};
use crate::ai::providers::{
    anthropic, chatgpt, claude_code, codex, compatible, opencode, responses, Model, GEMINI_BASE,
};
use crate::ai::tasks::{self, Event, Output, Task};
use crate::app_state::AppState;
use crate::errors::SiftError;
use crate::follow_ups;
use crate::lessons::{self, Lesson};
use crate::prepared;
use crate::promises;
use crate::rules;
use crate::sorting;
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
    pub(super) settings: tokio::sync::Mutex<()>,
}

impl AiState {
    pub(crate) fn session(&self) -> &chatgpt::Session {
        &self.chatgpt
    }

    /// The switch for ready replies became the one that prepares new mail.
    /// Somebody who had turned that on starts with the mail that comes now.
    pub(crate) async fn adopt_older_switch(&self, db: &crate::db::Db) -> Result<(), SiftError> {
        let _one_at_a_time = self.settings.lock().await;
        let mut config = AiConfig::load(db).await?;
        if config.prepare_inbox && config.prepare_since == 0 {
            prepared::begin(db, &mut config, false).await?;
            config.save(db).await?;
        }
        Ok(())
    }

    /// Run something the interface can cancel. Dropping the future closes the
    /// connection or ends the program behind it.
    pub(super) async fn cancellable<T>(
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
    /// Whether the OpenCode program is.
    has_opencode: bool,
    /// ChatGPT accounts used before, to offer them again. The last one first.
    chatgpt_accounts: Vec<String>,
    /// Whether a local model's address really is on this computer.
    on_this_computer: bool,
    prepared: prepared::Today,
    /// The user has yet to say what this AI may do by itself.
    needs_setup: bool,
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

pub(super) async fn status(state: &AppState, config: AiConfig) -> Result<AiStatus, SiftError> {
    Ok(AiStatus {
        needs_setup: !config.is_set_up(),
        on_this_computer: is_this_computer(&config.base_url),
        config,
        has_claude_code: claude_code::find().is_some(),
        has_codex: codex::find().is_some(),
        has_opencode: opencode::find().is_some(),
        chatgpt_accounts: chatgpt::Registrations::load(&state.db).await?.emails(),
        prepared: prepared::today(&state.db).await?,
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
                Provider::Opencode => {
                    let models;
                    (account, models) = opencode::account_and_models().await?;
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
    let was_connected = config.provider.is_some();
    let sorted = config.sorts();
    config.account = account;
    config.base_url = base_url;
    if config.provider != Some(provider) || !models.iter().any(|m| m.id == config.model) {
        config.model = default_model(provider, &models);
    }
    config.provider = Some(provider);
    config.fast_model = fast_model(provider, &models);
    // It was turned on for somebody else's AI: that has to be decided again.
    let other = !config.agreed();
    config.prepare_inbox &= !other;
    config.complete &= !other;
    config.follow_ups &= !other;
    config.promises &= !other;
    config.learn &= !other;
    if !was_connected {
        // What came while nothing was connected is left alone.
        config.prepare_since = crate::db::now_ms();
        prepared::forget_queue(&state.db).await?;
    }
    if config.sorts() && !sorted {
        // The same goes for tabs in words.
        config.sort_since = crate::db::now_ms();
    }
    config.save(&state.db).await?;
    // A request that is running is for what was connected before.
    state.rules.stop_request();
    if config.runs_rules() {
        rules::words::resume(&state.db).await?;
        state.rules.start_now();
    }
    state.sorting.stop_request();
    if config.sorts() {
        sorting::resume(&state.db).await?;
        state.sorting.start_now();
    }
    if other {
        prepared::forget(&state.db, None).await?;
        follow_ups::forget(&state.db, None).await?;
        promises::forget(&state.db, None).await?;
        lessons::forget_pairs(&state.db).await?;
    }
    if config.prepares() {
        prepared::resume(&state.db).await?;
        state.prepared.start_now();
    }
    if config.follows_up() {
        follow_ups::resume(&state.db).await?;
        state.follow_ups.start_now();
    }
    if config.keeps_promises() {
        promises::resume(&state.db).await?;
        state.promises.start_now();
    }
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
        // The user chose one there already.
        Provider::Opencode => true,
        _ => !m.id.contains("pro"),
    };
    models
        .iter()
        .find(everyday)
        .or(models.first())
        .map(|m| m.id.clone())
        .unwrap_or_default()
}

/// A quick model for the words offered while somebody writes. A list says
/// nothing about speed, but the small ones are named alike. Not the smallest:
/// those mix up who does what, and are hardly any quicker.
fn fast_model(provider: Provider, models: &[Model]) -> String {
    let small = ["mini", "sonnet", "flash", "nano", "haiku"];
    let named = |name: &str| {
        models.iter().find(|m| {
            let other = ["preview", "audio", "lite"];
            m.id.contains(name) && !other.iter().any(|o| m.id.contains(o))
        })
    };
    match provider {
        // Whatever the user runs or chose there is what there is.
        Provider::Local | Provider::Opencode => None,
        Provider::Gemini => named("flash"),
        _ => small.iter().find_map(|name| named(name)),
    }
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
    state.prepared.stop_request();
    state.sorting.stop_request();
    state.follow_ups.stop_request();
    state.promises.stop_request();
    state.lessons.stop_request();
    state.rules.stop_request();
    Ok(Disconnected {
        status: status(&state, config).await?,
        confirmed,
    })
}

/// The user sent a text that the AI had written, with their changes.
#[tauri::command]
pub async fn ai_draft_sent(
    state: State<'_, AppState>,
    account_id: String,
    written: String,
    sent: String,
) -> Result<(), SiftError> {
    if lessons::sent(&state.db, &account_id, &written, &sent).await? {
        state.lessons.mail_arrived();
    }
    Ok(())
}

/// What Sift learned from such changes.
#[tauri::command]
pub async fn lessons_list(state: State<'_, AppState>) -> Result<Vec<Lesson>, SiftError> {
    lessons::all(&state.db).await
}

/// Write one down, put one right, or take one out with an empty text.
#[tauri::command]
pub async fn lessons_put(
    state: State<'_, AppState>,
    id: Option<i64>,
    text: String,
) -> Result<Vec<Lesson>, SiftError> {
    lessons::put(&state.db, id, &text).await?;
    lessons::all(&state.db).await
}

#[tauri::command]
pub async fn lessons_seen(state: State<'_, AppState>) -> Result<(), SiftError> {
    lessons::seen(&state.db).await
}

#[tauri::command]
pub async fn ai_models(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
) -> Result<Vec<Model>, SiftError> {
    let config = AiConfig::load(&state.db).await?;
    models_of(&state, &ai, &config).await
}

async fn models_of(
    state: &AppState,
    ai: &AiState,
    config: &AiConfig,
) -> Result<Vec<Model>, SiftError> {
    let Some(provider) = config.provider else {
        return Ok(vec![]);
    };
    let key = || crate::secrets::load(provider.secret_key()).map(Option::unwrap_or_default);
    match provider {
        Provider::Chatgpt => responses::models(&ai.chatgpt.access_token(&state.db).await?).await,
        Provider::ClaudeCode => Ok(claude_code::models()),
        Provider::Codex => codex::models().await,
        Provider::Opencode => Ok(opencode::account_and_models().await?.1),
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
    prepare_inbox: Option<bool>,
    prepare_limit: Option<u32>,
    complete: Option<bool>,
    follow_ups: Option<bool>,
    promises: Option<bool>,
    learn: Option<bool>,
    /// The user has decided what this AI may do.
    set_up: Option<bool>,
}

#[tauri::command]
pub async fn ai_update(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    preferences: Preferences,
) -> Result<AiStatus, SiftError> {
    // Connected before there was a use for a second model.
    let before = AiConfig::load(&state.db).await?;
    let quick = match before.provider {
        Some(provider) if preferences.complete == Some(true) && before.fast_model.is_empty() => {
            let models = models_of(&state, &ai, &before).await.unwrap_or_default();
            Some((provider, fast_model(provider, &models)))
        }
        _ => None,
    };
    let _one_at_a_time = ai.settings.lock().await;
    let mut config = AiConfig::load(&state.db).await?;
    if let Some((_, model)) = quick.filter(|(provider, _)| config.provider == Some(*provider)) {
        config.fast_model = model;
    }
    if let Some(model) = preferences.model {
        config.model = model;
    }
    if let Some(style) = preferences.style {
        config.style = crate::ai::text::clip(style.trim(), 1_000);
    }
    let excluding = preferences.excluded_accounts.is_some();
    if let Some(excluded) = preferences.excluded_accounts {
        config.exclude(excluded, crate::db::now_ms());
    }
    if let Some(limit) = preferences.prepare_limit {
        config.prepare_limit = limit.clamp(1, 1_000);
    }
    let turned_on = preferences.prepare_inbox == Some(true) && !config.prepares();
    let turned_off = preferences.prepare_inbox == Some(false);
    if turned_on {
        prepared::begin(&state.db, &mut config, true).await?;
        config.accept_more();
    }
    config.prepare_inbox = (config.prepare_inbox || turned_on) && !turned_off;
    if let Some(on) = preferences.complete {
        config.complete = on;
    }
    if let Some(on) = preferences.follow_ups {
        config.follow_ups = on;
    }
    if let Some(on) = preferences.promises {
        config.promises = on;
    }
    if let Some(on) = preferences.learn {
        config.learn = on;
    }
    let turned_on_more = [
        preferences.complete,
        preferences.follow_ups,
        preferences.promises,
        preferences.learn,
    ];
    if turned_on_more.contains(&Some(true)) {
        config.agree();
    }
    if preferences.set_up == Some(true) {
        config.set_up();
    }
    config.save(&state.db).await?;
    match preferences.follow_ups {
        Some(true) => {
            follow_ups::resume(&state.db).await?;
            state.follow_ups.start_now();
        }
        Some(false) => {
            follow_ups::forget(&state.db, None).await?;
            state.follow_ups.stop_request();
        }
        None => {}
    }
    match preferences.promises {
        Some(true) => {
            promises::resume(&state.db).await?;
            state.promises.start_now();
        }
        Some(false) => {
            promises::forget(&state.db, None).await?;
            state.promises.stop_request();
        }
        None => {}
    }
    if preferences.learn == Some(false) {
        lessons::forget_pairs(&state.db).await?;
        state.lessons.stop_request();
    }
    // Only after it is saved: what is running looks at the setting again.
    if turned_off {
        prepared::forget(&state.db, None).await?;
        state.prepared.stop_request();
    } else if excluding {
        prepared::forget(&state.db, Some(config.excluded_accounts.clone())).await?;
        state.prepared.stop_request();
    }
    if excluding {
        follow_ups::forget(&state.db, Some(config.excluded_accounts.clone())).await?;
        state.follow_ups.stop_request();
        state.follow_ups.start_now();
        promises::forget(&state.db, Some(config.excluded_accounts.clone())).await?;
        lessons::forget_accounts(&state.db, config.excluded_accounts.clone()).await?;
        state.lessons.stop_request();
        state.promises.stop_request();
        state.promises.start_now();
        rules::words::forget(&state.db, config.excluded_accounts.clone()).await?;
        state.rules.stop_request();
        state.rules.start_now();
        sorting::forget(&state.db, config.excluded_accounts.clone()).await?;
        state.sorting.stop_request();
        state.sorting.start_now();
    }
    if turned_on || excluding || preferences.prepare_limit.is_some() {
        state.prepared.start_now();
    }
    if turned_off || excluding {
        // The lines in the lists changed.
        state.emit_event(
            "store:threads",
            serde_json::json!({ "account_id": "", "thread_ids": [] }),
        );
    }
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
    fn suggestions_while_writing_use_a_small_model() {
        let fast = |provider, ids: &[&str]| {
            let models: Vec<_> = ids.iter().map(|id| Model::new(id, id)).collect();
            fast_model(provider, &models)
        };
        let openai = ["gpt-6", "gpt-6-mini", "gpt-6-nano"];
        assert_eq!(fast(Provider::Openai, &openai), "gpt-6-mini");
        assert_eq!(fast(Provider::Chatgpt, &openai[..2]), "gpt-6-mini");
        assert_eq!(fast(Provider::Chatgpt, &openai[..1]), "");
        assert_eq!(
            fast(Provider::ClaudeCode, &["opus", "sonnet", "haiku"]),
            "sonnet"
        );
        // “gemini” has “mini” in it.
        let gemini = ["gemini-pro", "gemini-flash-lite", "gemini-flash"];
        assert_eq!(fast(Provider::Gemini, &gemini), "gemini-flash");
        assert_eq!(fast(Provider::Local, &["phi-mini"]), "");
    }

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
    async fn who_had_ready_replies_starts_with_the_mail_that_comes_now() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::Db::open(dir.path()).unwrap();
        crate::demo::seed(&db).await.unwrap();
        db.setting_set_raw(AiConfig::KEY, r#"{"provider":"codex","readyReplies":true}"#)
            .await
            .unwrap();
        let ai = AiState::default();
        for _ in 0..2 {
            ai.adopt_older_switch(&db).await.unwrap();
        }
        let config = AiConfig::load(&db).await.unwrap();
        assert!(config.prepares());
        assert!(crate::db::now_ms() - config.prepare_since < 60_000);
        let queued = db.read(|c| {
            Ok(c.query_row("SELECT count(*) FROM prepared", [], |r| r.get::<_, i64>(0))?)
        });
        assert_eq!(
            queued.await.unwrap(),
            0,
            "unread mail is only read on a new yes"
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
