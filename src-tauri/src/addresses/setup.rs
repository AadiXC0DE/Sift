//! Addresses, names and signatures in the file with the user's setup.
//!
//! They belong to an account, so the file names it, and only that account gets
//! them: from another one Gmail would change the address. What is for an
//! account that isn't connected here waits until it is.

use super::{checked, db_error, make_default, put, same, Change};
use crate::db::Db;
use crate::dto::Account;
use crate::errors::SiftError;
use serde::{Deserialize, Serialize};

const WAITING: &str = "addressesWaiting";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Writer {
    account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    others: Vec<Other>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Other {
    email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// Missing: that of the main address. Empty: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    /// New mail is from this one.
    #[serde(default, rename = "default")]
    is_default: bool,
}

/// The same checks as for what is typed into the form.
fn check_one(
    email: &mut String,
    name: &mut Option<String>,
    signature: &mut Option<String>,
) -> Result<(), SiftError> {
    let c = checked(Change {
        email: email.clone(),
        name: name.take(),
        signature_html: signature.take(),
        ..Default::default()
    })?;
    (*email, *name, *signature) = (c.email, c.name, c.signature_html);
    Ok(())
}

pub fn check(mut writers: Vec<Writer>) -> Result<Vec<Writer>, SiftError> {
    for w in &mut writers {
        check_one(&mut w.account, &mut w.name, &mut w.signature)?;
        for o in &mut w.others {
            check_one(&mut o.email, &mut o.name, &mut o.signature)?;
        }
    }
    Ok(writers)
}

/// What there is to take along. An account with nothing but its own address is
/// left out, so the file doesn't name it.
pub async fn export(db: &Db) -> Result<Vec<Writer>, SiftError> {
    let accounts = db.accounts_list().await.map_err(db_error)?;
    let writer = |a: Account| Writer {
        account: a.email,
        name: a.display_name.filter(|n| !n.is_empty()),
        signature: a.signature_html.filter(|s| !s.is_empty()),
        others: (a.addresses.into_iter())
            .map(|o| Other {
                email: o.email,
                name: o.name,
                signature: o.signature_html,
                is_default: o.is_default,
            })
            .collect(),
    };
    Ok(accounts
        .into_iter()
        .map(writer)
        .filter(|w| w.signature.is_some() || !w.others.is_empty())
        .collect())
}

/// Take over what [`check`] let through. An address that is here and not in
/// the file stays.
pub async fn import(db: &Db, writers: Vec<Writer>) -> Result<(), SiftError> {
    let mut waiting = vec![];
    for writer in writers {
        let account = db.accounts_find_by_email(&writer.account).await;
        match account.map_err(db_error)? {
            Some(account) => take(db, &account.id, writer).await?,
            None => waiting.push(writer),
        }
    }
    match waiting.is_empty() {
        true => Ok(()),
        false => keep(db, &waiting).await,
    }
}

/// An account was connected, and a file may have had something for it.
pub async fn connected(db: &Db, account: &Account) -> Result<(), SiftError> {
    let stored = db.setting_get_raw(WAITING).await.map_err(db_error)?;
    let waiting: Vec<Writer> = stored
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    let (own, rest): (Vec<_>, Vec<_>) = waiting
        .into_iter()
        .partition(|w| same(&w.account, &account.email));
    if own.is_empty() {
        return Ok(());
    }
    for writer in own {
        take(db, &account.id, writer).await?;
    }
    keep(db, &rest).await
}

async fn keep(db: &Db, waiting: &[Writer]) -> Result<(), SiftError> {
    let json = serde_json::to_string(waiting).unwrap_or_default();
    db.setting_set_raw(WAITING, &json).await.map_err(db_error)
}

async fn take(db: &Db, account_id: &str, writer: Writer) -> Result<(), SiftError> {
    let id = account_id.to_string();
    let done = db.write_tx(move |tx| {
        tx.execute(
            "UPDATE accounts SET display_name=COALESCE(?2, display_name),
               signature_html=COALESCE(?3, signature_html) WHERE id=?1",
            rusqlite::params![id, writer.name, writer.signature],
        )?;
        for other in writer.others {
            if same(&other.email, &writer.account) {
                continue;
            }
            let change = Change {
                email: other.email,
                name: other.name,
                signature_html: other.signature,
                ..Default::default()
            };
            put(tx, &id, &change)?;
            if other.is_default {
                make_default(tx, &id, &change.email)?;
            }
        }
        Ok(())
    });
    done.await.map_err(db_error)
}
