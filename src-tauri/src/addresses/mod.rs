//! The addresses a user writes from: the one of the account, and others Gmail
//! lets it send as, each with a name and a signature.
//!
//! * `mod.rs` keeps the list and says which address a message may leave from.
//! * [`reply`] finds the address an answer goes out from.
//! * [`gmail`] reads Gmail's own list, where "Sign in with Google" allows it.
//! * [`sent`] looks at the copy in Sent: Gmail puts the main address in place
//!   of one it doesn't know, and says nothing.
//! * [`setup`] is the part in the file with the user's setup.
//!
//! A message never leaves from another address than the one that was shown.
//! What Gmail would change is refused, with what to do.

use crate::db::{now_ms, Db};
use crate::dto::{Account, Draft};
use crate::errors::SiftError;
use crate::outgoing::Identity;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub mod gmail;
pub mod reply;
pub mod sent;
pub mod setup;

/// Far more than a name or a signature needs.
const LONGEST_NAME: usize = 100;
const LONGEST_SIGNATURE: usize = 20_000;
/// Addresses offered at once, and how long ago they may have been used last.
const SUGGESTED: usize = 3;
const USED_WITHIN_MS: i64 = 365 * 86_400_000;

/// One of the other addresses of an account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnAddress {
    pub email: String,
    /// `None` is the name of the account.
    pub name: Option<String>,
    /// `None` is the signature of the main address, empty is none.
    pub signature_html: Option<String>,
    /// New mail is from this one.
    pub is_default: bool,
    /// Gmail used to list it and doesn't any more.
    pub gone: bool,
    /// What Gmail put in its place, when it did.
    pub sent_as: Option<String>,
    /// The user has heard of that.
    pub told: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    pub email: String,
    pub name: Option<String>,
}

/// What the form in Settings says about one address.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub email: String,
    pub name: Option<String>,
    pub signature_html: Option<String>,
    #[serde(default)]
    pub is_default: bool,
    /// It is not in the list yet.
    #[serde(default)]
    pub is_new: bool,
}

fn db_error(e: anyhow::Error) -> SiftError {
    match e.downcast::<SiftError>() {
        Ok(refused) => refused,
        Err(e) => SiftError::app("db", e.to_string(), false),
    }
}

