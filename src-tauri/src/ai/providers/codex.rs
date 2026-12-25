//! A ChatGPT plan, through the Codex program the user installed.
//!
//! Codex has an interface for other apps, `codex app-server`: JSON messages on
//! standard input and output. It keeps the sign-in; Sift never sees it.
//!
//! Codex is an agent, and mail is written by strangers, so everything it could
//! act with is switched off: commands, files, the web, the user's own
//! extensions, other agents and saved sessions. Some models are still told
//! about a tool that has nothing behind it. If one tries to use it, or
//! anything else that is not writing, Sift ends the program.
//!
//! Protocol: <https://github.com/openai/codex/tree/main/codex-rs/app-server>

use super::program::{self, EmptyFolder};
use super::Model;
use crate::ai::{failed, interrupted, unusable, OnText, Request, UNUSABLE};
use crate::errors::SiftError;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};

const SILENCE: Duration = Duration::from_secs(120);

/// Settings for the program. Names a version does not know are ignored.
const SETTINGS: &[&str] = &[
    "features.shell_tool=false",
    "features.unified_exec=false",
    "features.code_mode_host=false",
    "features.apps=false",
    "features.plugins=false",
    "features.hooks=false",
    "features.multi_agent=false",
    "features.memories=false",
    "features.goals=false",
    "features.image_generation=false",
    "features.view_image=false",
    "features.browser_use=false",
    "features.browser_use_external=false",
    "features.in_app_browser=false",
    "features.computer_use=false",
    "features.tool_suggest=false",
    "features.sleep_tool=false",
    "features.shell_snapshot=false",
    "features.workspace_dependencies=false",
    "features.skill_mcp_dependency_install=false",
    "features.model_catalog_lookup=false",
    "features.defer_async_user_messaging=false",
    "agents.enabled=false",
    "orchestrator.mcp.enabled=false",
    "tools.update_plan.enabled=false",
    "tools.experimental_request_user_input.enabled=false",
    "web_search=\"disabled\"",
    // The user's notes for coding say nothing about mail.
    "project_doc_max_bytes=0",
    "skills.include_instructions=false",
    "skills.bundled.enabled=false",
    "include_permissions_instructions=false",
    "include_apps_instructions=false",
    "include_collaboration_mode_instructions=false",
    "include_environment_context=false",
];

pub fn find() -> Option<PathBuf> {
    let mut elsewhere = Vec::new();
    if let Some(data) = std::env::var_os("LOCALAPPDATA").filter(|_| cfg!(windows)) {
        elsewhere.push(PathBuf::from(data).join("Programs/OpenAI/Codex/bin"));
    }
    let (cpu, target) = if cfg!(target_arch = "aarch64") {
        ("arm64", "aarch64-pc-windows-msvc")
    } else {
        ("x64", "x86_64-pc-windows-msvc")
    };
    elsewhere.extend(program::npm_package(&format!(
        "@openai/codex/node_modules/@openai/codex-win32-{cpu}/vendor/{target}/codex"
    )));
    if cfg!(target_os = "macos") {
        elsewhere.push("/Applications/Codex.app/Contents/Resources".into());
    }
    program::find("codex", &[".local/bin", ".npm-global/bin"], &elsewhere)
}

fn missing() -> SiftError {
    failed("Codex isn’t installed on this computer.", false)
}

fn stopped() -> SiftError {
    interrupted("Codex stopped before finishing. Try again.")
}

/// A running program and the conversation with it.
struct Codex {
    child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    asked: u64,
}

