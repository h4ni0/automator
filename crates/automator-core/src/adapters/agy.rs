use crate::{
    adapters::{BuiltCommand, bool_arg, native_reopen_command, str_arg},
    models::{Model, RunMetrics, Tool},
};
use serde_json::Value;
use std::{fs, path::Path};

pub fn build_run(model: &Model, project_dir: &Path, prompt: &str) -> BuiltCommand {
    let mut args = vec![
        "-p".into(),
        prompt.into(),
        "--model".into(),
        model.model_id.clone(),
        "--output-format".into(),
        "stream-json".into(),
    ];
    append_common_args(model, &mut args);
    BuiltCommand {
        program: "agy".into(),
        args,
        stdin_null: true,
        reopen_cmd: native_reopen_command(Tool::Agy, project_dir, None),
    }
}

pub fn build_continue(model: &Model, project_dir: &Path, session_id: &str) -> BuiltCommand {
    let mut args = vec![
        "--conversation".into(),
        session_id.into(),
        "-p".into(),
        "continue".into(),
        "--model".into(),
        model.model_id.clone(),
        "--output-format".into(),
        "stream-json".into(),
    ];
    append_common_args(model, &mut args);
    BuiltCommand {
        program: "agy".into(),
        args,
        stdin_null: true,
        reopen_cmd: native_reopen_command(Tool::Agy, project_dir, Some(session_id)),
    }
}

fn append_common_args(model: &Model, args: &mut Vec<String>) {
    if let Some(effort) = str_arg(model.args.get("effort")) {
        args.extend(["--effort".into(), effort]);
    }
    if let Some(agent) = str_arg(model.args.get("agent")) {
        args.extend(["--agent".into(), agent]);
    }
    if bool_arg(model.args.get("dangerously_skip_permissions")) {
        args.push("--dangerously-skip-permissions".into());
    }
    if let Some(sandbox) = str_arg(model.args.get("sandbox")) {
        args.extend(["--sandbox".into(), sandbox]);
    }
}

pub fn parse_metrics(log_path: &Path, existing_session_id: Option<&str>) -> RunMetrics {
    let Ok(text) = fs::read_to_string(log_path) else {
        return RunMetrics {
            session_id: existing_session_id.map(str::to_owned),
            ..Default::default()
        };
    };
    parse_stream_json(&text, existing_session_id)
}

