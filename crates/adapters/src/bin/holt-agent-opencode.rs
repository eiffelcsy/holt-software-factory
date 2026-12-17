//! Native direct OpenAI-compatible API runner (replaces external opencode CLI overhead).
//! The API key stays in macOS Keychain; the foreman passes it in-memory as HOLT_CUSTOM_API_KEY
//! and this binary sends it directly to the user's configured HTTPS endpoint with zero third-party
//! proxies, zero telemetry, and <50ms startup.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::io::{self, BufRead, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

const MAX_TOOL_OUTPUT: usize = 12_000;
const MAX_READ_BYTES: usize = 28_000;

/// Decodes `dev.holt.custom.v2.<hex endpoint>/v2/<id>/<model>` into (base URL, model).
fn connection(reference: &str) -> Result<(String, String)> {
    let (service, account) = reference
        .split_once('/')
        .context("secret reference must be service/account")?;
    let encoded = service
        .strip_prefix("dev.holt.custom.")
        .context("invalid custom connection")?;
    let encoded = encoded.strip_prefix("v2.").unwrap_or(encoded);
    ensure!(encoded.len() % 2 == 0, "invalid custom endpoint encoding");
    let bytes = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let url = String::from_utf8(bytes)?;
    let parsed = url::Url::parse(&url).context("invalid endpoint")?;
    ensure!(
        parsed.scheme() == "https"
            && parsed.host().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.fragment().is_none(),
        "custom endpoint must be a credential-free HTTPS URL"
    );
    let model = account
        .strip_prefix("v2/")
        .and_then(|value| value.split_once('/'))
        .or_else(|| account.split_once('-'))
        .map(|(_, model)| model)
        .unwrap_or("");
    ensure!(!model.is_empty(), "custom provider model is missing");
    let base = url
        .trim_end_matches('/')
        .trim_end_matches("/chat/completions")
        .to_string();
    Ok((base, model.to_string()))
}

fn command(v: &Value) -> Result<Value> {
    let reference =
        std::env::var("HOLT_SECRET_REF").context("custom Keychain reference missing")?;
    let (base, stored) = connection(&reference)?;
    let model = v["model"]
        .as_str()
        .filter(|name| !name.is_empty())
        .unwrap_or(&stored);
    let prompt = fs::read_to_string(v["prompt_file"].as_str().context("prompt_file")?)?;
    let worktree = v["worktree"].as_str().unwrap_or(".");
    let writes = v["allow"]["write"]
        .as_array()
        .is_some_and(|paths| !paths.is_empty());
    let has_shell = v["allow"]["shell"]
        .as_array()
        .is_some_and(|cmds| !cmds.is_empty());
    let max_turns = v["caps"]["max_turns"].as_u64().unwrap_or(0);

    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(String::from))
        .unwrap_or_else(|| "holt-agent-opencode".to_string());

    let mut argv = vec![
        exe,
        "run-native".into(),
        "--base-url".into(),
        base,
        "--worktree".into(),
        worktree.into(),
        "--model".into(),
        model.into(),
        "--writes".into(),
        if writes { "1" } else { "0" }.into(),
        "--shell".into(),
        if has_shell { "1" } else { "0" }.into(),
        "--max-turns".into(),
        max_turns.to_string(),
    ];
    for (key, flag, fallback) in [
        ("response_max_tokens", "--max-output-tokens", 0),
        ("request_timeout_seconds", "--request-timeout", 0),
        ("request_connect_timeout_seconds", "--connect-timeout", 30),
        ("request_retries", "--request-retries", 3),
    ] {
        argv.extend([
            flag.into(),
            v["caps"][key].as_u64().unwrap_or(fallback).to_string(),
        ]);
    }
    Ok(json!({
        "argv": argv,
        "env": {},
        "stdin": prompt
    }))
}

/// Resolve a relative path strictly inside `worktree`, rejecting traversal and `.git` writes.
fn safe_path(worktree: &Path, rel: &str, allow_git: bool) -> Result<PathBuf> {
    let trimmed = rel.trim().trim_start_matches("./");
    ensure!(!trimmed.is_empty(), "path cannot be empty");
    let p = Path::new(trimmed);
    ensure!(!p.is_absolute(), "absolute paths are not allowed: {rel}");
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(c) => {
                if !allow_git && c == ".git" {
                    bail!("refusing to access .git directory");
                }
                clean.push(c);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("path escapes worktree: {rel}");
            }
        }
    }
    ensure!(!clean.as_os_str().is_empty(), "path cannot be empty");
    let full = worktree.join(&clean);
    if let (Ok(canon_wt), Ok(canon_full)) = (worktree.canonicalize(), full.canonicalize()) {
        ensure!(
            canon_full.starts_with(&canon_wt),
            "symlink escapes worktree: {rel}"
        );
    }
    Ok(full)
}

fn tool_schemas(writes: bool, shell: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List relative file paths in the repository worktree (excluding .git, node_modules, target).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Optional subdirectory relative to repo root."}
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a text file in the worktree (optionally a 1-based line range).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "description": "Relative path from repo root."},
                        "start_line": {"type": "integer", "description": "Optional 1-based start line."},
                        "end_line": {"type": "integer", "description": "Optional 1-based inclusive end line."}
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "search_files",
                "description": "Search for a text or regex pattern across files in the worktree.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "pattern": {"type": "string", "description": "Pattern to search for."},
                        "path": {"type": "string", "description": "Optional relative file or directory."}
                    },
                    "required": ["pattern"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "search_web",
                "description": "Search the web for modern documentation, API specs, or library syntax.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "description": "Concise web search query."}
                    },
                    "required": ["query"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "fetch_url",
                "description": "Fetch a public documentation or API reference URL and return clean readable text.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": {"type": "string", "description": "Public https:// URL to read."}
                    },
                    "required": ["url"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "ask_frontier",
                "description": "Consult the frontier brain (Antigravity / Codex) mid-build for a tricky bug, math/canvas calculation, architecture choice, or security question without losing your worktree.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "question": {"type": "string", "description": "Specific technical question + brief relevant context."}
                    },
                    "required": ["question"]
                }
            }
        }),
    ];
    if writes {
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "generate_image",
                "description": "Generate a real bespoke image/illustration/wallpaper/icon using Antigravity's image generator and save it inside the worktree (e.g. public/bg.png or assets/hero.jpg). Use this instead of hand-coding complex SVG scenes.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "prompt": {"type": "string", "description": "Detailed visual prompt (style, lighting, composition, aspect ratio, mood)."},
                        "path": {"type": "string", "description": "Relative output path inside worktree, e.g. public/lofi-room.png"}
                    },
                    "required": ["prompt", "path"]
                }
            }
        }));
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "batch_write",
                "description": "Create or overwrite multiple files in ONE single turn (fastest way to write a multi-file UI or feature).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "files": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "path": {"type": "string"},
                                    "content": {"type": "string"}
                                },
                                "required": ["path", "content"]
                            }
                        }
                    },
                    "required": ["files"]
                }
            }
        }));
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Create or overwrite a file in the worktree (parent directories are created automatically).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "content": {"type": "string"}
                    },
                    "required": ["path", "content"]
                }
            }
        }));
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Replace an exact substring in an existing file in the worktree.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "old_text": {"type": "string"},
                        "new_text": {"type": "string"}
                    },
                    "required": ["path", "old_text", "new_text"]
                }
            }
        }));
    }
    if shell {
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "api_smoke_test",
                "description": "Boot a local backend server briefly on a free PORT, send a real HTTP request to verify an endpoint, and shut the server down cleanly.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "start_command": {"type": "string", "description": "Command that respects PORT env var, e.g. 'node server.js' or 'npm start'."},
                        "path": {"type": "string", "description": "Endpoint path starting with '/', e.g. '/health' or '/api/items'."},
                        "method": {"type": "string", "description": "HTTP method (GET, POST, etc.). Defaults to GET."},
                        "body": {"type": "string", "description": "Optional JSON request body for POST/PUT."}
                    },
                    "required": ["start_command", "path"]
                }
            }
        }));
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "browser_interact",
                "description": "Interactive computer-use browser testing: boots the app (server.js, start_command, or static files) in real headless Chrome, executes UI actions (click, type, press, drag, wait, eval, screenshot), checks for horizontal overflow, and reports all live JS console errors and failed HTTP requests.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "start_command": {"type": "string", "description": "Optional server command respecting PORT env var (e.g. 'node server.js'). Auto-detects server.js or static index.html if omitted."},
                        "url": {"type": "string", "description": "Optional path ('/') or full URL ('http://127.0.0.1:4215/'). Defaults to '/'."},
                        "viewport": {"type": "string", "description": "Viewport 'W,H', e.g. '1280,800' or '390,844'."},
                        "actions": {
                            "type": "array",
                            "description": "Ordered UI actions to perform: {type:'click',selector}, {type:'type',selector,text}, {type:'press',key,meta?}, {type:'drag',fromX,fromY,toX,toY}, {type:'wait',ms}, {type:'eval',js}, {type:'screenshot',path?}.",
                            "items": {"type": "object"}
                        }
                    }
                }
            }
        }));
        tools.push(json!({
            "type": "function",
            "function": {
                "name": "run_shell",
                "description": "Run a shell command inside the worktree (e.g. npm test, node --test, cargo test, git commit).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": {"type": "string"}
                    },
                    "required": ["command"]
                }
            }
        }));
    }
    tools
}

