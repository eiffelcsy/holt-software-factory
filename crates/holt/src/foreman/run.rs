//! Execute one isolated step, stream normalized usage, enforce caps and verify before merging.
use super::Foreman;
use crate::{
    adapter::{Allow, Caps, CommandRequest},
    config::MachineConfig,
    git,
    records::{self, frontmatter, item::Status},
    state::now,
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};
fn binary() -> Result<PathBuf> {
    Ok(std::env::current_exe()?)
}
pub(super) fn source_status(repo: &Path) -> Result<String> {
    git::git(
        repo,
        &[
            "-c",
            "core.excludesFile=/dev/null",
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--",
            ".",
            ":(exclude).DS_Store",
            ":(exclude)**/.DS_Store",
            ":(exclude)Icon\r",
            ":(exclude)**/Icon\r",
        ],
    )
}
#[cfg(test)]
pub(super) mod source_status_tests {
    use super::source_status;

    #[test]
    fn finder_metadata_is_not_owner_source_but_every_other_untracked_file_is() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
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
                .current_dir(repo)
                .status()
                .unwrap()
                .success());
        }
        std::fs::write(repo.join(".DS_Store"), "finder").unwrap();
        std::fs::create_dir(repo.join("nested")).unwrap();
        std::fs::write(repo.join("nested/.DS_Store"), "finder").unwrap();
        assert!(source_status(repo).unwrap().trim().is_empty());
        std::fs::write(repo.join("owner.txt"), "owner content").unwrap();
        assert!(source_status(repo).unwrap().contains("?? owner.txt"));
    }
}
const CONFLICT_COMMIT: &str = "Rebase onto main; conflicts in";
/// Rebase a branch's worktree onto main; on conflict abort and return the conflicted files.
pub fn rebase_onto_main(worktree: &Path) -> Result<Option<Vec<String>>> {
    if git::git(worktree, &["rebase", "main"]).is_ok() {
        return Ok(None);
    }
    let files = git::git(worktree, &["diff", "--name-only", "--diff-filter=U"])?;
    git::git(worktree, &["rebase", "--abort"])?;
    Ok(Some(files.lines().map(String::from).collect()))
}
/// Put a reused branch on main before work. Worker sandboxes cannot write git metadata, so on conflict the
/// foreman makes the branch main plus one commit holding the markers and the worker only edits files.
pub fn catch_up(worktree: &Path) -> Result<Option<Vec<String>>> {
    let Some(files) = rebase_onto_main(worktree)? else {
        return Ok(None);
    };
    // A conflicted merge exits non-zero; the markers it leaves are the point. Any other failure is not.
    let merge = git::git(
        worktree,
        &[
            "-c",
            "user.name=Holt",
            "-c",
            "user.email=holt@localhost",
            "merge",
            "--no-edit",
            "main",
        ],
    );
    if let Err(e) = merge {
        ensure!(
            !git::git(worktree, &["diff", "--name-only", "--diff-filter=U"])?
                .trim()
                .is_empty(),
            "catching up with main failed: {e}"
        );
    }
    // Item records are Holt's and main holds their truth; markers in one stop every run from reading the board.
    let unmerged = git::git(worktree, &["diff", "--name-only", "--diff-filter=U"])?;
    let records: Vec<&str> = unmerged
        .lines()
        .filter(|f| f.starts_with(".factory/items/"))
        .collect();
    if !records.is_empty() {
        git::git(
            worktree,
            &[&["checkout", "--theirs", "--"][..], &records].concat(),
        )?;
    }
    let files: Vec<String> = files
        .into_iter()
        .filter(|f| !f.starts_with(".factory/items/"))
        .collect();
    commit(worktree, "Merge main with conflicts", &["."])?;
    git::git(worktree, &["reset", "--soft", "main"])?;
    if files.is_empty() {
        commit(
            worktree,
            "Rebase onto main; item records taken from main",
            &["."],
        )?;
        return Ok(None);
    }
    commit(
        worktree,
        &format!("{CONFLICT_COMMIT} {}", files.join(", ")),
        &["."],
    )?;
    Ok(Some(files))
}
pub fn commit(repo: &Path, message: &str, paths: &[&str]) -> Result<()> {
    commit_inner(repo, message, paths, None)
}
pub fn commit_at(repo: &Path, message: &str, paths: &[&str], at: &str) -> Result<()> {
    commit_inner(repo, message, paths, Some(at))
}
fn retry_index<F: Fn() -> Result<String>>(op: F) -> Result<String> {
    // Another short-lived git process may hold the index; retry before giving up.
    let mut wait = std::time::Duration::from_millis(20);
    for attempt in 0..20 {
        match op() {
            Ok(out) => return Ok(out),
            Err(e) if attempt < 19 && format!("{e:#}").contains("index.lock") => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(std::time::Duration::from_millis(200));
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}
fn commit_inner(repo: &Path, message: &str, paths: &[&str], at: Option<&str>) -> Result<()> {
    let mut args = vec!["add", "--"];
    for path in paths {
        if repo.join(path).exists() || !git::git(repo, &["ls-files", "--", path])?.trim().is_empty()
        {
            args.push(path);
        }
    }
    if args.len() == 2 {
        return Ok(());
    }
    retry_index(|| git::git(repo, &args))?;
    if git::git(repo, &["diff", "--cached", "--name-only"])?
        .trim()
        .is_empty()
    {
        return Ok(());
    }
    let env = at
        .map(|t| vec![("GIT_AUTHOR_DATE", t), ("GIT_COMMITTER_DATE", t)])
        .unwrap_or_default();
    retry_index(|| {
        git::git_env(
            repo,
            &[
                "-c",
                "user.name=Holt",
                "-c",
                "user.email=holt@localhost",
                "commit",
                "-m",
                message,
            ],
            &env,
        )
    })?;
    Ok(())
}
pub fn check(repo: &Path, level: &str) -> Result<String> {
    check_inner(repo, level, None)
}
pub fn check_for(repo: &Path, level: &str, core: &Foreman, id: i64) -> Result<String> {
    check_inner(repo, level, Some((core, id)))
}
struct CheckProcess {
    child: std::process::Child,
    token: Option<String>,
}
impl Drop for CheckProcess {
    fn drop(&mut self) {
        let pid = self.child.id();
        if super::recovery::identity(pid).is_none() || super::recovery::identity(pid) == self.token
        {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            }
        }
        let _ = self.child.wait();
    }
}
fn check_inner(repo: &Path, level: &str, context: Option<(&Foreman, i64)>) -> Result<String> {
    use std::{
        io::{Read, Write},
        os::unix::process::CommandExt,
        process::Stdio,
        time::{Duration, Instant},
    };
    if let Some((core, id)) = context {
        let status: String =
            core.store()?
                .db
                .query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))?;
        ensure!(
            matches!(status.as_str(), "checking" | "passed"),
            "verification stopped"
        );
    }
    let mut command = Command::new(binary()?);
    command
        .arg("__worker")
        .current_dir(repo)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some((core, id)) = context {
        command
            .env("HOLT_HOME", &core.home)
            .env("HOLT_RUN_ID", id.to_string());
    }
    let child = command.spawn()?;
    let pid = child.id();
    let mut process = CheckProcess {
        token: super::recovery::identity(pid),
        child,
    };
    if let Some((core, id)) = context {
        let updated = core.store()?.db.execute(
            "UPDATE run SET pid=?2,process_token=?3 WHERE id=?1 AND status IN ('checking','passed')",
            params![id, pid, process.token],
        )?;
        ensure!(updated > 0, "verification stopped");
    }
    let mut input = process.child.stdin.take().context("check stdin")?;
    serde_json::to_writer(
        &mut input,
        &vec![binary()?.to_str().context("binary path")?, "check", level],
    )?;
    input.write_all(b"\n")?;
    drop(input);
    let output = process.child.stdout.take().context("check stdout")?;
    let errors = process.child.stderr.take().context("check stderr")?;
    let read = |stream: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stream
                .take(16 * 1024 * 1024)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        })
    };
    let stdout = read(Box::new(output));
    let stderr = read(Box::new(errors));
    let limit = if let Some((core, _)) = context {
        MachineConfig::load(&core.home)?.limits.run_timeout_seconds
    } else {
        900
    };
    let start = Instant::now();
    let mut timeout = false;
    let status = loop {
        if let Some(status) = process.child.try_wait()? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(limit) {
            timeout = true;
            let _ = super::recovery::stop(pid, process.token.as_deref());
            break process.child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    drop(process);
    if let Some((core, id)) = context {
        core.store()?.db.execute(
            "UPDATE run SET pid=NULL,process_token=NULL WHERE id=?1 AND pid=?2",
            params![id, pid],
        )?;
    }
    let stdout = stdout
        .join()
        .map_err(|_| anyhow::anyhow!("check output thread"))??;
    let stderr = stderr
        .join()
        .map_err(|_| anyhow::anyhow!("check error thread"))??;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    ensure!(!timeout, "run timed out during {level}");
    ensure!(status.success(), "{level} failed:\n{text}");
    Ok(text)
}
fn slug(text: &str) -> String {
    let s: String = text
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    s.split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(48)
        .collect()
}
/// Bookkeeping is the foreman's job, not the worker's, so it never fails a step (SPEC §7.5):
/// undo `.factory` edits other than the step's work log (checks always run on main's records),
/// regenerate agent files, run the project's formatters, then stamp a work log that is older than the last commit.
pub(super) fn tidy(worktree: &Path, branch: &str) -> Result<()> {
    let log = format!(".factory/work/{}.md", branch.replace('/', "-"));
    let changed = git::git(worktree, &["diff", "--name-only", "main", "--", ".factory"])?;
    let added = git::git(
        worktree,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "--",
            ".factory",
        ],
    )?;
    let stray: Vec<&str> = changed
        .lines()
        .chain(added.lines())
        .filter(|p| *p != log)
        .collect();
    for path in &stray {
        if git::git(worktree, &["cat-file", "-e", &format!("main:{path}")]).is_ok() {
            git::git(worktree, &["checkout", "main", "--", path])?;
        } else {
            let _ = std::fs::remove_file(worktree.join(path));
        }
    }
    commit(
        worktree,
        "Holt: restore .factory records workers may not change",
        &stray,
    )?;
    if crate::sync_agents::run(worktree, true).is_err() {
        let before = source_status(worktree)?;
        crate::sync_agents::run(worktree, false)?;
        let after = source_status(worktree)?;
        let generated: Vec<&str> = after
            .lines()
            .filter(|l| !before.lines().any(|b| b == *l))
            .filter_map(|l| l.get(3..))
            .collect();
        commit(worktree, "Holt: regenerate agent files", &generated)?;
    }
    let before = source_status(worktree)?;
    for command in crate::config::ProjectConfig::load(worktree)?.format {
        let status = Command::new("sh")
            .args(["-c", &command])
            .current_dir(worktree)
            .status()
            .with_context(|| format!("run formatter {command}"))?;
        ensure!(status.success(), "formatter failed: {command}");
    }
    let after = source_status(worktree)?;
    let formatted: Vec<&str> = after
        .lines()
        .filter(|l| !before.lines().any(|b| b == *l))
        .filter_map(|l| l.get(3..))
        .collect();
    commit(worktree, "Holt: format", &formatted)?;
    let path = worktree.join(&log);
    if path.exists() {
        let text = std::fs::read_to_string(&path)?;
        let last: i64 = git::git(worktree, &["log", "-1", "--format=%ct"])?
            .trim()
            .parse()?;
        let stale = frontmatter::parse::<records::worklog::WorkLog>(&text)
            .ok()
            .and_then(|h| h.updated.parse::<jiff::Timestamp>().ok())
            .map_or(true, |t| t.as_second() < last);
        if stale {
            let at = now();
            records::write_atomic(&path, &frontmatter::set_field(&text, "updated", &at)?)?;
            commit_at(worktree, "Holt: stamp the work log", &[&log], &at)?;
        }
    }
    Ok(())
}
pub fn fail(core: &Foreman, id: i64, detail: &str, tries: u32) -> Result<()> {
    let run = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == id)
        .context("run missing")?;
    if matches!(
        run.status.as_str(),
        "cancelled" | "merged" | "waiting_owner" | "interrupted" | "queued" | "needs_owner"
    ) {
        return Ok(());
    }
    core.change(id, "failed", detail)?;
    let attempt = run.tries + 1;
    core.store()?.db.execute(
        "UPDATE run SET tries=?2,pid=NULL,retry_note=?3 WHERE id=?1",
        params![id, attempt, detail],
    )?;
    let budget_stop = detail.starts_with("run token cap exceeded")
        || detail.starts_with("run timed out")
        || run.agent.as_deref() == Some("verification");
    // A subscription is never retried or repaired unattended; that takes another owner click (SPEC §7.9).
    let machine = MachineConfig::load(&core.home)?;
    let subscription = run
        .account
        .as_deref()
        .is_some_and(|a| machine.billing(a) == crate::config::Billing::Subscription);
    // A check that fails only in files outside this branch is likely main's bug, not the worker's:
    // diagnose it instead of spending another blind retry.
    let diagnose = check_outside_diff(core, &run, detail);
    if attempt < tries && !budget_stop && !subscription && !diagnose {
        core.store()?.db.execute(
            "UPDATE run SET force_start=0,owner_at=NULL WHERE id=?1",
            [id],
        )?;
        core.change(id, "queued", detail)?;
    } else {
        core.change(id, "needs_owner", detail)?;
        let need = core.store()?.ask(
            &run.project,
            "failed",
            Some(&run.item),
            Some(run.step),
            &serde_json::json!({"run":id,"report":detail,"owner":run.agent.as_deref()==Some("owner"),"verification_only":run.agent.as_deref()==Some("verification"),"review_retry":run.stage=="build" && run.branch.is_some() && detail.starts_with("Review findings:"),"options":["retry","park","take"]}),
        )?;
        // The owner just acted, so its failure is shown now rather than held for a sitting.
        if run.owner_started || subscription {
            core.store()?.db.execute(
                "UPDATE needs_you SET shown_at=coalesce(shown_at,?2) WHERE id=?1",
                params![need, crate::state::now()],
            )?;
        }
        if diagnose {
            let _ = queue_diagnose(core, &run, need, detail);
        }
    }
    Ok(())
}
/// Queue the read-only diagnose stage as auto work; H-15 keeps it off subscriptions, so it either
/// runs on an api account or waits for the owner's Diagnose button.
fn queue_diagnose(core: &Foreman, run: &crate::state::Run, need: i64, report: &str) -> Result<()> {
    let request = {
        let store = core.store()?;
        let repo = store.project_path(&run.project)?;
        super::stage::diagnose_request(&repo, &store, need, run, serde_json::json!(report))?
    };
    super::stage::enqueue(core, &run.project, &run.item, "diagnose", &request)?;
    Ok(())
}
/// The failing files named by the first failing check's output.
fn failing_files(worktree: &Path, report: &str) -> Vec<String> {
    first_failing_section(report).map_or_else(Vec::new, |section| named_files(worktree, section))
}
/// The output printed between the first failing check's header and the next check or the summary.
fn first_failing_section(report: &str) -> Option<&str> {
    let name = report.lines().find_map(|line| {
        let rest = line.strip_prefix("✗ ")?;
        let (name, _) = rest.rsplit_once(" (")?;
        Some(name.trim())
    })?;
    let header = format!("▶ {name}:");
    let start = report.find(header.as_str())?;
    let after = &report[start + header.len()..];
    let after = after.split_once('\n').map_or(after, |(_, rest)| rest);
    let end = after
        .find("\n▶ ")
        .into_iter()
        .chain(after.find("\n── check ──"))
        .min()
        .unwrap_or(after.len());
    Some(&after[..end])
}
/// Existing repo files named in a chunk of check output, with `file://`, absolute paths and line
/// and column suffixes reduced to a repo-relative path.
fn named_files(worktree: &Path, text: &str) -> Vec<String> {
    let mut files = Vec::new();
    for token in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '"' | '\'' | '`' | '<' | '>'
            )
    }) {
        let token = token.trim_start_matches("file://");
        let path = token.split(':').next().unwrap_or("");
        let rel = if Path::new(path).is_absolute() {
            match Path::new(path).strip_prefix(worktree) {
                Ok(rel) => rel,
                Err(_) => continue,
            }
        } else {
            Path::new(path)
        };
        let rel = rel.to_string_lossy().trim_start_matches("./").to_string();
        if rel.is_empty() || files.contains(&rel) {
            continue;
        }
        if worktree.join(&rel).is_file() {
            files.push(rel);
        }
    }
    files
}
/// Keep only the files git tracks; ignored build output can never be in the diff.
fn tracked_files(worktree: &Path, files: Vec<String>) -> Option<Vec<String>> {
    let tracked = git::git(worktree, &["ls-files"]).ok()?;
    Some(
        files
            .into_iter()
            .filter(|f| tracked.lines().any(|t| t == f))
            .collect(),
    )
}
/// True when a build fails a check naming only files outside this branch's diff against main.
fn check_outside_diff(core: &Foreman, run: &crate::state::Run, detail: &str) -> bool {
    if run.stage != "build" || run.agent.as_deref() == Some("verification") {
        return false;
    }
    let Some(branch) = run.branch.as_deref() else {
        return false;
    };
    let worktree = core
        .home
        .join("worktrees")
        .join(&run.project)
        .join(branch.replace('/', "-"));
    if !worktree.is_dir() {
        return false;
    }
    let Some(files) = tracked_files(&worktree, failing_files(&worktree, detail)) else {
        return false;
    };
    if files.is_empty() {
        return false;
    }
    let changed = git::changed_files(&worktree, "main");
    files.iter().all(|file| !changed.contains(file))
}
pub fn execute(
    core: &Arc<Foreman>,
    machine: &MachineConfig,
    id: i64,
    project: &str,
    adapter_name: &str,
    model: Option<&str>,
    effort: &str,
) -> Result<()> {
    let run = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == id)
        .context("run missing")?;
    let repo = core.store()?.project_path(project)?;
    let repo_lock = core.repo_lock(project)?;
    let (branch, worktree, conflicts) = {
        let _lock = repo_lock
            .lock()
            .map_err(|_| anyhow::anyhow!("repo lock poisoned"))?;
        ensure!(
            git::git(&repo, &["branch", "--show-current"])?.trim() == "main",
            "project must be on main"
        );
        ensure!(
            source_status(&repo)?.trim().is_empty(),
            "project has uncommitted owner changes"
        );
        let rows = records::item::load(&repo)?;
        let (path, item) = rows
            .iter()
            .find(|(_, i)| i.id == run.item)
            .context("item missing")?;
        let step = item
            .steps
            .iter()
            .find(|s| s.n == run.step)
            .context("step missing")?;
        let mut branch = run.branch.clone().unwrap_or_else(|| {
            format!(
                "{}/{}-{}",
                run.item.to_ascii_lowercase(),
                run.step,
                slug(&step.title)
            )
        });
        if run.branch.is_none()
            && git::git(
                &repo,
                &["show-ref", "--verify", &format!("refs/heads/{branch}")],
            )
            .is_ok()
        {
            branch = format!("{branch}-run-{id}");
        }
        if step.status == Status::Planned {
            let mut text = frontmatter::set_step_field(
                &std::fs::read_to_string(path)?,
                run.step,
                "status",
                "building",
            )?;
            text = frontmatter::set_field(&text, "status", "building")?;
            records::write_atomic(path, &text)?;
            crate::views::run(&repo, false)?;
            commit(
                &repo,
                &format!("Start {}/{}", run.item, run.step),
                &[".factory"],
            )?;
        }
        let worktree = core
            .home
            .join("worktrees")
            .join(project)
            .join(branch.replace('/', "-"));
        if !worktree.exists() {
            std::fs::create_dir_all(worktree.parent().context("worktree parent")?)?;
            if git::git(
                &repo,
                &["show-ref", "--verify", &format!("refs/heads/{branch}")],
            )
            .is_ok()
            {
                git::git(
                    &repo,
                    &[
                        "worktree",
                        "add",
                        worktree.to_str().context("worktree path")?,
                        &branch,
                    ],
                )?;
            } else {
                git::git(
                    &repo,
                    &[
                        "worktree",
                        "add",
                        "-b",
                        &branch,
                        worktree.to_str().context("worktree path")?,
                        "main",
                    ],
                )?;
            }
        }
        core.store()?.db.execute(
            "UPDATE run SET branch=?2,started=?3 WHERE id=?1",
            params![id, branch, now()],
        )?;
        // A dirty worktree is an interrupted run resuming; the merge queue catches it up later.
        let conflicts = if git::git(&worktree, &["status", "--porcelain"])?
            .trim()
            .is_empty()
        {
            catch_up(&worktree)?
        } else {
            None
        };
        (branch, worktree, conflicts)
    };
    let log_path = worktree.join(format!(".factory/work/{}.md", branch.replace('/', "-")));
    if !log_path.exists() {
        records::write_atomic(&log_path,&format!("---\nitem: {}\nstep: {}\nagent: {}\nupdated: {}\n---\nDone: step started\nNext: implement the step\nOpen: none\n",run.item,run.step,run.agent.as_deref().unwrap_or("worker"),now()))?;
    }
    let starting_log = std::fs::read_to_string(&log_path)?;
    let mut note = core
        .store()?
        .db
        .query_row("SELECT retry_note FROM run WHERE id=?1", [id], |r| {
            r.get::<_, Option<String>>(0)
        })?
        .unwrap_or_default();
    if let Some(files) = &conflicts {
        note = format!(
            "The foreman rebased this branch onto main. First resolve the conflict markers in {} by editing the files, keeping the intent of both sides; do not run git rebase or merge. {note}",
            files.join(", ")
        );
    }
    let prompt = super::prompt::build(&worktree, &run.item, run.step, &note)?;
    let gitdir = git::git(&worktree, &["rev-parse", "--absolute-git-dir"])?;
    let prompt_file = PathBuf::from(gitdir.trim()).join("holt-prompt.txt");
    records::write_atomic(&prompt_file, &prompt)?;
    let request = CommandRequest {
        prompt_file,
        model: model.map(String::from),
        worktree: worktree.clone(),
        allow: Allow {
            read: vec![worktree.clone()],
            write: vec![worktree.clone()],
            shell: vec!["git *".into(), "holt check *".into()],
        },
        caps: Caps {
            max_turns: 30,
            max_tokens: machine.limits.effective_run_tokens(),
        }
        .bounded(),
    };
    let Some(summary) = super::agent::execute(
        core,
        machine,
        id,
        adapter_name,
        request,
        effort,
        Path::new(gitdir.trim()),
    )?
    else {
        return Ok(());
    };
    core.change(id, "checking", &summary)?;
    ensure!(
        std::fs::read_to_string(&log_path)? != starting_log,
        "worker did not update its work log"
    );
    let marked = git::git(&worktree, &["log", "--format=%s", "main..HEAD"])?
        .lines()
        .any(|s| s.starts_with(CONFLICT_COMMIT));
    if marked {
        let changed = git::git(&worktree, &["diff", "--name-only", "main"])?;
        let left: Vec<_> = changed
            .lines()
            .filter(|f| {
                std::fs::read_to_string(worktree.join(f)).is_ok_and(|t| {
                    t.lines()
                        .any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> "))
                })
            })
            .collect();
        ensure!(
            left.is_empty(),
            "conflict markers left in {}; edit the files to resolve them",
            left.join(", ")
        );
    }
    let worked = git::git(&worktree, &["rev-list", "--count", "main..HEAD"])?.trim() != "0"
        || !source_status(&worktree)?.trim().is_empty();
    tidy(&worktree, &branch)?;
    let checks = match check_for(&worktree, "quick", core, id)
        .and_then(|_| check_for(&worktree, "standard", core, id))
    {
        Ok(checks) => checks,
        // A redirect may have requeued (or already re-dispatched) this run while its
        // killed check unwound; that failure belongs to an attempt that no longer owns it.
        Err(error) => {
            let status: String =
                core.store()?
                    .db
                    .query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))?;
            if status != "checking" {
                return Ok(());
            }
            return Err(error);
        }
    };
    let status: String =
        core.store()?
            .db
            .query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))?;
    ensure!(status == "checking", "verification stopped");
    // Agent sandboxes may protect git metadata; the foreman records verified output in that case.
    if !source_status(&worktree)?.trim().is_empty() {
        commit(
            &worktree,
            &format!("Build {}/{}", run.item, run.step),
            &["."],
        )?;
    }
    // Keep the marker commit out of main's history.
    if marked {
        git::git(&worktree, &["reset", "--soft", "main"])?;
        commit(
            &worktree,
            &format!("Build {}/{}", run.item, run.step),
            &["."],
        )?;
    }
    ensure!(worked, "worker made no commits");
    records::write_atomic(
        &PathBuf::from(gitdir.trim()).join("holt-checks.txt"),
        &checks,
    )?;
    super::verification::record(&worktree, &checks)?;
    if super::review::request(core, id)? {
        return Ok(());
    }
    core.change(id, "passed", &summary)?;
    super::merge::merge(core, id)
}

