use super::Db;
use crate::dto::{Address, ThreadRow, ThreadsPage, ThreadsQuery, View};
use crate::errors::SiftError;
use crate::search::cursor::{self, Cursor, SortKind};
use anyhow::Result;
use rusqlite::params;

/// One `threads` row as the UI sees it. Shared by the list query, the search
/// hydration and the single-row lookup so all three can never disagree.
pub(crate) fn thread_row_from(r: &rusqlite::Row<'_>) -> rusqlite::Result<ThreadRow> {
    let label_ids: Vec<String> =
        serde_json::from_str(&r.get::<_, String>("label_ids")?).unwrap_or_default();
    let participants: Vec<Address> =
        serde_json::from_str(&r.get::<_, String>("participants")?).unwrap_or_default();
    Ok(ThreadRow {
        account_id: r.get("account_id")?,
        id: r.get("id")?,
        subject: r.get("subject")?,
        snippet: r.get("snippet")?,
        participants,
        last_message_at: r.get("last_message_at")?,
        message_count: r.get("message_count")?,
        unread_count: r.get("unread_count")?,
        is_starred: r.get::<_, i64>("is_starred")? != 0,
        has_attachments: r.get::<_, i64>("has_attachments")? != 0,
        label_ids,
        snoozed_until: r.get("snoozed_until")?,
        // Absent from queries that do not join it: a reminder is an
        // indicator, never a column a caller must supply.
        reminder_at: r.get("reminder_at").unwrap_or(None),
        matched_file: None,
        // The same goes for what was prepared.
        line: r.get("prepared_line").unwrap_or(None),
        waiting: r
            .get("prepared_waiting")
            .unwrap_or(false)
            .then_some(crate::dto::Waiting::You),
        server_only: false,
        face: None,
    })
}