const BROWSER_CDP_JS: &str = include_str!("../browser_cdp.mjs");

fn run_browser_cdp(spec: &Value) -> (bool, String) {
    let script_path = std::env::temp_dir().join("holt-browser-cdp.mjs");
    if let Err(e) = fs::write(&script_path, BROWSER_CDP_JS) {
        return (false, format!("Error staging browser_cdp.mjs: {e}"));
    }
    let Ok(mut child) = holt_platform::command("node")
        .arg(&script_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return (false, "Error spawning node for browser_interact".into());
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(spec.to_string().as_bytes());
    }
    match child.wait_with_output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let ok = out.status.success()
                && serde_json::from_str::<Value>(&stdout)
                    .ok()
                    .and_then(|v| v["ok"].as_bool())
                    .unwrap_or(false);
            let body = if !stdout.is_empty() { stdout } else { stderr };
            (ok, truncate(&body, 6000))
        }
        Err(e) => (false, format!("Error running browser_interact: {e}")),
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        let mut end = max;
        while !s.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        format!("{}\n…[truncated {} bytes]", &s[..end], s.len() - end)
    }
}

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    if out.len() >= 200 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if out.len() >= 200 {
            break;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(
            name,
            ".git" | "node_modules" | "target" | ".DS_Store" | "dist"
        ) {
            continue;
        }
        if path.is_dir() {
            walk_files(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_string_lossy().to_string());
        }
    }
}

