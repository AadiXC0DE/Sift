//! The prepared inbox: new mail from people gets one line that says what is
//! new, and replies where one is wanted, before the user looks.
//!
//! This is the one place where Sift asks a model by itself. It is off until
//! the user turns it on, stops at the daily limit they set, never touches an
//! account they excluded, and only ever stores text: it sends, labels and
//! archives nothing.

mod store;

pub(crate) use store::{count_waiting, ROW_COLUMNS};
pub use store::{forget, forget_queue, mark_done, of_thread, waiting};

use crate::ai::config::AiConfig;
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks::{self, ReplyIdea};
use crate::ai::{mail, INTERRUPTED, UNUSABLE};
use crate::app_state::AppState;
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use chrono::TimeZone;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use store::db_error;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

/// How many are looked at for each one that is prepared: the text of some
/// can't be fetched at the moment, and those must not stand in the way.
const CANDIDATES: usize = 3;
/// Conversations in one request.
const BATCH: usize = 10;
/// Unread conversations prepared when it is turned on.
const AT_FIRST: usize = 25;
/// How long new mail waits for more, so that a burst is one request.
const SETTLE: Duration = Duration::from_secs(20);
/// How often to look without being told to: after a pause, or when mail came
/// in some other way.
const LOOK: Duration = Duration::from_secs(60);
const LONGEST_PAUSE_MS: i64 = 3_600_000;

const COUNT: &str = "ai_ready_count";
const PAUSE: &str = "ai_prepare_pause";
/// Sent to the interface when the count or a pause changed.
const CHANGED: &str = "prepared:changed";

/// One conversation as it was when it was looked up.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    pub account_id: String,
    pub thread_id: String,
    /// Its newest message.
    pub message_id: String,
    /// The user dealt with everything before that message.
    pub settled: bool,
}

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

/// Tells the loop what happened elsewhere.
#[derive(Default)]
pub struct Control {
    mail: Notify,
    now: Notify,
    stop: Notify,
}

impl Control {
    /// A sync brought something.
    pub fn mail_arrived(&self) {
        self.mail.notify_one();
    }

    /// The user turned it on, or wants another try.
    pub fn start_now(&self) {
        self.now.notify_one();
    }

    /// End the request that is running, if there is one: what it reads may no
    /// longer be sent.
    pub fn stop_request(&self) {
        self.stop.notify_waiters();
    }
}

/// Why nothing is prepared at the moment.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pause {
    message: String,
    until: i64,
    /// Failures in a row.
    failures: u32,
}

/// For Settings: how much of today's share is used, and what is wrong.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Today {
    pub used: u32,
    pub paused: Option<String>,
}

pub async fn today(db: &Db) -> Result<Today, SiftError> {
    let stored = db.setting_get_raw(COUNT).await.map_err(db_error)?;
    let paused = pause(db).await?.filter(|p| p.until > now_ms());
    Ok(Today {
        used: used_today(stored.as_deref()),
        paused: paused.map(|p| p.message),
    })
}

fn date() -> String {
    chrono::Local::now().date_naive().to_string()
}

fn used_today(stored: Option<&str>) -> u32 {
    stored
        .and_then(|s| s.strip_prefix(&date())?.trim().parse().ok())
        .unwrap_or(0)
}

/// Take `want` from what is left of today. Says how many it may be.
pub async fn take(db: &Db, limit: u32, want: usize) -> Result<usize, SiftError> {
    let used = count(db, move |used| {
        used + (want as u32).min(limit.saturating_sub(used))
    });
    let (before, after) = used.await?;
    Ok((after - before) as usize)
}

/// Return what never reached the AI.
async fn give_back(db: &Db, n: usize) -> Result<(), SiftError> {
    count(db, move |used| used.saturating_sub(n as u32)).await?;
    Ok(())
}

/// Change today's count in one step: two requests must not count from the
/// same number.
async fn count(
    db: &Db,
    change: impl FnOnce(u32) -> u32 + Send + 'static,
) -> Result<(u32, u32), SiftError> {
    db.write(move |c| {
        let stored: Option<String> = c
            .query_row("SELECT value FROM settings WHERE key=?", [COUNT], |r| {
                r.get(0)
            })
            .optional()?;
        let before = used_today(stored.as_deref());
        let after = change(before);
        c.execute(
            "INSERT OR REPLACE INTO settings (key,value) VALUES (?,?)",
            params![COUNT, format!("{} {after}", date())],
        )?;
        Ok((before, after))
    })
    .await
    .map_err(db_error)
}

async fn pause(db: &Db) -> Result<Option<Pause>, SiftError> {
    let stored = db.setting_get_raw(PAUSE).await.map_err(db_error)?;
    Ok(stored.and_then(|json| serde_json::from_str(&json).ok()))
}

async fn set_pause(db: &Db, pause: Option<Pause>) -> Result<(), SiftError> {
    let json = serde_json::to_string(&pause).unwrap_or_default();
    db.setting_set_raw(PAUSE, &json).await.map_err(db_error)
}

