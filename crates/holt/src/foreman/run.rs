//! Execute one isolated step, stream normalized usage, enforce caps and verify before merging.
use super::Foreman;
use crate::{
    adapter::{self, AgentCommand, Allow, Caps, CommandRequest, Event},
    config::MachineConfig,
    git,
    records::{self, frontmatter, item::Status},
    state::now,
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
struct Process(std::process::Child, bool);
impl std::ops::Deref for Process {
    type Target = std::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Process {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if self.1 {
            unsafe {
                libc::kill(-(self.0.id() as i32), libc::SIGKILL);
            }
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn binary() -> Result<PathBuf> {
    Ok(std::env::current_exe()?)
}
pub fn commit(repo: &Path, message: &str, paths: &[&str]) -> Result<()> {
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
    git::git(repo, &args)?;
    if git::git(repo, &["diff", "--cached", "--name-only"])?
        .trim()
        .is_empty()
    {
        return Ok(());
    }
    git::git(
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
    )?;
    Ok(())
}
pub fn check(repo: &Path, level: &str) -> Result<String> {
    let out = Command::new(binary()?)
        .args(["check", level])
        .current_dir(repo)
        .output()?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    ensure!(out.status.success(), "{level} failed:\n{text}");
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
pub fn fail(core: &Foreman, id: i64, detail: &str, tries: u32) -> Result<()> {
    let run = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == id)
        .context("run missing")?;
    if matches!(
        run.status.as_str(),
        "cancelled" | "merged" | "waiting_owner" | "interrupted" | "queued"
    ) {
        return Ok(());
    }
    core.change(id, "failed", detail)?;
    let attempt = run.tries + 1;
    core.store()?.db.execute(
        "UPDATE run SET tries=?2,pid=NULL WHERE id=?1",
        params![id, attempt],
    )?;
    if attempt < tries {
        core.change(id, "queued", detail)?;
    } else {
        core.change(id, "needs_owner", detail)?;
        core.store()?.ask(
            &run.project,
            "failed",
            Some(&run.item),
            Some(run.step),
            &serde_json::json!({"run":id,"report":detail,"options":["retry","park","take"]}),
        )?;
    }
    Ok(())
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
    let (branch, worktree) = {
        let _lock = repo_lock
            .lock()
            .map_err(|_| anyhow::anyhow!("repo lock poisoned"))?;
        ensure!(
            git::git(&repo, &["branch", "--show-current"])?.trim() == "main",
            "project must be on main"
        );
        ensure!(
            git::git(&repo, &["status", "--porcelain"])?
                .trim()
                .is_empty(),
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
        let branch = run.branch.clone().unwrap_or_else(|| {
            format!(
                "{}/{}-{}",
                run.item.to_ascii_lowercase(),
                run.step,
                slug(&step.title)
            )
        });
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
        (branch, worktree)
    };
    let log_path = worktree.join(format!(".factory/work/{}.md", branch.replace('/', "-")));
    if !log_path.exists() {
        records::write_atomic(&log_path,&format!("---\nitem: {}\nstep: {}\nagent: {}\nupdated: {}\n---\nDone: step started\nNext: implement the step\nOpen: none\n",run.item,run.step,run.agent.as_deref().unwrap_or("worker"),now()))?;
    }
    let starting_log = std::fs::read_to_string(&log_path)?;
    let prompt = super::prompt::build(
        &worktree,
        &run.item,
        run.step,
        run.summary.as_deref().unwrap_or(""),
    )?;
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
            max_tokens: machine.limits.run_max_tokens,
        },
    };
    let command: AgentCommand = adapter::call(adapter_name, "command", &request)?;
    ensure!(!command.argv.is_empty(), "adapter returned empty command");
    let mut cmd = Command::new(&command.argv[0]);
    cmd.args(&command.argv[1..])
        .current_dir(&worktree)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    for key in ["PATH", "HOME", "USER", "LANG", "TERM", "TMPDIR"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.envs(&command.env).process_group(0);
    let stderr = std::fs::File::create(PathBuf::from(gitdir.trim()).join("holt-stderr.log"))?;
    cmd.stderr(stderr);
    let mut child = Process(cmd.spawn()?, true);
    let pid = child.id();
    core.store()?
        .db
        .execute("UPDATE run SET pid=?2 WHERE id=?1", params![id, pid])?;
    core.change(id, "running", "worker started")?;
    if let Some(prompt) = command.stdin {
        let mut input = child.stdin.take().context("worker stdin")?;
        input.write_all(prompt.as_bytes())?;
    }
    let mut parser = Process(
        Command::new(adapter_name)
            .arg("parse")
            .stdin(child.stdout.take().context("worker stdout")?)
            .stdout(Stdio::piped())
            .spawn()?,
        false,
    );
    let output = parser.stdout.take().context("parser stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            match line {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(machine.limits.run_timeout_seconds);
    let mut tokens = 0u64;
    let mut limited = false;
    let mut summary = String::new();
    let mut done = false;
    loop {
        if Instant::now() > deadline {
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
            };
            let _ = child.wait();
            let _ = parser.kill();
            let _ = parser.wait();
            anyhow::bail!("run timed out");
        }
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(line) => {
                if let Ok(event) = serde_json::from_str::<Event>(&line) {
                    match event {
                        Event::Usage {
                            input,
                            output,
                            cache_read,
                            cache_write,
                            ..
                        } => {
                            let units = input.saturating_add(output);
                            tokens = tokens.saturating_add(units);
                            core.store()?.db.execute("INSERT INTO usage(at,run,account,stage,effort,input,output,cache_read,cache_write,units) VALUES(?1,?2,?3,'build',?4,?5,?6,?7,?8,?9)",params![now(),id,run.account,effort,input as i64,output as i64,cache_read as i64,cache_write as i64,units as f64])?;
                            if tokens > machine.limits.run_max_tokens {
                                unsafe {
                                    libc::kill(-(pid as i32), libc::SIGKILL);
                                };
                                let _ = child.wait();
                                let _ = parser.kill();
                                let _ = parser.wait();
                                anyhow::bail!("run token cap exceeded");
                            }
                        }
                        Event::Text { s } => {
                            summary = s;
                        }
                        Event::Done { ok, summary: s } => {
                            done = ok;
                            if !s.is_empty() {
                                summary = s;
                            }
                        }
                        Event::Limit { reset_at } => {
                            limited = true;
                            let reset = reset_at
                                .and_then(|s| s.parse::<jiff::Timestamp>().ok())
                                .unwrap_or(
                                    jiff::Timestamp::now()
                                        .checked_add(jiff::SignedDuration::from_hours(5))?,
                                );
                            core.store()?.db.execute("INSERT INTO account_state(account,empty_until) VALUES(?1,?2) ON CONFLICT(account) DO UPDATE SET empty_until=excluded.empty_until",params![run.account,reset.to_string()])?;
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if child.try_wait()?.is_some() {
                    continue;
                }
            }
        }
    }
    let exit = child.wait()?;
    let parsed = parser.wait()?;
    core.store()?
        .db
        .execute("UPDATE run SET pid=NULL WHERE id=?1", [id])?;
    if limited {
        core.change(id, "interrupted", "account limit hit; work log saved")?;
        core.change(id, "queued", "wait for account or next route")?;
        return Ok(());
    }
    ensure!(
        exit.success() && parsed.success() && done,
        "worker failed: {summary}"
    );
    core.change(id, "checking", &summary)?;
    ensure!(
        std::fs::read_to_string(&log_path)? != starting_log,
        "worker did not update its work log"
    );
    check(&worktree, "quick")?;
    let checks = check(&worktree, "standard")?;
    // Agent sandboxes may protect git metadata; the foreman records verified output in that case.
    if !git::git(&worktree, &["status", "--porcelain"])?
        .trim()
        .is_empty()
    {
        commit(
            &worktree,
            &format!("Build {}/{}", run.item, run.step),
            &["."],
        )?;
    }
    let count = git::git(&worktree, &["rev-list", "--count", "main..HEAD"])?;
    ensure!(count.trim() != "0", "worker made no commits");
    records::write_atomic(
        &PathBuf::from(gitdir.trim()).join("holt-checks.txt"),
        &checks,
    )?;
    core.change(id, "passed", &summary)?;
    super::merge::merge(core, id)
}