fn exec_tool(
    worktree: &Path,
    name: &str,
    args: &Value,
    writes: bool,
    shell: bool,
) -> (bool, String, String) {
    match name {
        "list_files" => {
            let sub = args["path"].as_str().unwrap_or("").trim();
            let base = if sub.is_empty() || sub == "." {
                worktree.to_path_buf()
            } else {
                match safe_path(worktree, sub, false) {
                    Ok(p) => p,
                    Err(e) => return (false, format!("list {sub}"), format!("Error: {e}")),
                }
            };
            let mut files = Vec::new();
            walk_files(worktree, &base, &mut files);
            (
                true,
                if sub.is_empty() {
                    ".".into()
                } else {
                    sub.into()
                },
                files.join("\n"),
            )
        }
        "read_file" => {
            let rel = args["path"].as_str().unwrap_or("");
            let path = match safe_path(worktree, rel, false) {
                Ok(p) => p,
                Err(e) => return (false, rel.into(), format!("Error: {e}")),
            };
            match fs::read_to_string(&path) {
                Ok(text) => {
                    let start = args["start_line"].as_u64().unwrap_or(1).max(1) as usize;
                    let end = args["end_line"].as_u64().map(|n| n as usize);
                    let lines: Vec<&str> = text.lines().collect();
                    let from = (start - 1).min(lines.len());
                    let to = end.unwrap_or(lines.len()).min(lines.len());
                    let slice = if from < to {
                        lines[from..to]
                            .iter()
                            .enumerate()
                            .map(|(i, l)| format!("{}: {l}", from + i + 1))
                            .collect::<Vec<_>>()
                            .join("\n")
                    } else {
                        String::new()
                    };
                    (true, rel.into(), truncate(&slice, MAX_READ_BYTES))
                }
                Err(e) => (false, rel.into(), format!("Error reading {rel}: {e}")),
            }
        }
        "search_files" => {
            let pat = args["pattern"].as_str().unwrap_or("");
            let sub = args["path"].as_str().unwrap_or("").trim();
            if pat.is_empty() {
                return (false, "".into(), "Error: pattern is required".into());
            }
            let target = if sub.is_empty() || sub == "." {
                ".".to_string()
            } else {
                match safe_path(worktree, sub, false) {
                    Ok(_) => sub.to_string(),
                    Err(e) => return (false, pat.into(), format!("Error: {e}")),
                }
            };
            let out = holt_platform::command("rg")
                .args(["-n", "--max-count", "40", "--", pat, &target])
                .current_dir(worktree)
                .output()
                .or_else(|_| {
                    holt_platform::command("grep")
                        .args(["-rn", "--", pat, &target])
                        .current_dir(worktree)
                        .output()
                });
            match out {
                Ok(o) => {
                    let s = String::from_utf8_lossy(&o.stdout);
                    let res = if s.trim().is_empty() {
                        "(no matches)".to_string()
                    } else {
                        truncate(&s, MAX_TOOL_OUTPUT)
                    };
                    (true, pat.chars().take(48).collect(), res)
                }
                Err(e) => (false, pat.into(), format!("Search error: {e}")),
            }
        }
        "batch_write" => {
            if !writes {
                return (
                    false,
                    "batch_write".into(),
                    "Error: batch_write is disabled in read-only mode".into(),
                );
            }
            let Some(files) = args["files"].as_array() else {
                return (
                    false,
                    "batch_write".into(),
                    "Error: files array required".into(),
                );
            };
            let mut results = Vec::new();
            let mut written_paths = Vec::new();
            let mut all_ok = true;
            for entry in files {
                let rel = entry["path"].as_str().unwrap_or("");
                let content = entry["content"].as_str().unwrap_or("");
                match safe_path(worktree, rel, false) {
                    Ok(path) => {
                        if let Some(parent) = path.parent() {
                            let _ = fs::create_dir_all(parent);
                        }
                        match fs::write(&path, content) {
                            Ok(()) => {
                                written_paths.push(rel.to_string());
                                results.push(format!("Wrote {} bytes to {rel}", content.len()));
                            }
                            Err(e) => {
                                all_ok = false;
                                results.push(format!("Error writing {rel}: {e}"));
                            }
                        }
                    }
                    Err(e) => {
                        all_ok = false;
                        results.push(format!("Error {rel}: {e}"));
                    }
                }
            }
            let label = if written_paths.len() <= 3 {
                written_paths.join(", ")
            } else {
                format!("{} files", written_paths.len())
            };
            (all_ok, label, results.join("\n"))
        }
        "write_file" => {
            if !writes {
                return (
                    false,
                    "write".into(),
                    "Error: write_file is disabled in read-only mode".into(),
                );
            }
            let rel = args["path"].as_str().unwrap_or("");
            let content = args["content"].as_str().unwrap_or("");
            let path = match safe_path(worktree, rel, false) {
                Ok(p) => p,
                Err(e) => return (false, rel.into(), format!("Error: {e}")),
            };
            if let Some(parent) = path.parent() {
                if let Err(e) = fs::create_dir_all(parent) {
                    return (false, rel.into(), format!("Error creating dirs: {e}"));
                }
            }
            match fs::write(&path, content) {
                Ok(()) => (
                    true,
                    rel.into(),
                    format!("Wrote {} bytes to {rel}", content.len()),
                ),
                Err(e) => (false, rel.into(), format!("Error writing {rel}: {e}")),
            }
        }
        "edit_file" => {
            if !writes {
                return (
                    false,
                    "edit".into(),
                    "Error: edit_file is disabled in read-only mode".into(),
                );
            }
            let rel = args["path"].as_str().unwrap_or("");
            let old_text = args["old_text"].as_str().unwrap_or("");
            let new_text = args["new_text"].as_str().unwrap_or("");
            let path = match safe_path(worktree, rel, false) {
                Ok(p) => p,
                Err(e) => return (false, rel.into(), format!("Error: {e}")),
            };
            let text = match fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => return (false, rel.into(), format!("Error reading {rel}: {e}")),
            };
            if old_text.is_empty() || !text.contains(old_text) {
                return (
                    false,
                    rel.into(),
                    format!(
                        "Error: old_text not found in {rel}; read the file first for exact text."
                    ),
                );
            }
            let updated = text.replacen(old_text, new_text, 1);
            match fs::write(&path, &updated) {
                Ok(()) => (true, rel.into(), format!("Updated {rel}")),
                Err(e) => (false, rel.into(), format!("Error writing {rel}: {e}")),
            }
        }
        "search_web" => {
            let query = args["query"].as_str().unwrap_or("").trim();
            if query.is_empty() {
                return (false, "".into(), "Error: query cannot be empty".into());
            }
            let encoded: String = query
                .bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                        (b as char).to_string()
                    }
                    b' ' => "+".to_string(),
                    _ => format!("%{b:02X}"),
                })
                .collect();
            let url = format!("https://html.duckduckgo.com/html/?q={encoded}");
            let out = holt_platform::command("curl")
                .args(["-sSL", "--max-time", "6", "-A", "Mozilla/5.0", &url])
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    let raw = String::from_utf8_lossy(&o.stdout);
                    let mut text = String::new();
                    let mut in_tag = false;
                    for ch in raw.chars() {
                        match ch {
                            '<' => in_tag = true,
                            '>' => {
                                in_tag = false;
                                text.push(' ');
                            }
                            _ if !in_tag => text.push(ch),
                            _ => {}
                        }
                    }
                    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    (true, query.into(), truncate(&clean, 2400))
                }
                Ok(o) => (
                    false,
                    query.into(),
                    format!(
                        "Web search HTTP error (exit {})",
                        o.status.code().unwrap_or(-1)
                    ),
                ),
                Err(e) => (false, query.into(), format!("Web search failed: {e}")),
            }
        }
        "generate_image" => {
            if !writes {
                return (
                    false,
                    "image".into(),
                    "Error: generate_image is disabled in read-only mode".into(),
                );
            }
            let img_prompt = args["prompt"].as_str().unwrap_or("").trim();
            let rel = args["path"].as_str().unwrap_or("").trim();
            if img_prompt.is_empty() || rel.is_empty() {
                return (
                    false,
                    rel.into(),
                    "Error: prompt and path are required".into(),
                );
            }
            let out_path = match safe_path(worktree, rel, true) {
                Ok(p) => p,
                Err(e) => return (false, rel.into(), format!("Error: {e}")),
            };
            if let Some(parent) = out_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let agy_prompt = format!(
                "Generate one high-craft image matching this exact description and save/copy the final image file directly to `{}`. \
                 Do not edit any code files. Only create that image file.\n\nImage brief: {}",
                out_path.display(),
                img_prompt
            );
            let input_line =
                json!({"type":"user","message":{"role":"user","content":agy_prompt}}).to_string();
            let mut child = match holt_platform::command("agy")
                .args([
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--mode",
                    "accept-edits",
                ])
                .current_dir(worktree)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
            {
                Ok(c) => c,
                Err(e) => {
                    return (
                        false,
                        rel.into(),
                        format!("Error launching agy for image generation: {e}"),
                    )
                }
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = writeln!(stdin, "{input_line}");
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return (
                            false,
                            rel.into(),
                            "Image generation via agy timed out after 90s".into(),
                        );
                    }
                }
            }
            if let Ok(meta) = fs::metadata(&out_path) {
                if meta.len() > 256 {
                    return (
                        true,
                        rel.into(),
                        format!(
                            "Generated image via agy and saved to {rel} ({} bytes)",
                            meta.len()
                        ),
                    );
                }
            }
            (
                false,
                rel.into(),
                format!("agy finished without creating {rel}; check image brief or retry"),
            )
        }
        "fetch_url" => {
            let raw_url = args["url"].as_str().unwrap_or("").trim();
            let lower = raw_url.to_ascii_lowercase();
            if !(lower.starts_with("https://") || lower.starts_with("http://"))
                || lower.contains("localhost")
                || lower.contains("127.0.0.1")
                || lower.contains("169.254.")
                || lower.contains("[::1]")
                || lower.contains("10.0.")
                || lower.contains("192.168.")
            {
                return (
                    false,
                    raw_url.into(),
                    "Error: only public http(s) URLs are allowed".into(),
                );
            }
            let out = holt_platform::command("curl")
                .args(["-sSL", "--max-time", "8", "-A", "Mozilla/5.0", raw_url])
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    let raw = String::from_utf8_lossy(&o.stdout);
                    let mut text = String::new();
                    let mut in_tag = false;
                    for ch in raw.chars() {
                        match ch {
                            '<' => in_tag = true,
                            '>' => {
                                in_tag = false;
                                text.push(' ');
                            }
                            _ if !in_tag => text.push(ch),
                            _ => {}
                        }
                    }
                    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    (true, raw_url.into(), truncate(&clean, 3600))
                }
                Ok(o) => (
                    false,
                    raw_url.into(),
                    format!("Fetch HTTP error (exit {})", o.status.code().unwrap_or(-1)),
                ),
                Err(e) => (false, raw_url.into(), format!("Fetch failed: {e}")),
            }
        }
        "ask_frontier" => {
            let question = args["question"].as_str().unwrap_or("").trim();
            if question.is_empty() {
                return (
                    false,
                    "frontier".into(),
                    "Error: question cannot be empty".into(),
                );
            }
            let prompt_txt = format!(
                "You are a senior principal engineer advising a fast coding worker mid-build. \
                 Answer concisely (under 250 words) with the exact root cause, math, or code snippet needed. \
                 Do not edit any files.\n\nQuestion:\n{question}"
            );
            let input_line =
                json!({"type":"user","message":{"role":"user","content":prompt_txt}}).to_string();
            let try_agy = holt_platform::command("agy")
                .args([
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--sandbox",
                    "--mode",
                    "plan",
                ])
                .current_dir(worktree)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(mut child) = try_agy {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = writeln!(stdin, "{input_line}");
                }
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
                let mut timed_out = false;
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) => break,
                        Ok(None) if std::time::Instant::now() < deadline => {
                            std::thread::sleep(std::time::Duration::from_millis(150));
                        }
                        _ => {
                            let _ = child.kill();
                            let _ = child.wait();
                            timed_out = true;
                            break;
                        }
                    }
                }
                if !timed_out {
                    if let Ok(out) = child.wait_with_output() {
                        let raw = String::from_utf8_lossy(&out.stdout);
                        let mut answer = String::new();
                        for line in raw.lines() {
                            if let Ok(v) = serde_json::from_str::<Value>(line) {
                                if let Some(resp) = v["response"]
                                    .as_str()
                                    .or_else(|| v["result"]["response"].as_str())
                                {
                                    if !resp.trim().is_empty() {
                                        answer = resp.to_string();
                                    }
                                }
                            }
                        }
                        if !answer.trim().is_empty() {
                            return (true, "frontier (agy)".into(), truncate(&answer, 3000));
                        }
                    }
                }
            }
            (
                false,
                "frontier".into(),
                "Frontier consultation unavailable or timed out; proceed with best judgment."
                    .into(),
            )
        }
        "browser_interact" | "browser_check" => {
            if !shell {
                return (
                    false,
                    "browser".into(),
                    "Error: browser_interact requires shell access".into(),
                );
            }
            let mut spec = args.clone();
            spec["cwd"] = json!(worktree.display().to_string());
            if spec["url"].is_null() && spec["path"].is_string() {
                spec["url"] = spec["path"].clone();
            }
            let (ok, out) = run_browser_cdp(&spec);
            let label = spec["url"].as_str().unwrap_or("/").to_string();
            (ok, label, out)
        }
        "api_smoke_test" => {
            if !shell {
                return (
                    false,
                    "api_smoke".into(),
                    "Error: api_smoke_test requires shell access".into(),
                );
            }
            let start_cmd = args["start_command"].as_str().unwrap_or("").trim();
            let req_path = args["path"].as_str().unwrap_or("/").trim();
            let method = args["method"]
                .as_str()
                .unwrap_or("GET")
                .trim()
                .to_ascii_uppercase();
            let req_body = args["body"].as_str().unwrap_or("");
            if start_cmd.is_empty() {
                return (
                    false,
                    req_path.into(),
                    "Error: start_command required".into(),
                );
            }
            let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
                return (
                    false,
                    req_path.into(),
                    "Error: could not allocate free port".into(),
                );
            };
            let Ok(addr) = listener.local_addr() else {
                return (
                    false,
                    req_path.into(),
                    "Error: could not read allocated port".into(),
                );
            };
            let port = addr.port();
            drop(listener);
            let srv = match holt_platform::shell(start_cmd)
                .env("PORT", port.to_string())
                .current_dir(worktree)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(c) => c,
                Err(e) => {
                    return (
                        false,
                        req_path.into(),
                        format!("Error starting server: {e}"),
                    )
                }
            };
            struct KillSrv(std::process::Child);
            impl Drop for KillSrv {
                fn drop(&mut self) {
                    let _ = self.0.kill();
                    let _ = self.0.wait();
                }
            }
            let _guard = KillSrv(srv);
            let mut bound = false;
            for _ in 0..30 {
                if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    bound = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if !bound {
                return (
                    false,
                    req_path.into(),
                    format!("Server did not listen on 127.0.0.1:{port} within 3s"),
                );
            }
            let norm_path = if req_path.starts_with('/') {
                req_path.to_string()
            } else {
                format!("/{req_path}")
            };
            let url = format!("http://127.0.0.1:{port}{norm_path}");
            let mut curl = holt_platform::command("curl");
            curl.args(["-sS", "-i", "--max-time", "5", "-X", &method]);
            if !req_body.is_empty() {
                curl.args(["-H", "Content-Type: application/json", "-d", req_body]);
            }
            curl.arg(&url);
            match curl.output() {
                Ok(o) => {
                    let out = format!(
                        "{}{}",
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr)
                    );
                    (
                        o.status.success(),
                        format!("{method} {norm_path}"),
                        truncate(&out, 2400),
                    )
                }
                Err(e) => (
                    false,
                    format!("{method} {norm_path}"),
                    format!("curl error: {e}"),
                ),
            }
        }
        "run_shell" => {
            if !shell {
                return (
                    false,
                    "shell".into(),
                    "Error: run_shell is disabled in read-only mode".into(),
                );
            }
            let cmd = args["command"].as_str().unwrap_or("").trim();
            if cmd.is_empty() {
                return (false, "".into(), "Error: command cannot be empty".into());
            }
            let out = holt_platform::shell(&format!("({cmd}) 2>&1"))
                .current_dir(worktree)
                .stdin(Stdio::null())
                .output();
            match out {
                Ok(o) => {
                    let code = o.status.code().unwrap_or(-1);
                    let text = String::from_utf8_lossy(&o.stdout);
                    let body = format!("exit {code}\n{}", truncate(&text, MAX_TOOL_OUTPUT));
                    (o.status.success(), cmd.chars().take(64).collect(), body)
                }
                Err(e) => (false, cmd.into(), format!("Error running command: {e}")),
            }
        }
        other => (false, other.into(), format!("Unknown tool: {other}")),
    }
}

