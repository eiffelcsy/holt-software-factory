//! GitHub command adapter; core stays host-neutral and holds the owner's CLI login.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    process::Stdio,
};
fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key].as_str().with_context(|| format!("{key} required"))
}
fn gh(v: &Value, args: &[&str], body: Option<&str>) -> Result<String> {
    let mut child = holt_platform::command("gh")
        .args(args)
        .current_dir(string(v, "repo")?)
        .env("GH_PROMPT_DISABLED", "true")
        .stdin(if body.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(body) = body {
        child
            .stdin
            .take()
            .context("gh stdin")?
            .write_all(body.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    ensure!(
        out.status.success(),
        "gh: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?)
}
pub fn checks(v: &Value) -> Value {
    let complete = v["statusCheckRollup"].as_array().is_some_and(|checks| {
        !checks.is_empty()
            && checks.iter().all(|c| {
                if let Some(state) = c["state"].as_str() {
                    state == "SUCCESS"
                } else {
                    c["status"] == "COMPLETED"
                        && matches!(
                            c["conclusion"].as_str(),
                            Some("SUCCESS" | "SKIPPED" | "NEUTRAL")
                        )
                }
            })
    });
    // A failed check never turns green on its own; without this the foreman polls it forever.
    let failed: Vec<&str> = v["statusCheckRollup"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| {
            matches!(c["state"].as_str(), Some("FAILURE" | "ERROR"))
                || matches!(
                    c["conclusion"].as_str(),
                    Some(
                        "FAILURE"
                            | "CANCELLED"
                            | "TIMED_OUT"
                            | "ACTION_REQUIRED"
                            | "STARTUP_FAILURE"
                    )
                )
        })
        .map(|c| {
            c["name"]
                .as_str()
                .or(c["context"].as_str())
                .unwrap_or("check")
        })
        .collect();
    json!({"failed":failed,"ready":complete && matches!(v["mergeStateStatus"].as_str(),Some("CLEAN"|"HAS_HOOKS")),"merged":v["state"]=="MERGED","head":v["headRefOid"],"url":v["url"],"details":v["statusCheckRollup"]})
}
pub fn run(method: &str, v: &Value) -> Result<Value> {
    match method {
        "open_pr" => {
            let branch = string(v, "branch")?;
            if let Ok(text) = gh(v, &["pr", "view", branch, "--json", "url"], None) {
                if let Ok(existing) = serde_json::from_str::<Value>(&text) {
                    if existing["url"].is_string() {
                        return Ok(existing);
                    }
                }
            }
            let url = gh(
                v,
                &[
                    "pr",
                    "create",
                    "--base",
                    "main",
                    "--head",
                    branch,
                    "--title",
                    string(v, "title")?,
                    "--body-file",
                    "-",
                ],
                Some(string(v, "body")?),
            )?;
            Ok(json!({"url":url.trim()}))
        }
        "update_pr" => {
            gh(
                v,
                &["pr", "edit", string(v, "branch")?, "--body-file", "-"],
                Some(string(v, "body")?),
            )?;
            Ok(json!({}))
        }
        "checks" => {
            let raw = gh(
                v,
                &[
                    "pr",
                    "view",
                    string(v, "branch")?,
                    "--json",
                    "url,headRefOid,state,statusCheckRollup,mergeStateStatus",
                ],
                None,
            )?;
            let raw: Value = serde_json::from_str(&raw)?;
            let mut result = checks(&raw);
            // The worker that fixes a CI failure needs its log, not just the check name.
            let run = raw["statusCheckRollup"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|c| c["conclusion"] == "FAILURE")
                .find_map(|c| {
                    c["detailsUrl"]
                        .as_str()?
                        .split("/actions/runs/")
                        .nth(1)?
                        .split('/')
                        .next()
                });
            if let Some(run) = run {
                if let Ok(log) = gh(v, &["run", "view", run, "--log-failed"], None) {
                    let start = log.len().saturating_sub(4000);
                    let start = (start..log.len())
                        .find(|&i| log.is_char_boundary(i))
                        .unwrap_or(log.len());
                    result["log"] = json!(&log[start..]);
                }
            }
            Ok(result)
        }
        "merge" => {
            gh(
                v,
                &[
                    "pr",
                    "merge",
                    string(v, "branch")?,
                    "--rebase",
                    "--match-head-commit",
                    string(v, "head")?,
                ],
                None,
            )?;
            Ok(json!({}))
        }
        "tag_release" => {
            let version = string(v, "version")?;
            let missing = holt_platform::command("git")
                .args([
                    "show-ref",
                    "--verify",
                    "--quiet",
                    &format!("refs/tags/{version}"),
                ])
                .current_dir(string(v, "repo")?)
                .status()?;
            ensure!(missing.success(), "release tag does not exist locally");
            if let Ok(existing) = gh(v, &["release", "view", version, "--json", "url"], None) {
                return Ok(serde_json::from_str(&existing)?);
            }
            let url = gh(
                v,
                &[
                    "release",
                    "create",
                    version,
                    "--verify-tag",
                    "--notes-file",
                    "-",
                ],
                Some(string(v, "body")?),
            )?;
            Ok(json!({"url":url.trim()}))
        }
        "list_issues" => {
            let text = gh(
                v,
                &[
                    "issue",
                    "list",
                    "--state",
                    "open",
                    "--limit",
                    "100",
                    "--json",
                    "number,title,body,url",
                ],
                None,
            )?;
            Ok(serde_json::from_str(&text)?)
        }
        "close_issue" => {
            if let Ok(existing) = gh(
                v,
                &["issue", "view", string(v, "number")?, "--json", "state"],
                None,
            ) {
                if serde_json::from_str::<Value>(&existing)?["state"] == "CLOSED" {
                    return Ok(json!({}));
                }
            }
            gh(
                v,
                &[
                    "issue",
                    "close",
                    string(v, "number")?,
                    "--comment",
                    string(v, "body")?,
                ],
                None,
            )?;
            Ok(json!({}))
        }
        _ => anyhow::bail!("unknown host method {method}"),
    }
}
pub fn main() -> Result<()> {
    let method = std::env::args().nth(1).context("host method required")?;
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    println!("{}", run(&method, &serde_json::from_str(&input)?)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_checks_do_not_treat_pending_or_unknown_as_green() {
        let mut v = json!({"state":"OPEN","headRefOid":"abc","mergeStateStatus":"CLEAN","statusCheckRollup":[{"status":"COMPLETED","conclusion":"SUCCESS"}]});
        assert_eq!(checks(&v)["ready"], true);
        v["statusCheckRollup"][0]["status"] = json!("IN_PROGRESS");
        assert_eq!(checks(&v)["ready"], false);
        assert_eq!(checks(&v)["failed"], json!([]));
        v["statusCheckRollup"] = json!([{"name":"rust","status":"COMPLETED","conclusion":"FAILURE"},{"name":"mac","status":"IN_PROGRESS"}]);
        assert_eq!(checks(&v)["ready"], false);
        assert_eq!(checks(&v)["failed"], json!(["rust"]));
        v["statusCheckRollup"] = json!([]);
        assert_eq!(checks(&v)["ready"], false);
        v["statusCheckRollup"] = Value::Null;
        assert_eq!(checks(&v)["ready"], false);
    }
}
