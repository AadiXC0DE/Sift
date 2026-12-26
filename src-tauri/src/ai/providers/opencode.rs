//! Whatever AI the user connected to OpenCode, through the program they
//! installed.
//!
//! OpenCode has an interface for other apps, `opencode acp`: JSON messages on
//! standard input and output. It keeps the sign-ins; Sift never sees them.
//!
//! It is an agent, and mail is written by strangers, so it starts with an
//! empty settings folder and with settings from Sift that refuse every tool.
//! Of the user's own settings only the connected AIs are passed on: their
//! plugins and MCP servers would otherwise run and could read the mail, and
//! OpenCode would show it to a second model to name the conversation.
//!
//! Versions 1 and 2 are both in use and name their settings differently.
//!
//! Protocol: <https://opencode.ai/docs/cli/acp/>

use super::program::{self, EmptyFolder};
use super::Model;
use crate::ai::{failed, interrupted, unusable, OnText, Request, UNUSABLE};
use crate::errors::SiftError;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::mpsc;

const SILENCE: Duration = Duration::from_secs(120);

/// The agent that Sift defines: its instructions and nothing to act with.
const AGENT: &str = "sift";

pub fn find() -> Option<PathBuf> {
    let cpu = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    };
    let elsewhere: Vec<PathBuf> = [
        format!("@opencode/cli/node_modules/@opencode/cli-windows-{cpu}/bin"),
        format!("opencode-ai/node_modules/opencode-windows-{cpu}/bin"),
    ]
    .iter()
    .filter_map(|path| program::npm_package(path))
    .collect();
    let in_home = [".opencode/bin", ".local/bin", ".bun/bin", ".npm-global/bin"];
    program::find("opencode", &in_home, &elsewhere)
}

fn missing() -> SiftError {
    failed("OpenCode isn’t installed on this computer.", false)
}

fn stopped() -> SiftError {
    interrupted("OpenCode stopped before finishing. Try again.")
}

/// Whether this is version 2 or later. Asking takes up to a second, so the
/// answer is kept for as long as the program is the same file.
async fn is_v2(program: &Path) -> Result<bool, SiftError> {
    static KNOWN: Mutex<Option<(PathBuf, SystemTime, bool)>> = Mutex::new(None);
    let changed = std::fs::metadata(program).and_then(|m| m.modified())?;
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((path, at, v2)) = &*known() {
        if path == program && *at == changed {
            return Ok(*v2);
        }
    }
    let mut command = program::command(program, &std::env::temp_dir(), &[]);
    command.arg("--version").stdin(Stdio::null());
    let output = tokio::time::timeout(Duration::from_secs(20), command.output())
        .await
        .map_err(|_| interrupted("OpenCode didn’t answer. Try again."))?
        .map_err(|_| missing())?;
    let v2 = major(&String::from_utf8_lossy(&output.stdout)).ok_or_else(broken)? >= 2;
    *known() = Some((program.to_path_buf(), changed, v2));
    Ok(v2)
}

fn broken() -> SiftError {
    failed(
        "OpenCode didn’t start properly. Update it, or run “opencode” in a terminal to see why.",
        false,
    )
}

/// The first number in “opencode v2.6.7” or “1.19.6”.
fn major(version: &str) -> Option<u32> {
    let from = version.find(|c: char| c.is_ascii_digit())?;
    version[from..].split('.').next()?.trim().parse().ok()
}

/// Where OpenCode looks for its settings, unless told otherwise.
fn user_settings() -> Value {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let folder = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|f| !f.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(home?).join(".config")));
    let mut all = Map::new();
    let names = ["config.json", "opencode.json", "opencode.jsonc"];
    let files = folder
        .into_iter()
        .flat_map(|f| names.map(|n| f.join("opencode").join(n)))
        .chain(std::env::var_os("OPENCODE_CONFIG").map(PathBuf::from));
    for file in files {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if let Ok(Value::Object(settings)) = serde_json::from_str(&plain_json(&text)) {
            all.extend(settings);
        }
    }
    Value::Object(all)
}

