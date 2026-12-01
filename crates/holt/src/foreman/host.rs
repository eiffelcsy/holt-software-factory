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
    Ok(wait)
}
