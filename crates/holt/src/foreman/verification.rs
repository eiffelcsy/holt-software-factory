//! Verify an existing implementation and review it, without running a coding agent.
use super::{run, Foreman};
use crate::{
    config::{MachineConfig, ProjectConfig},
    git,
    records::{
        self, frontmatter,
        item::{self, Status},
    },
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use serde_json::{json, Value};
use std::{path::Path, sync::Arc};

pub fn record(worktree: &Path, checks: &str) -> Result<()> {
    let head = git::git(worktree, &["rev-parse", "HEAD"])?;
    let dir = git::git(worktree, &["rev-parse", "--absolute-git-dir"])?;
    records::write_atomic(&Path::new(dir.trim()).join("holt-verification.json"),&json!({"head":head.trim(),"level":"standard","passed":true,"at":crate::state::now(),"output":checks.chars().take(64000).collect::<String>(),"truncated":checks.chars().count()>64000}).to_string())
}
pub fn evidence(worktree: &Path) -> Result<Value> {
    let dir = git::git(worktree, &["rev-parse", "--absolute-git-dir"])?;
    let text = std::fs::read_to_string(Path::new(dir.trim()).join("holt-verification.json"))
        .context("verification evidence missing; recheck the existing branch")?;
    let data: Value = serde_json::from_str(&text)?;
    let head = git::git(worktree, &["rev-parse", "HEAD"])?;
    ensure!(
        data["head"].as_str() == Some(head.trim())
            && data["passed"] == true
            && data["level"] == "standard",
        "verification evidence is stale; recheck the existing branch"
    );
    Ok(data)
}
pub fn retry(core: &Arc<Foreman>, source: i64) -> Result<i64> {
    retry_with(core, source, |_| Ok(()))
}
/// Reverify a stopped build, running `before_checks` once all guards pass but before any change.
pub fn retry_with(
    core: &Arc<Foreman>,
    source: i64,
    before_checks: impl FnOnce(&Path) -> Result<()>,
) -> Result<i64> {
    let previous = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == source)
        .context("source run missing")?;
    ensure!(
        previous.stage == "build"
            && matches!(previous.status.as_str(), "needs_owner" | "cancelled"),
        "only a stopped or failed build can be reverified"
    );
    let repo = core.store()?.project_path(&previous.project)?;
    let lock = core.repo_lock(&previous.project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    super::owner::clean_main(&repo)?;
    let (path, item) = item::load(&repo)?
        .into_iter()
        .find(|(_, i)| i.id == previous.item)
        .context("item missing")?;
    ensure!(
        matches!(item.status, Status::Planned | Status::Building),
        "item is not approved unfinished work"
    );
    let step = item
        .steps
        .iter()
        .find(|s| s.n == previous.step)
        .context("step missing")?;
    ensure!(
        !step.owner && matches!(step.status, Status::Planned | Status::Building),
        "return the unfinished step to workers first"
    );
    ensure!(
        item.steps
            .iter()
            .filter(|s| s.n < step.n)
            .all(|s| matches!(s.status, Status::Built | Status::Shipped)),
        "earlier steps must be complete"
    );
    if let Some(pid) = previous.pid {
        let token: Option<String> = core.store()?.db.query_row(
            "SELECT process_token FROM run WHERE id=?1",
            [source],
            |r| r.get(0),
        )?;
        ensure!(
            super::recovery::stop(pid, token.as_deref()),
            "previous worker identity could not be verified"
        );
    }
    let branch = previous
        .branch
        .clone()
        .context("source has no implementation branch")?;
    let worktree = core
        .home
        .join("worktrees")
        .join(&previous.project)
        .join(branch.replace('/', "-"));
    ensure!(
        git::git(&worktree, &["branch", "--show-current"])?.trim() == branch,
        "implementation worktree missing or changed branch"
    );
    ensure!(
        git::git(&worktree, &["status", "--porcelain"])?
            .trim()
            .is_empty(),
        "commit owner changes on the implementation branch before verification"
    );
    // Checking or reviewing a branch that cannot merge wastes the run: a worker resolves the conflict first.
    if let Some(files) = run::rebase_onto_main(&worktree)? {
        let note = format!("branch conflicts with main in {}", files.join(", "));
        if previous.status == "needs_owner" {
            core.change(source, "cancelled", &note)?;
        }
        let id = {
            let store = core.store()?;
            let id = store.enqueue(&previous.project, &previous.item, previous.step)?;
            store.db.execute(
                "UPDATE run SET branch=?2,retry_note=?3 WHERE id=?1",
                params![id, branch, note],
            )?;
            store.owner_start(id)?;
            id
        };
        core.store()?.db.execute("UPDATE needs_you SET answer='retry',answered_at=?2 WHERE kind='failed' AND answered_at IS NULL AND json_extract(payload,'$.run')=?1",params![source,crate::state::now()])?;
        super::owner::cancel_queued_diagnoses(core, &previous.project, Some(&previous.item))?;
        return Ok(id);
    }
    let machine = MachineConfig::load(&core.home)?;
    let builder = if previous.agent.as_deref() == Some("verification") {
        let metadata: Value = serde_json::from_str(&std::fs::read_to_string(
            core.home.join("requests").join(format!("{source}.json")),
        )?)?;
        metadata["builder_adapter"].as_str().map(String::from)
    } else {
        previous
            .agent
            .as_ref()
            .and_then(|n| machine.agents.get(n))
            .map(|a| a.adapter.clone())
    };
    let runs = core.store()?.runs(false)?;
    ensure!(
        !runs.iter().any(|r| r.project == previous.project
            && r.item == previous.item
            && r.id != source
            && !matches!(r.status.as_str(), "merged" | "cancelled" | "needs_owner")
            && (r.stage == "review" || r.step == previous.step)),
        "another worker or verification already owns this step"
    );
    let config = ProjectConfig::load(&repo)?;
    let resources = super::resource::locks(&machine, &config, &["build", "quick", "standard"])
        .context("required verification runner unavailable")?;
    ensure!(
        super::resource::available(&*core.store()?, &resources, source)?,
        "required verification device is busy"
    );
    before_checks(&worktree)?;
    if previous.status == "needs_owner" {
        core.change(
            source,
            "cancelled",
            "owner requested checks and review of existing implementation",
        )?;
    }
    let text = frontmatter::set_field(&std::fs::read_to_string(&path)?, "status", "building")?;
    records::write_atomic(
        &path,
        &frontmatter::set_step_field(&text, previous.step, "status", "building")?,
    )?;
    crate::views::run(&repo, false)?;
    run::commit(
        &repo,
        &format!(
            "Reverify {}/{} without code generation",
            previous.item, previous.step
        ),
        &[".factory"],
    )?;
    let id = {
        let mut store = core.store()?;
        let id = store.enqueue(&previous.project, &previous.item, previous.step)?;
        store.db.execute(
            "UPDATE run SET branch=?2,agent='verification' WHERE id=?1",
            params![id, branch],
        )?;
        store.start(id, &resources)?;
        store.change(
            id,
            "running",
            "verifying existing implementation; no build agent",
        )?;
        store.change(id, "checking", "rerunning checks before model review")?;
        id
    };
    core.store()?.db.execute("UPDATE needs_you SET answer='reverify',answered_at=?2 WHERE kind='failed' AND answered_at IS NULL AND json_extract(payload,'$.run')=?1",params![source,crate::state::now()])?;
    super::owner::cancel_queued_diagnoses(core, &previous.project, Some(&previous.item))?;
    let background = core.clone();
    std::thread::spawn(move || {
        let result = (|| -> Result<()> {
            records::write_atomic(
                &background.home.join("requests").join(format!("{id}.json")),
                &json!({"source_run":source,"builder_adapter":builder}).to_string(),
            )?;
            {
                let lock = background.repo_lock(&previous.project)?;
                let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
                run::tidy(&worktree, &branch)?;
                run::check_for(&worktree, "quick", &background, id)?;
                let checks = run::check_for(&worktree, "standard", &background, id)?;
                ensure!(
                    git::git(&worktree, &["status", "--porcelain"])?
                        .trim()
                        .is_empty(),
                    "checks changed tracked or untracked implementation files"
                );
                let dir = git::git(&worktree, &["rev-parse", "--absolute-git-dir"])?;
                records::write_atomic(&Path::new(dir.trim()).join("holt-checks.txt"), &checks)?;
                record(&worktree, &checks)?;
            }
            ensure!(
                super::review::request_forced(&background, id)?,
                "a required different-vendor reviewer is unavailable"
            );
            Ok(())
        })();
        if let Err(error) = result {
            let _ = run::fail(&background, id, &format!("{error:#}"), 1);
        }
        background.notify();
    });
    core.notify();
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_evidence_is_bound_to_the_checked_commit() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git::git(repo, &["init", "-b", "main"]).unwrap();
        git::git(repo, &["config", "user.name", "Test"]).unwrap();
        git::git(repo, &["config", "user.email", "test@local"]).unwrap();
        git::git(repo, &["commit", "--allow-empty", "-m", "checked"]).unwrap();
        record(repo, "6 tests passed").unwrap();
        assert_eq!(evidence(repo).unwrap()["output"], "6 tests passed");
        git::git(
            repo,
            &["commit", "--allow-empty", "-m", "changed after checking"],
        )
        .unwrap();
        assert!(evidence(repo).unwrap_err().to_string().contains("stale"));
    }
}