impl Codex {
    async fn start(folder: &Path) -> Result<Self, SiftError> {
        let program = find().ok_or_else(missing)?;
        let mut child = program::command(&program, folder, &["OPENAI_API_KEY", "CODEX_API_KEY"])
            .arg("app-server")
            .args(SETTINGS.iter().flat_map(|s| ["-c", s]))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| missing())?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(stopped());
        };
        let mut codex = Self {
            child,
            stdin,
            lines: BufReader::new(stdout).lines(),
            asked: 0,
        };
        let about = json!({
            "clientInfo": { "name": "sift", "title": "Sift", "version": env!("CARGO_PKG_VERSION") },
            // For starting a thread without access to this computer.
            "capabilities": { "experimentalApi": true },
        });
        codex.ask("initialize", about).await.map_err(|_| {
            failed(
                "Codex didn’t start properly. Update it, or run “codex” in a terminal to see why.",
                false,
            )
        })?;
        codex.send(&json!({ "method": "initialized" })).await?;
        Ok(codex)
    }

    async fn send(&mut self, message: &Value) -> Result<(), SiftError> {
        let line = format!("{message}\n");
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|_| stopped())
    }

    /// The next message, or an error when the program has ended.
    async fn next(&mut self) -> Result<Value, SiftError> {
        loop {
            let line = tokio::time::timeout(SILENCE, self.lines.next_line())
                .await
                .map_err(|_| interrupted("Codex stopped answering. Try again."))??;
            let line = line.ok_or_else(stopped)?;
            if let Ok(message) = serde_json::from_str(&line) {
                return Ok(message);
            }
        }
    }

    /// Ask for something and wait for the answer to it.
    async fn ask(&mut self, method: &str, params: Value) -> Result<Value, SiftError> {
        self.asked += 1;
        let id = self.asked;
        self.send(&json!({ "id": id, "method": method, "params": params }))
            .await?;
        loop {
            let mut message = self.next().await?;
            if message["id"] == id && message["method"].is_null() {
                if message["error"].is_object() {
                    // Not shown: it may quote the request.
                    log::warn!("codex refused {method}: {}", message["error"]["code"]);
                    return Err(failed(
                        "Codex couldn’t do this. Update it and try again.",
                        false,
                    ));
                }
                return Ok(message["result"].take());
            }
        }
    }

    async fn stop(mut self) {
        let _ = self.child.kill().await;
    }
}

/// Start the program, do one thing with it and end it, whatever happened.
async fn with_codex<T>(
    work: impl AsyncFnOnce(&mut Codex, &Path) -> Result<T, SiftError>,
) -> Result<T, SiftError> {
    let folder = EmptyFolder::new()?;
    let mut codex = Codex::start(&folder.0).await?;
    let result = work(&mut codex, &folder.0).await;
    // It has to be gone before its folder can be removed.
    codex.stop().await;
    result
}

/// Who is signed in, for example "ana@example.com (Plus)", and the models.
pub async fn account_and_models() -> Result<(String, Vec<Model>), SiftError> {
    with_codex(async |codex, _| {
        let account = codex.ask("account/read", json!({})).await?;
        let account = describe(&account["account"]).ok_or_else(|| {
            failed(
                "Codex isn’t signed in. Run “codex login” in a terminal, then connect again.",
                false,
            )
        })?;
        Ok((account, read_models(codex).await?))
    })
    .await
}

pub async fn models() -> Result<Vec<Model>, SiftError> {
    with_codex(async |codex, _| read_models(codex).await).await
}

async fn read_models(codex: &mut Codex) -> Result<Vec<Model>, SiftError> {
    let list = codex.ask("model/list", json!({})).await?;
    Ok(parse_models(&list["data"]))
}

/// The one Codex recommends comes first.
fn parse_models(list: &Value) -> Vec<Model> {
    let mut list: Vec<&Value> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["hidden"] != true)
        .collect();
    list.sort_by_key(|m| m["isDefault"] != true);
    list.into_iter()
        .filter_map(|m| {
            let id = m["model"].as_str()?;
            Some(Model::new(id, m["displayName"].as_str().unwrap_or(id)))
        })
        .collect()
}

fn describe(account: &Value) -> Option<String> {
    let kind = account["type"].as_str()?;
    if kind != "chatgpt" {
        return Some("not a plan: billed by use".into());
    }
    let mut plan = account["planType"].as_str().unwrap_or("").to_string();
    if let Some(first) = plan.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Some(match (account["email"].as_str().unwrap_or(""), &*plan) {
        ("", plan) => plan.into(),
        (email, "" | "Unknown") => email.into(),
        (email, plan) => format!("{email} ({plan})"),
    })
}

/// How a thread starts: nothing to act on, and none of the user's servers.
fn thread(model: &str, request: &Request, folder: &Path, config: &Value) -> Value {
    let servers: Map<String, Value> = config["config"]["mcp_servers"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, _)| (name.clone(), json!({ "enabled": false })))
        .collect();
    json!({
        "model": model,
        "cwd": folder,
        "ephemeral": true,
        "environments": [],
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "baseInstructions": format!(
            "{}\n\nUse no tools. Your answer is the only thing that is read.",
            request.instructions
        ),
        "developerInstructions": "",
        "config": { "mcp_servers": servers },
    })
}

