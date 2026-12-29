//! Logos of the organizations that write to the user, for lists that can be
//! read at a glance.
//!
//! Each comes from the organization's own site, once, and is kept here. No
//! service for avatars is asked: it would learn who writes to the user.
//!
//! What keeps a logo from making a fake look real:
//!
//! * Gmail has to have confirmed that a message is from the domain it names
//!   (`trust`). One that failed, or that nobody checked, shows initials.
//! * Somebody who writes for the first time shows initials. A logo needs two
//!   confirmed messages and a day in between.
//! * A site that sends visitors on to somebody else gets nothing.
//! * The same picture at two organizations goes to the one that has written for
//!   longer. “paypa1.com” with PayPal's icon stays “P”, if PayPal writes too.
//! * A copied picture from a stranger with a name of their own, to somebody who
//!   has no mail from the original, does get through after a day. So the address
//!   stays in sight in every open message, as it was before.
//!
//! People keep their initials, also at a company with a logo.

pub mod demo;
mod domain;
mod fetch;
mod picture;
mod store;
mod trust;

pub(crate) use domain::of_address;
pub use store::{Change, Face};
pub(crate) use trust::confirmed;

use crate::app_state::AppState;
use crate::db::{now_ms, Db};
use crate::dto::{MessageMeta, ThreadRow};
use fetch::{Internet, Outcome, Web};
use futures::StreamExt;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

const CHANGED: &str = "faces:changed";
/// The start belongs to the mail.
const AFTER_START: Duration = Duration::from_secs(60);
const BETWEEN_ROUNDS: Duration = Duration::from_secs(10 * 60);
const WHILE_BUSY: Duration = Duration::from_secs(30);
const AT_A_TIME: usize = 2;
const ONE_ROUND: usize = 12;
/// So many sites in a row without any answer: it is the user's connection, and
/// the others wait for the next round.
const OFFLINE: usize = 4;

/// Set when logos or images were just switched on.
static WAKE: Notify = Notify::const_new();

pub async fn run(app: AppHandle) {
    // Nobody in the demo mailbox has a site.
    if crate::demo::is_demo() {
        return;
    }
    tokio::time::sleep(AFTER_START).await;
    loop {
        let state = app.state::<AppState>();
        let tell = |change: &Change| {
            let _ = app.emit(CHANGED, change);
        };
        let wait = if is_busy(&state).await {
            WHILE_BUSY
        } else {
            match round(&state.db, &Internet, &tell).await {
                Ok(true) => Duration::from_secs(1),
                Ok(false) => BETWEEN_ROUNDS,
                Err(e) => {
                    log::warn!("looking for logos failed: {e}");
                    BETWEEN_ROUNDS
                }
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = WAKE.notified() => {}
        }
    }
}

/// The first download of a mailbox, and whatever the user waits for, come
/// first.
async fn is_busy(state: &AppState) -> bool {
    let accounts = state.db.accounts_list().await.unwrap_or_default();
    !state.is_online()
        || state.gate.foreground.load(Ordering::SeqCst) > 0
        || accounts.iter().any(|a| a.sync_state == "new")
}

/// Ask some sites. `true` when there are more.
async fn round(db: &Db, web: &dyn Web, tell: &(dyn Fn(&Change) + Sync)) -> anyhow::Result<bool> {
    // A site is only asked by somebody who lets mail load its pictures too.
    let settings = db.settings_get().await?;
    let allowed =
        settings.remote_content_mode == "allow" && !settings.remote_content_choice_pending;
    if !settings.show_logos {
        // Also when a setup from a file switched them off.
        db.write(store::forget_all).await?;
    }
    if !settings.show_logos || !allowed {
        return Ok(false);
    }
    let unused = db.read(store::unused).await?;
    if !unused.is_empty() {
        db.write(move |c| store::forget(c, &unused)).await?;
    }
    let due = db.read(|c| store::due(c, now_ms(), ONE_ROUND)).await?;
    let more = due.len() == ONE_ROUND;
    let mut answers = futures::stream::iter(due)
        .map(|sender| async move {
            let outcome = fetch::logo(web, &sender.domain).await;
            (sender, outcome)
        })
        .buffer_unordered(AT_A_TIME);
    let mut silent = 0;
    while let Some((sender, outcome)) = answers.next().await {
        silent = match outcome {
            Outcome::Unreachable => silent + 1,
            _ => 0,
        };
        let change = db
            .write(move |c| store::keep(c, &sender, &outcome, now_ms()))
            .await?;
        if change != Change::default() {
            tell(&change);
        }
        if silent == OFFLINE {
            return Ok(false);
        }
    }
    Ok(more)
}

/// Everything that can be shown, for the interface to keep.
pub async fn known(db: &Db) -> anyhow::Result<Vec<Face>> {
    db.read(store::known).await
}

/// Say on rows whose logo they may carry. A list without logos is better than
/// none, so a failure only leaves them out.
pub async fn mark<'a>(db: &Db, rows: impl IntoIterator<Item = &'a mut ThreadRow>) {
    let mut rows: Vec<&mut ThreadRow> = rows.into_iter().collect();
    if rows.is_empty() {
        return;
    }
    let mut copies: Vec<ThreadRow> = rows.iter().map(|r| (**r).clone()).collect();
    let marked = db
        .read(move |c| {
            store::mark_rows(c, &mut copies.iter_mut().collect::<Vec<_>>())?;
            Ok(copies.into_iter().map(|r| r.face).collect::<Vec<_>>())
        })
        .await;
    match marked {
        Ok(faces) => {
            for (row, face) in rows.iter_mut().zip(faces) {
                row.face = face;
            }
        }
        Err(e) => log::warn!("marking senders failed: {e}"),
    }
}

/// The same for the messages of a conversation.
pub async fn mark_messages(db: &Db, account: &str, messages: Vec<MessageMeta>) -> Vec<MessageMeta> {
    let account = account.to_string();
    let mut marked = messages.clone();
    db.read(move |c| {
        store::mark_messages(c, &account, &mut marked)?;
        Ok(marked)
    })
    .await
    .unwrap_or_else(|e| {
        log::warn!("marking senders failed: {e}");
        messages
    })
}

/// After a change of the settings: switched off, everything goes at once.
pub async fn settings_changed(db: &Db, patch: &serde_json::Value) -> anyhow::Result<()> {
    if patch.get("showLogos") == Some(&false.into()) {
        db.write(store::forget_all).await?;
    } else if patch.get("showLogos").is_some() || patch.get("remoteContentMode").is_some() {
        WAKE.notify_one();
    }
    Ok(())
}

/// When an account is removed: nothing may say who wrote to it.
pub(crate) fn forget_unused(c: &rusqlite::Connection) -> anyhow::Result<()> {
    store::forget(c, &store::unused(c)?)
}

#[cfg(test)]
mod tests;
