//! Which AI is connected. The choice is a setting; its secret is in the
//! system keychain and never leaves Rust.

use super::failed;
use crate::db::Db;
use crate::errors::SiftError;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    /// The user's ChatGPT plan, through “Continue with ChatGPT”.
    Chatgpt,
    /// The user's Claude plan, through the Claude Code they installed.
    ClaudeCode,
    /// The user's ChatGPT plan, through the Codex they installed.
    Codex,
    /// Whatever is connected to the OpenCode the user installed.
    Opencode,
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
            Self::Opencode => "ai:opencode",
            Self::Anthropic => "ai:anthropic",
            Self::Openai => "ai:openai",
            Self::Gemini => "ai:gemini",
            Self::Local => "ai:local",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Prepare new mail from people before the user looks: a line for the
    /// list, and replies.
    #[serde(alias = "readyReplies")]
    pub prepare_inbox: bool,
    /// Messages a day that may be prepared.
    pub prepare_limit: u32,
    /// When that was turned on: older mail is left alone.
    pub prepare_since: i64,
    /// Whose AI it was turned on for. Another one has to be agreed to again.
    pub prepare_with: Option<Provider>,
    /// Its address then, for a model of the user's own: another address may be
    /// somebody else's computer.
    pub prepare_at: String,
    /// The same as `prepare_since` and `sort_since` for accounts that were kept
    /// away from AI after that, and are not any more.
    pub prepare_since_for: BTreeMap<String, i64>,
    /// Whose AI may sort new mail into the tabs described in words, at which
    /// address and since when. Like `prepare_with`: another one has to be
    /// agreed to again.
    pub sort_with: Option<Provider>,
    pub sort_at: String,
    pub sort_since: i64,
    /// Offer the next words while the user writes, without being asked.
    pub complete: bool,
    /// Write a follow-up when nobody answers.
    pub follow_ups: bool,
    /// Keep in sight what the user said they would do.
    pub promises: bool,
    /// Learn from what the user changes in texts that were written for them.
    pub learn: bool,
    /// The quickest model of the one that is connected, for `complete`.
    pub fast_model: String,
    /// Whose AI the user has decided about, and its address: what it may do by
    /// itself is asked once, right after connecting.
    pub set_up_with: Option<Provider>,
    pub set_up_at: String,
    /// Whose AI may look at new mail for the rules in words, and at which
    /// address. Like `sort_with`: another one has to be agreed to again.
    pub rules_with: Option<Provider>,
    pub rules_at: String,
    /// Which of the things it can do there were then. See `OFFERS`.
    pub set_up_offers: u32,
}

/// Goes up when there is something new to agree to, so that people who let the
/// AI work for them are asked about it, once.
const OFFERS: u32 = 2;

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            provider: None,
            model: String::new(),
            base_url: String::new(),
            account: String::new(),
            style: String::new(),
            excluded_accounts: vec![],
            prepare_inbox: false,
            prepare_limit: 100,
            prepare_since: 0,
            prepare_with: None,
            prepare_at: String::new(),
            prepare_since_for: BTreeMap::new(),
            sort_with: None,
            sort_at: String::new(),
            sort_since: 0,
            complete: false,
            follow_ups: false,
            promises: false,
            learn: false,
            fast_model: String::new(),
            set_up_with: None,
            set_up_at: String::new(),
            rules_with: None,
            rules_at: String::new(),
            set_up_offers: 0,
        }
    }
}

impl AiConfig {
    pub const KEY: &str = "ai";

    pub fn parse(stored: &str) -> Self {
        serde_json::from_str(stored).unwrap_or_default()
    }

    /// Whether new mail may be sent to the AI that is connected now.
    pub fn prepares(&self) -> bool {
        self.prepare_inbox && self.provider.is_some() && self.agreed()
    }

    /// Whether the AI that is connected is the one it was turned on for.
    pub fn agreed(&self) -> bool {
        self.provider == self.prepare_with && self.base_url == self.prepare_at
    }

    /// The user agrees that the AI connected now may be asked by itself.
    pub fn agree(&mut self) {
        self.prepare_with = self.provider;
        self.prepare_at = self.base_url.clone();
    }

    pub fn follows_up(&self) -> bool {
        self.follow_ups && self.provider.is_some() && self.agreed()
    }

    pub fn keeps_promises(&self) -> bool {
        self.promises && self.provider.is_some() && self.agreed()
    }

    pub fn learns(&self) -> bool {
        self.learn && self.provider.is_some() && self.agreed()
    }

    /// Whether the user has said what the AI connected now may do by itself.
    /// Who said no to all of it is not asked again because there is more.
    pub fn is_set_up(&self) -> bool {
        let same = self.provider == self.set_up_with && self.base_url == self.set_up_at;
        let works = self.prepares() || self.follows_up() || (self.complete && self.agreed());
        self.provider.is_none() || (same && (self.set_up_offers >= OFFERS || !works))
    }

    /// Whether what the AI prepares by itself may use more than the mail it is
    /// about: the hours the user is taken, and other mail for facts. People who
    /// agreed before Sift could do that have to say yes to it first.
    pub fn may_use_more(&self) -> bool {
        self.set_up_offers >= OFFERS
    }

    /// The user turned it on where it says so.
    pub fn accept_more(&mut self) {
        self.set_up_offers = OFFERS;
    }

