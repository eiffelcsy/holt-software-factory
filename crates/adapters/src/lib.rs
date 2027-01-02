//! Agent CLI differences, isolated from Holt's core. Unknown output is ignored.
mod quota;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, Read, Write},
    process::Command,
};
fn number(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or(0)
}
fn usage(v: &Value, input: &str, output: &str, cache: &str) -> Value {
    json!({"t":"usage","input":number(v,input),"output":number(v,output),"cache_read":number(v,cache),"cache_write":number(v,"cache_creation_input_tokens"),"unit":"tokens"})
}
// Antigravity's quota result uses a compact relative duration, e.g. 161h21m26s.
fn reset_delay(text: &str) -> Option<u64> {
    let duration = text
        .split_once("resets in ")?
        .1
        .split_whitespace()
        .next()?
        .trim_end_matches(['.', ',', ';']);
    let mut number = 0u64;
    let mut digits = false;
    let mut total = 0u64;
    for c in duration.chars() {
        if let Some(n) = c.to_digit(10) {
            number = number.checked_mul(10)?.checked_add(n as u64)?;
            digits = true;
        } else {
            if !digits {
                return None;
            }
            let scale = match c {
                'd' => 86400,
                'h' => 3600,
                'm' => 60,
                's' => 1,
                _ => return None,
            };
            total = total.checked_add(number.checked_mul(scale)?)?;
            number = 0;
            digits = false;
        }
    }
    (!digits && total > 0).then_some(total)
}
fn clip_line(s: &str, max: usize) -> String {
    let one_line: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        one_line
    } else {
        format!("{}…", one_line.chars().take(max).collect::<String>())
    }
}

