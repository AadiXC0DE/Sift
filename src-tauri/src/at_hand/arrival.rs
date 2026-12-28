//! When mail is read: a code at once, the rest with its message, and mail from
//! before this feature slowly in the background.

use super::store::{self, CHANGED, LOOK};
use super::{codes, pass};
use crate::app_state::AppState;
use crate::db::Db;
use crate::dto::MessageRef;
use crate::provider::gmail::mime::ParsedMessage;
use crate::provider::{store_parsed, DbSink, NewMail, Provider};
use crate::sync::backfill::BackfillGate;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// A code is of no use in ten minutes, so its message doesn't wait its turn.
/// The notification waits for it, but not for long.
const PATIENCE: Duration = Duration::from_secs(8);
const MOST_AT_ONCE: usize = 3;
/// How many messages are fetched again in one pass of the backfill.
const MOST_AGAIN: i64 = 5;
const LOOK_EVERY: Duration = Duration::from_secs(30 * 60);

/// What a parsed message says, in the form it is read from.
pub fn source_of(parsed: &ParsedMessage) -> store::Source {
    let mut source = store::Source {
        html: Some(parsed.html.clone().unwrap_or_default()),
        text: Some(crate::render::text::body_text(
            parsed.html.as_deref(),
            parsed.text.as_deref(),
        )),
        ..Default::default()
    };
    for part in parsed.attachments.iter().chain(&parsed.inline) {
        if !pass::is_pass(part.filename.as_deref(), &part.mime) || part.size > pass::LARGEST as i64
        {
            continue;
        }
        if part.data.is_empty() {
            source.pass_elsewhere = true;
        } else {
            source.passes.push(part.data.clone());
        }
    }
    source
}

/// Fetch new messages that seem to bring a code before they are announced.
pub async fn read_codes_now(db: &Db, provider: &dyn Provider, new: &[NewMail]) {
    if new.is_empty() || !store::enabled(db).await {
        return;
    }
    let sink = DbSink::new(db.clone());
    let mut left = MOST_AT_ONCE;
    // The newest one is what somebody is waiting for.
    for mail in new.iter().rev() {
        let message = MessageRef::new(mail.account_id.clone(), mail.message_id.clone());
        let preview = db.message_snippet(&message).await.unwrap_or_default();
        if left == 0 || !codes::promised(&mail.subject, &preview) {
            continue;
        }
        left -= 1;
        if matches!(db.bodies_get(&message).await, Ok(Some(_))) {
            continue;
        }
        let fetched =
            tokio::time::timeout(PATIENCE, provider.fetch_body(&message.message_id)).await;
        match fetched {
            Ok(Ok(parsed)) => {
                if let Err(e) = store_parsed(&sink, &message, &parsed).await {
                    log::debug!("storing a message with a code failed: {e}");
                }
            }
            Ok(Err(e)) => log::debug!("fetching a message with a code failed: {e}"),
            // The backfill gets it in its own time.
            Err(_) => return,
        }
    }
}

/// Read a few messages again of which Gmail has more than was kept: markup that
/// earlier versions threw away, and passes that weren't downloaded.
pub async fn read_more(
    db: &Db,
    account_id: &str,
    provider: &dyn Provider,
    gate: &BackfillGate,
) -> anyhow::Result<()> {
    if !store::enabled(db).await {
        return Ok(());
    }
    for message in db.facts_more(account_id, MOST_AGAIN).await? {
        if gate.foreground.load(Ordering::SeqCst) > 0 {
            break;
        }
        let parsed = match provider.fetch_body_backfill(&message.message_id).await {
            Ok(parsed) => parsed,
            // Not today, or not over this connection.
            Err(e) if e.is_retryable() || e.is_reauth() || e.code() == "backfill_budget" => break,
            Err(_) => {
                db.facts_more_done(&message).await?;
                continue;
            }
        };
        let mut source = source_of(&parsed);
        if source.pass_elsewhere {
            for file in db.attachments_for_message(&message).await? {
                if !pass::is_pass(file.filename.as_deref(), &file.mime) {
                    continue;
                }
                let got =
                    crate::uri_scheme::resolve_attachment(db, provider, &message, &file.id).await;
                source.passes.extend(got.ok().map(|(bytes, _)| bytes));
            }
            source.pass_elsewhere = false;
        }
        store::take(db, &message, source).await;
        db.facts_more_done(&message).await?;
    }
    Ok(())
}

/// Tell the interface what changed, and read what is here already.
pub async fn run(app: AppHandle) {
    let db = app.state::<AppState>().db.clone();
    let tell = async {
        loop {
            CHANGED.notified().await;
            // At once: an open message shows its card together with its text.
            let _ = app.emit("facts:changed", ());
            // The rest of a group of mail is told together.
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    };
    let read = async {
        // The first seconds belong to the inbox.
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            let busy = app.state::<AppState>().gate.foreground.clone();
            if let Err(e) = store::read_all_older(&db, &busy).await {
                log::warn!("reading older mail for facts failed: {e}");
            }
            // Also what left Spam since.
            tokio::select! {
                _ = LOOK.notified() => {}
                _ = tokio::time::sleep(LOOK_EVERY) => {}
            }
        }
    };
    tokio::join!(tell, read);
}
