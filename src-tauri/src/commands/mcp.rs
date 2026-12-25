//! Whether other AI apps on this computer may use Sift. See `mcp.rs`.

use crate::app_state::AppState;
use crate::errors::SiftError;
use crate::mcp::{self, LastUse};
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    allowed: bool,
    /// What the other app has to start, followed by `mcp`.
    program: String,
    last_use: Option<LastUse>,
}

#[tauri::command]
pub async fn mcp_status(state: State<'_, AppState>) -> Result<McpStatus, SiftError> {
    // An AppImage runs from a temporary folder; its own file is named here.
    let program = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| "sift".into());
    Ok(McpStatus {
        allowed: mcp::is_allowed(&state.db).await?,
        program: program.to_string_lossy().into_owned(),
        last_use: mcp::last_use(&state.db).await?,
    })
}

#[tauri::command]
pub async fn mcp_allow(state: State<'_, AppState>, on: bool) -> Result<McpStatus, SiftError> {
    mcp::allow(&state.db, on).await?;
    mcp_status(state).await
}
