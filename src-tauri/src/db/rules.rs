//! Rule storage (P8.3).
//!
//! The rules themselves are plain rows; the vocabulary, the matching and the
//! decision to act live in [`crate::rules`]. Keeping the SQL here means the
//! engine can be tested against a temp database without a provider.
//!
//! Two idempotency mechanisms are deliberate:
//!
//! * `rule_applications` is keyed by `(rule_id, revision, account_id,
//!   message_id)`, so re-running sync, restarting the app or replaying the
//!   ingest queue can never apply the same revision of a rule to the same
//!   message twice;
//! * `rule_queue` holds newly ingested messages in the same transaction as the
//!   message row itself, so evaluation always sees committed metadata and can
//!   never run ahead of it.

use super::Db;
use crate::dto::{MailRule, RuleAction, RuleCondition};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// A message waiting for rule evaluation.
#[derive(Debug, Clone)]
pub struct QueuedMessage {
    pub account_id: String,
    pub message_id: String,
}

/// The metadata a rule is evaluated against. Read after the ingest commit and
/// never mutated by the rules themselves, so ordered rules all decide on the
/// original metadata.
#[derive(Debug, Clone, Default)]
pub struct RuleMessage {
    pub id: String,
    pub account_id: String,
    pub thread_id: String,
    pub from_email: String,
    pub to_json: String,
    pub cc_json: String,
    pub bcc_json: String,
    pub subject: String,
    pub has_attachments: bool,
    pub label_ids: Vec<String>,
    pub from_name: String,
    /// When it arrived.
    pub at: i64,
    pub is_unread: bool,
    /// The user sent it.
    pub is_mine: bool,
}

/// The columns [`message_from_row`] reads, from `messages m`.
pub(crate) const MESSAGE_COLUMNS: &str =
    "m.id, m.account_id, m.thread_id, COALESCE(m.from_email,''), \
   m.to_json, m.cc_json, m.bcc_json, m.subject, m.has_attachments, m.label_ids, \
   COALESCE(m.from_name,''), m.internal_date, m.is_unread, m.is_sent_by_me";

pub(crate) fn message_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RuleMessage> {
    let labels: String = r.get(9)?;
    Ok(RuleMessage {
        id: r.get(0)?,
        account_id: r.get(1)?,
        thread_id: r.get(2)?,
        from_email: r.get(3)?,
        to_json: r.get(4)?,
        cc_json: r.get(5)?,
        bcc_json: r.get(6)?,
        subject: r.get(7)?,
        has_attachments: r.get(8)?,
        label_ids: serde_json::from_str(&labels).unwrap_or_default(),
        from_name: r.get(10)?,
        at: r.get(11)?,
        is_unread: r.get(12)?,
        is_mine: r.get(13)?,
    })
}

/// The same as [`Db::rule_message`], inside a write.
pub(crate) fn message_conn(
    c: &Connection,
    account_id: &str,
    message_id: &str,
) -> Result<Option<RuleMessage>> {
    let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages m WHERE m.account_id=? AND m.id=?");
    Ok(
        c.query_row(&sql, params![account_id, message_id], message_from_row)
            .optional()?,
    )
}

