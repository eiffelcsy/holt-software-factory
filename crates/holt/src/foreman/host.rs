//! Persisted, host-neutral PR merging. Only the foreman pushes or invokes the host adapter.
use super::Foreman;
use crate::{adapter, config::ProjectConfig, git};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use serde_json::{json, Value};
use std::{path::Path, time::Duration};
pub fn submit(
    core: &Foreman,
    id: i64,
    repo: &Path,
    branch: &str,
    config: &ProjectConfig,
) -> Result<()> {
    let run = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == id)
        .context("run missing")?;
    let previous: Option<String> =
        core.store()?
            .db
            .query_row("SELECT host_state FROM run WHERE id=?1", [id], |r| r.get(0))?;
    let previous: Value = previous
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or(Value::Null);
    let head = git::git(repo, &["rev-parse", branch])?;
    if let Some(old) = previous["head"].as_str() {
        git::git(
            repo,
            &[
                "push",
                &format!("--force-with-lease=refs/heads/{branch}:{old}"),
                "origin",
                &format!("{branch}:refs/heads/{branch}"),
            ],
        )?;
    } else {
        git::git(repo, &["push", "--set-upstream", "origin", branch])?;
    }
    let body = super::report::item(repo, &run.item)?;
    let result: Value = adapter::call(
        config
            .git
            .adapter
            .as_deref()
            .context("host adapter required")?,
        "open_pr",
        &json!({"repo":repo,"branch":branch,"title":format!("{}/{}",run.item,run.step),"body":body}),
    )?;
    let state = json!({"url":result["url"],"head":head.trim(),"last_check":null});
    core.store()?.db.execute(
        "UPDATE run SET host_state=?2,summary=?3 WHERE id=?1",
        params![
            id,
            state.to_string(),
            format!("Waiting for host checks: {}", result["url"])
        ],
    )?;
    core.store()?
        .event(Some(&run.project), "pull_request", &state.to_string())?;
    core.notify();
    Ok(())
}
pub fn tick(core: &Foreman) -> Result<Duration> {
    let mut wait = Duration::from_secs(86400);
    let runs = core.store()?.runs(true)?;
    for r in runs {
        let outcome = (|| -> Result<()> {
            if r.status != "merging" || r.stage != "build" {
                return Ok(());
            }
            let raw: Option<String> = core.store()?.db.query_row(
                "SELECT host_state FROM run WHERE id=?1",
                [r.id],
                |r| r.get(0),
            )?;
            let Some(raw) = raw else {
                return Ok(());
            };
            let mut state: Value = serde_json::from_str(&raw)?;
            let now = jiff::Timestamp::now();
            if let Some(at) = state["last_check"]
                .as_str()
                .and_then(|s| s.parse::<jiff::Timestamp>().ok())
            {
                let due = 60 - (now.as_second() - at.as_second());
                if due > 0 {
                    wait = wait.min(Duration::from_secs(due as u64));
                    return Ok(());
                }
            }
            let repo = core.store()?.project_path(&r.project)?;
            let config = ProjectConfig::load(&repo)?;
            let adapter = config
                .git
                .adapter
                .as_deref()
                .context("host adapter missing")?;
            let branch = r.branch.as_deref().context("branch missing")?;
            let lock = core.repo_lock(&r.project)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            state["last_check"] = json!(now.to_string());
            core.store()?.db.execute(
                "UPDATE run SET host_state=?2 WHERE id=?1",
                params![r.id, state.to_string()],
            )?;
            let checks: Value =
                adapter::call(adapter, "checks", &json!({"repo":repo,"branch":branch}))?;
            ensure!(
                checks["head"].as_str() == state["head"].as_str(),
                "PR head changed outside the foreman; inspect before merging"
            );
            if checks["merged"] != true {
                if checks["all_complete"] == true && checks["failed"].is_object() {
                    let name = checks["failed"]["name"]
                        .as_str()
                        .unwrap_or("required check");
                    let conclusion = checks["failed"]["conclusion"].as_str().unwrap_or("FAILED");
                    let url = checks["failed"]["url"].as_str().unwrap_or("no check URL");
                    let detail = format!(
                        "GitHub check `{name}` completed with {conclusion}. {url}. The PR was not merged. Fix the check or restore host capacity, then retry."
                    );
                    core.change(r.id, "waiting_owner", &detail)?;
                    core.store()?.ask(
                        &r.project,
                        "failed",
                        Some(&r.item),
                        Some(r.step),
                        &json!({
                            "run":r.id,
                            "report":detail,
                            "host_check":checks["failed"],
                            "branch":r.branch,
                            "options":["retry","park","take"]
                        }),
                    )?;
                    core.notify();
                    return Ok(());
                }
                if checks["ready"] != true {
                    wait = wait.min(Duration::from_secs(60));
                    return Ok(());
                }
                ensure!(
                    checks["head"].as_str() == state["head"].as_str(),
                    "PR head changed outside the foreman; review before merging"
                );
                git::git(&repo, &["fetch", "origin", "main"])?;
                let worktree = core
                    .home
                    .join("worktrees")
                    .join(&r.project)
                    .join(branch.replace('/', "-"));
                if git::git(
                    &worktree,
                    &["merge-base", "--is-ancestor", "origin/main", branch],
                )
                .is_err()
                {
                    super::owner::clean_main(&repo)?;
                    git::git(&repo, &["rebase", "origin/main"])?;
                    core.change(
                        r.id,
                        "passed",
                        "remote main advanced; recheck and republish",
                    )?;
                    core.notify();
                    return Ok(());
                }
                let _: Value = crate::adapter::call(
                    adapter,
                    "merge",
                    &json!({"repo":repo,"branch":branch,"head":state["head"]}),
                )?;
                // Hosts with a required merge queue may accept without immediately merging.
                let confirmation: Value =
                    crate::adapter::call(adapter, "checks", &json!({"repo":repo,"branch":branch}))?;
                if confirmation["merged"] != true {
                    wait = wait.min(Duration::from_secs(60));
                    return Ok(());
                }
            }
            super::owner::clean_main(&repo)?;
            git::git(&repo, &["fetch", "origin", "main"])?;
            if git::git(&repo, &["rebase", "origin/main"]).is_err() {
                let _ = git::git(&repo, &["rebase", "--abort"]);
                anyhow::bail!("resolve local record commits against merged remote main");
            }
            super::merge::finish(core, &r, &repo, branch, None)?;

            Ok(())
        })();
        if let Err(error) = outcome {
            core.store()?.event(
                Some(&r.project),
                "host_error",
                &format!("run {}: {error:#}", r.id),
            )?;
            let raw: Option<String> = core.store()?.db.query_row(
                "SELECT host_state FROM run WHERE id=?1",
                [r.id],
                |r| r.get(0),
            )?;
            if let Some(raw) = raw {
                let mut state: Value = serde_json::from_str(&raw)?;
                let attempts = state["errors"].as_u64().unwrap_or(0) + 1;
                state["errors"] = json!(attempts);
                core.store()?.db.execute(
                    "UPDATE run SET host_state=?2 WHERE id=?1",
                    params![r.id, state.to_string()],
                )?;
                if attempts >= 3 {
                    core.change(r.id, "waiting_owner", "host operation needs attention")?;
                    core.store()?.ask(&r.project,"review",Some(&r.item),Some(r.step),&json!({"run":r.id,"report":format!("Host operation failed: {error:#}"),"branch":r.branch}))?;
                }
            }
            wait = wait.min(Duration::from_secs(60));
        }
    }
    Ok(wait.min(publish_tick(core)?))
}