/// Recompute one thread's aggregate row on an existing connection/transaction,
/// so a partial-sync batch can write its messages and their thread rows in one
/// commit (P4.5).
pub(crate) fn recompute_thread_conn(c: &rusqlite::Connection, a: &str, t: &str) -> Result<()> {
    // A draft in a conversation is not one of its messages: nobody has sent it.
    // It counts only where there is nothing else.
    let is_draft_only: bool = c.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM messages WHERE account_id=? AND thread_id=? AND is_draft=0)",
        params![a, t],
        |r| r.get(0),
    )?;
    let counted = if is_draft_only { "" } else { " AND is_draft=0" };
    // One row scan: this is the hot path of every sync.
    let (mc, uc, starred, has_att, min_d, max_d, all_mine): (i64, i64, i64, i64, i64, i64, bool) =
        c.query_row(
            &format!(
                "SELECT count(*), COALESCE(SUM(is_unread),0), COALESCE(MAX(is_starred),0), \
                   COALESCE(MAX(has_attachments),0), COALESCE(MIN(internal_date),0), \
                   COALESCE(MAX(internal_date),0), COALESCE(MIN(is_sent_by_me),0) \
                 FROM messages WHERE account_id=? AND thread_id=?{counted}"
            ),
            params![a, t],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )?;
    if mc == 0 {
        c.execute(
            "DELETE FROM threads WHERE account_id=? AND id=?",
            params![a, t],
        )?;
        return Ok(());
    }
    let in_inbox: i64 = c.query_row("SELECT EXISTS(SELECT 1 FROM messages m JOIN message_labels ml ON ml.account_id=m.account_id AND ml.message_id=m.id WHERE m.account_id=? AND m.thread_id=? AND ml.label_id='INBOX')", params![a,t], |r| r.get(0))?;
    let all_trash: i64 = c.query_row("SELECT CASE WHEN EXISTS(SELECT 1 FROM messages m LEFT JOIN message_labels ml ON ml.account_id=m.account_id AND ml.message_id=m.id AND ml.label_id='TRASH' WHERE m.account_id=? AND m.thread_id=? AND ml.label_id IS NULL) THEN 0 ELSE 1 END", params![a,t], |r| r.get(0))?;
    let all_spam: i64 = c.query_row("SELECT CASE WHEN EXISTS(SELECT 1 FROM messages m LEFT JOIN message_labels ml ON ml.account_id=m.account_id AND ml.message_id=m.id AND ml.label_id='SPAM' WHERE m.account_id=? AND m.thread_id=? AND ml.label_id IS NULL) THEN 0 ELSE 1 END", params![a,t], |r| r.get(0))?;
    let subject: String = c.query_row("SELECT subject FROM messages WHERE account_id=? AND thread_id=? AND subject<>'' ORDER BY internal_date LIMIT 1", params![a,t], |r| r.get(0)).unwrap_or_default();
    let snippet: String = c.query_row(&format!("SELECT snippet FROM messages WHERE account_id=? AND thread_id=?{counted} ORDER BY internal_date DESC LIMIT 1"), params![a,t], |r| r.get(0)).unwrap_or_default();
    // Who takes part, in date order: who wrote, and who was written to where
    // nobody else has written. A list of sent mail names the recipients.
    const MOST: usize = 6;
    let mut parts: Vec<Address> = vec![];
    let mut add = |person: Address| {
        let known = parts.iter().any(|p| p.e.eq_ignore_ascii_case(&person.e));
        if parts.len() < MOST && !person.e.is_empty() && !known {
            parts.push(person);
        }
    };
    let mut recipients: Vec<Address> = vec![];
    let mut ps = c.prepare(&format!(
        "SELECT from_name, from_email, CASE WHEN ?3 THEN to_json END FROM messages \
         WHERE account_id=?1 AND thread_id=?2{counted} ORDER BY internal_date"
    ))?;
    let rows = ps.query_map(params![a, t, all_mine], |r| {
        let from = Address {
            n: r.get(0)?,
            e: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            me: None,
        };
        Ok((from, r.get::<_, Option<String>>(2)?))
    })?;
    for row in rows {
        let (from, to) = row?;
        add(from);
        if let Some(to) = to.filter(|_| recipients.len() < MOST) {
            recipients.extend(serde_json::from_str::<Vec<Address>>(&to).unwrap_or_default());
        }
    }
    recipients.into_iter().for_each(&mut add);
    let parts_json = serde_json::to_string(&parts)?;
    // union labels
    let mut ls = c.prepare("SELECT DISTINCT label_id FROM message_labels WHERE account_id=? AND message_id IN (SELECT id FROM messages WHERE account_id=? AND thread_id=?)")?;
    let labels: Vec<String> = ls
        .query_map(params![a, a, t], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let labels_json = serde_json::to_string(&labels)?;
    c.execute("INSERT INTO threads (account_id,id,subject,snippet,last_message_at,first_message_at,message_count,unread_count,is_starred,has_attachments,participants,label_ids,in_inbox,in_trash,in_spam,is_draft_only) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
        ON CONFLICT(account_id,id) DO UPDATE SET subject=excluded.subject, snippet=excluded.snippet, last_message_at=excluded.last_message_at, first_message_at=excluded.first_message_at, message_count=excluded.message_count, unread_count=excluded.unread_count, is_starred=excluded.is_starred, has_attachments=excluded.has_attachments, participants=excluded.participants, label_ids=excluded.label_ids, in_inbox=excluded.in_inbox, in_trash=excluded.in_trash, in_spam=excluded.in_spam, is_draft_only=excluded.is_draft_only",
        params![a,t,subject,snippet,max_d,min_d,mc,uc,starred,has_att,parts_json,labels_json,in_inbox,all_trash,all_spam,is_draft_only])?;
    c.execute(
        "UPDATE threads SET split=(SELECT v.split FROM thread_splits v WHERE v.account_id=?1 AND v.thread_id=?2)
         WHERE account_id=?1 AND id=?2",
        params![a, t],
    )?;
    Ok(())
}