/// Forget what went wrong, so the next look tries again.
pub async fn resume(db: &Db) -> Result<(), SiftError> {
    set_pause(db, None).await
}

/// Set it up for a user who has just turned it on. `unread`: also prepare what
/// is waiting unread, once.
pub async fn begin(db: &Db, config: &mut AiConfig, unread: bool) -> Result<(), SiftError> {
    config.prepare_since = now_ms();
    config.prepare_with = config.provider;
    config.prepare_at = config.base_url.clone();
    config.prepare_since_for.clear();
    resume(db).await?;
    if unread {
        let accounts = allowed(db, config).await?;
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

async fn allowed(db: &Db, config: &AiConfig) -> Result<Vec<String>, SiftError> {
    let all = db.accounts_list().await.map_err(db_error)?;
    let ids = all.into_iter().map(|a| a.id);
    Ok(ids.filter(|id| config.check_account(id).is_ok()).collect())
}

fn tomorrow() -> i64 {
    let next = chrono::Local::now().date_naive() + chrono::Days::new(1);
    next.and_hms_opt(0, 0, 0)
        .and_then(|t| chrono::Local.from_local_datetime(&t).earliest())
        .map_or(now_ms() + 24 * LONGEST_PAUSE_MS, |t| t.timestamp_millis())
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// Off, paused, over the limit, or nothing new.
    Idle,
    Failed,
    Prepared {
        changed: Vec<Conversation>,
        /// There is probably another batch.
        more: bool,
    },
}

/// Prepare one batch, if there is something to prepare and nothing forbids it.
pub async fn step(state: &AppState, session: &Session) -> Result<Step, SiftError> {
    let db = &state.db;
    let config = AiConfig::load(db).await?;
    if !config.prepares() {
        return Ok(Step::Idle);
    }
    let paused = pause(db).await?;
    if paused.as_ref().is_some_and(|p| p.until > now_ms()) {
        return Ok(Step::Idle);
    }
    let failures = paused.map_or(0, |p| p.failures);
    // After a failure fewer at a time: one message a model can't handle must
    // not hold up the others for ever.
    let size = (BATCH >> failures.min(4)).max(1);
    if today(db).await?.used >= config.prepare_limit {
        return Ok(Step::Idle);
    }
    let accounts = allowed(db, &config).await?;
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
            let code = failed.error.code();
            log::warn!("preparing the inbox failed: {code}");
            let reached = failed.answered || matches!(code.as_str(), UNUSABLE | INTERRUPTED);
            if !reached {
                give_back(db, batch.len()).await?;
            }
            let mut message = failed.error.to_string();
            let until = if code == "ai_plan_limit" {
                message.push_str(" It goes on tomorrow.");
                tomorrow()
            } else {
                now_ms() + (60_000 << failures.min(6)).min(LONGEST_PAUSE_MS)
            };
            // Not when the plan, the key or the connection is what's wrong: then
            // all of it waits until that is put right.
            if size == 1 && (failed.answered || code == UNUSABLE) {
                store::give_up(db, batch.remove(0)).await?;
            }
            let pause = Pause {
                message,
                until,
                failures: failures + 1,
            };
            set_pause(db, Some(pause)).await?;
            Ok(Step::Failed)
        }
    }
}

/// Runs as long as the app does.
pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let ai = app.state::<crate::commands::ai::AiState>();
    let control = &state.prepared;
    if let Err(e) = ai.adopt_older_switch(&state.db).await {
        log::warn!("preparing the inbox: {e}");
    }
    // Also at the start: mail may have come while Sift was closed.
    control.mail_arrived();
    loop {
        tokio::select! {
            _ = control.now.notified() => {}
            _ = async {
                control.mail.notified().await;
                tokio::time::sleep(SETTLE).await;
            } => {}
            _ = tokio::time::sleep(LOOK) => {}
        }
        loop {
            let step = tokio::select! {
                step = step(&state, ai.session()) => step,
                _ = control.stop.notified() => Ok(Step::Idle),
            };
            let more = match step {
                Ok(Step::Prepared { changed, more }) => {
                    show(&app, &changed);
                    more
                }
                Ok(Step::Failed) => {
                    let _ = app.emit(CHANGED, ());
                    false
                }
                Ok(Step::Idle) => false,
                Err(e) => {
                    log::warn!("preparing the inbox: {e}");
                    false
                }
            };
            if !more {
                break;
            }
        }
    }
}

/// Tell the lists on screen.
fn show(app: &AppHandle, changed: &[Conversation]) {
    let mut accounts: Vec<&str> = changed.iter().map(|c| c.account_id.as_str()).collect();
    accounts.sort_unstable();
    accounts.dedup();
    for account in accounts {
        let of_account = changed.iter().filter(|c| c.account_id == account);
        let threads: Vec<&str> = of_account.map(|c| c.thread_id.as_str()).collect();
        let _ = app.emit(
            "store:threads",
            serde_json::json!({ "account_id": account, "thread_ids": threads }),
        );
    }
    let _ = app.emit(CHANGED, ());
}
