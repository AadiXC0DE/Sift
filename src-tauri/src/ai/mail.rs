//! The mail a task needs, and no more. The only place AI reads messages.

use super::secret::without_codes;
use super::text::{clip, readable};
use crate::app_state::AppState;
use crate::db::bodies::uz;
use crate::db::Db;
use crate::dto::Address;
use crate::errors::SiftError;
use chrono::TimeZone;
use rusqlite::{params, params_from_iter, OptionalExtension, Row};
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct Mail {
    pub id: String,
    pub account_id: String,
    pub thread_id: String,
    pub at: i64,
    pub from: String,
    pub from_name: String,
    pub to: String,
    pub to_name: String,
    pub subject: String,
    pub mine: bool,
    pub text: String,
    pub attachments: Vec<String>,
    /// What the attachments say. Empty until a task asks for it.
    pub files: Vec<super::files::File>,
    has_body: bool,
}

impl Mail {
    /// The sender's address without the name.
    pub fn address(&self) -> &str {
        let from = self.from.as_str();
        from.rsplit_once('<')
            .map_or(from, |(_, email)| email.trim_end_matches('>'))
    }

    /// Whether its text is on this computer, and not only its first words.
    pub fn has_text(&self) -> bool {
        self.has_body
    }

    /// How a message looks to a model.
    pub fn as_data(&self) -> Value {
        let mut data = json!({
            "from": if self.mine { "me" } else { self.from.as_str() },
            "to": self.to,
            "date": local_date(self.at),
            "text": self.text,
        });
        if !self.files.is_empty() {
            data["attachments"] = self.files.iter().map(|f| f.as_data()).collect();
        } else if !self.attachments.is_empty() {
            data["attachments"] = json!(self.attachments);
        }
        data
    }
}

