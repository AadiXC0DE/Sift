//! The user's setup as one file they can read, keep and take along: settings,
//! themes, actions, shortcuts, snippets and inbox tabs.
//!
//! It holds no mail, no accounts, no addresses and no sign-ins, so it can be
//! shared or kept in a repository of dotfiles. What belongs to one computer or
//! to one account stays behind.

use crate::db::Db;
use crate::dto::Snippet;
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
    "notificationsMutedAccounts",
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
    Ok(())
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
        tabs::save(&old, vec![tab("t1", "Clients", "from:acme.com")])
            .await
            .unwrap();
        let file = export(&old).await.unwrap();
        for private in ["ada@", "acc-secret", "codex", "keepRunning"] {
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
        // Twice is the same as once.
        import(&new, &file).await.unwrap();
        assert_eq!(tabs::load(&new).await.unwrap(), names);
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
        ] {
            assert!(import(&db, &bad).await.is_err(), "{bad}");
        }
        assert_eq!(db.settings_get().await.unwrap().theme, "system");
    }
}
