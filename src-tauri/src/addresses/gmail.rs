//! Gmail's own list of addresses, for accounts that use "Sign in with Google".
//! `gmail.modify`, which Sift has anyway, is enough to read it. An app password
//! gives access to mail only; there Sift suggests what was sent from.

use super::same;
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use crate::provider::{Provider, SendAs};
use rusqlite::params;

/// Bring the list in line with Gmail's. Returns whether something changed.
pub async fn refresh(
    db: &Db,
    provider: &dyn Provider,
    account_id: &str,
) -> Result<bool, SiftError> {
    let account = db.accounts_get(account_id).await.map_err(super::db_error)?;
    if account.is_none_or(|a| a.auth_kind != "oauth") {
        return Ok(false);
    }
    adopt(db, account_id, provider.send_as_list().await?).await
}

/// A name or a signature the user wrote here stays.
pub(super) async fn adopt(
    db: &Db,
    account_id: &str,
    mut listed: Vec<SendAs>,
) -> Result<bool, SiftError> {
    let id = account_id.to_string();
    let changed = db.write_tx(move |tx| {
        let main: String =
            tx.query_row("SELECT email FROM accounts WHERE id=?", [&id], |r| r.get(0))?;
        listed.retain(|a| a.verified && !a.is_primary && !same(&a.email, &main));
        let mut changed = 0;
        for a in &listed {
            let name = a.display_name.as_deref().map(str::trim);
            changed += tx.execute(
                "INSERT INTO addresses (account_id, email, name, from_gmail, created_at)
                 VALUES (?,?,?,1,?)
                 ON CONFLICT(account_id, email) DO UPDATE SET from_gmail=1, gone=0
                   WHERE from_gmail=0 OR gone=1",
                params![
                    id,
                    a.email.trim().to_lowercase(),
                    name.filter(|n| !n.is_empty()),
                    now_ms()
                ],
            )?;
        }
        let known: Vec<String> = tx
            .prepare("SELECT email FROM addresses WHERE account_id=? AND gone=0")?
            .query_map([&id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for email in known {
            if !listed.iter().any(|a| same(&a.email, &email)) {
                changed += tx.execute(
                    "UPDATE addresses SET gone=1 WHERE account_id=? AND email=?",
                    params![id, email],
                )?;
            }
        }
        Ok(changed > 0)
    });
    changed.await.map_err(super::db_error)
}
