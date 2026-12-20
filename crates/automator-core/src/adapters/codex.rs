use crate::{
    adapters::{BuiltCommand, collect_files, native_reopen_command, str_arg},
    models::{Model, RunMetrics, Tool},
};
use std::{
    fs,
    io::BufRead,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub fn build_run(model: &Model, project_dir: &Path, prompt: &str) -> BuiltCommand {
    codex_cmd(model, project_dir, None, prompt)
}

pub fn build_continue(model: &Model, project_dir: &Path, session_id: &str) -> BuiltCommand {
    codex_cmd(model, project_dir, Some(session_id), "continue")
}

fn codex_cmd(
    model: &Model,
    project_dir: &Path,
    session_id: Option<&str>,
    prompt: &str,
) -> BuiltCommand {
    let mut args = vec![
        "exec".into(),
        "--cd".into(),
        std::path::absolute(project_dir)
            .unwrap_or_else(|_| project_dir.to_path_buf())
            .display()
            .to_string(),
        "--sandbox".into(),
        "workspace-write".into(),
    ];
    if session_id.is_some() {
        args.push("resume".into());
    }
    args.extend(["--model".into(), model.model_id.clone()]);
    if let Some(effort) = str_arg(model.args.get("effort")) {
        args.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    args.push("--".into());
    if let Some(id) = session_id {
        args.push(id.into());
    }
    args.push(prompt.into());

    BuiltCommand {
        program: "codex".into(),
        args,
        stdin_null: true,
        reopen_cmd: native_reopen_command(Tool::Codex, project_dir, session_id),
    }
}

pub fn parse_metrics(
    project_dir: &Path,
    since: Option<SystemTime>,
    id: Option<&str>,
) -> RunMetrics {
    let home = std::env::var_os("CODEX_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|p| p.join(".codex")));
    home.and_then(|h| codex_metrics_in(&h, project_dir, since, id))
        .unwrap_or_default()
}

fn codex_metrics_in(
    home: &Path,
    project_dir: &Path,
    since: Option<SystemTime>,
    id: Option<&str>,
) -> Option<RunMetrics> {
    let canonical = fs::canonicalize(project_dir).ok();
    let project_dir = canonical.as_deref().unwrap_or(project_dir);
    let mut files = Vec::new();
    collect_files(&home.join("sessions"), "jsonl", &mut files);
    if since.is_none() {
        collect_files(&home.join("archived_sessions"), "jsonl", &mut files);
    }
    let suffix = id.map(|id| format!("-{id}.jsonl"));
    let mut candidates = files
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?;
            if !name.starts_with("rollout-") || suffix.as_ref().is_some_and(|s| !name.ends_with(s))
            {
                return None;
            }
            let modified = fs::metadata(&path).ok()?.modified().ok()?;
            (!since.is_some_and(|cutoff| modified < cutoff)).then_some((modified, path))
        })
        .collect::<Vec<_>>();
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    candidates.into_iter().find_map(|(_, path)| {
        let file = fs::File::open(path).ok()?;
        parse_rollout(std::io::BufReader::new(file), project_dir, id)
    })
}

fn parse_rollout(
    mut reader: impl BufRead,
    project_dir: &Path,
    id: Option<&str>,
) -> Option<RunMetrics> {
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let header: serde_json::Value = serde_json::from_str(&line).ok()?;
    let meta = header.get("payload")?;
    let session_id = meta.get("id")?.as_str()?;
    if header.get("type")?.as_str()? != "session_meta"
        || session_id.is_empty()
        || id.is_some_and(|id| id != session_id)
        || Path::new(meta.get("cwd")?.as_str()?) != project_dir
        || meta.pointer("/source/subagent").is_some()
    {
        return None;
    }

    let mut metrics = RunMetrics::default();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if let Some(snap) = usage_snapshot(&line) {
                    metrics = snap;
                }
            }
        }
    }
    metrics.session_id = Some(session_id.to_owned());
    metrics.tool_version = meta
        .get("cli_version")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    Some(metrics)
}

fn usage_snapshot(line: &str) -> Option<RunMetrics> {
    if !line.contains("\"token_count\"") {
        return None;
    }
    let event: serde_json::Value = serde_json::from_str(line).ok()?;
    if event.get("type")?.as_str()? != "event_msg"
        || event.pointer("/payload/type")?.as_str()? != "token_count"
    {
        return None;
    }
    let usage = event.pointer("/payload/info/total_token_usage")?;
    let input = usage.get("input_tokens")?.as_u64()?;
    let output = usage.get("output_tokens")?.as_u64()?;
    let cache_read = usage.get("cached_input_tokens").and_then(|v| v.as_u64());
    let cache_write = usage
        .get("cache_write_input_tokens")
        .and_then(|v| v.as_u64());
    let reasoning = usage
        .get("reasoning_output_tokens")
        .and_then(|v| v.as_u64());
    Some(RunMetrics {
        input_tokens: Some(
            input
                .saturating_sub(cache_read.unwrap_or(0))
                .saturating_sub(cache_write.unwrap_or(0)),
        ),
        output_tokens: Some(output.saturating_sub(reasoning.unwrap_or(0))),
        reasoning_tokens: reasoning,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        total_tokens: Some(
            usage
                .get("total_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or_else(|| input.saturating_add(output)),
        ),
        ..Default::default()
    })
}