    /// They have.
    pub fn set_up(&mut self) {
        self.set_up_with = self.provider;
        self.set_up_at = self.base_url.clone();
        self.set_up_offers = OFFERS;
    }

    /// The same AI with its quickest model.
    pub fn quickest(&self) -> Self {
        let mut config = self.clone();
        if !config.fast_model.is_empty() {
            config.model = config.fast_model.clone();
        }
        config
    }

    /// Leave out some mail accounts, and only those. One that comes back starts
    /// with the mail that arrives from now on.
    pub fn exclude(&mut self, accounts: Vec<String>, now: i64) {
        for back in &self.excluded_accounts {
            if !accounts.contains(back) {
                self.prepare_since_for.insert(back.clone(), now);
            }
        }
        self.excluded_accounts = accounts;
    }

    /// From when on the mail of an account is prepared.
    pub fn since(&self, account_id: &str) -> i64 {
        self.not_before(self.prepare_since, account_id)
    }

    /// Whether new mail may be sent to the AI that is connected now, to be
    /// sorted into the tabs described in words.
    pub fn sorts(&self) -> bool {
        self.provider.is_some() && self.provider == self.sort_with && self.base_url == self.sort_at
    }

    /// The user agreed to that. It starts with the mail that arrives from now
    /// on, unless it was going on already.
    pub fn agree_to_sort(&mut self, now: i64) {
        if !self.sorts() {
            self.sort_since = now;
        }
        self.sort_with = self.provider;
        self.sort_at = self.base_url.clone();
    }

    /// Whether the AI that is connected now may look at new mail for the rules
    /// that need one.
    pub fn runs_rules(&self) -> bool {
        self.provider.is_some()
            && self.provider == self.rules_with
            && self.base_url == self.rules_at
    }

    /// The user agreed to that.
    pub fn agree_to_rules(&mut self) {
        self.rules_with = self.provider;
        self.rules_at = self.base_url.clone();
    }

    /// From when on the mail of an account is sorted.
    pub fn sorts_since(&self, account_id: &str) -> i64 {
        self.not_before(self.sort_since, account_id)
    }

    fn not_before(&self, start: i64, account_id: &str) -> i64 {
        let own = self.prepare_since_for.get(account_id);
        own.map_or(start, |at| *at.max(&start))
    }

    /// The same as `load`, inside a write.
    pub fn read(c: &Connection) -> anyhow::Result<Self> {
        let stored: Option<String> = c
            .query_row("SELECT value FROM settings WHERE key=?", [Self::KEY], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(stored.map(|s| Self::parse(&s)).unwrap_or_default())
    }

    /// The same as `save`, inside a write.
    pub fn write(&self, c: &Connection) -> anyhow::Result<()> {
        c.execute(
            "INSERT OR REPLACE INTO settings (key,value) VALUES (?,?)",
            [Self::KEY, &serde_json::to_string(self)?],
        )?;
        Ok(())
    }

    pub async fn load(db: &Db) -> Result<Self, SiftError> {
        let stored = db
            .setting_get_raw(Self::KEY)
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        Ok(stored.map(|json| Self::parse(&json)).unwrap_or_default())
    }

    pub async fn save(&self, db: &Db) -> Result<(), SiftError> {
        db.setting_set_raw(Self::KEY, &serde_json::to_string(self).unwrap_or_default())
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))
    }

    /// The accounts whose mail may be sent.
    pub async fn allowed(&self, db: &Db) -> Result<Vec<String>, SiftError> {
        let all = db
            .accounts_list()
            .await
            .map_err(|e| SiftError::app("db", e.to_string(), false))?;
        let ids = all.into_iter().map(|a| a.id);
        Ok(ids.filter(|id| self.check_account(id).is_ok()).collect())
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
    fn the_older_switch_for_replies_is_the_same_switch() {
        let config = AiConfig::parse(r#"{"provider":"codex","model":"m","readyReplies":true}"#);
        assert!(config.prepare_inbox);
        assert_eq!(config.prepare_limit, 100);
        assert!(!config.prepares(), "not before it has a beginning");
        let again = AiConfig::parse(&serde_json::to_string(&config).unwrap());
        assert_eq!(again, config);
        assert!(!AiConfig::parse(r#"{"provider":"codex"}"#).prepare_inbox);
    }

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

    #[test]
    fn the_same_kind_of_ai_at_another_address_has_to_be_agreed_to_again() {
        let mut config = AiConfig {
            provider: Some(Provider::Local),
            base_url: "http://localhost:11434/v1".into(),
            prepare_inbox: true,
            prepare_with: Some(Provider::Local),
            prepare_at: "http://localhost:11434/v1".into(),
            ..Default::default()
        };
        assert!(config.prepares());
        config.base_url = "https://models.example/v1".into();
        assert!(!config.prepares());
    }

    #[test]
    fn an_account_that_comes_back_has_its_own_beginning() {
        let mut config = AiConfig {
            prepare_since: 100,
            excluded_accounts: vec!["a".into(), "b".into()],
            ..Default::default()
        };
        config.exclude(vec!["b".into()], 500);
        assert_eq!([config.since("a"), config.since("b")], [500, 100]);
        // Turned on again later, for all of them.
        config.prepare_since = 900;
        assert_eq!(config.since("a"), 900);
        assert_eq!(config.excluded_accounts, ["b"]);
    }
}
