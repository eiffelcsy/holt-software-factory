//! Shared external-agent execution: stream logs, usage accounting, caps and timeouts.
use super::Foreman;
use crate::{
    adapter::{self, AgentCommand, CommandRequest, Event},
    config::MachineConfig,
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
pub fn execute(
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
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("__worker")
        .current_dir(&worktree)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    for key in ["PATH", "HOME", "USER", "LANG", "TERM", "TMPDIR"] {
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
    core.store()?.db.execute(
        "UPDATE run SET pid=?2,process_token=?3 WHERE id=?1",
        params![id, pid, super::recovery::identity(pid)],
    )?;
    core.change(id, "running", "worker started")?;
    // The helper cannot exec the agent until its PID/identity and running state are durable.
    {
        let mut input = child.stdin.take().context("worker stdin")?;
        serde_json::to_writer(&mut input, &command.argv)?;
        input.write_all(b"\n")?;
        if let Some(prompt) = command.stdin {
            input.write_all(prompt.as_bytes())?;
        }
    }
    let mut parser_command = Command::new(adapter::executable(adapter_name));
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
                            if tokens > budget && budget < 100_000_000 {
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
                            core.store()?.db.execute(
                                "UPDATE run SET summary=?2 WHERE id=?1",
                                params![id, summary],
                            )?;
                            core.store()?.event(Some(project), "progress", &summary)?;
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
                        } => {
                            limited = true;
                            let reset =
                                limit_reset(reset_at, reset_after_seconds, jiff::Timestamp::now())?;
                            if let Some(a) =
                                run.account.as_ref().and_then(|n| machine.accounts.get(n))
                            {
                                super::pace::limit(
                                    &*core.store()?,
                                    run.account.as_deref().context("account")?,
                                    a,
                                    reset,
                                    jiff::Timestamp::now(),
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
    core.store()?.db.execute(
        "UPDATE run SET pid=NULL,process_token=NULL WHERE id=?1",
        [id],
    )?;
    let current = core
        .store()?
        .runs(false)?
        .into_iter()
        .find(|r| r.id == id)
        .context("run missing")?;
    if current.status != "running" {
        return Ok(None);
    }
    if limited {
        core.change(id, "interrupted", "account limit hit; work log saved")?;
        core.change(id, "queued", "wait for account or next route")?;
        return Ok(None);
    }
    ensure!(
        exit.success() && parsed.success() && done,
        "worker failed: {summary}"
    );
    Ok(Some(summary))
}

fn limit_reset(
    reset_at: Option<String>,
    reset_after_seconds: Option<u64>,
    now: jiff::Timestamp,
) -> Result<jiff::Timestamp> {
    Ok(reset_at
        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        .or_else(|| {
            reset_after_seconds
                .and_then(|s| i64::try_from(s).ok())
                .and_then(|s| now.checked_add(jiff::SignedDuration::from_secs(s)).ok())
        })
        .unwrap_or(now.checked_add(jiff::SignedDuration::from_hours(5))?))
}

/// Exec handshake: read only the argv header, leaving prompt bytes on fd 0 for the agent.
pub fn worker() -> Result<()> {
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = unsafe { libc::read(libc::STDIN_FILENO, byte.as_mut_ptr().cast(), 1) };
        if n == 0 {
            return Ok(());
        }
        if n < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        if byte[0] == b'\n' {
            break;
        }
        ensure!(header.len() < 1_048_576, "worker header too large");
        header.push(byte[0]);
    }
    let argv: Vec<String> = serde_json::from_slice(&header)?;
    ensure!(!argv.is_empty(), "empty worker command");
    let error = Command::new(&argv[0])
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
    fn provider_reset_uses_absolute_then_relative_then_legacy_fallback() {
        let now: jiff::Timestamp = "2026-12-01T16:35:07Z".parse().unwrap();
        let weekly = now
            .checked_add(jiff::SignedDuration::from_secs(580886))
            .unwrap();
        assert_eq!(limit_reset(None, Some(580886), now).unwrap(), weekly);
        assert_eq!(
            limit_reset(Some(weekly.to_string()), Some(1), now).unwrap(),
            weekly
        );
        assert_eq!(
            limit_reset(Some("unknown".into()), Some(580886), now).unwrap(),
            weekly
        );
        let legacy: crate::adapter::Event =
            serde_json::from_str(r#"{"t":"limit","reset_at":null}"#).unwrap();
        let crate::adapter::Event::Limit {
            reset_at,
            reset_after_seconds,
        } = legacy
        else {
            panic!("limit")
        };
        assert_eq!(
            limit_reset(reset_at, reset_after_seconds, now).unwrap(),
            now.checked_add(jiff::SignedDuration::from_hours(5))
                .unwrap()
        );
    }
}
