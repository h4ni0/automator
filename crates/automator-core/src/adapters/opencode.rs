use crate::{
    adapters::{BuiltCommand, bool_arg, native_reopen_command, str_arg},
    models::{Model, RunMetrics, Tool},
};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::Value;
use std::{fs, path::Path, time::SystemTime};

pub fn build_run(
    model: &Model,
    project_dir: &Path,
    prompt: &str,
    session_title: &str,
) -> BuiltCommand {
    build_cmd(model, project_dir, None, Some(session_title), prompt)
}

pub fn build_continue(model: &Model, project_dir: &Path, session_id: &str) -> BuiltCommand {
    build_cmd(model, project_dir, Some(session_id), None, "continue")
}

fn build_cmd(
    model: &Model,
    project_dir: &Path,
    session_id: Option<&str>,
    session_title: Option<&str>,
    prompt: &str,
) -> BuiltCommand {
    let mut selector = format!("{}/{}", model.provider, model.model_id);
    if let Some(variant) = str_arg(model.args.get("variant")) {
        selector.push('#');
        selector.push_str(&variant);
    }
    let mut args = vec!["run".into(), "--model".into(), selector];
    if let Some(id) = session_id {
        args.extend(["--session".into(), id.into()]);
    } else if let Some(title) = session_title {
        args.extend(["--title".into(), title.into()]);
    }
    if let Some(agent) = str_arg(model.args.get("agent")) {
        args.extend(["--agent".into(), agent]);
    }
    if bool_arg(model.args.get("thinking")) {
        args.push("--thinking".into());
    }
    if bool_arg(model.args.get("dangerously_skip_permissions")) {
        args.push("--auto".into());
    }
    args.extend(["--".into(), prompt.into()]);

    BuiltCommand {
        program: "opencode".into(),
        args,
        stdin_null: true,
        reopen_cmd: native_reopen_command(Tool::Opencode, project_dir, session_id),
    }
}

pub fn parse_metrics(
    project_dir: &Path,
    session_title: &str,
    _since: SystemTime,
    existing_session_id: Option<&str>,
) -> RunMetrics {
    let Some(home) = dirs::home_dir() else {
        return RunMetrics::default();
    };
    let db_path = home.join(".local/share/opencode/opencode.db");
    if !db_path.exists() {
        return RunMetrics {
            session_id: existing_session_id.map(str::to_owned),
            ..Default::default()
        };
    }
    let Ok(conn) = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return RunMetrics::default();
    };

    let canonical = fs::canonicalize(project_dir)
        .unwrap_or_else(|_| project_dir.to_path_buf())
        .display()
        .to_string();

    // OpenCode v2+ stores sessions and aggregated token columns directly in `session_v2`.
    if let Some(m) = parse_from_session_table(&conn, "session_v2", &canonical, session_title, existing_session_id) {
        return m;
    }

    // Fallback to legacy `session` + `message` tables.
    if let Some(m) = parse_from_legacy_session(&conn, &canonical, session_title, existing_session_id) {
        return m;
    }

    RunMetrics {
        session_id: existing_session_id.map(str::to_owned),
        ..Default::default()
    }
}

