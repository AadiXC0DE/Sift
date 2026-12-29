//! Doing what a rule says to one message, and writing down what was done.
//!
//! Everything goes through what a gesture of the user goes through: the same
//! label change, the same snooze, the same outbox, so the same undo works.
//!
//! Rules run in the order of the list, the ones in words last. Labels, stars
//! and the like add up. Only one rule can take a message out of the inbox: the
//! first. A later one that wanted something else with it says so in its log.

use super::{when, DAY};
use crate::actions::{self, PreviousState};
use crate::db::reminders;
use crate::db::rules::{diff_for, RuleMessage};
use crate::dto::{GestureTarget, MailRule, RuleAction};
use crate::notify::Notice;
use anyhow::Result;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

/// How long the log goes back.
pub(super) const KEPT: i64 = 90 * DAY;

/// One thing a rule did to a message, or `not` and why.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Did {
    /// One of [`crate::db::rules::ACTION_KINDS`].
    pub kind: String,
    /// The name the label had.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// When a snooze ends or a reminder comes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not: Option<String>,
}

impl Did {
    fn it(kind: &str) -> Self {
        Self {
            kind: kind.into(),
            ..Default::default()
        }
    }

    fn not(kind: &str, why: impl Into<String>) -> Self {
        Self {
            not: Some(why.into()),
            ..Self::it(kind)
        }
    }
}

/// What holds for a whole run.
#[derive(Debug, Clone, Default)]
pub(super) struct Run {
    pub now: i64,
    /// The user's setting for snoozed mail that comes back.
    pub wake_unread: bool,
    /// The user's AI may be asked about mail of this account.
    pub ai: bool,
    /// Over older mail: only what changes labels.
    pub existing: bool,
}

/// What there is left to do once it is written.
#[derive(Debug, Default)]
pub(super) struct Done {
    pub applied: i64,
    pub notices: Vec<Notice>,
    /// Conversations that look different now.
    pub threads: Vec<String>,
    /// There is a reply to write.
    pub replies: bool,
}

/// The undo group of everything a rule does to one message.
pub(super) fn gesture_id(rule: &MailRule, message_id: &str) -> String {
    format!("rule:{}:{}:{message_id}", rule.id, rule.revision)
}

