//! Rule commands (P8.3).
//!
//! Every command here is explicit about what it does before it does it:
//! `rules_preview` counts and samples without changing anything, and
//! `rules_apply_existing` requires the user to have seen that count. A rule
//! that was never enabled evaluates nothing, and enabling one never silently
//! rewrites the mailbox.

use crate::app_state::AppState;
use crate::commands::ai::AiState;
use crate::dto::{MailRule, RulePreview};
use crate::errors::SiftError;
use crate::rules::log::{Entry, Undone};
use crate::rules::trial::{Trial, Tried};
use crate::rules::words::Status;
use crate::rules::{log, trial, words};
use std::collections::HashMap;
use tauri::{AppHandle, Emitter, State};

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

#[tauri::command]
pub async fn rules_list(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Vec<MailRule>, SiftError> {
    state.db.rules_list(&account_id).await.map_err(db_error)
}

/// Create or edit one rule.
///
/// The whole rule is validated against the closed vocabulary before anything is
/// stored, so a rule that cannot be evaluated can never exist — a stored rule
/// that silently never matches would be worse than a refusal.
///
/// `agree` is for the form, which says what the AI would get. `tried` is what
/// the user said there about single messages.
#[tauri::command]
pub async fn rules_upsert(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    rule: MailRule,
    expected_revision: Option<i64>,
    tried: Option<Vec<Tried>>,
    agree: Option<bool>,
) -> Result<MailRule, SiftError> {
    let _one_at_a_time = ai.settings.lock().await;
    let (tried, agree) = (tried.unwrap_or_default(), agree.unwrap_or(false));
    let saved = crate::rules::save(&state.db, rule, expected_revision, tried, agree).await?;
    state.rules.start_now();
    Ok(saved)
}

/// Delete a rule. Its application records go with it: the rule no longer
/// exists, so "already applied by revision 3 of a rule that is gone" has no
/// meaning.
#[tauri::command]
pub async fn rules_delete(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    account_id: String,
    rule_id: String,
) -> Result<(), SiftError> {
    let _one_at_a_time = ai.settings.lock().await;
    crate::rules::delete(&state.db, &account_id, &rule_id).await
}

/// Which rule comes first.
#[tauri::command]
pub async fn rules_order(
    state: State<'_, AppState>,
    account_id: String,
    rule_ids: Vec<String>,
) -> Result<Vec<MailRule>, SiftError> {
    let db = &state.db;
    let ordered = db.rules_order(&account_id, rule_ids).await;
    ordered.map_err(db_error)?;
    db.rules_list(&account_id).await.map_err(db_error)
}

/// Try a rule on recent mail. Nothing changes. `id` is for `ai_cancel`.
#[tauri::command]
pub async fn rules_try(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
    id: String,
    rule: MailRule,
    said: Vec<Tried>,
) -> Result<Trial, SiftError> {
    ai.cancellable(&id, trial::run(&state, ai.session(), rule, said))
        .await
}

/// How many things each rule of an account did this week.
#[tauri::command]
pub async fn rules_did(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<HashMap<String, i64>, SiftError> {
    log::this_week(&state.db, &account_id).await
}

/// What one rule did, the newest first.
#[tauri::command]
pub async fn rules_log(
    state: State<'_, AppState>,
    account_id: String,
    rule_id: String,
) -> Result<Vec<Entry>, SiftError> {
    log::of_rule(&state.db, &account_id, &rule_id).await
}

/// Take back what rules did, by the numbers in their log.
#[tauri::command]
pub async fn rules_undo(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<i64>,
) -> Result<Undone, SiftError> {
    let undone = log::undo(&state.db, ids).await?;
    let mut by_account: HashMap<&String, Vec<&String>> = HashMap::new();
    for (account_id, thread_id) in &undone.changed {
        by_account.entry(account_id).or_default().push(thread_id);
    }
    for (account_id, thread_ids) in by_account {
        let _ = app.emit(
            "store:threads",
            serde_json::json!({ "account_id": account_id, "thread_ids": thread_ids }),
        );
        let _ = app.emit(
            "store:labels",
            serde_json::json!({ "account_id": account_id }),
        );
        state.kick_outbox(account_id).await;
    }
    let _ = app.emit(crate::rules::CHANGED, ());
    Ok(undone)
}

/// Whether the rules that need an AI can go on.
#[tauri::command]
pub async fn rules_status(state: State<'_, AppState>) -> Result<Status, SiftError> {
    words::status(&state.db).await
}

/// Let the AI that is connected now decide for them.
#[tauri::command]
pub async fn rules_agree(
    state: State<'_, AppState>,
    ai: State<'_, AiState>,
) -> Result<Status, SiftError> {
    let _one_at_a_time = ai.settings.lock().await;
    words::agree(&state.db).await?;
    state.rules.start_now();
    words::status(&state.db).await
}

/// Try again now instead of when the pause is over.
#[tauri::command]
pub async fn rules_retry(state: State<'_, AppState>) -> Result<Status, SiftError> {
    words::resume(&state.db).await?;
    state.rules.start_now();
    words::status(&state.db).await
}

/// Count what a rule would do, and show a few examples. Nothing changes.
#[tauri::command]
pub async fn rules_preview(
    state: State<'_, AppState>,
    account_id: String,
    rule: MailRule,
    limit: Option<i64>,
) -> Result<RulePreview, SiftError> {
    crate::db::rules::validate(&rule).map_err(|m| SiftError::app("rule_invalid", m, false))?;
    crate::rules::preview(&state.db, &account_id, &rule, limit.unwrap_or(20)).await
}

/// Apply a saved rule to mail the user already has.
///
/// The revision is required so the run is bound to the rule the preview
/// described: if the rule was edited in between, the run refuses rather than
/// applying something the user never saw.
#[tauri::command]
pub async fn rules_apply_existing(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    rule_id: String,
    revision: i64,
) -> Result<crate::rules::ApplyReport, SiftError> {
    let rule = state
        .db
        .rule_get(&account_id, &rule_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| SiftError::NotFound("rule".into()))?;
    if rule.revision != revision {
        return Err(SiftError::app(
            "rule_conflict",
            "This rule changed since the preview. Preview it again before applying.",
            false,
        ));
    }
    let report = crate::rules::apply_existing(&state.db, &account_id, &rule).await?;
    if report.applied > 0 {
        let _ = app.emit(
            "store:threads",
            serde_json::json!({ "account_id": account_id, "thread_ids": [] }),
        );
        state.kick_outbox(&account_id).await;
    }
    Ok(report)
}

/// "Block sender in Sift" (P8.3).
///
/// This is a rule, not Gmail's account-wide block: it moves future *downloaded*
/// mail from that address to Junk when Sift syncs. The UI copy says so, because
/// a user who also uses Gmail's own block button would otherwise assume the
/// block travels with their account.
#[tauri::command]
pub async fn rule_block_sender(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    email: String,
    name: Option<String>,
) -> Result<MailRule, SiftError> {
    let rule = crate::rules::block_sender(&state.db, &account_id, &email, name.as_deref()).await?;
    let _ = app.emit(
        "rules:state",
        serde_json::json!({ "account_id": account_id }),
    );
    Ok(rule)
}

/// Why a rule disabled itself, for the settings surface.
#[tauri::command]
pub async fn rules_diagnostics(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Vec<MailRule>, SiftError> {
    let rules = state.db.rules_list(&account_id).await.map_err(db_error)?;
    Ok(rules
        .into_iter()
        .filter(|r| r.last_error.is_some())
        .collect())
}
