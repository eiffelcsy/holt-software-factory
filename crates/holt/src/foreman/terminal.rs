//! Managed terminal commands and background dev servers with live output capture.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const MAX_LOG_LINES: usize = 300;
const MAX_PROCS_PER_PROJECT: usize = 20;

struct ProcState {
    id: u64,
    project: String,
    label: String,
    command: String,
    background: bool,
    pid: u32,
    builtin_port: Option<u16>,
    shutdown: Option<Arc<AtomicBool>>,
    running: bool,
    exit_code: Option<i32>,
    url: Option<String>,
    started_at: String,
    lines: VecDeque<String>,
}

fn terminate_proc(p: &mut ProcState) {
    if !p.running {
        return;
    }
    if let Some(flag) = &p.shutdown {
        flag.store(true, Ordering::SeqCst);
        if let Some(port) = p.builtin_port {
            let _ = TcpStream::connect(("127.0.0.1", port));
        }
    } else if p.pid > 0 {
        let pgid = -(p.pid as i32);
        unsafe {
            libc::kill(pgid, libc::SIGTERM);
        }
        // Wait briefly so the port is released before an immediate restart, escalating to SIGKILL if needed.
        let deadline = Instant::now() + Duration::from_millis(400);
        while Instant::now() < deadline {
            let alive = unsafe { libc::kill(pgid, 0) == 0 };
            if !alive {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let still_alive = unsafe { libc::kill(pgid, 0) == 0 };
        if still_alive {
            unsafe {
                libc::kill(pgid, libc::SIGKILL);
            }
        }
    }
    p.running = false;
}

fn looks_like_dev_server_cmd(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    lower.contains("run dev")
        || lower.contains("npm start")
        || lower.contains("pnpm dev")
        || lower.contains("yarn dev")
        || lower.contains("bun dev")
        || lower.contains("vite")
        || lower.contains("next dev")
        || lower.contains("astro dev")
        || lower.contains("http.server")
        || lower.contains("static-server")
        || lower.contains("uvicorn")
        || lower.contains("flask run")
}

#[derive(Default)]
pub struct ProcessManager {
    next_id: u64,
    procs: BTreeMap<u64, Arc<Mutex<ProcState>>>,
    starting_dev: BTreeSet<String>,
}

impl Drop for ProcessManager {
    fn drop(&mut self) {
        for entry in self.procs.values() {
            if let Ok(mut p) = entry.lock() {
                terminate_proc(&mut p);
            }
        }
    }
}

fn detect_url(line: &str) -> Option<String> {
    for token in line.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';' | '<' | '>'
            )
        });
        if cleaned.starts_with("http://localhost:")
            || cleaned.starts_with("http://127.0.0.1:")
            || cleaned.starts_with("http://0.0.0.0:")
            || cleaned.starts_with("http://[::1]:")
            || cleaned.starts_with("https://localhost:")
        {
            return Some(
                cleaned
                    .replace("http://0.0.0.0:", "http://127.0.0.1:")
                    .replace("http://[::1]:", "http://127.0.0.1:"),
            );
        }
    }
    None
}

fn pick_free_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("bind ephemeral port")?;
    Ok(listener.local_addr()?.port())
}

fn snapshot_proc(p: &ProcState) -> Value {
    let tail: Vec<&str> = p.lines.iter().map(String::as_str).collect();
    json!({
        "id": p.id,
        "project": p.project,
        "label": p.label,
        "command": p.command,
        "background": p.background,
        "pid": p.pid,
        "running": p.running,
        "exit_code": p.exit_code,
        "url": p.url,
        "started_at": p.started_at,
        "output": tail.join("\n"),
    })
}