pub fn local_date(ms: i64) -> String {
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|d| d.format("%a %Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

const COLUMNS: &str = "m.id, m.account_id, m.thread_id, m.internal_date, m.from_name, m.from_email, m.to_json, m.subject, m.is_sent_by_me, m.snippet, b.html_z, b.text_z,
  (SELECT json_group_array(a.filename) FROM attachments a WHERE a.account_id=m.account_id AND a.message_id=m.id AND a.is_inline=0 AND a.filename IS NOT NULL)";
const FROM: &str =
    "messages m LEFT JOIN bodies b ON b.account_id=m.account_id AND b.message_id=m.id";

fn row(r: &Row<'_>) -> rusqlite::Result<Mail> {
    let html: Option<Vec<u8>> = r.get(10)?;
    let text: Option<Vec<u8>> = r.get(11)?;
    let name: Option<String> = r.get(4)?;
    let email: Option<String> = r.get(5)?;
    let to: Vec<Address> = serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default();
    let has_body = html.is_some() || text.is_some();
    let subject: String = r.get(7)?;
    let text = if has_body {
        readable(
            html.map(|b| uz(&b)).as_deref(),
            text.map(|b| uz(&b)).as_deref(),
            &subject,
        )
    } else {
        r.get(9)?
    };
    let (subject, text) = without_codes(&subject, &text);
    let email = email.unwrap_or_default();
    let name = name.filter(|n| !n.trim().is_empty());
    Ok(Mail {
        id: r.get(0)?,
        account_id: r.get(1)?,
        thread_id: r.get(2)?,
        at: r.get(3)?,
        from: match &name {
            Some(name) => format!("{name} <{email}>"),
            None => email.clone(),
        },
        from_name: name.unwrap_or(email),
        to: to
            .iter()
            .take(12)
            .map(|a| match &a.n {
                Some(name) if !name.is_empty() => format!("{name} <{}>", a.e),
                _ => a.e.clone(),
            })
            .collect::<Vec<_>>()
            .join(", "),
        to_name: to
            .first()
            .map(|a| a.n.clone().filter(|n| !n.is_empty()).unwrap_or(a.e.clone()))
            .unwrap_or_default(),
        subject,
        mine: r.get::<_, i64>(8)? != 0,
        text,
        attachments: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or_default(),
        files: vec![],
        has_body,
    })
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

/// A conversation as far as it is on this computer, oldest first.
pub async fn read_thread(db: &Db, account: &str, thread: &str) -> Result<Vec<Mail>, SiftError> {
    let (account, thread) = (account.to_string(), thread.to_string());
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT {COLUMNS} FROM {FROM} WHERE m.account_id=? AND m.thread_id=? AND m.is_draft=0 ORDER BY m.internal_date"
        ))?;
        let rows = s.query_map(params![account, thread], row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
    .await
    .map_err(db_error)
}

/// A conversation, oldest first. Messages that are not on this computer yet
/// are fetched, because half a conversation gives a wrong answer.
pub async fn conversation(
    state: &AppState,
    account: &str,
    thread: &str,
) -> Result<Vec<Mail>, SiftError> {
    let mail = read_thread(&state.db, account, thread).await?;
    let missing: Vec<_> = mail.iter().filter(|m| !m.has_body).collect();
    if missing.is_empty() {
        return Ok(mail);
    }
    futures::future::join_all(
        missing
            .iter()
            .map(|m| crate::commands::threads::message_body_for(state, account, &m.id)),
    )
    .await;
    read_thread(&state.db, account, thread).await
}

/// Whether a message carries an invitation, or a change to one.
pub async fn has_calendar_file(db: &Db, account: &str, message: &str) -> Result<bool, SiftError> {
    let key = [account.to_string(), message.to_string()];
    db.read(move |c| {
        Ok(c.query_row(
            "SELECT EXISTS (SELECT 1 FROM attachments WHERE account_id=? AND message_id=? AND lower(mime) LIKE 'text/calendar%')",
            key,
            |r| r.get(0),
        )?)
    })
    .await
    .map_err(db_error)
}

/// The last `count` messages of a conversation, oldest first. Only these are
/// fetched when they are not on this computer yet.
pub async fn latest(
    state: &AppState,
    account: &str,
    thread: &str,
    count: usize,
) -> Result<Vec<Mail>, SiftError> {
    let last = |mut mail: Vec<Mail>| mail.split_off(mail.len().saturating_sub(count));
    let mail = last(read_thread(&state.db, account, thread).await?);
    let missing: Vec<_> = mail.iter().filter(|m| !m.has_body).collect();
    if missing.is_empty() {
        return Ok(mail);
    }
    let fetch = missing
        .iter()
        .map(|m| crate::commands::threads::message_body_for(state, account, &m.id));
    futures::future::join_all(fetch).await;
    Ok(last(read_thread(&state.db, account, thread).await?))
}

/// Keep the newest messages that fit in `budget` characters, and the first one
/// when there is room, because it says what everything is about. Returns how
/// many were left out.
pub fn fit(mut mail: Vec<Mail>, budget: usize) -> (Vec<Mail>, usize) {
    let total = mail.len();
    let Some(newest) = mail.pop() else {
        return (mail, 0);
    };
    let size = |m: &Mail| m.text.chars().count() + 200;
    let mut left = budget.saturating_sub(size(&newest));
    let mut kept = vec![Mail {
        text: clip(&newest.text, budget),
        ..newest
    }];
    let mut first = None;
    if !mail.is_empty() && size(&mail[0]) <= left / 2 {
        let message = mail.remove(0);
        left -= size(&message);
        first = Some(message);
    }
    while let Some(message) = mail.pop().filter(|m| size(m) <= left) {
        left -= size(&message);
        kept.push(message);
    }
    kept.extend(first);
    kept.reverse();
    let omitted = total - kept.len();
    (kept, omitted)
}

/// What the user wrote to somebody before, newest first, from other
/// conversations. Shows how they talk to this person.
pub async fn sent_to(
    db: &Db,
    account: &str,
    email: &str,
    not_in: Option<&str>,
) -> Result<Vec<Mail>, SiftError> {
    let (account, not_in) = (account.to_string(), not_in.unwrap_or("").to_string());
    let email = email.trim().to_lowercase();
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT {COLUMNS} FROM {FROM} WHERE m.account_id=?1 AND m.is_sent_by_me=1 AND m.is_draft=0 AND m.thread_id<>?2
               AND EXISTS (SELECT 1 FROM json_each(m.to_json) t WHERE lower(json_extract(t.value,'$.e'))=?3)
               AND b.message_id IS NOT NULL
             ORDER BY m.internal_date DESC LIMIT 5"
        ))?;
        let rows = s.query_map(params![account, not_in, email], row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
    .await
    .map_err(db_error)
}

/// Whether the user ever wrote to somebody.
pub async fn wrote_to(db: &Db, account: &str, email: &str) -> Result<bool, SiftError> {
    let (account, email) = (account.to_string(), email.trim().to_lowercase());
    db.read(move |c| {
        Ok(c.query_row(
            "SELECT EXISTS (SELECT 1 FROM messages m, json_each(m.to_json) t WHERE m.account_id=?1
               AND m.is_sent_by_me=1 AND m.is_draft=0 AND lower(json_extract(t.value,'$.e'))=?2)",
            params![account, email],
            |r| r.get(0),
        )?)
    })
    .await
    .map_err(db_error)
}

