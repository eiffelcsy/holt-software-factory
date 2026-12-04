//! Owner-defined OpenAI-compatible model, run through the opencode CLI. The key stays in Keychain;
//! the foreman passes it to the worker as HOLT_CUSTOM_API_KEY and opencode reads it from there.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Map, Value};
use std::io::{self, BufRead, Read, Write};
use std::process::Command;

/// Decodes `dev.holt.custom.v2.<hex endpoint>/v2/<id>/<model>` into (base URL, model).
fn connection(reference: &str) -> Result<(String, String)> {
    let (service, account) = reference
        .split_once('/')
        .context("secret reference must be service/account")?;
    let encoded = service
        .strip_prefix("dev.holt.custom.")
        .context("invalid custom connection")?;
    let encoded = encoded.strip_prefix("v2.").unwrap_or(encoded);
    ensure!(encoded.len() % 2 == 0, "invalid custom endpoint encoding");
    let bytes = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let url = String::from_utf8(bytes)?;
    let parsed = url::Url::parse(&url).context("invalid endpoint")?;
    ensure!(
        parsed.scheme() == "https"
            && parsed.host().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.fragment().is_none(),
        "custom endpoint must be a credential-free HTTPS URL"
    );
    let model = account
        .strip_prefix("v2/")
        .and_then(|value| value.split_once('/'))
        .or_else(|| account.split_once('-'))
        .map(|(_, model)| model)
        .unwrap_or("");
    ensure!(!model.is_empty(), "custom provider model is missing");
    // opencode's OpenAI-compatible provider wants the base URL, not the completions endpoint.
    let base = url
        .trim_end_matches('/')
        .trim_end_matches("/chat/completions")
        .to_string();
    Ok((base, model.to_string()))
}

fn command(v: &Value) -> Result<Value> {
    let reference =
        std::env::var("HOLT_SECRET_REF").context("custom Keychain reference missing")?;
    let (base, stored) = connection(&reference)?;
    let model = v["model"]
        .as_str()
        .filter(|name| !name.is_empty())
        .unwrap_or(&stored);
    let prompt = std::fs::read_to_string(v["prompt_file"].as_str().context("prompt_file")?)?;
    let writes = v["allow"]["write"]
        .as_array()
        .is_some_and(|paths| !paths.is_empty());
    // Last matching rule wins in opencode; serde_json's sorted map puts "*" first.
    let mut bash = Map::from_iter([("*".to_string(), json!("deny"))]);
    for cmd in v["allow"]["shell"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        bash.insert(cmd.into(), json!("allow"));
    }
    let config = json!({
        "$schema": "https://opencode.ai/config.json",
        "share": "disabled",
        "autoupdate": false,
        "provider": {"holt": {
            "npm": "@ai-sdk/openai-compatible",
            "options": {"baseURL": base, "apiKey": "{env:HOLT_CUSTOM_API_KEY}"},
            "models": {model: {}}
        }},
        // Anything not allowed here is asked, and `opencode run` rejects every ask.
        "permission": {
            "edit": if writes {"allow"} else {"deny"},
            "bash": bash,
            "webfetch": "deny",
            "websearch": "deny",
            "external_directory": "deny"
        }
    });
    let mut argv = vec![
        "opencode".to_string(),
        "run".into(),
        "--pure".into(),
        "--format".into(),
        "json".into(),
        "--model".into(),
        format!("holt/{model}"),
    ];
    if let Some(dir) = v["worktree"].as_str() {
        argv.extend(["--dir".into(), dir.into()]);
    }
    Ok(json!({
        "argv": argv,
        "env": {"OPENCODE_CONFIG_CONTENT": config.to_string(), "OPENCODE_DISABLE_PROJECT_CONFIG": "1"},
        "stdin": prompt
    }))
}

/// opencode JSON events → Holt events. `ended` carries whether the last step stopped cleanly.
fn parse(v: &Value, ended: &mut Option<bool>) -> Vec<Value> {
    let part = &v["part"];
    match v["type"].as_str().unwrap_or("") {
        "text" => match part["text"].as_str().map(str::trim) {
            Some(text) if !text.is_empty() => vec![json!({"t":"text","s":text})],
            _ => vec![],
        },
        "step_finish" => {
            let reason = part["reason"].as_str().unwrap_or("");
            *ended = Some(reason == "stop" || reason == "end_turn");
            let tokens = &part["tokens"];
            let n = |v: &Value| v.as_u64().unwrap_or(0);
            vec![json!({"t":"usage",
                "input":n(&tokens["input"]),"output":n(&tokens["output"]).saturating_add(n(&tokens["reasoning"])),
                "cache_read":n(&tokens["cache"]["read"]),"cache_write":n(&tokens["cache"]["write"]),
                "unit":"tokens","cost_usd":part["cost"].as_f64().filter(|c| *c > 0.)})]
        }
        "error" => {
            *ended = Some(false);
            let error = &v["error"];
            let message = error["data"]["message"]
                .as_str()
                .or_else(|| error["message"].as_str())
                .or_else(|| error["name"].as_str())
                .unwrap_or("opencode run failed");
            let lower = message.to_lowercase();
            if ["rate limit", "quota", "usage limit", "429"]
                .iter()
                .any(|word| lower.contains(word))
            {
                return vec![json!({"t":"limit","reset_at":null})];
            }
            vec![json!({"t":"done","ok":false,"summary":message})]
        }
        _ => vec![],
    }
}

