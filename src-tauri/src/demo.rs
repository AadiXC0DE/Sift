//! A made-up mailbox, so Sift can be tried without an account
//! (`SIFT_DEMO=1`). The mail is in `assets/demo-mail.json`, which the browser
//! fixture also uses for screenshots.

use crate::db::{attachments::AttPut, bodies::BodyPut, messages::MsgUpsert, Db};
use crate::dto::{Label, MessageRef};
use crate::render::{sanitize::sanitize, text::html_to_text};
use anyhow::Result;
use serde::Deserialize;
use std::collections::HashMap;

pub fn is_demo() -> bool {
    std::env::var("SIFT_DEMO").as_deref() == Ok("1")
}

const HOUR: i64 = 3_600_000;
const SYSTEM_LABELS: [&str; 8] = [
    "INBOX",
    "STARRED",
    "SENT",
    "DRAFT",
    "SPAM",
    "TRASH",
    "UNREAD",
    "IMPORTANT",
];

#[derive(Deserialize)]
struct Demo {
    accounts: Vec<DemoAccount>,
    labels: Vec<DemoLabel>,
    snoozed: Vec<DemoSnooze>,
    messages: Vec<DemoMessage>,
}

#[derive(Deserialize)]
struct DemoAccount {
    id: String,
    email: String,
    name: String,
    color: String,
    signature: String,
    #[serde(default)]
    addresses: Vec<crate::addresses::Change>,
}

#[derive(Deserialize)]
struct DemoLabel {
    account: String,
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct DemoSnooze {
    thread: String,
    hours: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoMessage {
    id: String,
    thread: String,
    account: String,
    hours_ago: f64,
    from: (String, String),
    to: Vec<(String, String)>,
    subject: String,
    labels: Vec<String>,
    /// With days counted from today, such as `[[+5 iso]]`.
    html: String,
    /// A newsletter: it can be unsubscribed from.
    #[serde(default)]
    list: bool,
    #[serde(default)]
    attachments: Vec<DemoAttachment>,
}

#[derive(Deserialize)]
struct DemoAttachment {
    name: String,
    mime: String,
    size: i64,
    /// What the file says, line by line.
    #[serde(default)]
    text: Vec<String>,
}

/// Fill an empty database. Does nothing when accounts exist.
pub async fn seed_if_enabled(db: &Db) -> Result<bool> {
    if !is_demo() {
        return Ok(false);
    }
    seed(db).await
}

/// The seeding itself, independent of the environment: tests run in one
/// process, so a variable set for one of them switches demo mode on for all.
pub(crate) async fn seed(db: &Db) -> Result<bool> {
    if !db.accounts_list().await?.is_empty() {
        return Ok(false);
    }
    let demo: Demo = serde_json::from_str(include_str!("../assets/demo-mail.json"))?;
    let now = crate::db::now_ms();
    // Show the split inbox, and leave nothing queued: demo mail never syncs.
    db.settings_set(serde_json::json!({ "splitInbox": true, "markAsRead": "manual" }))
        .await?;

    let mut ids = HashMap::new();
    for (order, a) in demo.accounts.iter().enumerate() {
        let account = db.new_account(&a.email, Some(a.name.clone()), None).await?;
        let signature = (!a.signature.is_empty()).then(|| a.signature.clone());
        db.accounts_update_meta(
            &account.id,
            Some(a.color.clone()),
            None,
            signature,
            Some(order as i64),
        )
        .await?;
        for change in &a.addresses {
            crate::addresses::save(db, &account.id, change.clone()).await?;
        }
        // Demo accounts never sync, so they must not look like a first download.
        db.accounts_set_state(&account.id, "partial").await?;
        for (order, id) in SYSTEM_LABELS.iter().enumerate() {
            db.labels_upsert(&Label {
                account_id: account.id.clone(),
                id: id.to_string(),
                name: id.to_string(),
                kind: "system".into(),
                visible: *id != "UNREAD",
                sort_order: order as i64,
                ..Default::default()
            })
            .await?;
        }
        ids.insert(a.id.as_str(), account.id);
    }
    for l in &demo.labels {
        db.labels_upsert(&Label {
            account_id: ids[l.account.as_str()].clone(),
            id: l.id.clone(),
            name: l.name.clone(),
            kind: "user".into(),
            visible: true,
            sort_order: 200,
            ..Default::default()
        })
        .await?;
    }
    for m in &demo.messages {
        seed_message(db, &ids[m.account.as_str()], m, now).await?;
    }
    for m in demo.messages.iter().filter(|m| m.labels[..] == ["DRAFT"]) {
        seed_draft(db, &ids[m.account.as_str()], m, now).await?;
    }
    crate::cleanup::demo::seed(db, &ids, now).await?;
    crate::calendar::demo::seed(db).await?;
    crate::faces::demo::seed(db).await?;
    for s in &demo.snoozed {
        let Some(account) = demo.messages.iter().find(|m| m.thread == s.thread) else {
            continue;
        };
        let (account, thread) = (ids[account.account.as_str()].clone(), s.thread.clone());
        let wake = now + s.hours * HOUR;
        db.write(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO snoozes (account_id,thread_id,wake_at) VALUES (?,?,?)",
                rusqlite::params![account, thread, wake],
            )?;
            c.execute(
                "UPDATE threads SET snoozed_until=? WHERE account_id=? AND id=?",
                rusqlite::params![wake, account, thread],
            )?;
            Ok(())
        })
        .await?;
    }
    Ok(true)
}

