//! Serialize local fast-forwards and repeat irreversible checks on the rebased branch.
use super::{run, Foreman};
use crate::{
    check::{
        irreversible,
        risk::{Class, Risk},
    },
    config::ProjectConfig,
    git,
    records::{self, frontmatter, item::Status},
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use std::path::PathBuf;
pub fn merge(core: &Foreman, id: i64) -> Result<()> {
    let r = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == id)
        .context("run missing")?;
    let repo = core.store()?.project_path(&r.project)?;
    let branch = r.branch.context("run has no branch")?;
    let lock = core.repo_lock(&r.project)?;
    let _guard = lock
        .lock()
        .map_err(|_| anyhow::anyhow!("repo lock poisoned"))?;
    ensure!(
        git::git(&repo, &["status", "--porcelain"])?
            .trim()
            .is_empty(),
        "owner changes on main; cannot merge"
    );
    ensure!(
        git::git(&repo, &["branch", "--show-current"])?.trim() == "main",
        "main checkout required"
    );
    let worktree = core
        .home
        .join("worktrees")
        .join(&r.project)
        .join(branch.replace('/', "-"));
    if git::git(&worktree, &["rebase", "main"]).is_err() {
        let _ = git::git(&worktree, &["rebase", "--abort"]);
        anyhow::bail!("rebase conflict; resolve conflict with main on {branch}");
    }
    let config = ProjectConfig::load(&repo)?;
    let findings = irreversible::detect(&repo, "main", &branch, &config)?;
    let changed = git::git(&repo, &["diff", "--name-only", &format!("main...{branch}")])?;
    let changed: Vec<_> = changed.lines().map(String::from).collect();
    let risk = Risk::new(&config.risk)?.classify(&changed);
    let mut missing = Vec::new();
    for finding in findings {
        let approved:i64=core.store()?.db.query_row("SELECT count(*) FROM needs_you WHERE project=?1 AND item=?2 AND step=?3 AND kind='irreversible' AND answer LIKE ?4",params![r.project,r.item,r.step,format!("%{}%",finding.fingerprint)],|r|r.get(0))?;
        if approved == 0 {
            missing.push(finding);
        }
    }
    let guarded_approval:i64=core.store()?.db.query_row("SELECT count(*) FROM needs_you WHERE project=?1 AND item=?2 AND step=?3 AND kind='review' AND answer='approve'",params![r.project,r.item,r.step],|r|r.get(0))?;
    if !missing.is_empty() || (risk.class == Class::Guarded && guarded_approval == 0) {
        let kind = if missing.is_empty() {
            "review"
        } else {
            "irreversible"
        };
        core.store()?.ask(&r.project,kind,Some(&r.item),Some(r.step),&serde_json::json!({"run":id,"findings":missing,"risk":risk.class,"files":risk.files,"branch":branch}))?;
        core.change(id, "waiting_owner", "merge requires owner approval")?;
        return Ok(());
    }
    let log = format!(".factory/work/{}.md", branch.replace('/', "-"));
    if worktree.join(&log).exists() {
        let text = std::fs::read_to_string(worktree.join(&log))?;
        let text = frontmatter::set_field(&text, "updated", &crate::state::now())?;
        records::write_atomic(&worktree.join(&log), &text)?;
        run::commit(&worktree, "Refresh work log after rebase", &[&log])?;
    }
    run::check(&worktree, "standard")?;
    core.change(id, "merging", "rebased branch verified")?;
    git::git(&repo, &["merge", "--ff-only", &branch])?;
    let (path, item) = records::item::load(&repo)?
        .into_iter()
        .find(|(_, i)| i.id == r.item)
        .context("item missing")?;
    let text =
        frontmatter::set_step_field(&std::fs::read_to_string(&path)?, r.step, "status", "built")?;
    let text = if item
        .steps
        .iter()
        .all(|s| s.n == r.step || matches!(s.status, Status::Built | Status::Shipped))
    {
        frontmatter::set_field(&text, "status", "built")?
    } else {
        text
    };
    records::write_atomic(&path, &text)?;
    if repo.join(&log).exists() {
        std::fs::remove_file(repo.join(&log))?;
    }
    crate::views::run(&repo, false)?;
    run::commit(
        &repo,
        &format!("Finish {}/{}", r.item, r.step),
        &[".factory"],
    )?;
    core.change(id, "merged", "local fast-forward complete")?;
    let reports = super::report::item(&repo, &r.item)?;
    let out: PathBuf = core
        .home
        .join("reports")
        .join(&r.project)
        .join(format!("{}.md", r.item));
    records::write_atomic(&out, &reports)?;
    core.store()?.ask(
        &r.project,
        "release",
        Some(&r.item),
        None,
        &serde_json::json!({"item":r.item,"report":reports}),
    )?;
    Ok(())
}
