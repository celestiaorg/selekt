//! Codex (`codex exec --json`), read-only and reaching the database through
//! Selekt's MCP server.

use serde_json::Value;
use tauri::ipc::Channel;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use super::{drain_stderr, output, send, spawn, AgentModel, Reply, Session};
use crate::recorder::SharedRecorder;
use crate::types::{AiStreamEvent, TokenUsage};

fn toml_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    path: &str,
    model: Option<&str>,
    system_prompt: &str,
    prompt: &str,
    mcp_url: Option<&str>,
    on_event: Option<&Channel<AiStreamEvent>>,
    session: Session<'_>,
    recorder: Option<&SharedRecorder>,
) -> Result<Reply, String> {
    let record = |f: &dyn Fn(&mut crate::recorder::TurnRecorder)| {
        if let Some(r) = recorder {
            f(&mut r.lock().unwrap());
        }
    };
    let mut cmd = Command::new(path);
    cmd.arg("exec");
    if let Session::Resume(_) = session {
        // `exec resume` takes no -s/-C: the sandbox goes through config, the cwd through spawn.
        cmd.arg("resume");
    }
    cmd.args(["--json", "--skip-git-repo-check"])
        .args([
            "-c",
            r#"sandbox_mode="read-only""#,
            "-c",
            r#"approval_policy="never""#,
        ])
        .arg("-c")
        .arg(format!(
            "developer_instructions={}",
            toml_str(system_prompt)
        ));
    if let Session::Ephemeral = session {
        cmd.arg("--ephemeral");
    }
    if let Some(m) = model {
        cmd.arg("-m").arg(m);
    }
    if let Some(url) = mcp_url {
        cmd.arg("-c")
            .arg(format!("mcp_servers.selekt.url={}", toml_str(url)))
            .args([
                "-c",
                r#"mcp_servers.selekt.default_tools_approval_mode="approve""#,
            ]);
    }
    cmd.arg("--");
    if let Session::Resume(id) = session {
        cmd.arg(id);
    }
    cmd.arg(prompt);
    let mut child = spawn(cmd, std::process::Stdio::null())?;
    let stderr = drain_stderr(&mut child);
    let mut lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).lines();

    let mut text = String::new();
    let mut usage = TokenUsage::default();
    let mut thread = match session {
        Session::Resume(id) => Some(id.to_string()),
        _ => None,
    };
    let mut error: Option<String> = None;
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        let Ok(ev) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let item = &ev["item"];
        match (
            ev["type"].as_str().unwrap_or(""),
            item["type"].as_str().unwrap_or(""),
        ) {
            ("item.completed", "agent_message") => {
                let mut chunk = item["text"].as_str().unwrap_or("").to_string();
                if !text.is_empty() && !chunk.is_empty() {
                    let sep = if text.ends_with("\n\n") {
                        ""
                    } else if text.ends_with('\n') {
                        "\n"
                    } else {
                        "\n\n"
                    };
                    chunk.insert_str(0, sep);
                }
                text.push_str(&chunk);
                record(&|r| r.text(&chunk));
                send(on_event, AiStreamEvent::Delta { content: chunk });
            }
            ("item.started", "reasoning") => send(on_event, AiStreamEvent::Thinking),
            ("item.completed", "reasoning") => {
                let thought = item["text"].as_str().unwrap_or("").to_string();
                record(&|r| r.thinking(&thought));
            }
            ("thread.started", _) => {
                thread = ev["thread_id"].as_str().map(str::to_string).or(thread)
            }
            ("turn.failed", _) => error = ev["error"]["message"].as_str().map(str::to_string),
            // Transient stream errors are retried; only the turn's outcome counts.
            ("error", _) => error = ev["message"].as_str().map(str::to_string),
            ("turn.completed", _) => {
                error = None;
                usage += TokenUsage::codex(&ev["usage"]);
            }
            _ => {}
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr = stderr.await.unwrap_or_default();
    if let Some(e) = error {
        return Err(format!("Codex: {}", e));
    }
    if !status.success() {
        return Err(format!("Codex exited with {}: {}", status, stderr.trim()));
    }
    let session = if let Session::Ephemeral = session {
        None
    } else {
        thread
    };
    Ok(Reply {
        text,
        usage,
        session,
    })
}

/// Models Codex lists for the signed-in account.
pub(super) async fn status(
    path: &str,
    signed_out: impl Fn() -> String,
) -> Result<Vec<AgentModel>, String> {
    if !output(path, &["login", "status"]).await?.status.success() {
        return Err(signed_out());
    }
    let out = output(path, &["debug", "models"]).await?;
    let json: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let mut listed: Vec<&Value> = json["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["visibility"] == "list")
        .collect();
    listed.sort_by_key(|m| m["priority"].as_i64().unwrap_or(i64::MAX));
    Ok(listed
        .iter()
        .filter_map(|m| {
            let slug = m["slug"].as_str()?;
            Some(AgentModel::new(
                slug,
                m["display_name"].as_str().unwrap_or(slug),
            ))
        })
        .collect())
}
