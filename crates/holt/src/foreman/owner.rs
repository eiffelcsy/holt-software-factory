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
    let target = crate::config::target_branch(repo);
    ensure!(
        git::git(repo, &["branch", "--show-current"])?.trim() == target,
        "project must be on {target}"
    );
    ensure!(
        super::run::source_status(repo)?.trim().is_empty(),
        "commit or stash owner changes first"
    );
    Ok(())
}

/// Checks that the repo is on the target branch and `.factory/` itself has no uncommitted conflicts.
/// Used for `.factory/`-only metadata commits (`create_and_build`, `save_memory`, `plan`, etc.) so
/// untracked runtime files created while previewing the user's app (e.g. `data/ledger-db.json`) never
/// block Copilot or planning stages.
pub fn clean_factory_main(repo: &Path) -> Result<()> {
    let target = crate::config::target_branch(repo);
    ensure!(
        git::git(repo, &["branch", "--show-current"])?.trim() == target,
        "project must be on {target}"
    );
    let factory_dirty = git::git_env(
        repo,
        &[
            "-c",
            "core.excludesFile=/dev/null",
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--",
            ".factory",
        ],
        &[("GIT_OPTIONAL_LOCKS", "0")],
    )?;
    ensure!(
        factory_dirty.trim().is_empty(),
        "commit or stash uncommitted .factory changes first"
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
        if step.map_or(true, |n| s.n == n)
            && matches!(
                s.status,
                records::item::Status::Planned | records::item::Status::Building
            )
        {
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
                && step.map_or(true, |n| r.step == n || (owner && r.stage == "review"))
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
    for r in &runs {
        if let Some(pid) = r.pid {
            let token: Option<String> = core.store()?.db.query_row(
                "SELECT process_token FROM run WHERE id=?1",
                [r.id],
                |r| r.get(0),
            )?;
            ensure!(
                super::recovery::stop(pid, token.as_deref()),
                "inspect the previous worker before taking ownership"
            );
        }
    }
    // A cancelled owner-take run is historical; make the returned step ready again and
    // carry its worktree forward so scheduling cannot discard partial implementation.
    let mut returned = Vec::new();
    if !owner {
        let history = core.store()?.runs(false)?;
        for s in item.steps.iter().filter(|s| {
            step.map_or(true, |n| s.n == n)
                && matches!(
                    s.status,
                    records::item::Status::Planned | records::item::Status::Building
                )
        }) {
            if history.iter().any(|r| {
                r.project == project
                    && r.item == id
                    && r.step == s.n
                    && r.stage == "build"
                    && !matches!(r.status.as_str(), "cancelled" | "merged")
            }) {
                continue;
            }
            text = frontmatter::set_step_field(&text, s.n, "status", "planned")?;
            let previous = history.iter().find(|r| {
                r.project == project
                    && r.item == id
                    && r.step == s.n
                    && r.stage == "build"
                    && r.status == "cancelled"
                    && r.branch.is_some()
            });
            returned.push((s.n, previous.and_then(|r| r.branch.clone())));
        }
        if !returned.is_empty()
            && item
                .steps
                .iter()
                .filter(|s| !returned.iter().any(|(n, _)| *n == s.n))
                .all(|s| s.status != records::item::Status::Building)
        {
            text = frontmatter::set_field(&text, "status", "planned")?;
        }
    }
    records::write_atomic(&path, &text)?;
    crate::views::run(&repo, false)?;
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
    for (step, branch) in returned {
        let run = core.store()?.enqueue(project, id, step)?;
        if let Some(branch) = branch {
            core.store()?.db.execute(
                "UPDATE run SET branch=?2 WHERE id=?1",
                rusqlite::params![run, branch],
            )?;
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
        note_at(&path, note)?;
    }
    Ok(())
}
fn note_at(path: &Path, note: &str) -> Result<()> {
    let text = std::fs::read_to_string(path)?;
    let text = frontmatter::set_field(&text, "updated", &now())?;
    records::write_atomic(path, &format!("{text}\nOwner: {note}\n"))?;
    Ok(())
}
/// Record an owner note on a branch's work log in the main checkout, creating the log if needed.
pub fn note_in(repo: &Path, branch: &str, note: &str, item: &str, step: u32) -> Result<()> {
    let path = repo.join(format!(".factory/work/{}.md", branch.replace('/', "-")));
    if !path.exists() {
        records::write_atomic(
            &path,
            &format!(
                "---\nitem: {item}\nstep: {step}\nagent: owner\nupdated: {}\n---\n",
                now()
            ),
        )?;
    }
    note_at(&path, note)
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

/// Stop any live worker, record the owner note on the branch, and hand the run back to
/// the scheduler as an owner-started retry. `retry_note` replaces the `Retry note:` the
/// requeued worker sees; `None` keeps any stored failure detail.
pub(crate) fn requeue(
    core: &Foreman,
    run_id: i64,
    note: &str,
    detail: &str,
    retry_note: Option<&str>,
) -> Result<()> {
    let run = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == run_id)
        .context("run missing")?;
    ensure!(
        run.status != "merged",
        "run #{run_id} is already merged — start a tweak or new step instead of retrying it"
    );
    // Drop the store mutex guard immediately after resolving the project path to avoid re-entrant deadlock.
    let repo_opt = core.store()?.project_path(&run.project).ok();
    // Validate the referenced item still exists when the project has loaded item records.
    if !run.item.is_empty() && !run.item.starts_with('@') {
        if let Some(repo) = &repo_opt {
            if let Ok(items) = records::item::load(repo) {
                if !items.is_empty() {
                    ensure!(
                        items.iter().any(|(_, it)| it.id == run.item),
                        "item `{}` referenced by run #{run_id} no longer exists (it may have been dropped or renumbered)",
                        run.item
                    );
                }
            }
        }
    }
    if let Some(pid) = run.pid {
        let token: Option<String> = core.store()?.db.query_row(
            "SELECT process_token FROM run WHERE id=?1",
            [run_id],
            |r| r.get(0),
        )?;
        ensure!(
            super::recovery::stop(pid, token.as_deref()),
            "previous worker is still alive and unverified"
        );
    }
    // If a prior worktree/branch was pruned or deleted, clear the stale branch reference instead of crashing.
    let mut clear_branch = false;
    if let Some(branch) = &run.branch {
        if let Some(repo) = &repo_opt {
            let branch_exists = git::git(repo, &["rev-parse", "--verify", branch]).is_ok();
            if branch_exists {
                if let Err(err) = self::note(core, &run.project, branch, note) {
                    let _ = core.store()?.event(
                        Some(&run.project),
                        "requeue_note_skipped",
                        &format!("run #{run_id}: {err}"),
                    );
                }
            } else {
                clear_branch = true;
                let _ = core.store()?.event(
                    Some(&run.project),
                    "requeue_stale_branch_cleared",
                    &format!("run #{run_id}: cleared missing branch {branch}"),
                );
            }
        }
    }
    let store = core.store()?;
    if clear_branch {
        store
            .db
            .execute("UPDATE run SET branch=NULL WHERE id=?1", [run_id])?;
    }
    match retry_note {
        Some(retry_note) => store.db.execute(
            "UPDATE run SET tries=0,pid=NULL,process_token=NULL,retry_note=?2 WHERE id=?1",
            rusqlite::params![run_id, retry_note],
        )?,
        None => store.db.execute(
            "UPDATE run SET tries=0,pid=NULL,process_token=NULL WHERE id=?1",
            [run_id],
        )?,
    };
    drop(store);
    // Allow restarting cancelled runs cleanly, guarding against the unique active_step index.
    if run.status == "cancelled" {
        let existing: Option<i64> = core
            .store()?
            .db
            .query_row(
                "SELECT id FROM run WHERE project=?1 AND item=?2 AND step=?3 AND id!=?4 AND status NOT IN ('merged','cancelled','needs_owner') LIMIT 1",
                rusqlite::params![run.project, run.item, run.step, run_id],
                |r| r.get(0),
            )
            .ok();
        ensure!(
            existing.is_none(),
            "run #{} is already active for {}/step {}; stop or wait for it instead of restarting #{run_id}",
            existing.unwrap_or(0),
            run.item,
            run.step
        );
        core.store()?
            .db
            .execute("UPDATE run SET status='queued' WHERE id=?1", [run_id])?;
        core.store()?
            .event(Some(&run.project), "requeued", detail)?;
    } else {
        core.change(run_id, "queued", detail)?;
    }
    core.store()?.owner_start(run_id)?;
    Ok(())
}

/// Persist adaptive retry budget bumps (`auto_bump_tokens`, `auto_bump_turns`, `auto_disable_thinking`,
/// optional `plan` escalation) into `~/.holt/requests/{run_id}.json`.
pub(crate) fn apply_retry_budget_bump(
    home: &Path,
    run_id: i64,
    bump_tokens: bool,
    bump_turns: bool,
    disable_thinking: bool,
    escalate_plan: bool,
) {
    let file = home.join("requests").join(format!("{run_id}.json"));
    let mut req: serde_json::Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    if bump_tokens {
        req["auto_bump_tokens"] = serde_json::json!(true);
    }
    if bump_turns {
        req["auto_bump_turns"] = serde_json::json!(true);
    }
    if disable_thinking {
        req["auto_disable_thinking"] = serde_json::json!(true);
    }
    if escalate_plan {
        req["route"] = serde_json::json!("plan");
    }
    let _ = records::write_atomic(&file, &req.to_string());
}

/// Resolves any stale open `needs_you` cards linked to `run_id` or `(project, item, step)` so
/// UI Next cards and Runs page never stay out of sync after a restart from UI, Copilot, or Command.
pub(crate) fn resolve_open_needs_for_run(
    core: &Foreman,
    project: &str,
    item: &str,
    step: u32,
    run_id: i64,
    answer: &str,
) {
    if let Ok(store) = core.store() {
        let ts = now();
        let _ = store.db.execute(
            "UPDATE needs_you SET answer=?1, answered_at=?2 WHERE project=?3 AND answered_at IS NULL AND kind IN ('failed','stalled','conflict') AND (json_extract(payload,'$.run')=?4 OR (item=?5 AND step=?6))",
            rusqlite::params![answer, ts, project, run_id, item, step],
        );
    }
}

/// Canonical, serialized, idempotent start/retry entrypoint shared by the UI, Project Copilot,
/// Command Chat, and Diagnose Auto-Fix. Never creates duplicate runs or throws UNIQUE constraint
/// conflicts when two callers restart the same feature/step.
pub(crate) fn restart_or_start_run(
    core: &Foreman,
    run_id: i64,
    note: &str,
    detail: &str,
    retry_note: Option<&str>,
    auto_bump: bool,
) -> Result<i64> {
    let target = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == run_id)
        .context("run missing")?;
    let lock = core.repo_lock(&target.project)?;
    let _guard = lock
        .lock()
        .map_err(|_| anyhow::anyhow!("repo lock poisoned"))?;

    // Re-read inside the project lock so concurrent UI + Copilot calls serialize cleanly.
    let run = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == run_id)
        .context("run missing")?;

    // 1. Already active: adopt idempotently without creating a duplicate or erroring.
    if matches!(
        run.status.as_str(),
        "starting" | "running" | "checking" | "passed" | "merging"
    ) {
        resolve_open_needs_for_run(core, &run.project, &run.item, run.step, run_id, "retry");
        core.notify();
        return Ok(run_id);
    }

    // 2. Already queued: just mark owner-started, clear stale needs, and wake scheduler.
    if run.status == "queued" {
        if let Some(rn) = retry_note.filter(|s| !s.trim().is_empty()) {
            let _ = core.store()?.db.execute(
                "UPDATE run SET retry_note=?2 WHERE id=?1",
                rusqlite::params![run_id, rn],
            );
        }
        core.store()?.owner_start(run_id)?;
        let _ = core.store()?.db.execute(
            "UPDATE run SET summary='Starting now (owner override)' WHERE id=?1",
            [run_id],
        );
        resolve_open_needs_for_run(core, &run.project, &run.item, run.step, run_id, "retry");
        core.notify();
        return Ok(run_id);
    }

    // 3. Another active run already exists for the same (project, item, step) — adopt it instead of conflicting!
    let existing_active: Option<(i64, String)> = core
        .store()?
        .db
        .query_row(
            "SELECT id, status FROM run WHERE project=?1 AND item=?2 AND step=?3 AND id!=?4 AND status NOT IN ('merged','cancelled','needs_owner','failed') ORDER BY id DESC LIMIT 1",
            rusqlite::params![run.project, run.item, run.step, run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    if let Some((active_id, active_status)) = existing_active {
        if active_status == "queued" {
            let _ = core.store()?.owner_start(active_id);
        }
        resolve_open_needs_for_run(core, &run.project, &run.item, run.step, run_id, "retry");
        resolve_open_needs_for_run(core, &run.project, &run.item, run.step, active_id, "retry");
        core.notify();
        return Ok(active_id);
    }

    // 4. Auto-detect budget exhaustion on retries so we don't repeat the exact same failure wall.
    let combined_err = format!(
        "{} {}",
        run.summary.as_deref().unwrap_or(""),
        retry_note.unwrap_or("")
    )
    .to_ascii_lowercase();
    let hit_tokens = combined_err.contains("token limit")
        || combined_err.contains("truncated")
        || combined_err.contains("mid-thought");
    let hit_turns =
        combined_err.contains("turn limit") || combined_err.contains("ran out of turns");
    if auto_bump || hit_tokens || hit_turns {
        apply_retry_budget_bump(
            &core.home,
            run_id,
            auto_bump || hit_tokens,
            auto_bump || hit_turns,
            hit_tokens,
            false,
        );
    }

    let enriched_note = match retry_note {
        Some(rn) if !rn.trim().is_empty() => Some(rn.to_string()),
        _ if hit_tokens => Some(
            "Previous attempt hit the output/thinking token limit. Holt automatically raised max output tokens and reduced thinking overhead — keep reasoning concise and emit direct tool edits immediately."
                .into(),
        ),
        _ if hit_turns => Some(
            "Previous attempt ran out of turns. Holt automatically extended your turn budget — pick up directly from the remaining changes and avoid redundant file reads."
                .into(),
        ),
        _ => None,
    };

    // Clear any stale sibling row stuck in transitional `failed` state so `active_step` cannot conflict.
    let _ = core.store()?.db.execute(
        "UPDATE run SET status='cancelled', ended=?4, pid=NULL, process_token=NULL WHERE project=?1 AND item=?2 AND step=?3 AND id!=?5 AND status='failed'",
        rusqlite::params![run.project, run.item, run.step, now(), run_id],
    );

    requeue(core, run_id, note, detail, enriched_note.as_deref())?;
    resolve_open_needs_for_run(core, &run.project, &run.item, run.step, run_id, "retry");
    core.notify();
    Ok(run_id)
}

/// Send line comments back to the worker: cancel the queued review and requeue the build.
pub fn request_changes(core: &Foreman, id: i64, note: &str, expected_diff: &str) -> Result<()> {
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
    let branch = parent.branch.as_deref().context("branch missing")?;
    let diff = git::git(
        &repo,
        &["diff", &format!("main...{branch}"), "--", ".", ":!.factory"],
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
    store.change(review.id, "cancelled", "owner requested changes")?;
    store.event(Some(&parent.project), "owner_review", note)?;
    drop(store);
    requeue(core, id, note, note, None)?;
    core.notify();
    Ok(())
}

/// A failed answer or split supersedes the auto-queued diagnosis so it cannot block the next stage.
pub(crate) fn cancel_queued_diagnoses(
    core: &Foreman,
    project: &str,
    item: Option<&str>,
) -> Result<()> {
    let Some(item) = item else {
        return Ok(());
    };
    let ids: Vec<i64> = core
        .store()?
        .runs(false)?
        .into_iter()
        .filter(|r| {
            r.project == project
                && r.item == item
                && r.stage == "diagnose"
                && matches!(r.status.as_str(), "queued" | "interrupted")
        })
        .map(|r| r.id)
        .collect();
    for id in ids {
        core.change(id, "cancelled", "failed need answered")?;
    }
    Ok(())
}

/// Replan only the failed step; completed work and the item's outcomes remain authoritative.
pub fn split(core: &Foreman, project: &str, id: &str, step: u32) -> Result<i64> {
    let lock = core.repo_lock(project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    let repo = core.store()?.project_path(project)?;
    clean_main(&repo)?;
    let runs = core.store()?.runs(false)?;
    let failed = runs
        .iter()
        .find(|r| {
            r.project == project
                && r.item == id
                && r.step == step
                && r.stage == "build"
                && r.status == "needs_owner"
        })
        .context("only a failed build step can be split")?;
    ensure!(
        !runs.iter().any(|r| r.project == project
            && r.item == id
            && (r.step > step
                || matches!(
                    r.status.as_str(),
                    "running" | "starting" | "checking" | "merging"
                ))),
        "later steps or workers already have history; resolve them first"
    );
    let (path, item) = records::item::load(&repo)?
        .into_iter()
        .find(|(_, i)| i.id == id)
        .context("item missing")?;
    ensure!(item.steps.iter().any(|s| s.n == step), "step missing");
    let text =
        frontmatter::set_step_field(&std::fs::read_to_string(&path)?, step, "owner", "true")?;
    records::write_atomic(&path, &text)?;
    run::commit(
        &repo,
        &format!("Request smaller steps for {id}/{step}"),
        &[".factory"],
    )?;
    core.change(
        failed.id,
        "cancelled",
        "replaced by an owner-requested split",
    )?;
    cancel_queued_diagnoses(core, project, Some(id))?;
    let stage = super::stage::enqueue_owner(
        core,
        project,
        id,
        "plan",
        &serde_json::json!({"split_step":step,"failed_run":failed.id,"instruction":"Replace ONLY this failed step with two to ten strictly smaller steps. Preserve the original item's outcomes, completed steps, and later steps. Return the normal plan JSON; n values are local to the replacement."}),
    )?;
    core.store()?
        .event(Some(project), "split_requested", &format!("{id}/{step}"))?;
    core.store()?.db.execute("UPDATE needs_you SET answer='split',answered_at=?4 WHERE project=?1 AND item=?2 AND step=?3 AND kind='failed' AND answered_at IS NULL",rusqlite::params![project,id,step,now()])?;
    core.notify();
    Ok(stage)
}

/// Import a committed owner branch into an isolated worktree and the normal checked merge queue.
pub fn submit(
    core: &std::sync::Arc<Foreman>,
    project: &str,
    item_id: &str,
    step: u32,
    source: &str,
) -> Result<i64> {
    let lock = core.repo_lock(project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    let repo = core.store()?.project_path(project)?;
    clean_main(&repo)?;
    ensure!(source != "main", "choose the owner branch");
    git::git(&repo, &["check-ref-format", "--branch", source])?;
    let source_head = git::git(
        &repo,
        &["rev-parse", "--verify", &format!("refs/heads/{source}")],
    )?;
    ensure!(
        git::git(
            &repo,
            &["merge-base", "--is-ancestor", source_head.trim(), "main"]
        )
        .is_err(),
        "branch has no unmerged work"
    );
    let (path, item) = records::item::load(&repo)?
        .into_iter()
        .find(|(_, i)| i.id == item_id)
        .context("item missing")?;
    let target = item
        .steps
        .iter()
        .find(|s| s.n == step)
        .context("step missing")?;
    ensure!(
        target.owner
            && matches!(
                target.status,
                records::item::Status::Planned | records::item::Status::Building
            ),
        "take ownership of an unfinished step first"
    );
    ensure!(
        item.steps.iter().filter(|s| s.n < step).all(|s| matches!(
            s.status,
            records::item::Status::Built | records::item::Status::Shipped
        )),
        "finish earlier steps first"
    );
    let runs = core.store()?.runs(false)?;
    ensure!(
        !runs.iter().any(|r| r.project == project
            && r.item == item_id
            && r.step == step
            && !matches!(r.status.as_str(), "cancelled" | "needs_owner" | "merged")),
        "stop or resolve the existing step run first"
    );
    for r in runs.iter().filter(|r| {
        r.project == project && r.item == item_id && r.step == step && r.status == "needs_owner"
    }) {
        core.change(r.id, "cancelled", "replaced by owner submission")?;
        core.store()?.db.execute("UPDATE needs_you SET answer='replaced',answered_at=?2 WHERE kind='failed' AND answered_at IS NULL AND json_extract(payload,'$.run')=?1",rusqlite::params![r.id,crate::state::now()])?;
    }
    cancel_queued_diagnoses(core, project, Some(item_id))?;
    let text = frontmatter::set_field(&std::fs::read_to_string(&path)?, "status", "building")?;
    records::write_atomic(
        &path,
        &frontmatter::set_step_field(&text, step, "status", "building")?,
    )?;
    crate::views::run(&repo, false)?;
    run::commit(
        &repo,
        &format!("Verify owner work {item_id}/{step}"),
        &[".factory"],
    )?;
    let id = core.store()?.enqueue(project, item_id, step)?;
    let branch = format!("owner/{item_id}-{step}-{id}");
    start_owner_verification(
        core,
        id,
        project,
        item_id,
        step,
        source,
        source_head.trim(),
        &branch,
        &repo,
    )
}

#[allow(clippy::too_many_arguments)]
fn start_owner_verification(
    core: &std::sync::Arc<Foreman>,
    id: i64,
    project: &str,
    item_id: &str,
    step: u32,
    source: &str,
    source_head: &str,
    branch: &str,
    repo: &Path,
) -> Result<i64> {
    let worktree = core
        .home
        .join("worktrees")
        .join(project)
        .join(branch.replace('/', "-"));
    std::fs::create_dir_all(worktree.parent().context("worktree parent")?)?;
    core.store()?.db.execute(
        "UPDATE run SET status='checking',branch=?2,agent='owner' WHERE id=?1",
        rusqlite::params![id, branch],
    )?;
    let background = core.clone();
    let project_owned = project.to_string();
    let item_owned = item_id.to_string();
    let source_owned = source.to_string();
    let branch_owned = branch.to_string();
    let head_owned = source_head.to_string();
    let repo_owned = repo.to_path_buf();
    std::thread::spawn(move || {
        let _ = verify_submission(
            &background,
            id,
            &project_owned,
            &item_owned,
            step,
            &source_owned,
            &head_owned,
            &repo_owned,
            &branch_owned,
            &worktree,
        );
    });
    core.notify();
    Ok(id)
}

/// Revert one merged step through the owner-submission queue, then reopen it for scheduling.
pub fn undo(core: &std::sync::Arc<Foreman>, run_id: i64, reason: &str) -> Result<i64> {
    ensure!(!reason.trim().is_empty(), "undo needs a reason");
    let project = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == run_id)
        .context("run missing")?
        .project;
    let lock = core.repo_lock(&project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    let repo = core.store()?.project_path(&project)?;
    clean_main(&repo)?;
    let r = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == run_id)
        .context("run missing")?;
    ensure!(
        r.stage == "build" && r.status == "merged",
        "only a merged build run can be undone"
    );
    ensure!(
        !r.branch
            .as_deref()
            .is_some_and(|b| b.starts_with("owner/undo-")),
        "an undo run cannot be undone"
    );
    let (_, item) = records::item::load(&repo)?
        .into_iter()
        .find(|(_, i)| i.id == r.item)
        .context("item missing")?;
    ensure!(
        item.status != records::item::Status::Shipped,
        "a shipped item cannot be undone"
    );
    let step = item
        .steps
        .iter()
        .find(|s| s.n == r.step)
        .context("step missing")?
        .clone();
    // Undo is only meaningful while this run is still what built the step. Once it is undone,
    // another run is in flight, or a newer run has merged, the old range is no longer the tip.
    ensure!(
        step.status == records::item::Status::Built,
        "only a built step can be undone"
    );
    let step_runs: Vec<_> = core
        .store()?
        .runs(false)?
        .into_iter()
        .filter(|other| other.project == r.project && other.item == r.item && other.step == r.step)
        .collect();
    let replaced_undo = |other: &crate::state::Run| {
        other.status == "needs_owner"
            && other
                .branch
                .as_deref()
                .is_some_and(|b| b.starts_with("owner/undo-"))
    };
    ensure!(
        step_runs.iter().all(|other| {
            matches!(other.status.as_str(), "cancelled" | "merged") || replaced_undo(other)
        }),
        "another run for this step is still active"
    );
    ensure!(
        !step_runs
            .iter()
            .any(|other| other.id > run_id && other.status == "merged"),
        "a newer run of this step has already merged"
    );
    let (merge_base, merge_head): (Option<String>, Option<String>) = core.store()?.db.query_row(
        "SELECT merge_base,merge_head FROM run WHERE id=?1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let merge_base = merge_base.context("merged before undo was recorded; revert by hand")?;
    let merge_head = merge_head.context("merged before undo was recorded; revert by hand")?;
    // A prior undo whose own checks failed blocks nothing once its cause is fixed: replace it.
    for other in &step_runs {
        if replaced_undo(other) {
            core.change(other.id, "cancelled", "replaced by a new undo")?;
            core.store()?.db.execute(
                "UPDATE needs_you SET answer='retry',answered_at=?2 WHERE kind='failed' AND answered_at IS NULL AND json_extract(payload,'$.run')=?1",
                rusqlite::params![other.id, now()],
            )?;
        }
    }
    let id = core.store()?.enqueue_checking(&project, &r.item, r.step)?;
    let branch = format!("owner/undo-{run_id}-{id}");
    let prep = core
        .home
        .join("worktrees")
        .join(&project)
        .join(format!("undo-{id}-prep"));
    let prep_path = prep.to_str().context("undo worktree path")?.to_string();
    // Any failure after the run exists must leave no run, branch or prep worktree behind.
    let cleanup = |delete_run: bool| {
        let _ = git::git(&repo, &["worktree", "remove", "--force", &prep_path]);
        let _ = git::git(&repo, &["branch", "-D", &branch]);
        if delete_run {
            if let Ok(store) = core.store() {
                let _ = store.db.execute("DELETE FROM run WHERE id=?1", [id]);
            }
        }
    };
    let prepared = (|| -> Result<bool> {
        std::fs::create_dir_all(prep.parent().context("undo worktree parent")?)?;
        git::git(
            &repo,
            &["worktree", "add", "-b", &branch, &prep_path, "main"],
        )?;
        let main_head = git::git(&prep, &["rev-parse", "HEAD"])?;
        // Match the merged records first so the revert only decides on code, not logs finish already removed.
        git::git(&prep, &["checkout", &merge_head, "--", ".factory"])?;
        git::git(&prep, &["add", "--", ".factory"])?;
        if !git::git(&prep, &["diff", "--cached", "--name-only"])?
            .trim()
            .is_empty()
        {
            git::git(
                &prep,
                &[
                    "-c",
                    "user.name=Holt",
                    "-c",
                    "user.email=holt@localhost",
                    "commit",
                    "-q",
                    "-m",
                    "Prepare undo",
                ],
            )?;
        }
        let reverted = git::git(
            &prep,
            &[
                "revert",
                "--no-commit",
                &format!("{merge_base}..{merge_head}"),
            ],
        );
        if reverted.is_err() {
            let files: Vec<String> = git::git(&prep, &["diff", "--name-only", "--diff-filter=U"])
                .unwrap_or_default()
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(String::from)
                .collect();
            let _ = git::git(&prep, &["revert", "--abort"]);
            cleanup(false);
            let report = format!(
                "Undo of run {run_id} conflicts with later changes in {}; main is unchanged.",
                if files.is_empty() {
                    "the step's files".to_string()
                } else {
                    files.join(", ")
                }
            );
            core.change(id, "cancelled", &report)?;
            core.store()?
                .event(Some(&project), "undo_conflict", &report)?;
            let need = core.store()?.ask(
                &project,
                "health",
                Some(&r.item),
                Some(r.step),
                &serde_json::json!({"title":"Undo conflicts with later changes","run":id,"original":run_id,"undo":id,"owner":true,"files":files,"report":report}),
            )?;
            core.store()?.db.execute(
                "UPDATE needs_you SET shown_at=coalesce(shown_at,?2) WHERE id=?1",
                rusqlite::params![need, now()],
            )?;
            core.notify();
            return Ok(true);
        }
        // Keep only the code revert: records keep their current main state and the prep commit disappears.
        git::git(&prep, &["reset", "--soft", main_head.trim()])?;
        let _ = git::git(&prep, &["reset", "-q", "HEAD", "--", ".factory"]);
        let _ = git::git(&prep, &["checkout", "HEAD", "--", ".factory"]);
        let _ = git::git(&prep, &["clean", "-fdq", "--", ".factory"]);
        git::git(&prep, &["add", "-A"])?;
        ensure!(
            !git::git(&prep, &["diff", "--cached", "--name-only"])?
                .trim()
                .is_empty(),
            "the step changed only records; nothing to revert"
        );
        let subject = format!("Revert \"{}/{}: {}\"", r.item, r.step, step.title);
        git::git(
            &prep,
            &[
                "-c",
                "user.name=Holt",
                "-c",
                "user.email=holt@localhost",
                "commit",
                "-m",
                &subject,
                "-m",
                reason,
            ],
        )?;
        Ok(false)
    })();
    match prepared {
        Ok(true) => Ok(id),
        Ok(false) => {
            let started = (|| -> Result<i64> {
                git::git(&repo, &["worktree", "remove", "--force", &prep_path])?;
                let source_head = git::git(&repo, &["rev-parse", &branch])?;
                start_owner_verification(
                    core,
                    id,
                    &project,
                    &r.item,
                    r.step,
                    &branch,
                    source_head.trim(),
                    &branch,
                    &repo,
                )
            })();
            if started.is_err() {
                cleanup(true);
            }
            started
        }
        Err(error) => {
            cleanup(true);
            Err(error)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_submission(
    core: &std::sync::Arc<Foreman>,
    id: i64,
    project: &str,
    item_id: &str,
    step: u32,
    source: &str,
    source_head: &str,
    repo: &Path,
    branch: &str,
    worktree: &Path,
) -> Result<i64> {
    let lock = core.repo_lock(project)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    let ensure_checking = || -> Result<()> {
        let status: String =
            core.store()?
                .db
                .query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))?;
        ensure!(status == "checking", "owner verification stopped");
        Ok(())
    };
    let outcome = (|| -> Result<()> {
        ensure_checking()?;
        let path = worktree.to_str().context("worktree path")?;
        if git::git(
            repo,
            &["show-ref", "--verify", &format!("refs/heads/{branch}")],
        )
        .is_ok()
        {
            git::git(repo, &["worktree", "add", path, branch])?;
        } else {
            git::git(repo, &["worktree", "add", "-b", branch, path, source_head])?;
        }
        ensure_checking()?;
        if git::git(
            worktree,
            &[
                "-c",
                "user.name=Holt",
                "-c",
                "user.email=holt@localhost",
                "rebase",
                "main",
            ],
        )
        .is_err()
        {
            let _ = git::git(worktree, &["rebase", "--abort"]);
            anyhow::bail!("resolve owner branch conflicts before resubmitting");
        }
        let machine = crate::config::MachineConfig::load(&core.home)?;
        let config = crate::config::ProjectConfig::load(repo)?;
        let resources = super::resource::locks(&machine, &config, &["build", "quick", "standard"])
            .context("required runner or device unavailable")?;
        ensure!(
            core.store()?.claim(id, &resources)?,
            "a required device is in use; resubmit later"
        );
        run::check_for(worktree, "quick", core, id)?;
        let checks = run::check_for(worktree, "standard", core, id)?;
        let dir = git::git(worktree, &["rev-parse", "--absolute-git-dir"])?;
        records::write_atomic(&Path::new(dir.trim()).join("holt-checks.txt"), &checks)?;
        let diff = git::git(
            repo,
            &["diff", &format!("main...{branch}"), "--", ".", ":!.factory"],
        )?;
        let config = crate::config::ProjectConfig::load(repo)?;
        let findings = crate::check::irreversible::detect(repo, "main", branch, &config)?;
        let mut store = core.store()?;
        let status: String =
            store
                .db
                .query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))?;
        ensure!(status == "checking", "owner verification stopped");
        for kind in ["review", "irreversible"] {
            let q=store.ask(project,kind,Some(item_id),Some(step),&serde_json::json!({"run":id,"diff":diff,"findings":findings,"owner":true,"report":format!("Owner submits {source} at {source_head}")}))?;
            let answer = if kind == "review" {
                "approve".to_string()
            } else {
                serde_json::json!({"approved":findings.iter().map(|f|&f.fingerprint).collect::<Vec<_>>()} ).to_string()
            };
            store.db.execute(
                "UPDATE needs_you SET answer=?2,answered_at=?3 WHERE id=?1",
                rusqlite::params![q, answer, now()],
            )?;
        }
        store.event(
            Some(project),
            "owner_submission",
            &format!("{source}: {source_head}"),
        )?;
        store.change(id, "passed", "owner branch verified")?;
        Ok(())
    })();
    if let Err(error) = outcome {
        run::fail(core, id, &format!("{error:#}"), 1)?;
        return Err(error);
    }
    core.notify();
    Ok(id)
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
    #[test]
    fn requeue_keeps_the_failure_note_and_a_redirect_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let retried = core.store().unwrap().enqueue("test", "T-1", 1).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET status='failed',retry_note='checks failed' WHERE id=?1",
                [retried],
            )
            .unwrap();
        requeue(&core, retried, "retry", "owner requested retry", None).unwrap();
        let run = core
            .store()
            .unwrap()
            .runs(false)
            .unwrap()
            .into_iter()
            .find(|r| r.id == retried)
            .unwrap();
        assert_eq!(run.status, "queued");
        assert_eq!(run.tries, 0);
        assert!(run.owner_started);
        let kept: Option<String> = core
            .store()
            .unwrap()
            .db
            .query_row("SELECT retry_note FROM run WHERE id=?1", [retried], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(kept.as_deref(), Some("checks failed"));

        let redirected = core.store().unwrap().enqueue("test", "T-2", 1).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET status='failed',retry_note='checks failed' WHERE id=?1",
                [redirected],
            )
            .unwrap();
        requeue(
            &core,
            redirected,
            "redirect note",
            "redirect note",
            Some("redirect note"),
        )
        .unwrap();
        let replaced: Option<String> = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT retry_note FROM run WHERE id=?1",
                [redirected],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(replaced.as_deref(), Some("redirect note"));
    }
    #[test]
    fn owner_request_changes_requeues_the_build_and_records_line_comments() {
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
        let work = core
            .home
            .join("worktrees/test/change/.factory/work/change.md");
        std::fs::create_dir_all(work.parent().unwrap()).unwrap();
        std::fs::write(&work, "---\nitem: T-1\nstep: 1\n---\n\nDone: started\n").unwrap();
        let diff = git::git(&repo, &["diff", "main...change", "--", ".", ":!.factory"]).unwrap();
        let note = "code:1 — keep the old value\ncode:2 (removed) — restore this line";

        let stale = request_changes(&core, parent, note, "stale diff").unwrap_err();
        assert!(stale
            .to_string()
            .contains("code diff changed since you opened the review"));
        let other = core.store().unwrap().enqueue("test", "T-2", 1).unwrap();
        core.store()
            .unwrap()
            .db
            .execute("UPDATE run SET branch='change' WHERE id=?1", [other])
            .unwrap();
        let not_waiting = request_changes(&core, other, note, &diff).unwrap_err();
        assert!(not_waiting.to_string().contains("not waiting for review"));
        let runs = core.store().unwrap().runs(false).unwrap();
        assert_eq!(
            runs.iter().find(|r| r.id == review).unwrap().status,
            "queued"
        );
        assert_eq!(
            runs.iter().find(|r| r.id == parent).unwrap().status,
            "waiting_review"
        );
        assert_eq!(
            runs.iter().find(|r| r.id == other).unwrap().status,
            "queued"
        );

        request_changes(&core, parent, note, &diff).unwrap();
        let runs = core.store().unwrap().runs(false).unwrap();
        let build = runs.iter().find(|r| r.id == parent).unwrap();
        assert_eq!(build.status, "queued");
        assert_eq!(build.tries, 0);
        assert!(build.owner_started);
        assert_eq!(
            runs.iter().find(|r| r.id == review).unwrap().status,
            "cancelled"
        );
        let text = std::fs::read_to_string(&work).unwrap();
        assert!(text.ends_with(&format!("Owner: {note}\n")));
        assert!(request_changes(&core, parent, note, &diff).is_err());
    }
    #[test]
    fn owner_submit_respects_stop_before_background_verification_advances() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git::git(&repo, &["init", "-b", "main"]).unwrap();
        std::fs::write(repo.join("code"), "before").unwrap();
        run::commit(&repo, "initial", &["."]).unwrap();
        git::git(&repo, &["switch", "-c", "owner-work"]).unwrap();
        std::fs::write(repo.join("code"), "after").unwrap();
        run::commit(&repo, "owner", &["."]).unwrap();
        let head = git::git(&repo, &["rev-parse", "HEAD"]).unwrap();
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
        let id = core.store().unwrap().enqueue("test", "T-1", 1).unwrap();
        let branch = format!("owner/T-1-1-{id}");
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET status='interrupted',branch=?2,agent='owner' WHERE id=?1",
                rusqlite::params![id, branch],
            )
            .unwrap();
        let worktree = dir.path().join("home/worktrees/test/owner-T-1-1");
        std::fs::create_dir_all(worktree.parent().unwrap()).unwrap();
        let err = verify_submission(
            &core,
            id,
            "test",
            "T-1",
            1,
            "owner-work",
            head.trim(),
            &repo,
            &branch,
            &worktree,
        )
        .unwrap_err();
        assert!(err.to_string().contains("owner verification stopped"));
        assert!(!worktree.exists());
        assert_eq!(
            core.store()
                .unwrap()
                .runs(false)
                .unwrap()
                .into_iter()
                .find(|r| r.id == id)
                .unwrap()
                .status,
            "interrupted"
        );
    }
}

#[cfg(test)]
mod clean_main_tests {
    #[test]
    fn finder_metadata_does_not_block_owner_or_review_checks() {
        let dir = tempfile::tempdir().unwrap();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["add", "."],
            vec![
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "--allow-empty",
                "-qm",
                "initial",
            ],
        ] {
            assert!(std::process::Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success());
        }
        std::fs::write(dir.path().join(".DS_Store"), "finder").unwrap();
        super::clean_main(dir.path()).unwrap();
        std::fs::write(dir.path().join("owner.txt"), "owner").unwrap();
        assert!(super::clean_main(dir.path())
            .unwrap_err()
            .to_string()
            .contains("commit or stash"));
    }
}
