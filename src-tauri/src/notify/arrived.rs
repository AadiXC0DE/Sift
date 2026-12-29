//! New mail, and whether the tab it lands in announces it.
//!
//! The user can make an inbox tab quiet. For a tab that is a search the answer
//! is there with the mail. A tab in words gets its mail when the AI has
//! answered, some twenty seconds later, and a banner can't be taken back: so a
//! message that may still land in a quiet tab waits for that. It never waits
//! long, and when nobody decides, it is announced from where it is.

use super::{Delivery, Notice, Policy};
use crate::app_state::AppState;
use crate::db::{now_ms, Db};
use crate::dto::MessageRef;
use crate::errors::SiftError;
use crate::provider::NewMail;
use crate::runtime::RuntimeHost;
use crate::sorting;
use crate::tabs::{self, Tab};
use std::sync::Mutex;

/// How long a message waits for its tab. The AI starts twenty seconds after the
/// mail and usually needs less than that again.
const LONGEST_WAIT_MS: i64 = 120_000;

/// What waits for its tab, with the time it came. Only in memory: after a
/// restart the user is looking at the list anyway.
#[derive(Default)]
pub struct Waiting(Mutex<Vec<(Notice, i64)>>);

impl Waiting {
    fn add(&self, more: Vec<(Notice, i64)>) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(more);
    }

    fn take(&self) -> Vec<(Notice, i64)> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Announce mail a sync brought.
///
/// Rust raises the notification; the frontend only receives the state event, so
/// there is exactly one banner per message and no second sender to duplicate
/// it. Delivery is recorded durably before anything is shown, so a replayed
/// sync or a restart stays quiet.
pub async fn new_mail(state: &AppState, host: &RuntimeHost, items: &[NewMail]) {
    if items.is_empty() {
        return;
    }
    let policy = Policy::from_settings(&state.db.settings_get().await.unwrap_or_default());
    let mut notices = Vec::with_capacity(items.len());
    for item in items {
        notices.push(notice(&state.db, &policy, item).await);
    }
    let now = now_ms();
    let came = notices.into_iter().map(|n| (n, now)).collect();
    announce(state, host, &policy, came).await;
}

/// The AI put mail in its tabs, or can't at the moment: announce what waited
/// for that.
pub async fn sorted(state: &AppState, host: &RuntimeHost) {
    let waited = state.waiting.take();
    if waited.is_empty() {
        return;
    }
    // Read, archived or deleted by now: there is nothing left to tell.
    let mut still_new = Vec::new();
    for (mut notice, since) in waited {
        let message = MessageRef::new(notice.account_id.clone(), notice.message_id.clone());
        let unread = state.db.notify_unread(&message).await.unwrap_or(false);
        let context = state
            .db
            .notify_context(&notice.account_id, &notice.message_id);
        notice.in_inbox = context.await.is_ok_and(|(_, in_inbox)| in_inbox);
        if unread && notice.in_inbox {
            still_new.push((notice, since));
        }
    }
    let policy = Policy::from_settings(&state.db.settings_get().await.unwrap_or_default());
    announce(state, host, &policy, still_new).await;
}

/// The filter decides on the state Sift stored, not on the transport's summary:
/// the same Inbox membership and sender the list shows.
async fn notice(db: &Db, policy: &Policy, item: &NewMail) -> Notice {
    let (from_email, in_inbox) = db
        .notify_context(&item.account_id, &item.message_id)
        .await
        .unwrap_or_default();
    let is_vip = !policy.account_is_muted(&item.account_id)
        && db
            .vip_is_vip(&item.account_id, &from_email)
            .await
            .unwrap_or(false);
    let message = MessageRef::new(item.account_id.clone(), item.message_id.clone());
    Notice {
        account_id: item.account_id.clone(),
        thread_id: item.thread_id.clone(),
        message_id: item.message_id.clone(),
        from: item.from.clone(),
        subject: item.subject.clone(),
        in_inbox,
        is_vip,
        code: db.facts_code_of(&message).await.unwrap_or(None),
    }
}

/// Show what may be shown now and keep what has to wait.
async fn announce(state: &AppState, host: &RuntimeHost, policy: &Policy, came: Vec<(Notice, i64)>) {
    let (mut now, mut later) = (Vec::new(), Vec::new());
    for (notice, since) in came {
        // Somebody is waiting for a code, whatever tab it is in.
        if notice.code.is_some() || !policy.allows(&notice) {
            now.push(notice);
            continue;
        }
        let tab = Place::of(&state.db, &notice).await.unwrap_or_else(|e| {
            log::warn!("the tab of a new message is unknown: {e}");
            Place::default()
        });
        if tab.undecided && now_ms() - since < LONGEST_WAIT_MS {
            later.push((notice, since));
        } else if !tab.quiet {
            now.push(notice);
        }
    }
    state.waiting.add(later);
    let results = super::deliver_new_mail(&state.db, host, &now).await;
    for (notice, delivery) in now.iter().zip(results.iter()) {
        if *delivery != Delivery::Suppressed {
            (host.emit)(
                "notify:new-mail",
                serde_json::json!({
                    "accountId": notice.account_id,
                    "threadId": notice.thread_id,
                    "messageId": notice.message_id,
                    "from": notice.from,
                    "subject": notice.subject,
                    "hidden": policy.hide_subject,
                    "shown": *delivery == Delivery::Shown,
                }),
            );
        }
    }
}

/// Where a message is.
#[derive(Debug, Default, PartialEq)]
struct Place {
    /// In a tab whose mail comes quietly.
    quiet: bool,
    /// The AI is about to decide, and that may change it.
    undecided: bool,
}

impl Place {
    async fn of(db: &Db, notice: &Notice) -> Result<Self, SiftError> {
        let tabs = tabs::load(db)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        if !tabs.iter().any(|t| t.quiet) {
            return Ok(Self::default());
        }
        let (account, thread) = (&notice.account_id, &notice.thread_id);
        let tab = tabs::of_thread(db, &tabs, account, thread).await?;
        let quiet = tab.is_some_and(|t| t.quiet);
        // Only a tab in front of the first search that has it can still get it.
        let searches: Vec<Tab> = tabs.iter().filter(|t| t.words.is_none()).cloned().collect();
        let search = tabs::of_thread(db, &searches, account, thread).await?;
        let otherwise = search.is_some_and(|t| t.quiet);
        let mut in_front = tabs
            .iter()
            .take_while(|t| search.is_none_or(|s| s.id != t.id))
            .filter(|t| t.words.is_some());
        let undecided = in_front.any(|t| t.quiet != otherwise)
            && sorting::will_decide(db, account, thread).await?;
        Ok(Self { quiet, undecided })
    }
}
