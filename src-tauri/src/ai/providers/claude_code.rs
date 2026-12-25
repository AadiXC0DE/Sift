//! A Claude plan, through the Claude Code program the user installed.
//!
//! Anthropic does not let apps offer a Claude login or handle its tokens, so
//! Sift starts the unmodified program and reads what it prints. Everything
//! that makes it an agent is switched off: tools, extensions, project files
//! and saved sessions. It runs in an empty folder and only writes text.

use super::Model;
use crate::ai::{failed, OnText, Request};
use crate::errors::SiftError;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const SILENCE: Duration = Duration::from_secs(120);

/// Names Claude Code resolves to the newest model of each kind.
pub fn models() -> Vec<Model> {
    vec![
        Model::new("opus", "Claude Opus"),
        Model::new("sonnet", "Claude Sonnet"),
        Model::new("haiku", "Claude Haiku"),
    ]
}

/// Find the program. Apps started from a dock or menu do not get the shell's
/// PATH, so the places its installers use are checked too.
pub fn find() -> Option<PathBuf> {
    let (name, home) = if cfg!(windows) {
        ("claude.exe", "USERPROFILE")
    } else {
        ("claude", "HOME")
    };
    let mut folders: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os(home).map(PathBuf::from) {
        folders.extend([".local/bin", ".claude/local", ".npm-global/bin"].map(|f| home.join(f)));
    }
    if cfg!(windows) {
        if let Some(data) = std::env::var_os("APPDATA") {
            // npm puts a script on PATH; the program is inside the package.
            folders
                .push(PathBuf::from(data).join("npm/node_modules/@anthropic-ai/claude-code/bin"));
        }
    } else {
        folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    folders
        .into_iter()
        .filter(|f| f.is_absolute())
        .map(|f| f.join(name))
        .find(|p| p.is_file())
}

/// Who is signed in to Claude Code, for example "ana@example.com (Max)".
pub async fn account() -> Result<String, SiftError> {
    let program = find().ok_or_else(missing)?;
    let mut command = command(&program, &std::env::temp_dir());
    command.args(["auth", "status"]).stdin(Stdio::null());
    let output = tokio::time::timeout(Duration::from_secs(20), command.output())
        .await
        .map_err(|_| failed("Claude Code didn’t answer. Try again.", true))?
        .map_err(|_| missing())?;
    let Ok(status) = serde_json::from_slice::<Value>(&output.stdout) else {
        return Err(failed(
            "Claude Code didn’t start properly. Update it, or run “claude” in a terminal to see why.",
            false,
        ));
    };
    if status["loggedIn"] != true {
        return Err(failed(
            "Claude Code isn’t signed in. Run “claude” in a terminal, sign in, then connect again.",
            false,
        ));
    }
    Ok(describe(&status))
}

fn describe(status: &Value) -> String {
    let email = status["email"].as_str().unwrap_or("");
    if status["authMethod"]
        .as_str()
        .is_some_and(|m| m != "claude.ai")
    {
        return format!("{email} (not a plan: billed by use)")
            .trim()
            .to_string();
    }
    let mut plan = status["subscriptionType"]
        .as_str()
        .unwrap_or("")
        .to_string();
    if let Some(first) = plan.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    match (email, plan.as_str()) {
        ("", plan) => plan.to_string(),
        (email, "") => email.to_string(),
        (email, plan) => format!("{email} ({plan})"),
    }
}

fn missing() -> SiftError {
    failed("Claude Code isn’t installed on this computer.", false)
}

fn command(program: &Path, folder: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(folder)
        .kill_on_drop(true)
        // A key in the environment would be billed instead of the plan.
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN");
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
}

fn arguments(model: &str, request: &Request) -> Vec<String> {
    let instructions = request.instructions_with_schema();
    [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--effort",
        if request.quick { "low" } else { "medium" },
        "--model",
        model,
        "--system-prompt",
        &instructions,
    ]
    .map(String::from)
    .to_vec()
}

/// An empty folder that disappears with the request.
struct EmptyFolder(PathBuf);

impl EmptyFolder {
    fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("sift-ai-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for EmptyFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}

pub async fn run(model: &str, request: &Request, on_text: OnText<'_>) -> Result<String, SiftError> {
    let program = find().ok_or_else(missing)?;
    let folder = EmptyFolder::new()?;
    let mut child = command(&program, &folder.0)
        .args(arguments(model, request))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| missing())?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(failed("Claude Code didn’t start. Try again.", true));
    };
    // Written while reading, so neither side waits for a full pipe. The mail
    // goes through stdin because other programs can read a command line.
    let input = request.input();
    let write = async move {
        let _ = stdin.write_all(input.as_bytes()).await;
    };
    let read = async {
        let mut lines = BufReader::new(stdout).lines();
        let mut outcome = Outcome::default();
        loop {
            let line = tokio::time::timeout(SILENCE, lines.next_line())
                .await
                .map_err(|_| failed("Claude Code stopped answering. Try again.", true))??;
            let Some(line) = line else { break };
            if let Ok(event) = serde_json::from_str::<Value>(&line) {
                outcome.take(&event, on_text);
            }
        }
        outcome.finish()
    };
    // Reading decides when this is over: a program that hangs would never
    // take the rest of the input either.
    tokio::pin!(write, read);
    let answer = tokio::select! {
        answer = &mut read => answer,
        _ = &mut write => read.await,
    };
    if answer.is_err() {
        let _ = child.start_kill();
    }
    let _ = child.wait().await;
    answer
}

#[derive(Default)]
struct Outcome {
    text: String,
    result: Option<Result<String, String>>,
}

impl Outcome {
    fn take(&mut self, event: &Value, on_text: OnText<'_>) {
        match event["type"].as_str() {
            Some("stream_event") if event["event"]["delta"]["type"] == "text_delta" => {
                let delta = event["event"]["delta"]["text"].as_str().unwrap_or("");
                self.text.push_str(delta);
                on_text(delta);
            }
            Some("result") => {
                let text = event["result"].as_str().unwrap_or("").to_string();
                let failed = event["is_error"] == true || event["subtype"] != "success";
                self.result = Some(if failed { Err(text) } else { Ok(text) });
            }
            _ => {}
        }
    }

    fn finish(self) -> Result<String, SiftError> {
        match self.result {
            Some(Ok(text)) if self.text.is_empty() => Ok(text),
            Some(Ok(_)) => Ok(self.text),
            Some(Err(reason)) => {
                // Shown as our own words: the program's may quote the mail.
                let reason = reason.to_lowercase();
                let about = |words: &[&str]| words.iter().any(|w| reason.contains(w));
                Err(if about(&["limit"]) {
                    failed(
                        "You’ve reached a limit on your Claude plan. Try again later.",
                        false,
                    )
                } else if about(&["log in", "login", "auth", "api key"]) {
                    failed(
                        "Claude Code needs you to sign in again. Run “claude” in a terminal.",
                        false,
                    )
                } else {
                    failed("Claude Code couldn’t finish. Try again.", true)
                })
            }
            None => Err(failed(
                "Claude Code stopped before finishing. Try again.",
                true,
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(text: &str) -> Request {
        Request {
            instructions: "Reply with the single word in “word”, nothing else.".into(),
            data: json!({ "word": text }),
            schema: None,
            quick: true,
        }
    }

    #[test]
    fn claude_code_starts_without_anything_it_could_act_with() {
        let args = arguments("opus", &request("private"));
        let value = |flag: &str| {
            let at = args.iter().position(|a| a == flag).expect(flag);
            args[at + 1].as_str()
        };
        assert_eq!(value("--tools"), "");
        assert_eq!(value("--setting-sources"), "");
        for flag in [
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--no-session-persistence",
        ] {
            assert!(args.iter().any(|a| a == flag), "{flag}");
        }
        assert!(!args.iter().any(|a| a.contains("dangerously")));
        assert!(!args.iter().any(|a| a.contains("private")));
    }

    #[test]
    fn output_is_streamed_and_errors_are_explained() {
        let heard = std::sync::Mutex::new(String::new());
        let hear = |t: &str| heard.lock().unwrap().push_str(t);
        let delta = |kind: &str, text: &str| json!({ "type": "stream_event", "event": { "delta": { "type": kind, "text": text } } });
        let mut good = Outcome::default();
        for event in [
            json!({ "type": "system", "subtype": "init" }),
            delta("thinking_delta", "hm"),
            delta("text_delta", "Hel"),
            delta("text_delta", "lo"),
            json!({ "type": "result", "subtype": "success", "is_error": false, "result": "Hello" }),
        ] {
            good.take(&event, &hear);
        }
        assert_eq!(good.finish().unwrap(), "Hello");
        assert_eq!(*heard.lock().unwrap(), "Hello");

        let mut bad = Outcome::default();
        let limit = "You've hit your session limit";
        bad.take(
            &json!({ "type": "result", "subtype": "success", "is_error": true, "result": limit }),
            &hear,
        );
        let shown = bad.finish().unwrap_err().to_string();
        assert!(shown.contains("limit on your Claude plan"));
        assert!(
            Outcome::default().finish().is_err(),
            "a program that died is not an empty answer"
        );
    }

    #[test]
    fn the_plan_is_named() {
        let max = json!({ "email": "a@x.com", "subscriptionType": "max" });
        assert_eq!(describe(&max), "a@x.com (Max)");
        assert_eq!(describe(&json!({ "subscriptionType": "pro" })), "Pro");
        let key = json!({ "email": "a@x.com", "authMethod": "console" });
        assert!(describe(&key).contains("billed by use"));
    }

    /// Uses the real program and a little of its plan:
    /// `cargo test --lib real_claude_code -- --ignored`
    #[tokio::test]
    #[ignore = "needs Claude Code, signed in"]
    async fn real_claude_code_answers() {
        assert!(account().await.is_ok());
        let heard = std::sync::Mutex::new(String::new());
        let hear = |t: &str| heard.lock().unwrap().push_str(t);
        let answer = run("haiku", &request("walnut"), &hear).await.unwrap();
        assert!(answer.to_lowercase().contains("walnut"), "{answer}");
        assert_eq!(answer, *heard.lock().unwrap());
    }
}
