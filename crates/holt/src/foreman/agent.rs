//! Shared external-agent execution: stream logs, usage accounting, caps and timeouts.
use super::Foreman;
use crate::platform::CommandExt;
use crate::{
    adapter::{self, AgentCommand, CommandRequest, Event},
    config::MachineConfig,
    state::now,
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::Stdio,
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
            holt_platform::kill_tree(self.0.id(), true);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
/// Every worktree shares the project's git config, and a worker once set `core.bare` there, which stopped
/// all git work. Any change an agent makes outside branch tracking is undone and fails its run.
pub fn execute(
    core: &Arc<Foreman>,
    machine: &MachineConfig,
    id: i64,
    adapter_name: &str,
    request: CommandRequest,
    effort: &str,
    logdir: &Path,
) -> Result<Option<String>> {
    let config = config_baseline(core, &request.worktree)?;
    let result = run_agent(core, machine, id, adapter_name, request, effort, logdir);
    if let Some(config) = config {
        config_check(core, &config)?;
    }
    result
}
fn config_baseline(core: &Foreman, worktree: &Path) -> Result<Option<PathBuf>> {
    let Ok(dir) = crate::git::git(
        worktree,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    ) else {
        return Ok(None);
    };
    let path = PathBuf::from(dir.trim()).join("config");
    let mut configs = core
        .git_configs
        .lock()
        .map_err(|_| anyhow::anyhow!("git config lock"))?;
    let entry = configs.entry(path.clone()).or_default();
    // A baseline taken while another agent runs could already hold its change.
    if entry.1 == 0 {
        entry.0 = std::fs::read_to_string(&path)?;
    }
    entry.1 += 1;
    Ok(Some(path))
}
fn config_check(core: &Foreman, path: &Path) -> Result<()> {
    let mut configs = core
        .git_configs
        .lock()
        .map_err(|_| anyhow::anyhow!("git config lock"))?;
    let entry = configs
        .get_mut(path)
        .context("git config baseline missing")?;
    entry.1 -= 1;
    let current = std::fs::read_to_string(path)?;
    let (before, after) = (settings(&entry.0), settings(&current));
    if before == after {
        return Ok(());
    }
    crate::records::write_atomic(path, &entry.0)?;
    let changed: Vec<_> = after
        .iter()
        .filter(|s| !before.contains(s))
        .cloned()
        .collect();
    anyhow::bail!(
        "workers may not change the project's git config; restored it (changed: {})",
        changed.join(", ")
    )
}
/// `section.key = value` lines, ignoring branch tracking that pushes record.
fn settings(text: &str) -> Vec<String> {
    let mut section = String::new();
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line.trim_matches(['[', ']']).to_string();
        } else if !line.is_empty()
            && !line.starts_with(['#', ';'])
            && !section.starts_with("branch ")
        {
            out.push(format!("{section}.{line}"));
        }
    }
    out.sort();
    out
}
fn run_agent(
    core: &Arc<Foreman>,
    machine: &MachineConfig,
    id: i64,
    adapter_name: &str,
    request: CommandRequest,
    effort: &str,
    logdir: &Path,
) -> Result<Option<String>> {
    let run = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == id)
        .context("run missing")?;
    let worktree = request.worktree.clone();
    let project = run.project.as_str();
    let gitdir = logdir.to_string_lossy();
    let reference = run
        .agent
        .as_deref()
        .and_then(|name| machine.agents.get(name))
        .filter(|agent| agent.adapter == adapter_name)
        .and_then(|agent| agent.secret_ref.as_deref());
    let command: AgentCommand = if let Some(reference) = reference {
        adapter::call_with_env(
            adapter_name,
            "command",
            &request,
            &[("HOLT_SECRET_REF", reference)],
        )?
    } else {
        adapter::call(adapter_name, "command", &request)?
    };
    ensure!(!command.argv.is_empty(), "adapter returned empty command");
    let mut cmd = holt_platform::command(std::env::current_exe()?);
    cmd.arg("__worker")
        .current_dir(&worktree)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    for key in [
        "PATH",
        "HOME",
        "USER",
        "LANG",
        "TERM",
        "TMPDIR",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "TEMP",
        "TMP",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMDATA",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    if let Some(reference) = reference {
        let (service, account) = reference
            .split_once('/')
            .context("custom Keychain reference")?;
        cmd.env(
            "HOLT_CUSTOM_API_KEY",
            crate::keychain::get(service, account)?,
        );
    }
    cmd.envs(&command.env)
        .env("HOLT_HOME", &core.home)
        .env("HOLT_RUN_ID", id.to_string())
        .process_group(0);
    let stderr = std::fs::File::create(PathBuf::from(gitdir.trim()).join("holt-stderr.log"))?;
    cmd.stderr(stderr);
    let mut child = Process(cmd.spawn()?, true);
    let pid = child.id();
    let token = super::recovery::identity(pid);
    core.store()?.db.execute(
        "UPDATE run SET pid=?2,process_token=?3 WHERE id=?1",
        params![id, pid, token.clone()],
    )?;
    core.change(id, "running", "worker started")?;
    // The helper cannot exec the agent until its PID/identity and running state are durable.
    {
        let mut input = child.stdin.take().context("worker stdin")?;
        let mut send = || -> std::io::Result<()> {
            serde_json::to_writer(&mut input, &command.argv)?;
            input.write_all(b"\n")?;
            if let Some(prompt) = &command.stdin {
                input.write_all(prompt.as_bytes())?;
            }
            Ok(())
        };
        // A worker that exits without reading its input is judged by its events and exit, not a write error.
        if let Err(e) = send() {
            if e.kind() != std::io::ErrorKind::BrokenPipe {
                return Err(e.into());
            }
        }
    }
    let mut parser_command = holt_platform::command(adapter::executable(adapter_name));
    parser_command
        .arg("parse")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut parser = Process(parser_command.spawn()?, false);
    let source = child.stdout.take().context("worker stdout")?;
    let mut parser_input = parser.stdin.take().context("parser stdin")?;
    let stream_path =
        PathBuf::from(gitdir.trim()).join(format!("holt-run-{id}-{}.jsonl", run.tries));
    let mut stream_log = std::fs::File::create(stream_path)?;
    // Preserve the real protocol for diagnosis; forward unchanged bytes to the vendor adapter.
    let forward = std::thread::spawn(move || -> std::io::Result<()> {
        let mut source = BufReader::new(source);
        let mut line = Vec::new();
        loop {
            line.clear();
            if source.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            stream_log.write_all(&line)?;
            stream_log.flush()?;
            parser_input.write_all(&line)?;
            parser_input.flush()?;
        }
        Ok(())
    });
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
    let started = Instant::now();
    let mut tokens = 0u64;
    let mut limited = false;
    let mut summary = String::new();
    let mut done = false;
    loop {
        if machine.limits.run_timeout_seconds > 0
            && started.elapsed() >= Duration::from_secs(machine.limits.run_timeout_seconds)
        {
            holt_platform::kill_tree(pid, true);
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
                            unit,
                            units: reported,
                            cost_usd,
                        } => {
                            let token_units = input.saturating_add(output);
                            tokens = tokens.saturating_add(token_units);
                            let dollars = machine
                                .accounts
                                .get(run.account.as_deref().unwrap_or(""))
                                .is_some_and(|a| a.monthly_cap_usd.is_some());
                            // The owner's own price wins over what the agent reports.
                            let cost = run
                                .agent
                                .as_deref()
                                .and_then(|name| machine.agents.get(name))
                                .and_then(|agent| agent.price)
                                .map(|price| price.cost(input, output))
                                .or(cost_usd)
                                .or_else(|| (unit == "usd").then_some(reported).flatten());
                            let units = if dollars {
                                cost.context(
                                    "USD account requires a price or dollar usage reporting",
                                )?
                            } else {
                                reported.unwrap_or(token_units as f64)
                            };
                            ensure!(units.is_finite() && units >= 0., "invalid metered usage");
                            core.store()?.db.execute("INSERT INTO usage(at,run,account,stage,effort,input,output,cache_read,cache_write,units,cost_usd) VALUES(?1,?2,?3,?10,?4,?5,?6,?7,?8,?9,?11)",params![now(),id,run.account,effort,input as i64,output as i64,cache_read as i64,cache_write as i64,units,run.stage,cost])?;
                            let budget = machine.limits.effective_run_tokens();
                            if budget > 0 && tokens > budget {
                                holt_platform::kill_tree(pid, true);
                                let _ = child.wait();
                                let _ = parser.kill();
                                let _ = parser.wait();
                                anyhow::bail!("run token cap exceeded");
                            }
                        }
                        Event::Text { s } => {
                            let is_trace = s.starts_with("[think]") || s.starts_with("[tool:");
                            if !is_trace {
                                summary = s.clone();
                            }
                            let store = core.store()?;
                            store
                                .db
                                .execute("UPDATE run SET summary=?2 WHERE id=?1", params![id, s])?;
                            store.db.execute(
                                "INSERT INTO event(at,run,project,kind,detail) VALUES(?1,?2,?3,'progress',?4)",
                                params![crate::state::now(), id, project, s],
                            )?;
                            drop(store);
                            core.notify();
                        }
                        Event::Done { ok, summary: s } => {
                            done = ok;
                            if !s.is_empty() {
                                summary = s;
                            }
                        }
                        Event::Limit {
                            reset_at,
                            reset_after_seconds,
                            reason,
                        } => {
                            limited = true;
                            let verified = reset_at.is_some() || reset_after_seconds.is_some();
                            let reset = limit_reset(
                                reset_at,
                                reset_after_seconds,
                                jiff::Timestamp::now(),
                                machine.limits.rate_limit_retry_seconds,
                            )?;
                            let reason = reason.unwrap_or_else(|| "Provider rate limit".into());
                            core.store()?.event(
                                Some(project),
                                "provider_limit",
                                &format!("{reason}; retry at {reset}"),
                            )?;
                            if let Some(a) =
                                run.account.as_ref().and_then(|n| machine.accounts.get(n))
                            {
                                super::pace::limit(
                                    &*core.store()?,
                                    run.account.as_deref().context("account")?,
                                    a,
                                    reset,
                                    jiff::Timestamp::now(),
                                    verified,
                                    &reason,
                                )?;
                            }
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
    forward
        .join()
        .map_err(|_| anyhow::anyhow!("stream forwarder failed"))??;
    // A redirect may have requeued this run (and a new attempt may already own it)
    // while this worker exited. Only clear the state this attempt set, and act only
    // while the run is still ours and running.
    let (status, token_now): (String, Option<String>) = core.store()?.db.query_row(
        "SELECT status,process_token FROM run WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    core.store()?.db.execute(
        "UPDATE run SET pid=NULL,process_token=NULL WHERE id=?1 AND process_token=?2",
        params![id, token.clone()],
    )?;
    if status != "running" || token_now != token {
        return Ok(None);
    }
    if limited {
        core.change(id, "interrupted", "provider limit reached; work log saved")?;
        core.change(id, "queued", "wait for account or next route")?;
        return Ok(None);
    }
    if !exit.success() || !parsed.success() || !done {
        let diagnostics =
            std::fs::read_to_string(logdir.join("holt-stderr.log")).unwrap_or_default();
        let tail: String = diagnostics
            .chars()
            .rev()
            .take(4000)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let detail = if summary.trim().is_empty() {
            tail.trim().to_owned()
        } else {
            summary
        };
        anyhow::bail!(
            "worker failed: {} (worker exit {exit}, parser exit {parsed})",
            if detail.is_empty() {
                "no completion event or diagnostic output"
            } else {
                &detail
            }
        );
    }
    Ok(Some(summary))
}

fn limit_reset(
    reset_at: Option<String>,
    reset_after_seconds: Option<u64>,
    now: jiff::Timestamp,
    fallback_seconds: u64,
) -> Result<jiff::Timestamp> {
    Ok(reset_at
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        .or_else(|| {
            reset_after_seconds
                .and_then(|s| i64::try_from(s).ok())
                .and_then(|s| now.checked_add(jiff::SignedDuration::from_secs(s)).ok())
        })
        .map(|reset| {
            if reset <= now {
                now.checked_add(jiff::SignedDuration::from_secs(1))
                    .unwrap_or(now)
            } else {
                reset
            }
        })
        .unwrap_or(
            now.checked_add(jiff::SignedDuration::from_secs(i64::try_from(
                fallback_seconds,
            )?))?,
        ))
}

/// Exec handshake: read only the argv header, leaving prompt bytes on fd 0 for the agent.
pub fn worker() -> Result<()> {
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = crate::platform::stdin_byte(&mut byte)?;
        if n == 0 {
            return Ok(());
        }
        if byte[0] == b'\n' {
            break;
        }
        ensure!(header.len() < 1_048_576, "worker header too large");
        header.push(byte[0]);
    }
    let argv: Vec<String> = serde_json::from_slice(&header)?;
    ensure!(!argv.is_empty(), "empty worker command");
    let error = holt_platform::command(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .exec();
    Err(error.into())
}

#[cfg(test)]
mod limit_tests {
    use super::*;
    #[test]
    fn an_agent_change_to_shared_git_config_is_undone_and_fails_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        crate::git::git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        let core = Foreman::open(&dir.path().join("home")).unwrap();
        let original = std::fs::read_to_string(repo.join(".git/config")).unwrap();

        // Branch tracking from a push is not a violation.
        let a = config_baseline(&core, &repo).unwrap().unwrap();
        crate::git::git(&repo, &["config", "branch.main.remote", "origin"]).unwrap();
        config_check(&core, &a).unwrap();

        // A second agent starting after the first broke the config keeps the first baseline.
        let tracked = std::fs::read_to_string(repo.join(".git/config")).unwrap();
        let a = config_baseline(&core, &repo).unwrap().unwrap();
        crate::git::git(&repo, &["config", "core.bare", "true"]).unwrap();
        crate::git::git(&repo, &["config", "user.email", "test@example.com"]).unwrap();
        let b = config_baseline(&core, &repo).unwrap().unwrap();
        let err = config_check(&core, &a).unwrap_err().to_string();
        assert!(
            err.contains("core.bare = true") && err.contains("user.email"),
            "{err}"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join(".git/config")).unwrap(),
            tracked
        );
        config_check(&core, &b).unwrap();
        assert_ne!(tracked, original);
    }
    #[test]
    fn provider_reset_uses_absolute_then_relative_then_legacy_fallback() {
        let now: jiff::Timestamp = "2026-12-01T16:35:07Z".parse().unwrap();
        let weekly = now
            .checked_add(jiff::SignedDuration::from_secs(580886))
            .unwrap();
        assert_eq!(limit_reset(None, Some(580886), now, 30).unwrap(), weekly);
        assert_eq!(
            limit_reset(None, Some(0), now, 30).unwrap(),
            now.checked_add(jiff::SignedDuration::from_secs(1)).unwrap()
        );
        assert_eq!(
            limit_reset(Some(weekly.to_string()), Some(1), now, 30).unwrap(),
            weekly
        );
        assert_eq!(
            limit_reset(Some("unknown".into()), Some(580886), now, 30).unwrap(),
            weekly
        );
        let legacy: crate::adapter::Event =
            serde_json::from_str(r#"{"t":"limit","reset_at":null}"#).unwrap();
        let crate::adapter::Event::Limit {
            reset_at,
            reset_after_seconds,
            ..
        } = legacy
        else {
            panic!("limit")
        };
        assert_eq!(
            limit_reset(reset_at, reset_after_seconds, now, 30).unwrap(),
            now.checked_add(jiff::SignedDuration::from_secs(30))
                .unwrap()
        );
    }
}
