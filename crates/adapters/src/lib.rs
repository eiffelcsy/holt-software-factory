//! Agent CLI differences, isolated from Holt's core. Unknown output is ignored.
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
pub fn parse(vendor: &str, v: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    match vendor {
        "codex" => match v["type"].as_str().unwrap_or("") {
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
            "item.completed" if v["item"]["type"] == "agent_message" => {
                out.push(json!({"t":"text","s":v["item"]["text"].as_str().unwrap_or("")}))
            }
            _ => {}
        },
        "claude" => match v["type"].as_str().unwrap_or("") {
            "assistant" => {
                if let Some(parts) = v["message"]["content"].as_array() {
                    for part in parts {
                        if let Some(t) = part["text"].as_str() {
                            out.push(json!({"t":"text","s":t}));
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
                out.push(json!({"t":"done","ok":!v["is_error"].as_bool().unwrap_or(false),"summary":v["result"].as_str().unwrap_or("")}));
            }
            _ => {}
        },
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
    let error = if v["type"] == "error"
        || v["type"] == "turn.failed"
        || v.get("error").is_some()
        || v["is_error"] == true
    {
        Some(v.to_string().to_lowercase())
    } else {
        None
    };
    if error.is_some_and(|s| {
        ["rate_limit", "rate limit", "quota", "usage limit"]
            .iter()
            .any(|k| s.contains(k))
    }) {
        out.push(json!({"t":"limit","reset_at":v["reset_at"].as_str()}));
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
        "gemini" => vec!["gemini", "--output-format", "json", "--sandbox"],
        _ => bail!("unknown agent"),
    }
    .into_iter()
    .map(String::from)
    .collect();
    if let Some(m) = model {
        args.extend(["--model".into(), m.into()]);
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
    Ok(json!({"argv":args,"env":{},"stdin":prompt}))
}
pub fn status(vendor: &str) -> Value {
    let version = Command::new(vendor).arg("--version").output();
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
    json!({"units":if vendor=="claude" {vec!["tokens","usd"]}else{vec!["tokens"]},"installed":installed,"signed_in":signed,"version":version.ok().map(|o|String::from_utf8_lossy(&o.stdout).trim().to_string()),"login_argv":match vendor {"claude"=>vec!["claude","auth","login"],"codex"=>vec!["codex","login"],_=>vec!["gemini"]}})
}
pub fn main_for(vendor: &str) -> Result<()> {
    let method = std::env::args()
        .nth(1)
        .context("expected command, parse, status or files")?;
    let stdout = io::stdout();
    let mut out = stdout.lock();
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
}
pub mod github;
