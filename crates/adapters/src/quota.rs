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
                "params":{"clientInfo":{"name":"holt","title":"Holt","version":env!("CARGO_PKG_VERSION")}}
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

/// `claude -p /usage` is a local command: it reads the account's limits with no model call and no tokens.
fn claude(executable: &str, timeout: Duration) -> Result<Value> {
    let mut child = Server(
        Command::new(executable)
            .args(["-p", "/usage", "--output-format", "json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("start claude")?,
    );
    let output = child.0.stdout.take().context("claude stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = output.take(1024 * 1024).read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let text = rx.recv_timeout(timeout).context("usage read timed out")?;
    let result: Value = serde_json::from_str(&text).context("claude returned no usage")?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(claude_windows(
        result["result"].as_str().unwrap_or(""),
        now,
        &reset_unix,
    ))
}

/// Lines like `Current week (all models): 18% used · resets Dec 10 at 1:59pm (Asia/Singapore)`.
fn claude_windows(text: &str, now: u64, reset: &dyn Fn(&str, &str) -> Option<u64>) -> Value {
    let windows = text
        .lines()
        .filter_map(|line| {
            let (name, seconds) = if line.starts_with("Current session:") {
                ("5h", 5 * 3600)
            } else if line.starts_with("Current week (all models):") {
                ("7d", 7 * 86400)
            } else {
                return None;
            };
            let rest = line.split_once(": ")?.1;
            let percent: f64 = rest.split_once('%')?.0.trim().parse().ok()?;
            let when = rest.split_once("resets ")?.1;
            let (when, zone) = when.split_once(" (")?;
            let reset = reset(when.trim(), zone.trim_end_matches(')'))?;
            (0. ..=100.).contains(&percent).then(|| {
                json!({
                    "name":name,"seconds":seconds,"used_percent":percent,
                    "reset_unix":reset,"expired":reset<=now
                })
            })
        })
        .collect::<Vec<_>>();
    json!({
        "available":!windows.is_empty(), "windows":windows,
        "source":"Claude Code /usage", "observed_at_unix":now,
        "reason":if windows.is_empty() {Some("Claude Code reported no subscription windows")} else {None}
    })
}

/// "Dec 10 at 1:59pm" or "1:59pm" in an IANA zone → unix seconds, through macOS date(1).
fn reset_unix(when: &str, zone: &str) -> Option<u64> {
    let date = |args: &[&str]| -> Option<String> {
        let out = Command::new("/bin/date")
            .env("TZ", zone)
            .args(args)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let (day, clock) = match when.split_once(" at ") {
        Some((day, clock)) => (day.to_string(), clock),
        None => (date(&["+%b %d"])?, when),
    };
    let clock = clock.trim().to_uppercase();
    let (time, half) = if let Some(t) = clock.strip_suffix("AM") {
        (t.trim(), "AM")
    } else {
        let t = clock.strip_suffix("PM")?;
        (t.trim(), "PM")
    };
    // date(1) fills unset fields from the current time, so give it the seconds too.
    let clock = format!(
        "{time}{}:00{half}",
        if time.contains(':') { "" } else { ":00" }
    );
    let year: u64 = date(&["+%Y"])?.parse().ok()?;
    let at = |year: u64| -> Option<u64> {
        date(&[
            "-j",
            "-f",
            "%b %d %Y %I:%M:%S%p",
            &format!("{day} {year} {clock}"),
            "+%s",
        ])?
        .parse()
        .ok()
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    // A December read of a January reset belongs to next year.
    at(year)
        .filter(|t| *t + 86400 >= now)
        .or_else(|| at(year + 1))
}

/// Parse RFC3339 UTC timestamp like `2026-12-15T14:09:38Z` into unix seconds without spawning a process.
fn parse_utc_iso(s: &str) -> Option<u64> {
    let s = s.trim().strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut dp = date.split('-');
    let y: i64 = dp.next()?.parse().ok()?;
    let m: i64 = dp.next()?.parse().ok()?;
    let d: i64 = dp.next()?.parse().ok()?;
    let time = time.split('.').next()?;
    let mut tp = time.split(':');
    let hh: i64 = tp.next()?.parse().ok()?;
    let mm: i64 = tp.next()?.parse().ok()?;
    let ss: i64 = tp.next()?.parse().ok()?;
    // Howard Hinnant's days-from-civil algorithm.
    let y_adj = y - i64::from(m <= 2);
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hh * 3_600 + mm * 60 + ss;
    u64::try_from(secs).ok()
}

/// `agy usage --json` reads Antigravity account quota without making a model call.
fn antigravity(executable: &str, timeout: Duration) -> Result<Value> {
    let mut child = Server(
        Command::new(executable)
            .args(["usage", "--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("start agy")?,
    );
    let output = child.0.stdout.take().context("agy stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = output.take(1024 * 1024).read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let text = rx.recv_timeout(timeout).context("agy usage timed out")?;
    let result: Value = serde_json::from_str(&text).context("agy returned no usage JSON")?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(antigravity_windows(&result, now))
}

fn antigravity_windows(result: &Value, now: u64) -> Value {
    let mut windows = Vec::new();
    if let Some(groups) = result["command"]["data"]["groups"].as_array() {
        for group in groups {
            let group_name = group["name"].as_str().unwrap_or("");
            let short = if group_name.to_lowercase().contains("gemini") {
                "Gemini"
            } else if group_name.to_lowercase().contains("claude") {
                "Claude/GPT"
            } else {
                group_name
            };
            let Some(buckets) = group["buckets"].as_array() else {
                continue;
            };
            // Put 5h before weekly so the primary clock shows the 5-hour window first.
            let mut ordered: Vec<&Value> = buckets.iter().collect();
            ordered.sort_by_key(|b| {
                if b["window"].as_str() == Some("5h") {
                    0
                } else {
                    1
                }
            });
            for bucket in ordered {
                let Some(rem) = bucket["remaining_fraction"].as_f64() else {
                    continue;
                };
                if !(0. ..=1.).contains(&rem) {
                    continue;
                }
                let win = bucket["window"].as_str().unwrap_or("window");
                let (wlabel, seconds) = match win {
                    "5h" => ("5h", 5 * 3600u64),
                    "weekly" => ("7d", 7 * 86400u64),
                    other => (other, 86400u64),
                };
                let used_percent = ((1.0 - rem) * 100.0).clamp(0.0, 100.0);
                let reset_unix = bucket["reset_time"].as_str().and_then(parse_utc_iso);
                let name = if short.is_empty() {
                    wlabel.to_string()
                } else {
                    format!("{wlabel} ({short})")
                };
                windows.push(json!({
                    "name": name,
                    "seconds": seconds,
                    "used_percent": (used_percent * 10.0).round() / 10.0,
                    "reset_unix": reset_unix,
                    "expired": reset_unix.is_some_and(|r| r <= now)
                }));
            }
        }
    }
    json!({
        "available": !windows.is_empty(),
        "windows": windows,
        "source": "Antigravity CLI (agy usage)",
        "observed_at_unix": now,
        "reason": if windows.is_empty() { Some("Antigravity CLI returned no quota windows") } else { None }
    })
}

pub fn read(vendor: &str) -> Value {
    match vendor {
        "codex" => fetch("codex", Duration::from_secs(8)).unwrap_or_else(|_| {
            json!({"available":false,"reason":"Could not refresh subscription limits; check the Codex CLI sign-in"})
        }),
        "claude" => claude("claude", Duration::from_secs(20)).unwrap_or_else(|_| {
            json!({"available":false,"reason":"Could not read limits; check the Claude Code sign-in"})
        }),
        "antigravity" => antigravity("agy", Duration::from_secs(12)).unwrap_or_else(|_| {
            json!({"available":false,"reason":"Could not read Antigravity limits; check agy login"})
        }),
        _ => json!({"available":false,"reason":"This adapter does not yet report subscription limits"}),
    }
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
    fn claude_usage_text_becomes_windows() {
        let text = "You are currently using your subscription\n\nCurrent session: 5% used · resets Dec 4 at 2:39pm (Asia/Singapore)\nCurrent week (all models): 18% used · resets Dec 10 at 1:59pm (Asia/Singapore)\nCurrent week (Sonnet only): 2% used · resets Dec 10 at 1:59pm (Asia/Singapore)\n";
        let seen = std::cell::RefCell::new(Vec::new());
        let report = claude_windows(text, 100, &|when, zone| {
            seen.borrow_mut().push(format!("{when}|{zone}"));
            Some(200)
        });
        assert_eq!(report["available"], true);
        assert_eq!(report["windows"].as_array().unwrap().len(), 2);
        assert_eq!(report["windows"][0]["name"], "5h");
        assert_eq!(report["windows"][1]["used_percent"], 18.0);
        assert_eq!(seen.borrow()[0], "Dec 4 at 2:39pm|Asia/Singapore");
        assert_eq!(
            claude_windows("Not signed in", 0, &|_, _| Some(1))["available"],
            false
        );
    }

    #[test]
    #[cfg(target_os = "macos")] // reset_unix uses BSD date(1); the app ships for macOS only.
    fn claude_reset_times_resolve_in_their_zone() {
        let t = reset_unix("Jan 1 at 12:00am", "UTC").unwrap();
        assert_eq!(t % 86400, 0, "midnight UTC");
        assert!(reset_unix("2pm", "UTC").is_some());
    }

    #[test]
    fn antigravity_usage_json_becomes_windows() {
        let sample = json!({
            "command": {
                "name": "usage",
                "data": {
                    "groups": [{
                        "name": "Gemini Models",
                        "buckets": [
                            {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.38, "reset_time": "2026-12-16T09:20:18Z"},
                            {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.61, "reset_time": "2026-12-15T14:09:38Z"}
                        ]
                    }]
                }
            }
        });
        let report = antigravity_windows(&sample, 100);
        assert_eq!(report["available"], true);
        assert_eq!(report["windows"][0]["name"], "5h (Gemini)");
        assert_eq!(report["windows"][0]["used_percent"], 39.0);
        assert_eq!(report["windows"][1]["name"], "7d (Gemini)");
        assert_eq!(report["windows"][1]["used_percent"], 62.0);
        assert!(report["windows"][0]["reset_unix"].as_u64().is_some());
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