pub fn parse(vendor: &str, v: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    match vendor {
        "codex" => {
            match v["type"].as_str().unwrap_or("") {
                "turn.started" => {
                    out.push(json!({"t":"text","s":"[think] Codex started thinking…"}));
                }
                "turn.completed" => {
                    out.push(usage(
                        &v["usage"],
                        "input_tokens",
                        "output_tokens",
                        "cached_input_tokens",
                    ));
                    out.push(json!({"t":"done","ok":true,"summary":""}));
                }
                "turn.failed" => {
                    out.push(json!({"t":"done","ok":false,"summary":v["error"]["message"].as_str().unwrap_or("Turn failed")}));
                }
                "item.started" => {
                    let item = &v["item"];
                    match item["type"].as_str().unwrap_or("") {
                        "command_execution" => {
                            if let Some(cmd) = item["command"].as_str() {
                                out.push(json!({"t":"text","s":format!("[tool:shell] {}", clip_line(cmd, 110))}));
                            }
                        }
                        "file_change" => {
                            let paths: Vec<&str> = item["changes"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|c| c["path"].as_str())
                                .take(3)
                                .collect();
                            if !paths.is_empty() {
                                out.push(json!({"t":"text","s":format!("[tool:edit] {}", paths.join(", "))}));
                            }
                        }
                        "mcp_tool_call" => {
                            let tool = item["tool"]
                                .as_str()
                                .or_else(|| item["name"].as_str())
                                .unwrap_or("mcp");
                            out.push(json!({"t":"text","s":format!("[tool:mcp] {tool}")}));
                        }
                        "web_search" => {
                            let q = item["query"].as_str().unwrap_or("searching…");
                            out.push(json!({"t":"text","s":format!("[tool:search] {}", clip_line(q, 100))}));
                        }
                        "reasoning" => {
                            if let Some(txt) =
                                item["text"].as_str().filter(|t| !t.trim().is_empty())
                            {
                                out.push(json!({"t":"text","s":format!("[think] {}", clip_line(txt, 160))}));
                            }
                        }
                        _ => {}
                    }
                }
                "item.completed" => {
                    let item = &v["item"];
                    match item["type"].as_str().unwrap_or("") {
                        "agent_message" => {
                            out.push(json!({"t":"text","s":item["text"].as_str().unwrap_or("")}));
                        }
                        "reasoning" => {
                            if let Some(txt) =
                                item["text"].as_str().filter(|t| !t.trim().is_empty())
                            {
                                out.push(json!({"t":"text","s":format!("[think] {}", clip_line(txt, 180))}));
                            }
                        }
                        "command_execution" => {
                            if let Some(cmd) = item["command"].as_str() {
                                let code = item["exit_code"].as_i64().unwrap_or(0);
                                let mark = if code == 0 { "✓" } else { "✗" };
                                out.push(json!({"t":"text","s":format!("[tool:shell] {} {mark}", clip_line(cmd, 100))}));
                            }
                        }
                        "file_change" => {
                            let paths: Vec<&str> = item["changes"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|c| c["path"].as_str())
                                .take(3)
                                .collect();
                            if !paths.is_empty() {
                                out.push(json!({"t":"text","s":format!("[tool:edit] {} ✓", paths.join(", "))}));
                            }
                        }
                        "todo_list" => {
                            if let Some(items) = item["items"].as_array() {
                                let done = items.iter().filter(|i| i["completed"] == true).count();
                                out.push(json!({"t":"text","s":format!("[think] Plan progress: {done}/{} steps", items.len())}));
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        "claude" => match v["type"].as_str().unwrap_or("") {
            "assistant" => {
                if let Some(parts) = v["message"]["content"].as_array() {
                    for part in parts {
                        match part["type"].as_str().unwrap_or("") {
                            "thinking" => {
                                if let Some(th) =
                                    part["thinking"].as_str().filter(|t| !t.trim().is_empty())
                                {
                                    out.push(json!({"t":"text","s":format!("[think] {}", clip_line(th, 180))}));
                                }
                            }
                            "tool_use" => {
                                let name = part["name"].as_str().unwrap_or("tool");
                                let target = part["input"]["file_path"]
                                    .as_str()
                                    .or_else(|| part["input"]["path"].as_str())
                                    .or_else(|| part["input"]["command"].as_str())
                                    .or_else(|| part["input"]["pattern"].as_str())
                                    .unwrap_or("");
                                out.push(json!({"t":"text","s":format!("[tool:{}] {}", name.to_lowercase(), clip_line(target, 100))}));
                            }
                            _ => {
                                if let Some(t) = part["text"].as_str() {
                                    out.push(json!({"t":"text","s":t}));
                                }
                            }
                        }
                    }
                }
            }
            "result" => {
                let mut metered = usage(
                    &v["usage"],
                    "input_tokens",
                    "output_tokens",
                    "cache_read_input_tokens",
                );
                metered["cost_usd"] = v["total_cost_usd"].clone();
                out.push(metered);
                // An error result (e.g. max turns) has no text; its reason is in `errors`.
                let summary = v["result"].as_str().map(String::from).unwrap_or_else(|| {
                    v["errors"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("; ")
                });
                out.push(json!({"t":"done","ok":!v["is_error"].as_bool().unwrap_or(false),"summary":summary}));
            }
            _ => {}
        },
        "antigravity" => {
            if v["event"] == "result" {
                return parse(vendor, &v["result"]);
            }
            // Stream Antigravity intermediate thinking, tool calls, and status events live.
            let ev_type = v["event"]
                .as_str()
                .or_else(|| v["type"].as_str())
                .unwrap_or("");
            if matches!(ev_type, "thought" | "thinking" | "reasoning") {
                if let Some(th) = v["text"]
                    .as_str()
                    .or_else(|| v["thought"].as_str())
                    .or_else(|| v["content"].as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    out.push(json!({"t":"text","s":format!("[think] {}", clip_line(th, 180))}));
                }
            } else if matches!(ev_type, "tool_use" | "tool_call" | "tool" | "action") {
                let tname = v["name"]
                    .as_str()
                    .or_else(|| v["tool"].as_str())
                    .or_else(|| v["action"].as_str())
                    .unwrap_or("tool");
                let target = v["display_name"]
                    .as_str()
                    .or_else(|| v["summary"].as_str())
                    .or_else(|| v["input"]["path"].as_str())
                    .or_else(|| v["input"]["command"].as_str())
                    .unwrap_or("");
                out.push(
                    json!({"t":"text","s":format!("[tool:{tname}] {}", clip_line(target, 100))}),
                );
            } else if matches!(ev_type, "status" | "progress" | "step") {
                if let Some(msg) = v["message"]
                    .as_str()
                    .or_else(|| v["summary"].as_str())
                    .or_else(|| v["text"].as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    out.push(json!({"t":"text","s":format!("[think] {}", clip_line(msg, 160))}));
                }
            }
            let response = v["response"].as_str().unwrap_or("");
            if !response.is_empty() {
                out.push(json!({"t":"text","s":response}));
            }
            if v.get("status").is_some() {
                out.push(usage(
                    &v["usage"],
                    "input_tokens",
                    "output_tokens",
                    "cache_read_tokens",
                ));
                let denied: Vec<String> = v["denied_actions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| {
                        a["display_name"]
                            .as_str()
                            .or_else(|| a["action"].as_str())
                            .map(String::from)
                    })
                    .collect();
                let ok =
                    v["status"] == "SUCCESS" && (denied.is_empty() || !response.trim().is_empty());
                let summary = if ok {
                    response.to_string()
                } else if !denied.is_empty() && response.trim().is_empty() {
                    format!(
                        "Antigravity stopped after headless permission denial: {}",
                        denied.join(", ")
                    )
                } else {
                    v["error"]["message"]
                        .as_str()
                        .or_else(|| v["error"].as_str())
                        .unwrap_or("Antigravity run failed")
                        .to_string()
                };
                out.push(json!({"t":"done","ok":ok,"summary":summary}));
            }
        }
        "gemini" => {
            if let Some(response) = v["response"].as_str() {
                out.push(json!({"t":"text","s":response}));
            }
            if v.get("stats").is_some() {
                let stats = &v["stats"];
                if let Some(models) = stats["models"].as_object() {
                    for m in models.values() {
                        out.push(usage(&m["tokens"], "prompt", "candidates", "cached"));
                    }
                } else if stats["tokens"].is_object() {
                    out.push(usage(&stats["tokens"], "input", "output", "cached"));
                }
                out.push(json!({"t":"done","ok":v.get("error").is_none(),"summary":v["response"].as_str().unwrap_or("Completed")}));
            }
        }
        _ => {}
    }
    // Quota failures are events even when the vendor puts them in its generic error envelope.
    // Claude's api_retry is a 429 the CLI retries itself, not a spent quota.
    let error = if v["subtype"] == "api_retry" {
        None
    } else if v["type"] == "error"
        || v["type"] == "turn.failed"
        || v.get("error").is_some()
        || v["is_error"] == true
    {
        Some(v.to_string().to_lowercase())
    } else {
        None
    };
    if error.as_ref().is_some_and(|s| {
        ["rate_limit", "rate limit", "quota", "usage limit"]
            .iter()
            .any(|k| s.contains(k))
    }) {
        let delay = if vendor == "antigravity" {
            error.as_deref().and_then(reset_delay)
        } else {
            None
        };
        out.push(
            json!({"t":"limit","reset_at":v["reset_at"].as_str(),"reset_after_seconds":delay}),
        );
    }
    out
}
pub fn command(vendor: &str, v: &Value) -> Result<Value> {
    let prompt =
        std::fs::read_to_string(v["prompt_file"].as_str().context("prompt_file required")?)?;
    let model = v["model"].as_str();
    let mut args: Vec<String> = match vendor {
        "codex" => vec![
            "codex",
            "exec",
            "--json",
            "--sandbox",
            if v["allow"]["write"].as_array().is_some_and(|a| a.is_empty()) {
                "read-only"
            } else {
                "workspace-write"
            },
            "--color",
            "never",
            "-",
        ],
        "claude" => vec![
            "claude",
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-mode",
            "acceptEdits",
        ],
        "antigravity" => vec![
            "agy",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--sandbox",
            "--mode",
            if v["allow"]["write"].as_array().is_some_and(|a| a.is_empty()) {
                "plan"
            } else {
                "accept-edits"
            },
        ],
        "gemini" => vec![
            "gemini",
            "--output-format",
            "json",
            "--sandbox",
            "--approval-mode",
            if v["allow"]["write"].as_array().is_some_and(|a| a.is_empty()) {
                "plan"
            } else {
                "auto_edit"
            },
        ],
        _ => bail!("unknown agent"),
    }
    .into_iter()
    .map(String::from)
    .collect();
    if let Some(m) = model {
        if vendor == "codex" && args.last().is_some_and(|a| a == "-") {
            let pos = args.len() - 1;
            args.splice(pos..pos, ["--model".into(), m.into()]);
        } else {
            args.extend(["--model".into(), m.into()]);
        }
    }
    if vendor == "antigravity" {
        let read_only = v["allow"]["write"].as_array().is_some_and(|a| a.is_empty());
        let mut allow_rules = Vec::new();
        let mut deny_rules = Vec::new();
        if read_only {
            deny_rules.push("write_file(*)".to_string());
        }
        let has_shell = v["allow"]["shell"]
            .as_array()
            .is_some_and(|a| !a.is_empty());
        if !read_only && has_shell {
            // Sandboxed build stages need shell access for project test/inspection commands without headless ask aborts.
            allow_rules.push("command(*)".to_string());
        } else if has_shell {
            for cmd in v["allow"]["shell"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let target = cmd.strip_suffix(" *").unwrap_or(cmd);
                allow_rules.push(format!("command({target})"));
            }
        }
        if allow_rules.is_empty() {
            deny_rules.push("command(*)".to_string());
        }
        let mut permissions = serde_json::Map::new();
        if !allow_rules.is_empty() {
            permissions.insert("allow".into(), json!(allow_rules));
        }
        if !deny_rules.is_empty() {
            permissions.insert("deny".into(), json!(deny_rules));
        }
        if !permissions.is_empty() {
            args.extend([
                "--settings".into(),
                json!({"permissions": permissions}).to_string(),
            ]);
        }
    }
    if vendor == "claude" {
        let turns = v["caps"]["max_turns"].as_u64().unwrap_or(20);
        args.extend(["--max-turns".into(), turns.to_string()]);
        let mut allowed = vec!["Read".to_string(), "Glob".into(), "Grep".into()];
        if v["allow"]["write"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
        {
            allowed.extend(["Edit".into(), "Write".into()]);
        }
        if let Some(shell) = v["allow"]["shell"].as_array() {
            for cmd in shell.iter().filter_map(Value::as_str) {
                allowed.push(format!("Bash({cmd})"));
            }
        }
        args.extend(["--allowedTools".into(), allowed.join(",")]);
    }
    let input = if vendor == "antigravity" {
        format!("{}\n", json!({"event":"user","message":{"content":prompt}}))
    } else {
        prompt
    };
    Ok(json!({"argv":args,"env":{},"stdin":input}))
}
pub fn status(vendor: &str) -> Value {
    let executable = if vendor == "antigravity" {
        "agy"
    } else {
        vendor
    };
    let version = Command::new(executable).arg("--version").output();
    let installed = version.as_ref().is_ok_and(|o| o.status.success());
    let signed = if installed && vendor == "codex" {
        Command::new(vendor)
            .args(["login", "status"])
            .output()
            .ok()
            .map(|o| o.status.success())
    } else {
        None
    };
    let value = json!({"units":if vendor=="claude" {vec!["tokens","usd"]}else{vec!["tokens"]},"installed":installed,"signed_in":signed,"version":version.ok().map(|o|String::from_utf8_lossy(&o.stdout).trim().to_string()),"login_argv":match vendor {"claude"=>vec!["claude","auth","login"],"codex"=>vec!["codex","login"],"antigravity"=>vec!["agy"],_=>vec!["gemini"]}});
    value
}

fn drain_json_values<W: Write>(
    vendor: &str,
    buf: &mut String,
    out: &mut W,
    at_eof: bool,
) -> Result<()> {
    loop {
        let trimmed = buf.len() - buf.trim_start().len();
        if trimmed > 0 {
            buf.drain(..trimmed);
        }
        if buf.is_empty() {
            return Ok(());
        }
        let mut stream = serde_json::Deserializer::from_str(buf).into_iter::<Value>();
        let mut need_more = false;
        let mut syntax_err = false;
        for item in &mut stream {
            match item {
                Ok(v) => {
                    for event in parse(vendor, &v) {
                        writeln!(out, "{event}")?;
                        out.flush()?;
                    }
                }
                Err(e) => {
                    if e.is_eof() && !at_eof {
                        need_more = true;
                    } else {
                        syntax_err = true;
                    }
                    break;
                }
            }
        }
        let consumed = stream.byte_offset();
        if consumed > 0 {
            buf.drain(..consumed);
        }
        if need_more {
            return Ok(());
        }
        if syntax_err {
            let trimmed = buf.len() - buf.trim_start().len();
            if trimmed > 0 {
                buf.drain(..trimmed);
            }
            if let Some(pos) = buf.find('\n') {
                buf.drain(..=pos);
            } else {
                buf.clear();
            }
            continue;
        }
        return Ok(());
    }
}
pub fn parse_stream<R: BufRead, W: Write>(vendor: &str, mut reader: R, mut out: W) -> Result<()> {
    let mut buf = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            while !buf.is_empty() {
                drain_json_values(vendor, &mut buf, &mut out, true)?;
            }
            return Ok(());
        }
        buf.push_str(&line);
        drain_json_values(vendor, &mut buf, &mut out, false)?;
    }
}
pub fn main_for(vendor: &str) -> Result<()> {
    let method = std::env::args()
        .nth(1)
        .context("expected command, parse, status or files")?;
    let stdout = io::stdout();
    let mut out = stdout.lock();
    if method == "parse" && matches!(vendor, "gemini" | "antigravity") {
        return parse_stream(vendor, io::stdin().lock(), out);
    }
    if method == "parse" {
        for line in io::stdin().lock().lines() {
            if let Ok(v) = serde_json::from_str::<Value>(&line?) {
                for event in parse(vendor, &v) {
                    writeln!(out, "{event}")?;
                    out.flush()?;
                }
            }
        }
        return Ok(());
    }
    if method == "quota" {
        writeln!(out, "{}", quota::read(vendor))?;
        return Ok(());
    }
    if method == "status" {
        writeln!(out, "{}", status(vendor))?;
        return Ok(());
    }
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let v: Value = serde_json::from_str(&input)?;
    let result = match method.as_str() {
        "command" => command(vendor, &v)?,
        "files" => json!([]),
        _ => bail!("unknown adapter method {method}"),
    };
    writeln!(out, "{result}")?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_events_do_not_break_streams() {
        for agent in ["codex", "claude", "gemini"] {
            assert!(parse(agent, &json!({"type":"future.event"})).is_empty());
        }
    }
    #[test]
    fn usage_and_quota_normalize() {
        let events = parse(
            "codex",
            &json!({"type":"turn.completed","usage":{"input_tokens":12,"output_tokens":3,"cached_input_tokens":5}}),
        );
        assert_eq!(events[0]["input"], 12);
        assert_eq!(events[0]["cache_read"], 5);
        let events = parse(
            "claude",
            &json!({"type":"result","result":"done","usage":{"input_tokens":4,"output_tokens":8},"is_error":false}),
        );
        assert_eq!(events[1]["ok"], true);
        let events = parse(
            "claude",
            &json!({"type":"result","subtype":"error_max_turns","is_error":true,"errors":["Reached maximum number of turns (4)"]}),
        );
        assert_eq!(events[1]["summary"], "Reached maximum number of turns (4)");
        let events = parse(
            "gemini",
            &json!({"response":"done","stats":{"models":{"test":{"tokens":{"prompt":5,"candidates":9}}}}}),
        );
        assert_eq!(events[1]["output"], 9);
        assert!(parse(
            "codex",
            &json!({"type":"turn.failed","error":{"message":"Usage limit reached"}})
        )
        .iter()
        .any(|e| e["t"] == "limit"));
        assert!(!parse(
            "claude",
            &json!({"type":"system","subtype":"api_retry","error_status":429,"error":"rate_limit"})
        )
        .iter()
        .any(|e| e["t"] == "limit"));
    }
}

#[cfg(test)]
mod recorded_tests {
    use super::*;
    #[test]
    fn real_codex_plan_and_build_protocol() {
        for (stage, recording) in [
            ("plan", include_str!("../tests/fixtures/codex-plan.jsonl")),
            ("build", include_str!("../tests/fixtures/codex-build.jsonl")),
        ] {
            let events: Vec<_> = recording
                .lines()
                .flat_map(|line| parse("codex", &serde_json::from_str::<Value>(line).unwrap()))
                .collect();
            assert!(events
                .iter()
                .any(|e| e["t"] == "usage" && e["input"].as_u64().unwrap_or(0) > 0));
            let text = events.iter().rfind(|e| e["t"] == "text").unwrap()["s"]
                .as_str()
                .unwrap();
            assert!(!text.is_empty());
            if stage == "plan" {
                let plan: Value = serde_json::from_str(text).unwrap();
                assert!(plan["steps"].as_array().is_some_and(|s| !s.is_empty()));
            }
            assert!(events.iter().any(|e| e["t"] == "done" && e["ok"] == true));
        }
    }
    #[test]
    fn real_claude_stages_protocol() {
        let home = std::env::var("HOME").unwrap_or_default();
        for (stage, recording) in [
            (
                "research",
                include_str!("../tests/fixtures/claude-research.jsonl"),
            ),
            ("plan", include_str!("../tests/fixtures/claude-plan.jsonl")),
            (
                "build",
                include_str!("../tests/fixtures/claude-build.jsonl"),
            ),
            (
                "review",
                include_str!("../tests/fixtures/claude-review.jsonl"),
            ),
        ] {
            if !home.is_empty() {
                assert!(
                    !recording.contains(&home),
                    "{stage} fixture leaks the home path"
                );
            }
            assert!(!recording.contains("sk-"), "{stage} fixture leaks a key");
            assert!(!recording.contains('@'), "{stage} fixture leaks an email");
            let events: Vec<_> = recording
                .lines()
                .flat_map(|line| parse("claude", &serde_json::from_str::<Value>(line).unwrap()))
                .collect();
            assert!(events
                .iter()
                .any(|e| e["t"] == "usage" && e["input"].as_u64().unwrap_or(0) > 0));
            let text = events
                .iter()
                .rfind(|e| e["t"] == "text")
                .unwrap_or_else(|| panic!("{stage} fixture has no text"))["s"]
                .as_str()
                .unwrap();
            assert!(!text.is_empty(), "{stage} final text is empty");
            match stage {
                "plan" => {
                    let plan: Value = serde_json::from_str(text).unwrap();
                    assert!(plan["steps"].as_array().is_some_and(|s| !s.is_empty()));
                }
                "review" => {
                    let verdict: Value = serde_json::from_str(text).unwrap();
                    assert!(verdict["pass"].is_boolean());
                    assert!(verdict["findings"].is_array());
                }
                _ => {}
            }
            assert!(events.iter().any(|e| e["t"] == "done" && e["ok"] == true));
        }
    }
}
pub mod github;