fn status() -> Value {
    let reference = std::env::var("HOLT_SECRET_REF").ok();
    let target = reference.as_deref().and_then(|r| connection(r).ok());
    let has_key = std::env::var("HOLT_SECRET_PRESENT").is_ok_and(|value| value == "1");
    let version = Command::new("opencode")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let host = target
        .as_ref()
        .and_then(|(url, _)| url::Url::parse(url).ok())
        .and_then(|u| u.host_str().map(String::from))
        .unwrap_or_default();
    json!({
        "units":["tokens","usd"],
        "installed":version.is_some() && target.is_some(),
        "signed_in":has_key,
        "version":version.as_ref().map(|v| format!("opencode {v} · {host}")),
        "login_argv":[],
        "error":if version.is_none() {json!("Install opencode: brew install opencode")}
            else if has_key {Value::Null} else {json!("Add or replace the API key in Models")}
    })
}

fn main() -> Result<()> {
    let method = std::env::args().nth(1).context("adapter method required")?;
    let stdout = io::stdout();
    let mut out = stdout.lock();
    match method.as_str() {
        "status" => writeln!(out, "{}", status())?,
        "parse" => {
            let mut ended = None;
            let mut done = false;
            for line in io::stdin().lock().lines() {
                if let Ok(value) = serde_json::from_str::<Value>(&line?) {
                    for event in parse(&value, &mut ended) {
                        done |= event["t"] == "done" || event["t"] == "limit";
                        writeln!(out, "{event}")?;
                        out.flush()?;
                    }
                }
            }
            // opencode has no final event; a run ends well only if its last step stopped cleanly.
            if !done {
                let ok = ended == Some(true);
                let summary = if ok {
                    ""
                } else {
                    "opencode stopped before finishing"
                };
                writeln!(out, "{}", json!({"t":"done","ok":ok,"summary":summary}))?;
            }
        }
        "command" => {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text)?;
            writeln!(out, "{}", command(&serde_json::from_str(&text)?)?)?
        }
        "files" => writeln!(out, "[]")?,
        _ => bail!("unknown adapter method {method}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REF: &str = "dev.holt.custom.v2.68747470733a2f2f6170692e646565707365656b2e636f6d2f76312f636861742f636f6d706c6574696f6e73/v2/deepseek/deepseek-flash";

    #[test]
    fn connection_yields_base_url_and_model() {
        let (base, model) = connection(REF).unwrap();
        assert_eq!(base, "https://api.deepseek.com/v1");
        assert_eq!(model, "deepseek-flash");
        assert!(connection("dev.holt.custom.v2.687474703a2f2f78/v2/x/m").is_err());
    }

    #[test]
    fn command_limits_tools_to_the_stage() {
        std::env::set_var("HOLT_SECRET_REF", REF);
        let dir = tempfile::tempdir().unwrap();
        let prompt = dir.path().join("p");
        std::fs::write(&prompt, "do it").unwrap();
        let build = command(&json!({"prompt_file":prompt,"worktree":"/w","model":"",
            "allow":{"write":["/w"],"shell":["git *"]}}))
        .unwrap();
        assert_eq!(build["stdin"], "do it");
        assert!(build["argv"]
            .as_array()
            .unwrap()
            .contains(&json!("holt/deepseek-flash")));
        let config: Value =
            serde_json::from_str(build["env"]["OPENCODE_CONFIG_CONTENT"].as_str().unwrap())
                .unwrap();
        assert_eq!(config["permission"]["edit"], "allow");
        assert_eq!(config["permission"]["bash"]["git *"], "allow");
        let order: Vec<_> = config["permission"]["bash"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(order[0], "*", "deny-all must come before the allows");
        assert!(
            !build.to_string().contains("sk-"),
            "no secret in the command"
        );
        let plan = command(&json!({"prompt_file":prompt,"allow":{"write":[],"shell":[]}})).unwrap();
        let config: Value =
            serde_json::from_str(plan["env"]["OPENCODE_CONFIG_CONTENT"].as_str().unwrap()).unwrap();
        assert_eq!(config["permission"]["edit"], "deny");
    }

    #[test]
    fn events_report_usage_cost_and_outcome() {
        let mut ended = None;
        let usage = parse(
            &json!({"type":"step_finish","part":{"reason":"stop","cost":0.0021,
                "tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":40,"write":0}}}}),
            &mut ended,
        );
        assert_eq!(usage[0]["input"], 100);
        assert_eq!(usage[0]["output"], 25);
        assert_eq!(usage[0]["cache_read"], 40);
        assert_eq!(usage[0]["cost_usd"], 0.0021);
        assert_eq!(ended, Some(true));
        let text = parse(&json!({"type":"text","part":{"text":" done "}}), &mut ended);
        assert_eq!(text[0]["s"], "done");
        let limit = parse(
            &json!({"type":"error","error":{"name":"APIError","data":{"message":"Rate limit reached"}}}),
            &mut ended,
        );
        assert_eq!(limit[0]["t"], "limit");
        assert_eq!(ended, Some(false));
        assert!(parse(&json!({"type":"tool_use"}), &mut ended).is_empty());
    }
}