fn parse_from_session_table(
    conn: &Connection,
    table: &str,
    canonical_dir: &str,
    session_title: &str,
    existing_session_id: Option<&str>,
) -> Option<RunMetrics> {
    let root_id: String = if let Some(id) = existing_session_id {
        let q = format!("SELECT id FROM {table} WHERE id = ?1 LIMIT 1");
        conn.query_row(&q, params![id], |row| row.get(0)).ok()?
    } else {
        let q = format!(
            "SELECT id FROM {table} WHERE directory = ?1 OR title = ?2 ORDER BY time_updated DESC LIMIT 1"
        );
        conn.query_row(&q, params![canonical_dir, session_title], |row| row.get(0))
            .ok()?
    };

    let mut session_ids = vec![root_id.clone()];
    let mut idx = 0;
    let child_q = format!("SELECT id FROM {table} WHERE parent_id = ?1");
    while idx < session_ids.len() {
        let parent = session_ids[idx].clone();
        idx += 1;
        if let Ok(mut stmt) = conn.prepare(&child_q) {
            if let Ok(rows) = stmt.query_map(params![parent], |row| row.get::<_, String>(0)) {
                for child in rows.flatten() {
                    if !session_ids.contains(&child) {
                        session_ids.push(child);
                    }
                }
            }
        }
    }

    let mut input = 0u64;
    let mut output = 0u64;
    let mut reasoning = 0u64;
    let mut cache_read = 0u64;
    let mut cache_write = 0u64;
    let mut cost = 0.0f64;
    let mut saw_usage = false;

    let metrics_q = format!(
        "SELECT cost, tokens_input, tokens_output, tokens_reasoning, tokens_cache_read, tokens_cache_write FROM {table} WHERE id = ?1"
    );
    for sid in &session_ids {
        if let Ok((c, i, o, r, cr, cw)) = conn.query_row(
            &metrics_q,
            params![sid],
            |row| {
                Ok((
                    row.get::<_, f64>(0).unwrap_or(0.0),
                    row.get::<_, i64>(1).unwrap_or(0).max(0) as u64,
                    row.get::<_, i64>(2).unwrap_or(0).max(0) as u64,
                    row.get::<_, i64>(3).unwrap_or(0).max(0) as u64,
                    row.get::<_, i64>(4).unwrap_or(0).max(0) as u64,
                    row.get::<_, i64>(5).unwrap_or(0).max(0) as u64,
                ))
            },
        ) {
            if i > 0 || o > 0 || r > 0 || cr > 0 || cw > 0 || c > 0.0 {
                saw_usage = true;
            }
            cost += c;
            input += i;
            output += o;
            reasoning += r;
            cache_read += cr;
            cache_write += cw;
        }
    }

    let mut m = RunMetrics {
        session_id: Some(root_id),
        ..Default::default()
    };
    if saw_usage {
        m.input_tokens = Some(input);
        m.output_tokens = Some(output);
        m.reasoning_tokens = Some(reasoning);
        m.cache_read_tokens = Some(cache_read);
        m.cache_write_tokens = Some(cache_write);
        m.total_tokens = Some(input + output + reasoning + cache_read + cache_write);
        if cost > 0.0 {
            m.cost_usd = Some(cost);
        }
    }
    Some(m)
}

fn parse_from_legacy_session(
    conn: &Connection,
    canonical_dir: &str,
    session_title: &str,
    existing_session_id: Option<&str>,
) -> Option<RunMetrics> {
    let root_id: String = if let Some(id) = existing_session_id {
        id.to_string()
    } else {
        conn.query_row(
            "SELECT id FROM session WHERE directory = ?1 OR title = ?2 ORDER BY time_updated DESC LIMIT 1",
            params![canonical_dir, session_title],
            |row| row.get(0),
        )
        .ok()?
    };

    let mut session_ids = vec![root_id.clone()];
    let mut idx = 0;
    while idx < session_ids.len() {
        let parent = session_ids[idx].clone();
        idx += 1;
        if let Ok(mut stmt) = conn.prepare("SELECT id FROM session WHERE parent_id = ?1") {
            if let Ok(rows) = stmt.query_map(params![parent], |row| row.get::<_, String>(0)) {
                for child in rows.flatten() {
                    if !session_ids.contains(&child) {
                        session_ids.push(child);
                    }
                }
            }
        }
    }

    let mut input = 0u64;
    let mut output = 0u64;
    let mut reasoning = 0u64;
    let mut cache_read = 0u64;
    let mut cache_write = 0u64;
    let mut cost = 0.0f64;
    let mut saw_usage = false;

    for sid in &session_ids {
        if let Ok(mut stmt) = conn.prepare("SELECT data FROM message WHERE session_id = ?1") {
            if let Ok(rows) = stmt.query_map(params![sid], |row| row.get::<_, String>(0)) {
                for raw in rows.flatten() {
                    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                        continue;
                    };
                    if let Some(c) = v.get("cost").and_then(Value::as_f64) {
                        cost += c;
                    }
                    if let Some(tok) = v.get("tokens") {
                        saw_usage = true;
                        input += tok.get("input").and_then(Value::as_u64).unwrap_or(0);
                        output += tok.get("output").and_then(Value::as_u64).unwrap_or(0);
                        reasoning += tok.get("reasoning").and_then(Value::as_u64).unwrap_or(0);
                        cache_read += tok
                            .pointer("/cache/read")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        cache_write += tok
                            .pointer("/cache/write")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                    }
                }
            }
        }
    }

    let mut m = RunMetrics {
        session_id: Some(root_id),
        ..Default::default()
    };
    if saw_usage {
        m.input_tokens = Some(input);
        m.output_tokens = Some(output);
        m.reasoning_tokens = Some(reasoning);
        m.cache_read_tokens = Some(cache_read);
        m.cache_write_tokens = Some(cache_write);
        m.total_tokens = Some(input + output + reasoning + cache_read + cache_write);
        if cost > 0.0 {
            m.cost_usd = Some(cost);
        }
    }
    Some(m)
}
