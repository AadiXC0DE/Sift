use super::client::GmailClient;
use crate::db::messages::MsgUpsert;
use crate::provider::{PartialOutcome, SyncSink};
use anyhow::Result;

pub async fn run_partial_sync(
    sink: &dyn SyncSink,
    account_id: &str,
    client: &GmailClient,
    start_history: &str,
) -> Result<PartialOutcome> {
    let mut start = start_history.to_string();
    if start.is_empty() {
        // No cursor: the caller reconciles, then continues from the new id.
        return Ok(PartialOutcome::NeedsFull);
    }
    let mut changed: Vec<(String, String)> = vec![];
    let mut new_inbox = vec![];
    let mut page: Option<String> = None;
    loop {
        let resp = match client.history_list(&start, page.as_deref()).await {
            Ok(r) => r,
            Err(crate::errors::SiftError::NotFound(_)) => {
                // historyId too old (~1 week): caller reconciles and retries.
                return Ok(PartialOutcome::NeedsFull);
            }
            Err(e) => return Err(anyhow::anyhow!(e.to_string())),
        };
        for rec in resp.history.unwrap_or_default() {
            if let Some(added) = rec.added {
                for a in added {
                    // fetch metadata
                    match client.get_message_meta(&a.message.id).await {
                        Ok(m) => {
                            let labels = m.label_ids.clone().unwrap_or_default();
                            let hdrs = super::mime::header_fields(
                                m.payload.as_ref().and_then(|p| p.headers.clone()),
                            );
                            let headers = crate::sync::headers::Headers::read(&hdrs);
                            let internal_date = m
                                .internal_date
                                .as_deref()
                                .and_then(|s| s.parse::<i64>().ok())
                                .unwrap_or(0);
                            let up = MsgUpsert {
                                id: a.message.id.clone(),
                                account_id: account_id.into(),
                                thread_id: a.message.thread_id.clone(),
                                history_id: m.history_id.clone(),
                                internal_date,
                                from_name: headers.from_name.clone(),
                                from_email: headers.from_email.clone(),
                                to_json: headers.to_json.clone(),
                                cc_json: headers.cc_json.clone(),
                                bcc_json: headers.bcc_json.clone(),
                                reply_to: hdrs.get("reply-to").cloned(),
                                subject: headers.subject.clone(),
                                snippet: m.snippet.clone().unwrap_or_default(),
                                rfc_message_id: hdrs.get("message-id").cloned(),
                                in_reply_to: hdrs.get("in-reply-to").cloned(),
                                references_json: headers.references_json.clone(),
                                list_unsubscribe: hdrs.get("list-unsubscribe").cloned(),
                                list_unsubscribe_post: crate::unsubscribe::post_is_one_click(
                                    hdrs.get("list-unsubscribe-post").map(String::as_str),
                                ),
                                list_unsubscribe_post_value: hdrs
                                    .get("list-unsubscribe-post")
                                    .cloned(),
                                auth_results: hdrs.get("authentication-results").cloned(),
                                auth_results_trusted: hdrs.contains_key("authentication-results"),
                                size_estimate: m.size_estimate,
                                has_attachments: false,
                                is_unread: labels.contains(&"UNREAD".into()),
                                is_starred: labels.contains(&"STARRED".into()),
                                is_draft: labels.contains(&"DRAFT".into()),
                                is_sent_by_me: labels.contains(&"SENT".into()),
                                delivered_to: crate::addresses::reply::delivered_to(&hdrs),
                                label_ids: labels.clone(),
                            };
                            let tid = a.message.thread_id.clone();
                            let up_id = up.id.clone();
                            let _ = sink.upsert_message(up).await;
                            changed.push((account_id.to_string(), tid.clone()));
                            if labels.contains(&"INBOX".into()) && labels.contains(&"UNREAD".into())
                            {
                                new_inbox.push(crate::provider::NewMail {
                                    account_id: account_id.to_string(),
                                    thread_id: tid,
                                    message_id: up_id,
                                    from: headers.sender(),
                                    subject: headers.subject.clone(),
                                });
                            }
                        }
                        Err(crate::errors::SiftError::NotFound(_)) => { /* added then deleted: skip */
                        }
                        Err(e) => return Err(anyhow::anyhow!(e.to_string())),
                    }
                }
            }
            if let Some(deleted) = rec.deleted {
                for d in deleted {
                    // find thread then delete
                    let r = crate::dto::MessageRef::new(account_id, &d.message.id);
                    if let Some(t) = sink.message_thread(&r).await? {
                        sink.delete_message(&r, &t).await?;
                        changed.push((r.account_id, t));
                    }
                }
            }
            for chg in rec
                .labels_added
                .into_iter()
                .flatten()
                .chain(rec.labels_removed.into_iter().flatten())
            {
                // determine add vs remove by which list it came from - simplified: apply both directions via message_labels diff
                // Here we just re-fetch minimal labels
                if let Ok(m) = client.get_message_meta(&chg.message.id).await {
                    let labels = m.label_ids.clone().unwrap_or_default();
                    // What the queue still owes Gmail counts, or this undoes it here.
                    let labels = crate::provider::imap::message::with_queued_changes(
                        sink,
                        account_id,
                        &chg.message.id,
                        labels,
                    )
                    .await
                    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
                    // compute add/remove vs DB
                    let r = crate::dto::MessageRef::new(account_id, &chg.message.id);
                    let cur: Vec<String> = sink.message_labels(&r).await.unwrap_or_default();
                    let add: Vec<String> = labels
                        .iter()
                        .filter(|l| !cur.contains(l))
                        .cloned()
                        .collect();
                    let remove: Vec<String> = cur
                        .iter()
                        .filter(|l| !labels.contains(l))
                        .cloned()
                        .collect();
                    if !add.is_empty() || !remove.is_empty() {
                        if let Ok((a, t)) = sink.apply_label_change(&r, &add, &remove).await {
                            changed.push((a, t));
                        }
                    }
                }
            }
        }
        start = resp.history_id.clone();
        page = resp.next_page_token;
        if page.is_none() {
            break;
        }
    }
    sink.set_history_id(account_id, &start).await?;
    Ok(PartialOutcome::Synced {
        changed_threads: changed,
        new_inbox,
    })
}