/// Do it, inside the caller's transaction, once for this revision of the rule.
/// `reason` is the AI's for a rule in words. False when it was done before, or
/// can't be.
pub(super) fn act(
    tx: &Transaction<'_>,
    rule: &MailRule,
    msg: &RuleMessage,
    reason: Option<&str>,
    run: &Run,
    done: &mut Done,
) -> Result<bool> {
    let account = &msg.account_id;
    // A label that is gone: the rule stops instead of doing half of it.
    let mut labels = Vec::new();
    for action in rule.actions.iter().filter(|a| a.kind == "addLabel") {
        match label_name(tx, account, action.label_id.as_deref().unwrap_or_default())? {
            Some(name) => labels.push(name),
            None => {
                stop(tx, rule, "The label it adds is gone. Choose another one.")?;
                return Ok(false);
            }
        }
    }
    // Claim the application first: the claim IS the idempotency, and it is in
    // the same transaction as the change it authorises.
    let claimed = tx.execute(
        "INSERT OR IGNORE INTO rule_applications (rule_id,revision,account_id,message_id,applied_at) \
         VALUES (?,?,?,?,?)",
        params![rule.id, rule.revision, account, msg.id, run.now],
    )?;
    if claimed == 0 {
        return Ok(false);
    }
    done.applied += 1;

    let gesture = gesture_id(rule, &msg.id);
    let prior = actions::read_prior(tx, account, &msg.id)?;
    let has = |label: &str| prior.labels.iter().any(|l| l == label);
    let taken = taken_by(tx, account, &msg.id)?;
    // What the user has opened doesn't vanish from in front of them.
    let opened = reason.is_some() && !prior.unread && !read_by_rule(tx, account, &msg.id)?;
    let incoming = !msg.is_mine && !has("SPAM") && !has("TRASH");
    // Nor is there news in what the user has muted.
    let news = incoming
        && !run.existing
        && msg.at > run.now - DAY
        && !crate::mute::is_muted_conn(tx, account, &msg.thread_id)?;

    let mut did: Vec<Did> = Vec::new();
    let mut change: Vec<RuleAction> = Vec::new();
    let mut names = labels.into_iter();
    let mut snooze = None;
    for action in &rule.actions {
        let kind = action.kind.as_str();
        let value = action.value.as_deref().unwrap_or_default();
        match kind {
            "addLabel" => {
                let label = names.next();
                if !action.label_id.as_deref().is_some_and(has) {
                    did.push(Did {
                        label,
                        ..Did::it(kind)
                    });
                    change.push(action.clone());
                }
            }
            "markRead" if prior.unread => {
                did.push(Did::it(kind));
                change.push(action.clone());
            }
            "star" if !prior.starred => {
                did.push(Did::it(kind));
                change.push(action.clone());
            }
            "junk" if has("SPAM") => {}
            "archive" | "junk" | "snooze" => {
                if kind == "snooze" && !news {
                    continue;
                }
                match may_leave(kind, has("INBOX"), taken.as_ref(), opened) {
                    Ok(()) if kind == "snooze" => {
                        snooze = when::parse(value).map(|u| u.after(&local(run.now)));
                        did.push(Did {
                            until: snooze,
                            ..Did::it(kind)
                        });
                    }
                    Ok(()) => {
                        did.push(Did::it(kind));
                        change.push(action.clone());
                    }
                    Err(why) => did.extend(why.map(|why| Did::not(kind, why))),
                }
            }
            "remind" if !run.existing && !has("SPAM") && !has("TRASH") => {
                let days = value.parse().unwrap_or(1);
                did.push(remind(
                    tx,
                    msg,
                    when::morning_in(&local(run.now), days),
                    run.now,
                )?);
            }
            "notify" if news => {
                did.push(Did::it(kind));
                done.notices.push(Notice {
                    account_id: account.clone(),
                    thread_id: msg.thread_id.clone(),
                    message_id: msg.id.clone(),
                    from: if msg.from_name.trim().is_empty() {
                        msg.from_email.clone()
                    } else {
                        msg.from_name.clone()
                    },
                    subject: msg.subject.clone(),
                    in_inbox: true,
                    is_vip: false,
                    code: None,
                });
            }
            "draftReply" if news && !run.ai => {
                did.push(Did::not(kind, "no AI was allowed to write it"));
            }
            "draftReply" if news => {
                did.push(Did::it(kind));
                done.replies = true;
            }
            _ => {}
        }
    }

    change_labels(tx, rule, msg, &gesture, &change, prior)?;
    if let Some(wake_at) = snooze {
        let target = GestureTarget {
            account_id: account.clone(),
            thread_id: msg.thread_id.clone(),
        };
        crate::snooze::snooze_set_account(
            tx,
            account,
            &[target],
            &gesture,
            wake_at,
            run.wake_unread,
        )?;
    }
    if did
        .iter()
        .any(|d| d.kind == "draftReply" && d.not.is_none())
    {
        let archived = did.iter().any(|d| d.kind == "archive" && d.not.is_none());
        tx.execute(
            "INSERT OR REPLACE INTO rule_replies (account_id,thread_id,rule_id,message_id,archived) \
             VALUES (?,?,?,?,?)",
            params![account, msg.thread_id, rule.id, msg.id, archived],
        )?;
    }
    if !did.is_empty() {
        write_down(tx, rule, msg, &did, reason, &gesture, run.now)?;
        done.threads.push(msg.thread_id.clone());
    }
    Ok(true)
}

fn local(ms: i64) -> chrono::DateTime<chrono::Local> {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(chrono::Local::now)
}

/// Change the labels here and queue the same for the server, with what an undo
/// needs.
fn change_labels(
    tx: &Transaction<'_>,
    rule: &MailRule,
    msg: &RuleMessage,
    gesture: &str,
    change: &[RuleAction],
    prior: actions::PriorMessage,
) -> Result<()> {
    let diff = diff_for(change, &prior.labels);
    if diff.add.is_empty() && diff.remove.is_empty() {
        return Ok(());
    }
    let account = &msg.account_id;
    actions::apply_message_diff(
        tx,
        account,
        &msg.thread_id,
        &msg.id,
        &diff.add,
        &diff.remove,
    )?;
    let ids = vec![msg.id.clone()];
    let payload = serde_json::json!({
        "ids": ids,
        "add": diff.add,
        "remove": diff.remove,
        "ruleId": rule.id,
        "ruleRevision": rule.revision,
        "accountId": account,
    });
    let previous = PreviousState {
        touched: diff.add.iter().chain(&diff.remove).cloned().collect(),
        messages: vec![prior],
    };
    let op = crate::db::outbox::NewOp {
        account_id: account.clone(),
        kind: "rule_apply".into(),
        payload: payload.to_string(),
        undo_group: Some(gesture.into()),
        operation_key: Some(super::rule_operation_key(
            account,
            &rule.id,
            rule.revision,
            &ids,
        )),
        previous_state_json: previous.to_json(),
        summary_action: Some(format!("Rule: {}", rule.name)),
        ..Default::default()
    };
    crate::db::outbox::insert_op(tx, &op)?;
    Ok(())
}

/// Whether a message may leave the inbox. `Err` says why not, or nothing when
/// it had left already and nobody wanted anything else.
fn may_leave(
    kind: &str,
    in_inbox: bool,
    taken: Option<&(String, String)>,
    opened: bool,
) -> Result<(), Option<String>> {
    match taken {
        Some((by, how)) if how == "snooze" => return Err(Some(format!("“{by}” had snoozed it"))),
        Some((by, how)) if kind == "snooze" => {
            let how = if how == "junk" {
                "moved it to Junk"
            } else {
                "archived it"
            };
            return Err(Some(format!("“{by}” had {how}")));
        }
        _ => {}
    }
    if kind != "junk" && !in_inbox {
        return Err(None);
    }
    if opened {
        return Err(Some("you had opened it".into()));
    }
    Ok(())
}