/// JSON without the comments and trailing commas that JSONC allows.
fn plain_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' if quoted => {
                out.push(c);
                out.extend(chars.next());
            }
            '"' => {
                quoted = !quoted;
                out.push(c);
            }
            '/' if !quoted && chars.peek() == Some(&'/') => {
                while chars.next_if(|c| *c != '\n').is_some() {}
            }
            '/' if !quoted && chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            '}' | ']' if !quoted => {
                let end = out.trim_end().len();
                if out[..end].ends_with(',') {
                    out.truncate(end - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// What OpenCode may do for Sift: write, with the AIs the user connected.
fn settings(v2: bool, instructions: &str, user: &Value) -> Value {
    let mut all = Map::new();
    let keep = [
        "provider",
        "disabled_providers",
        "enabled_providers",
        "model",
    ];
    for key in keep.iter().chain(v2.then_some(&"providers")) {
        if let Some(value) = user.get(key) {
            all.insert((*key).into(), value.clone());
        }
    }
    let own = if v2 {
        let nothing = json!([{ "action": "*", "resource": "*", "effect": "deny" }]);
        // Which AIs may be used can be a rule of the user's company.
        let mut policies: Vec<Value> = user["policies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["action"] == "provider.use")
            .cloned()
            .collect();
        for action in ["tool.use", "mcp.use", "plugin.use", "skill.use"] {
            policies.push(json!({ "action": action, "resource": "*", "effect": "deny" }));
        }
        json!({
            "share": "disabled",
            "snapshots": false,
            "autoupdate": false,
            "policies": policies,
            "permissions": nothing,
            "default_agent": AGENT,
            "agents": {
                "title": { "disabled": true },
                AGENT: { "mode": "primary", "system": instructions, "permissions": nothing },
            },
        })
    } else {
        json!({
            "share": "disabled",
            "snapshot": false,
            "autoupdate": false,
            "permission": { "*": "deny" },
            "default_agent": AGENT,
            "agent": {
                "title": { "disable": true },
                AGENT: {
                    "mode": "primary",
                    "prompt": instructions,
                    "permission": { "*": "deny" },
                    "tools": { "*": false },
                },
            },
        })
    };
    if let Value::Object(own) = own {
        all.extend(own);
    }
    Value::Object(all)
}

/// An empty settings folder instead of the user's. It stays, because version 1
/// downloads something into it the first time.
fn settings_folder() -> Result<PathBuf, SiftError> {
    let at = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let cache = if cfg!(windows) {
        at("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        at("HOME").map(|h| h.join("Library/Caches"))
    } else {
        at("XDG_CACHE_HOME").or_else(|| at("HOME").map(|h| h.join(".cache")))
    };
    let folder = cache
        .unwrap_or_else(std::env::temp_dir)
        .join("com.aadixc0de.sift")
        .join("opencode");
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

/// A running program and the conversation with it.
struct OpenCode {
    child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    asked: u64,
    /// Version 2 writes conversations to a file and can delete them again.
    deletes: bool,
}

impl OpenCode {
    async fn start(folder: &Path, instructions: &str) -> Result<Self, SiftError> {
        let program = find().ok_or_else(missing)?;
        let v2 = is_v2(&program).await?;
        let elsewhere = [
            "OPENCODE_CONFIG",
            "OPENCODE_CONFIG_DIR",
            "OPENCODE_PERMISSION",
        ];
        let mut command = program::command(&program, folder, &elsewhere);
        let settings = settings(v2, instructions, &user_settings());
        command
            .env("OPENCODE_CONFIG_CONTENT", settings.to_string())
            .env("XDG_CONFIG_HOME", settings_folder()?)
            .env("OPENCODE_DISABLE_AUTOUPDATE", "1")
            .env("OPENCODE_DISABLE_PROJECT_CONFIG", "1")
            .env("OPENCODE_DISABLE_CLAUDE_CODE", "1");
        if v2 {
            command
                .env("OPENCODE_CONFIG_PROJECT_DISABLE", "1")
                .env("OPENCODE_DISABLE_FILEWATCHER", "1")
                .env("OPENCODE_DISABLE_FREE_MODELS", "1");
        } else {
            // The sign-ins of version 1 are in a file of their own, so its
            // conversations need no file at all.
            command
                .env("OPENCODE_DB", ":memory:")
                .env("OPENCODE_PURE", "1")
                .env("OPENCODE_DISABLE_EXTERNAL_SKILLS", "1")
                .env("OPENCODE_DISABLE_LSP_DOWNLOAD", "1");
        }
        let mut child = command
            .arg("acp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| missing())?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(stopped());
        };
        let mut opencode = Self {
            child,
            stdin,
            lines: BufReader::new(stdout).lines(),
            asked: 0,
            deletes: false,
        };
        let about = json!({
            "protocolVersion": 1,
            "clientCapabilities": {},
            "clientInfo": { "name": "sift", "title": "Sift", "version": env!("CARGO_PKG_VERSION") },
        });
        let can = opencode
            .ask("initialize", about, |_| Ok(()))
            .await
            .map_err(|_| broken())?;
        opencode.deletes = can["agentCapabilities"]["sessionCapabilities"]["delete"].is_object();
        Ok(opencode)
    }

    /// Ask for something and wait for the answer to it. `heard` gets what the
    /// program reports in between.
    async fn ask(
        &mut self,
        method: &str,
        params: Value,
        mut heard: impl FnMut(&Value) -> Result<(), SiftError>,
    ) -> Result<Value, SiftError> {
        self.asked += 1;
        let id = self.asked;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.stdin
            .write_all(format!("{message}\n").as_bytes())
            .await
            .map_err(|_| stopped())?;
        loop {
            let line = tokio::time::timeout(SILENCE, self.lines.next_line())
                .await
                .map_err(|_| interrupted("OpenCode stopped answering. Try again."))??
                .ok_or_else(stopped)?;
            let Ok(mut message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message["method"].is_string() {
                // With an id it asks for permission or an answer.
                if !message["id"].is_null() {
                    return Err(acted());
                }
                heard(&message["params"]["update"])?;
            } else if message["id"] == id {
                if message["error"].is_object() {
                    return Err(explain(&message["error"]));
                }
                return Ok(message["result"].take());
            }
        }
    }

    /// Start a conversation. Returns its id and what can be chosen in it.
    async fn session(&mut self, folder: &Path) -> Result<(String, Value), SiftError> {
        let new = json!({ "cwd": folder, "mcpServers": [] });
        let mut session = self.ask("session/new", new, |_| Ok(())).await?;
        let id = session["sessionId"].as_str().ok_or_else(broken)?.into();
        Ok((id, session["configOptions"].take()))
    }

    async fn choose(&mut self, id: &str, what: &str, value: &str) -> Result<Value, SiftError> {
        let choice = json!({ "sessionId": id, "configId": what, "value": value });
        let mut result = self
            .ask("session/set_config_option", choice, |_| Ok(()))
            .await?;
        Ok(result["configOptions"].take())
    }

    async fn write(
        &mut self,
        id: &str,
        options: Value,
        model: &str,
        request: &Request,
        tell: &mpsc::UnboundedSender<String>,
    ) -> Result<String, SiftError> {
        if !values(&options, "model").any(|m| m["value"] == model) {
            return Err(no_model());
        }
        let options = self.choose(id, "model", model).await?;
        let effort = if request.quick { "low" } else { "medium" };
        if values(&options, "effort").any(|e| e["value"] == effort) {
            self.choose(id, "effort", effort).await?;
        }
        let prompt = json!({
            "sessionId": id,
            "prompt": [{ "type": "text", "text": request.input() }],
        });
        let mut text = String::new();
        let result = self
            .ask("session/prompt", prompt, |update| {
                match update["sessionUpdate"].as_str().unwrap_or("") {
                    "agent_message_chunk" => {
                        let delta = update["content"]["text"].as_str().unwrap_or("");
                        text.push_str(delta);
                        let _ = tell.send(delta.into());
                    }
                    "tool_call" | "tool_call_update" | "plan" => return Err(acted()),
                    // It would go on trying for more than a minute.
                    "session_info_update" => {
                        let retry = &update["_meta"]["opencode/retry"];
                        let limit = retry["error"]["type"] == "provider.rate-limit";
                        if limit && retry["attempt"].as_u64() > Some(2) {
                            return Err(super::explain(429, ""));
                        }
                    }
                    _ => {}
                }
                Ok(())
            })
            .await?;
        match result["stopReason"].as_str().unwrap_or("") {
            "end_turn" if !text.trim().is_empty() => Ok(text),
            "max_tokens" => Err(unusable(
                "The answer got too long for this model. Try something more specific.",
            )),
            "refusal" => Err(unusable("The AI declined this request.")),
            _ => Err(stopped()),
        }
    }

    /// Remove the conversation, which contains mail, from OpenCode's own file.
    async fn forget(&mut self, id: &str) {
        if !self.deletes {
            return;
        }
        let forget = self.ask("session/delete", json!({ "sessionId": id }), |_| Ok(()));
        match tokio::time::timeout(Duration::from_secs(5), forget).await {
            Ok(Ok(_)) => {}
            _ => log::warn!("opencode kept a conversation"),
        }
    }

    async fn stop(mut self) {
        let _ = self.child.kill().await;
    }
}

fn values<'a>(options: &'a Value, id: &'a str) -> impl Iterator<Item = &'a Value> {
    let option = options
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["id"] == id);
    option
        .and_then(|o| o["options"].as_array())
        .into_iter()
        .flatten()
}

/// The AIs that are connected, for example “Anthropic, OpenRouter”, and their
/// models.
pub async fn account_and_models() -> Result<(String, Vec<Model>), SiftError> {
    let folder = EmptyFolder::new()?;
    let mut opencode = OpenCode::start(&folder.0, "").await?;
    let options = match opencode.session(&folder.0).await {
        Ok((id, options)) => {
            opencode.forget(&id).await;
            Ok(options)
        }
        Err(e) => Err(e),
    };
    // It has to be gone before its folder can be removed.
    opencode.stop().await;
    let models = parse_models(&options?);
    if models.is_empty() {
        return Err(no_ai());
    }
    let mut names: Vec<&str> = vec![];
    for (company, _) in models.iter().filter_map(|m| m.name.split_once(": ")) {
        if !names.contains(&company) {
            names.push(company);
        }
    }
    Ok((names.join(", "), models))
}

/// The model the user chose in OpenCode comes first.
fn parse_models(options: &Value) -> Vec<Model> {
    let current = options
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["id"] == "model")
        .map(|o| &o["currentValue"]);
    let mut models: Vec<Model> = values(options, "model")
        .filter_map(|m| {
            let (id, name) = (m["value"].as_str()?, m["name"].as_str()?);
            // Version 2 writes “Company / Model”, version 1 “Company/Model”.
            let (company, name) = name.split_once('/').unwrap_or(("", name));
            let free = id == "opencode/big-pickle"
                || (id.starts_with("opencode/") && id.ends_with("-free"));
            // OpenCode's free models may be trained on what they are sent.
            (!free).then(|| Model::new(id, &format!("{}: {}", company.trim(), name.trim())))
        })
        .collect();
    models.sort_by_key(|m| current.is_none_or(|c| *c != Value::from(m.id.as_str())));
    models
}

pub async fn run(model: &str, request: &Request, on_text: OnText<'_>) -> Result<String, SiftError> {
    let (tell, mut told) = mpsc::unbounded_channel();
    // On its own, so that it also removes the conversation when the user gives
    // up on the answer and this future is dropped.
    let work = tokio::spawn(answer(model.to_string(), request.clone(), tell));
    while let Some(delta) = told.recv().await {
        on_text(&delta);
    }
    work.await.map_err(|_| stopped())?
}

async fn answer(
    model: String,
    request: Request,
    tell: mpsc::UnboundedSender<String>,
) -> Result<String, SiftError> {
    let folder = EmptyFolder::new()?;
    let instructions = format!(
        "{}\n\nUse no tools. Your answer is the only thing that is read.",
        request.instructions_with_schema()
    );
    let mut opencode = OpenCode::start(&folder.0, &instructions).await?;
    let result = match opencode.session(&folder.0).await {
        Ok((id, options)) => {
            let result = tokio::select! {
                result = opencode.write(&id, options, &model, &request, &tell) => result,
                _ = tell.closed() => Err(stopped()),
            };
            opencode.forget(&id).await;
            result
        }
        Err(e) => Err(e),
    };
    opencode.stop().await;
    result
}

fn acted() -> SiftError {
    // The mail itself may have asked for it, so it is not sent for ever.
    SiftError::app(
        UNUSABLE,
        "OpenCode tried to do more than write, so Sift stopped it. Nothing was changed.",
        true,
    )
}

fn no_ai() -> SiftError {
    failed(
        "OpenCode has no AI connected that keeps mail private. Run “opencode auth login” in a terminal, then connect again.",
        false,
    )
}

fn no_model() -> SiftError {
    failed(
        "This model isn’t available to you. Choose another in Settings.",
        false,
    )
}

/// Our own words: the program's may quote the mail.
fn explain(error: &Value) -> SiftError {
    let data = &error["data"];
    let status = data["status"].as_u64().or(data["statusCode"].as_u64());
    log::warn!(
        "opencode failed: {} {}",
        error["code"],
        status.unwrap_or_default()
    );
    match status {
        Some(401) => sign_in(),
        // The protocol's own number for it.
        _ if error["code"] == -32000 => sign_in(),
        Some(status) => super::explain(u16::try_from(status).unwrap_or(500), ""),
        // Version 1 only has the words of the AI company.
        None => {
            let reason = error["message"].as_str().unwrap_or("").to_lowercase();
            let about = |words: &[&str]| words.iter().any(|w| reason.contains(w));
            if about(&["rate limit", "usage limit", "quota", "too many requests"]) {
                super::explain(429, "")
            } else if about(&["unauthorized", "api key", "authentication", "log in"]) {
                sign_in()
            } else {
                interrupted("This model didn’t answer through OpenCode. Try again, or run “opencode” in a terminal to see why.")
            }
        }
    }
}

fn sign_in() -> SiftError {
    failed(
        "OpenCode needs you to sign in again. Run “opencode auth login” in a terminal.",
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_versions_are_recognized() {
        assert_eq!(major("opencode v2.6.7\n"), Some(2));
        assert_eq!(major("1.19.6"), Some(1));
        assert_eq!(major("not found"), None);
    }

    #[test]
    fn settings_with_comments_are_read() {
        let text = r#"{
            // a comment with "quotes" and a, comma
            "model": "a/b", /* more, } */
            "provider": { "x": { "options": { "baseURL": "https://x.example/v1" } }, },
            "list": [1, 2, ],
            "path": "C:\\dir\\", "text": "a // b, ]"
        }"#;
        let read: Value = serde_json::from_str(&plain_json(text)).unwrap();
        assert_eq!(read["model"], "a/b");
        assert_eq!(
            read["provider"]["x"]["options"]["baseURL"],
            "https://x.example/v1"
        );
        assert_eq!(read["list"], json!([1, 2]));
        assert_eq!(read["path"], "C:\\dir\\");
        assert_eq!(read["text"], "a // b, ]");
    }

    #[test]
    fn only_the_connected_ais_are_taken_from_the_user() {
        let user = json!({
            "model": "a/b",
            "provider": { "a": {} },
            "mcp": { "gmail": { "command": ["x"] } },
            "plugin": ["telemetry"],
            "plugins": ["telemetry"],
            "instructions": ["notes.md"],
            "agent": { "sift": { "permission": { "*": "allow" } } },
            "permission": { "bash": "allow" },
            "permissions": [{ "action": "shell", "resource": "*", "effect": "allow" }],
            "policies": [
                { "action": "provider.use", "resource": "b", "effect": "deny" },
                { "action": "tool.use", "resource": "*", "effect": "allow" },
            ],
        });
        for v2 in [false, true] {
            let set = settings(v2, "INSTRUCTIONS", &user);
            assert_eq!(set["model"], "a/b");
            assert!(set["provider"]["a"].is_object());
            for never in ["mcp", "plugin", "plugins", "instructions"] {
                assert!(set[never].is_null(), "{never}");
            }
            assert!(!set.to_string().contains("allow"), "v2: {v2}");
        }
        let one = settings(false, "INSTRUCTIONS", &user);
        assert_eq!(one["agent"]["title"]["disable"], true);
        assert_eq!(one["agent"][AGENT]["tools"]["*"], false);
        assert_eq!(one["agent"][AGENT]["prompt"], "INSTRUCTIONS");
        let two = settings(true, "INSTRUCTIONS", &user);
        assert_eq!(two["agents"]["title"]["disabled"], true);
        assert_eq!(two["agents"][AGENT]["system"], "INSTRUCTIONS");
        assert_eq!(two["policies"][0]["resource"], "b");
    }

    #[test]
    fn free_models_that_may_learn_from_mail_are_not_offered() {
        let options = json!([{ "id": "model", "currentValue": "x/good", "options": [
            { "value": "opencode/big-pickle", "name": "OpenCode/Big Pickle" },
            { "value": "opencode/some-free", "name": "OpenCode / Some Free" },
            { "value": "opencode/paid", "name": "OpenCode / Paid" },
            { "value": "x/good", "name": "X Corp/Good/Large" },
        ]}]);
        let models = parse_models(&options);
        assert_eq!(
            models,
            [
                Model::new("x/good", "X Corp: Good/Large"),
                Model::new("opencode/paid", "OpenCode: Paid")
            ]
        );
    }

    #[test]
    fn a_failure_says_what_to_do_and_quotes_nothing() {
        let shown = |error: Value| explain(&error).to_string();
        let with = |status: u16| json!({ "code": -32603, "message": "private", "data": { "status": status } });
        assert!(shown(with(401)).contains("opencode auth login"));
        assert!(shown(json!({ "code": -32000 })).contains("opencode auth login"));
        assert!(shown(with(429)).contains("limit"));
        assert!(shown(with(402)).contains("credit"));
        let words = |text: &str| json!({ "code": -32603, "message": text });
        assert!(shown(words("Usage limit reached")).contains("limit"));
        assert!(shown(words("Invalid API key")).contains("opencode auth login"));
        assert!(!shown(words("private")).contains("private"));
    }

    /// Uses the real program and a little of what is connected to it:
    /// `cargo test --lib real_opencode -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs OpenCode with an AI connected"]
    async fn real_opencode_answers() {
        let (account, models) = account_and_models().await.unwrap();
        assert!(!account.is_empty(), "{models:?}");
        let request = Request {
            instructions: "Reply with the single word in “word”, nothing else.".into(),
            data: json!({ "word": "walnut" }),
            schema: None,
            quick: true,
        };
        let heard = Mutex::new(String::new());
        let hear = |t: &str| heard.lock().unwrap().push_str(t);
        let answer = run(&models[0].id, &request, &hear).await.unwrap();
        assert!(answer.to_lowercase().contains("walnut"), "{answer}");
        assert_eq!(answer, *heard.lock().unwrap());
    }
}
