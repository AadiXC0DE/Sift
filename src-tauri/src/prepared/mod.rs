//! The prepared inbox: new mail from people gets one line that says what is
//! new, and replies where one is wanted, before the user looks.
//!
//! This and `sorting` are the places where Sift asks a model by itself. It is
//! off until the user turns it on, stops at the daily limit they set, never
//! touches an account they excluded, and only ever stores text: it sends,
//! labels and archives nothing.

mod store;

pub(crate) use store::{count_waiting, ROW_COLUMNS};
pub use store::{forget, forget_queue, mark_done, of_thread, queued, replies, waiting};

pub use crate::ai::background::{Control, Conversation, Step, Today};

use crate::ai::background::{batch_size, Allowance};
use crate::ai::config::AiConfig;
use crate::ai::mail;
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks::{self, ReplyIdea};
use crate::app_state::AppState;
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use serde::Deserialize;
use tauri::{AppHandle, Manager};

/// How many are looked at for each one that is prepared: the text of some
/// can't be fetched at the moment, and those must not stand in the way.
const CANDIDATES: usize = 3;
/// Conversations in one request.
const BATCH: usize = 10;
/// Unread conversations prepared when it is turned on.
const AT_FIRST: usize = 25;

/// Follow-ups are counted together with these.
pub(crate) const COUNT: &str = "ai_ready_count";
const ALLOWANCE: Allowance = Allowance {
    count: COUNT,
    pause: "ai_prepare_pause",
};
/// Sent to the interface when the count or a pause changed.
const CHANGED: &str = "prepared:changed";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Needs {
    Reply,
    Action,
    Nothing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    pub about: Conversation,
    pub line: String,
    pub needs: Needs,
    pub replies: Vec<ReplyIdea>,
}

pub async fn today(db: &Db) -> Result<Today, SiftError> {
    ALLOWANCE.today(db).await
}

/// Take `want` from what is left of today. Says how many it may be.
pub async fn take(db: &Db, limit: u32, want: usize) -> Result<usize, SiftError> {
    ALLOWANCE.take(db, limit, want).await
}

/// Forget what went wrong, so the next look tries again.
pub async fn resume(db: &Db) -> Result<(), SiftError> {
    ALLOWANCE.resume(db).await
}

/// Set it up for a user who has just turned it on. `unread`: also prepare what
/// is waiting unread, once.
pub async fn begin(db: &Db, config: &mut AiConfig, unread: bool) -> Result<(), SiftError> {
    config.prepare_since = now_ms();
    config.agree();
    resume(db).await?;
    if unread {
        let accounts = config.allowed(db).await?;
        store::queue_unread(db, &accounts, AT_FIRST).await?;
    }
    Ok(())
}

/// The user answers this conversation with the queued message `op`. Unless that
/// is taken back or fails, nobody waits for them here.
pub async fn answered(
    state: &AppState,
    account: &str,
    thread: &str,
    op: i64,
) -> Result<(), SiftError> {
    store::answered(&state.db, account, thread, op).await?;
    show_one(state, account, thread);
    Ok(())
}

pub async fn taken_back(state: &AppState, op: i64) -> Result<(), SiftError> {
    if let Some((account, thread)) = store::taken_back(&state.db, op).await? {
        show_one(state, &account, &thread);
    }
    Ok(())
}

fn show_one(state: &AppState, account: &str, thread: &str) {
    state.emit_event(
        "store:threads",
        serde_json::json!({ "account_id": account, "thread_ids": [thread] }),
    );
}

/// Prepare one batch, if there is something to prepare and nothing forbids it.
pub async fn step(state: &AppState, session: &Session) -> Result<Step, SiftError> {
    let db = &state.db;
    let config = AiConfig::load(db).await?;
    if !config.prepares() {
        return Ok(Step::Idle);
    }
    let Some(failures) = ALLOWANCE.failures(db).await? else {
        return Ok(Step::Idle);
    };
    let size = batch_size(BATCH, failures);
    if today(db).await?.used >= config.prepare_limit {
        return Ok(Step::Idle);
    }
    let accounts = config.allowed(db).await?;
    let since: Vec<_> = accounts
        .into_iter()
        .map(|id| (config.since(&id), id))
        .collect();
    let mut batch = Vec::new();
    for one in store::next(db, since, size * CANDIDATES).await? {
        if batch.len() == size {
            break;
        }
        // Without its text there is nothing to go by. It is tried again later.
        if mail::has_text(state, &one.account_id, &one.thread_id, &one.message_id).await? {
            batch.push(one);
        }
    }
    let more = batch.len() == size;
    if batch.is_empty() {
        return Ok(Step::Idle);
    }
    let granted = take(db, config.prepare_limit, batch.len()).await?;
    batch.truncate(granted);
    if batch.is_empty() {
        return Ok(Step::Idle);
    }
    match tasks::prepare_inbox(state, &config, session, &batch).await {
        Ok(ready) => {
            if failures > 0 {
                resume(db).await?;
            }
            let changed = store::keep(db, batch, ready).await?;
            Ok(Step::Prepared { changed, more })
        }
        Err(failed) => {
            log::warn!("preparing the inbox failed: {}", failed.error.code());
            let to_blame = ALLOWANCE.failed(db, &failed, batch.len(), failures).await?;
            if size == 1 && to_blame {
                store::give_up(db, batch.remove(0)).await?;
            }
            Ok(Step::Failed)
        }
    }
}

/// Runs as long as the app does.
pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let ai = app.state::<crate::commands::ai::AiState>();
    if let Err(e) = ai.adopt_older_switch(&state.db).await {
        log::warn!("preparing the inbox: {e}");
    }
    let next = || -> futures::future::BoxFuture<_> { Box::pin(step(&state, ai.session())) };
    state.prepared.run(&app, CHANGED, next).await;
}
