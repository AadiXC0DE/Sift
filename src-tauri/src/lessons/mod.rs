//! What the user changes in a text the AI wrote says more about how they write
//! than any description. Sift keeps a few such pairs on this computer, and when
//! the same kind of change shows up in more than one, it becomes a sentence the
//! user can read, change and delete: “No greeting to people on the team.”
//!
//! It only learns when the user said so, and the AI that wrote the text is the
//! one that sees what became of it.

mod store;

pub use store::{all, forget_accounts, forget_pairs, put, remove, seen, texts, Lesson};

use crate::ai::background::{Allowance, Step};
use crate::ai::config::AiConfig;
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks;
use crate::app_state::AppState;
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

/// Pairs it takes to see a habit, and how long two of them may wait for a third.
const ENOUGH: usize = 3;
const PATIENCE_MS: i64 = 3 * 86_400_000;
/// The newest pairs that are kept.
const KEPT: usize = 12;
/// Sentences in the list. A longer one is nothing anybody reads.
pub const MOST: usize = 15;
pub const MAX_CHARS: usize = 140;
const MAX_TEXT: usize = 2_000;
const ALLOWANCE: Allowance = Allowance {
    count: crate::prepared::COUNT,
    pause: "ai_lessons_pause",
};
const CHANGED: &str = "lessons:changed";

/// A text as the AI wrote it and as the user sent it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub id: i64,
    pub account_id: String,
    pub written: String,
    pub sent: String,
    pub at: i64,
}

/// The user sent a text that began as one from the AI.
pub async fn sent(db: &Db, account_id: &str, written: &str, sent: &str) -> Result<bool, SiftError> {
    let config = AiConfig::load(db).await?;
    if !config.learns() || config.check_account(account_id).is_err() || !is_edited(written, sent) {
        return Ok(false);
    }
    let clip = |text: &str| crate::ai::text::clip(text.trim(), MAX_TEXT);
    store::add_pair(db, account_id, clip(written), clip(sent)).await?;
    Ok(true)
}

/// Whether somebody changed how it is said. A typo is no habit, and a text that
/// was thrown away says nothing about this one.
fn is_edited(written: &str, sent: &str) -> bool {
    let count = |text: &str| {
        let mut words: HashMap<String, i64> = HashMap::new();
        let text = text.to_lowercase();
        for word in text.split(|c: char| !c.is_alphanumeric()) {
            if !word.is_empty() {
                *words.entry(word.to_string()).or_default() += 1;
            }
        }
        words
    };
    let (before, after) = (count(written), count(sent));
    let (first, last): (i64, i64) = (before.values().sum(), after.values().sum());
    let shared: i64 = before
        .iter()
        .map(|(w, n)| (*n).min(after.get(w).copied().unwrap_or(0)))
        .sum();
    first.max(last) - shared >= 2 && shared * 2 >= first.min(last)
}

pub async fn step(state: &AppState, session: &Session) -> Result<Step, SiftError> {
    let db = &state.db;
    let config = AiConfig::load(db).await?;
    if !config.learns() {
        return Ok(Step::Idle);
    }
    let Some(failures) = ALLOWANCE.failures(db).await? else {
        return Ok(Step::Idle);
    };
    let mut pairs = store::pairs(db, KEPT).await?;
    pairs.retain(|p| config.check_account(&p.account_id).is_ok());
    // Of one account at a time: what is learned goes when that one does.
    let of = |account: &str| pairs.iter().filter(|p| p.account_id == account).count();
    let most = pairs
        .iter()
        .map(|p| p.account_id.clone())
        .max_by_key(|a| of(a));
    if let Some(account) = most {
        pairs.retain(|p| p.account_id == account);
    }
    let waited = pairs.last().is_some_and(|p| p.at < now_ms() - PATIENCE_MS);
    if pairs.len() < if waited { ENOUGH - 1 } else { ENOUGH } {
        return Ok(Step::Idle);
    }
    if ALLOWANCE.take(db, config.prepare_limit, 1).await? == 0 {
        return Ok(Step::Idle);
    }
    let known = all(db).await?;
    match tasks::learn(state, &config, session, &pairs, &known).await {
        Ok(lessons) => {
            if failures > 0 {
                ALLOWANCE.resume(db).await?;
            }
            store::learned(db, &pairs, lessons).await?;
            Ok(Step::Prepared {
                changed: vec![],
                more: false,
            })
        }
        Err(failed) => {
            log::warn!("learning from changes failed: {}", failed.error.code());
            if ALLOWANCE.failed(db, &failed, 1, failures).await? && failures >= 2 {
                store::learned(db, &pairs, vec![]).await?;
            }
            Ok(Step::Failed)
        }
    }
}

/// Runs as long as the app does.
pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let ai = app.state::<crate::commands::ai::AiState>();
    let next = || -> futures::future::BoxFuture<_> { Box::pin(step(&state, ai.session())) };
    state.lessons.run(&app, CHANGED, next).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_style_counts_and_a_typo_or_another_text_does_not() {
        let written = "Hi Jonas,\n\nThank you so much for the update. Friday works well for me.\n\nBest regards,\nNora";
        assert!(is_edited(written, "Hi Jonas, Friday works. Nora"));
        assert!(is_edited(
            written,
            "Hi Jonas,\n\nThanks for the update. Friday works well for me.\n\nNora"
        ));
        assert!(!is_edited(written, written));
        assert!(!is_edited(
            written,
            &written.replace("so much", "very much")
        ));
        assert!(!is_edited(
            written,
            "No, we have to stop the project. I'll call you tomorrow about the rest of the money."
        ));
    }
}