fn refuse(message: impl Into<String>) -> SiftError {
    SiftError::app("address", message, false)
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The other addresses of an account, in the order they were added.
pub(crate) fn of_account(c: &Connection, account: &str) -> Result<Vec<OwnAddress>> {
    let mut s = c.prepare_cached(
        "SELECT email, name, signature_html, is_default, gone, sent_as, told FROM addresses
         WHERE account_id=? AND dismissed=0 ORDER BY created_at, rowid",
    )?;
    let rows = s.query_map([account], |r| {
        Ok(OwnAddress {
            email: r.get(0)?,
            name: r.get(1)?,
            signature_html: r.get(2)?,
            is_default: r.get(3)?,
            gone: r.get(4)?,
            sent_as: r.get(5)?,
            told: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Every address that is the user, in lower case.
pub(crate) fn all_own(c: &Connection) -> Result<HashSet<String>> {
    let mut s = c.prepare_cached("SELECT email FROM own_addresses")?;
    let rows = s.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Whether a draft of this account may keep `from`. One that was taken out
/// since may: its text must not be lost, and sending it is refused.
pub(crate) fn belongs(c: &Connection, account: &str, from: &str) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM accounts WHERE id=?1 AND lower(trim(email))=lower(?2))
           OR EXISTS(SELECT 1 FROM addresses WHERE account_id=?1 AND email=?2)",
        params![account, from.trim()],
        |r| r.get(0),
    )?)
}

/// The account that writes from this address: the one whose main address it
/// is, or else one that may also use it.
pub(crate) fn account_writing_as(c: &Connection, from: &str) -> Result<Option<String>> {
    Ok(c.query_row(
        "SELECT id FROM (
           SELECT id, 0 AS other FROM accounts WHERE lower(trim(email))=lower(?1)
           UNION ALL SELECT account_id, 1 FROM addresses WHERE email=?1 AND dismissed=0
         ) ORDER BY other LIMIT 1",
        [from.trim()],
        |r| r.get(0),
    )
    .optional()?)
}

impl Account {
    /// Name and address, as recipients see them. An address that is not in the
    /// list goes by the name of the account.
    pub fn identity(&self, from: Option<&str>) -> Identity {
        let from = from.map(str::trim).filter(|f| !f.is_empty());
        let other = from.and_then(|f| self.addresses.iter().find(|a| same(&a.email, f)));
        let said = |name: &Option<String>| name.clone().filter(|n| !n.trim().is_empty());
        let email = match (from, other) {
            (_, Some(other)) => &other.email,
            (Some(from), None) if !same(from, &self.email) => from,
            _ => &self.email,
        };
        Identity {
            email: email.to_string(),
            display_name: other
                .and_then(|a| said(&a.name))
                .or_else(|| said(&self.display_name)),
        }
    }

    /// The address new mail is from.
    pub fn writes_from(&self) -> &str {
        let chosen = self.addresses.iter().find(|a| a.is_default);
        chosen.map_or(&self.email, |a| &a.email)
    }

    pub fn is_own(&self, email: &str) -> bool {
        same(&self.email, email) || self.addresses.iter().any(|a| same(&a.email, email))
    }
}

/// What a draft leaves as, or why it can't.
pub async fn identity_for(db: &Db, draft: &Draft) -> Result<Identity, SiftError> {
    let account = db.accounts_get(&draft.account_id).await.map_err(db_error)?;
    let account = account.ok_or_else(|| SiftError::NotFound("account".into()))?;
    let identity = account.identity(draft.from_email.as_deref());
    if !account.is_own(&identity.email) {
        return Err(SiftError::app(
            "from_not_authorized",
            format!(
                "{} isn’t one of your addresses in Sift. Choose another one in From.",
                identity.email
            ),
            false,
        ));
    }
    check(db, &account.id, &identity.email).await?;
    Ok(identity)
}

/// Whether Gmail lets the account write from this address, as far as that is
/// known. Asked when a message is queued and again when it leaves, which can
/// be days later.
pub async fn check(db: &Db, account: &str, from: &str) -> Result<(), SiftError> {
    let (id, email) = (account.to_string(), from.trim().to_string());
    let known = db.read(move |c| {
        Ok(c.query_row(
            "SELECT gone, sent_as FROM addresses WHERE account_id=? AND email=?",
            params![id, email],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .optional()?)
    });
    let why = match known.await.map_err(db_error)? {
        Some((true, _)) => {
            format!("Not sent: Gmail doesn’t let you write from {from} any more. Choose another address in From.")
        }
        Some((_, Some(sent_as))) => format!(
            "Not sent: Gmail would change {from} to {sent_as}. Add {from} in Gmail under Settings, Accounts, Send mail as. Then choose “Try again” in Sift under Settings, Accounts."
        ),
        _ => return Ok(()),
    };
    Err(SiftError::app("from_changed", why, false))
}

/// A signature holds text, links and lists. Everything else is left out, also
/// what a file with somebody's setup brings along.
fn clean_signature(html: &str) -> String {
    let tags = [
        "p",
        "br",
        "div",
        "a",
        "b",
        "strong",
        "i",
        "em",
        "u",
        "s",
        "ul",
        "ol",
        "li",
        "blockquote",
        "code",
    ];
    let clean = ammonia::Builder::default()
        .tags(tags.into())
        .generic_attributes(HashSet::new())
        .tag_attributes([("a", HashSet::from(["href"]))].into())
        .url_schemes(HashSet::from(["http", "https", "mailto", "tel"]))
        .link_rel(None)
        .clean(html)
        .to_string();
    match crate::render::text::html_to_text(&clean).trim() {
        "" => String::new(),
        _ => clean,
    }
}

/// What was typed, in the form it is stored in.
fn checked(change: Change) -> Result<Change, SiftError> {
    let name = change.name.map(|n| n.trim().to_string());
    let name = name.filter(|n| !n.is_empty());
    let address = crate::dto::Address {
        n: name.clone(),
        e: change.email,
        me: None,
    };
    let mailbox = crate::outgoing::parse_mailbox("From", &address)
        .ok()
        .filter(|m| m.email.rsplit('@').next().is_some_and(|d| d.contains('.')))
        .ok_or_else(|| refuse("This isn’t an email address. Look for a typo."))?;
    if (name.as_ref()).is_some_and(|n| n.chars().count() > LONGEST_NAME) {
        return Err(refuse("This name is too long."));
    }
    let signature_html = change.signature_html.map(|s| clean_signature(&s));
    if (signature_html.as_ref()).is_some_and(|s| s.len() > LONGEST_SIGNATURE) {
        return Err(refuse("This signature is too long."));
    }
    Ok(Change {
        email: mailbox.email.to_lowercase(),
        name,
        signature_html,
        ..change
    })
}

/// Store what the form says, for the main address or another one.
pub async fn save(db: &Db, account_id: &str, change: Change) -> Result<(), SiftError> {
    let change = checked(change)?;
    let id = account_id.to_string();
    let stored = db.write_tx(move |tx| {
        let main: Option<String> = tx
            .query_row("SELECT email FROM accounts WHERE id=?", [&id], |r| r.get(0))
            .optional()?;
        let main = main.ok_or_else(|| SiftError::NotFound("account".into()))?;
        let is_main = same(&main, &change.email);
        if change.is_new {
            may_add(tx, &id, is_main, &change.email)?;
        }
        if is_main {
            let signature = change.signature_html.as_ref().filter(|s| !s.is_empty());
            tx.execute(
                "UPDATE accounts SET display_name=?, signature_html=? WHERE id=?",
                params![change.name, signature, id],
            )?;
        } else {
            put(tx, &id, &change)?;
        }
        if change.is_default {
            make_default(tx, &id, &change.email)?;
        }
        Ok(())
    });
    stored.await.map_err(db_error)
}

fn may_add(tx: &Connection, account: &str, is_main: bool, email: &str) -> Result<()> {
    let yes = |sql: &str| tx.query_row(sql, params![account, email], |r| r.get::<_, bool>(0));
    if is_main
        || yes(
            "SELECT EXISTS(SELECT 1 FROM addresses WHERE account_id=? AND email=? AND dismissed=0)",
        )?
    {
        return Err(refuse(format!("{email} is in the list already.")).into());
    }
    if yes("SELECT EXISTS(SELECT 1 FROM accounts WHERE id<>? AND lower(trim(email))=lower(?))")? {
        let why = format!("{email} is an account of its own in Sift, so From has it already.");
        return Err(refuse(why).into());
    }
    Ok(())
}

/// Write one address down, new or not. What is known about how Gmail treats it
/// stays, except for one that is added again: that is another try.
fn put(tx: &Connection, account: &str, change: &Change) -> Result<()> {
    tx.execute(
        "INSERT INTO addresses (account_id, email, name, signature_html, created_at) VALUES (?1,?2,?3,?4,?5)
         ON CONFLICT(account_id, email) DO UPDATE SET
           name=excluded.name, signature_html=excluded.signature_html,
           created_at=CASE WHEN dismissed THEN excluded.created_at ELSE created_at END,
           sent_as=CASE WHEN dismissed THEN NULL ELSE sent_as END, dismissed=0",
        params![account, change.email, change.name, change.signature_html, now_ms()],
    )?;
    Ok(())
}

/// The main address is the default when none of the others is.
fn make_default(tx: &Connection, account: &str, email: &str) -> Result<()> {
    tx.execute(
        "UPDATE addresses SET is_default=(email=?2) WHERE account_id=?1",
        params![account, email],
    )?;
    Ok(())
}

/// Take an address out, or say that a suggested one isn't wanted. What is
/// scheduled from it still leaves from it: that is what the user agreed to.
pub async fn remove(db: &Db, account_id: &str, email: &str) -> Result<(), SiftError> {
    let (id, email) = (account_id.to_string(), email.trim().to_string());
    let removed = db.write(move |c| {
        c.execute(
            "INSERT INTO addresses (account_id, email, dismissed, created_at) VALUES (?1,?2,1,?3)
             ON CONFLICT(account_id, email) DO UPDATE SET dismissed=1, is_default=0, name=NULL,
               signature_html=NULL",
            params![id, email, now_ms()],
        )?;
        Ok(())
    });
    removed.await.map_err(db_error)
}

/// Messages that wait for their time and leave from this address.
pub async fn scheduled(db: &Db, account_id: &str, email: &str) -> Result<i64, SiftError> {
    let (id, email) = (account_id.to_string(), email.trim().to_string());
    let count = db.read(move |c| {
        Ok(c.query_row(
            "SELECT count(*) FROM outbox_ops WHERE account_id=? AND kind='send' AND state='pending'
               AND lower(json_extract(payload,'$.from'))=lower(?)",
            params![id, email],
            |r| r.get(0),
        )?)
    });
    count.await.map_err(db_error)
}

/// Addresses that could be in the list: with an app password those the user has
/// sent from, and otherwise those of Gmail's list that were taken out.
pub async fn suggestions(db: &Db, account_id: &str) -> Result<Vec<Suggestion>, SiftError> {
    let id = account_id.to_string();
    let found = db.read(move |c| {
        let mut s = c.prepare(&format!(
            "SELECT email, name FROM addresses
             WHERE account_id=?1 AND from_gmail=1 AND dismissed=1 AND gone=0
             UNION ALL
             SELECT email, name FROM (
               SELECT lower(m.from_email) AS email, m.from_name AS name, max(m.internal_date)
               FROM messages m JOIN accounts a ON a.id=m.account_id AND a.auth_kind<>'oauth'
               WHERE m.account_id=?1 AND m.is_sent_by_me=1 AND m.is_draft=0
                 AND m.internal_date>?2 AND m.from_email LIKE '%_@_%'
               GROUP BY lower(m.from_email) ORDER BY count(*) DESC
             ) WHERE email NOT IN (SELECT email FROM own_addresses)
                 AND email NOT IN (SELECT lower(email) FROM addresses WHERE account_id=?1)
             LIMIT {SUGGESTED}"
        ))?;
        let rows = s.query_map(params![id, now_ms() - USED_WITHIN_MS], |r| {
            Ok(Suggestion {
                email: r.get(0)?,
                name: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    });
    found.await.map_err(db_error)
}

/// The user has put it right in Gmail. The next message shows whether it is.
pub async fn try_again(db: &Db, account_id: &str, email: &str) -> Result<(), SiftError> {
    set(db, account_id, email, "sent_as=NULL, told=0").await
}

/// The user has read that Gmail changed the address.
pub async fn told(db: &Db, account_id: &str, email: &str) -> Result<(), SiftError> {
    set(db, account_id, email, "told=1").await
}

async fn set(db: &Db, account: &str, email: &str, what: &'static str) -> Result<(), SiftError> {
    let (id, email) = (account.to_string(), email.trim().to_string());
    let done = db.write(move |c| {
        c.execute(
            &format!("UPDATE addresses SET {what} WHERE account_id=? AND email=?"),
            params![id, email],
        )?;
        Ok(())
    });
    done.await.map_err(db_error)
}

#[cfg(test)]
mod tests;
