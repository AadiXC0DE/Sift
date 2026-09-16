use super::client::GmailClient;
use crate::db::messages::MsgUpsert;
use crate::provider::{NewMail, SyncSink};
use anyhow::Result;

/// What a reconcile changed, so callers can refresh the UI and notify exactly
/// like a normal partial tick. Previously the reconcile wrote rows and
/// returned only the fresh history id: the follow-up history was empty, so no
/// `store:threads` event fired, no notification was raised and freshly arrived
/// mail stayed invisible until some later change happened to refresh the list.
pub struct Reconciled {
    pub history_id: String,
    pub changed_threads: Vec<(String, String)>,
    pub new_inbox: Vec<NewMail>,
}

pub async fn run_reconcile(
    sink: &dyn SyncSink,
    account_id: &str,
    client: &GmailClient,
) -> Result<Reconciled> {
    let profile = client
        .get_profile()
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    // list all server ids
    let mut page: Option<String> = None;
    let mut server: std::collections::HashSet<String> = Default::default();
    let mut thread_of: std::collections::HashMap<String, String> = Default::default();
    loop {
        let resp = client
            .list_messages(page.as_deref(), None, true)
            .await
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        for m in resp.messages.unwrap_or_default() {
            server.insert(m.id.clone());
            thread_of.insert(m.id.clone(), m.thread_id.clone());
        }
        page = resp.next_page_token;
        if page.is_none() {
            break;
        }
    }
    let local: Vec<(String, String)> = sink.list_local_messages(account_id).await?;
    let local_set: std::collections::HashSet<String> =
        local.iter().map(|(i, _)| i.clone()).collect();
    let mut changed: Vec<(String, String)> = vec![];
    let mut new_inbox: Vec<NewMail> = vec![];
    // delete L - S
    for (id, tid) in &local {
        if !server.contains(id) {
            sink.delete_message(&crate::dto::MessageRef::new(account_id, id), tid)
                .await?;
            changed.push((account_id.to_string(), tid.clone()));
        }
    }
    // insert S - L
    let missing: Vec<String> = server.difference(&local_set).cloned().collect();
    for chunk in missing.chunks(50) {
        let res = client
            .batch_get_messages(chunk, "metadata")
            .await
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        for (id, r) in chunk.iter().zip(res) {
            if let Ok(m) = r {
                let labels = m.label_ids.clone().unwrap_or_default();
                let tid = thread_of
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| m.thread_id.clone());
                let hdrs: std::collections::HashMap<String, String> = m
                    .payload
                    .as_ref()
                    .and_then(|p| p.headers.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|h| (h.name.to_lowercase(), h.value))
                    .collect();
                let get = |n: &str| hdrs.get(n).cloned().unwrap_or_default();
                let from_raw = get("from");
                let parsed = super::mime::parse_addrs(&from_raw);
                let subject = get("subject");
                let up = MsgUpsert {
                    id: id.clone(),
                    account_id: account_id.into(),
                    thread_id: tid.clone(),
                    history_id: m.history_id.clone(),
                    internal_date: m
                        .internal_date
                        .as_deref()
                        .and_then(|s| s.parse::<i64>().ok())
                        .unwrap_or(0),
                    from_name: parsed.first().and_then(|(n, _)| n.clone()),
                    from_email: parsed.first().map(|(_, e)| e.clone()),
                    to_json: "[]".into(),
                    cc_json: "[]".into(),
                    bcc_json: "[]".into(),
                    reply_to: hdrs.get("reply-to").cloned(),
                    subject: subject.clone(),
                    snippet: m.snippet.clone().unwrap_or_default(),
                    rfc_message_id: hdrs.get("message-id").cloned(),
                    in_reply_to: hdrs.get("in-reply-to").cloned(),
                    references_json: "[]".into(),
                    list_unsubscribe: hdrs.get("list-unsubscribe").cloned(),
                    list_unsubscribe_post_value: hdrs.get("list-unsubscribe-post").cloned(),
                    list_unsubscribe_post: crate::unsubscribe::post_is_one_click(
                        hdrs.get("list-unsubscribe-post").map(String::as_str),
                    ),
                    auth_results: hdrs.get("authentication-results").cloned(),
                    auth_results_trusted: hdrs.contains_key("authentication-results"),
                    size_estimate: m.size_estimate,
                    has_attachments: false,
                    is_unread: labels.contains(&"UNREAD".into()),
                    is_starred: labels.contains(&"STARRED".into()),
                    is_draft: labels.contains(&"DRAFT".into()),
                    is_sent_by_me: labels.contains(&"SENT".into()),
                    label_ids: labels.clone(),
                };
                let up_id = up.id.clone();
                let _ = sink.upsert_message(up).await;
                changed.push((account_id.to_string(), tid.clone()));
                if labels.contains(&"INBOX".into()) && labels.contains(&"UNREAD".into()) {
                    new_inbox.push(NewMail {
                        account_id: account_id.to_string(),
                        thread_id: tid,
                        message_id: up_id,
                        from: from_raw,
                        subject,
                    });
                }
            }
        }
    }
    // refresh S ∩ L labels (minimal)
    let both: Vec<String> = server.intersection(&local_set).cloned().collect();
    for chunk in both.chunks(50) {
        let res = client
            .batch_get_messages(chunk, "minimal")
            .await
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
        for (id, r) in chunk.iter().zip(res) {
            if let Ok(m) = r {
                let labels = m.label_ids.clone().unwrap_or_default();
                let r = crate::dto::MessageRef::new(account_id, id);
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
    sink.set_history_id(account_id, &profile.history_id).await?;
    Ok(Reconciled {
        history_id: profile.history_id,
        changed_threads: changed,
        new_inbox,
    })
}
