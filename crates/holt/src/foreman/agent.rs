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
    let agent_cfg = run
        .agent
        .as_deref()
        .and_then(|name| machine.agents.get(name))
        .filter(|agent| agent.adapter == adapter_name);
    let reference = agent_cfg.and_then(|agent| agent.secret_ref.as_deref());
    let mut model_env: Vec<(String, String)> = Vec::new();
    // Forward workspace ask_frontier policy to API workers.
    model_env.push((
        "HOLT_MAX_ASK_FRONTIER".into(),
        machine.limits.ask_frontier_max_calls.to_string(),
    ));
    if let Some(ref cli) = machine.limits.ask_frontier_agent {
        let trimmed = cli.trim();
        if !trimmed.is_empty() && trimmed != "auto" {
            model_env.push(("HOLT_ASK_FRONTIER_CLI".into(), trimmed.to_string()));
        }
    }
    // Forward image generation config (`agy` default or OpenAI-compatible `/images/generations`).
    let img_cfg = &machine.image_gen;
    if img_cfg.provider == "api" {
        let gw = img_cfg
            .agent
            .as_deref()
            .and_then(|name| machine.agents.get(name));
        let gw_info = gw
            .and_then(|a| a.secret_ref.as_deref())
            .and_then(|r| crate::api::decode_secret_ref_info(r).ok());
        let base_url = img_cfg
            .base_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .or_else(|| gw_info.as_ref().map(|(u, _)| u.clone()));
        let secret_ref = img_cfg
            .secret_ref
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| gw.and_then(|a| a.secret_ref.as_deref()));
        if let Some(url) = base_url {
            model_env.push(("HOLT_IMAGE_GEN_PROVIDER".into(), "api".into()));
            model_env.push(("HOLT_IMAGE_GEN_URL".into(), url.trim().to_string()));
            if let Some(m) = img_cfg.model.as_deref().filter(|s| !s.trim().is_empty()) {
                model_env.push(("HOLT_IMAGE_GEN_MODEL".into(), m.trim().to_string()));
            }
            if let Some(sz) = img_cfg.size.as_deref().filter(|s| !s.trim().is_empty()) {
                model_env.push(("HOLT_IMAGE_GEN_SIZE".into(), sz.trim().to_string()));
            }
            if let Some(sref) = secret_ref {
                if let Some((service, account)) = sref.split_once('/') {
                    if let Ok(key) = crate::keychain::get(service, account) {
                        model_env.push(("HOLT_IMAGE_GEN_KEY".into(), key));
                    }
                }
            }
        }
    }
    if let Some(a) = agent_cfg {
        // Resolve per-model override inside a custom gateway first, falling back to gateway default.
        let model_ovr = request
            .model
            .as_deref()
            .and_then(|m| a.model_overrides.get(m));
        if let Some(v) = model_ovr.and_then(|o| o.vision).or(a.vision) {
            model_env.push(("HOLT_MODEL_VISION".into(), if v { "1" } else { "0" }.into()));
        }
        if let Some(effort) = model_ovr
            .and_then(|o| o.reasoning_effort.as_deref())
            .or(a.reasoning_effort.as_deref())
        {
            let trimmed = effort.trim();
            if !trimmed.is_empty() {
                model_env.push(("HOLT_REASONING_EFFORT".into(), trimmed.to_string()));
            }
        }
        if let Some(ctx) = model_ovr
            .and_then(|o| o.context_window)
            .or(a.context_window)
            .filter(|&v| v > 0)
        {
            model_env.push(("HOLT_CONTEXT_WINDOW".into(), ctx.to_string()));
        }
        if let Some(mot) = model_ovr
            .and_then(|o| o.max_output_tokens)
            .or(a.max_output_tokens)
            .filter(|&v| v > 0)
        {
            model_env.push(("HOLT_MAX_OUTPUT_TOKENS".into(), mot.to_string()));
        }
        if let Some(mt) = model_ovr
            .and_then(|o| o.max_turns)
            .or(a.max_turns)
            .filter(|&v| v > 0)
        {
            model_env.push(("HOLT_MAX_TURNS".into(), mt.to_string()));
        }
    }
    // Self-adapting retry budget: read any auto-bump flags written by Diagnose / unified retry
    // (or detect prior token/turn exhaustion on retries) so retries don't hit the exact same wall.
    let req_meta: serde_json::Value =
        std::fs::read_to_string(core.home.join("requests").join(format!("{id}.json")))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(serde_json::Value::Null);
    let prev_summary = run.summary.as_deref().unwrap_or("").to_ascii_lowercase();
    let bump_tokens = req_meta["auto_bump_tokens"].as_bool().unwrap_or(false)
        || (run.tries > 0
            && (prev_summary.contains("token limit") || prev_summary.contains("truncated")));
    let bump_turns = req_meta["auto_bump_turns"].as_bool().unwrap_or(false)
        || (run.tries > 0
            && (prev_summary.contains("turn limit") || prev_summary.contains("ran out of turns")));
    let force_no_think = req_meta["auto_disable_thinking"].as_bool().unwrap_or(false)
        || (run.tries >= 2
            && (prev_summary.contains("token limit") || prev_summary.contains("mid-thought")));
    if bump_tokens {
        let cur = model_env
            .iter()
            .find(|(k, _)| k == "HOLT_MAX_OUTPUT_TOKENS")
            .and_then(|(_, v)| v.parse::<u64>().ok())
            .unwrap_or(32_768);
        let raised = (cur.max(16_384).saturating_mul(2)).min(65_536);
        model_env.retain(|(k, _)| k != "HOLT_MAX_OUTPUT_TOKENS");
        model_env.push(("HOLT_MAX_OUTPUT_TOKENS".into(), raised.to_string()));
    }
    if bump_turns {
        let cur = model_env
            .iter()
            .find(|(k, _)| k == "HOLT_MAX_TURNS")
            .and_then(|(_, v)| v.parse::<u64>().ok())
            .unwrap_or(45);
        let extra = 20u64.saturating_mul(u64::from(run.tries.max(1)));
        let raised = (cur.saturating_add(extra)).min(120);
        model_env.retain(|(k, _)| k != "HOLT_MAX_TURNS");
        model_env.push(("HOLT_MAX_TURNS".into(), raised.to_string()));
    }
    if force_no_think {
        model_env.retain(|(k, _)| k != "HOLT_REASONING_EFFORT");
        model_env.push(("HOLT_REASONING_EFFORT".into(), "none".into()));
    }
    model_env.push((
        "HOLT_GUARDRAILS".into(),
        if machine.safety.block_destructive_commands {
            "1"
        } else {
            "0"
        }
        .into(),
    ));
    model_env.push((
        "HOLT_SANDBOX_WORKERS".into(),
        if machine.safety.sandbox_workers {
            "1"
        } else {
            "0"
        }
        .into(),
    ));
    if !machine.safety.extra_blocked_patterns.is_empty() {
        model_env.push((
            "HOLT_BLOCKED_PATTERNS".into(),
            machine.safety.extra_blocked_patterns.join("\n"),
        ));
    }
    let command: AgentCommand = {
        let mut pairs: Vec<(&str, &str)> = model_env
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        if let Some(reference) = reference {
            pairs.push(("HOLT_SECRET_REF", reference));
        }
        if pairs.is_empty() {
            adapter::call(adapter_name, "command", &request)?
        } else {
            adapter::call_with_env(adapter_name, "command", &request, &pairs)?
        }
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
    for (k, v) in &model_env {
        cmd.env(k, v);
    }
    cmd.envs(&command.env)
        .env("HOLT_HOME", &core.home)
        .env("HOLT_RUN_ID", id.to_string())
        .env("HOLT_WORKTREE_ID", id.to_string())
        .env(
            "HOLT_WORKTREE_PORT",
            (41000 + (id.unsigned_abs() % 5000)).to_string(),
        )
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
                                .map(|price| price.cost_with_cache(input, output, cache_read))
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
