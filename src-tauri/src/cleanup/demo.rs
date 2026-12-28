//! The mailing lists of the demo mailbox: months of mail nobody reads.

use crate::db::{bodies::BodyPut, messages::MsgUpsert, Db};
use serde::Deserialize;
use std::collections::HashMap;

const DAY: f64 = 86_400_000.0;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoList {
    id: String,
    account: String,
    from: (String, String),
    /// Other people who write to a discussion list, and the list itself.
    #[serde(default)]
    others: Vec<(String, String)>,
    list: Option<(String, String)>,
    /// The `List-Unsubscribe` header, when it is not a web page.
    leave: Option<String>,
    subjects: Vec<String>,
    text: String,
    count: usize,
    every_days: f64,
    newest_days_ago: f64,
    /// How many were read, oldest first, and how many are in the inbox.
    read: usize,
    inbox: usize,
    left_days_ago: Option<f64>,
}

/// `accounts` are the ids the demo's own names were given.
pub async fn seed(db: &Db, accounts: &HashMap<&str, String>, now: i64) -> anyhow::Result<()> {
    let lists: Vec<DemoList> = serde_json::from_str(include_str!("../../assets/demo-lists.json"))?;
    let ago = |days: f64| now - (days * DAY) as i64;
    for l in &lists {
        let account = &accounts[l.account.as_str()];
        let people: Vec<_> = std::iter::once(&l.from).chain(&l.others).collect();
        let to = l
            .list
            .iter()
            .map(|(n, e)| serde_json::json!({ "n": n, "e": e }));
        let to = serde_json::Value::from_iter(to).to_string();
        let domain = crate::unsubscribe::domain_of(&l.from.1);
        let leave = l.leave.clone();
        let leave = leave.unwrap_or_else(|| format!("<https://{domain}/leave>"));
        for i in 0..l.count {
            let id = format!("{}-{i}", l.id);
            let (name, email) = people[i % people.len()].clone();
            let mut labels = vec![];
            if i < l.inbox {
                labels.push("INBOX".to_string());
            }
            let is_unread = i + l.read < l.count;
            if is_unread {
                labels.push("UNREAD".into());
            }
            let has_link = leave.starts_with("<https");
            db.messages_upsert(MsgUpsert {
                id: id.clone(),
                account_id: account.clone(),
                thread_id: format!("t-{id}"),
                internal_date: ago(l.newest_days_ago + i as f64 * l.every_days),
                from_name: Some(name),
                auth_results: Some(crate::faces::demo::confirmed(&email)),
                from_email: Some(email),
                to_json: to.clone(),
                subject: l.subjects[i % l.subjects.len()].clone(),
                snippet: l.text.clone(),
                rfc_message_id: Some(format!("<{id}@demo.sift>")),
                list_unsubscribe: Some(leave.clone()),
                list_unsubscribe_post: has_link,
                list_unsubscribe_post_value: has_link
                    .then(|| crate::unsubscribe::ONE_CLICK_BODY.into()),
                is_unread,
                label_ids: labels,
                ..Default::default()
            })
            .await?;
            db.bodies_put(BodyPut {
                account_id: account.clone(),
                message_id: id.clone(),
                html: Some(format!("<p>{}</p>", l.text)),
                text: None,
                remote_images: 0,
                trackers: 0,
                dark_safe: true,
                quoted_from: None,
                unsubscribe: Default::default(),
            })
            .await?;
            db.recompute_thread(account, &format!("t-{id}")).await?;
        }
        if let Some(days) = l.left_days_ago {
            super::mark_at(db, account, &format!("{}-0", l.id), Some(ago(days))).await?;
        }
    }
    Ok(())
}
