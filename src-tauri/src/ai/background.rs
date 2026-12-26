//! What everything that asks a model by itself has in common: an allowance for
//! the day, a pause after a failure, and a loop that can be woken and stopped.
//! There are two of these: `prepared` and `sorting`.

use super::{INTERRUPTED, UNUSABLE};
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use chrono::TimeZone;
use futures::future::BoxFuture;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

/// How long new mail waits for more, so that a burst is one request.
const SETTLE: Duration = Duration::from_secs(20);
/// How often to look without being told to: after a pause, or when mail came
/// in some other way.
const LOOK: Duration = Duration::from_secs(60);
const LONGEST_PAUSE_MS: i64 = 3_600_000;

/// One conversation as it was when it was looked up.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    pub account_id: String,
    pub thread_id: String,
    /// The message it is about.
    pub message_id: String,
    /// The user dealt with everything before that message.
    pub settled: bool,
}

/// A request that brought nothing.
pub struct Failed {
    pub error: SiftError,
    /// There was an answer, but not one Sift can read.
    pub answered: bool,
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

/// Tells a loop what happened elsewhere.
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

    /// Do one step after another, for as long as the app runs. `event` tells
    /// the interface that a count or a pause changed.
    pub(crate) async fn run<'a>(
        &self,
        app: &AppHandle,
        event: &str,
        step: impl Fn() -> BoxFuture<'a, Result<Step, SiftError>>,
    ) {
        // Also at the start: mail may have come while Sift was closed.
        self.mail_arrived();
        loop {
            tokio::select! {
                _ = self.now.notified() => {}
                _ = async {
                    self.mail.notified().await;
                    tokio::time::sleep(SETTLE).await;
                } => {}
                _ = tokio::time::sleep(LOOK) => {}
            }
            loop {
                let step = tokio::select! {
                    step = step() => step,
                    _ = self.stop.notified() => Ok(Step::Idle),
                };
                let more = match step {
                    Ok(Step::Prepared { changed, more }) => {
                        show(app, &changed);
                        let _ = app.emit(event, ());
                        more
                    }
                    Ok(Step::Failed) => {
                        let _ = app.emit(event, ());
                        false
                    }
                    Ok(Step::Idle) => false,
                    Err(e) => {
                        log::warn!("asking the AI by itself: {e}");
                        false
                    }
                };
                if !more {
                    break;
                }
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
}

/// Why nothing is asked at the moment.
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

/// How many messages may be sent in a day, and whether to wait after a
/// failure. Each user of it has settings of its own for that.
pub struct Allowance {
    /// The setting with today's count.
    pub count: &'static str,
    /// The setting with the pause.
    pub pause: &'static str,
}

impl Allowance {
    pub async fn today(&self, db: &Db) -> Result<Today, SiftError> {
        let stored = db.setting_get_raw(self.count).await.map_err(db_error)?;
        let paused = self.pause(db).await?.filter(|p| p.until > now_ms());
        Ok(Today {
            used: used_today(stored.as_deref()),
            paused: paused.map(|p| p.message),
        })
    }

    /// Take `want` from what is left of today. Says how many it may be.
    pub async fn take(&self, db: &Db, limit: u32, want: usize) -> Result<usize, SiftError> {
        let used = self.count(db, move |used| {
            used + (want as u32).min(limit.saturating_sub(used))
        });
        let (before, after) = used.await?;
        Ok((after - before) as usize)
    }

    /// Return what never reached the AI.
    pub async fn give_back(&self, db: &Db, failed: &Failed, n: usize) -> Result<(), SiftError> {
        let code = failed.error.code();
        if !failed.answered && !matches!(code.as_str(), UNUSABLE | INTERRUPTED) {
            self.count(db, move |used| used.saturating_sub(n as u32))
                .await?;
        }
        Ok(())
    }

    /// Change today's count in one step: two requests must not count from the
    /// same number.
    async fn count(
        &self,
        db: &Db,
        change: impl FnOnce(u32) -> u32 + Send + 'static,
    ) -> Result<(u32, u32), SiftError> {
        let key = self.count;
        db.write(move |c| {
            let stored: Option<String> = c
                .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
                    r.get(0)
                })
                .optional()?;
            let before = used_today(stored.as_deref());
            let after = change(before);
            c.execute(
                "INSERT OR REPLACE INTO settings (key,value) VALUES (?,?)",
                params![key, format!("{} {after}", date())],
            )?;
            Ok((before, after))
        })
        .await
        .map_err(db_error)
    }

    async fn pause(&self, db: &Db) -> Result<Option<Pause>, SiftError> {
        let stored = db.setting_get_raw(self.pause).await.map_err(db_error)?;
        Ok(stored.and_then(|json| serde_json::from_str(&json).ok()))
    }

    async fn set_pause(&self, db: &Db, pause: Option<Pause>) -> Result<(), SiftError> {
        let json = serde_json::to_string(&pause).unwrap_or_default();
        db.setting_set_raw(self.pause, &json)
            .await
            .map_err(db_error)
    }

    /// Forget what went wrong, so the next look tries again.
    pub async fn resume(&self, db: &Db) -> Result<(), SiftError> {
        self.set_pause(db, None).await
    }

    /// How many failures there were in a row, or `None` during a pause.
    pub async fn failures(&self, db: &Db) -> Result<Option<u32>, SiftError> {
        let paused = self.pause(db).await?;
        if paused.as_ref().is_some_and(|p| p.until > now_ms()) {
            return Ok(None);
        }
        Ok(Some(paused.map_or(0, |p| p.failures)))
    }

    /// Wait after a request with `n` messages failed: longer each time, at most
    /// an hour. Says whether the mail in it may be the reason. When the plan,
    /// the key or the connection is what's wrong, all of it waits until that is
    /// put right.
    pub async fn failed(
        &self,
        db: &Db,
        failed: &Failed,
        n: usize,
        failures: u32,
    ) -> Result<bool, SiftError> {
        let code = failed.error.code();
        self.give_back(db, failed, n).await?;
        let mut message = failed.error.to_string();
        let until = if code == "ai_plan_limit" {
            message.push_str(" It goes on tomorrow.");
            tomorrow()
        } else {
            now_ms() + (60_000 << failures.min(6)).min(LONGEST_PAUSE_MS)
        };
        let pause = Pause {
            message,
            until,
            failures: failures + 1,
        };
        self.set_pause(db, Some(pause)).await?;
        Ok(failed.answered || code == UNUSABLE)
    }
}

/// After a failure fewer at a time: one message a model can't handle must not
/// hold up the others for ever.
pub fn batch_size(most: usize, failures: u32) -> usize {
    (most >> failures.min(4)).max(1)
}

fn date() -> String {
    chrono::Local::now().date_naive().to_string()
}

fn used_today(stored: Option<&str>) -> u32 {
    stored
        .and_then(|s| s.strip_prefix(&date())?.trim().parse().ok())
        .unwrap_or(0)
}

fn tomorrow() -> i64 {
    let next = chrono::Local::now().date_naive() + chrono::Days::new(1);
    next.and_hms_opt(0, 0, 0)
        .and_then(|t| chrono::Local.from_local_datetime(&t).earliest())
        .map_or(now_ms() + 24 * LONGEST_PAUSE_MS, |t| t.timestamp_millis())
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}
