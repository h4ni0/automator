use serde_json::Value;

/// Strips ANSI CSI/OSC escape sequences and stray carriage returns from terminal logs.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                // CSI: ESC [ ... final_byte (@..~)
                Some('[') => {
                    chars.next();
                    while let Some(ch) = chars.next() {
                        if ('@'..='~').contains(&ch) {
                            break;
                        }
                    }
                }
                // OSC: ESC ] ... BEL or ST (ESC \)
                Some(']') => {
                    chars.next();
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' {
                            break;
                        }
                        if ch == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                // Two-byte escape
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
        } else if c == '\r' {
            continue;
        } else {
            out.push(c);
        }
    }
    out
}

/// Converts raw process logs (plain text, ANSI terminal output, Markdown, or `agy` stream-json NDJSON)
/// into clean, structured Markdown for rich rendering in `معلومات الاختبار`.
pub fn format_log_as_markdown(raw: &str) -> String {
    let cleaned = strip_ansi(raw);
    let mut out = String::new();
    let mut in_code_fence = false;

    // For `agy` stream-json logs, accumulate live streamed `agent_response` deltas and final `result.response`
    let mut agy_streamed_response = String::new();
    let mut agy_final_response: Option<String> = None;
    let mut agy_steps: Vec<String> = Vec::new();
    let mut saw_agy_json = false;

    for line in cleaned.lines() {
        let trimmed = line.trim();

        // Detect `agy` stream-json lines
        if !in_code_fence && trimmed.starts_with('{') && trimmed.ends_with('}') {
            if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                if let Some(ev) = v.get("event").and_then(Value::as_str) {
                    saw_agy_json = true;
                    match ev {
                        "step_update" => {
                            if let Some(su) = v.get("step_update") {
                                let step_type = su
                                    .get("step_type")
                                    .and_then(Value::as_str)
                                    .unwrap_or("");
                                let state = su.get("state").and_then(Value::as_str).unwrap_or("");
                                if step_type == "agent_response" {
                                    if let Some(delta) =
                                        su.get("text_delta").and_then(Value::as_str)
                                    {
                                        agy_streamed_response.push_str(delta);
                                    }
                                } else if state == "DONE" {
                                    let idx = su
                                        .get("step_index")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(0);
                                    let dur = su
                                        .get("duration_seconds")
                                        .and_then(Value::as_f64)
                                        .map(|d| format!(" · {d:.1}s"))
                                        .unwrap_or_default();
                                    let label = if step_type.is_empty() {
                                        "step"
                                    } else {
                                        step_type
                                    };
                                    agy_steps.push(format!("- `#{idx}` **{label}**{dur}"));
                                }
                            }
                        }
                        "result" => {
                            if let Some(resp) = v
                                .pointer("/result/response")
                                .and_then(Value::as_str)
                                .filter(|s| !s.trim().is_empty())
                            {
                                agy_final_response = Some(resp.to_string());
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
            }
        }

        // Track existing markdown code fences so we don't alter lines inside them
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }

        if in_code_fence {
            out.push_str(line);
            out.push('\n');
            continue;
        }

        // Beautify Automator run banners and shell command markers
        if let Some(inner) = trimmed
            .strip_prefix("=== ")
            .and_then(|s| s.strip_suffix(" ==="))
        {
            out.push_str(&format!("\n### {inner}\n\n"));
        } else if let Some(cmd) = trimmed.strip_prefix("$ ") {
            out.push_str(&format!("\n> `$ {cmd}`\n\n"));
        } else if let Some(cmd) = trimmed.strip_prefix("> ") {
            // Skip huge multi-line prompt echo lines from launch banner if very long
            if cmd.len() > 240 {
                let preview: String = cmd.chars().take(160).collect();
                out.push_str(&format!("\n> `{preview}…`\n\n"));
            } else {
                out.push_str(&format!("> {cmd}\n"));
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }

    if saw_agy_json {
        if !agy_steps.is_empty() {
            out.push_str("\n#### خطوات التنفيذ\n");
            // Keep last 25 steps concise so the log stays snappy
            let start = agy_steps.len().saturating_sub(25);
            if start > 0 {
                out.push_str(&format!("- *… ({start} خطوات سابقة)*\n"));
            }
            for step in &agy_steps[start..] {
                out.push_str(step);
                out.push('\n');
            }
            out.push('\n');
        }
        let body = agy_final_response
            .as_deref()
            .unwrap_or(agy_streamed_response.as_str())
            .trim();
        if !body.is_empty() {
            out.push_str("\n---\n\n");
            out.push_str(body);
            out.push('\n');
        }
    }

    let trimmed = out.trim();
    if trimmed.is_empty() {
        "لا يوجد سجل مخرجات بعد.".into()
    } else {
        // Guard extremely large raw logs from bogging down markdown rendering (keep tail ~40KB)
        if trimmed.len() > 40_000 {
            let mut start = trimmed.len() - 40_000;
            while !trimmed.is_char_boundary(start) {
                start += 1;
            }
            format!("*… تم عرض آخر 40 كيلوبايت من السجل …*\n\n{}", &trimmed[start..])
        } else {
            trimmed.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_and_formats_agy_stream_json() {
        let ansi = "\x1b[0m$ \x1b[32mpkill -f test\x1b[0m\n- `bun run lint` passes.\n";
        let clean = strip_ansi(ansi);
        assert_eq!(clean, "$ pkill -f test\n- `bun run lint` passes.\n");

        let md = format_log_as_markdown(ansi);
        assert!(md.contains("`$ pkill -f test`"));
        assert!(md.contains("- `bun run lint` passes."));

        let agy = r####"
=== Automator run r1 (Gemini Helium) ===
{"event":"step_update","step_update":{"conversation_id":"c1","step_index":1,"state":"DONE","step_type":"command","duration_seconds":1.2}}
{"event":"result","result":{"conversation_id":"c1","status":"SUCCESS","response":"### Done\n- Built app"}}
"####;
        let formatted = format_log_as_markdown(agy);
        assert!(formatted.contains("### Done"));
        assert!(formatted.contains("`#1` **command**"));
        assert!(!formatted.contains("\"step_update\""));
    }
}