/// Whether something out of other mail may go into an answer to a message that
/// nobody asked for yet: the user has written to its sender before, their
/// provider confirmed that it is from there, and the answer goes back there.
/// Somebody who only uses the name of a friend gets nothing.
pub async fn may_be_told(db: &Db, account: &str, message: &str) -> Result<bool, SiftError> {
    let (id, message) = (account.to_string(), message.to_string());
    let found = db
        .read(move |c| {
            Ok(c.query_row(
                "SELECT COALESCE(from_email,''), reply_to, auth_results FROM messages
                 WHERE account_id=? AND id=?",
                params![id, message],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?)
        })
        .await
        .map_err(db_error)?;
    let Some((from, reply_to, results)) = found else {
        return Ok(false);
    };
    Ok(crate::faces::confirmed(results.as_deref(), &from)
        && goes_back(&from, reply_to.as_deref().unwrap_or_default())
        && wrote_to(db, account, &from).await?)
}

/// Whether every address an answer goes to is the sender's own, or of the same
/// organization. Two people at a mail provider are not.
fn goes_back(from: &str, reply_to: &str) -> bool {
    let from = from.trim().to_lowercase();
    let organization = crate::faces::of_address(&from);
    reply_to
        .split([',', '<', '>', ' ', '"'])
        .filter(|part| part.contains('@'))
        .map(str::to_lowercase)
        .all(|to| {
            to == from || (organization.is_some() && crate::faces::of_address(&to) == organization)
        })
}

/// The user's own latest messages, for describing how they write. Very short
/// ones say nothing about that.
pub async fn recently_sent(
    db: &Db,
    accounts: &[String],
    limit: usize,
) -> Result<Vec<Mail>, SiftError> {
    let accounts = accounts.to_vec();
    let mail = db
        .read(move |c| {
            let holes = vec!["?"; accounts.len()].join(",");
            let mut s = c.prepare(&format!(
                "SELECT {COLUMNS} FROM {FROM} WHERE m.account_id IN ({holes}) AND m.is_sent_by_me=1 AND m.is_draft=0
                   AND b.message_id IS NOT NULL ORDER BY m.internal_date DESC LIMIT {}",
                limit * 3
            ))?;
            let rows = s.query_map(params_from_iter(accounts.iter()), row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
        .map_err(db_error)?;
    Ok(mail
        .into_iter()
        .filter(|m| m.text.chars().count() > 40)
        .take(limit)
        .collect())
}

pub async fn one(state: &AppState, account: &str, message: &str) -> Result<Mail, SiftError> {
    let (a, id) = (account.to_string(), message.to_string());
    let read = move || {
        let (a, id) = (a.clone(), id.clone());
        state.db.read(move |c| {
            Ok(c.query_row(
                &format!("SELECT {COLUMNS} FROM {FROM} WHERE m.account_id=? AND m.id=?"),
                params![a, id],
                row,
            )?)
        })
    };
    let missing = |_| SiftError::NotFound("message".into());
    let mail = read().await.map_err(missing)?;
    if mail.has_body {
        return Ok(mail);
    }
    crate::commands::threads::message_body_for(state, account, message).await?;
    read().await.map_err(missing)
}

/// These messages as far as they are on this computer, each with its account.
/// One that is gone is left out.
pub async fn stored(db: &Db, messages: Vec<(String, String)>) -> Result<Vec<Mail>, SiftError> {
    db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT {COLUMNS} FROM {FROM} WHERE m.account_id=? AND m.id=?"
        ))?;
        let mut found = Vec::new();
        for (account, message) in &messages {
            found.extend(s.query_row([account, message], row).optional()?);
        }
        Ok(found)
    })
    .await
    .map_err(db_error)
}

/// The same, and text that is missing is fetched if that is possible now.
pub async fn fetched(
    state: &AppState,
    messages: Vec<(String, String)>,
) -> Result<Vec<Mail>, SiftError> {
    let mail = stored(&state.db, messages.clone()).await?;
    let missing: Vec<_> = mail.iter().filter(|m| !m.has_body).collect();
    if missing.is_empty() {
        return Ok(mail);
    }
    let fetch = missing
        .iter()
        .map(|m| crate::commands::threads::message_body_for(state, &m.account_id, &m.id));
    futures::future::join_all(fetch).await;
    stored(&state.db, messages).await
}