#[cfg(test)]
mod tests {
    fn repo_with_conflicting_branch() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let tree = dir.path().join("tree");
        std::fs::create_dir_all(&repo).unwrap();
        let g = |p: &std::path::Path, a: &[&str]| {
            let mut args = vec!["-c", "user.name=t", "-c", "user.email=t@t"];
            args.extend_from_slice(a);
            crate::git::git(p, &args).unwrap();
        };
        g(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "base\n").unwrap();
        g(&repo, &["add", "."]);
        g(&repo, &["commit", "-qm", "base"]);
        g(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "step",
                tree.to_str().unwrap(),
            ],
        );
        std::fs::write(tree.join("a.txt"), "branch\n").unwrap();
        g(&tree, &["commit", "-qam", "branch"]);
        std::fs::write(repo.join("a.txt"), "main\n").unwrap();
        g(&repo, &["commit", "-qam", "main"]);
        (dir, tree)
    }
    #[test]
    fn a_conflicting_rebase_is_aborted_and_names_the_files() {
        let (_dir, tree) = repo_with_conflicting_branch();
        let head = crate::git::git(&tree, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(
            super::rebase_onto_main(&tree).unwrap(),
            Some(vec!["a.txt".to_string()])
        );
        assert_eq!(
            crate::git::git(&tree, &["rev-parse", "HEAD"]).unwrap(),
            head
        );
        assert!(crate::git::git(&tree, &["status", "--porcelain"])
            .unwrap()
            .trim()
            .is_empty());
    }
    #[test]
    fn catch_up_leaves_main_plus_one_commit_with_the_markers() {
        let (_dir, tree) = repo_with_conflicting_branch();
        assert_eq!(
            super::catch_up(&tree).unwrap(),
            Some(vec!["a.txt".to_string()])
        );
        let parent = crate::git::git(&tree, &["rev-parse", "HEAD~1"]).unwrap();
        assert_eq!(
            parent,
            crate::git::git(&tree, &["rev-parse", "main"]).unwrap()
        );
        let text = std::fs::read_to_string(tree.join("a.txt")).unwrap();
        assert!(text.contains("<<<<<<< ") && text.contains("branch") && text.contains("main"));
        assert!(crate::git::git(&tree, &["status", "--porcelain"])
            .unwrap()
            .trim()
            .is_empty());
    }
    #[test]
    fn catch_up_takes_item_records_from_main_instead_of_committing_markers() {
        let (_dir, tree) = repo_with_conflicting_branch();
        let repo = tree.parent().unwrap().join("repo");
        let g = |dir: &std::path::Path, args: &[&str]| {
            let id = ["-c", "user.name=t", "-c", "user.email=t@t"];
            crate::git::git(dir, &[&id[..], args].concat()).unwrap()
        };
        let item = ".factory/items/H-1.md";
        // Both sides change the same record after the branch point.
        std::fs::create_dir_all(tree.join(".factory/items")).unwrap();
        std::fs::write(tree.join(item), "status: planned\n").unwrap();
        g(&tree, &["add", "."]);
        g(&tree, &["commit", "-qm", "branch item"]);
        std::fs::create_dir_all(repo.join(".factory/items")).unwrap();
        std::fs::write(repo.join(item), "status: building\n").unwrap();
        g(&repo, &["add", "."]);
        g(&repo, &["commit", "-qm", "main item"]);
        assert_eq!(
            super::catch_up(&tree).unwrap(),
            Some(vec!["a.txt".to_string()])
        );
        assert_eq!(
            std::fs::read_to_string(tree.join(item)).unwrap(),
            "status: building\n"
        );
        assert!(std::fs::read_to_string(tree.join("a.txt"))
            .unwrap()
            .contains("<<<<<<< "));
    }
    #[test]
    fn budget_stops_need_owner_instead_of_spending_on_an_automatic_retry() {
        let dir = tempfile::tempdir().unwrap();
        let core = super::Foreman::open(dir.path()).unwrap();
        for detail in ["run token cap exceeded", "run timed out"] {
            let id = core.store().unwrap().enqueue("test", detail, 1).unwrap();
            core.change(id, "starting", "").unwrap();
            core.change(id, "running", "").unwrap();
            super::fail(&core, id, detail, 3).unwrap();
            let runs = core.store().unwrap().runs(false).unwrap();
            let r = runs.iter().find(|r| r.id == id).unwrap();
            assert_eq!(r.status, "needs_owner");
            assert_eq!(r.tries, 1);
        }
    }
    #[test]
    fn failing_files_ignores_files_named_only_by_a_passing_check() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("untouched.rs"), "").unwrap();
        assert!(super::failing_files(
            dir.path(),
            "▶ a: test -f untouched.rs\n\n▶ b: run\n\n── check ──\n✗ a (0.1s)\n✓ b (0.1s)\n\n1 failed: a"
        )
        .is_empty());
    }
    #[test]
    fn ignored_build_output_is_not_a_failing_source_file() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        let g = |args: &[&str]| {
            let id = ["-c", "user.name=t", "-c", "user.email=t@t"];
            crate::git::git(repo, &[&id[..], args].concat()).unwrap()
        };
        g(&["init", "-q", "-b", "main"]);
        std::fs::create_dir_all(repo.join("target/debug/deps")).unwrap();
        std::fs::write(repo.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(repo.join("target/debug/deps/x"), "").unwrap();
        g(&["add", "."]);
        g(&["commit", "-qm", "base"]);
        let files = super::tracked_files(
            repo,
            super::failing_files(repo, "▶ a:\nRunning target/debug/deps/x\n✗ a (0.1s)"),
        )
        .unwrap();
        assert!(files.is_empty(), "{files:?}");
    }
    #[test]
    fn check_for_refuses_to_register_or_execute_when_run_was_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join(".factory")).unwrap();
        std::fs::write(
            repo.join(".factory/config.yaml"),
            "checks:\n  quick:\n    - name: sentinel\n      run: touch check-ran\n  standard:\n    - extends: quick\n",
        )
        .unwrap();
        let core = super::Foreman::open(&dir.path().join("home")).unwrap();
        for status in ["interrupted", "cancelled", "queued"] {
            let id = core.store().unwrap().enqueue("test", status, 1).unwrap();
            core.store()
                .unwrap()
                .db
                .execute(
                    "UPDATE run SET status=?2 WHERE id=?1",
                    rusqlite::params![id, status],
                )
                .unwrap();
            let err = super::check_for(&repo, "quick", &core, id).unwrap_err();
            assert!(err.to_string().contains("verification stopped"));
            let pid: Option<u32> = core
                .store()
                .unwrap()
                .db
                .query_row("SELECT pid FROM run WHERE id=?1", [id], |r| r.get(0))
                .unwrap();
            assert_eq!(pid, None);
            assert!(!repo.join("check-ran").exists());
        }
    }
}