#[derive(Clone, Copy)]
struct RequestLimits {
    output_tokens: u64,
    timeout_seconds: u64,
    connect_timeout_seconds: u64,
    retries: u32,
}
impl Default for RequestLimits {
    fn default() -> Self {
        Self {
            output_tokens: 0,
            timeout_seconds: 0,
            connect_timeout_seconds: 30,
            retries: 3,
        }
    }
}
struct RequestFiles {
    config: PathBuf,
    headers: PathBuf,
}
impl Drop for RequestFiles {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.config);
        let _ = fs::remove_file(&self.headers);
    }
}

fn response_metadata(headers: &str, now: jiff::Timestamp) -> (u16, Option<u64>) {
    let mut status = 0;
    let mut retry = None;
    for line in headers.lines() {
        if line.starts_with("HTTP/") {
            status = line
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            retry = None;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("retry-after") {
                let value = value.trim();
                retry = value.parse::<u64>().ok().or_else(|| {
                    jiff::fmt::rfc2822::DateTimeParser::new()
                        .parse_timestamp(value)
                        .ok()
                        .map(|t| (t.as_second() - now.as_second()).max(0) as u64)
                });
            }
        }
    }
    (status, retry)
}
fn hard_provider_error(status: u16, value: &Value) -> bool {
    matches!(status, 400 | 401 | 402 | 403 | 404 | 422)
        || value["code"].as_str().is_some_and(|s| {
            [
                "insufficient_quota",
                "billing_hard_limit_reached",
                "credits_exhausted",
                "insufficient_balance",
                "invalid_api_key",
                "authentication_error",
            ]
            .contains(&s)
        })
}
fn rate_error(status: u16, value: &Value, message: &str) -> bool {
    !hard_provider_error(status, value)
        && (status == 429
            || ["rate limit", "rate_limit", "usage limit", "quota"]
                .iter()
                .any(|s| message.to_lowercase().contains(s)))
}

struct StreamResult {
    content: String,
    reasoning: String,
    tool_calls: Vec<Value>,
    finish_reason: Option<String>,
    usage: Option<Value>,
    error: Option<String>,
    rate_limited: bool,
    http_status: u16,
    retry_after_seconds: Option<u64>,
    non_retryable: bool,
}

