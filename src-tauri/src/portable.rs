//! The user's setup as one file they can read, keep and take along: settings,
//! themes, actions, shortcuts, snippets, inbox tabs, rules, and the addresses
//! they write from with their signatures.
//!
//! It holds no mail and no sign-ins. What belongs to one computer stays behind.
//! An account is named only when it has a signature or a second address.

use crate::addresses::setup as addresses;
use crate::db::Db;
use crate::dto::{MailRule, RuleAction, RuleCondition, Snippet};
use crate::errors::SiftError;
use crate::tabs::{self, Tab};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const FORMAT: &str = "sift-setup";
const VERSION: u32 = 1;
/// Far more than anybody's setup, and small enough to read at once.
pub const LARGEST: u64 = 4 * 1024 * 1024;

/// Settings about this computer, these accounts, or what already happened.
const LEFT_BEHIND: &[&str] = &[
    "keepRunning",
    // Under the ids of accounts, with the names of their labels.
    "labelColors",
    "notificationsMutedAccounts",
    "notificationsPausedUntil",
    "remoteContentChoicePending",
    "updatesLastCheckAt",
    "updatesLastCheckState",
    "updatesLastCheckVersion",
    "updatesLastCheckError",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Setup {
    format: String,
    version: u32,
    #[serde(default)]
    settings: Map<String, Value>,
    #[serde(default)]
    shortcuts: Option<Value>,
    #[serde(default)]
    snippets: Vec<Snippet>,
    #[serde(default)]
    tabs: Vec<Tab>,
    #[serde(default)]
    rules: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    addresses: Vec<addresses::Writer>,
}

/// A rule without what belongs to an account: which one it was is only a
/// number, and labels go by their names.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Rule {
    /// The place of its account in the list of accounts, from 0.
    #[serde(default)]
    account: usize,
    name: String,
    #[serde(rename = "match")]
    match_mode: String,
    conditions: Vec<RuleCondition>,
    actions: Vec<Action>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Action {
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<String>,
}

/// What a label is before one of that name was found.
const NO_LABEL: &str = "-";

impl Rule {
    fn new(account: usize, rule: MailRule, labels: &[(String, String)]) -> Self {
        let name = |id: &str| labels.iter().find(|(own, _)| own == id);
        let action = |a: RuleAction| Action {
            label: a.label_id.and_then(|id| name(&id)).map(|(_, n)| n.clone()),
            kind: a.kind,
            value: a.value,
        };
        Self {
            account,
            name: rule.name,
            match_mode: rule.match_mode,
            conditions: rule.conditions,
            actions: rule.actions.into_iter().map(action).collect(),
        }
    }

    /// As it is stored for one account. Always off: what a file says must not
    /// start to move mail, or to send it to an AI, by being read.
    fn stored(&self, account_id: &str, labels: &[(String, String)]) -> MailRule {
        let id = |name: &str| {
            let same = |(_, own): &&(String, String)| own.to_lowercase() == name.to_lowercase();
            labels.iter().find(same).map(|(id, _)| id.clone())
        };
        let action = |a: &Action| RuleAction {
            kind: a.kind.clone(),
            label_id: a.label.as_deref().and_then(id),
            value: a.value.clone(),
        };
        MailRule {
            account_id: account_id.into(),
            name: self.name.clone(),
            match_mode: self.match_mode.clone(),
            conditions: self.conditions.clone(),
            actions: self.actions.iter().map(action).collect(),
            ..Default::default()
        }
    }

    /// Checked as if every label were there.
    fn check(&self) -> Result<(), SiftError> {
        let any: Vec<(String, String)> = self
            .actions
            .iter()
            .filter_map(|a| a.label.clone())
            .map(|name| (NO_LABEL.into(), name))
            .collect();
        crate::db::rules::validate(&self.stored("", &any))
            .map_err(|e| unreadable(format!("The rule “{}” can’t be used. {e}", self.name)))
    }
}

/// The labels of an account, by id and name.
async fn labels_of(db: &Db, account_id: &str) -> Result<Vec<(String, String)>, SiftError> {
    let labels = db.labels_list(account_id).await.map_err(db_error)?;
    Ok(labels.into_iter().map(|l| (l.id, l.name)).collect())
}

/// The rules the user wrote. Those that a button made for one sender, to block
/// them or to archive what they send, are about people and stay behind.
async fn rules_of_all(db: &Db) -> Result<Vec<Rule>, SiftError> {
    let mut all = Vec::new();
    let accounts = db.accounts_list().await.map_err(db_error)?;
    for (place, account) in accounts.iter().enumerate() {
        let labels = labels_of(db, &account.id).await?;
        for rule in db.rules_list(&account.id).await.map_err(db_error)? {
            if !rule.id.starts_with("block-") && !rule.id.starts_with("cleanup-") {
                all.push(Rule::new(place, rule, &labels));
            }
        }
    }
    Ok(all)
}

/// Add the rules of a file, each to the account in the same place, or to the
/// first. One with a name that is there replaces it, unless they are the same.
async fn add_rules(db: &Db, rules: Vec<Rule>) -> Result<(), SiftError> {
    let accounts = db.accounts_list().await.map_err(db_error)?;
    let Some(first) = accounts.first() else {
        return Ok(());
    };
    for rule in rules {
        let account = accounts.get(rule.account).unwrap_or(first);
        let labels = labels_of(db, &account.id).await?;
        let own = db.rules_list(&account.id).await.map_err(db_error)?;
        let mut new = rule.stored(&account.id, &labels);
        let same = |r: &&MailRule| r.name.to_lowercase() == new.name.to_lowercase();
        match own.iter().find(same) {
            Some(old)
                if (&old.match_mode, &old.conditions, &old.actions)
                    == (&new.match_mode, &new.conditions, &new.actions) =>
            {
                continue
            }
            Some(old) => new.id = old.id.clone(),
            None => new.id = format!("rule-{}", uuid::Uuid::now_v7()),
        }
        let missing = rule
            .actions
            .iter()
            .zip(&new.actions)
            .find(|(a, b)| a.kind == "addLabel" && b.label_id.is_none());
        let missing = missing.and_then(|(a, _)| a.label.clone());
        let (account_id, id) = (new.account_id.clone(), new.id.clone());
        db.rule_upsert(new, None).await.map_err(db_error)?;
        if let Some(name) = missing {
            let why = format!("There is no label “{name}” here. Choose one.");
            db.rule_disable(&account_id, &id, &why)
                .await
                .map_err(db_error)?;
        }
    }
    Ok(())
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

fn unreadable(message: impl Into<String>) -> SiftError {
    SiftError::app("setup_invalid", message, false)
}

async fn stored<T: serde::de::DeserializeOwned>(
    db: &Db,
    key: &str,
) -> Result<Option<T>, SiftError> {
    let raw = db.setting_get_raw(key).await.map_err(db_error)?;
    Ok(raw.and_then(|json| serde_json::from_str(&json).ok()))
}

pub async fn export(db: &Db) -> Result<String, SiftError> {
    let settings = db.settings_get().await.map_err(db_error)?;
    let Ok(Value::Object(mut settings)) = serde_json::to_value(settings) else {
        return Err(unreadable("The settings couldn’t be read."));
    };
    settings.retain(|key, _| !LEFT_BEHIND.contains(&key.as_str()));
    let setup = Setup {
        format: FORMAT.into(),
        version: VERSION,
        settings,
        shortcuts: stored(db, "shortcuts").await?,
        snippets: stored(db, "snippets").await?.unwrap_or_default(),
        tabs: tabs::load(db).await.map_err(db_error)?,
        rules: rules_of_all(db).await?,
        addresses: addresses::export(db).await?,
    };
    serde_json::to_string_pretty(&setup)
        .map(|text| text + "\n")
        .map_err(|e| unreadable(e.to_string()))
}

/// Take over what is in a file. Everything is checked before the first change,
/// by the same rules as when the user enters it. Snippets and tabs that are
/// here and not in the file stay.
pub async fn import(db: &Db, text: &str) -> Result<(), SiftError> {
    let setup: Setup = serde_json::from_str(text)
        .map_err(|_| unreadable("This file isn’t a Sift setup, or it is damaged."))?;
    if setup.format != FORMAT {
        return Err(unreadable("This file isn’t a Sift setup."));
    }
    if setup.version > VERSION {
        return Err(unreadable(
            "This file is from a newer Sift. Update this one first.",
        ));
    }
    let mut settings = setup.settings;
    settings.retain(|key, _| !LEFT_BEHIND.contains(&key.as_str()));
    db.settings_check(&Value::Object(settings.clone()))
        .await
        .map_err(|_| unreadable("A setting in this file has a value Sift doesn’t know."))?;

    let mut snippets: Vec<Snippet> = stored(db, "snippets").await?.unwrap_or_default();
    let names: Vec<String> = setup
        .snippets
        .iter()
        .map(|s| s.name.to_lowercase())
        .collect();
    snippets.retain(|s| !names.contains(&s.name.to_lowercase()));
    snippets.extend(setup.snippets);
    let snippets = crate::commands::settings::normalize_snippets(snippets)?;

    let mut all = tabs::load(db).await.map_err(db_error)?;
    let names: Vec<String> = setup.tabs.iter().map(|t| t.name.to_lowercase()).collect();
    all.retain(|t| {
        !names.contains(&t.name.to_lowercase()) && !setup.tabs.iter().any(|n| n.id == t.id)
    });
    all.extend(setup.tabs);
    let all = tabs::check(all)?;
    for rule in &setup.rules {
        rule.check()?;
    }
    let writers = addresses::check(setup.addresses)?;

    tabs::save(db, all).await?;
    db.setting_set_raw(
        "snippets",
        &serde_json::to_string(&snippets).unwrap_or_default(),
    )
    .await
    .map_err(db_error)?;
    if let Some(shortcuts) = setup.shortcuts {
        db.setting_set_raw("shortcuts", &shortcuts.to_string())
            .await
            .map_err(db_error)?;
    }
    db.settings_set(Value::Object(settings))
        .await
        .map_err(db_error)?;
    addresses::import(db, writers).await?;
    add_rules(db, setup.rules).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn open() -> (Db, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        (Db::open(dir.path()).unwrap(), dir)
    }

    fn snippet(name: &str, body: &str) -> Snippet {
        Snippet {
            name: name.into(),
            body: body.into(),
            subject: String::new(),
        }
    }

    fn tab(id: &str, name: &str, query: &str) -> Tab {
        serde_json::from_value(json!({ "id": id, "name": name, "query": query })).unwrap()
    }

    #[tokio::test]
    async fn a_setup_moves_to_another_computer_and_nothing_private_goes_along() {
        let (old, _a) = open().await;
        old.new_account("ada@example.com", None, None)
            .await
            .unwrap();
        old.settings_set(json!({
            "theme": "dark", "keepRunning": false,
            "notificationsMutedAccounts": ["acc-secret"],
            "notificationsPausedUntil": 4_000_000_000_000i64,
            "labelColors": { "acc-secret:Divorce": "rose" },
            "customActions": [{ "id": "1", "name": "File it", "steps": [] }],
        }))
        .await
        .unwrap();
        old.setting_set_raw(
            "shortcuts",
            r#"{"version":2,"preset":"gmail","overrides":{}}"#,
        )
        .await
        .unwrap();
        old.setting_set_raw("ai", r#"{"provider":"codex","account":"ada@example.com"}"#)
            .await
            .unwrap();
        let hi = serde_json::to_string(&[snippet("hi", "Hello")]).unwrap();
        old.setting_set_raw("snippets", &hi).await.unwrap();
        let mut clients = tab("t1", "Clients", "from:acme.com");
        clients.quiet = true;
        tabs::save(&old, vec![clients]).await.unwrap();
        let file = export(&old).await.unwrap();
        for private in [
            "ada@",
            "acc-secret",
            "Divorce",
            "PausedUntil",
            "codex",
            "keepRunning",
        ] {
            assert!(!file.contains(private), "{private}");
        }

        let (new, _b) = open().await;
        let own = serde_json::to_string(&[snippet("bye", "Bye"), snippet("Hi", "Old")]).unwrap();
        new.setting_set_raw("snippets", &own).await.unwrap();
        tabs::save(&new, vec![tab("t2", "Bills", "subject:invoice")])
            .await
            .unwrap();
        import(&new, &file).await.unwrap();
        let settings = new.settings_get().await.unwrap();
        assert_eq!(settings.theme, "dark");
        assert!(settings.keep_running, "that is about the other computer");
        assert_eq!(settings.custom_actions.len(), 1);
        let snippets: Vec<Snippet> = stored(&new, "snippets").await.unwrap().unwrap();
        let bodies: Vec<_> = snippets.iter().map(|s| s.body.as_str()).collect();
        assert_eq!(bodies, ["Bye", "Hello"]);
        let names: Vec<_> = tabs::load(&new).await.unwrap();
        assert_eq!(
            names.iter().map(|t| &t.name).collect::<Vec<_>>(),
            ["Bills", "Clients"]
        );
        assert!(!names[0].quiet && names[1].quiet);
        // Twice is the same as once.
        import(&new, &file).await.unwrap();
        assert_eq!(tabs::load(&new).await.unwrap(), names);
    }

    #[tokio::test]
    async fn rules_come_along_switched_off_and_without_accounts() {
        use crate::ai::config::{AiConfig, Provider};
        let label = |account: &str, id: &str, name: &str| crate::dto::Label {
            account_id: account.into(),
            id: id.into(),
            name: name.into(),
            kind: "user".into(),
            ..Default::default()
        };
        let ai = || AiConfig {
            provider: Some(Provider::Codex),
            ..Default::default()
        };
        let (old, _a) = open().await;
        let account = old
            .new_account("ada@example.com", None, None)
            .await
            .unwrap();
        let a = account.id.as_str();
        old.labels_upsert(&label(a, "Label_77", "Invoices"))
            .await
            .unwrap();
        ai().save(&old).await.unwrap();
        let rule = |name: &str, actions: Vec<RuleAction>| MailRule {
            account_id: a.into(),
            name: name.into(),
            enabled: true,
            match_mode: "all".into(),
            conditions: vec![RuleCondition::new("about", "means", "asks for an invoice")],
            actions,
            ..Default::default()
        };
        let reply = RuleAction::with("draftReply", "It goes out on Friday");
        let invoices = vec![RuleAction::new("addLabel", Some("Label_77")), reply.clone()];
        let save = |rule: MailRule| crate::rules::save(&old, rule, None, vec![], true);
        save(rule("Invoices", invoices)).await.unwrap();
        save(rule("Later", vec![RuleAction::with("snooze", "monday")]))
            .await
            .unwrap();
        crate::rules::block_sender(&old, a, "rob@example.org", None)
            .await
            .unwrap();
        let file = export(&old).await.unwrap();
        for private in ["ada@", "rob@", "Label_77", a, "codex"] {
            assert!(!file.contains(private), "{private}");
        }

        let (new, _b) = open().await;
        let b = new
            .new_account("bo@example.com", None, None)
            .await
            .unwrap()
            .id;
        ai().save(&new).await.unwrap();
        import(&new, &file).await.unwrap();
        let rules = new.rules_list(&b).await.unwrap();
        let names: Vec<_> = rules.iter().map(|r| (r.name.as_str(), r.enabled)).collect();
        assert_eq!(names, [("Invoices", false), ("Later", false)]);
        assert_eq!(rules[0].about(), Some("asks for an invoice"));
        assert_eq!(rules[0].actions[1], reply);
        assert_eq!(rules[0].actions[0].label_id, None);
        let why = rules[0].last_error.as_deref().unwrap();
        assert!(why.contains("“Invoices”"), "{why}");
        assert_eq!(rules[1].last_error, None);
        assert!(!AiConfig::load(&new).await.unwrap().runs_rules());

        // Where it came from it is the same rule, and stays on.
        import(&old, &file).await.unwrap();
        let rules = old.rules_list(a).await.unwrap();
        assert_eq!(rules.len(), 3);
        assert!(rules.iter().all(|r| r.enabled));
    }

    #[tokio::test]
    async fn a_file_with_something_wrong_changes_nothing() {
        let (db, _dir) = open().await;
        let good = json!({ "format": FORMAT, "version": 1, "settings": { "theme": "dark" } });
        let with = |key: &str, value: Value| {
            let mut file = good.clone();
            file[key] = value;
            file.to_string()
        };
        for bad in [
            "nonsense".to_string(),
            with("format", json!("sift-theme")),
            with("version", json!(2)),
            with(
                "settings",
                json!({ "theme": "dark", "splitInbox": "maybe" }),
            ),
            with("snippets", json!([{ "name": "two words", "body": "x" }])),
            with("tabs", json!([{ "id": "1", "name": "", "query": "x" }])),
            with(
                "rules",
                json!([{ "name": "x", "match": "all", "actions": [{ "kind": "forward", "value": "a@b.example" }],
                    "conditions": [{ "field": "subject", "op": "contains", "value": "x" }] }]),
            ),
        ] {
            assert!(import(&db, &bad).await.is_err(), "{bad}");
        }
        assert_eq!(db.settings_get().await.unwrap().theme, "system");
    }
}