/// Conversations where the user wrote last, three days to three weeks ago.
pub async fn unanswered(
    db: &Db,
    accounts: &[String],
    limit: usize,
    without_done: bool,
) -> Result<Vec<(String, String)>, SiftError> {
    const DAY: i64 = 86_400_000;
    let accounts = accounts.to_vec();
    let now = crate::db::now_ms();
    let done = if without_done {
        "AND NOT EXISTS (SELECT 1 FROM prepared p WHERE p.account_id=m.account_id AND p.thread_id=m.thread_id
           AND p.message_id=m.id AND p.done_at IS NOT NULL)"
    } else {
        ""
    };
    db.read(move |c| {
        let holes = vec!["?"; accounts.len()].join(",");
        // From what the user wrote, which is little, to what came after it.
        let mut s = c.prepare(&format!(
            "SELECT m.account_id, m.thread_id FROM messages m
             CROSS JOIN threads t ON t.account_id=m.account_id AND t.id=m.thread_id
             WHERE m.account_id IN ({holes}) AND m.is_sent_by_me=1 AND m.is_draft=0
               AND m.internal_date>{} AND m.internal_date<{} AND t.in_trash=0 AND t.in_spam=0
               AND NOT EXISTS (SELECT 1 FROM messages n WHERE n.account_id=m.account_id AND n.thread_id=m.thread_id
                 AND n.is_draft=0 AND n.internal_date>=m.internal_date AND (n.internal_date, n.id) > (m.internal_date, m.id))
               {done}
             ORDER BY m.internal_date DESC LIMIT {limit}",
            now - 21 * DAY,
            now - 3 * DAY
        ))?;
        let rows = s.query_map(params_from_iter(accounts.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
    .await
    .map_err(db_error)
}

/// Conversations with somebody from the last three months, newest first.
/// Invitations are left out: they only repeat what the calendar says.
pub async fn recent_with(
    db: &Db,
    accounts: &[String],
    email: &str,
    limit: usize,
) -> Result<Vec<(String, String)>, SiftError> {
    const DAY: i64 = 86_400_000;
    let since = crate::db::now_ms() - 92 * DAY;
    let mut values: Vec<String> = accounts.to_vec();
    values.push(email.trim().to_lowercase());
    db.read(move |c| {
        let holes = vec!["?"; values.len() - 1].join(",");
        let person = values.len();
        let mut s = c.prepare(&format!(
            "SELECT m.account_id, m.thread_id, max(m.internal_date) AS last
             FROM messages m JOIN threads t ON t.account_id=m.account_id AND t.id=m.thread_id
             WHERE m.account_id IN ({holes}) AND m.internal_date>{since} AND m.is_draft=0
               AND t.in_trash=0 AND t.in_spam=0
               AND (lower(m.from_email)=?{person} OR (m.is_sent_by_me=1 AND EXISTS (
                 SELECT 1 FROM json_each(m.to_json) p WHERE lower(json_extract(p.value,'$.e'))=?{person})))
               AND NOT EXISTS (SELECT 1 FROM attachments a WHERE a.account_id=m.account_id
                 AND a.message_id=m.id AND lower(a.mime) LIKE 'text/calendar%')
             GROUP BY m.account_id, m.thread_id ORDER BY last DESC LIMIT {limit}"
        ))?;
        let rows = s.query_map(params_from_iter(values.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
    .await
    .map_err(db_error)
}

/// The two messages of a conversation that mention the most `words`.
pub async fn best_in_thread(
    state: &AppState,
    account: &str,
    thread: &str,
    words: &[String],
) -> Result<Vec<Mail>, SiftError> {
    let mut mail = conversation(state, account, thread).await?;
    super::files::attach(state, &mut mail, super::files::From::Stored).await?;
    let score = |m: &Mail| {
        let mut all = format!("{} {} {} {}", m.from, m.to, m.subject, m.text);
        for file in &m.files {
            all.push(' ');
            all.push_str(&file.name);
            if let super::files::Said::Text(text) = &file.said {
                all.push(' ');
                all.push_str(text);
            }
        }
        let all = all.to_lowercase();
        words.iter().filter(|w| all.contains(w.as_str())).count()
    };
    // A stable sort, so equal messages stay newest first.
    mail.reverse();
    mail.sort_by_key(|m| std::cmp::Reverse(score(m)));
    mail.truncate(2);
    Ok(mail)
}

/// Message `m` was written by a person, as far as can be told. A conversation
/// counts as one with people when the user ever wrote in it, so a mailing list
/// they answered once needs a look at the message itself.
/// A code for signing in is sent by a machine, whatever it calls itself.
pub(crate) const BY_A_PERSON: &str = "COALESCE(m.list_unsubscribe,'')='' AND NOT EXISTS (
   SELECT 1 FROM facts f WHERE f.account_id=m.account_id AND f.message_id=m.id AND f.kind='code') AND NOT EXISTS (
   SELECT 1 FROM (SELECT lower(substr(COALESCE(m.from_email,''), 1, instr(COALESCE(m.from_email,'') || '@', '@') - 1)) AS name)
   WHERE name LIKE '%notif%' OR name LIKE '%alert%' OR name LIKE 'mailer-daemon%' OR name LIKE 'postmaster%'
     OR name LIKE '%noreply%' OR name LIKE '%no-reply%' OR name LIKE '%no_reply%'
     OR name LIKE '%donotreply%' OR name LIKE '%do-not-reply%' OR name LIKE 'auto-confirm%')";

/// Whether the newest message of a conversation is still this one, and its
/// text is on this computer or can be fetched.
pub async fn has_text(
    state: &AppState,
    account: &str,
    thread: &str,
    message: &str,
) -> Result<bool, SiftError> {
    let mail = latest(state, account, thread, 1).await?;
    Ok(mail.last().is_some_and(|m| m.id == message && m.has_body))
}

/// Whether a conversation is with people, and its newest message by one: no
/// mailing list, notification or spam.
pub async fn is_from_people(db: &Db, account: &str, thread: &str) -> Result<bool, SiftError> {
    let (account, thread) = (account.to_string(), thread.to_string());
    db.read(move |c| {
        Ok(c.query_row(
            &format!(
                "SELECT EXISTS (SELECT 1 FROM threads t JOIN messages m ON m.account_id=t.account_id AND m.id=(
                   SELECT n.id FROM messages n WHERE n.account_id=t.account_id AND n.thread_id=t.id AND n.is_draft=0
                   ORDER BY n.internal_date DESC, n.id DESC LIMIT 1)
                 WHERE t.account_id=? AND t.id=? AND t.split='people' AND t.in_trash=0 AND t.in_spam=0 AND {BY_A_PERSON})"
            ),
            params![account, thread],
            |r| r.get(0),
        )?)
    })
    .await
    .map_err(db_error)
}

/// Unread inbox conversations with people, newest first.
pub async fn unread_from_people(
    db: &Db,
    accounts: &[String],
    limit: usize,
) -> Result<Vec<(String, String)>, SiftError> {
    if accounts.is_empty() {
        return Ok(vec![]);
    }
    let accounts = accounts.to_vec();
    db.read(move |c| {
        let holes = vec!["?"; accounts.len()].join(",");
        let mut s = c.prepare(&format!(
            "SELECT account_id, id FROM threads WHERE account_id IN ({holes}) AND in_inbox=1 AND in_trash=0 AND in_spam=0
               AND snoozed_until IS NULL AND unread_count>0 AND split='people'
             ORDER BY last_message_at DESC LIMIT {limit}"
        ))?;
        let rows = s.query_map(params_from_iter(accounts.iter()), |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
    .await
    .map_err(db_error)
}

#[cfg(test)]
pub(super) fn sample(id: &str, length: usize) -> Mail {
    Mail {
        id: id.into(),
        account_id: "a".into(),
        thread_id: "t".into(),
        at: 0,
        from: String::new(),
        from_name: String::new(),
        to: String::new(),
        to_name: String::new(),
        subject: String::new(),
        mine: false,
        text: "x".repeat(length),
        attachments: vec![],
        files: vec![],
        has_body: true,
    }
}

#[cfg(test)]
mod tests {
    use super::sample as mail;
    use super::*;

    #[test]
    fn a_long_conversation_keeps_its_start_and_its_end() {
        let ids = |m: &[Mail]| m.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
        let all = || {
            (1..=6)
                .map(|i| mail(&i.to_string(), 800))
                .collect::<Vec<_>>()
        };
        let (kept, omitted) = fit(all(), 100_000);
        assert_eq!((ids(&kept).join(""), omitted), ("123456".into(), 0));
        let (kept, omitted) = fit(all(), 4_000);
        assert_eq!((ids(&kept).join(""), omitted), ("1456".into(), 2));
        let (kept, omitted) = fit(vec![mail("1", 50), mail("2", 9_000)], 1_000);
        assert_eq!((ids(&kept).join(""), omitted), ("2".into(), 1));
        assert!(kept[0].text.len() < 1_100, "one huge message is cut");
        assert_eq!(fit(vec![], 10).1, 0);
    }
}
