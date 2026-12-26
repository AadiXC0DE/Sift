//! One place that knows how a Gmail label is written on both sides.
//!
//! Gmail sends a label as an item of `X-GM-LABELS` and as a folder in `LIST`,
//! both in modified UTF-7. Sift keeps `imap:<name>` with the name decoded, and
//! the REST ids (`INBOX`, `STARRED`, …) for Gmail's own labels. Every id comes
//! from here and every label on the wire is written here, encoded and quoted
//! once.
use super::conn::imap_quote;
use super::proto::{decode_utf7_mailbox, encode_utf7_mailbox};

const PREFIX: &str = "imap:";

/// Gmail's own labels: the id Sift uses and the name on the wire.
const SYSTEM: [(&str, &str); 8] = [
    ("INBOX", "\\Inbox"),
    ("SENT", "\\Sent"),
    ("DRAFT", "\\Draft"),
    ("STARRED", "\\Starred"),
    ("IMPORTANT", "\\Important"),
    ("TRASH", "\\Trash"),
    ("SPAM", "\\Spam"),
    ("MUTED", "\\Muted"),
];

/// The id of the user label with this (decoded) name.
pub fn id_of(name: &str) -> String {
    format!("{PREFIX}{name}")
}

/// The decoded name of a user label. A label that waits to be created has its
/// name after `sift-local:<account>:`.
pub fn name_of(id: &str) -> &str {
    if let Some(name) = id.strip_prefix(PREFIX) {
        return name;
    }
    id.strip_prefix("sift-local:")
        .and_then(|rest| rest.split_once(':'))
        .map_or(id, |(_, name)| name)
}

/// The id of one item of `X-GM-LABELS`, or `None` for a message flag, which is
/// no label.
pub fn id_from_wire(item: &str) -> Option<String> {
    if let Some((id, _)) = SYSTEM
        .iter()
        .find(|(_, wire)| wire.eq_ignore_ascii_case(item))
    {
        return Some(id.to_string());
    }
    if ["\\Seen", "\\Flagged", "\\Deleted", "\\Recent"]
        .iter()
        .any(|flag| flag.eq_ignore_ascii_case(item))
    {
        return None;
    }
    Some(id_of(&decode_utf7_mailbox(item)))
}

/// A label id as an item of `X-GM-LABELS`, ready to send.
pub fn to_wire(id: &str) -> String {
    match SYSTEM.iter().find(|(system, _)| *system == id) {
        Some((_, wire)) => wire.to_string(),
        None => imap_quote(&encode_utf7_mailbox(name_of(id))),
    }
}

/// Whether this id names one of the user's own labels.
pub fn is_user_label(id: &str) -> bool {
    id != "UNREAD" && !SYSTEM.iter().any(|(system, _)| *system == id)
}

/// An id as versions before 2.2 stored it on a message: the name as it was on
/// the wire, without the prefix. Migration 0025 runs this over every stored id;
/// one that is right already stays as it is.
pub fn repaired_id(stored: &str) -> String {
    if !is_user_label(stored)
        || [PREFIX, "sift-local:", "name:"]
            .iter()
            .any(|prefix| stored.starts_with(prefix))
    {
        return stored.to_string();
    }
    id_of(&decode_utf7_mailbox(stored))
}

/// [`repaired_id`] over a stored JSON document: a plain list of ids, or objects
/// that name labels under one of the keys Sift has used for them.
pub fn repaired_json(stored: &str) -> String {
    use serde_json::Value;
    fn ids(list: &mut Vec<Value>) {
        let mut seen = std::collections::HashSet::new();
        for item in list.iter_mut() {
            if let Some(id) = item.as_str() {
                *item = Value::String(repaired_id(id));
            }
        }
        list.retain(|item| seen.insert(item.to_string()));
    }
    fn walk(value: &mut Value) {
        match value {
            Value::Array(list) => list.iter_mut().for_each(walk),
            Value::Object(map) => {
                for (key, value) in map.iter_mut() {
                    match (key.as_str(), value) {
                        ("add" | "remove" | "labels" | "touched", Value::Array(list)) => ids(list),
                        ("labelId", Value::String(id)) => *id = repaired_id(id),
                        (_, value) => walk(value),
                    }
                }
            }
            _ => {}
        }
    }
    let Ok(mut value) = serde_json::from_str::<Value>(stored) else {
        return stored.to_string();
    };
    match &mut value {
        Value::Array(list) if list.iter().all(Value::is_string) => ids(list),
        other => walk(other),
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_goes_out_and_comes_back_as_itself() {
        for (name, wire) in [
            ("Receipts", r#""Receipts""#),
            ("Weekly Reports", r#""Weekly Reports""#),
            ("Clients/Acme", r#""Clients/Acme""#),
            ("Büro", r#""B&APw-ro""#),
            ("R&D", r#""R&-D""#),
            ("🧾 Belege", r#""&2D7d,g- Belege""#),
            (r#"the "best" one"#, r#""the \"best\" one""#),
            (r"a\b", r#""a\\b""#),
            // An older version made these in Gmail. They are labels like any
            // other, with a name that starts with "imap:".
            ("imap:Receipts", r#""imap:Receipts""#),
        ] {
            let id = id_of(name);
            assert_eq!(to_wire(&id), wire);
            // As the response parser hands it over: unquoted, still encoded.
            let item = wire[1..wire.len() - 1]
                .replace("\\\"", "\"")
                .replace("\\\\", "\\");
            assert_eq!(id_from_wire(&item).as_deref(), Some(id.as_str()));
            assert_eq!(name_of(&id), name);
        }
        assert_eq!(to_wire("INBOX"), "\\Inbox");
        assert_eq!(id_from_wire("\\Important").as_deref(), Some("IMPORTANT"));
        assert_eq!(id_from_wire("\\Seen"), None);
        // Gmail lets nobody take this away from the user's own label.
        assert_eq!(id_from_wire("Important").as_deref(), Some("imap:Important"));
        assert_eq!(to_wire("sift-local:acc-1:Sift/Snoozed"), "\"Sift/Snoozed\"");
    }

    #[test]
    fn stored_ids_are_repaired_once() {
        for (old, new) in [
            ("Receipts", "imap:Receipts"),
            ("B&APw-ro", "imap:Büro"),
            ("Büro", "imap:Büro"),
            ("imap:Receipts", "imap:Receipts"),
            ("INBOX", "INBOX"),
            ("UNREAD", "UNREAD"),
            ("name:Sift/Snoozed", "name:Sift/Snoozed"),
        ] {
            assert_eq!(repaired_id(old), new);
            assert_eq!(repaired_id(new), new);
        }
        assert_eq!(
            repaired_json(r#"["INBOX","Receipts","imap:Receipts"]"#),
            r#"["INBOX","imap:Receipts"]"#
        );
        assert_eq!(
            repaired_json(r#"{"ids":["m1"],"add":["Receipts"],"remove":["INBOX"]}"#),
            r#"{"add":["imap:Receipts"],"ids":["m1"],"remove":["INBOX"]}"#
        );
        assert_eq!(
            repaired_json(r#"[{"kind":"addLabel","labelId":"Receipts"}]"#),
            r#"[{"kind":"addLabel","labelId":"imap:Receipts"}]"#
        );
        assert_eq!(
            repaired_json(r#"{"messages":[{"id":"m1","labels":["Receipts"]}]}"#),
            r#"{"messages":[{"id":"m1","labels":["imap:Receipts"]}]}"#
        );
        assert_eq!(repaired_json("not json"), "not json");
    }
}