/// Work out again who sent mail went to, and leave drafts out of what a
/// conversation says about itself. Once, for a mailbox from before 2.2.2.
pub(crate) fn summarize_sent_again(c: &rusqlite::Connection) -> Result<()> {
    let threads: Vec<(String, String)> = c
        .prepare(
            "SELECT DISTINCT account_id, thread_id FROM messages WHERE is_sent_by_me=1 OR is_draft=1",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let tx = c.unchecked_transaction()?;
    for (account, thread) in &threads {
        recompute_thread_conn(&tx, account, thread)?;
    }
    tx.commit()?;
    Ok(())
}

/// Stable tag for one view, used in the cursor scope fingerprint.
fn view_tag(view: &View) -> String {
    match view {
        View::Inbox => "inbox".into(),
        View::Starred => "starred".into(),
        View::Snoozed => "snoozed".into(),
        View::Sent => "sent".into(),
        View::Drafts => "drafts".into(),
        View::Archive => "archive".into(),
        View::Spam => "spam".into(),
        View::Trash => "trash".into(),
        View::AllMail => "all_mail".into(),
        View::Label { label_id } => format!("label:{label_id}"),
        View::Search { .. } => "search".into(),
    }
}

/// `(sort kind, scope fingerprint, query fingerprint)` for a list request.
/// The cursor is only valid for exactly this triple.
pub fn page_identity(view: &View, account_ids: &[String]) -> (SortKind, String, String) {
    match view {
        View::Snoozed => (
            SortKind::Snoozed,
            cursor::scope_key(&view_tag(view), account_ids),
            String::new(),
        ),
        View::Search { q } => (
            SortKind::Search,
            cursor::scope_key(&view_tag(view), account_ids),
            crate::search::query::parse(q).fingerprint(),
        ),
        other => (
            SortKind::Default,
            cursor::scope_key(&view_tag(other), account_ids),
            String::new(),
        ),
    }
}

impl Db {
    pub async fn recompute_thread(&self, account_id: &str, thread_id: &str) -> Result<()> {
        let (a, t) = (account_id.to_string(), thread_id.to_string());
        self.write(move |c| recompute_thread_conn(c, &a, &t)).await
    }

    fn view_where(view: &View) -> (&'static str, Vec<String>) {
        match view {
      View::Inbox => ("t.in_inbox=1 AND t.in_trash=0 AND t.in_spam=0 AND t.snoozed_until IS NULL", vec![]),
      View::Starred => ("t.is_starred=1 AND t.in_trash=0 AND t.in_spam=0", vec![]),
      View::Snoozed => ("t.snoozed_until IS NOT NULL", vec![]),
      // Sent/Drafts read the thread's label union (kept by `recompute_thread`)
      // instead of joining messages per row: the same membership ("at least
      // one message carries SENT/DRAFT") without a correlated EXISTS over two
      // tables for every scanned thread, which is what made Sent crawl on
      // large mailboxes.
      View::Sent => ("EXISTS (SELECT 1 FROM json_each(t.label_ids) WHERE value='SENT')", vec![]),
      View::Drafts => ("EXISTS (SELECT 1 FROM json_each(t.label_ids) WHERE value='DRAFT')", vec![]),
      View::Archive => ("t.in_inbox=0 AND t.in_trash=0 AND t.in_spam=0 AND t.is_draft_only=0", vec![]),
      // P3.6: All Mail is message-level membership - a thread appears when at
      // least one of its messages carries neither TRASH nor SPAM. It is NOT
      // the unified account scope: `accountIds` still filters rows.
      View::AllMail => ("EXISTS (SELECT 1 FROM messages m WHERE m.account_id=t.account_id AND m.thread_id=t.id AND NOT EXISTS (SELECT 1 FROM message_labels ml WHERE ml.account_id=m.account_id AND ml.message_id=m.id AND ml.label_id IN ('TRASH','SPAM')))", vec![]),
      View::Spam => ("t.in_spam=1", vec![]),
      View::Trash => ("t.in_trash=1", vec![]),
      View::Label { label_id } => ("EXISTS (SELECT 1 FROM json_each(t.label_ids) WHERE value=?) AND t.in_trash=0 AND t.in_spam=0", vec![label_id.clone()]),
      // The Search view is served by the compiled candidate query; this arm
      // exists only so the mailbox filter stays exhaustive.
      View::Search { .. } => ("t.in_trash=0 AND t.in_spam=0", vec![]),
    }
    }

    /// One page of a thread list or of a local search (P7.3).
    ///
    /// The cursor is decoded and matched against this exact request
    /// (sort, scope, query) before any row is read; a cursor from another list
    /// is a typed error, never a silently different page.
    pub async fn threads_query(
        &self,
        q: ThreadsQuery,
    ) -> std::result::Result<ThreadsPage, SiftError> {
        self.threads_query_in(q, None).await
    }

    /// The same for one of the user's own inbox tabs. See `tabs`.
    pub async fn threads_query_in(
        &self,
        q: ThreadsQuery,
        tab: Option<String>,
    ) -> std::result::Result<ThreadsPage, SiftError> {
        let limit = q.limit.clamp(1, 100);
        let (sort, scope, query) = page_identity(&q.view, &q.account_ids);
        let cursor = match q.cursor.as_deref() {
            Some(raw) => Some(cursor::expect(raw, sort, &scope, &query)?),
            None => None,
        };
        if let View::Search { q: text } = &q.view {
            let parsed = crate::search::query::parse(text);
            let page = crate::search::local::search_page(
                self,
                &q.account_ids,
                &parsed,
                cursor.as_ref(),
                &scope,
                limit,
            )
            .await
            .map_err(internal)?;
            return Ok(ThreadsPage {
                rows: page.rows,
                next_cursor: page.next_cursor,
                total: None,
                generation: 0,
            });
        }
        if q.account_ids.is_empty() {
            return Ok(ThreadsPage {
                rows: vec![],
                next_cursor: None,
                total: None,
                generation: 0,
            });
        }
        if q.split == Some(crate::dto::InboxSplit::Waiting) {
            let mut rows = crate::prepared::waiting(self, &q.account_ids).await?;
            rows.retain(|r| {
                (!q.unread_only || r.unread_count > 0) && (!q.has_attachment || r.has_attachments)
            });
            return Ok(ThreadsPage {
                rows,
                next_cursor: None,
                total: None,
                generation: 0,
            });
        }
        let (where_c, wparams) = Self::view_where(&q.view);
        // A part of the split inbox leaves out what is in a tab of the user.
        let in_tab = if matches!(q.view, View::Inbox) && (tab.is_some() || q.split.is_some()) {
            let tabs = crate::tabs::load(self).await.map_err(internal)?;
            crate::tabs::condition(&tabs, tab.as_deref())
        } else {
            Default::default()
        };
        // The keyset predicate compares exactly the ORDER BY tuple.
        let (order, keyset) = match sort {
            SortKind::Snoozed => (
                "t.snoozed_until ASC, t.account_id ASC, t.id ASC",
                "(t.snoozed_until, t.account_id, t.id) > (?,?,?)",
            ),
            _ => (
                "t.last_message_at DESC, t.account_id DESC, t.id DESC",
                "(t.last_message_at, t.account_id, t.id) < (?,?,?)",
            ),
        };
        let placeholders = q
            .account_ids
            .iter()
            .map(|_| "?")
            .collect::<Vec<_>>()
            .join(",");
        let extra_unread = if q.unread_only {
            " AND t.unread_count>0"
        } else {
            ""
        };
        let extra_att = if q.has_attachment {
            " AND t.has_attachments=1"
        } else {
            ""
        };
        // The value comes from an enum, never from the caller's text.
        let extra_split = q
            .split
            .map(|split| format!(" AND t.split='{}'", split.as_str()))
            .unwrap_or_default();
        let keyset_clause = if cursor.is_some() {
            format!(" AND {keyset}")
        } else {
            String::new()
        };
        let sql = format!(
            "SELECT t.*, (SELECT r.remind_at FROM reminders r WHERE r.account_id=t.account_id \
                AND r.thread_id=t.id AND r.completed_at IS NULL) AS reminder_at, {} \
         FROM threads t WHERE t.account_id IN ({placeholders}) AND {where_c}{extra_unread}{extra_att}{extra_split}{}{keyset_clause} ORDER BY {order} LIMIT ?",
            crate::prepared::ROW_COLUMNS,
            in_tab.sql
        );
        let account_ids = q.account_ids.clone();
        let key = cursor.map(|c| c.key);
        self.read(move |c| {
            let mut stmt = c.prepare(&sql)?;
            let mut idx = 1usize;
            for a in &account_ids {
                stmt.raw_bind_parameter(idx, a)?;
                idx += 1;
            }
            for w in &wparams {
                stmt.raw_bind_parameter(idx, w)?;
                idx += 1;
            }
            for value in &in_tab.values {
                stmt.raw_bind_parameter(idx, value)?;
                idx += 1;
            }
            if let Some((date, account, id)) = &key {
                stmt.raw_bind_parameter(idx, *date)?;
                idx += 1;
                stmt.raw_bind_parameter(idx, account)?;
                idx += 1;
                stmt.raw_bind_parameter(idx, id)?;
                idx += 1;
            }
            // One row past the page: only its existence makes nextCursor real.
            stmt.raw_bind_parameter(idx, limit + 1)?;
            let mut rows_iter = stmt.raw_query();
            let mut rows: Vec<ThreadRow> = vec![];
            while let Some(r) = rows_iter.next()? {
                rows.push(thread_row_from(r)?);
            }
            let has_more = rows.len() as i64 > limit;
            if has_more {
                rows.pop();
            }
            let next_cursor = if has_more {
                rows.last().map(|r| {
                    let date = if sort == SortKind::Snoozed {
                        r.snoozed_until.unwrap_or(0)
                    } else {
                        r.last_message_at
                    };
                    cursor::encode(&Cursor {
                        sort,
                        scope: scope.clone(),
                        query: query.clone(),
                        key: (date, r.account_id.clone(), r.id.clone()),
                    })
                })
            } else {
                None
            };
            Ok(ThreadsPage {
                rows,
                next_cursor,
                total: None,
                generation: 0,
            })
        })
        .await
        .map_err(internal)
    }
}

impl Db {
    /// What is in the inbox, as a condition on `threads t` without values.
    pub(crate) fn inbox_condition() -> &'static str {
        Self::view_where(&View::Inbox).0
    }

    /// Unread inbox conversations per split and tab, for the badges.
    pub async fn split_counts(&self, account_ids: &[String]) -> Result<crate::dto::SplitCounts> {
        let ids = account_ids.to_vec();
        let tabs = crate::tabs::load(self).await?;
        self.read(move |c| {
            let mut counts = crate::dto::SplitCounts::default();
            if ids.is_empty() {
                return Ok(counts);
            }
            counts.waiting = crate::prepared::count_waiting(c, &ids)?;
            let holes = vec!["?"; ids.len()].join(",");
            let inbox = Self::inbox_condition();
            let place = crate::tabs::placed(&tabs, "t.split");
            let mut stmt = c.prepare(&format!(
                "SELECT CAST({} AS TEXT) AS place, count(*) FROM threads t
                 WHERE t.account_id IN ({holes}) AND {inbox} AND t.unread_count>0 GROUP BY place",
                place.sql
            ))?;
            let ids = ids.into_iter().map(rusqlite::types::Value::Text);
            let values = rusqlite::params_from_iter(place.values.into_iter().chain(ids));
            let rows = stmt.query_map(values, |r| {
                Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (place, n) = row?;
                let place = place.unwrap_or_default();
                if let Some(tab) = place.parse().ok().and_then(|at: usize| tabs.get(at)) {
                    counts.tabs.insert(tab.id.clone(), n);
                    continue;
                }
                match place.as_str() {
                    "notifications" => counts.notifications = n,
                    "newsletters" => counts.newsletters = n,
                    _ => counts.people += n,
                }
            }
            Ok(counts)
        })
        .await
    }
}

fn internal(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    #[tokio::test]
    async fn p3_t09_recompute() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let a = db.new_account("a@x.com", None, None).await.unwrap();
        db.write({
      let aid = a.id.clone();
      move |c| {
        c.execute("INSERT INTO messages (id,account_id,thread_id,internal_date,subject,snippet,is_unread,is_starred,label_ids) VALUES ('m1',?,'t1',1,'Hello','s',1,0,'[]')", params![aid])?;
        c.execute("INSERT INTO messages (id,account_id,thread_id,internal_date,subject,snippet,is_unread,is_starred,label_ids) VALUES ('m2',?,'t1',2,'Re: Hello','s',0,0,'[]')", params![aid])?;
        c.execute("INSERT INTO message_labels (account_id,message_id,label_id) VALUES (?1,'m1','INBOX'),(?1,'m1','UNREAD'),(?1,'m2','SENT')", params![aid])?;
        Ok(())
      }
    }).await.unwrap();
        db.recompute_thread(&a.id, "t1").await.unwrap();
        let (in_inbox, unread, mc): (i64,i64,i64) = db.read({
      let aid = a.id.clone();
      move |c| Ok(c.query_row("SELECT in_inbox, unread_count, message_count FROM threads WHERE account_id=? AND id='t1'", params![aid], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?)
    }).await.unwrap();
        assert_eq!((in_inbox, unread, mc), (1, 1, 2));
    }

    /// Sent/Drafts read the thread label union: a thread with a SENT message
    /// shows in Sent, one without does not, same for DRAFT — with no per-row
    /// message join.
    #[tokio::test]
    async fn sent_and_drafts_views_read_thread_label_union() {
        use crate::db::messages::MsgUpsert;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let a = db.new_account("a@x.com", None, None).await.unwrap();
        let up = |id: &str, thread: &str, date: i64, labels: &[&str]| MsgUpsert {
            id: id.into(),
            account_id: a.id.clone(),
            thread_id: thread.into(),
            internal_date: date,
            subject: format!("s-{id}"),
            label_ids: labels.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        db.messages_upsert(up("m1", "t1", 1, &["INBOX", "UNREAD"]))
            .await
            .unwrap();
        db.messages_upsert(up("m2", "t1", 2, &["SENT"]))
            .await
            .unwrap();
        db.messages_upsert(up("m3", "t2", 3, &["INBOX", "UNREAD"]))
            .await
            .unwrap();
        let q = |view: View| crate::dto::ThreadsQuery {
            account_ids: vec![a.id.clone()],
            view,
            cursor: None,
            limit: 50,
            unread_only: false,
            has_attachment: false,
            split: None,
        };
        let sent = db.threads_query(q(View::Sent)).await.unwrap();
        assert_eq!(sent.rows.len(), 1);
        assert_eq!(sent.rows[0].id, "t1");
        let drafts = db.threads_query(q(View::Drafts)).await.unwrap();
        assert!(drafts.rows.is_empty());
        db.messages_upsert(up("m4", "t2", 4, &["DRAFT"]))
            .await
            .unwrap();
        let drafts = db.threads_query(q(View::Drafts)).await.unwrap();
        assert_eq!(drafts.rows.len(), 1);
        assert_eq!(drafts.rows[0].id, "t2");
        // Sent membership survives the draft arriving in the other thread.
        let sent = db.threads_query(q(View::Sent)).await.unwrap();
        assert_eq!(sent.rows.len(), 1);
    }

    /// Sent mail is listed by who it went to, and a reply somebody began and
    /// left is no second message.
    #[tokio::test]
    async fn sent_mail_names_its_recipients_and_does_not_count_drafts() {
        use crate::db::messages::MsgUpsert;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let a = db.new_account("me@x.com", None, None).await.unwrap();
        let up = |id: &str, date: i64, from: &str, label: &str| MsgUpsert {
            id: id.into(),
            account_id: a.id.clone(),
            thread_id: "t".into(),
            internal_date: date,
            from_email: Some(from.into()),
            to_json: r#"[{"n":"Bob Stone","e":"bob@x.com"},{"e":"ME@x.com"}]"#.into(),
            subject: "Plans".into(),
            snippet: format!("words of {id}"),
            is_sent_by_me: from == "me@x.com",
            is_draft: label == "DRAFT",
            label_ids: vec![label.into()],
            ..Default::default()
        };
        let row = || async {
            let query = crate::dto::ThreadsQuery {
                account_ids: vec![a.id.clone()],
                view: View::AllMail,
                cursor: None,
                limit: 50,
                unread_only: false,
                has_attachment: false,
                split: None,
            };
            db.threads_query(query).await.unwrap().rows.remove(0)
        };
        let people = |row: &ThreadRow| {
            let emails = row.participants.iter().map(|p| p.e.to_lowercase());
            emails.collect::<Vec<_>>()
        };

        db.messages_upsert(up("draft", 9, "me@x.com", "DRAFT"))
            .await
            .unwrap();
        assert_eq!(
            (row().await.message_count, row().await.snippet.as_str()),
            (1, "words of draft")
        );

        db.messages_upsert(up("sent", 1, "me@x.com", "SENT"))
            .await
            .unwrap();
        let sent = row().await;
        assert_eq!((sent.message_count, sent.last_message_at), (1, 1));
        assert_eq!(sent.snippet, "words of sent");
        assert_eq!(people(&sent), ["me@x.com", "bob@x.com"]);

        db.messages_upsert(up("answer", 2, "eve@x.com", "INBOX"))
            .await
            .unwrap();
        let answered = row().await;
        assert_eq!(answered.message_count, 2);
        assert_eq!(
            people(&answered),
            ["me@x.com", "eve@x.com"],
            "who wrote, not who was copied"
        );
    }
}