impl ProcessManager {
    pub fn spawn(
        &mut self,
        project: &str,
        cwd: &Path,
        label: &str,
        command: &str,
        background: bool,
        preset_url: Option<String>,
    ) -> Result<Value> {
        let trimmed = command.trim();
        ensure!(!trimmed.is_empty(), "command cannot be empty");
        // Deduplicate identical already-running commands for the same project so concurrent
        // UI / Copilot / Command calls never spawn colliding duplicates.
        for entry in self.procs.values().rev() {
            if let Ok(p) = entry.lock() {
                if p.project == project && p.running && p.command == trimmed {
                    return Ok(snapshot_proc(&p));
                }
            }
        }
        // Merge stderr into stdout so one reader thread captures ordered terminal output.
        let wrapped = format!("({trimmed}) 2>&1");
        let mut child = Command::new("sh")
            .args(["-c", &wrapped])
            .current_dir(cwd)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("spawn terminal command: {trimmed}"))?;
        let pid = child.id();
        let stdout = child.stdout.take().context("capture stdout")?;

        self.next_id += 1;
        let id = self.next_id;
        let state = Arc::new(Mutex::new(ProcState {
            id,
            project: project.to_string(),
            label: label.to_string(),
            command: trimmed.to_string(),
            background,
            pid,
            builtin_port: None,
            shutdown: None,
            running: true,
            exit_code: None,
            url: preset_url,
            started_at: crate::state::now(),
            lines: VecDeque::new(),
        }));
        self.procs.insert(id, state.clone());
        self.prune_project(project);

