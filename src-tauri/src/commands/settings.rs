use crate::app_state::AppState;
use crate::dto::{Settings, Snippet};
use crate::errors::SiftError;
use tauri::State;

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Result<Settings, SiftError> {
    state
        .db
        .settings_get()
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))
}

#[tauri::command]
pub async fn settings_set(
    state: State<'_, AppState>,
    patch: serde_json::Value,
) -> Result<Settings, SiftError> {
    let failed = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    let settings = state.db.settings_set(patch.clone()).await.map_err(failed)?;
    crate::faces::settings_changed(&state.db, &patch)
        .await
        .map_err(failed)?;
    if patch.get(crate::at_hand::SETTING).is_some() {
        crate::at_hand::store::follow_setting(&state.db).await?;
    }
    Ok(settings)
}

#[tauri::command]
pub async fn shortcuts_get(state: State<'_, AppState>) -> Result<serde_json::Value, SiftError> {
    let s: Option<String> = state
        .db
        .read(|c| {
            let mut v: Option<String> = None;
            if let Ok(mut st) = c.prepare("SELECT value FROM settings WHERE key='shortcuts'") {
                if let Ok(mut rows) = st.query([]) {
                    if let Ok(Some(r)) = rows.next() {
                        v = r.get(0).ok();
                    }
                }
            }
            Ok(v)
        })
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(s.and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_else(crate::keymap_default))
}

#[tauri::command]
pub async fn shortcuts_set(
    state: State<'_, AppState>,
    keymap: serde_json::Value,
) -> Result<serde_json::Value, SiftError> {
    let json = serde_json::to_string(&keymap).unwrap_or_default();
    state
        .db
        .write(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO settings (key,value) VALUES ('shortcuts',?)",
                rusqlite::params![json],
            )?;
            Ok(())
        })
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(keymap)
}

/// Write the user's setup to a file they choose. False when they chose none.
#[tauri::command]
pub async fn setup_export(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, SiftError> {
    use tauri_plugin_dialog::DialogExt;
    let text = crate::portable::export(&state.db).await?;
    let (tell, told) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Sift setup", &["json"])
        .set_file_name("sift-setup.json")
        .save_file(move |path| {
            let _ = tell.send(path);
        });
    let Some(path) = chosen(told).await else {
        return Ok(false);
    };
    std::fs::write(path, text)?;
    Ok(true)
}

/// Take over the setup in a file the user chooses. False when they chose none.
#[tauri::command]
pub async fn setup_import(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, SiftError> {
    use tauri_plugin_dialog::DialogExt;
    let (tell, told) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Sift setup", &["json"])
        .pick_file(move |path| {
            let _ = tell.send(path);
        });
    let Some(path) = chosen(told).await else {
        return Ok(false);
    };
    // Something this large is no setup, and is refused like any other file.
    let small = std::fs::metadata(&path)?.len() <= crate::portable::LARGEST;
    let bytes = if small { std::fs::read(&path)? } else { vec![] };
    let text = String::from_utf8_lossy(&bytes);
    // Windows Notepad may put a mark before the text.
    crate::portable::import(&state.db, text.trim_start_matches('\u{feff}')).await?;
    crate::at_hand::store::follow_setting(&state.db).await?;
    Ok(true)
}

async fn chosen(
    told: tokio::sync::oneshot::Receiver<Option<tauri_plugin_dialog::FilePath>>,
) -> Option<std::path::PathBuf> {
    told.await.ok()??.into_path().ok()
}

const SNIPPETS_KEY: &str = "snippets";
const MAX_SNIPPETS: usize = 500;
const MAX_SNIPPET_BYTES: usize = 64 * 1024;

#[tauri::command]
pub async fn snippets_get(state: State<'_, AppState>) -> Result<Vec<Snippet>, SiftError> {
    let stored = state
        .db
        .setting_get_raw(SNIPPETS_KEY)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(stored
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

/// Replace the whole list. Names are what `;` completes, so they are unique and
/// contain no spaces.
#[tauri::command]
pub async fn snippets_set(
    state: State<'_, AppState>,
    snippets: Vec<Snippet>,
) -> Result<Vec<Snippet>, SiftError> {
    let clean = normalize_snippets(snippets)?;
    let json = serde_json::to_string(&clean).unwrap_or_default();
    state
        .db
        .setting_set_raw(SNIPPETS_KEY, &json)
        .await
        .map_err(|e| SiftError::app("db", e.to_string(), false))?;
    Ok(clean)
}

pub(crate) fn normalize_snippets(snippets: Vec<Snippet>) -> Result<Vec<Snippet>, SiftError> {
    let invalid = |message: String| SiftError::app("snippet_invalid", message, false);
    if snippets.len() > MAX_SNIPPETS {
        return Err(invalid(format!(
            "Sift keeps up to {MAX_SNIPPETS} snippets."
        )));
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(snippets.len());
    for s in snippets {
        let name = s.name.trim().to_lowercase();
        if name.is_empty() || name.contains(char::is_whitespace) || name.contains(';') {
            return Err(invalid(
                "Give the snippet a one-word name, such as intro.".into(),
            ));
        }
        if s.body.trim().is_empty() {
            return Err(invalid(format!("“{name}” has no text yet.")));
        }
        if s.body.len() > MAX_SNIPPET_BYTES {
            return Err(invalid(format!("“{name}” is too long.")));
        }
        if !seen.insert(name.clone()) {
            return Err(invalid(format!("There are two snippets named “{name}”.")));
        }
        out.push(Snippet {
            name,
            body: s.body,
            subject: s.subject.trim().chars().take(200).collect(),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet(name: &str, body: &str) -> Snippet {
        Snippet {
            name: name.into(),
            body: body.into(),
            subject: String::new(),
        }
    }

    #[test]
    fn snippets_are_normalized_and_validated() {
        let ok = normalize_snippets(vec![
            snippet(" Thanks ", "Thank you!"),
            snippet("intro", "Hi"),
        ]);
        let names: Vec<_> = ok.unwrap().into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["intro", "thanks"]);
        for bad in [
            vec![snippet("two words", "x")],
            vec![snippet("", "x")],
            vec![snippet("empty", "  ")],
            vec![snippet("a", "x"), snippet("A", "y")],
        ] {
            assert!(normalize_snippets(bad).is_err());
        }
    }
}
