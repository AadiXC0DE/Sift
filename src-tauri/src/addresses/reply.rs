//! The address an answer goes out from: the one the message came to.

use super::same;
use crate::db::Db;
use crate::dto::{Account, Address, MessageMeta};
use crate::errors::SiftError;
use rusqlite::params;
use std::collections::HashMap;

/// Header fields that say where a message was delivered. Gmail writes the last
/// one when it forwards mail from another mailbox.
const DELIVERED: [&str; 4] = [
    "delivered-to",
    "x-original-to",
    "x-forwarded-to",
    "x-forwarded-for",
];
/// More than a real message has.
const MOST: usize = 12;

/// Whether a message can have several fields of this name that all count, such
/// as one for each mailbox it was forwarded through.
pub fn adds_up(field: &str) -> bool {
    DELIVERED.contains(&field)
}

/// One field after another of the same name.
pub fn joined(earlier: Option<String>, value: String) -> String {
    match earlier {
        Some(earlier) => format!("{earlier}, {value}"),
        None => value,
    }
}

/// The addresses in those fields, in lower case and one space apart.
pub fn delivered_to(fields: &HashMap<String, String>) -> Option<String> {
    let mut found: Vec<String> = vec![];
    for name in DELIVERED {
        let value = fields.get(name).map(String::as_str).unwrap_or_default();
        for word in value.split([' ', '\t', ',', ';', '<', '>']) {
            let word = word.trim().to_lowercase();
            if word.contains('@') && !found.contains(&word) && found.len() < MOST {
                found.push(word);
            }
        }
    }
    (!found.is_empty()).then(|| found.join(" "))
}

/// How a message came.
struct Came<'a> {
    from: &'a str,
    to: &'a [Address],
    cc: &'a [Address],
    sent_by_me: bool,
    delivered: Option<&'a str>,
}

/// Which of the account's addresses answers this message.
///
/// An address in To or Cc counts first, then where it was delivered. That the
/// main address is among those says nothing: all of the account's mail ends up
/// there. Without any of them it is the address for new mail.
fn answers(account: &Account, m: &Came<'_>) -> String {
    let own = |email: &str| {
        let known = account.is_own(email);
        known.then(|| account.identity(Some(email)).email)
    };
    let named = match m.sent_by_me {
        true => own(m.from),
        false => m.to.iter().chain(m.cc).find_map(|a| own(&a.e)),
    };
    let mut places = m.delivered.unwrap_or_default().split(' ');
    named
        .or_else(|| places.find_map(|a| own(a).filter(|a| !same(a, &account.email))))
        .unwrap_or_else(|| account.writes_from().to_string())
}

/// Say on each message of a conversation what an answer to it goes out from.
/// Nothing is said where there is only one address.
pub async fn mark(
    db: &Db,
    account_id: &str,
    thread_id: &str,
    messages: &mut [MessageMeta],
) -> Result<(), SiftError> {
    let account = db.accounts_get(account_id).await.map_err(super::db_error)?;
    let Some(account) = account.filter(|a| !a.addresses.is_empty()) else {
        return Ok(());
    };
    let (a, t) = (account_id.to_string(), thread_id.to_string());
    let delivered: HashMap<String, String> = db
        .read(move |c| {
            let mut s = c.prepare_cached(
                "SELECT id, delivered_to FROM messages
                 WHERE account_id=? AND thread_id=? AND delivered_to IS NOT NULL",
            )?;
            let rows = s.query_map(params![a, t], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
        .map_err(super::db_error)?;
    for m in messages {
        let came = Came {
            from: &m.from.e,
            to: &m.to,
            cc: &m.cc,
            sent_by_me: m.is_sent_by_me,
            delivered: delivered.get(&m.id).map(String::as_str),
        };
        m.reply_from = Some(answers(&account, &came));
    }
    Ok(())
}

/// The same for one message, for a reply that is written without the reader.
pub async fn of_message(db: &Db, account: &Account, message_id: &str) -> Result<String, SiftError> {
    let (account, id) = (account.clone(), message_id.to_string());
    let found = db.read(move |c| {
        let people = |json: String| serde_json::from_str::<Vec<Address>>(&json).unwrap_or_default();
        Ok(c.query_row(
            "SELECT to_json, cc_json, COALESCE(from_email,''), is_sent_by_me, delivered_to
             FROM messages WHERE account_id=? AND id=?",
            params![account.id, id],
            |r| {
                let delivered: Option<String> = r.get(4)?;
                let came = Came {
                    from: &r.get::<_, String>(2)?,
                    to: &people(r.get(0)?),
                    cc: &people(r.get(1)?),
                    sent_by_me: r.get(3)?,
                    delivered: delivered.as_deref(),
                };
                Ok(answers(&account, &came))
            },
        )?)
    });
    found.await.map_err(super::db_error)
}