/// The rule that took a message out of the inbox, and how.
fn taken_by(
    tx: &Transaction<'_>,
    account: &str,
    message: &str,
) -> Result<Option<(String, String)>> {
    Ok(tx
        .query_row(
            &format!("SELECT r.name, json_extract(d.value,'$.kind') {DID_TO} \
               AND json_extract(d.value,'$.kind') IN ('archive','junk','snooze') ORDER BY l.id LIMIT 1"),
            [account, message],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Everything rules did to one message that still stands.
const DID_TO: &str = "FROM rule_log l JOIN mail_rules r ON r.account_id=l.account_id AND r.id=l.rule_id, json_each(l.did) d \
   WHERE l.account_id=? AND l.message_id=? AND l.undone_at IS NULL AND json_extract(d.value,'$.not') IS NULL";

fn read_by_rule(tx: &Transaction<'_>, account: &str, message: &str) -> Result<bool> {
    Ok(tx.query_row(
        &format!("SELECT EXISTS (SELECT 1 {DID_TO} AND json_extract(d.value,'$.kind')='markRead')"),
        [account, message],
        |r| r.get(0),
    )?)
}

/// Whether a rule took a message out of the inbox, and not the user.
pub(super) fn left_by_rule(tx: &Transaction<'_>, account: &str, message: &str) -> Result<bool> {
    Ok(taken_by(tx, account, message)?.is_some())
}

/// Remind unless somebody answers first. The user's own reminder stays.
fn remind(tx: &Transaction<'_>, msg: &RuleMessage, at: i64, now: i64) -> Result<Did> {
    let (account, thread) = (&msg.account_id, &msg.thread_id);
    let there: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM reminders WHERE account_id=? AND thread_id=? AND completed_at IS NULL)",
        [account, thread],
        |r| r.get(0),
    )?;
    if there {
        return Ok(Did::not("remind", "there was a reminder already"));
    }
    if msg.is_mine {
        reminders::upsert_conn(tx, account, thread, at, true, now)?;
    } else {
        reminders::until_answered_conn(tx, account, thread, at, now)?;
    }
    Ok(Did {
        until: Some(at),
        ..Did::it("remind")
    })
}

fn label_name(tx: &Transaction<'_>, account: &str, label: &str) -> Result<Option<String>> {
    Ok(tx
        .query_row(
            "SELECT name FROM labels WHERE account_id=? AND id=?",
            [account, label],
            |r| r.get(0),
        )
        .optional()?)
}

/// Turn a rule off that can't do its work, and say why.
fn stop(tx: &Transaction<'_>, rule: &MailRule, why: &str) -> Result<()> {
    tx.execute(
        "UPDATE mail_rules SET enabled=0, last_error=? WHERE account_id=? AND id=?",
        [why, &rule.account_id, &rule.id],
    )?;
    Ok(())
}

fn write_down(
    tx: &Transaction<'_>,
    rule: &MailRule,
    msg: &RuleMessage,
    did: &[Did],
    reason: Option<&str>,
    gesture: &str,
    now: i64,
) -> Result<()> {
    tx.execute("DELETE FROM rule_log WHERE at<?", [now - KEPT])?;
    let exact = || super::why(rule, msg);
    tx.execute(
        "INSERT INTO rule_log (account_id,rule_id,message_id,thread_id,at,did,reason,by_ai,gesture) \
         VALUES (?,?,?,?,?,?,?,?,?)",
        params![
            msg.account_id,
            rule.id,
            msg.id,
            msg.thread_id,
            now,
            serde_json::to_string(did)?,
            reason.map_or_else(exact, str::to_string),
            reason.is_some(),
            gesture
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_rule_that_takes_it_out_of_the_inbox_counts() {
        let by = |how: &str| Some(("News".to_string(), how.to_string()));
        let left = |kind, taken: Option<(String, String)>| {
            may_leave(kind, taken.is_none(), taken.as_ref(), false)
        };
        assert_eq!(left("archive", None), Ok(()));
        assert_eq!(left("archive", by("archive")), Err(None), "both wanted it");
        let why = Some("“News” had archived it".to_string());
        assert_eq!(left("snooze", by("archive")), Err(why));
        let why = Some("“News” had snoozed it".to_string());
        assert_eq!(left("archive", by("snooze")), Err(why.clone()));
        assert_eq!(left("snooze", by("snooze")), Err(why));
        assert_eq!(left("junk", by("archive")), Ok(()));
        // It never was in the inbox.
        assert_eq!(may_leave("snooze", false, None, false), Err(None));
        let why = Some("you had opened it".to_string());
        assert_eq!(may_leave("archive", true, None, true), Err(why));
    }
}
