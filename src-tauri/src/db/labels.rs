use super::Db;
use crate::dto::Label;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;

impl Db {
    pub async fn labels_upsert(&self, l: &Label) -> Result<()> {
        let l = l.clone();
        self.write(move |c| {
      c.execute("INSERT OR REPLACE INTO labels (account_id,id,name,kind,color_bg,color_fg,visible,unread_count,total_count,sort_order) VALUES (?,?,?,?,?,?,?,?,?,?)",
        params![l.account_id,l.id,l.name,l.kind,l.color_bg,l.color_fg,l.visible as i32,l.unread_count,l.total_count,l.sort_order])?;
      Ok(())
    }).await
    }
    pub async fn labels_list(&self, account_id: &str) -> Result<Vec<Label>> {
        let aid = account_id.to_string();
        self.read(move |c| {
            let mut s = c.prepare(
                "SELECT * FROM labels WHERE account_id=? ORDER BY kind DESC, sort_order, name",
            )?;
            let rows = s
                .query_map(params![aid], |r| {
                    Ok(Label {
                        account_id: r.get("account_id")?,
                        id: r.get("id")?,
                        name: r.get("name")?,
                        kind: r.get("kind")?,
                        color_bg: r.get("color_bg")?,
                        color_fg: r.get("color_fg")?,
                        visible: r.get::<_, i64>("visible")? != 0,
                        unread_count: r.get("unread_count")?,
                        total_count: r.get("total_count")?,
                        sort_order: r.get("sort_order")?,
                        ..Default::default()
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
    }
    /// The labels with how many conversations have each, and how many of those
    /// have something unread. Trash and Spam don't count. Drafts are counted
    /// one by one, as the Drafts view lists them: some are not in Gmail yet, and
    /// several can answer one conversation.
    pub async fn labels_with_counts(&self, account_id: &str) -> Result<Vec<Label>> {
        let mut labels = self.labels_list(account_id).await?;
        let account = account_id.to_string();
        let (counts, drafts): (HashMap<String, (i64, i64)>, i64) = self
            .read(move |c| {
                let drafts = c.query_row(
                    "SELECT count(*) FROM drafts WHERE account_id=? AND state<>?",
                    params![account, crate::dto::DRAFT_STATE_SENT],
                    |r| r.get(0),
                )?;
                let mut s = c.prepare(
                    "SELECT label_id, total, unread FROM label_counts WHERE account_id=?",
                )?;
                let rows = s.query_map([account], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
                Ok((rows.collect::<rusqlite::Result<_>>()?, drafts))
            })
            .await?;
        for l in &mut labels {
            (l.total_count, l.unread_count) = counts.get(&l.id).copied().unwrap_or_default();
            if l.id == "DRAFT" {
                (l.total_count, l.unread_count) = (drafts, 0);
            }
        }
        Ok(labels)
    }

    /// The provider-addressing id of a label by its display name.
    ///
    /// Symbolic references in a queued operation (`name:Sift/Snoozed`) are
    /// resolved through this at claim time, so an id is never invented: for
    /// Gmail it is the REST label id, for IMAP the account's folder-derived
    /// id. A label that has not been created yet resolves to `None`, and the
    /// caller waits for the `create_label` operation it depends on.
    pub async fn label_id_by_name(&self, account_id: &str, name: &str) -> Result<Option<String>> {
        let (a, n) = (account_id.to_string(), name.to_string());
        self.read(move |c| {
            Ok(c.query_row(
                "SELECT id FROM labels WHERE account_id=? AND name=? ORDER BY id LIMIT 1",
                params![a, n],
                |r| r.get::<_, String>(0),
            )
            .optional()?)
        })
        .await
    }

    /// Adopt the real provider id of a label that was created while offline.
    ///
    /// The placeholder row (a `sift-local:` id, never sent to a provider) is
    /// removed in the same write that stores the resolved label, and every
    /// local reference to it moves with it: message membership, the
    /// denormalized message flags and the thread aggregates. Without that
    /// rewrite a snoozed thread would keep a label id the provider has never
    /// heard of, and a wake could never remove it.
    pub async fn labels_adopt_created(&self, l: &Label) -> Result<()> {
        let l = l.clone();
        self.write_manual(move |c| {
            let tx = c.unchecked_transaction()?;
            let placeholders: Vec<String> = tx
                .prepare(
                    "SELECT id FROM labels WHERE account_id=? AND name=? AND id LIKE 'sift-local:%'",
                )?
                .query_map(params![l.account_id, l.name], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            for placeholder in &placeholders {
                // The messages that carried the placeholder, before the rows
                // are rewritten.
                let messages: Vec<(String, String)> = tx
                    .prepare(
                        "SELECT m.id, m.thread_id FROM messages m \
                         JOIN message_labels ml ON ml.message_id=m.id AND ml.label_id=?1 \
                         WHERE m.account_id=?2",
                    )?
                    .query_map(params![placeholder, l.account_id], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                tx.execute(
                    "DELETE FROM labels WHERE account_id=? AND id=?",
                    params![l.account_id, placeholder],
                )?;
                tx.execute(
                    "UPDATE message_labels SET label_id=?1 WHERE label_id=?2 \
                     AND message_id IN (SELECT id FROM messages WHERE account_id=?3)",
                    params![l.id, placeholder, l.account_id],
                )?;
                for (message_id, thread_id) in messages {
                    let labels: Vec<String> = tx
                        .prepare(
                            "SELECT label_id FROM message_labels WHERE account_id=? AND message_id=? \
                             ORDER BY label_id",
                        )?
                        .query_map(params![l.account_id, message_id], |r| r.get(0))?
                        .collect::<Result<Vec<_>, _>>()?;
                    tx.execute(
                        "UPDATE messages SET label_ids=? WHERE account_id=? AND id=?",
                        params![
                            serde_json::to_string(&labels)?,
                            l.account_id,
                            message_id
                        ],
                    )?;
                    crate::db::threads::recompute_thread_conn(&tx, &l.account_id, &thread_id)?;
                }
            }
            tx.execute("INSERT OR REPLACE INTO labels (account_id,id,name,kind,color_bg,color_fg,visible,unread_count,total_count,sort_order) VALUES (?,?,?,?,?,?,?,?,?,?)",
                params![l.account_id,l.id,l.name,l.kind,l.color_bg,l.color_fg,l.visible as i32,l.unread_count,l.total_count,l.sort_order])?;
            tx.commit()?;
            Ok(())
        })
        .await
    }

    /// Bring an IMAP account's user labels in line with the folders Gmail lists,
    /// as `(name, id)`.
    ///
    /// A label the messages have but Gmail does not list stays, and gets a row
    /// if it has none: it was hidden from IMAP, or it is about to be removed.
    /// Those are returned. The colour of a label is the user's and is kept.
    ///
    /// While a label change waits to reach Gmail the list there is out of date
    /// and nothing is touched.
    pub async fn imap_sync_labels(
        &self,
        account_id: &str,
        folders: &[(String, String)],
    ) -> Result<Vec<String>> {
        for (name, id) in folders {
            let known = self.label_id_by_name(account_id, name).await?;
            if known.is_some_and(|k| k.starts_with("sift-local:")) {
                self.labels_adopt_created(&Label {
                    account_id: account_id.into(),
                    id: id.clone(),
                    name: name.clone(),
                    kind: "user".into(),
                    visible: true,
                    sort_order: 200,
                    ..Default::default()
                })
                .await?;
            }
        }
        let (a, folders) = (account_id.to_string(), folders.to_vec());
        self.write_tx(move |c| {
            let waiting: bool = c.query_row(
                "SELECT EXISTS(SELECT 1 FROM outbox_ops WHERE account_id=? AND state IN ('pending','inflight') \
                   AND kind IN ('create_label','label_rename','label_delete'))",
                params![a],
                |r| r.get(0),
            )?;
            if waiting {
                return Ok(vec![]);
            }
            let mut put = c.prepare(
                "INSERT INTO labels (account_id,id,name,kind,sort_order) VALUES (?,?,?,'user',?) \
                 ON CONFLICT(account_id,id) DO UPDATE SET name=excluded.name, sort_order=excluded.sort_order",
            )?;
            for (i, (name, id)) in folders.iter().enumerate() {
                put.execute(params![a, id, name, 200 + i as i64])?;
            }
            // The labels messages have, one index lookup for each label.
            let used: Vec<String> = c
                .prepare(
                    "WITH RECURSIVE used(id) AS ( \
                       SELECT min(label_id) FROM message_labels WHERE account_id=?1 AND label_id>='imap:' \
                       UNION ALL \
                       SELECT (SELECT min(label_id) FROM message_labels WHERE account_id=?1 AND label_id>used.id) \
                       FROM used WHERE used.id<'imap;' \
                     ) SELECT id FROM used WHERE id<'imap;'",
                )?
                .query_map(params![a], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let listed: std::collections::HashSet<&str> =
                folders.iter().map(|(_, id)| id.as_str()).collect();
            let unlisted: Vec<String> = used
                .into_iter()
                .filter(|id| !listed.contains(id.as_str()))
                .collect();
            for id in &unlisted {
                c.execute(
                    "INSERT OR IGNORE INTO labels (account_id,id,name,kind,sort_order) VALUES (?,?,?,'user',900)",
                    params![a, id, crate::provider::imap::labels::name_of(id)],
                )?;
            }
            let rows: Vec<String> = c
                .prepare("SELECT id FROM labels WHERE account_id=? AND kind='user' AND id LIKE 'imap:%'")?
                .query_map(params![a], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in rows {
                if !listed.contains(id.as_str()) && !unlisted.contains(&id) {
                    c.execute(
                        "DELETE FROM labels WHERE account_id=? AND id=?",
                        params![a, id],
                    )?;
                }
            }
            Ok(unlisted)
        })
        .await
    }

    /// Whether a message has a label of an IMAP account that has no row yet.
    pub async fn imap_label_unknown(&self, account_id: &str) -> Result<bool> {
        let a = account_id.to_string();
        self.read(move |c| {
            Ok(c.query_row(
                "WITH RECURSIVE used(id) AS ( \
                   SELECT min(label_id) FROM message_labels WHERE account_id=?1 AND label_id>='imap:' \
                   UNION ALL \
                   SELECT (SELECT min(label_id) FROM message_labels WHERE account_id=?1 AND label_id>used.id) \
                   FROM used WHERE used.id<'imap;' \
                 ) SELECT EXISTS(SELECT 1 FROM used WHERE id<'imap;' \
                     AND NOT EXISTS (SELECT 1 FROM labels l WHERE l.account_id=?1 AND l.id=used.id))",
                params![a],
                |r| r.get(0),
            )?)
        })
        .await
    }

    /// The messages that have this label.
    pub async fn label_messages(&self, account_id: &str, label_id: &str) -> Result<Vec<String>> {
        let (a, l) = (account_id.to_string(), label_id.to_string());
        self.read(move |c| {
            let mut s = c.prepare(
                "SELECT message_id FROM message_labels WHERE account_id=? AND label_id=?",
            )?;
            let rows = s.query_map(params![a, l], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Create-or-adopt a local label row under a placeholder id. Returns the
    /// id other rows should reference until the remote create completes.
    pub async fn labels_ensure_local(&self, account_id: &str, name: &str) -> Result<String> {
        if let Some(id) = self.label_id_by_name(account_id, name).await? {
            return Ok(id);
        }
        let placeholder = format!("sift-local:{account_id}:{name}");
        let label = Label {
            account_id: account_id.to_string(),
            id: placeholder.clone(),
            name: name.to_string(),
            kind: "user".into(),
            color_bg: None,
            color_fg: None,
            visible: true,
            unread_count: 0,
            total_count: 0,
            sort_order: 200,
            ..Default::default()
        };
        self.labels_upsert(&label).await?;
        Ok(placeholder)
    }

    pub async fn labels_set_counts(
        &self,
        account_id: &str,
        label_id: &str,
        unread: i64,
        total: i64,
    ) -> Result<()> {
        let (a, b) = (account_id.to_string(), label_id.to_string());
        self.write(move |c| {
            c.execute(
                "UPDATE labels SET unread_count=?, total_count=? WHERE account_id=? AND id=?",
                params![unread, total, a, b],
            )?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use crate::db::Db;
    use crate::dto::Label;

    #[tokio::test]
    async fn the_drafts_number_is_what_the_drafts_view_lists() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let me = db.new_account("me@example.com", None, None).await.unwrap();
        db.labels_upsert(&Label {
            account_id: me.id.clone(),
            id: "DRAFT".into(),
            name: "DRAFT".into(),
            kind: "system".into(),
            ..Default::default()
        })
        .await
        .unwrap();
        // One that never reached Gmail, and the copy kept of one that was sent.
        for (id, state) in [("a", "editing"), ("b", "sent")] {
            let draft = serde_json::json!({ "localId": id, "accountId": me.id, "mode": "new", "state": state });
            let draft = serde_json::from_value(draft).unwrap();
            db.drafts_upsert(&draft, None).await.unwrap();
        }
        let listed = db
            .drafts_list(std::slice::from_ref(&me.id), None, 50)
            .await
            .unwrap();
        let labels = db.labels_with_counts(&me.id).await.unwrap();
        assert_eq!(listed.drafts.len(), 1);
        assert_eq!(labels[0].total_count, 1);
    }
}
