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

/// Owner review is available while a model review has not started; it never skips checks.
pub fn approve_review(core: &Foreman, id: i64, note: &str, expected_diff: &str) -> Result<()> {
    ensure!(!note.trim().is_empty(), "review note required");
    let parent = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == id)
        .context("run missing")?;
    let lock = core.repo_lock(&parent.project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    let repo = core.store()?.project_path(&parent.project)?;
    let diff = git::git(
        &repo,
        &[
            "diff",
            &format!(
                "main...{}",
                parent.branch.as_deref().context("branch missing")?
            ),
            "--",
            ".",
            ":!.factory",
        ],
    )?;
    ensure!(
        diff == expected_diff,
        "code diff changed since you opened the review"
    );
    let mut store = core.store()?;
    let runs = store.runs(false)?;
    ensure!(
        runs.iter()
            .any(|r| r.id == id && r.status == "waiting_review"),
        "build is not waiting for review"
    );
    let review = runs
        .iter()
        .find(|r| r.project == parent.project && r.item == parent.item && r.stage == "review")
        .context("review missing")?;
    ensure!(
        review.status == "queued",
        "model review already started; wait for it to finish"
    );
    store.change(review.id, "cancelled", "owner performed review")?;
    let question = store.ask(
        &parent.project,
        "review",
        Some(&parent.item),
        Some(parent.step),
        &serde_json::json!({"run":id,"diff":diff,"report":note,"owner":true}),
    )?;
    store.db.execute("UPDATE needs_you SET answer='approve',answered_at=?2,shown_at=coalesce(shown_at,?2) WHERE id=?1",rusqlite::params![question,now()])?;
    store.event(Some(&parent.project), "owner_review", note)?;
    store.change(id, "passed", "owner reviewed queued diff")?;
    drop(store);
    core.notify();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_approval_is_bound_to_the_opened_diff_and_cancels_only_a_queued_review() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git::git(&repo, &["init", "-b", "main"]).unwrap();
        std::fs::write(repo.join("code"), "before").unwrap();
        run::commit(&repo, "initial", &["."]).unwrap();
        git::git(&repo, &["switch", "-c", "change"]).unwrap();
        std::fs::write(repo.join("code"), "after").unwrap();
        run::commit(&repo, "code", &["."]).unwrap();
        git::git(&repo, &["switch", "main"]).unwrap();
        let core = Foreman::open(&dir.path().join("home")).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO project(name,path) VALUES('test',?1)",
                [repo.to_str().unwrap()],
            )
            .unwrap();
        let parent = core.store().unwrap().enqueue("test", "T-1", 1).unwrap();
        let review = core
            .store()
            .unwrap()
            .enqueue_stage("test", "T-1", "review")
            .unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET status='waiting_review',branch='change' WHERE id=?1",
                [parent],
            )
            .unwrap();
        let diff = git::git(&repo, &["diff", "main...change", "--", ".", ":!.factory"]).unwrap();
        assert!(approve_review(&core, parent, "reviewed", "stale diff").is_err());
        approve_review(&core, parent, "reviewed checks and implementation", &diff).unwrap();
        let runs = core.store().unwrap().runs(false).unwrap();
        assert_eq!(
            runs.iter().find(|r| r.id == parent).unwrap().status,
            "passed"
        );
        assert_eq!(
            runs.iter().find(|r| r.id == review).unwrap().status,
            "cancelled"
        );
        assert!(approve_review(&core, parent, "again", &diff).is_err());
    }
}
