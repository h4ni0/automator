pub mod agy;
pub mod claude;
pub mod codex;
pub mod opencode;
pub mod pi;

use crate::{
    models::{Model, RunMetrics, Tool},
    paths::shell_quote,
};
use anyhow::Result;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct BuiltCommand {
    pub program: String,
    pub args: Vec<String>,
    pub stdin_null: bool,
    pub reopen_cmd: String,
}

pub fn build_run_command(
    model: &Model,
    project_dir: &Path,
    prompt_path: &Path,
    prompt: &str,
    session_title: &str,
) -> BuiltCommand {
    match model.tool {
        Tool::Opencode => opencode::build_run(model, project_dir, prompt, session_title),
        Tool::Claude => claude::build_run(model, project_dir, prompt, session_title),
        Tool::Codex => codex::build_run(model, project_dir, prompt),
        Tool::Pi => pi::build_run(model, project_dir, prompt_path, session_title),
        Tool::Agy => agy::build_run(model, project_dir, prompt),
    }
}

pub fn build_continue_command(
    model: &Model,
    project_dir: &Path,
    session_id: &str,
) -> Result<BuiltCommand> {
    match model.tool {
        Tool::Opencode => Ok(opencode::build_continue(model, project_dir, session_id)),
        Tool::Claude => Ok(claude::build_continue(model, project_dir, session_id)),
        Tool::Codex => Ok(codex::build_continue(model, project_dir, session_id)),
        Tool::Pi => Ok(pi::build_continue(model, project_dir, session_id)),
        Tool::Agy => Ok(agy::build_continue(model, project_dir, session_id)),
    }
}

pub fn native_reopen_command(tool: Tool, project_dir: &Path, session_id: Option<&str>) -> String {
    let dir = shell_quote(&project_dir.display().to_string());
    match (tool, session_id) {
        (Tool::Opencode, Some(id)) => format!("cd {dir} && opencode --session {}", shell_quote(id)),
        (Tool::Opencode, None) => format!("cd {dir} && opencode"),
        (Tool::Claude, Some(id)) => format!("cd {dir} && claude --resume {}", shell_quote(id)),
        (Tool::Claude, None) => format!("cd {dir} && claude"),
        (Tool::Codex, Some(id)) => format!("cd {dir} && codex resume {}", shell_quote(id)),
        (Tool::Codex, None) => format!("cd {dir} && codex"),
        (Tool::Pi, Some(id)) => format!("cd {dir} && pi --session {}", shell_quote(id)),
        (Tool::Pi, None) => format!("cd {dir} && pi"),
        (Tool::Agy, Some(id)) => format!("cd {dir} && agy --conversation {}", shell_quote(id)),
        (Tool::Agy, None) => format!("cd {dir} && agy"),
    }
}

pub fn discover_metrics(
    tool: Tool,
    project_dir: &Path,
    log_path: &Path,
    session_title: &str,
    since: SystemTime,
    existing_session_id: Option<&str>,
) -> RunMetrics {
    match tool {
        Tool::Opencode => {
            opencode::parse_metrics(project_dir, session_title, since, existing_session_id)
        }
        Tool::Claude => claude::parse_metrics(project_dir, since, existing_session_id),
        Tool::Codex => codex::parse_metrics(project_dir, Some(since), existing_session_id),
        Tool::Pi => pi::parse_metrics(project_dir, session_title, since),
        Tool::Agy => agy::parse_metrics(log_path, existing_session_id),
    }
}

pub async fn collect_metrics(
    tool: Tool,
    project_dir: &Path,
    log_path: &Path,
    session_title: &str,
    started: Instant,
    existing_session_id: Option<&str>,
) -> RunMetrics {
    let since = SystemTime::now()
        .checked_sub(started.elapsed())
        .unwrap_or(SystemTime::UNIX_EPOCH);

    let mut metrics = discover_metrics(
        tool,
        project_dir,
        log_path,
        session_title,
        since,
        existing_session_id,
    );

    if metrics.tool_version.is_none() {
        metrics.tool_version = installed_version(tool).await;
    }
    metrics
}

pub async fn installed_version(tool: Tool) -> Option<String> {
    let output = Command::new(tool.binary())
        .arg("--version")
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text.lines().next()?.trim();
    if first.is_empty() {
        None
    } else {
        Some(first.to_string())
    }
}

pub(crate) fn str_arg(val: Option<&Value>) -> Option<String> {
    val.and_then(|v| {
        v.as_str()
            .map(ToOwned::to_owned)
            .or_else(|| v.as_bool().map(|b| b.to_string()))
    })
}

pub(crate) fn bool_arg(val: Option<&Value>) -> bool {
    val.and_then(Value::as_bool).unwrap_or(false)
}

pub(crate) fn collect_files(root: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, ext, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some(ext) {
            out.push(path);
        }
    }
}
