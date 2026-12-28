//! What the user said they would do: “I'll send you the list by Friday” is
//! forgotten as soon as it is sent, and nobody but them can know.
//!
//! Like `follow_ups` it asks a model by itself, about the user's own newest
//! message in a conversation, so the same holds: off until they say yes, within
//! the same daily limit, never for an account they excluded. When they write
//! there again it is looked at again, so what was done goes by itself.

mod store;

pub(crate) use store::mark_done;
pub use store::{forget, open, Open};

use crate::ai::background::{batch_size, Allowance, Step};
use crate::ai::config::AiConfig;
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks;
use crate::app_state::AppState;
use crate::db::Db;
use crate::errors::SiftError;
use tauri::{AppHandle, Manager};

const BATCH: usize = 8;
const ALLOWANCE: Allowance = Allowance {
    count: crate::prepared::COUNT,
    pause: "ai_promises_pause",
};
/// The same as for the rest of “For you”.
const CHANGED: &str = "prepared:changed";

/// What was found in one message: nothing, or what and until when.
#[derive(Debug, Clone, PartialEq)]
pub struct Promise {
    pub text: String,
    /// `YYYY-MM-DD`
    pub due: Option<String>,
}

pub async fn resume(db: &Db) -> Result<(), SiftError> {
    ALLOWANCE.resume(db).await
}

pub async fn step(state: &AppState, session: &Session) -> Result<Step, SiftError> {
    let db = &state.db;
    let config = AiConfig::load(db).await?;
    if !config.keeps_promises() {
        return Ok(Step::Idle);
    }
    let Some(failures) = ALLOWANCE.failures(db).await? else {
        return Ok(Step::Idle);
    };
    let accounts = config.allowed(db).await?;
    let size = batch_size(BATCH, failures);
    let mut sent = store::next(db, &accounts, size + 1).await?;
    let more = sent.len() > size;
    sent.truncate(size);
    if sent.is_empty() {
        return Ok(Step::Idle);
    }
    let granted = ALLOWANCE.take(db, config.prepare_limit, sent.len()).await?;
    sent.truncate(granted);
    if sent.is_empty() {
        return Ok(Step::Idle);
    }
    match tasks::promises(state, &config, session, &sent).await {
        Ok(found) => {
            if failures > 0 {
                resume(db).await?;
            }
            let changed = store::keep(db, sent, found).await?;
            Ok(Step::Prepared { changed, more })
        }
        Err(failed) => {
            log::warn!("looking for promises failed: {}", failed.error.code());
            let to_blame = ALLOWANCE.failed(db, &failed, sent.len(), failures).await?;
            if size == 1 && to_blame {
                store::give_up(db, sent).await?;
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
    state.promises.run(&app, CHANGED, next).await;
}