pub async fn run(model: &str, request: &Request, on_text: OnText<'_>) -> Result<String, SiftError> {
    with_codex(async |codex, folder| {
        let config = codex.ask("config/read", json!({})).await?;
        let started = codex
            .ask("thread/start", thread(model, request, folder, &config))
            .await?;
        let turn = json!({
            "threadId": started["thread"]["id"],
            "input": [{ "type": "text", "text": request.input(), "text_elements": [] }],
            "effort": if request.quick { "low" } else { "medium" },
            "outputSchema": request.schema,
        });
        codex.ask("turn/start", turn).await?;
        let mut answer = Answer::default();
        loop {
            if let Some(text) = answer.take(&codex.next().await?, on_text)? {
                return Ok(text);
            }
        }
    })
    .await
}

#[derive(Default)]
struct Answer {
    text: String,
    /// Messages that only say what the model is doing.
    asides: Vec<String>,
}

impl Answer {
    /// Follow one message. Returns the text when the turn is complete.
    fn take(&mut self, message: &Value, on_text: OnText<'_>) -> Result<Option<String>, SiftError> {
        let params = &message["params"];
        // A request from the program is for permission or input.
        if !message["id"].is_null() && !message["method"].is_null() {
            return Err(acted());
        }
        match message["method"].as_str().unwrap_or("") {
            "item/started" => {
                let item = &params["item"];
                match item["type"].as_str().unwrap_or("") {
                    "agentMessage" if item["phase"] == "commentary" => {
                        self.asides.extend(item["id"].as_str().map(String::from));
                    }
                    "agentMessage" | "userMessage" | "reasoning" | "contextCompaction" => {}
                    kind => {
                        log::warn!("codex was stopped: {kind}");
                        return Err(acted());
                    }
                }
            }
            "item/agentMessage/delta" => {
                let aside = params["itemId"].as_str().unwrap_or("");
                if !self.asides.iter().any(|a| a == aside) {
                    let delta = params["delta"].as_str().unwrap_or("");
                    self.text.push_str(delta);
                    on_text(delta);
                }
            }
            "turn/completed" => {
                let turn = &params["turn"];
                return match turn["status"].as_str() {
                    Some("completed") if !self.text.is_empty() => {
                        Ok(Some(std::mem::take(&mut self.text)))
                    }
                    _ => Err(explain(&turn["error"]["codexErrorInfo"])),
                };
            }
            _ => {}
        }
        Ok(None)
    }
}

fn acted() -> SiftError {
    // The mail itself may have asked for it, so it is not sent for ever.
    SiftError::app(
        UNUSABLE,
        "Codex tried to do more than write, so Sift stopped it. Nothing was changed.",
        true,
    )
}

