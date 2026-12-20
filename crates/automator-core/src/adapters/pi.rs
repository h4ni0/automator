use crate::{
    adapters::{BuiltCommand, bool_arg, collect_files, native_reopen_command, str_arg},
    models::{Model, RunMetrics, Tool},
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

pub fn build_run(
    model: &Model,
    project_dir: &Path,
    prompt_path: &Path,
    session_title: &str,
) -> BuiltCommand {
    let mut args = vec![
        "--print".into(),
        "--provider".into(),
        model.provider.clone(),
        "--model".into(),
        model.model_id.clone(),
        "--name".into(),
        session_title.into(),
    ];
    append_common(model, &mut args);
    args.push(format!("@{}", prompt_path.display()));
    BuiltCommand {
        program: "pi".into(),
        args,
        stdin_null: true,
        reopen_cmd: native_reopen_command(Tool::Pi, project_dir, None),
    }
}

pub fn build_continue(model: &Model, project_dir: &Path, session_id: &str) -> BuiltCommand {
    let mut args = vec![
        "--print".into(),
        "--session".into(),
        session_id.into(),
        "--provider".into(),
        model.provider.clone(),
        "--model".into(),
        model.model_id.clone(),
    ];
    append_common(model, &mut args);
    args.push("continue".into());
    BuiltCommand {
        program: "pi".into(),
        args,
        stdin_null: true,
        reopen_cmd: native_reopen_command(Tool::Pi, project_dir, Some(session_id)),
    }
}

fn append_common(model: &Model, args: &mut Vec<String>) {
    if let Some(thinking) = str_arg(model.args.get("thinking")) {
        args.extend(["--thinking".into(), thinking]);
    }
    if bool_arg(model.args.get("approve")) {
        args.push("--approve".into());
    }
    if let Some(session_dir) = str_arg(model.args.get("session_dir")) {
        args.extend(["--session-dir".into(), session_dir]);
    }
}

pub fn parse_metrics(project_dir: &Path, session_title: &str, since: SystemTime) -> RunMetrics {
    let root = std::env::var_os("PI_CODING_AGENT_SESSION_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".pi/agent/sessions")));
    let Some(root) = root else {
        return RunMetrics::default();
    };
    let cutoff = since
        .checked_sub(Duration::from_secs(300))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut files = Vec::new();
    collect_files(&root, "jsonl", &mut files);
    files.retain(|p| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .map(|modified| modified >= cutoff)
            .unwrap_or(false)
    });

    let project_str = project_dir.display().to_string();
    let mut scored = files
        .into_iter()
        .filter_map(|path| {
            let text = fs::read_to_string(&path).ok()?;
            let mut score = 0u8;
            if text.contains(&project_str) {
                score = score.max(2);
            }
            if text.contains(session_title) {
                score = score.max(1);
            }
            (score > 0).then_some((score, path, text))
        })
        .collect::<Vec<_>>();
    scored.sort_by_key(|(s, p, _)| (*s, fs::metadata(p).and_then(|m| m.modified()).ok()));

    let Some((_, path, text)) = scored.pop() else {
        return RunMetrics::default();
    };

    let mut m = RunMetrics {
        session_id: path.file_stem().and_then(|s| s.to_str()).map(|s| {
            s.split_once('_')
                .map(|(_, id)| id.to_string())
                .unwrap_or_else(|| s.to_string())
        }),
        ..Default::default()
    };

    let mut input = 0u64;
    let mut output = 0u64;
    let mut cache_read = 0u64;
    let mut cache_write = 0u64;
    let mut total = 0u64;
    let mut cost = 0.0f64;
    let mut saw_usage = false;

    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(u) = v.pointer("/message/usage").or_else(|| v.get("usage")) else {
            continue;
        };
        saw_usage = true;
        let i = u.get("input").and_then(Value::as_u64).unwrap_or(0);
        let o = u.get("output").and_then(Value::as_u64).unwrap_or(0);
        let cr = u
            .get("cacheRead")
            .or_else(|| u.get("cache_read"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cw = u
            .get("cacheWrite")
            .or_else(|| u.get("cache_write"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        input += i;
        output += o;
        cache_read += cr;
        cache_write += cw;
        total += u
            .get("totalTokens")
            .or_else(|| u.get("total_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(i + o + cr + cw);
        cost += u
            .pointer("/cost/total")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
    }

    if saw_usage {
        m.input_tokens = Some(input);
        m.output_tokens = Some(output);
        m.reasoning_tokens = Some(0);
        m.cache_read_tokens = Some(cache_read);
        m.cache_write_tokens = Some(cache_write);
        m.total_tokens = Some(total);
        if cost > 0.0 {
            m.cost_usd = Some(cost);
        }
    }
    m
}