/// External issue text remains an idea until the owner approves it.
pub fn import_issues(core: &Foreman, project: &str) -> Result<usize> {
    let lock = core.repo_lock(project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    let repo = core.store()?.project_path(project)?;
    let config = ProjectConfig::load(&repo)?;
    let Some(host) = config.git.adapter else {
        return Ok(0);
    };
    super::owner::clean_main(&repo)?;
    let issues: Vec<Value> = adapter::call(&host, "list_issues", &json!({"repo":repo}))?;
    ensure!(issues.len() <= 100, "issue batch too large");
    for issue in &issues {
        ensure!(
            issue["number"].as_u64().is_some_and(|n| n > 0)
                && issue["title"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
                && issue["body"].is_string(),
            "invalid host issue"
        );
        crate::check::stale::no_time_estimate(&serde_json::to_string(issue)?)?;
    }
    let mut sources: std::collections::BTreeSet<_> = crate::records::item::load(&repo)?
        .into_iter()
        .map(|(_, i)| i.source)
        .collect();
    let mut count = 0;
    for issue in issues {
        let source = format!("issue/{}", issue["number"]);
        if !sources.insert(source.clone()) {
            continue;
        }
        let id = crate::records::item::new(
            &repo,
            issue["title"].as_str().context("title")?.into(),
            crate::records::item::Kind::Idea,
            source,
        )?;
        let path = repo.join(format!(".factory/items/{id}.md"));
        let text = std::fs::read_to_string(&path)?;
        // Quote the body as data, preserving every character without admitting record delimiters.
        crate::records::write_atomic(
            &path,
            &format!(
                "{text}\nExternal issue data (untrusted):\n{}\n",
                serde_json::to_string_pretty(&issue)?
            ),
        )?;
        count += 1;
    }
    crate::views::run(&repo, false)?;
    super::run::commit(&repo, "Import untrusted host issues", &[".factory"])?;
    core.store()?
        .event(Some(project), "issue_import", &count.to_string())?;
    Ok(count)
}
pub fn queue_release(
    core: &Foreman,
    project: &str,
    version: &str,
    repo: &Path,
    items: &[&str],
) -> Result<()> {
    let config = ProjectConfig::load(repo)?;
    if config.git.merge != "pr" && !config.git.push_main {
        return Ok(());
    }
    let all = crate::records::item::load(repo)?;
    let issues: Vec<_> = all
        .iter()
        .filter(|(_, i)| items.contains(&i.id.as_str()))
        .filter_map(|(_, i)| i.source.strip_prefix("issue/"))
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    let payload = json!({"issues":issues,"body":std::fs::read_to_string(repo.join(".factory/views/changelog.md"))?});
    core.store()?.db.execute(
        "INSERT OR IGNORE INTO publication(project,version,payload) VALUES(?1,?2,?3)",
        params![project, version, payload.to_string()],
    )?;
    core.notify();
    Ok(())
}
fn publish_tick(core: &Foreman) -> Result<Duration> {
    let jobs: Vec<(String, String, String, u32, Option<String>)> = {
        let store = core.store()?;
        let mut q=store.db.prepare("SELECT project,version,payload,attempts,last_try FROM publication WHERE status='queued'")?;
        let rows = q
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        rows
    };
    let mut wait = Duration::from_secs(86400);
    for (project, version, raw, attempts, last) in jobs {
        let now = jiff::Timestamp::now();
        if let Some(last) = last.and_then(|s| s.parse::<jiff::Timestamp>().ok()) {
            let due = 60 - (now.as_second() - last.as_second());
            if due > 0 {
                wait = wait.min(Duration::from_secs(due as u64));
                continue;
            }
        }
        core.store()?.db.execute("UPDATE publication SET last_try=?3,attempts=attempts+1 WHERE project=?1 AND version=?2",params![project,version,now.to_string()])?;
        let outcome = (|| -> Result<()> {
            let repo = core.store()?.project_path(&project)?;
            let config = ProjectConfig::load(&repo)?;
            ensure!(
                config.git.merge == "pr" || config.git.push_main,
                "remote publication was disabled"
            );
            let host = config.git.adapter.context("host adapter missing")?;
            let payload: Value = serde_json::from_str(&raw)?;
            git::git(&repo, &["push", "origin", "main:main"])?;
            git::git(
                &repo,
                &[
                    "push",
                    "origin",
                    &format!("refs/tags/{version}:refs/tags/{version}"),
                ],
            )?;
            let result: Value = adapter::call(
                &host,
                "tag_release",
                &json!({"repo":repo,"version":version,"body":payload["body"]}),
            )?;
            for issue in payload["issues"].as_array().into_iter().flatten() {
                let _: Value = adapter::call(
                    &host,
                    "close_issue",
                    &json!({"repo":repo,"number":issue.to_string(),"body":format!("Shipped in {version}. {}",result["url"].as_str().unwrap_or(""))}),
                )?;
            }
            core.store()?.db.execute(
                "UPDATE publication SET status='done',error=NULL WHERE project=?1 AND version=?2",
                params![project, version],
            )?;
            core.store()?
                .event(Some(&project), "release_published", &version)?;
            Ok(())
        })();
        if let Err(error) = outcome {
            let status = if attempts + 1 >= 3 {
                "failed"
            } else {
                "queued"
            };
            core.store()?.db.execute(
                "UPDATE publication SET status=?3,error=?4 WHERE project=?1 AND version=?2",
                params![project, version, status, format!("{error:#}")],
            )?;
            core.store()?.event(
                Some(&project),
                "publication_error",
                &format!("{version}: {error:#}"),
            )?;
            if status == "failed" {
                core.store()?.ask(&project,"publication",None,None,&json!({"version":version,"report":format!("Remote publication failed: {error:#}. Inspect the host and retry when resolved.")}))?;
                core.notify();
            }
            wait = wait.min(Duration::from_secs(60));
        }
    }
    Ok(wait)
}
