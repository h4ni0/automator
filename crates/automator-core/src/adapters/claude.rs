use crate::{
    adapters::{BuiltCommand, bool_arg, collect_files, native_reopen_command, str_arg},
    models::{Model, RunMetrics, Tool},
};
use serde_json::Value;
use std::{fs, path::Path, time::SystemTime};

pub fn build_run(
    model: &Model,
    project_dir: &Path,
    prompt: &str,
    session_title: &str,
) -> BuiltCommand {
    let mut args = vec![
        "--print".into(),
        "--model".into(),
        model.model_id.clone(),
        "--name".into(),
        session_title.into(),
    ];
    append_common(model, &mut args);
    args.push(prompt.into());
    BuiltCommand {
        program: "claude".into(),
        args,
        stdin_null: true,
        reopen_cmd: native_reopen_command(Tool::Claude, project_dir, None),
    }
}

pub fn build_continue(model: &Model, project_dir: &Path, session_id: &str) -> BuiltCommand {
    let mut args = vec![
        "--print".into(),
        "--resume".into(),
        session_id.into(),
        "--model".into(),
        model.model_id.clone(),
    ];
    append_common(model, &mut args);
    args.push("continue".into());
    BuiltCommand {
        program: "claude".into(),
        args,
        stdin_null: true,
        reopen_cmd: native_reopen_command(Tool::Claude, project_dir, Some(session_id)),
    }
}

fn append_common(model: &Model, args: &mut Vec<String>) {
    if let Some(effort) = str_arg(model.args.get("effort")) {
        args.extend(["--effort".into(), effort]);
    }
    if bool_arg(model.args.get("dangerously_skip_permissions")) {
        args.push("--dangerously-skip-permissions".into());
    }
}

pub fn parse_metrics(
    project_dir: &Path,
    since: SystemTime,
    existing_session_id: Option<&str>,
) -> RunMetrics {
    let Some(home) = dirs::home_dir() else {
        return RunMetrics::default();
    };
    let projects_root = home.join(".claude/projects");
    if !projects_root.exists() {
        return RunMetrics::default();
    }
    let canonical = fs::canonicalize(project_dir).unwrap_or_else(|_| project_dir.to_path_buf());
    let encoded = canonical
        .display()
        .to_string()
        .replace(['/', '\\', '.', '_'], "-");

    let mut files = Vec::new();
    let candidate_dir = projects_root.join(&encoded);
    if candidate_dir.exists() {
        collect_files(&candidate_dir, "jsonl", &mut files);
    } else {
        collect_files(&projects_root, "jsonl", &mut files);
    }

    let mut matching = files
        .into_iter()
        .filter_map(|path| {
            if let Some(id) = existing_session_id {
                if path.file_stem().and_then(|s| s.to_str()) != Some(id) {
                    return None;
                }
            }
            let modified = fs::metadata(&path).ok()?.modified().ok()?;
            if existing_session_id.is_none() && modified < since {
                return None;
            }
            Some((modified, path))
        })
        .collect::<Vec<_>>();
    matching.sort_by_key(|(m, _)| *m);

    let Some((_, path)) = matching.pop() else {
        return RunMetrics {
            session_id: existing_session_id.map(str::to_owned),
            ..Default::default()
        };
    };

    let Ok(text) = fs::read_to_string(&path) else {
        return RunMetrics::default();
    };
    let session_id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::to_owned)
        .or_else(|| existing_session_id.map(str::to_owned));

    let mut input = 0u64;
    let mut output = 0u64;
    let mut cache_read = 0u64;
    let mut cache_write = 0u64;
    let mut saw_usage = false;

    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(usage) = v.pointer("/message/usage") else {
            continue;
        };
        saw_usage = true;
        input += usage
            .get("input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        output += usage
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        cache_read += usage
            .get("cache_read_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        cache_write += usage
            .get("cache_creation_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
    }

    let mut m = RunMetrics {
        session_id,
        ..Default::default()
    };
    if saw_usage {
        m.input_tokens = Some(input);
        m.output_tokens = Some(output);
        m.cache_read_tokens = Some(cache_read);
        m.cache_write_tokens = Some(cache_write);
        m.total_tokens = Some(input + output + cache_read + cache_write);
    }
    m
}
