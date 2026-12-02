//! Read subscription limits through the signed-in CLI; never inspect credentials or chat history.
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn normalize(result: &Value, now: u64) -> Value {
    let limits = result["rateLimitsByLimitId"]
        .get("codex")
        .unwrap_or(&result["rateLimits"]);
    let windows = ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let window = &limits[key];
            let percent = window["usedPercent"].as_f64()?;
            let minutes = window["windowDurationMins"].as_u64()?;
            let reset = window["resetsAt"].as_u64()?;
            let seconds = minutes.checked_mul(60)?;
            if !(0. ..=100.).contains(&percent) || seconds == 0 {
                return None;
            }
            let name = if minutes % 1440 == 0 {
                format!("{}d", minutes / 1440)
            } else if minutes % 60 == 0 {
                format!("{}h", minutes / 60)
            } else {
                format!("{minutes}m")
            };
            Some(json!({
                "name":name,"seconds":seconds,"used_percent":percent,
                "reset_unix":reset,"expired":reset<=now
            }))
        })
        .collect::<Vec<_>>();
    json!({
        "available":!windows.is_empty(), "windows":windows,
        "source":"Codex account service", "observed_at_unix":now,
        "plan":limits["planType"].as_str(),
        "reason":if windows.is_empty() {Some("The signed-in account returned no subscription windows")} else {None}
    })
}

fn fetch(executable: &str, timeout: Duration) -> Result<Value> {
    let mut server = Server(
        Command::new(executable)
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("start account reader")?,
    );
    let mut input = server.0.stdin.take().context("account reader stdin")?;
    let output = server.0.stdout.take().context("account reader stdout")?;
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        // An account read has a tiny response; bound unexpected protocol output.
        for line in BufReader::new(output.take(1024 * 1024)).lines() {
            let Ok(line) = line else { break };
            if let Ok(value) = serde_json::from_str::<Value>(&line) {
                if tx.send(value).is_err() {
                    break;
                }
            }
        }
    });
    let deadline = Instant::now() + timeout;
    let result = (|| -> Result<Value> {
        writeln!(
            input,
            "{}",
            json!({
                "id":1,"method":"initialize",
                "params":{"clientInfo":{"name":"holt","title":"Holt","version":"0.1.0"}}
            })
        )?;
        input.flush()?;
        loop {
            let value = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .context("subscription read timed out or disconnected")?;
            if value.get("id").is_none() {
                continue;
            }
            if value.get("error").is_some() {
                bail!("subscription service unavailable for the signed-in CLI account");
            }
            if value["id"] == 1 {
                writeln!(input, "{}", json!({"method":"initialized","params":{}}))?;
                writeln!(
                    input,
                    "{}",
                    json!({"id":2,"method":"account/rateLimits/read"})
                )?;
                input.flush()?;
            } else if value["id"] == 2 {
                let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
                return Ok(normalize(&value["result"], now));
            }
        }
    })();
    drop(input);
    drop(server);
    let _ = reader.join();
    result
}

pub fn read(vendor: &str) -> Value {
    if vendor != "codex" {
        return json!({"available":false,"reason":"This adapter does not yet report subscription limits"});
    }
    fetch("codex", Duration::from_secs(8)).unwrap_or_else(|_| {
        json!({"available":false,"reason":"Could not refresh subscription limits; check the Codex CLI sign-in"})
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn quota_preserves_percentages_and_weekly_resets_without_inventing_token_capacity() {
        let report = normalize(
            &json!({"rateLimits":{"primary":{"usedPercent":98,"windowDurationMins":300,"resetsAt":20000},
                "secondary":{"usedPercent":82,"windowDurationMins":10080,"resetsAt":700000},"planType":"edu"}}),
            10000,
        );
        assert_eq!(report["windows"][0]["used_percent"], 98.0);
        assert_eq!(report["windows"][1]["name"], "7d");
        assert_eq!(report["plan"], "edu");
        assert_eq!(report["observed_at_unix"], 10000);
        assert!(report["windows"][0].get("capacity").is_none());
        assert_eq!(normalize(&json!({}), 0)["available"], false);
        assert_eq!(
            normalize(
                &json!({"rateLimits":{"primary":{"usedPercent":101,"windowDurationMins":300,"resetsAt":20000}}}),
                0
            )["available"],
            false
        );
    }

    #[test]
    fn account_reader_handshakes_and_terminates_even_on_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("codex");
        std::fs::write(&script, "#!/bin/sh\nread init\nprintf '%s\\n' '{\"id\":1,\"result\":{}}'\nread ready\nread request\nprintf '%s\\n' '{\"id\":2,\"result\":{\"rateLimits\":{\"primary\":{\"usedPercent\":12,\"windowDurationMins\":300,\"resetsAt\":4000000000}}}}'\nread end\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            fetch(script.to_str().unwrap(), Duration::from_secs(2)).unwrap()["windows"][0]
                ["used_percent"],
            12.0
        );
        std::fs::write(&script, "#!/bin/sh\nread init\nread forever\n").unwrap();
        let before = Instant::now();
        assert!(fetch(script.to_str().unwrap(), Duration::from_millis(50)).is_err());
        assert!(before.elapsed() < Duration::from_secs(2));
    }
}