fn stream_chat_completions(
    endpoint: &str,
    api_key: &str,
    payload: &Value,
    limits: RequestLimits,
    out: &mut dyn Write,
) -> Result<StreamResult> {
    // Write Authorization header to a 0600 temp file so the key never appears in `ps` argv.
    let cfg_path = std::env::temp_dir().join(format!(
        "holt-curl-{}-{}.cfg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _files = RequestFiles {
        headers: cfg_path.with_extension("headers"),
        config: cfg_path.clone(),
    };
    let mut f = fs::File::create(&cfg_path)?;
    #[cfg(unix)]
    fs::set_permissions(&cfg_path, fs::Permissions::from_mode(0o600))?;
    writeln!(f, "header = \"Authorization: Bearer {api_key}\"")?;
    writeln!(f, "header = \"Content-Type: application/json\"")?;
    drop(f);

    let body = serde_json::to_vec(payload)?;
    let mut request = holt_platform::command("curl");
    request.args([
        "-sS",
        "--no-buffer",
        "--include",
        "--config",
        cfg_path.to_str().context("curl config path")?,
        "--data-binary",
        "@-",
        endpoint,
    ]);
    if limits.timeout_seconds > 0 {
        request.args(["--max-time", &limits.timeout_seconds.to_string()]);
    }
    if limits.connect_timeout_seconds > 0 {
        request.args([
            "--connect-timeout",
            &limits.connect_timeout_seconds.to_string(),
        ]);
    }
    let mut child = request
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("spawn curl")?;
    let mut errors = child.stderr.take().context("curl stderr")?;
    let error_reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = errors.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    });
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&body)?;
    }

    let stdout_pipe = child.stdout.take().context("curl stdout")?;
    let reader = io::BufReader::new(stdout_pipe);

    let mut content = String::new();
    let mut reasoning = String::new();
    let mut think_buf = String::new();
    let mut last_think_emit = std::time::Instant::now();
    let mut usage: Option<Value> = None;
    let mut finish_reason: Option<String> = None;
    let mut raw_non_sse = String::new();
    let mut saw_sse = false;
    let mut saw_done = false;
    let mut header_text = String::new();
    let mut in_headers = false;
    let mut stream_error: Option<Value> = None;
    let mut tc_map: std::collections::BTreeMap<usize, (String, String, String)> =
        std::collections::BTreeMap::new();

    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.starts_with("HTTP/") && !saw_sse && raw_non_sse.is_empty() {
            in_headers = true;
            header_text.push_str(trimmed);
            header_text.push('\n');
            continue;
        }
        if in_headers {
            if trimmed.is_empty() {
                in_headers = false;
            } else {
                header_text.push_str(trimmed);
                header_text.push('\n');
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with(':') {
            continue;
        }
        let Some(data) = trimmed.strip_prefix("data:") else {
            raw_non_sse.push_str(trimmed);
            raw_non_sse.push('\n');
            continue;
        };
        saw_sse = true;
        let data = data.trim();
        if data == "[DONE]" {
            saw_done = true;
            break;
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        if let Some(error) = chunk.get("error").filter(|e| !e.is_null()) {
            stream_error = Some(error.clone());
        }
        if let Some(u) = chunk.get("usage").filter(|u| u.is_object()) {
            usage = Some(u.clone());
        }
        if let Some(fr) = chunk["choices"]
            .get(0)
            .and_then(|c| c.get("finish_reason"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            finish_reason = Some(fr.to_string());
        }
        if let Some(delta) = chunk["choices"].get(0).and_then(|c| c.get("delta")) {
            if let Some(r) = delta["reasoning_content"]
                .as_str()
                .or_else(|| delta["reasoning"].as_str())
            {
                reasoning.push_str(r);
                think_buf.push_str(r);
                if (think_buf.len() >= 140 && last_think_emit.elapsed().as_millis() >= 900)
                    || (think_buf.contains('\n') && think_buf.trim().len() >= 30)
                {
                    let snippet: String = think_buf
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(220)
                        .collect();
                    if !snippet.is_empty() {
                        let _ = emit(out, json!({"t": "text", "s": format!("[think] {snippet}")}));
                    }
                    think_buf.clear();
                    last_think_emit = std::time::Instant::now();
                }
            }
            if let Some(c) = delta["content"].as_str() {
                content.push_str(c);
            }
            if let Some(tcs) = delta["tool_calls"].as_array() {
                for tc in tcs {
                    let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                    let entry = tc_map.entry(idx).or_default();
                    if let Some(id) = tc["id"].as_str() {
                        entry.0.push_str(id);
                    }
                    if let Some(name) = tc["function"]["name"].as_str() {
                        entry.1.push_str(name);
                    }
                    if let Some(args) = tc["function"]["arguments"].as_str() {
                        entry.2.push_str(args);
                    }
                }
            }
        }
    }

    if !think_buf.trim().is_empty() {
        let snippet: String = think_buf
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(220)
            .collect();
        if !snippet.is_empty() {
            let _ = emit(out, json!({"t": "text", "s": format!("[think] {snippet}")}));
        }
    }

    let stopped_at_done = saw_done && child.try_wait()?.is_none();
    if stopped_at_done {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let errors = error_reader
        .join()
        .unwrap_or_else(|_| "curl diagnostics reader failed".into());
    let (http_status, retry_after_seconds) =
        response_metadata(&header_text, jiff::Timestamp::now());
    if !status.success() && !stopped_at_done {
        bail!(
            "API connection failed or response was interrupted (curl exit {:?}): {}",
            status.code(),
            truncate(&errors.replace(api_key, "[redacted]"), 400)
        );
    }
    anyhow::ensure!(
        !saw_sse || saw_done || finish_reason.is_some() || stream_error.is_some(),
        "API stream ended before a completion marker; response was interrupted"
    );
    if let Some(error) = stream_error {
        let message = error["message"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| error.to_string())
            .replace(api_key, "[redacted]");
        return Ok(StreamResult {
            content: String::new(),
            reasoning: String::new(),
            tool_calls: vec![],
            finish_reason: None,
            usage,
            rate_limited: rate_error(http_status, &error, &message),
            http_status,
            retry_after_seconds,
            non_retryable: hard_provider_error(http_status, &error),
            error: Some(message),
        });
    }

    if !saw_sse && !raw_non_sse.trim().is_empty() {
        if let Ok(parsed) = serde_json::from_str::<Value>(raw_non_sse.trim()) {
            if !parsed["error"].is_null() {
                let msg = parsed["error"]["message"]
                    .as_str()
                    .unwrap_or(&raw_non_sse)
                    .to_string();
                let msg = msg.replace(api_key, "[redacted]");
                let rate_limited = rate_error(http_status, &parsed["error"], &msg);
                return Ok(StreamResult {
                    content: String::new(),
                    reasoning: String::new(),
                    tool_calls: vec![],
                    finish_reason: None,
                    usage: None,
                    error: Some(msg),
                    rate_limited,
                    http_status,
                    retry_after_seconds,
                    non_retryable: hard_provider_error(http_status, &parsed["error"]),
                });
            }
            // Fallback if provider ignored stream:true and returned a standard JSON response.
            if http_status < 400 && parsed["choices"].is_array() {
                let msg = &parsed["choices"][0]["message"];
                let c = msg["content"].as_str().unwrap_or("").to_string();
                let r = msg["reasoning_content"]
                    .as_str()
                    .or_else(|| msg["reasoning"].as_str())
                    .unwrap_or("")
                    .to_string();
                if !r.trim().is_empty() {
                    let snippet: String = r.trim().chars().take(220).collect();
                    let _ = emit(out, json!({"t": "text", "s": format!("[think] {snippet}")}));
                }
                let tcs = msg["tool_calls"].as_array().cloned().unwrap_or_default();
                let fr = parsed["choices"][0]["finish_reason"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                return Ok(StreamResult {
                    content: c,
                    reasoning: r,
                    tool_calls: tcs,
                    finish_reason: fr,
                    usage: parsed.get("usage").cloned(),
                    error: None,
                    rate_limited: false,
                    http_status,
                    retry_after_seconds,
                    non_retryable: false,
                });
            }
        }
    }

    if http_status >= 400 {
        let msg = format!(
            "Provider HTTP {http_status}: {}",
            truncate(&raw_non_sse.replace(api_key, "[redacted]"), 400)
        );
        return Ok(StreamResult {
            content: String::new(),
            reasoning: String::new(),
            tool_calls: vec![],
            finish_reason: None,
            usage,
            rate_limited: rate_error(http_status, &Value::Null, &msg),
            http_status,
            retry_after_seconds,
            non_retryable: hard_provider_error(http_status, &Value::Null),
            error: Some(msg),
        });
    }
    anyhow::ensure!(
        saw_sse,
        "API returned no completion choices or event stream"
    );
    anyhow::ensure!(
        !content.is_empty() || !reasoning.is_empty() || !tc_map.is_empty(),
        "Provider returned an empty completion"
    );
    let tool_calls: Vec<Value> = tc_map
        .into_values()
        .map(|(id, name, args)| {
            json!({
                "id": if id.is_empty() { "call".to_string() } else { id },
                "type": "function",
                "function": {"name": name, "arguments": args}
            })
        })
        .collect();

    Ok(StreamResult {
        content,
        reasoning,
        tool_calls,
        finish_reason,
        usage,
        error: None,
        rate_limited: false,
        http_status,
        retry_after_seconds,
        non_retryable: false,
    })
}

fn request_completion(
    endpoint: &str,
    key: &str,
    payload: &Value,
    limits: RequestLimits,
    out: &mut dyn Write,
) -> Result<StreamResult> {
    let mut attempt = 0;
    loop {
        let result = stream_chat_completions(endpoint, key, payload, limits, out);
        let retry = match &result {
            Err(_) => true,
            Ok(r) => (500..600).contains(&r.http_status) && r.retry_after_seconds.is_none(),
        };
        if !retry || attempt >= limits.retries {
            return result;
        }
        emit(
            out,
            json!({"t":"text","s":format!("[think] Temporary API failure; retry {}/{}",attempt+1,limits.retries)}),
        )?;
        std::thread::sleep(std::time::Duration::from_secs(1u64 << attempt.min(5)));
        attempt += 1;
    }
}

fn emit(out: &mut dyn Write, v: Value) -> Result<()> {
    writeln!(out, "{v}")?;
    out.flush()?;
    Ok(())
}

fn run_native(args: &[String]) -> Result<()> {
    if let Err(e) = run_native_inner(args) {
        let stdout = io::stdout();
        let mut out = stdout.lock();
        let _ = emit(
            &mut out,
            json!({"t": "done", "ok": false, "summary": format!("native runner error: {e:#}")}),
        );
    }
    Ok(())
}

fn completion_payload(
    model: &str,
    messages: &[Value],
    tools: &[Value],
    output_tokens: u64,
    no_think: bool,
) -> Value {
    let mut p = json!({"model":model,"messages":messages,"tools":tools,"tool_choice":"auto","stream":true,"stream_options":{"include_usage":true}});
    if output_tokens > 0 {
        p["max_tokens"] = json!(output_tokens);
    }
    if no_think {
        p["thinking"] = json!({"type":"disabled"});
        p["enable_thinking"] = json!(false);
    }
    p
}
fn turn_limit_event(completed: u64, limit: u64) -> Option<Value> {
    (limit>0 && completed>=limit).then(||json!({"t":"done","ok":false,"summary":format!("worker turn cap exceeded ({limit} model rounds); increase or clear the configured cap to continue")}))
}

#[cfg(test)]
mod provider_policy_tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };

    fn server(responses: Vec<String>) -> (String, thread::JoinHandle<()>) {
        server_with_hold(responses, None)
    }
    fn server_with_hold(
        responses: Vec<String>,
        hold: Option<std::sync::mpsc::Receiver<()>>,
    ) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/chat/completions", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            for response in responses {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(socket.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse::<usize>().unwrap();
                        }
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                socket.write_all(response.as_bytes()).unwrap();
                if let Some(wait) = &hold {
                    let _ = wait.recv_timeout(std::time::Duration::from_secs(2));
                }
            }
        });
        (endpoint, handle)
    }
    fn response(status: u16, headers: &str, body: &str) -> String {
        format!("HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",body.len())
    }
    #[test]
    fn a_done_marker_finishes_even_if_the_provider_keeps_the_connection_open() {
        let (tx, rx) = std::sync::mpsc::channel();
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"complete\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        let (url, handle) = server_with_hold(
            vec![format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{body}"
            )],
            Some(rx),
        );
        let started = std::time::Instant::now();
        let result = stream_chat_completions(
            &url,
            "test-key",
            &json!({}),
            RequestLimits::default(),
            &mut Vec::new(),
        )
        .unwrap();
        tx.send(()).unwrap();
        handle.join().unwrap();
        assert_eq!(result.content, "complete");
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
    #[test]
    fn nonstandard_json_errors_still_obey_the_http_rate_limit() {
        let (url, handle) = server(vec![response(
            429,
            "Retry-After: 7\r\n",
            r#"{"message":"Too many requests"}"#,
        )]);
        let result = stream_chat_completions(
            &url,
            "test-key",
            &json!({}),
            RequestLimits::default(),
            &mut Vec::new(),
        )
        .unwrap();
        assert!(result.rate_limited);
        assert_eq!(result.retry_after_seconds, Some(7));
        handle.join().unwrap();
    }
    #[test]
    fn provider_defaults_and_large_owner_caps_are_preserved() {
        let payload = completion_payload("model", &[], &[], 0, false);
        assert!(payload.get("max_tokens").is_none());
        assert!(payload.get("thinking").is_none());
        assert_eq!(
            completion_payload("model", &[], &[], 65536, false)["max_tokens"],
            65536
        );
        assert!(turn_limit_event(1_000_000, 0).is_none());
        assert!(turn_limit_event(40, 1000).is_none());
        let exhausted = turn_limit_event(1000, 1000).unwrap();
        assert_eq!(exhausted["ok"], false);
        assert!(exhausted["summary"]
            .as_str()
            .unwrap()
            .contains("turn cap exceeded"));
    }
    #[test]
    fn retry_after_supports_seconds_and_http_dates_after_proxy_headers() {
        let now = "2015-10-21T07:27:00Z".parse().unwrap();
        assert_eq!(
            response_metadata("HTTP/1.1 429 Rate\r\nRetry-After: 17\r\n", now),
            (429, Some(17))
        );
        assert_eq!(response_metadata("HTTP/1.1 200 Connected\r\nRetry-After: 9\r\n\r\nHTTP/2 429\r\nretry-after: Wed, 21 Oct 2015 07:28:00 GMT\r\n",now),(429,Some(60)));
    }
    #[test]
    fn rate_limit_retains_the_real_provider_reset() {
        let (url, handle) = server(vec![response(
            429,
            "Retry-After: 2\r\n",
            r#"{"error":{"message":"Too many requests","code":"rate_limit"}}"#,
        )]);
        let result = request_completion(
            &url,
            "test-key",
            &json!({}),
            RequestLimits {
                retries: 0,
                ..Default::default()
            },
            &mut Vec::new(),
        )
        .unwrap();
        assert!(result.rate_limited);
        assert_eq!(result.retry_after_seconds, Some(2));
        handle.join().unwrap();
    }
    #[test]
    fn billing_exhaustion_requires_owner_action_instead_of_an_endless_rate_retry() {
        let (url, handle) = server(vec![response(
            402,
            "",
            r#"{"error":{"message":"Quota exhausted","code":"insufficient_quota"}}"#,
        )]);
        let result = request_completion(
            &url,
            "test-key",
            &json!({}),
            RequestLimits {
                retries: 0,
                ..Default::default()
            },
            &mut Vec::new(),
        )
        .unwrap();
        assert!(result.non_retryable);
        assert!(!result.rate_limited);
        handle.join().unwrap();
    }
    #[test]
    fn temporary_server_failures_retry_and_then_return_the_complete_response() {
        let body="data: {\"choices\":[{\"delta\":{\"content\":\"complete\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        let (url, handle) = server(vec![
            response(
                503,
                "",
                r#"{"error":{"message":"Temporarily unavailable"}}"#,
            ),
            response(200, "", body),
        ]);
        let result = request_completion(
            &url,
            "test-key",
            &json!({}),
            RequestLimits {
                retries: 1,
                ..Default::default()
            },
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(result.content, "complete");
        assert!(result.error.is_none());
        handle.join().unwrap();
    }
    #[test]
    fn interrupted_streams_are_not_accepted_as_finished_work() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n";
        let (url, handle) = server(vec![format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len() + 100
        )]);
        let result = stream_chat_completions(
            &url,
            "test-key",
            &json!({}),
            RequestLimits {
                retries: 0,
                ..Default::default()
            },
            &mut Vec::new(),
        );
        assert!(result.is_err());
        assert!(result.err().unwrap().to_string().contains("interrupted"));
        handle.join().unwrap();
    }
    #[test]
    fn streaming_error_envelopes_are_not_silently_treated_as_empty_successes() {
        let body = "data: {\"error\":{\"message\":\"rate limit reached\"}}\n\ndata: [DONE]\n\n";
        let (url, handle) = server(vec![response(200, "Retry-After: 9\r\n", body)]);
        let result = stream_chat_completions(
            &url,
            "test-key",
            &json!({}),
            RequestLimits {
                retries: 0,
                ..Default::default()
            },
            &mut Vec::new(),
        )
        .unwrap();
        assert!(result.rate_limited);
        assert_eq!(result.retry_after_seconds, Some(9));
        handle.join().unwrap();
    }
}
fn run_native_inner(args: &[String]) -> Result<()> {
    let mut base_url = String::new();
    let mut worktree = PathBuf::from(".");
    let mut model_override = String::new();
    let mut writes = false;
    let mut shell = false;
    let mut max_turns: u64 = 0;
    let mut limits = RequestLimits::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--base-url" if i + 1 < args.len() => {
                base_url = args[i + 1].clone();
                i += 2;
            }
            "--worktree" if i + 1 < args.len() => {
                worktree = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--model" if i + 1 < args.len() => {
                model_override = args[i + 1].clone();
                i += 2;
            }
            "--writes" if i + 1 < args.len() => {
                writes = args[i + 1] == "1";
                i += 2;
            }
            "--shell" if i + 1 < args.len() => {
                shell = args[i + 1] == "1";
                i += 2;
            }
            "--max-turns" if i + 1 < args.len() => {
                max_turns = args[i + 1].parse().context("invalid model round limit")?;
                i += 2;
            }
            "--max-output-tokens" if i + 1 < args.len() => {
                limits.output_tokens = args[i + 1].parse()?;
                i += 2;
            }
            "--request-timeout" if i + 1 < args.len() => {
                limits.timeout_seconds = args[i + 1].parse()?;
                i += 2;
            }
            "--connect-timeout" if i + 1 < args.len() => {
                limits.connect_timeout_seconds = args[i + 1].parse()?;
                i += 2;
            }
            "--request-retries" if i + 1 < args.len() => {
                limits.retries = args[i + 1].parse()?;
                i += 2;
            }
            _ => i += 1,
        }
    }

    let api_key = std::env::var("HOLT_CUSTOM_API_KEY").context("HOLT_CUSTOM_API_KEY missing")?;
    let (base, stored_model) = if !base_url.is_empty() {
        (base_url, String::new())
    } else {
        let reference =
            std::env::var("HOLT_SECRET_REF").context("custom Keychain reference missing")?;
        connection(&reference)?
    };
    let model = if model_override.is_empty() {
        stored_model
    } else {
        model_override
    };
    ensure!(!model.is_empty(), "model is required");
    let endpoint = format!("{}/chat/completions", base.trim_end_matches('/'));

    let mut prompt = String::new();
    io::stdin().read_to_string(&mut prompt)?;

    let system_prompt = if writes {
        "You are a thorough, precise senior engineer working inside an isolated workspace.\n\
         Target files are pre-loaded in the prompt — start editing on Turn 1 without unnecessary read calls.\n\
         Use `batch_write` (at most 2 files per call), `write_file`, or surgical `edit_file` calls one or two files per turn, and use `run_shell`, `api_smoke_test`, or `browser_interact` to verify zero console errors.\n\
         Do NOT run `git commit` or `holt check` — the foreman commits and verifies automatically. Reply concisely once done."
    } else {
        "You are a concise, decisive analyst inspecting a read-only repository.\n\
         SPEED & ANTI-OVERTHINKING RULE: Keep internal thinking brief (under 150 words). Do NOT over-analyze or rehearse code in your thought trace. Use `list_files`, `read_file`, or `search_files` only if essential, then return ONLY the requested JSON object immediately."
    };

    let mut messages = vec![
        json!({"role": "system", "content": system_prompt}),
        json!({"role": "user", "content": prompt}),
    ];
    let tools = tool_schemas(writes, shell);
    let model_lower = model.to_ascii_lowercase();
    let use_low_reasoning = model_lower.contains("deepseek") || model_lower.contains("flash");
    let thinking_mode = std::env::var("HOLT_DEEPSEEK_THINKING")
        .unwrap_or_else(|_| "auto".to_string())
        .to_ascii_lowercase();
    // Auto mode: allow full thinking on heavy build/coding turns (`writes == true`),
    // while keeping fast read-only stages (`review`, `ask`, `take`, `repair`) non-thinking.
    let mut disable_thinking = match thinking_mode.as_str() {
        "on" | "true" | "1" => false,
        "off" | "false" | "0" => use_low_reasoning,
        _ => false,
    };

    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut last_text = String::new();
    let mut wrote_any_file = false;
    let mut truncation_nudges: u32 = 0;
    let mut empty_build_nudges: u32 = 0;
    let _ = emit(
        &mut out,
        json!({"t": "text", "s": "[think] Reading pre-loaded context and planning edits…"}),
    );

    let mut turn = 0u64;
    loop {
        if let Some(event) = turn_limit_event(turn, max_turns) {
            emit(&mut out, event)?;
            return Ok(());
        }
        turn = turn.saturating_add(1);
        let build_payload = |no_think| {
            completion_payload(&model, &messages, &tools, limits.output_tokens, no_think)
        };

        let mut res = request_completion(
            &endpoint,
            &api_key,
            &build_payload(disable_thinking),
            limits,
            &mut out,
        )?;
        // If a provider rejects `thinking` / `enable_thinking`, seamlessly retry without them.
        if disable_thinking && res.error.is_some() && !res.rate_limited {
            disable_thinking = false;
            res = request_completion(&endpoint, &api_key, &build_payload(false), limits, &mut out)?;
        }
        if res.rate_limited
            || ((500..600).contains(&res.http_status) && res.retry_after_seconds.is_some())
        {
            emit(
                &mut out,
                json!({"t":"limit","reset_at":null,"reset_after_seconds":res.retry_after_seconds,"reason":res.error.unwrap_or_else(||format!("Provider HTTP {}",res.http_status))}),
            )?;
            return Ok(());
        }
        if let Some(err_msg) = res.error {
            emit(
                &mut out,
                json!({"t": "done", "ok": false, "summary": format!("{}{}",if res.non_retryable {"provider rejected request (non-retryable): "} else {""},truncate(&err_msg,400))}),
            )?;
            return Ok(());
        }

        if let Some(u) = res.usage.filter(|u| u.is_object()) {
            let input = u["prompt_tokens"].as_u64().unwrap_or(0);
            let output = u["completion_tokens"].as_u64().unwrap_or(0);
            let cache_read = u["prompt_tokens_details"]["cached_tokens"]
                .as_u64()
                .unwrap_or(0);
            emit(
                &mut out,
                json!({
                    "t": "usage",
                    "input": input,
                    "output": output,
                    "cache_read": cache_read,
                    "cache_write": 0,
                    "unit": "tokens"
                }),
            )?;
        }

        let content = res.content.trim();
        if !content.is_empty() {
            last_text = content.to_string();
            emit(&mut out, json!({"t": "text", "s": content}))?;
        }

        if !res.tool_calls.is_empty() && res.finish_reason.as_deref() == Some("length") {
            emit(
                &mut out,
                json!({"t":"done","ok":false,"summary":"Provider truncated tool arguments at its output-token limit; no incomplete tool calls were executed. Increase the response token setting or provider limit."}),
            )?;
            return Ok(());
        }
        if !res.tool_calls.is_empty() {
            let mut assistant_msg = json!({
                "role": "assistant",
                "content": if res.content.is_empty() { Value::Null } else { json!(res.content) },
                "tool_calls": res.tool_calls
            });
            if !res.reasoning.is_empty() {
                assistant_msg["reasoning_content"] = json!(res.reasoning);
            }
            messages.push(assistant_msg);
            for tc in &res.tool_calls {
                let call_id = tc["id"].as_str().unwrap_or("call");
                let fname = tc["function"]["name"].as_str().unwrap_or("");
                let raw_args = tc["function"]["arguments"].as_str().unwrap_or("{}");
                let parsed_args: Value =
                    serde_json::from_str(raw_args).unwrap_or_else(|_| json!({}));
                let (ok, label, result_text) =
                    exec_tool(&worktree, fname, &parsed_args, writes, shell);
                if ok && matches!(fname, "write_file" | "edit_file" | "batch_write") {
                    wrote_any_file = true;
                }
                let mark = if ok { " ✓" } else { " ✗" };
                let short_kind = fname
                    .strip_suffix("_file")
                    .or_else(|| fname.strip_suffix("_files"))
                    .or_else(|| fname.strip_prefix("run_"))
                    .unwrap_or(fname);
                let chip = if label.is_empty() {
                    format!("[tool:{short_kind}]{mark}")
                } else {
                    format!("[tool:{short_kind}] {label}{mark}")
                };
                emit(&mut out, json!({"t": "text", "s": chip}))?;
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": result_text
                }));
            }
            continue;
        }

        let truncated = res.finish_reason.as_deref() == Some("length")
            || (content.is_empty() && !res.reasoning.is_empty());
        if truncated {
            if truncation_nudges < limits.retries {
                truncation_nudges += 1;
                if thinking_mode == "off" && use_low_reasoning {
                    // Second truncation in a row: disable thinking so the model immediately emits tool calls / output.
                    disable_thinking = true;
                }
                let _ = emit(
                    &mut out,
                    json!({"t": "text", "s": format!("[think] Provider truncated the response (recovery {truncation_nudges}/{})", limits.retries)}),
                );
                messages.push(json!({
                    "role": "user",
                    "content": if writes {
                        "Your previous response was cut off at the token limit during thinking before emitting any tool call. Stop drafting code in your head and immediately call `write_file`, `batch_write` (1-2 files), or `edit_file` for the first file right now."
                    } else {
                        "Your previous response was cut off at the token limit during thinking. Stop analyzing and output ONLY the final requested JSON object right now."
                    }
                }));
                continue;
            }
            emit(
                &mut out,
                json!({"t": "done", "ok": false, "summary": "Provider truncated the response at its token limit before the task completed; adjust response tokens or provider settings"}),
            )?;
            return Ok(());
        }

        if writes && !wrote_any_file && empty_build_nudges < 1 {
            empty_build_nudges += 1;
            let _ = emit(
                &mut out,
                json!({"t": "text", "s": "[think] No files modified yet — prompting worker to apply code edits…"}),
            );
            messages.push(json!({
                "role": "assistant",
                "content": content
            }));
            messages.push(json!({
                "role": "user",
                "content": "You finished without modifying any files. Apply the required code and test changes now using `write_file`, `batch_write`, or `edit_file`."
            }));
            continue;
        }

        emit(
            &mut out,
            json!({"t": "done", "ok": true, "summary": last_text}),
        )?;
        return Ok(());
    }
}

