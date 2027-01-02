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
    let branch = r.branch.clone().context("run has no branch")?;
    let lock = core.repo_lock(&r.project)?;
    let _guard = lock
        .lock()
        .map_err(|_| anyhow::anyhow!("repo lock poisoned"))?;
    let current = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|run| run.id == id)
        .context("run missing")?;
    if current.status != "passed" {
        return Ok(());
    }
    let merged_head: Option<String> =
        core.store()?
            .db
            .query_row("SELECT merge_head FROM run WHERE id=?1", [id], |r| r.get(0))?;
    let target = crate::config::target_branch(&repo);
    if merged_head.as_deref().is_some_and(|head| {
        git::git(&repo, &["merge-base", "--is-ancestor", head, &target]).is_ok()
    }) {
        return finish(core, &r, &repo, &branch, None);
    }
    // The owner's checkout is theirs: wait for it instead of failing verified work.
    if !super::run::source_status(&repo)?.trim().is_empty()
        || git::git(&repo, &["branch", "--show-current"])?.trim() != target
    {
        return core.waiting(
            id,
            &format!("Waiting for the project checkout to be clean and on {target}"),
        );
    }
    let machine = crate::config::MachineConfig::load(&core.home)?;
    let config = ProjectConfig::load(&repo)?;
    let Some(mut resources) = super::resource::locks(&machine, &config, &["build", "standard"])
    else {
        return Ok(());
    };
    resources.push(format!("merge:{}", r.project));
    if !core.store()?.claim(id, &resources)? {
        return Ok(());
    }
    let worktree = core
        .home
        .join("worktrees")
        .join(&r.project)
        .join(branch.replace('/', "-"));
    let head_before_rebase = git::git(&worktree, &["rev-parse", "HEAD"]).unwrap_or_default();
    if git::git(&worktree, &["rebase", &target]).is_err() {
        let files_raw =
            git::git(&worktree, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
        let files: Vec<String> = files_raw
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        let _ = git::git(&worktree, &["rebase", "--abort"]);
        let summary = if files.is_empty() {
            format!("rebase conflict with {target} on {branch}")
        } else {
            format!("rebase conflict with {target} in {}", files.join(", "))
        };
        core.change(id, "needs_owner", &summary)?;
        let _ = core.store()?.ask(
            &r.project,
            "conflict",
            Some(&r.item),
            Some(r.step),
            &serde_json::json!({
                "run": id,
                "branch": branch,
                "target": target,
                "files": files,
                "reason": format!(
                    "Merge conflict on {branch} against {target}{}. Rebase with a worker to resolve cleanly.",
                    if files.is_empty() { String::new() } else { format!(" ({})", files.join(", ")) }
                ),
            }),
        );
        super::notify_event(
            &core.home,
            "conflict",
            &format!("Holt · {} merge conflict", r.project),
            &format!("{} step {} conflicts with {target}.", r.item, r.step),
        );
        return Ok(());
    }
    let head_after_rebase = git::git(&worktree, &["rev-parse", "HEAD"]).unwrap_or_default();
    let rebased = head_before_rebase.trim() != head_after_rebase.trim();
    let config = ProjectConfig::load(&repo)?;
    let (item_path, item) = records::item::load(&repo)?
        .into_iter()
        .find(|(_, i)| i.id == r.item)
        .context("item missing")?;
    let _ = item_path;
    let effort = item
        .steps
        .iter()
        .find(|s| s.n == r.step)
        .context("step missing")?
        .effort;
    let stats = crate::check::size::measure(&worktree, &target, &branch)?;
    // Step size limits are advisory so working, verified builds aren't thrown away for rewrite loops.
    if let Err(warning) = crate::check::size::check(&stats, effort) {
        let _ = core.store()?.event(
            Some(&r.project),
            "size_warning",
            &format!("{}/{}: {warning}", r.item, r.step),
        );
    }
    let findings = irreversible::detect(&repo, &target, &branch, &config)?;
    let changed = git::git(
        &repo,
        &["diff", "--name-only", &format!("{target}...{branch}")],
    )?;
    let changed: Vec<_> = changed.lines().map(String::from).collect();
    let log = format!(".factory/work/{}.md", branch.replace('/', "-"));
    // Checks and rules come from `.factory`, which reviewers never see: a worker may change only its log.
    if r.agent.as_deref() != Some("owner") {
        if let Some(path) = changed
            .iter()
            .find(|p| p.starts_with(".factory/") && **p != log)
        {
            run::fail(
                core,
                id,
                &format!("workers may change only their work log under .factory, not {path}"),
                1,
            )?;
            return Ok(());
        }
    }
    let mut risk = Risk::new(&config.risk)?.classify(&changed);
    // Destructive-diff guard: flag large net file deletions (>=80 lines & >60% deleted) so
    // an agent can never silently wipe existing source files without review.
    if r.agent.as_deref() != Some("owner") {
        if let Ok(numstat) = git::git(
            &repo,
            &["diff", "--numstat", &format!("{target}...{branch}")],
        ) {
            let mut wiped = Vec::new();
            for line in numstat.lines() {
                let mut cols = line.split('\t');
                let (Some(add_s), Some(del_s), Some(fpath)) =
                    (cols.next(), cols.next(), cols.next())
                else {
                    continue;
                };
                if fpath.starts_with(".factory/")
                    || fpath.ends_with(".lock")
                    || fpath.ends_with("package-lock.json")
                {
                    continue;
                }
                let (Ok(added), Ok(deleted)) = (add_s.parse::<u64>(), del_s.parse::<u64>()) else {
                    continue;
                };
                if deleted >= 80 && deleted > added.saturating_mul(3) {
                    wiped.push(format!("{fpath} (-{deleted}/+{added})"));
                }
            }
            if !wiped.is_empty() {
                risk.class = Class::Guarded;
                let _ = core.store()?.event(
                    Some(&r.project),
                    "destructive_diff_warning",
                    &format!(
                        "{}/{}: large deletion escalated for review: {}",
                        r.item,
                        r.step,
                        wiped.join(", ")
                    ),
                );
            }
        }
    }
    if super::health::strict(core, &r.project)? {
        risk.class = Class::Guarded;
    }
    if !findings.is_empty()
        || matches!(
            config.route.get("review"),
            Some(crate::config::AgentRoute::ReviewPolicy { .. })
        )
    {
        risk.class = Class::Guarded;
    }
    let mut missing = Vec::new();
    for finding in findings {
        let approved:i64=core.store()?.db.query_row("SELECT count(*) FROM needs_you WHERE project=?1 AND item=?2 AND step=?3 AND kind='irreversible' AND answer LIKE ?4",params![r.project,r.item,r.step,format!("%{}%",finding.fingerprint)],|r|r.get(0))?;
        if approved == 0 {
            missing.push(finding);
        }
    }

    let review_diff = git::git(
        &repo,
        &["diff", &format!("main...{branch}"), "--", ".", ":!.factory"],
    )?;
    let guarded_approval:i64=core.store()?.db.query_row("SELECT count(*) FROM needs_you WHERE project=?1 AND item=?2 AND step=?3 AND kind='review' AND answer='approve' AND json_extract(payload,'$.diff')=?4",params![r.project,r.item,r.step,review_diff],|r|r.get(0))?;
    let strong_reviews:i64=core.store()?.db.query_row("SELECT count(DISTINCT mode) FROM review WHERE build_run=?1 AND risk='guarded' AND passed=1 AND diff=?2",params![id,review_diff],|r|r.get(0))?;
    if !missing.is_empty()
        || (risk.class == Class::Guarded && guarded_approval == 0 && strong_reviews < 2)
    {
        let kind = if missing.is_empty() {
            "review"
        } else {
            "irreversible"
        };
        core.store()?.ask(&r.project,kind,Some(&r.item),Some(r.step),&serde_json::json!({"run":id,"diff":review_diff,"findings":missing,"risk":risk.class,"files":risk.files,"branch":branch}))?;
        core.change(id, "waiting_owner", "merge requires owner approval")?;
        return Ok(());
    }
    if rebased {
        if worktree.join(&log).exists() {
            refresh_work_log(&worktree, &log)?;
        }
        run::check_for(&worktree, "standard", core, id)?;
    }
    let status: String =
        core.store()?
            .db
            .query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))?;
    ensure!(status == "passed", "verification stopped");
    let head = git::git(&repo, &["rev-parse", &branch])?;
    let base = git::git(&repo, &["rev-parse", &target])?;
    core.store()?.db.execute(
        "UPDATE run SET merge_head=?2,merge_base=?3 WHERE id=?1",
        params![id, head.trim(), base.trim()],
    )?;
    core.change(id, "merging", "rebased branch verified")?;
    if config.git.merge == "pr" {
        return super::host::submit(core, id, &repo, &branch, &config);
    }
    git::git(&repo, &["merge", "--ff-only", &branch])?;
    finish(core, &r, &repo, &branch, Some(&stats))
}
/// Re-stamp a step's work log and commit it on its branch.
pub(crate) fn refresh_work_log(worktree: &std::path::Path, log: &str) -> Result<()> {
    let file = worktree.join(log);
    if !file.exists() {
        return Ok(());
    }
    let text = std::fs::read_to_string(&file)?;
    let at = crate::state::now();
    let text = frontmatter::set_field(&text, "updated", &at)?;
    records::write_atomic(&file, &text)?;
    run::commit_at(worktree, "Refresh work log after rebase", &[log], &at)?;
    Ok(())
}
pub(super) fn finish(
    core: &Foreman,
    r: &crate::state::Run,
    repo: &std::path::Path,
    branch: &str,
    stats: Option<&crate::check::size::Stats>,
) -> Result<()> {
    let id = r.id;
    let undo = branch.starts_with("owner/undo-");
    let log = format!(".factory/work/{}.md", branch.replace('/', "-"));
    let (path, item) = records::item::load(repo)?
        .into_iter()
        .find(|(_, i)| i.id == r.item)
        .context("item missing")?;
    let text = if undo {
        let text = frontmatter::set_step_field(
            &std::fs::read_to_string(&path)?,
            r.step,
            "status",
            "planned",
        )?;
        if item.status == Status::Built {
            frontmatter::set_field(&text, "status", "building")?
        } else {
            text
        }
    } else {
        let text = frontmatter::set_step_field(
            &std::fs::read_to_string(&path)?,
            r.step,
            "status",
            "built",
        )?;
        if item
            .steps
            .iter()
            .all(|s| s.n == r.step || matches!(s.status, Status::Built | Status::Shipped))
        {
            frontmatter::set_field(&text, "status", "built")?
        } else {
            text
        }
    };
    records::write_atomic(&path, &text)?;
    let mut reason = String::new();
    if undo {
        let original = branch
            .strip_prefix("owner/undo-")
            .and_then(|rest| rest.split('-').next())
            .and_then(|n| n.parse::<i64>().ok());
        reason = git::git(repo, &["log", "-1", "--format=%B", branch])?
            .split_once('\n')
            .map(|(_, body)| body)
            .unwrap_or("")
            .trim()
            .to_string();
        let step_branch = if let Some(original) = original {
            core.store()?
                .db
                .query_row("SELECT branch FROM run WHERE id=?1", [original], |row| {
                    row.get::<_, Option<String>>(0)
                })?
                .unwrap_or_else(|| branch.to_string())
        } else {
            branch.to_string()
        };
        let note = format!(
            "undo {}: {reason}",
            original.map(|n| n.to_string()).unwrap_or_default()
        );
        super::owner::note_in(repo, &step_branch, &note, &r.item, r.step)?;
    } else if repo.join(&log).exists() {
        std::fs::remove_file(repo.join(&log))?;
    }
    crate::views::run(repo, false)?;
    let _ = crate::codebase_map::write(repo);
    run::commit(
        repo,
        &format!("Finish {}/{}", r.item, r.step),
        &[".factory"],
    )?;

    let reports = super::report::with_evidence(core, &r.project, &r.item)?;
    let out: PathBuf = core
        .home
        .join("reports")
        .join(&r.project)
        .join(format!("{}.md", r.item));
    records::write_atomic(&out, &reports)?;
    if ProjectConfig::load(repo)?.release {
        super::release::queue(core, &r.project)?;
    }
    if ProjectConfig::load(repo)?.audit.sample(&r.item) {
        core.store()?.ask(
            &r.project,
            "audit",
            Some(&r.item),
            None,
            &serde_json::json!({"item":r.item,"report":reports}),
        )?;
    }
    // Record health before the run becomes visible as merged: its final step writes to main, and
    // anyone reading merged main must not race that write.
    if let Err(e) = super::health::record(core, &r.project, stats, Some(id)) {
        core.store()?
            .event(Some(&r.project), "health_error", &format!("{e:#}"))?;
    }
    core.change(
        id,
        "merged",
        if undo {
            "undo merged; step reopened"
        } else {
            "local fast-forward complete"
        },
    )?;
    if undo {
        core.store()?.event(
            Some(&r.project),
            "undo",
            &format!("{}/{}: {reason}", r.item, r.step),
        )?;
    } else if r.stage == "build" {
        super::notify_event(
            &core.home,
            "merged",
            &format!("Holt · {} shipped", r.project),
            &format!("{} step {} is ready to test.", r.item, r.step),
        );
        // Check if every feature in the current plan/phase is now shipped!
        if let Ok(items) = crate::records::item::load(repo) {
            let any_remaining = items.iter().any(|(_, it)| {
                matches!(
                    it.status,
                    crate::records::item::Status::Planned | crate::records::item::Status::Building
                )
            });
            let shipped_count = items
                .iter()
                .filter(|(_, it)| {
                    matches!(
                        it.status,
                        crate::records::item::Status::Built | crate::records::item::Status::Shipped
                    )
                })
                .count();
            if !any_remaining && shipped_count > 0 {
                let msg = format!(
                    "All {} feature{} built and shipped! Open Holt to preview your app.",
                    shipped_count,
                    if shipped_count == 1 { "" } else { "s" }
                );
                let _ = core
                    .store()
                    .and_then(|s| s.event(Some(&r.project), "phase_complete", &msg));
                super::notify_event(
                    &core.home,
                    "phase_complete",
                    &format!("🎉 {} — Phase complete!", r.project),
                    &msg,
                );
                // Auto-evolve Living Blueprint, UI Spec & Direction after a multi-feature phase finishes
                // so the project's docs and north star mature automatically with the codebase.
                if shipped_count >= 2 {
                    let already_evolving = core
                        .store()
                        .and_then(|s| s.runs(true))
                        .map(|rs| {
                            rs.iter()
                                .any(|run| run.project == r.project && run.stage == "evolve")
                        })
                        .unwrap_or(false);
                    if !already_evolving {
                        let evolve_payload = serde_json::json!({
                            "reason": format!("Phase completed ({shipped_count} shipped features)"),
                            "shipped_count": shipped_count
                        });
                        let auto_start_evolve = crate::config::MachineConfig::load(&core.home)
                            .map(|m| {
                                m.limits.overnight_auto_heal
                                    || m.autonomy == crate::config::Autonomy::Full
                            })
                            .unwrap_or(false);
                        if auto_start_evolve {
                            let _ = super::stage::enqueue_owner(
                                core,
                                &r.project,
                                "@evolve",
                                "evolve",
                                &evolve_payload,
                            );
                        } else {
                            let _ = super::stage::enqueue(
                                core,
                                &r.project,
                                "@evolve",
                                "evolve",
                                &evolve_payload,
                            );
                        }
                    }
                }
                // Instant Auto Next Wave: if auto-research is enabled, immediately propose next wave.
                if let Ok(cfg) = crate::config::ProjectConfig::load(repo) {
                    if cfg.research.is_some() {
                        let _ = super::stage::enqueue(
                            core,
                            &r.project,
                            "@research",
                            "research",
                            &serde_json::json!({
                                "goal": "All current features shipped! Inspect the built app and propose 4 next-wave improvements across [Feature/UX], [UI Polish], [Security/Reliability], and [Efficiency].",
                                "count": 4
                            }),
                        );
                    }
                }
            }
        }
    }
    Ok(())
}
