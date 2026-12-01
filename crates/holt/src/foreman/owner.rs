//! Owner actions use the same serialized project writes and merge checks as workers.
use super::{run, Foreman};
use crate::{
    git,
    records::{self, frontmatter},
    state::now,
};
use anyhow::{ensure, Context, Result};
use std::path::Path;
pub fn clean_main(repo: &Path) -> Result<()> {
    ensure!(
        git::git(repo, &["branch", "--show-current"])?.trim() == "main",
        "project must be on main"
    );
    ensure!(
        git::git(repo, &["status", "--porcelain"])?
            .trim()
            .is_empty(),
        "commit or stash owner changes first"
    );
    Ok(())
}
pub fn take(core: &Foreman, project: &str, id: &str, step: Option<u32>, owner: bool) -> Result<()> {
    let lock = core.repo_lock(project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    let repo = core.store()?.project_path(project)?;
    clean_main(&repo)?;
    let (path, item) = records::item::load(&repo)?
        .into_iter()
        .find(|(_, i)| i.id == id)
        .context("unknown item")?;
    let mut text = std::fs::read_to_string(&path)?;
    let mut found = false;
    for s in &item.steps {
        if step.map_or(true, |n| s.n == n) {
            found = true;
            text = frontmatter::set_step_field(
                &text,
                s.n,
                "owner",
                if owner { "true" } else { "false" },
            )?;
        }
    }
    ensure!(found, "no matching step");
    let runs: Vec<_> = core
        .store()?
        .runs(false)?
        .into_iter()
        .filter(|r| {
            !matches!(r.status.as_str(), "merged" | "cancelled")
                && r.project == project
                && r.item == id
                && step.map_or(true, |n| r.step == n)
        })
        .collect();
    for r in &runs {
        ensure!(
            !matches!(
                r.status.as_str(),
                "starting" | "running" | "checking" | "merging"
            ),
            "stop run {} before taking its step",
            r.id
        );
    }
    records::write_atomic(&path, &text)?;
    run::commit(
        &repo,
        &format!(
            "{} {id}",
            if owner {
                "Owner takes"
            } else {
                "Owner returns"
            }
        ),
        &[".factory"],
    )?;
    for r in runs {
        if owner {
            core.change(r.id, "cancelled", "owner took step")?;
        }
    }
    core.store()?
        .event(Some(project), if owner { "take" } else { "give" }, id)?;
    core.notify();
    Ok(())
}
pub fn note(core: &Foreman, project: &str, branch: &str, note: &str) -> Result<()> {
    let path = core
        .home
        .join("worktrees")
        .join(project)
        .join(branch.replace('/', "-"))
        .join(format!(".factory/work/{}.md", branch.replace('/', "-")));
    if path.exists() {
        let text = std::fs::read_to_string(&path)?;
        let text = frontmatter::set_field(&text, "updated", &now())?;
        records::write_atomic(&path, &format!("{text}\nOwner: {note}\n"))?;
    }
    Ok(())
}
