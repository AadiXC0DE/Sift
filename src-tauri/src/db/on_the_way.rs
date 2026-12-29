//! Messages between Send and the copy in Gmail's Sent.
//!
//! Gmail files the copy itself, some seconds after it took the message. Until
//! it is here, the draft is what there is to show: the user pressed Send, and
//! the message has to be where sent mail is.

use super::Db;
use crate::dto::Address;
use anyhow::Result;
use rusqlite::{params, params_from_iter};
use serde::Serialize;

/// How long a delivered message is shown from its draft when no copy turns up.
const SHOWN_MS: i64 = 10 * 60_000;
/// How long the account looks for the copy more often than usual.
const LOOKED_FOR_MS: i64 = 90_000;

/// The conversation the copy of one send is in, once it is here. The draft had
/// the same Message-ID, so a draft is never taken for it. Should a server give
/// the message an id of its own, its subject and time tell: otherwise it would
/// be listed twice.
const ARRIVED: &str = "(SELECT m.thread_id FROM messages m WHERE m.account_id=o.account_id \
    AND m.is_sent_by_me=1 AND m.is_draft=0 AND m.internal_date>o.created_at-86400000 \
    AND (trim(m.rfc_message_id,'<>')=trim(o.rfc_message_id,'<>') OR (o.completed_at IS NOT NULL \
      AND m.internal_date>=o.completed_at-60000 \
      AND m.subject=(SELECT s.subject FROM drafts s WHERE s.local_id=o.draft_id))) \
    ORDER BY trim(m.rfc_message_id,'<>')=trim(o.rfc_message_id,'<>') DESC LIMIT 1)";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnTheWay {
    pub account_id: String,
    pub local_id: String,
    pub from_email: Option<String>,
    pub op_id: i64,
    /// `waiting` can be undone, `sending` can't, `sent` is with Gmail.
    pub state: &'static str,
    /// When it leaves, or left.
    pub at: i64,
    /// The conversation it answers.
    pub thread_id: Option<String>,
    /// Where the copy is, once there is one: the row has done its work.
    pub arrived_in: Option<String>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    pub snippet: String,
    pub body_html: String,
    pub files: Vec<String>,
}

impl Db {
    /// What was sent and is not in Gmail's Sent yet, newest first. A message
    /// for later is not among them until its time comes.
    pub async fn on_the_way(&self, account_ids: &[String]) -> Result<Vec<OnTheWay>> {
        if account_ids.is_empty() {
            return Ok(vec![]);
        }
        let accounts = account_ids.to_vec();
        self.read(move |c| {
            let holes = vec!["?"; accounts.len()].join(",");
            let since = super::now_ms() - SHOWN_MS;
            let mut statement = c.prepare(&format!(
                "SELECT o.account_id, d.local_id, o.id, o.state, o.not_before, o.completed_at, \
                   CASE WHEN d.mode='forward' THEN NULL ELSE d.thread_id END, {ARRIVED}, \
                   d.to_json, d.cc_json, d.subject, d.body_html, d.attachments_json, d.from_email \
                 FROM outbox_ops o JOIN drafts d ON d.local_id=o.draft_id \
                 WHERE o.kind='send' AND o.account_id IN ({holes}) AND d.scheduled_at IS NULL \
                   AND (o.state IN ('pending','inflight') \
                        OR (o.state='done' AND o.completed_at>{since})) \
                 ORDER BY o.id DESC LIMIT 50"
            ))?;
            let rows = statement.query_map(params_from_iter(accounts), |r| {
                let state: String = r.get(3)?;
                let body_html: String = r.get(11)?;
                let files: Vec<crate::dto::AttachmentRef> = json(r.get(12)?);
                Ok(OnTheWay {
                    account_id: r.get(0)?,
                    local_id: r.get(1)?,
                    from_email: r.get(13)?,
                    op_id: r.get(2)?,
                    state: match state.as_str() {
                        "pending" => "waiting",
                        "inflight" => "sending",
                        _ => "sent",
                    },
                    at: r.get::<_, Option<i64>>(5)?.unwrap_or(r.get(4)?),
                    thread_id: r.get(6)?,
                    arrived_in: r.get(7)?,
                    to: json(r.get(8)?),
                    cc: json(r.get(9)?),
                    subject: r.get(10)?,
                    snippet: first_words(&body_html),
                    body_html,
                    files: files.into_iter().map(|f| f.name).collect(),
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Whether Gmail took a message a moment ago whose copy is not here yet.
    pub async fn sent_copy_expected(&self, account_id: &str) -> Result<bool> {
        let account = account_id.to_string();
        self.read(move |c| {
            Ok(c.query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM outbox_ops o WHERE o.account_id=? AND o.kind='send' \
                       AND o.state='done' AND o.completed_at>? AND o.rfc_message_id IS NOT NULL \
                       AND {ARRIVED} IS NULL)"
                ),
                params![account, super::now_ms() - LOOKED_FOR_MS],
                |r| r.get(0),
            )?)
        })
        .await
    }
}

fn json<T: serde::de::DeserializeOwned>(stored: String) -> Vec<T> {
    serde_json::from_str(&stored).unwrap_or_default()
}

fn first_words(html: &str) -> String {
    let text = crate::render::text::html_to_text(html);
    let words: Vec<&str> = text.split_whitespace().take(40).collect();
    words.join(" ").chars().take(200).collect()
}