/// Normalize either native Holt events (passed straight through) or legacy opencode JSONL events.
fn parse(v: &Value, ended: &mut Option<bool>) -> Vec<Value> {
    if v["t"].is_string() {
        if v["t"] == "done" {
            *ended = Some(v["ok"] == true);
        } else if v["t"] == "limit" {
            *ended = Some(false);
        }
        return vec![v.clone()];
    }
    let part = &v["part"];
    match v["type"].as_str().unwrap_or("") {
        "text" => match part["text"].as_str().map(str::trim) {
            Some(text) if !text.is_empty() => vec![json!({"t":"text","s":text})],
            _ => vec![],
        },
        "tool_use" => {
            let tool = part["tool"].as_str().unwrap_or("").trim();
            if tool.is_empty() {
                return vec![];
            }
            let input = &part["state"]["input"];
            let target = input["filePath"]
                .as_str()
                .or_else(|| input["path"].as_str())
                .or_else(|| input["command"].as_str())
                .or_else(|| input["pattern"].as_str())
                .or_else(|| part["state"]["title"].as_str())
                .unwrap_or("")
                .trim();
            let status = part["state"]["status"].as_str().unwrap_or("");
            let mark = match status {
                "completed" => " ✓",
                "error" => " ✗",
                _ => "",
            };
            let short_target: String = target.chars().take(90).collect();
            let line = if short_target.is_empty() {
                format!("[tool:{tool}]{mark}")
            } else {
                format!("[tool:{tool}] {short_target}{mark}")
            };
            vec![json!({"t":"text","s":line})]
        }
        "step_finish" => {
            let reason = part["reason"].as_str().unwrap_or("");
            *ended = Some(reason == "stop" || reason == "end_turn");
            let tokens = &part["tokens"];
            let n = |v: &Value| v.as_u64().unwrap_or(0);
            vec![json!({"t":"usage",
                "input":n(&tokens["input"]),"output":n(&tokens["output"]).saturating_add(n(&tokens["reasoning"])),
                "cache_read":n(&tokens["cache"]["read"]),"cache_write":n(&tokens["cache"]["write"]),
                "unit":"tokens","cost_usd":part["cost"].as_f64().filter(|c| *c > 0.)})]
        }
        "error" => {
            *ended = Some(false);
            let error = &v["error"];
            let message = error["data"]["message"]
                .as_str()
                .or_else(|| error["message"].as_str())
                .or_else(|| error["name"].as_str())
                .unwrap_or("api run failed");
            let lower = message.to_lowercase();
            if ["rate limit", "quota", "usage limit", "429"]
                .iter()
                .any(|word| lower.contains(word))
            {
                return vec![json!({"t":"limit","reset_at":null})];
            }
            vec![json!({"t":"done","ok":false,"summary":message})]
        }
        _ => vec![],
    }
}

