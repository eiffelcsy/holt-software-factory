//! Managed terminal commands and background dev servers with live output capture.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{BufRead, BufReader},
    net::TcpListener,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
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
    running: bool,
    exit_code: Option<i32>,
    url: Option<String>,
    started_at: String,
    lines: VecDeque<String>,
}

#[derive(Default)]
pub struct ProcessManager {
    next_id: u64,
    procs: BTreeMap<u64, Arc<Mutex<ProcState>>>,
}

impl Drop for ProcessManager {
    fn drop(&mut self) {
        for entry in self.procs.values() {
            if let Ok(mut p) = entry.lock() {
                if p.running {
                    unsafe {
                        libc::kill(-(p.pid as i32), libc::SIGTERM);
                    }
                    p.running = false;
                }
            }
        }
    }
}

fn detect_url(line: &str) -> Option<String> {
    for token in line.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| {
            matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';' | '<' | '>')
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

    pub fn start_dev_server(
        &mut self,
        project: &str,
        repo: &Path,
        configured_cmd: Option<&str>,
        configured_url: Option<&str>,
    ) -> Result<Value> {
        // Reuse an already-running dev server for this project.
        for entry in self.procs.values().rev() {
            if let Ok(p) = entry.lock() {
                if p.project == project && p.background && p.running {
                    return Ok(snapshot_proc(&p));
                }
            }
        }
        if let Some(cmd) = configured_cmd.map(str::trim).filter(|s| !s.is_empty()) {
            let snap = self.spawn(
                project,
                repo,
                "Dev server",
                cmd,
                true,
                configured_url.map(String::from),
            )?;
            return Ok(self.wait_for_url(snap, None));
        }
        let pkg_path = repo.join("package.json");
        if let Ok(text) = std::fs::read_to_string(&pkg_path) {
            if let Ok(pkg) = serde_json::from_str::<Value>(&text) {
                if pkg["scripts"]["dev"].as_str().is_some() {
                    let port = pick_free_port()?;
                    let cmd = format!("PORT={port} npm run dev");
                    let snap = self.spawn(
                        project,
                        repo,
                        &format!("Dev server (:{port})"),
                        &cmd,
                        true,
                        None,
                    )?;
                    return Ok(self.wait_for_url(snap, Some(port)));
                }
                if pkg["scripts"]["start"].as_str().is_some() {
                    let port = pick_free_port()?;
                    let cmd = format!("PORT={port} npm start");
                    let snap = self.spawn(
                        project,
                        repo,
                        &format!("Dev server (:{port})"),
                        &cmd,
                        true,
                        None,
                    )?;
                    return Ok(self.wait_for_url(snap, Some(port)));
                }
            }
        }
        if repo.join("index.html").exists() || repo.join("public/index.html").exists() {
            let port = pick_free_port()?;
            let dir = if repo.join("index.html").exists() {
                "."
            } else {
                "public"
            };
            let cmd = format!("python3 -m http.server {port} --bind 127.0.0.1 --directory {dir}");
            let url = format!("http://127.0.0.1:{port}");
            let snap = self.spawn(
                project,
                repo,
                &format!("Local server (:{port})"),
                &cmd,
                true,
                Some(url),
            )?;
            return Ok(self.wait_for_url(snap, Some(port)));
        }
        bail!("Could not auto-detect a dev server for this project; run a custom command in the Terminal drawer.")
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
        entry
            .lock()
            .map(|p| snapshot_proc(&p))
            .unwrap_or(initial)
    }

    pub fn stop(&mut self, id: u64) -> Result<Value> {
        let entry = self.procs.get(&id).context("unknown process id")?;
        let mut p = entry
            .lock()
            .map_err(|_| anyhow::anyhow!("process lock poisoned"))?;
        if p.running {
            unsafe {
                libc::kill(-(p.pid as i32), libc::SIGTERM);
            }
            p.running = false;
            p.lines.push_back("[stopped by owner]".into());
        }
        Ok(snapshot_proc(&p))
    }

    pub fn stop_for_project(&mut self, project: &str) {
        let ids: Vec<u64> = self
            .procs
            .iter()
            .filter_map(|(id, entry)| {
                let mut p = entry.lock().ok()?;
                if p.project == project {
                    if p.running {
                        unsafe {
                            libc::kill(-(p.pid as i32), libc::SIGTERM);
                        }
                        p.running = false;
                    }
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