/// The same as [`Db::rules_enabled`], inside a write.
pub(crate) fn enabled_conn(c: &Connection, account_id: &str) -> Result<Vec<MailRule>> {
    let sql = format!(
        "SELECT {RULE_COLUMNS} FROM mail_rules WHERE account_id=? AND enabled=1 \
         ORDER BY sort_order, id"
    );
    let mut s = c.prepare(&sql)?;
    let rows = s.query_map(params![account_id], rule_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn rule_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MailRule> {
    let conditions_json: String = r.get(5)?;
    let actions_json: String = r.get(6)?;
    let enabled: i64 = r.get(3)?;
    Ok(MailRule {
        account_id: r.get(0)?,
        id: r.get(1)?,
        name: r.get(2)?,
        enabled: enabled != 0,
        match_mode: r.get(4)?,
        conditions: serde_json::from_str(&conditions_json).unwrap_or_default(),
        actions: serde_json::from_str(&actions_json).unwrap_or_default(),
        sort_order: r.get(7)?,
        revision: r.get(8)?,
        last_error: r.get(9)?,
    })
}

const RULE_COLUMNS: &str =
    "account_id,id,name,enabled,match_mode,conditions_json,actions_json,sort_order,revision,last_error";

/// Queue a newly ingested message for rule evaluation.
///
/// Only when the account already finished its first sync **and** at least one
/// rule is enabled: an initial sync must not act on history, and a user who
/// never wrote a rule should pay nothing for the feature.
pub(crate) fn queue_new_message_conn(
    c: &Connection,
    account_id: &str,
    message_id: &str,
    now: i64,
) -> Result<()> {
    c.execute(
        "INSERT OR IGNORE INTO rule_queue (account_id, message_id, queued_at) \
         SELECT ?1, ?2, ?3 WHERE EXISTS ( \
             SELECT 1 FROM accounts a WHERE a.id=?1 AND a.sync_state<>'new' \
           ) AND EXISTS ( \
             SELECT 1 FROM mail_rules r WHERE r.account_id=?1 AND r.enabled=1 \
           )",
        params![account_id, message_id, now],
    )?;
    Ok(())
}

impl Db {
    pub async fn rules_list(&self, account_id: &str) -> Result<Vec<MailRule>> {
        let a = account_id.to_string();
        self.read(move |c| {
            let sql = format!(
                "SELECT {RULE_COLUMNS} FROM mail_rules WHERE account_id=? \
                 ORDER BY sort_order, id"
            );
            let rows = c
                .prepare(&sql)?
                .query_map(params![a], rule_from_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
    }

    pub async fn rule_get(&self, account_id: &str, rule_id: &str) -> Result<Option<MailRule>> {
        let (a, r) = (account_id.to_string(), rule_id.to_string());
        self.read(move |c| {
            let sql = format!("SELECT {RULE_COLUMNS} FROM mail_rules WHERE account_id=? AND id=?");
            Ok(c.query_row(&sql, params![a, r], rule_from_row).optional()?)
        })
        .await
    }

    /// Insert or update one rule. `expected_revision` implements the same
    /// optimistic check drafts use: a stale editor cannot silently overwrite a
    /// newer edit, and every accepted edit bumps `revision` so rule
    /// applications are bound to the exact version that produced them.
    pub async fn rule_upsert(
        &self,
        rule: MailRule,
        expected_revision: Option<i64>,
    ) -> Result<MailRule> {
        let written = rule.clone();
        self.write_tx(move |tx| {
            let now = super::now_ms();
            let existing: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT revision, sort_order FROM mail_rules WHERE account_id=? AND id=?",
                    params![written.account_id, written.id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let revision = match existing {
                None => 1,
                Some((current, _)) => {
                    if let Some(expected) = expected_revision {
                        if expected != current {
                            return Err(anyhow::anyhow!(crate::errors::SiftError::app(
                                "rule_conflict",
                                "This rule changed since you opened it. Reopen it and edit again.",
                                false,
                            )));
                        }
                    }
                    current + 1
                }
            };
            let conditions = serde_json::to_string(&written.conditions)?;
            let actions = serde_json::to_string(&written.actions)?;
            // A new one comes last: the ones before it have their say first.
            let sort_order = match existing {
                Some((_, order)) => order,
                None => tx.query_row(
                    "SELECT COALESCE(MAX(sort_order)+1,0) FROM mail_rules WHERE account_id=?",
                    params![written.account_id],
                    |r| r.get(0),
                )?,
            };
            tx.execute(
                "INSERT INTO mail_rules \
                 (account_id,id,name,enabled,match_mode,conditions_json,actions_json,sort_order,revision,last_error,created_at,updated_at) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,NULL,?10,?10) \
                 ON CONFLICT(account_id,id) DO UPDATE SET \
                   name=excluded.name, enabled=excluded.enabled, match_mode=excluded.match_mode, \
                   conditions_json=excluded.conditions_json, actions_json=excluded.actions_json, \
                   revision=excluded.revision, last_error=NULL, updated_at=excluded.updated_at",
                params![
                    written.account_id,
                    written.id,
                    written.name,
                    written.enabled as i32,
                    written.match_mode,
                    conditions,
                    actions,
                    sort_order,
                    revision,
                    now,
                ],
            )?;
            Ok(revision)
        })
        .await
        .map(|revision| MailRule { revision, ..rule })
    }

    pub async fn rule_delete(&self, account_id: &str, rule_id: &str) -> Result<()> {
        let (a, r) = (account_id.to_string(), rule_id.to_string());
        self.write(move |c| {
            c.execute(
                "DELETE FROM mail_rules WHERE account_id=? AND id=?",
                params![a, r],
            )?;
            c.execute(
                "DELETE FROM rule_applications WHERE account_id=? AND rule_id=?",
                params![a, r],
            )?;
            Ok(())
        })
        .await
    }

    /// Disable a rule that failed terminally, recording why. Sync is never
    /// blocked by a rule: the account keeps working, the rule stops.
    pub async fn rule_disable(&self, account_id: &str, rule_id: &str, error: &str) -> Result<()> {
        let (a, r, e) = (
            account_id.to_string(),
            rule_id.to_string(),
            error.to_string(),
        );
        self.write(move |c| {
            c.execute(
                "UPDATE mail_rules SET enabled=0, last_error=?3, updated_at=?4 \
                 WHERE account_id=?1 AND id=?2",
                params![a, r, e, super::now_ms()],
            )?;
            Ok(())
        })
        .await
    }

    /// Enabled rules in application order.
    pub async fn rules_enabled(&self, account_id: &str) -> Result<Vec<MailRule>> {
        let a = account_id.to_string();
        self.read(move |c| enabled_conn(c, &a)).await
    }

    /// Put an account's rules in this order. One that isn't named keeps its
    /// place behind them.
    pub async fn rules_order(&self, account_id: &str, ids: Vec<String>) -> Result<()> {
        let a = account_id.to_string();
        self.write_tx(move |tx| {
            tx.execute(
                "UPDATE mail_rules SET sort_order=sort_order+? WHERE account_id=?",
                params![ids.len() as i64, a],
            )?;
            for (at, id) in ids.iter().enumerate() {
                tx.execute(
                    "UPDATE mail_rules SET sort_order=? WHERE account_id=? AND id=?",
                    params![at as i64, a, id],
                )?;
            }
            Ok(())
        })
        .await
    }

    /// Up to `limit` queued messages for one account, oldest first.
    pub async fn rule_queue_take(
        &self,
        account_id: &str,
        limit: i64,
    ) -> Result<Vec<QueuedMessage>> {
        let a = account_id.to_string();
        self.read(move |c| {
            let mut s = c.prepare(
                "SELECT account_id, message_id FROM rule_queue WHERE account_id=? \
                 ORDER BY queued_at, message_id LIMIT ?",
            )?;
            let rows = s
                .query_map(params![a, limit], |r| {
                    Ok(QueuedMessage {
                        account_id: r.get(0)?,
                        message_id: r.get(1)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
    }

    /// Drop queue entries that are no longer connected to a local message (a
    /// message can be deleted before the queue drains).
    pub async fn rule_queue_prune(&self, account_id: &str) -> Result<usize> {
        let a = account_id.to_string();
        self.write(move |c| {
            let n = c.execute(
                "DELETE FROM rule_queue WHERE account_id=?1 AND NOT EXISTS ( \
                   SELECT 1 FROM messages m WHERE m.account_id=?1 AND m.id=rule_queue.message_id)",
                params![a],
            )?;
            Ok(n)
        })
        .await
    }

    pub async fn rule_queue_done(&self, entries: &[QueuedMessage]) -> Result<()> {
        let entries = entries.to_vec();
        self.write_tx(move |tx| {
            for e in &entries {
                tx.execute(
                    "DELETE FROM rule_queue WHERE account_id=? AND message_id=?",
                    params![e.account_id, e.message_id],
                )?;
            }
            Ok(())
        })
        .await
    }

    pub async fn rule_queue_len(&self, account_id: &str) -> Result<i64> {
        let a = account_id.to_string();
        self.read(move |c| {
            Ok(c.query_row(
                "SELECT count(*) FROM rule_queue WHERE account_id=?",
                params![a],
                |r| r.get(0),
            )?)
        })
        .await
    }

    pub async fn rule_message(
        &self,
        account_id: &str,
        message_id: &str,
    ) -> Result<Option<RuleMessage>> {
        let (a, m) = (account_id.to_string(), message_id.to_string());
        self.read(move |c| message_conn(c, &a, &m)).await
    }

    /// Claim the right to apply one revision of a rule to one message.
    /// `false` means another run already did.
    pub async fn rule_application_claim(
        &self,
        account_id: &str,
        rule_id: &str,
        revision: i64,
        message_id: &str,
    ) -> Result<bool> {
        let (a, r, m) = (
            account_id.to_string(),
            rule_id.to_string(),
            message_id.to_string(),
        );
        let now = super::now_ms();
        self.write(move |c| {
            let n = c.execute(
                "INSERT OR IGNORE INTO rule_applications (rule_id,revision,account_id,message_id,applied_at) \
                 VALUES (?,?,?,?,?)",
                params![r, revision, a, m, now],
            )?;
            Ok(n == 1)
        })
        .await
    }

    /// Count how many messages in the mailbox a rule would match right now.
    /// This is the number the preview shows before anything is applied.
    pub async fn rule_preview_count(&self, account_id: &str, rule: &MailRule) -> Result<i64> {
        let rows = self.rule_candidate_ids(account_id, 20_000).await?;
        let mut count = 0;
        for id in rows {
            if let Some(msg) = self.rule_message(account_id, &id).await? {
                if crate::rules::matches(rule, &msg) {
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    /// Message ids in the account, newest first, bounded.
    pub async fn rule_candidate_ids(&self, account_id: &str, limit: i64) -> Result<Vec<String>> {
        let a = account_id.to_string();
        self.read(move |c| {
            let mut s = c.prepare(
                "SELECT id FROM messages WHERE account_id=? AND is_draft=0 \
                 ORDER BY internal_date DESC, id DESC LIMIT ?",
            )?;
            let rows = s
                .query_map(params![a, limit], |r| r.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(rows)
        })
        .await
    }

    /// Ids of messages already carrying `label` in the account.
    pub async fn rule_label_members(&self, account_id: &str, label: &str) -> Result<Vec<String>> {
        let (a, l) = (account_id.to_string(), label.to_string());
        self.read(move |c| {
            let mut s = c.prepare(
                "SELECT message_id FROM message_labels WHERE account_id=? AND label_id=?",
            )?;
            let rows = s
                .query_map(params![a, l], |r| r.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(rows)
        })
        .await
    }
}

/// The condition/action vocabulary, kept here next to the storage so the two
/// cannot drift. Anything outside it is rejected before a rule is stored.
/// Nothing in it sends, deletes for good, forwards or opens anything.
pub const CONDITION_FIELDS: [&str; 5] =
    ["sender", "recipient", "subject", "hasAttachment", "about"];
pub const ACTION_KINDS: [&str; 9] = [
    "addLabel",
    "archive",
    "markRead",
    "star",
    "junk",
    "snooze",
    "remind",
    "notify",
    "draftReply",
];

/// How long the words of a condition may be, and those of a reply.
const ABOUT_CHARS: usize = 300;
const REPLY_CHARS: usize = 500;
/// The days after which a rule can remind.
const REMIND_DAYS: std::ops::RangeInclusive<i64> = 1..=60;

/// Validate one rule. Returns the reason a rule may not be stored.
pub fn validate(rule: &MailRule) -> std::result::Result<(), String> {
    if rule.name.trim().is_empty() {
        return Err("A rule needs a name.".into());
    }
    if rule.conditions.is_empty() {
        return Err("A rule needs at least one condition.".into());
    }
    if rule.actions.is_empty() {
        return Err("A rule needs at least one action.".into());
    }
    if rule.match_mode != "all" && rule.match_mode != "any" {
        return Err("A rule matches either all or any of its conditions.".into());
    }
    for c in &rule.conditions {
        validate_condition(c)?;
    }
    if rule
        .conditions
        .iter()
        .filter(|c| c.field == "about")
        .count()
        > 1
    {
        return Err("Say what the mail is about in one place.".into());
    }
    for a in &rule.actions {
        validate_action(a)?;
    }
    let does = |kind: &str| rule.actions.iter().any(|a| a.kind == kind);
    if does("snooze") && (does("archive") || does("junk")) {
        return Err("Snooze brings the mail back. Leave out the action that puts it away.".into());
    }
    // A model can be fooled, and nobody looks in Junk.
    if rule.about().is_some() && does("junk") {
        return Err("A rule in words can’t move mail to Junk. Archive it instead.".into());
    }
    Ok(())
}

fn validate_condition(c: &RuleCondition) -> std::result::Result<(), String> {
    if !CONDITION_FIELDS.contains(&c.field.as_str()) {
        return Err(format!(
            "\"{}\" is not one of the conditions Sift can check.",
            c.field
        ));
    }
    let op_ok = match c.field.as_str() {
        "sender" | "recipient" => matches!(c.op.as_str(), "contains" | "is" | "domain"),
        "subject" => c.op == "contains",
        "hasAttachment" => c.op == "isTrue",
        "about" => c.op == "means",
        _ => false,
    };
    if !op_ok {
        return Err(format!(
            "\"{}\" is not something Sift can check for {}.",
            c.op, c.field
        ));
    }
    if c.field != "hasAttachment" && c.value.trim().is_empty() {
        return Err("A condition needs a value to compare against.".into());
    }
    if c.field == "about" && c.value.chars().count() > ABOUT_CHARS {
        return Err(format!(
            "Say what it is about in at most {ABOUT_CHARS} characters."
        ));
    }
    if c.field == "subject" && c.value.len() > 512 {
        return Err("A subject match is limited to 512 characters.".into());
    }
    if c.field == "sender" || c.field == "recipient" {
        if c.value.contains('\n') || c.value.contains('\r') {
            return Err("An address match cannot contain line breaks.".into());
        }
        if c.value.len() > 320 {
            return Err("An address match is limited to 320 characters.".into());
        }
    }
    Ok(())
}

fn validate_action(a: &RuleAction) -> std::result::Result<(), String> {
    if !ACTION_KINDS.contains(&a.kind.as_str()) {
        return Err(format!("\"{}\" is not an action Sift can take.", a.kind));
    }
    let value = a.value.as_deref().unwrap_or("").trim();
    match a.kind.as_str() {
        "addLabel" if a.label_id.as_deref().unwrap_or("").trim().is_empty() => {
            Err("Adding a label needs a label.".into())
        }
        "snooze" if crate::rules::when::parse(value).is_none() => {
            Err("Choose until when to snooze.".into())
        }
        "remind"
            if !value
                .parse()
                .is_ok_and(|days: i64| REMIND_DAYS.contains(&days)) =>
        {
            Err(format!(
                "Sift can remind you after {} to {} days.",
                REMIND_DAYS.start(),
                REMIND_DAYS.end()
            ))
        }
        "draftReply" if value.is_empty() => Err("Say what the reply should say.".into()),
        "draftReply" if value.chars().count() > REPLY_CHARS => Err(format!(
            "Say what the reply should say in at most {REPLY_CHARS} characters."
        )),
        _ => Ok(()),
    }
}

/// Where a rule action sends a message, expressed as the label diff the
/// existing action service already understands.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuleDiff {
    pub add: Vec<String>,
    pub remove: Vec<String>,
}

/// Translate ordered actions into one label diff. Later actions do not undo
/// earlier ones, and an action already satisfied by the original metadata is
/// dropped rather than queued as a no-op.
pub fn diff_for(actions: &[RuleAction], current: &[String]) -> RuleDiff {
    let mut add: Vec<String> = vec![];
    let mut remove: Vec<String> = vec![];
    let mut add_l = |l: &str| {
        if !current.iter().any(|x| x == l) && !add.iter().any(|x: &String| x == l) {
            add.push(l.to_string());
        }
    };
    let mut remove_l = |l: &str| {
        if current.iter().any(|x| x == l) && !remove.iter().any(|x: &String| x == l) {
            remove.push(l.to_string());
        }
    };
    for a in actions {
        match a.kind.as_str() {
            "addLabel" => {
                if let Some(l) = a.label_id.as_deref() {
                    add_l(l);
                }
            }
            "archive" => remove_l("INBOX"),
            "junk" => {
                add_l("SPAM");
                remove_l("INBOX");
            }
            "markRead" => remove_l("UNREAD"),
            "star" => add_l("STARRED"),
            _ => {}
        }
    }
    RuleDiff { add, remove }
}

impl MailRule {
    /// The condition in words, which only an AI can decide.
    pub fn about(&self) -> Option<&str> {
        let about = self.conditions.iter().find(|c| c.field == "about");
        about.map(|c| c.value.as_str())
    }

    /// The reply it has ready, as the user put it.
    pub fn reply(&self) -> Option<&str> {
        let reply = self.actions.iter().find(|a| a.kind == "draftReply");
        reply.and_then(|a| a.value.as_deref())
    }

    /// Whether it can only work with the AI the user connected.
    pub fn needs_ai(&self) -> bool {
        self.about().is_some() || self.reply().is_some()
    }
}

impl RuleCondition {
    pub fn new(field: &str, op: &str, value: &str) -> Self {
        Self {
            field: field.into(),
            op: op.into(),
            value: value.into(),
        }
    }
}

impl RuleAction {
    pub fn new(kind: &str, label_id: Option<&str>) -> Self {
        Self {
            kind: kind.into(),
            label_id: label_id.map(str::to_string),
            value: None,
        }
    }

    pub fn with(kind: &str, value: &str) -> Self {
        Self {
            value: Some(value.into()),
            ..Self::new(kind, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(mode: &str) -> MailRule {
        MailRule {
            account_id: "a".into(),
            id: "r1".into(),
            name: "Client".into(),
            enabled: true,
            match_mode: mode.into(),
            conditions: vec![RuleCondition::new("sender", "domain", "example.com")],
            actions: vec![RuleAction::new("junk", None)],
            sort_order: 0,
            revision: 1,
            last_error: None,
        }
    }

    #[test]
    fn p8_3_validation_closes_the_vocabulary() {
        assert!(validate(&rule("all")).is_ok());
        let mut bad = rule("all");
        bad.conditions = vec![RuleCondition::new("body", "contains", "x")];
        assert!(validate(&bad).is_err());
        let mut regex = rule("all");
        regex.conditions = vec![RuleCondition::new("subject", "matches", "^a.*")];
        assert!(validate(&regex).is_err());
        let mut forward = rule("all");
        forward.actions = vec![RuleAction::new("forward", Some("x@y"))];
        assert!(validate(&forward).is_err());
        let mut del = rule("all");
        del.actions = vec![RuleAction::new("deleteForever", None)];
        assert!(validate(&del).is_err());
        let mut any = rule("any");
        any.conditions = vec![];
        assert!(validate(&any).is_err());
    }

    #[test]
    fn a_rule_in_words_is_held_to_more() {
        let in_words = |actions: Vec<RuleAction>| MailRule {
            conditions: vec![RuleCondition::new("about", "means", "an unpaid bill")],
            actions,
            ..rule("all")
        };
        let reply = RuleAction::with("draftReply", "It goes out on Friday");
        for good in [
            vec![
                RuleAction::new("archive", None),
                RuleAction::new("notify", None),
            ],
            vec![RuleAction::with("snooze", "monday"), reply.clone()],
            vec![RuleAction::with("remind", "3")],
        ] {
            assert_eq!(validate(&in_words(good)), Ok(()));
        }
        for bad in [
            vec![RuleAction::new("junk", None)],
            vec![RuleAction::new("draftReply", None)],
            vec![RuleAction::with("snooze", "some day")],
            vec![RuleAction::with("remind", "0")],
            vec![RuleAction::with("remind", "many")],
            vec![
                RuleAction::with("snooze", "monday"),
                RuleAction::new("archive", None),
            ],
        ] {
            assert!(validate(&in_words(bad.clone())).is_err(), "{bad:?}");
        }
        let mut twice = in_words(vec![reply]);
        assert!(twice.needs_ai() && twice.about() == Some("an unpaid bill"));
        twice.conditions.push(twice.conditions[0].clone());
        assert!(validate(&twice).is_err());
        assert!(!rule("all").needs_ai());
    }

    #[test]
    fn p8_3_diff_is_ordered_and_skips_what_is_already_true() {
        let actions = vec![
            RuleAction::new("junk", None),
            RuleAction::new("star", None),
            RuleAction::new("addLabel", Some("Label_1")),
        ];
        let d = diff_for(&actions, &["INBOX".into()]);
        assert_eq!(
            d.add,
            vec!["SPAM".to_string(), "STARRED".into(), "Label_1".into()]
        );
        assert_eq!(d.remove, vec!["INBOX".to_string()]);
        // Already junked and starred: only the label is new.
        let d = diff_for(&actions, &["SPAM".into(), "STARRED".into()]);
        assert_eq!(d.add, vec!["Label_1".to_string()]);
        assert!(d.remove.is_empty());
    }
}