/// Our own words: the program's may quote the mail.
fn explain(info: &Value) -> SiftError {
    let kind = info.as_str().or_else(|| {
        let object = info.as_object()?;
        object.keys().next().map(String::as_str)
    });
    log::warn!("codex failed: {}", kind.unwrap_or("unknown"));
    match kind.unwrap_or("") {
        "usageLimitExceeded" | "sessionBudgetExceeded" => SiftError::app(
            "ai_plan_limit",
            "You’ve reached the usage limit of your ChatGPT plan.",
            false,
        ),
        "unauthorized" => failed(
            "Codex needs you to sign in again. Run “codex login” in a terminal.",
            false,
        ),
        "contextWindowExceeded" => unusable("This is too long for the model."),
        "modelNotFound" => failed(
            "This model isn’t available to you. Choose another in Settings.",
            false,
        ),
        "rateLimitExceeded" | "serverOverloaded" => {
            failed("ChatGPT is busy. Wait a little and try again.", true)
        }
        "httpConnectionFailed" | "responseStreamConnectionFailed" => failed(
            "Couldn’t reach ChatGPT. Check your connection and try again.",
            true,
        ),
        "responseStreamDisconnected" => {
            interrupted("Couldn’t reach ChatGPT. Check your connection and try again.")
        }
        _ => interrupted("Codex couldn’t finish. Try again."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> Request {
        Request {
            instructions: "Reply with the single word in “word”, nothing else.".into(),
            data: json!({ "word": text }),
            schema: None,
            quick: true,
        }
    }

    fn event(method: &str, params: Value) -> Value {
        json!({ "method": method, "params": params })
    }

    #[test]
    fn nothing_the_user_set_up_for_codex_is_available() {
        let config = json!({ "config": { "mcp_servers": { "gmail": { "command": "x" } } } });
        let start = thread("m", &request("private"), Path::new("/empty"), &config);
        assert_eq!(start["config"]["mcp_servers"]["gmail"]["enabled"], false);
        assert_eq!(start["environments"], json!([]));
        assert_eq!(start["sandbox"], "read-only");
        assert_eq!(start["ephemeral"], true);
        assert!(
            !start.to_string().contains("private"),
            "mail is not an instruction"
        );
    }

    #[test]
    fn only_the_answer_is_shown_and_any_action_ends_it() {
        let heard = std::sync::Mutex::new(String::new());
        let hear = |t: &str| heard.lock().unwrap().push_str(t);
        let start = |id: &str, kind: &str, phase: &str| {
            event(
                "item/started",
                json!({ "item": { "id": id, "type": kind, "phase": phase } }),
            )
        };
        let delta = |id: &str, text: &str| {
            event(
                "item/agentMessage/delta",
                json!({ "itemId": id, "delta": text }),
            )
        };
        let mut good = Answer::default();
        for message in [
            start("0", "userMessage", ""),
            start("1", "agentMessage", "commentary"),
            delta("1", "Let me look."),
            start("2", "agentMessage", "final_answer"),
            delta("2", "Hel"),
            delta("2", "lo"),
        ] {
            assert!(good.take(&message, &hear).unwrap().is_none());
        }
        let done = event(
            "turn/completed",
            json!({ "turn": { "status": "completed" } }),
        );
        assert_eq!(good.take(&done, &hear).unwrap().unwrap(), "Hello");
        assert_eq!(*heard.lock().unwrap(), "Hello");

        for kind in [
            "commandExecution",
            "fileChange",
            "mcpToolCall",
            "webSearch",
            "new",
        ] {
            assert!(
                Answer::default()
                    .take(&start("3", kind, ""), &hear)
                    .is_err(),
                "{kind}"
            );
        }
        let permission =
            json!({ "id": 9, "method": "item/fileChange/requestApproval", "params": {} });
        assert!(Answer::default().take(&permission, &hear).is_err());
        assert!(
            Answer::default().take(&done, &hear).is_err(),
            "no text is not an empty answer"
        );
    }

    #[test]
    fn a_failure_says_what_to_do() {
        let fail = |info: Value| {
            let turn = json!({ "status": "failed", "error": { "message": "private", "codexErrorInfo": info } });
            let message = event("turn/completed", json!({ "turn": turn }));
            Answer::default()
                .take(&message, &|_| {})
                .unwrap_err()
                .to_string()
        };
        assert!(fail(json!("usageLimitExceeded")).contains("limit"));
        assert!(fail(json!("unauthorized")).contains("codex login"));
        assert!(
            fail(json!({ "httpConnectionFailed": { "httpStatusCode": null } }))
                .contains("connection")
        );
        assert!(!fail(json!("other")).contains("private"));
    }

    #[test]
    fn the_plan_is_named_and_the_recommended_model_is_first() {
        let plus = json!({ "type": "chatgpt", "email": "a@x.com", "planType": "plus" });
        assert_eq!(describe(&plus).unwrap(), "a@x.com (Plus)");
        assert!(describe(&json!({ "type": "apiKey" }))
            .unwrap()
            .contains("billed by use"));
        assert!(describe(&Value::Null).is_none());
        let list = json!([
            { "model": "old", "displayName": "Old" },
            { "model": "secret", "hidden": true },
            { "model": "best", "displayName": "Best", "isDefault": true },
        ]);
        let ids: Vec<_> = parse_models(&list).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["best", "old"]);
    }

    /// Uses the real program and a little of its plan:
    /// `cargo test --lib real_codex -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs Codex, signed in"]
    async fn real_codex_answers() {
        let (account, models) = account_and_models().await.unwrap();
        assert!(!account.is_empty() && !models.is_empty());
        let heard = std::sync::Mutex::new(String::new());
        let hear = |t: &str| heard.lock().unwrap().push_str(t);
        let answer = run(&models[0].id, &request("walnut"), &hear).await.unwrap();
        assert!(answer.to_lowercase().contains("walnut"), "{answer}");
        assert_eq!(answer, *heard.lock().unwrap());
    }
}