/// Put in the days that are counted from today: `[[+5 iso]]` is a date for
/// programs, `[[+5 day]]` “Sunday 3 January” and `[[+5 long]]` adds the year.
fn dated(html: &str, today: chrono::NaiveDate) -> String {
    let mut parts = html.split("[[");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (token, rest) = part.split_once("]]").unwrap_or(("", part));
        let (days, form) = token.split_once(' ').unwrap_or_default();
        let day = today + chrono::Duration::days(days.parse().unwrap_or_default());
        let form = match form {
            "iso" => "%Y-%m-%d",
            "long" => "%-d %B %Y",
            _ => "%A %-d %B",
        };
        out.push_str(&day.format(form).to_string());
        out.push_str(rest);
    }
    out
}

/// Drafts are kept apart from mail, and Gmail already has this one.
async fn seed_draft(db: &Db, account: &str, m: &DemoMessage, now: i64) -> Result<()> {
    let to: Vec<_> = (m.to.iter())
        .map(|(name, email)| serde_json::json!({ "n": name, "e": email }))
        .collect();
    let draft = serde_json::from_value(serde_json::json!({
        "localId": m.id, "accountId": account, "mode": "new",
        "toJson": to, "subject": m.subject, "bodyHtml": m.html,
    }))?;
    db.drafts_upsert(&draft, None).await?;
    let (id, at) = (m.id.clone(), now - (m.hours_ago * HOUR as f64) as i64);
    db.write(move |c| {
        c.execute(
            "UPDATE drafts SET updated_at=?, saved_revision=revision, remote_revision=revision, dirty=0 WHERE local_id=?",
            rusqlite::params![at, id],
        )?;
        Ok(())
    })
    .await
}

/// What a sender adds for programs is no part of the first words.
fn without_markup(html: &str) -> &str {
    html.split_once("</script>").map_or(html, |(_, rest)| rest)
}

async fn seed_message(db: &Db, account: &str, m: &DemoMessage, now: i64) -> Result<()> {
    let html = dated(&m.html, chrono::Local::now().date_naive());
    let has = |label: &str| m.labels.iter().any(|l| l == label);
    let to: Vec<_> =
        m.to.iter()
            .map(|(name, email)| serde_json::json!({ "n": name, "e": email }))
            .collect();
    db.messages_upsert(MsgUpsert {
        id: m.id.clone(),
        account_id: account.into(),
        thread_id: m.thread.clone(),
        internal_date: now - (m.hours_ago * HOUR as f64) as i64,
        from_name: Some(m.from.0.clone()),
        from_email: Some(m.from.1.clone()),
        to_json: serde_json::to_string(&to)?,
        subject: m.subject.clone(),
        snippet: html_to_text(without_markup(&html))
            .chars()
            .take(140)
            .collect(),
        rfc_message_id: Some(format!("<{}@demo.sift>", m.id)),
        list_unsubscribe: m.list.then(|| {
            format!(
                "<https://{}/leave>",
                crate::unsubscribe::domain_of(&m.from.1)
            )
        }),
        list_unsubscribe_post: m.list,
        list_unsubscribe_post_value: m.list.then(|| "List-Unsubscribe=One-Click".into()),
        auth_results: (!has("SPAM")).then(|| crate::faces::demo::confirmed(&m.from.1)),
        size_estimate: Some(4096),
        has_attachments: !m.attachments.is_empty(),
        is_unread: has("UNREAD"),
        is_starred: has("STARRED"),
        is_draft: has("DRAFT"),
        is_sent_by_me: has("SENT"),
        label_ids: m.labels.clone(),
        ..Default::default()
    })
    .await?;
    // Through the real sanitizer, like any other mail.
    let clean = sanitize(&format!("{account}/{}", m.id), &html);
    db.bodies_put(BodyPut {
        account_id: account.into(),
        message_id: m.id.clone(),
        html: Some(clean.html),
        text: None,
        remote_images: clean.remote_images,
        trackers: 0,
        dark_safe: clean.dark_safe,
        quoted_from: None,
        unsubscribe: Default::default(),
    })
    .await?;
    let source = crate::at_hand::store::Source {
        text: Some(crate::render::text::html_to_lines(&html)),
        html: Some(html),
        ..Default::default()
    };
    crate::at_hand::store::take(db, &MessageRef::new(account, m.id.clone()), source).await;
    for (i, a) in m.attachments.iter().enumerate() {
        db.attachments_put(AttPut {
            id: format!("{}-a{i}", m.id),
            account_id: account.into(),
            message_id: m.id.clone(),
            gmail_att_id: None,
            part_id: format!("a{i}"),
            filename: Some(a.name.clone()),
            mime: a.mime.clone(),
            size: a.size,
            content_id: None,
            is_inline: false,
            data: Some(if a.mime.starts_with("image/") {
                sunrise(&a.name)
            } else if a.text.is_empty() {
                one_page_pdf(&[format!("{}: a made-up file for the demo", a.name)])
            } else {
                one_page_pdf(&a.text)
            }),
        })
        .await?;
    }
    if let Some(invitation) = crate::calendar::demo::invitation(account, &m.id)? {
        db.attachments_put(invitation).await?;
    }
    for (name, email) in m.to.iter().chain([&m.from]) {
        db.contacts_upsert(account, email, Some(name)).await?;
    }
    // The thread row is an aggregate of its messages.
    db.recompute_thread(account, &m.thread).await?;
    debug_assert!(db
        .message_thread(&MessageRef::new(account, m.id.clone()))
        .await?
        .is_some());
    Ok(())
}

