use super::{now_ms, Db};
use crate::dto::Account;
use anyhow::Result;
use rusqlite::params;

pub fn row_to_account(r: &rusqlite::Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get("id")?,
        provider: r.get("provider")?,
        email: r.get("email")?,
        display_name: r.get("display_name")?,
        avatar_url: r.get("avatar_url")?,
        color: r.get("color")?,
        auth_kind: r.get("auth_kind").unwrap_or_else(|_| "oauth".to_string()),
        granted_scope: r.get("granted_scope").unwrap_or(None),
        history_id: r.get("history_id")?,
        sync_state: r.get("sync_state")?,
        last_sync_at: r.get("last_sync_at")?,
        created_at: r.get("created_at")?,
        sort_order: r.get("sort_order")?,
        signature_html: r.get("signature_html")?,
        addresses: vec![],
    })
}

impl Db {
    pub async fn accounts_list(&self) -> Result<Vec<Account>> {
        self.read(|c| {
            let mut s = c.prepare("SELECT * FROM accounts ORDER BY sort_order, email")?;
            let mut rows = s
                .query_map([], row_to_account)?
                .collect::<Result<Vec<_>, _>>()?;
            for a in &mut rows {
                a.addresses = crate::addresses::of_account(c, &a.id)?;
            }
            Ok(rows)
        })
        .await
    }
    pub async fn accounts_insert(&self, a: &Account) -> Result<()> {
        let a = a.clone();
        self.write(move |c| {
      c.execute("INSERT OR REPLACE INTO accounts (id,provider,email,display_name,avatar_url,color,auth_kind,history_id,sync_state,last_sync_at,created_at,sort_order,signature_html,granted_scope) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![a.id,a.provider,a.email,a.display_name,a.avatar_url,a.color,a.auth_kind,a.history_id,a.sync_state,a.last_sync_at,a.created_at,a.sort_order,a.signature_html,a.granted_scope])?;
      Ok(())
    }).await
    }
    pub async fn accounts_get(&self, id: &str) -> Result<Option<Account>> {
        let id = id.to_string();
        self.read(move |c| {
            let mut s = c.prepare("SELECT * FROM accounts WHERE id=?")?;
            let mut rows = s.query_map(params![id], row_to_account)?;
            let mut account = rows.next().transpose()?;
            if let Some(a) = &mut account {
                a.addresses = crate::addresses::of_account(c, &a.id)?;
            }
            Ok(account)
        })
        .await
    }
    /// Lookup by normalized email so a repeated sign-in reuses the existing
    /// account identity instead of creating a parallel copy (P4.4).
    pub async fn accounts_find_by_email(&self, email: &str) -> Result<Option<Account>> {
        let email = email.trim().to_lowercase();
        self.read(move |c| {
            let mut s = c.prepare(
                "SELECT * FROM accounts WHERE lower(trim(email))=? ORDER BY created_at LIMIT 1",
            )?;
            let mut rows = s.query_map(params![email], row_to_account)?;
            Ok(rows.next().transpose()?)
        })
        .await
    }

    /// Remove an account and every row that belongs to it, in one transaction.
    /// The deletes are explicit rather than relying only on cascades so that
    /// tables without a foreign key to `accounts` (drafts, outbox, snoozes,
    /// sender preferences, contacts, sync log, rule applications) are covered
    /// too (P4.2).
    ///
    /// Returns the ids of the drafts that were removed, so the caller can
    /// delete the on-disk staging and raw caches for the account **after** the
    /// rows and operations are gone (P10.4). Deleting files first would leave a
    /// live row pointing at a missing file if the transaction failed.
    pub async fn accounts_remove(&self, id: &str) -> Result<Vec<String>> {
        let id = id.to_string();
        self.write_tx(move |c| {
            let draft_ids: Vec<String> = c
                .prepare("SELECT local_id FROM drafts WHERE account_id=?")?
                .query_map(params![id], |r| r.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            for (table, column) in [
                ("attachments", "account_id"),
                ("bodies", "account_id"),
                ("message_labels", "account_id"),
                ("messages", "account_id"),
                ("imap_uids", "account_id"),
                ("threads", "account_id"),
                ("labels", "account_id"),
                ("imap_folders", "account_id"),
                ("drafts", "account_id"),
                ("outbox_ops", "account_id"),
                ("snoozes", "account_id"),
                ("sender_prefs", "account_id"),
                ("contacts", "account_id"),
                ("sync_log", "account_id"),
                ("reminders", "account_id"),
                ("mail_rules", "account_id"),
                ("vip_senders", "account_id"),
                ("message_raw", "account_id"),
                ("rule_queue", "account_id"),
                ("notify_log", "account_id"),
                ("addresses", "account_id"),
            ] {
                c.execute(
                    &format!("DELETE FROM {table} WHERE {column}=?"),
                    params![id],
                )?;
            }
            // Rule applications carry no account foreign key: the table is
            // keyed by rule *and* account, and the rules are gone above.
            c.execute(
                "DELETE FROM rule_applications WHERE account_id=?",
                params![id],
            )?;
            // FTS is a virtual table: delete its rows by the account key too.
            c.execute(
                "DELETE FROM messages_fts WHERE rowid IN (SELECT id FROM fts_rows WHERE account_id=?)",
                params![id],
            )?;
            c.execute("DELETE FROM fts_rows WHERE account_id=?", params![id])?;
            crate::cleanup::forget_account(c, &id)?;
            c.execute("DELETE FROM accounts WHERE id=?", params![id])?;
            crate::faces::forget_unused(c)?;
            Ok(draft_ids)
        })
        .await
    }
    pub async fn accounts_update_meta(
        &self,
        id: &str,
        color: Option<String>,
        display_name: Option<String>,
        sig: Option<String>,
        order: Option<i64>,
    ) -> Result<()> {
        let (id, color, display_name, sig, order) =
            (id.to_string(), color, display_name, sig, order);
        self.write(move |c| {
            if let Some(v) = color {
                c.execute("UPDATE accounts SET color=? WHERE id=?", params![v, id])?;
            }
            if let Some(v) = display_name {
                c.execute(
                    "UPDATE accounts SET display_name=? WHERE id=?",
                    params![v, id],
                )?;
            }
            if let Some(v) = sig {
                c.execute(
                    "UPDATE accounts SET signature_html=? WHERE id=?",
                    params![v, id],
                )?;
            }
            if let Some(v) = order {
                c.execute(
                    "UPDATE accounts SET sort_order=? WHERE id=?",
                    params![v, id],
                )?;
            }
            Ok(())
        })
        .await
    }
    /// Record the scope the provider actually granted (P6.4). Written at
    /// sign-in and refreshed whenever a token is exchanged, so the deletion
    /// gate never relies on what Sift asked for.
    pub async fn accounts_set_scope(&self, id: &str, scope: Option<&str>) -> Result<()> {
        let (i, s) = (id.to_string(), scope.map(|s| s.to_string()));
        self.write(move |c| {
            if s.is_none() {
                return Ok(());
            }
            c.execute(
                "UPDATE accounts SET granted_scope=? WHERE id=?",
                params![s, i],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn accounts_set_auth_kind(&self, id: &str, kind: &str) -> Result<()> {
        let (i, k) = (id.to_string(), kind.to_string());
        self.write(move |c| {
            c.execute("UPDATE accounts SET auth_kind=? WHERE id=?", params![k, i])?;
            Ok(())
        })
        .await
    }
    pub async fn accounts_set_state(&self, id: &str, state: &str) -> Result<()> {
        let (id, state) = (id.to_string(), state.to_string());
        self.write(move |c| {
            c.execute(
                "UPDATE accounts SET sync_state=? WHERE id=?",
                params![state, id],
            )?;
            Ok(())
        })
        .await
    }
    pub async fn accounts_set_history(&self, id: &str, hid: &str, at: i64) -> Result<()> {
        let (id, hid) = (id.to_string(), hid.to_string());
        self.write(move |c| {
            c.execute(
                "UPDATE accounts SET history_id=?, last_sync_at=? WHERE id=?",
                params![hid, at, id],
            )?;
            Ok(())
        })
        .await
    }
    pub async fn new_account(
        &self,
        email: &str,
        name: Option<String>,
        avatar: Option<String>,
    ) -> Result<Account> {
        let a = Account {
            id: uuid::Uuid::now_v7().to_string(),
            provider: "gmail".into(),
            email: email.into(),
            display_name: name,
            avatar_url: avatar,
            color: "blue".into(),
            auth_kind: "oauth".into(),
            granted_scope: None,
            history_id: None,
            sync_state: "new".into(),
            last_sync_at: None,
            created_at: now_ms(),
            sort_order: 0,
            signature_html: None,
            addresses: vec![],
        };
        self.accounts_insert(&a).await?;
        Ok(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn p2_t07_remove_cascades() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let a = db.new_account("a@x.com", None, None).await.unwrap();
        let b = db.new_account("b@x.com", None, None).await.unwrap();
        db.write({
      let (aid, bid) = (a.id.clone(), b.id.clone());
      move |c| {
        c.execute("INSERT INTO labels (account_id,id,name,kind) VALUES (?,'INBOX','Inbox','system')", params![aid])?;
        c.execute("INSERT INTO labels (account_id,id,name,kind) VALUES (?,'INBOX','Inbox','system')", params![bid])?;
        c.execute("INSERT INTO threads (account_id,id,subject,last_message_at,first_message_at) VALUES (?, 't1','s',1,1)", params![aid])?;
        c.execute("INSERT INTO threads (account_id,id,subject,last_message_at,first_message_at) VALUES (?, 't1','s',1,1)", params![bid])?;
        Ok(())
      }
    }).await.unwrap();
        db.accounts_remove(&a.id).await.unwrap();
        let bid = b.id.clone();
        let n: i64 = db
            .read(move |c| -> anyhow::Result<i64> {
                Ok(c.query_row(
                    "SELECT count(*) FROM threads WHERE account_id=?",
                    params![bid],
                    |r| r.get(0),
                )?)
            })
            .await
            .unwrap_or(0);
        // b untouched
        let bthreads: i64 = db
            .read(move |c| {
                let x: i64 = c.query_row("SELECT count(*) FROM threads", [], |r| r.get(0))?;
                Ok(x)
            })
            .await
            .unwrap();
        assert_eq!(bthreads, 1);
        let _ = n;
    }
}
