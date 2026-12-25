//! Which AI is connected. The choice is a setting; its secret is in the
//! system keychain and never leaves Rust.

use super::failed;
use crate::db::Db;
use crate::errors::SiftError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    /// The user's ChatGPT plan, through “Continue with ChatGPT”.
    Chatgpt,
    /// The user's Claude plan, through the Claude Code they installed.
    ClaudeCode,
    /// The user's ChatGPT plan, through the Codex they installed.
    Codex,
    Anthropic,
    Openai,
    Gemini,
    /// Any OpenAI-compatible address, usually on this computer.
    Local,
}

impl Provider {
    pub fn secret_key(self) -> &'static str {
        match self {
            Self::Chatgpt => "ai:chatgpt",
            Self::ClaudeCode => "ai:claude_code",
            Self::Codex => "ai:codex",
            Self::Anthropic => "ai:anthropic",
            Self::Openai => "ai:openai",
            Self::Gemini => "ai:gemini",
            Self::Local => "ai:local",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiConfig {
    pub provider: Option<Provider>,
    pub model: String,
    /// Only for `Local`.
    pub base_url: String,
    /// The account that is connected, for display.
    pub account: String,
    /// How the user says they write, in their own words.
    pub style: String,
    /// Mail accounts whose messages are never sent to a model.
    pub excluded_accounts: Vec<String>,
    /// Have replies ready when the user opens mail from a person.
    pub ready_replies: bool,
}

const KEY: &str = "ai";

impl AiConfig {
    pub async fn load(db: &Db) -> Result<Self, SiftError> {
        let stored = db
            .setting_get_raw(KEY)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        Ok(stored
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default())
    }

    pub async fn save(&self, db: &Db) -> Result<(), SiftError> {
        db.setting_set_raw(KEY, &serde_json::to_string(self).unwrap_or_default())
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))
    }

    /// Refuse an account the user keeps away from AI.
    pub fn check_account(&self, account_id: &str) -> Result<(), SiftError> {
        if self.excluded_accounts.iter().any(|id| id == account_id) {
            return Err(failed("You’ve turned AI off for this account.", false));
        }
        Ok(())
    }
}

/// Whether an address can only be reached from this computer.
pub fn is_this_computer(base: &str) -> bool {
    let url = url::Url::parse(base).ok();
    let host = url.as_ref().and_then(|u| u.host_str());
    matches!(host, Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// A local model's address. Plain HTTP is only accepted on this computer:
/// anywhere else it would put mail on the network unencrypted.
pub fn check_base_url(raw: &str) -> Result<String, SiftError> {
    let invalid = || {
        failed(
            "Enter an address such as http://localhost:11434/v1. Addresses on other computers must start with https://.",
            false,
        )
    };
    let url = url::Url::parse(raw.trim()).map_err(|_| invalid())?;
    let here = is_this_computer(url.as_str());

    if url.scheme() != "https" && !(url.scheme() == "http" && here) {
        return Err(invalid());
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_is_only_for_this_computer() {
        assert_eq!(
            check_base_url(" http://localhost:11434/v1/ ").unwrap(),
            "http://localhost:11434/v1"
        );
        assert!(check_base_url("https://llm.example.com/v1").is_ok());
        for bad in [
            "http://192.168.1.5:11434/v1",
            "http://localhost.evil.com",
            "file:///etc",
            "localhost:11434",
        ] {
            assert!(check_base_url(bad).is_err(), "{bad}");
        }
    }
}