/// A picture for the demo: the sun over water, in the colors of the name. The
/// app shows it whatever its ending says, because browsers look at the bytes.
fn sunrise(name: &str) -> Vec<u8> {
    const W: i32 = 720;
    const H: i32 = 480;
    let hue = name.bytes().map(i32::from).sum::<i32>() % 60;
    let mut bytes = b"BM".to_vec();
    let depth = 1 | (24 << 16);
    let header = [54 + W * H * 3, 0, 54, 40, W, H, depth, 0, 0, 0, 0, 0, 0];
    bytes.extend(header.iter().flat_map(|n| n.to_le_bytes()));
    // From the bottom up, and blue before green before red.
    for y in 0..H {
        for x in 0..W {
            let (dx, dy) = (x - W * 2 / 3, y - 230);
            let color = if dx * dx + dy * dy < 44 * 44 && y >= 180 {
                [214, 238, 255]
            } else if y < 180 {
                let glint = dx.abs() < 14 + (180 - y) / 4 && y % 9 < 4;
                let sea = [104 + y / 4, 66 + y / 3, 30 + y / 5 + hue];
                sea.map(|c| c + if glint { 50 } else { 0 })
            } else {
                let up = (y - 180) * 100 / (H - 180);
                [196 + up / 4, 170 - up / 4, 226 - up + hue / 3]
            };
            bytes.extend(color.map(|c| c.clamp(0, 255) as u8));
        }
    }
    bytes
}

/// The smallest PDF a viewer will show: one page with a few lines of text.
pub(crate) fn one_page_pdf(lines: &[impl AsRef<str>]) -> Vec<u8> {
    let lines: Vec<String> = lines
        .iter()
        .map(|line| format!("({}) Tj T*", line.as_ref()))
        .collect();
    let page = format!("BT /F1 14 Tf 22 TL 72 740 Td {} ET", lines.join(" "));
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{page}\nendstream", page.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut table = String::from("0000000000 65535 f \n");
    for (i, object) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", out.len()));
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let start = out.len();
    let size = objects.len() + 1;
    out.push_str(&format!(
        "xref\n0 {size}\n{table}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    ));
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_demo_mailbox_fills_every_part_of_the_app_once() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        assert!(seed(&db).await.unwrap());
        assert!(!seed(&db).await.unwrap(), "a second start changes nothing");
        assert_eq!(db.accounts_list().await.unwrap().len(), 2);
        let count = |sql: &'static str| {
            let db = db.clone();
            async move {
                db.read(move |c| Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?))
                    .await
                    .unwrap()
            }
        };
        let inbox = "SELECT count(*) FROM threads WHERE in_inbox=1 AND snoozed_until IS NULL";
        assert!(count(inbox).await >= 14);
        assert_eq!(
            count("SELECT count(*) FROM threads WHERE snoozed_until IS NOT NULL").await,
            2
        );
        assert_eq!(
            count("SELECT count(DISTINCT split) FROM threads WHERE in_inbox=1").await,
            3
        );
        assert_eq!(
            count("SELECT count(*) FROM messages WHERE body_state<>'fetched'").await,
            0
        );
        assert_eq!(
            count("SELECT count(*) FROM threads WHERE message_count=4").await,
            1
        );
        assert_eq!(count("SELECT count(*) FROM drafts WHERE dirty=0").await, 1);
    }
}