        let reader_state = state.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(mut p) = reader_state.lock() {
                    if p.url.is_none() {
                        if let Some(u) = detect_url(&line) {
                            p.url = Some(u);
                        }
                    }
                    if p.lines.len() >= MAX_LOG_LINES {
                        p.lines.pop_front();
                    }
                    p.lines.push_back(line);
                }
            }
            let code = child.wait().ok().and_then(|s| s.code());
            if let Ok(mut p) = reader_state.lock() {
                p.running = false;
                p.exit_code = code;
            }
        });

        let snap = state
            .lock()
            .map_err(|_| anyhow::anyhow!("process lock poisoned"))?;
        Ok(snapshot_proc(&snap))
    }

    pub fn active_dev_server(&self, project: &str) -> Option<Value> {
        for entry in self.procs.values().rev() {
            if let Ok(p) = entry.lock() {
                if p.project == project
                    && p.running
                    && (p.background || (p.url.is_some() && looks_like_dev_server_cmd(&p.command)))
                {
                    return Some(snapshot_proc(&p));
                }
            }
        }
        None
    }

    pub fn active_dev_server_url(&self, project: &str) -> Option<String> {
        self.active_dev_server(project)
            .and_then(|v| v["url"].as_str().map(String::from))
    }

    pub fn stop_dev_server(&mut self, project: &str) -> usize {
        let mut stopped = 0usize;
        for entry in self.procs.values() {
            if let Ok(mut p) = entry.lock() {
                if p.project == project
                    && p.running
                    && (p.background || looks_like_dev_server_cmd(&p.command))
                {
                    terminate_proc(&mut p);
                    p.lines.push_back("[dev server stopped]".into());
                    stopped += 1;
                }
            }
        }
        stopped
    }

    pub fn start_dev_server(
        &mut self,
        project: &str,
        repo: &Path,
        configured_cmd: Option<&str>,
        configured_url: Option<&str>,
    ) -> Result<Value> {
        // Reuse an already-running dev server for this project (background or terminal dev command).
        if let Some(existing) = self.active_dev_server(project) {
            return Ok(existing);
        }
        if let Some(cmd) = configured_cmd.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(why) = detect_broken_script(repo, cmd) {
                if let Some((rel, root)) = detect_static_root(repo) {
                    return self.spawn_static_server(
                        project,
                        &root,
                        rel,
                        &format!("configured command `{cmd}` broken ({why})"),
                    );
                }
            }
            let snap = self.spawn(
                project,
                repo,
                "Dev server",
                cmd,
                true,
                configured_url.map(String::from),
            )?;
            let waited = self.wait_for_url(snap, None);
            if !waited["running"].as_bool().unwrap_or(false) && waited["url"].is_null() {
                if let Some((rel, root)) = detect_static_root(repo) {
                    return self.spawn_static_server(
                        project,
                        &root,
                        rel,
                        &format!("configured command `{cmd}` exited during startup"),
                    );
                }
            }
            return Ok(waited);
        }
        let pkg_path = repo.join("package.json");
        if let Ok(text) = std::fs::read_to_string(&pkg_path) {
            if let Ok(pkg) = serde_json::from_str::<Value>(&text) {
                let script_entry = pkg["scripts"]["dev"]
                    .as_str()
                    .map(|s| ("dev", s, "npm run dev"))
                    .or_else(|| {
                        pkg["scripts"]["start"]
                            .as_str()
                            .map(|s| ("start", s, "npm start"))
                    });
                if let Some((script_name, script_body, npm_cmd)) = script_entry {
                    if let Some(why) = detect_broken_script(repo, script_body) {
                        if let Some((rel, root)) = detect_static_root(repo) {
                            return self.spawn_static_server(
                                project,
                                &root,
                                rel,
                                &format!("`{script_name}` script `{script_body}` broken ({why})"),
                            );
                        }
                    }
                    let port = pick_free_port()?;
                    let cmd = format!("PORT={port} {npm_cmd}");
                    let snap = self.spawn(
                        project,
                        repo,
                        &format!("Dev server (:{port})"),
                        &cmd,
                        true,
                        None,
                    )?;
                    let waited = self.wait_for_url(snap, Some(port));
                    if !waited["running"].as_bool().unwrap_or(false) && waited["url"].is_null() {
                        if let Some((rel, root)) = detect_static_root(repo) {
                            return self.spawn_static_server(
                                project,
                                &root,
                                rel,
                                &format!("`{script_name}` script exited during startup"),
                            );
                        }
                    }
                    return Ok(waited);
                }
            }
        }
        if let Some((rel, root)) = detect_static_root(repo) {
            return self.spawn_static_server(
                project,
                &root,
                rel,
                "no dev/start script in package.json",
            );
        }
        bail!("Could not auto-detect a dev server for this project; run a custom command in the Terminal drawer.")
    }

    fn spawn_static_server(
        &mut self,
        project: &str,
        root_dir: &Path,
        rel_dir: &str,
        reason: &str,
    ) -> Result<Value> {
        let canonical_root = std::fs::canonicalize(root_dir)
            .with_context(|| format!("resolve static server root {}", root_dir.display()))?;
        let listener = TcpListener::bind("127.0.0.1:0").context("bind static server port")?;
        let port = listener.local_addr()?.port();
        let url = format!("http://127.0.0.1:{port}");
        let shutdown = Arc::new(AtomicBool::new(false));

        self.next_id += 1;
        let id = self.next_id;
        let mut initial_lines = VecDeque::new();
        initial_lines.push_back(format!(
            "[holt] Start script missing or failed ({reason}); serving static files from {rel_dir} on http://localhost:{port}"
        ));
        let state = Arc::new(Mutex::new(ProcState {
            id,
            project: project.to_string(),
            label: format!("Static server (:{port})"),
            command: format!("holt static-server {rel_dir} --port {port}"),
            background: true,
            pid: 0,
            builtin_port: Some(port),
            shutdown: Some(shutdown.clone()),
            running: true,
            exit_code: None,
            url: Some(url),
            started_at: crate::state::now(),
            lines: initial_lines,
        }));
        self.procs.insert(id, state.clone());
        self.prune_project(project);

        let thread_state = state.clone();
        std::thread::spawn(move || {
            for incoming in listener.incoming() {
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = incoming else {
                    if shutdown.load(Ordering::SeqCst) {
                        break;
                    }
                    continue;
                };
                let root = canonical_root.clone();
                std::thread::spawn(move || {
                    let _ = handle_static_request(stream, &root);
                });
            }
            if let Ok(mut p) = thread_state.lock() {
                p.running = false;
                p.exit_code = Some(0);
            }
        });

        let snap = state
            .lock()
            .map_err(|_| anyhow::anyhow!("process lock poisoned"))?;
        Ok(snapshot_proc(&snap))
    }

    fn wait_for_url(&self, initial: Value, hint_port: Option<u16>) -> Value {
        let Some(id) = initial["id"].as_u64() else {
            return initial;
        };
        let Some(entry) = self.procs.get(&id).cloned() else {
            return initial;
        };
        for _ in 0..25 {
            if let Ok(mut p) = entry.lock() {
                if !p.running {
                    return snapshot_proc(&p);
                }
                if p.url.is_some() {
                    return snapshot_proc(&p);
                }
                if let Some(port) = hint_port {
                    if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                        p.url = Some(format!("http://127.0.0.1:{port}"));
                        return snapshot_proc(&p);
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        entry.lock().map(|p| snapshot_proc(&p)).unwrap_or(initial)
    }

    pub fn stop(&mut self, id: u64) -> Result<Value> {
        let Some(entry) = self.procs.get(&id) else {
            return Ok(json!({ "id": id, "running": false, "already_stopped": true }));
        };
        let mut p = entry
            .lock()
            .map_err(|_| anyhow::anyhow!("process lock poisoned"))?;
        if p.running {
            terminate_proc(&mut p);
            p.lines.push_back("[stopped by owner]".into());
        }
        Ok(snapshot_proc(&p))
    }

    fn wait_proc_entry(
        entry: &Arc<Mutex<ProcState>>,
        hint_port: Option<u16>,
        fallback: Value,
    ) -> Value {
        for _ in 0..25 {
            if let Ok(mut p) = entry.lock() {
                if !p.running || p.url.is_some() {
                    return snapshot_proc(&p);
                }
                if let Some(port) = hint_port {
                    if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                        p.url = Some(format!("http://127.0.0.1:{port}"));
                        return snapshot_proc(&p);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        entry.lock().map(|p| snapshot_proc(&p)).unwrap_or(fallback)
    }
}

/// Concurrent-safe, non-blocking dev server starter shared by UI, Project Copilot, and Command Chat.
/// Releases the global `ProcessManager` mutex while waiting for the server URL so `ui_snapshot`
/// never stalls, and deduplicates simultaneous start calls for the same project.
pub fn start_dev_server_shared(
    pm: &Mutex<ProcessManager>,
    project: &str,
    repo: &Path,
    configured_cmd: Option<&str>,
    configured_url: Option<&str>,
) -> Result<Value> {
    struct StartingGuard<'a> {
        pm: &'a Mutex<ProcessManager>,
        project: String,
    }
    impl Drop for StartingGuard<'_> {
        fn drop(&mut self) {
            if let Ok(mut mgr) = self.pm.lock() {
                mgr.starting_dev.remove(&self.project);
            }
        }
    }

    // 1. Wait briefly if another caller (e.g. UI + Copilot concurrently) is already starting this project's server.
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let mut mgr = pm
            .lock()
            .map_err(|_| anyhow::anyhow!("process lock poisoned"))?;
        if let Some(existing) = mgr.active_dev_server(project) {
            return Ok(existing);
        }
        if !mgr.starting_dev.contains(project) || Instant::now() >= deadline {
            mgr.starting_dev.insert(project.to_string());
            break;
        }
        drop(mgr);
        std::thread::sleep(Duration::from_millis(80));
    }
    let _guard = StartingGuard {
        pm,
        project: project.to_string(),
    };

    // 2. Spawn under lock, then drop lock before polling for URL readiness.
    enum Spawned {
        Ready(Value),
        Wait {
            entry: Arc<Mutex<ProcState>>,
            initial: Value,
            hint_port: Option<u16>,
            fallback_reason: String,
        },
    }

    let plan: Spawned = {
        let mut mgr = pm
            .lock()
            .map_err(|_| anyhow::anyhow!("process lock poisoned"))?;
        if let Some(existing) = mgr.active_dev_server(project) {
            Spawned::Ready(existing)
        } else if let Some(cmd) = configured_cmd.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(why) = detect_broken_script(repo, cmd) {
                if let Some((rel, root)) = detect_static_root(repo) {
                    Spawned::Ready(mgr.spawn_static_server(
                        project,
                        &root,
                        rel,
                        &format!("configured command `{cmd}` broken ({why})"),
                    )?)
                } else {
                    let snap = mgr.spawn(
                        project,
                        repo,
                        "Dev server",
                        cmd,
                        true,
                        configured_url.map(String::from),
                    )?;
                    let id = snap["id"].as_u64().unwrap_or(0);
                    let entry = mgr.procs.get(&id).cloned();
                    match entry {
                        Some(entry) => Spawned::Wait {
                            entry,
                            initial: snap,
                            hint_port: None,
                            fallback_reason: format!(
                                "configured command `{cmd}` exited during startup"
                            ),
                        },
                        None => Spawned::Ready(snap),
                    }
                }
            } else {
                let snap = mgr.spawn(
                    project,
                    repo,
                    "Dev server",
                    cmd,
                    true,
                    configured_url.map(String::from),
                )?;
                let id = snap["id"].as_u64().unwrap_or(0);
                let entry = mgr.procs.get(&id).cloned();
                match entry {
                    Some(entry) => Spawned::Wait {
                        entry,
                        initial: snap,
                        hint_port: None,
                        fallback_reason: format!(
                            "configured command `{cmd}` exited during startup"
                        ),
                    },
                    None => Spawned::Ready(snap),
                }
            }
        } else {
            let pkg_path = repo.join("package.json");
            let mut from_pkg: Option<Spawned> = None;
            if let Ok(text) = std::fs::read_to_string(&pkg_path) {
                if let Ok(pkg) = serde_json::from_str::<Value>(&text) {
                    let script_entry = pkg["scripts"]["dev"]
                        .as_str()
                        .map(|s| ("dev", s, "npm run dev"))
                        .or_else(|| {
                            pkg["scripts"]["start"]
                                .as_str()
                                .map(|s| ("start", s, "npm start"))
                        });
                    if let Some((script_name, script_body, npm_cmd)) = script_entry {
                        if let Some(why) = detect_broken_script(repo, script_body) {
                            if let Some((rel, root)) = detect_static_root(repo) {
                                from_pkg = Some(Spawned::Ready(mgr.spawn_static_server(
                                    project,
                                    &root,
                                    rel,
                                    &format!(
                                        "`{script_name}` script `{script_body}` broken ({why})"
                                    ),
                                )?));
                            }
                        }
                        if from_pkg.is_none() {
                            let port = pick_free_port()?;
                            let cmd = format!("PORT={port} {npm_cmd}");
                            let snap = mgr.spawn(
                                project,
                                repo,
                                &format!("Dev server (:{port})"),
                                &cmd,
                                true,
                                None,
                            )?;
                            let id = snap["id"].as_u64().unwrap_or(0);
                            from_pkg = Some(match mgr.procs.get(&id).cloned() {
                                Some(entry) => Spawned::Wait {
                                    entry,
                                    initial: snap,
                                    hint_port: Some(port),
                                    fallback_reason: format!(
                                        "`{script_name}` script exited during startup"
                                    ),
                                },
                                None => Spawned::Ready(snap),
                            });
                        }
                    }
                }
            }
            if let Some(s) = from_pkg {
                s
            } else if let Some((rel, root)) = detect_static_root(repo) {
                Spawned::Ready(mgr.spawn_static_server(
                    project,
                    &root,
                    rel,
                    "no dev/start script in package.json",
                )?)
            } else {
                bail!("Could not auto-detect a dev server for this project; run a custom command in the Terminal drawer.")
            }
        }
    };

    match plan {
        Spawned::Ready(v) => Ok(v),
        Spawned::Wait {
            entry,
            initial,
            hint_port,
            fallback_reason,
        } => {
            let waited = ProcessManager::wait_proc_entry(&entry, hint_port, initial);
            if !waited["running"].as_bool().unwrap_or(false) && waited["url"].is_null() {
                if let Some((rel, root)) = detect_static_root(repo) {
                    let mut mgr = pm
                        .lock()
                        .map_err(|_| anyhow::anyhow!("process lock poisoned"))?;
                    return mgr.spawn_static_server(project, &root, rel, &fallback_reason);
                }
            }
            Ok(waited)
        }
    }
}

impl ProcessManager {
    pub fn stop_for_project(&mut self, project: &str) {
        let ids: Vec<u64> = self
            .procs
            .iter()
            .filter_map(|(id, entry)| {
                let mut p = entry.lock().ok()?;
                if p.project == project {
                    terminate_proc(&mut p);
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for id in ids {
            self.procs.remove(&id);
        }
    }

    pub fn clear_finished(&mut self, project: &str) -> usize {
        let ids: Vec<u64> = self
            .procs
            .iter()
            .filter_map(|(id, entry)| {
                let p = entry.lock().ok()?;
                if p.project == project && !p.running {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        let n = ids.len();
        for id in ids {
            self.procs.remove(&id);
        }
        n
    }

    pub fn list(&self, project: &str) -> (Vec<Value>, usize) {
        let mut out = Vec::new();
        let mut running = 0usize;
        for entry in self.procs.values().rev() {
            if let Ok(p) = entry.lock() {
                if p.project == project {
                    if p.running {
                        running += 1;
                    }
                    out.push(snapshot_proc(&p));
                }
            }
        }
        (out, running)
    }

    fn prune_project(&mut self, project: &str) {
        let mut finished: Vec<u64> = self
            .procs
            .iter()
            .filter_map(|(&id, entry)| {
                let p = entry.lock().ok()?;
                (p.project == project && !p.running).then_some(id)
            })
            .collect();
        while self
            .procs
            .values()
            .filter(|e| e.lock().is_ok_and(|p| p.project == project))
            .count()
            > MAX_PROCS_PER_PROJECT
        {
            if let Some(old_id) = finished.first().copied() {
                finished.remove(0);
                self.procs.remove(&old_id);
            } else {
                break;
            }
        }
    }
}

fn detect_static_root(repo: &Path) -> Option<(&'static str, PathBuf)> {
    if repo.join("index.html").is_file() {
        return Some((".", repo.to_path_buf()));
    }
    let dist = repo.join("dist");
    if dist.join("index.html").is_file() {
        return Some(("dist", dist));
    }
    let public = repo.join("public");
    if public.join("index.html").is_file() {
        return Some(("public", public));
    }
    None
}

fn detect_broken_script(repo: &Path, script: &str) -> Option<String> {
    let trimmed = script.trim();
    if trimmed.is_empty() {
        return Some("empty script".into());
    }
    // Skip shell chains/pipelines/subshells — let them execute and rely on startup-exit fallback.
    if trimmed.contains("&&")
        || trimmed.contains("||")
        || trimmed.contains(';')
        || trimmed.contains('|')
        || trimmed.contains('$')
        || trimmed.contains('`')
    {
        return None;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let mut i = 0;
    // Skip leading KEY=VALUE env assignments.
    while i < tokens.len() && tokens[i].contains('=') && !tokens[i].starts_with('-') {
        i += 1;
    }
    let bin = *tokens.get(i)?;
    let args = &tokens[i + 1..];
    match bin {
        "node" => {
            for &arg in args {
                if matches!(arg, "-e" | "--eval" | "-p" | "--print" | "-r" | "--require") {
                    return None;
                }
                if arg.starts_with('-') {
                    continue;
                }
                let target = arg.trim_matches(|c| c == '"' || c == '\'');
                if target.is_empty() {
                    return None;
                }
                let exists = repo.join(target).exists()
                    || repo.join(format!("{target}.js")).exists()
                    || repo.join(format!("{target}.mjs")).exists()
                    || repo.join(format!("{target}.cjs")).exists();
                return if exists {
                    None
                } else {
                    Some(format!("{target} not found"))
                };
            }
            None
        }
        "python" | "python3" => {
            for &arg in args {
                if matches!(arg, "-m" | "-c") {
                    return None;
                }
                if arg.starts_with('-') {
                    continue;
                }
                let target = arg.trim_matches(|c| c == '"' || c == '\'');
                if target.is_empty() {
                    return None;
                }
                return if repo.join(target).exists() {
                    None
                } else {
                    Some(format!("{target} not found"))
                };
            }
            None
        }
        _ => None,
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn mime_type_for_path(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs" | "cjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map" | "webmanifest") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("avif") => "image/avif",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        Some("m4a") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("wasm") => "application/wasm",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !head_only && !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()
}

fn handle_static_request(mut stream: TcpStream, canonical_root: &Path) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf)?;
    if n == 0 {
        return Ok(());
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let Some(first_line) = req.lines().next() else {
        return write_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            b"Bad Request",
            false,
        );
    };
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");
    let head_only = match method {
        "GET" => false,
        "HEAD" => true,
        _ => {
            return write_http_response(
                &mut stream,
                "405 Method Not Allowed",
                "text/plain; charset=utf-8",
                b"Method Not Allowed",
                false,
            );
        }
    };
    let path_part = raw_target
        .split('#')
        .next()
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/");
    let Some(decoded) = percent_decode(path_part) else {
        return write_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            b"Bad Request",
            head_only,
        );
    };
    if decoded.contains('\0') || decoded.contains('\\') || decoded.split('/').any(|seg| seg == "..")
    {
        return write_http_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            b"Forbidden",
            head_only,
        );
    }
    let rel = decoded.trim_start_matches('/');
    let mut candidate = if rel.is_empty() {
        canonical_root.join("index.html")
    } else {
        canonical_root.join(rel)
    };
    if candidate.is_dir() {
        candidate = candidate.join("index.html");
    }
    if !candidate.exists() {
        return write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Not Found",
            head_only,
        );
    }
    let Ok(canonical_target) = std::fs::canonicalize(&candidate) else {
        return write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Not Found",
            head_only,
        );
    };
    if !canonical_target.starts_with(canonical_root) || !canonical_target.is_file() {
        return write_http_response(
            &mut stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            b"Forbidden",
            head_only,
        );
    }
    let Ok(body) = std::fs::read(&canonical_target) else {
        return write_http_response(
            &mut stream,
            "500 Internal Server Error",
            "text/plain; charset=utf-8",
            b"Internal Server Error",
            head_only,
        );
    };
    let mime = mime_type_for_path(&canonical_target);
    write_http_response(&mut stream, "200 OK", mime, &body, head_only)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn http_get(url: &str, raw_path: &str) -> (u16, String, String) {
        let addr = url.strip_prefix("http://").expect("http url");
        let mut stream = TcpStream::connect(addr).expect("connect static server");
        let req = format!("GET {raw_path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).expect("write request");
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).expect("read response");
        let text = String::from_utf8_lossy(&resp).into_owned();
        let (headers, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let status = headers
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, headers.to_string(), body.to_string())
    }

    #[test]
    fn static_fallback_no_package_json_serves_root_js_and_blocks_traversal() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("index.html"),
            "<!doctype html><script type=\"module\" src=\"/app.js\"></script>",
        )
        .unwrap();
        std::fs::write(dir.path().join("app.js"), "export const ok = 42;").unwrap();

        let mut pm = ProcessManager::default();
        let snap = pm
            .start_dev_server("demo", dir.path(), None, None)
            .expect("start static server");
        assert_eq!(snap["running"], true);
        let url = snap["url"].as_str().expect("server url");
        assert!(
            snap["output"]
                .as_str()
                .unwrap_or("")
                .contains("[holt] Start script missing or failed"),
            "expected fallback log line, got: {}",
            snap["output"]
        );

        let (status, headers, body) = http_get(url, "/");
        assert_eq!(status, 200);
        assert!(headers
            .to_ascii_lowercase()
            .contains("content-type: text/html"));
        assert!(headers
            .to_ascii_lowercase()
            .contains("cache-control: no-cache"));
        assert!(body.contains("app.js"));

        let (js_status, js_headers, js_body) = http_get(url, "/app.js");
        assert_eq!(js_status, 200);
        assert!(
            js_headers
                .to_ascii_lowercase()
                .contains("content-type: application/javascript; charset=utf-8"),
            "expected application/javascript MIME type, got: {js_headers}"
        );
        assert_eq!(js_body, "export const ok = 42;");

        let (trav_status, _, _) = http_get(url, "/../etc/passwd");
        assert!(
            trav_status == 403 || trav_status == 404,
            "expected 403/404 for path traversal, got {trav_status}"
        );
        let (enc_trav_status, _, _) = http_get(url, "/%2e%2e/etc/passwd");
        assert!(
            enc_trav_status == 403 || enc_trav_status == 404,
            "expected 403/404 for encoded path traversal, got {enc_trav_status}"
        );

        let id = snap["id"].as_u64().unwrap();
        let stopped = pm.stop(id).expect("stop static server");
        assert_eq!(stopped["running"], false);
    }

    #[test]
    fn static_fallback_broken_node_start_script_falls_back_immediately() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("index.html"), "<h1>Hello Static</h1>").unwrap();
        std::fs::write(
            dir.path().join("package.json"),
            r#"{"name":"static-app","scripts":{"start":"node server.js"}}"#,
        )
        .unwrap();

        let mut pm = ProcessManager::default();
        let snap = pm
            .start_dev_server("broken-start", dir.path(), None, None)
            .expect("start fallback server");
        assert_eq!(snap["running"], true);
        let url = snap["url"].as_str().expect("server url");
        assert!(
            snap["output"]
                .as_str()
                .unwrap_or("")
                .contains("server.js not found"),
            "expected broken script reason in output, got: {}",
            snap["output"]
        );

        let (status, _, body) = http_get(url, "/");
        assert_eq!(status, 200);
        assert_eq!(body, "<h1>Hello Static</h1>");

        let id = snap["id"].as_u64().unwrap();
        let stopped = pm.stop(id).expect("stop static server");
        assert_eq!(stopped["running"], false);
    }

    #[test]
    fn static_fallback_activates_when_start_command_exits_immediately() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("dist")).unwrap();
        std::fs::write(dir.path().join("dist/index.html"), "<h1>Dist App</h1>").unwrap();

        let mut pm = ProcessManager::default();
        let snap = pm
            .start_dev_server("crash-on-start", dir.path(), Some("exit 1"), None)
            .expect("start fallback after crash");
        assert_eq!(snap["running"], true);
        let url = snap["url"].as_str().expect("server url");
        assert!(
            snap["output"]
                .as_str()
                .unwrap_or("")
                .contains("serving static files from dist"),
            "expected dist fallback log, got: {}",
            snap["output"]
        );
        let (status, _, body) = http_get(url, "/");
        assert_eq!(status, 200);
        assert_eq!(body, "<h1>Dist App</h1>");

        let id = snap["id"].as_u64().unwrap();
        let stopped = pm.stop(id).expect("stop static server");
        assert_eq!(stopped["running"], false);
    }
}