fn status() -> Value {
    let reference = std::env::var("HOLT_SECRET_REF").ok();
    let target = reference.as_deref().and_then(|r| connection(r).ok());
    let has_key = std::env::var("HOLT_SECRET_PRESENT").is_ok_and(|value| value == "1");
    let host = target
        .as_ref()
        .and_then(|(url, _)| url::Url::parse(url).ok())
        .and_then(|u| u.host_str().map(String::from))
        .unwrap_or_default();
    json!({
        "units":["tokens","usd"],
        "installed":target.is_some(),
        "signed_in":has_key,
        "version":format!("native direct API · {host}"),
        "login_argv":[],
        "error":if has_key {Value::Null} else {json!("Add or replace the API key in Models")}
    })
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let method = args.get(1).context("adapter method required")?;
    match method.as_str() {
        "run-native" => return run_native(&args[2..]),
        "status" => {
            let stdout = io::stdout();
            writeln!(stdout.lock(), "{}", status())?;
        }
        "parse" => {
            let stdout = io::stdout();
            let mut out = stdout.lock();
            let mut ended = None;
            let mut done = false;
            for line in io::stdin().lock().lines() {
                if let Ok(value) = serde_json::from_str::<Value>(&line?) {
                    for event in parse(&value, &mut ended) {
                        done |= event["t"] == "done" || event["t"] == "limit";
                        writeln!(out, "{event}")?;
                        out.flush()?;
                    }
                }
            }
            if !done {
                let ok = ended == Some(true);
                let summary = if ok {
                    ""
                } else {
                    "api runner stopped before finishing"
                };
                writeln!(out, "{}", json!({"t":"done","ok":ok,"summary":summary}))?;
            }
        }
        "command" => {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text)?;
            let stdout = io::stdout();
            writeln!(stdout.lock(), "{}", command(&serde_json::from_str(&text)?)?)?;
        }
        "files" => {
            let stdout = io::stdout();
            writeln!(stdout.lock(), "[]")?;
        }
        _ => bail!("unknown adapter method {method}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REF: &str = "dev.holt.custom.v2.68747470733a2f2f6170692e646565707365656b2e636f6d2f76312f636861742f636f6d706c6574696f6e73/v2/deepseek/deepseek-flash";

    #[test]
    fn connection_yields_base_url_and_model() {
        let (base, model) = connection(REF).unwrap();
        assert_eq!(base, "https://api.deepseek.com/v1");
        assert_eq!(model, "deepseek-flash");
        assert!(connection("dev.holt.custom.v2.687474703a2f2f78/v2/x/m").is_err());
    }

    #[test]
    fn command_limits_tools_to_the_stage() {
        std::env::set_var("HOLT_SECRET_REF", REF);
        let dir = tempfile::tempdir().unwrap();
        let prompt = dir.path().join("p");
        fs::write(&prompt, "do it").unwrap();
        let build = command(&json!({"prompt_file":prompt,"worktree":"/w","model":"",
            "allow":{"write":["/w"],"shell":["git *"]}}))
        .unwrap();
        assert_eq!(build["stdin"], "do it");
        let argv = build["argv"].as_array().unwrap();
        assert!(argv.contains(&json!("run-native")));
        assert!(argv.contains(&json!("deepseek-flash")));
        let w_idx = argv.iter().position(|x| x == "--writes").unwrap();
        assert_eq!(argv[w_idx + 1], "1");
        let s_idx = argv.iter().position(|x| x == "--shell").unwrap();
        assert_eq!(argv[s_idx + 1], "1");
        assert!(
            !build.to_string().contains("sk-"),
            "no secret in the command"
        );

        let plan = command(&json!({"prompt_file":prompt,"allow":{"write":[],"shell":[]}})).unwrap();
        let plan_argv = plan["argv"].as_array().unwrap();
        let pw_idx = plan_argv.iter().position(|x| x == "--writes").unwrap();
        assert_eq!(plan_argv[pw_idx + 1], "0");
        let ps_idx = plan_argv.iter().position(|x| x == "--shell").unwrap();
        assert_eq!(plan_argv[ps_idx + 1], "0");
    }

    #[test]
    fn native_tools_stay_inside_worktree_sandbox() {
        let dir = tempfile::tempdir().unwrap();
        assert!(safe_path(dir.path(), "../escape.txt", false).is_err());
        assert!(safe_path(dir.path(), "/etc/passwd", false).is_err());
        assert!(safe_path(dir.path(), ".git/config", false).is_err());
        assert!(safe_path(dir.path(), "src/app.js", false).is_ok());

        let (ok, _, _) = exec_tool(
            dir.path(),
            "write_file",
            &json!({"path":"src/hello.txt","content":"hello world"}),
            true,
            false,
        );
        assert!(ok);
        let (ok, _, _) = exec_tool(
            dir.path(),
            "edit_file",
            &json!({"path":"src/hello.txt","old_text":"world","new_text":"holt"}),
            true,
            false,
        );
        assert!(ok);
        assert_eq!(
            fs::read_to_string(dir.path().join("src/hello.txt")).unwrap(),
            "hello holt"
        );
        // Read-only mode refuses writes and shell.
        let (ok_ro, _, _) = exec_tool(
            dir.path(),
            "write_file",
            &json!({"path":"x.txt","content":"no"}),
            false,
            false,
        );
        assert!(!ok_ro);
    }

    #[test]
    fn events_report_usage_cost_and_outcome() {
        let mut ended = None;
        let usage = parse(
            &json!({"type":"step_finish","part":{"reason":"stop","cost":0.0021,
                "tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":40,"write":0}}}}),
            &mut ended,
        );
        assert_eq!(usage[0]["input"], 100);
        assert_eq!(usage[0]["output"], 25);
        assert_eq!(usage[0]["cache_read"], 40);
        assert_eq!(usage[0]["cost_usd"], 0.0021);
        assert_eq!(ended, Some(true));
        let text = parse(&json!({"type":"text","part":{"text":" done "}}), &mut ended);
        assert_eq!(text[0]["s"], "done");
        let limit = parse(
            &json!({"type":"error","error":{"name":"APIError","data":{"message":"Rate limit reached"}}}),
            &mut ended,
        );
        assert_eq!(limit[0]["t"], "limit");
        assert_eq!(ended, Some(false));
        assert!(parse(&json!({"type":"tool_use"}), &mut ended).is_empty());
    }
}