pub fn parse_stream_json(text: &str, existing_session_id: Option<&str>) -> RunMetrics {
    let mut metrics = RunMetrics {
        session_id: existing_session_id.map(str::to_owned),
        ..Default::default()
    };

    // Track both authoritative final `result.usage` and summed `step_update.usage`
    // (fallback when a run is stopped/interrupted before the final `result` line).
    let mut saw_final_usage = false;
    let mut step_in = 0u64;
    let mut step_out = 0u64;
    let mut step_think = 0u64;
    let mut step_cr = 0u64;
    let mut step_cw = 0u64;
    let mut saw_step_usage = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        // Extract conversation_id from top-level, `result`, or `step_update`.
        let cid = v
            .get("conversation_id")
            .or_else(|| v.get("session_id"))
            .or_else(|| v.pointer("/result/conversation_id"))
            .or_else(|| v.pointer("/step_update/conversation_id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        if let Some(cid) = cid {
            metrics.session_id = Some(cid.to_string());
        }

        // 1. Nested `result` event (`{"event":"result","result":{"usage":{...}}}`)
        if let Some(usage) = v.pointer("/result/usage").and_then(Value::as_object) {
            saw_final_usage = true;
            apply_usage_obj(&mut metrics, usage);
        } else if v.get("event").and_then(Value::as_str) == Some("step_update") {
            // 2. Per-step `step_update.usage`
            if let Some(usage) = v.pointer("/step_update/usage").and_then(Value::as_object) {
                saw_step_usage = true;
                step_in += usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                step_out += usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                step_think += usage
                    .get("thinking_tokens")
                    .or_else(|| usage.get("reasoning_tokens"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                step_cr += usage
                    .get("cache_read_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                step_cw += usage
                    .get("cache_write_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
            }
        } else if let Some(usage) = v.get("usage").and_then(Value::as_object) {
            // 3. Flat top-level `usage` envelope
            saw_final_usage = true;
            apply_usage_obj(&mut metrics, usage);
        }

        if let Some(cost) = v
            .get("cost_usd")
            .or_else(|| v.pointer("/result/cost_usd"))
            .and_then(Value::as_f64)
        {
            metrics.cost_usd = Some(cost);
        }
    }

    if !saw_final_usage && saw_step_usage {
        metrics.input_tokens = Some(step_in);
        metrics.output_tokens = Some(step_out);
        metrics.reasoning_tokens = Some(step_think);
        metrics.cache_read_tokens = Some(step_cr);
        if step_cw > 0 {
            metrics.cache_write_tokens = Some(step_cw);
        }
    }

    // Recompute total_tokens to include cache/reasoning consistently if missing or smaller than sum
    if metrics.input_tokens.is_some()
        || metrics.output_tokens.is_some()
        || metrics.cache_read_tokens.is_some()
    {
        let sum = metrics.input_tokens.unwrap_or(0)
            + metrics.output_tokens.unwrap_or(0)
            + metrics.reasoning_tokens.unwrap_or(0)
            + metrics.cache_read_tokens.unwrap_or(0)
            + metrics.cache_write_tokens.unwrap_or(0);
        metrics.total_tokens = Some(metrics.total_tokens.unwrap_or(0).max(sum));
    }

    metrics
}

fn apply_usage_obj(metrics: &mut RunMetrics, usage: &serde_json::Map<String, Value>) {
    if let Some(i) = usage.get("input_tokens").and_then(Value::as_u64) {
        metrics.input_tokens = Some(i);
    }
    if let Some(o) = usage.get("output_tokens").and_then(Value::as_u64) {
        metrics.output_tokens = Some(o);
    }
    if let Some(r) = usage
        .get("thinking_tokens")
        .or_else(|| usage.get("reasoning_tokens"))
        .and_then(Value::as_u64)
    {
        metrics.reasoning_tokens = Some(r);
    }
    if let Some(cr) = usage.get("cache_read_tokens").and_then(Value::as_u64) {
        metrics.cache_read_tokens = Some(cr);
    }
    if let Some(cw) = usage.get("cache_write_tokens").and_then(Value::as_u64) {
        metrics.cache_write_tokens = Some(cw);
    }
    if let Some(t) = usage.get("total_tokens").and_then(Value::as_u64) {
        metrics.total_tokens = Some(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_agy_nested_result_and_step_fallback() {
        let nested_log = r#"
{"event":"step_update","step_update":{"conversation_id":"43bf5786-c17f-484f-a055-fe16a9eb3705","step_index":1,"state":"DONE","usage":{"input_tokens":1000,"output_tokens":200,"thinking_tokens":50,"cache_read_tokens":5000}}}
{"event":"result","result":{"conversation_id":"43bf5786-c17f-484f-a055-fe16a9eb3705","status":"SUCCESS","usage":{"input_tokens":102594,"output_tokens":51799,"thinking_tokens":8234,"cache_read_tokens":977436,"total_tokens":154393}}}
"#;
        let m = parse_stream_json(nested_log, None);
        assert_eq!(
            m.session_id.as_deref(),
            Some("43bf5786-c17f-484f-a055-fe16a9eb3705")
        );
        assert_eq!(m.input_tokens, Some(102594));
        assert_eq!(m.output_tokens, Some(51799));
        assert_eq!(m.reasoning_tokens, Some(8234));
        assert_eq!(m.cache_read_tokens, Some(977436));
        assert_eq!(m.total_tokens, Some(102594 + 51799 + 8234 + 977436));

        // Interrupted run without `result` still sums per-step usage
        let partial_log = r#"
{"event":"step_update","step_update":{"conversation_id":"conv-part","step_index":1,"state":"DONE","usage":{"input_tokens":100,"output_tokens":50,"thinking_tokens":10,"cache_read_tokens":500}}}
{"event":"step_update","step_update":{"conversation_id":"conv-part","step_index":2,"state":"DONE","usage":{"input_tokens":200,"output_tokens":70,"thinking_tokens":20,"cache_read_tokens":1000}}}
"#;
        let p = parse_stream_json(partial_log, None);
        assert_eq!(p.session_id.as_deref(), Some("conv-part"));
        assert_eq!(p.input_tokens, Some(300));
        assert_eq!(p.output_tokens, Some(120));
        assert_eq!(p.reasoning_tokens, Some(30));
        assert_eq!(p.cache_read_tokens, Some(1500));
    }
}
