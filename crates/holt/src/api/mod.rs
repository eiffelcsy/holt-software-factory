//! Owner-only JSON-lines Unix socket. CLI, MCP and native app share this API.
pub(crate) mod ui;
use crate::{
    config::{self, MachineConfig},
    foreman::{self, Foreman},
    git,
    records::{
        self, frontmatter,
        item::{Effort, Kind, Status, Step},
    },
    state::now,
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{OpenOptionsExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::Arc,
};
pub struct Bound {
    listener: UnixListener,
    _lock: File,
}
pub fn bind(home: &Path) -> Result<Bound> {
    std::fs::create_dir_all(home)?;
    std::fs::set_permissions(home, std::fs::Permissions::from_mode(0o700))?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(home.join("foreman.lock"))?;
    ensure!(
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0,
        "foreman already running"
    );
    let socket = home.join("holt.sock");
    if socket.exists() {
        std::fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket)?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    Ok(Bound {
        listener,
        _lock: lock,
    })
}
fn peer_is_owner(stream: &UnixStream) -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut uid = 0;
        let mut gid = 0;
        unsafe {
            libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) == 0 && uid == libc::geteuid()
        }
    }
    #[cfg(target_os = "linux")]
    {
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                &mut cred as *mut _ as *mut libc::c_void,
                &mut len,
            ) == 0
                && cred.uid == libc::geteuid()
        }
    }
}
pub fn serve(bound: Bound, core: Arc<Foreman>) -> Result<()> {
    for stream in bound.listener.incoming() {
        let stream = stream?;
        if !peer_is_owner(&stream) {
            continue;
        }
        let core = core.clone();
        std::thread::spawn(move || {
            let _ = connection(stream, core);
        });
    }
    Ok(())
}
/// Projects whose Start is running its standard checks.
static STARTING: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());
/// Unpause a project whose checks passed, and requeue what a pause interrupted.
fn resume_project(core: &Arc<Foreman>, name: &str, until: Option<&str>) -> Result<()> {
    core.store()?.db.execute(
        "UPDATE project SET paused=0,paused_until=?2 WHERE name=?1",
        params![name, until],
    )?;
    // Close any open circuit-breaker card for this project so UI stays in sync with resume.
    let _ = core.store()?.db.execute(
        "UPDATE needs_you SET answer='resume', answered_at=?2 WHERE project=?1 AND kind='circuit_breaker' AND answered_at IS NULL",
        params![name, crate::state::now()],
    );
    // Owner starts waiting on a pause count from the resume click.
    core.store()?.db.execute(
        "UPDATE run SET owner_at=?2 WHERE project=?1 AND status='queued' AND force_start=1",
        params![name, crate::state::now()],
    )?;
    let interrupted: Vec<_> = core
        .store()?
        .runs(true)?
        .into_iter()
        .filter(|r| r.project == name && r.status == "interrupted")
        .map(|r| r.id)
        .collect();
    for id in interrupted {
        let agent: Option<String> =
            core.store()?
                .db
                .query_row("SELECT agent FROM run WHERE id=?1", [id], |r| r.get(0))?;
        if agent.as_deref() == Some("verification") {
            core.change(
                id,
                "needs_owner",
                "retry checks and review of the existing implementation",
            )?;
            let r = core
                .store()?
                .runs(false)?
                .into_iter()
                .find(|r| r.id == id)
                .context("run missing")?;
            core.store()?.ask(&r.project,"failed",Some(&r.item),Some(r.step),&json!({"run":id,"verification_only":true,"report":"Verification was interrupted. Retry checks and review; no build agent will run."}))?;
        } else if agent.as_deref() == Some("owner") {
            core.change(id, "needs_owner", "resubmit owner branch for verification")?;
        } else {
            core.change(id, "queued", "owner resumed")?;
        }
    }
    core.store()?.event(Some(name), "resume", "")?;
    Ok(())
}
fn connection(mut stream: UnixStream, core: Arc<Foreman>) -> Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
    let mut line = String::new();
    let mut reader = BufReader::new(stream.try_clone()?);
    // Requests are bounded so a broken client cannot exhaust the daemon, while allowing
    // up to 25 MB base64-encoded voice audio / 12 MB attachments / 8 MB wallpapers.
    use std::io::Read;
    reader
        .by_ref()
        .take(40 * 1024 * 1024)
        .read_line(&mut line)?;
    ensure!(line.ends_with('\n'), "request too large or incomplete");
    let req: Value = serde_json::from_str(&line)?;
    let id = req["id"].clone();
    if req["method"] == "subscribe" {
        let mut cursor = req["params"]["after"].as_i64().unwrap_or(0);
        loop {
            let events = events(&core, cursor)?;
            for event in events.as_array().into_iter().flatten() {
                cursor = event["id"].as_i64().unwrap_or(cursor);
                writeln!(stream, "{}", json!({"event":event}))?;
                stream.flush()?;
            }
            let lock = core
                .wake
                .0
                .lock()
                .map_err(|_| anyhow::anyhow!("wake lock"))?;
            let _ = core
                .wake
                .1
                .wait_timeout(lock, std::time::Duration::from_secs(30));
            writeln!(stream, "{}", json!({"heartbeat":true}))?;
            stream.flush()?;
        }
    }
    let result = dispatch(
        &core,
        req["method"].as_str().context("method required")?,
        &req["params"],
    );
    let response = match result {
        Ok(result) => json!({"id":id,"ok":true,"result":result}),
        Err(e) => json!({"id":id,"ok":false,"error":format!("{e:#}")}),
    };
    writeln!(stream, "{response}")?;
    Ok(())
}
pub fn call(method: &str, params: Value) -> Result<Value> {
    call_at(&config::home()?, method, params)
}
pub fn call_at(home: &Path, method: &str, params: Value) -> Result<Value> {
    let can_retry = matches!(
        method,
        "ui_snapshot"
            | "daemon_version"
            | "doctor"
            | "check_update"
            | "assistant_history"
            | "voice_status"
            | "image_gen_status"
            | "export_settings"
            | "endpoint_info"
            | "agents_status"
    );
    let max_attempts = if can_retry { 2 } else { 1 };
    let mut last_err: Option<anyhow::Error> = None;
    for attempt in 0..max_attempts {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        let result: Result<Value> = (|| {
            let mut stream = UnixStream::connect(home.join("holt.sock"))
                .context("start the foreman: holt foreman install")?;
            let read_secs = if matches!(
                method,
                "assistant_ask"
                    | "generate_design_previews"
                    | "apply_design_preview"
                    | "voice_transcribe"
            ) {
                600
            } else {
                120
            };
            stream.set_read_timeout(Some(std::time::Duration::from_secs(read_secs)))?;
            writeln!(
                stream,
                "{}",
                json!({"id":1,"method":method,"params":params})
            )?;
            let mut text = String::new();
            BufReader::new(stream).read_line(&mut text)?;
            ensure!(
                !text.trim().is_empty(),
                "foreman closed connection before responding (restarting?); please retry"
            );
            let response: Value = serde_json::from_str(&text)
                .with_context(|| format!("invalid daemon response for {method}"))?;
            ensure!(
                response["ok"] == true,
                "{}",
                response["error"].as_str().unwrap_or("API error")
            );
            Ok(response["result"].clone())
        })();
        match result {
            Ok(v) => return Ok(v),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("API call failed for {method}")))
}
/// Both prices given → a price; both blank → none. Values are USD per million tokens.
/// Every stage a connection can be allowed to run.
const STAGES: [&str; 7] = [
    "build",
    "plan",
    "direction",
    "research",
    "prioritise",
    "review",
    "status",
];
/// The ticked stages in canonical order; all of them means no restriction.
fn stages(p: &Value) -> Result<Option<Vec<String>>> {
    let chosen = p["stages"]
        .as_array()
        .context("choose stages")?
        .iter()
        .map(|s| s.as_str().context("stage names are text"))
        .collect::<Result<Vec<_>>>()?;
    ensure!(!chosen.is_empty(), "choose at least one stage");
    ensure!(chosen.iter().all(|s| STAGES.contains(s)), "unknown stage");
    let ordered: Vec<String> = STAGES
        .iter()
        .filter(|s| chosen.contains(s))
        .map(|s| s.to_string())
        .collect();
    Ok((ordered.len() < STAGES.len()).then_some(ordered))
}
fn price(p: &Value) -> Result<Option<crate::config::Price>> {
    let read = |key: &str| -> Result<Option<f64>> {
        match &p[key] {
            Value::Null => Ok(None),
            Value::String(s) if s.trim().is_empty() => Ok(None),
            Value::String(s) => Ok(Some(s.trim().parse().context("price must be a number")?)),
            v => Ok(Some(v.as_f64().context("price must be a number")?)),
        }
    };
    let cached_input = read("price_cached_input")?;
    if let Some(ci) = cached_input {
        ensure!(
            ci.is_finite() && ci >= 0.,
            "cached input price must be zero or more"
        );
    }
    match (read("price_input")?, read("price_output")?) {
        (None, None) => Ok(None),
        (Some(input), Some(output)) => {
            ensure!(
                [input, output].iter().all(|v| v.is_finite() && *v >= 0.),
                "prices must be zero or more"
            );
            Ok(Some(crate::config::Price {
                input,
                output,
                cached_input,
            }))
        }
        _ => anyhow::bail!("enter both the input and the output price"),
    }
}
fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key].as_str().with_context(|| format!("{key} required"))
}
fn id_preview(name: &str) -> String {
    let id: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    id.trim_matches('-').to_string()
}
fn events(core: &Foreman, after: i64) -> Result<Value> {
    let store = core.store()?;
    let mut q = store
        .db
        .prepare("SELECT id,at,project,kind,detail FROM event WHERE id>?1 ORDER BY id LIMIT 200")?;
    let rows=q.query_map([after],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"at":r.get::<_,String>(1)?,"project":r.get::<_,Option<String>>(2)?,"kind":r.get::<_,String>(3)?,"detail":r.get::<_,Option<String>>(4)?})))?;
    Ok(json!(rows.collect::<rusqlite::Result<Vec<_>>>()?))
}
fn project(core: &Foreman, p: &Value) -> Result<(String, PathBuf)> {
    let name = required(p, "project")?.to_string();
    let path = core.store()?.project_path(&name)?;
    Ok((name, path))
}
pub(crate) fn provision_database(
    core: &Foreman,
    name: &str,
    path: &Path,
    provider: &str,
) -> Result<Value> {
    let ensure_gitignore_env = |dir: &Path| {
        let gi = dir.join(".gitignore");
        let existing = std::fs::read_to_string(&gi).unwrap_or_default();
        if !existing.lines().any(|l| l.trim() == ".env") {
            let mut next = existing;
            if !next.is_empty() && !next.ends_with('\n') {
                next.push('\n');
            }
            next.push_str(".env\n");
            let _ = std::fs::write(&gi, next);
        }
    };
    let write_database_url = |dir: &Path, db_url: &str| -> Result<()> {
        ensure_gitignore_env(dir);
        let env_path = dir.join(".env");
        let existing = std::fs::read_to_string(&env_path).unwrap_or_default();
        let mut lines: Vec<String> = existing
            .lines()
            .filter(|l| !l.trim_start().starts_with("DATABASE_URL="))
            .map(String::from)
            .collect();
        lines.push(format!("DATABASE_URL={db_url}"));
        std::fs::write(&env_path, format!("{}\n", lines.join("\n")))?;
        Ok(())
    };
    match provider {
        "supabase" => {
            if !path.join("supabase/config.toml").is_file() {
                let init = std::process::Command::new("supabase")
                    .args(["init"])
                    .current_dir(path)
                    .output()
                    .context(
                        "run supabase init (install via `brew install supabase/tap/supabase`)",
                    )?;
                ensure!(
                    init.status.success(),
                    "supabase init failed: {}",
                    String::from_utf8_lossy(&init.stderr).trim()
                );
            }
            let push = std::process::Command::new("supabase")
                .args(["db", "push"])
                .current_dir(path)
                .output()
                .context("run supabase db push")?;
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&push.stdout),
                String::from_utf8_lossy(&push.stderr)
            );
            if push.status.success() {
                core.store()?
                    .event(Some(name), "provision_db", "supabase db push succeeded")?;
                Ok(
                    json!({"ok": true, "provider": "supabase", "message": "Supabase schema pushed successfully.", "output": combined.trim().chars().take(600).collect::<String>()}),
                )
            } else {
                Ok(json!({
                    "ok": false,
                    "provider": "supabase",
                    "message": "Supabase initialized locally. Link a hosted project once with `supabase login && supabase link` to push live.",
                    "output": combined.trim().chars().take(500).collect::<String>()
                }))
            }
        }
        "neon" | "neonctl" => {
            let conn = std::process::Command::new("neonctl")
                .args(["connection-string"])
                .current_dir(path)
                .output()
                .context("run neonctl (install via `npm i -g neonctl && neonctl auth`)")?;
            let db_url = if conn.status.success() {
                String::from_utf8_lossy(&conn.stdout).trim().to_string()
            } else {
                let create = std::process::Command::new("neonctl")
                    .args(["projects", "create", "--name", name, "--output", "json"])
                    .current_dir(path)
                    .output()
                    .context("run neonctl projects create")?;
                ensure!(
                    create.status.success(),
                    "neonctl failed (run `neonctl auth` first): {}",
                    String::from_utf8_lossy(&create.stderr).trim()
                );
                let parsed: Value = serde_json::from_slice(&create.stdout).unwrap_or(Value::Null);
                parsed["connection_uris"][0]["connection_uri"]
                    .as_str()
                    .unwrap_or("")
                    .to_string()
            };
            ensure!(
                !db_url.is_empty(),
                "Neon did not return a connection string; run `neonctl auth` first."
            );
            write_database_url(path, &db_url)?;
            core.store()?.event(
                Some(name),
                "provision_db",
                "Neon Postgres DATABASE_URL written to .env",
            )?;
            Ok(json!({
                "ok": true,
                "provider": "neon",
                "message": "Neon serverless Postgres connected — DATABASE_URL written to gitignored .env"
            }))
        }
        "postgres" | "psql" => {
            let db_name: String = format!(
                "holt_{}",
                name.chars()
                    .map(|c| if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '_'
                    })
                    .collect::<String>()
            );
            let existing_url = std::fs::read_to_string(path.join(".env"))
                .ok()
                .and_then(|t| {
                    t.lines()
                        .find_map(|l| l.trim().strip_prefix("DATABASE_URL=").map(String::from))
                });
            let db_url = if let Some(u) = existing_url {
                u
            } else {
                let _ = std::process::Command::new("createdb")
                    .arg(&db_name)
                    .output();
                let u = format!("postgres://localhost/{db_name}");
                write_database_url(path, &u)?;
                u
            };
            let schema = [
                path.join("schema.sql"),
                path.join("db/schema.sql"),
                path.join("sql/schema.sql"),
            ]
            .into_iter()
            .find(|f| f.is_file());
            let mut applied = false;
            if let Some(sf) = schema {
                let out = std::process::Command::new("psql")
                    .arg(&db_url)
                    .arg("-f")
                    .arg(&sf)
                    .output()
                    .context("run psql (install via `brew install postgresql@16`)")?;
                ensure!(
                    out.status.success(),
                    "psql schema apply failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
                applied = true;
            }
            core.store()?.event(
                Some(name),
                "provision_db",
                &format!("Postgres ready ({db_name})"),
            )?;
            Ok(json!({
                "ok": true,
                "provider": "postgres",
                "message": if applied {
                    format!("Postgres connected ({db_name}) and schema.sql applied; DATABASE_URL saved to .env.")
                } else {
                    format!("Postgres ready ({db_name}); DATABASE_URL saved to gitignored .env.")
                }
            }))
        }
        _ => anyhow::bail!(
            "unsupported database provider `{provider}` (use supabase, neon, or postgres)"
        ),
    }
}

pub fn dispatch(core: &Arc<Foreman>, method: &str, p: &Value) -> Result<Value> {
    match method {
        "ui_snapshot" => ui::snapshot(core, p["project"].as_str().unwrap_or("")),
        "route_snapshot" => {
            let (_, path) = project(core, p)?;
            let text = std::fs::read_to_string(path.join(crate::config::PATH))?;
            Ok(json!(crate::config::ProjectConfig::parse(&text)?.route))
        }
        "ui_item" => ui::item(core, required(p, "project")?, required(p, "id")?),
        "set_project_route" => {
            let (name, path) = project(core, p)?;
            let stage = required(p, "stage")?;
            ensure!(
                matches!(
                    stage,
                    "direction"
                        | "kickoff"
                        | "research"
                        | "prioritise"
                        | "plan"
                        | "ui_build"
                        | "build"
                        | "prereview"
                        | "review"
                        | "review_guarded"
                        | "repair"
                ),
                "unknown routing stage"
            );
            let workers: Vec<String> = p["workers"]
                .as_array()
                .or_else(|| p["chain"].as_array())
                .or_else(|| p["models"].as_array())
                .context("workers must be an array")?
                .iter()
                .map(|worker| {
                    worker
                        .as_str()
                        .with_context(|| "route worker must be a string")
                        .map(str::trim)
                        .map(String::from)
                })
                .collect::<Result<_>>()?;
            let mut machine = MachineConfig::load(&core.home)?;
            let had_input = !workers.is_empty();
            // Automatically prune deleted/stale model names AND stale bare gateway names
            // (when a custom endpoint has expanded into explicit `gateway:model` entries)
            // so newly selected models never get stuck behind an old gateway name at #1.
            let is_valid_worker =
                |agents: &std::collections::BTreeMap<String, crate::config::Agent>,
                 w: &str|
                 -> bool {
                    if let Some((agent_name, model_id)) = w.split_once(':') {
                        agents.get(agent_name).is_some_and(|a| {
                            a.models.is_empty() || a.models.iter().any(|m| m == model_id)
                        })
                    } else {
                        agents.get(w).is_some_and(|a| a.models.is_empty())
                    }
                };
            let mut workers: Vec<String> = workers
                .into_iter()
                .filter(|w| is_valid_worker(&machine.agents, w))
                .collect();
            if had_input && workers.is_empty() {
                anyhow::bail!(
                    "route contains unknown model (none of the selected models exist in Models)"
                );
            }
            let mut machine_changed = false;
            for worker in &workers {
                let agent = worker.split(':').next().unwrap_or(worker);
                if let Some(a) = machine.agents.get_mut(agent) {
                    if let Some(stages) = &mut a.stages {
                        if !stages.iter().any(|s| s == stage) {
                            stages.push(stage.to_string());
                            machine_changed = true;
                        }
                    }
                }
            }
            if machine_changed {
                machine.save(&core.home)?;
            }
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            let original = std::fs::read_to_string(path.join(crate::config::PATH))?;
            let mut project = crate::config::ProjectConfig::parse(&original)?;
            // Also prune deleted models and stale bare gateway names from other stages.
            for route_val in project.route.values_mut() {
                if let crate::config::AgentRoute::Agents(list) = route_val {
                    list.retain(|w| is_valid_worker(&machine.agents, w));
                }
            }
            project.route.retain(
                |_, v| !matches!(v, crate::config::AgentRoute::Agents(list) if list.is_empty()),
            );
            workers.dedup();
            if workers.is_empty() {
                project.route.remove(stage);
            } else {
                project.route.insert(
                    stage.to_string(),
                    crate::config::AgentRoute::Agents(workers.clone()),
                );
            }
            let mut value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&original)?;
            value["route"] = serde_yaml_ng::to_value(&project.route)?;
            let text = serde_yaml_ng::to_string(&value)?;
            crate::config::ProjectConfig::parse(&text)?;
            crate::records::write_atomic(&path.join(crate::config::PATH), &text)?;
            if let Err(error) =
                foreman::run::commit(&path, "Owner: update route group", &[crate::config::PATH])
            {
                crate::records::write_atomic(&path.join(crate::config::PATH), &original)?;
                return Err(error.context("save route group"));
            }
            // Clear auto-escalation redirects on queued runs for this project so changing routes takes effect immediately.
            if stage == "build" || stage == "ui_build" {
                if let Ok(runs) = core.store().and_then(|s| s.runs(true)) {
                    for r in runs {
                        if r.project == name && r.status == "queued" {
                            let rp = core.home.join("requests").join(format!("{}.json", r.id));
                            if let Ok(txt) = std::fs::read_to_string(&rp) {
                                if let Ok(mut req) = serde_json::from_str::<Value>(&txt) {
                                    if req["auto_escalated"] == true {
                                        if let Some(obj) = req.as_object_mut() {
                                            obj.remove("route");
                                            obj.remove("auto_escalated");
                                        }
                                        let _ = crate::records::write_atomic(&rp, &req.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            core.notify();
            Ok(json!(project.route))
        }
        "project_config" | "write_project_config" | "check_project" => {
            ui::project_config(core, method, p)
        }
        "status" => {
            let store = core.store()?;
            Ok(
                json!({"running":true,"revision":core.revision(),"home":core.home,"projects":store.projects()?,"runs":store.runs(true)?}),
            )
        }
        "open_url" => {
            let url = required(p, "url")?.trim();
            ensure!(
                url.starts_with("https://") || url.starts_with("http://"),
                "only http(s) URLs may be opened"
            );
            #[cfg(target_os = "macos")]
            let status = std::process::Command::new("open").arg(url).status()?;
            #[cfg(not(target_os = "macos"))]
            let status = std::process::Command::new("xdg-open").arg(url).status()?;
            ensure!(status.success(), "failed to open URL");
            Ok(json!({ "opened": url }))
        }
        "projects" => core.store()?.projects(),
        "runs" => Ok(serde_json::to_value(
            core.store()?.runs(p["active"].as_bool().unwrap_or(false))?,
        )?),
        "events" => events(core, p["after"].as_i64().unwrap_or(0)),
        "pending_needs" => {
            let count: i64 = core.store()?.db.query_row(
                "SELECT count(*) FROM needs_you WHERE answered_at IS NULL AND shown_at IS NULL",
                [],
                |r| r.get(0),
            )?;
            Ok(json!(count))
        }
        "digest" => Ok(json!(foreman::report::digest(core)?)),
        "machine_config" => Ok(serde_json::to_value(MachineConfig::load(&core.home)?)?),
        "write_machine_config" => {
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let config: MachineConfig = serde_json::from_value(p.clone())?;
            config.save(&core.home)?;
            MachineConfig::load(&core.home)?;
            core.notify();
            Ok(json!(true))
        }
        "set_agent_enabled" => {
            let name = required(p, "name")?;
            let enabled = p["enabled"].as_bool().context("enabled boolean required")?;
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut config = MachineConfig::load(&core.home)?;
            config
                .agents
                .get_mut(name)
                .context("unknown agent connection")?
                .enabled = enabled;
            config.save(&core.home)?;
            core.store()?.event(
                None,
                "agent_enabled",
                &json!({"name":name,"enabled":enabled}).to_string(),
            )?;
            core.notify();
            Ok(serde_json::to_value(config)?)
        }
        "endpoint_info" => {
            let name = required(p, "name")?.trim();
            let config = MachineConfig::load(&core.home)?;
            let agent = config.agents.get(name).context("unknown connection")?;
            let reference = agent
                .secret_ref
                .as_deref()
                .context("not a custom API connection")?;
            let (endpoint_url, default_model) = decode_secret_ref_info(reference)?;
            let base_url = normalize_endpoint_key(&endpoint_url);
            let has_key = reference
                .split_once('/')
                .is_some_and(|(s, a)| crate::keychain::has(s, a));
            Ok(json!({
                "name": name,
                "base_url": base_url,
                "model": default_model,
                "has_key": has_key,
            }))
        }
        "update_connection" => {
            let old_name = required(p, "name")?.trim().to_string();
            let parsed_stages = if p.get("stages").is_some() {
                Some(stages(p)?)
            } else {
                None
            };
            let parsed_price = if p.get("price").is_some()
                || p.get("price_input").is_some()
                || p.get("price_output").is_some()
                || p.get("price_cached_input").is_some()
            {
                Some(price(p)?)
            } else {
                None
            };
            let new_name_raw = p["new_name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let target_name = if let Some(nn) = new_name_raw {
                let id = id_preview(nn);
                ensure!(
                    !id.is_empty() && id.len() <= 64,
                    "connection name must contain letters or numbers (max 64 chars)"
                );
                ensure!(
                    !id.starts_with("custom-"),
                    "name uses a reserved custom-connection prefix"
                );
                id
            } else {
                old_name.clone()
            };
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut config = MachineConfig::load(&core.home)?;
            let renaming = target_name != old_name;
            if renaming {
                ensure!(
                    !config.agents.contains_key(&target_name),
                    "a connection named '{target_name}' already exists"
                );
            }
            let mut agent = config
                .agents
                .get(&old_name)
                .cloned()
                .context("unknown agent connection")?;
            if let Some(s) = parsed_stages {
                agent.stages = s;
            }
            // Subscriptions are not billed per token.
            if agent.secret_ref.is_some() {
                if let Some(pr) = parsed_price {
                    agent.price = pr;
                }
            }
            if let Some(model_id) = p["model_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if p["clear_override"] == true {
                    agent.model_overrides.remove(model_id);
                } else {
                    let mut ovr = agent
                        .model_overrides
                        .get(model_id)
                        .cloned()
                        .unwrap_or_default();
                    if let Some(v) = p.get("vision") {
                        ovr.vision = v.as_bool();
                    }
                    if let Some(v) = p.get("reasoning_effort") {
                        ovr.reasoning_effort = v
                            .as_str()
                            .map(|s| s.trim().to_ascii_lowercase())
                            .filter(|s| !s.is_empty() && s != "auto");
                    }
                    if let Some(v) = p.get("context_window") {
                        ovr.context_window = v.as_u64().filter(|&n| n > 0);
                    }
                    if let Some(v) = p.get("max_output_tokens") {
                        ovr.max_output_tokens = v.as_u64().filter(|&n| n > 0);
                    }
                    if let Some(v) = p.get("max_turns") {
                        ovr.max_turns = v.as_u64().filter(|&n| n > 0);
                    }
                    if let Some(v) = p.get("hide_from_stages") {
                        ovr.hide_from_stages = v.as_bool();
                    }
                    if ovr == crate::config::ModelOverride::default() {
                        agent.model_overrides.remove(model_id);
                    } else {
                        agent.model_overrides.insert(model_id.to_string(), ovr);
                    }
                }
            } else {
                if let Some(v) = p.get("vision") {
                    agent.vision = v.as_bool();
                }
                if let Some(v) = p.get("reasoning_effort") {
                    agent.reasoning_effort = v
                        .as_str()
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty() && s != "auto");
                }
                if let Some(v) = p.get("context_window") {
                    agent.context_window = v.as_u64().filter(|&n| n > 0);
                }
                if let Some(v) = p.get("max_output_tokens") {
                    agent.max_output_tokens = v.as_u64().filter(|&n| n > 0);
                }
                if let Some(v) = p.get("max_turns") {
                    agent.max_turns = v.as_u64().filter(|&n| n > 0);
                }
                if let Some(v) = p.get("hide_from_stages") {
                    agent.hide_from_stages = v.as_bool();
                }
            }
            if let Some(arr) = p.get("models").and_then(Value::as_array) {
                let mut ms: Vec<String> = arr
                    .iter()
                    .filter_map(|v| {
                        v.as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                    })
                    .collect();
                ms.sort();
                ms.dedup();
                agent.models = ms;
            }

            // Update custom endpoint URL, default model ID, API key, and/or Keychain entry if changed.
            let mut old_keychain_to_delete: Option<(String, String)> = None;
            let mut new_keychain_created: Option<(String, String)> = None;
            if let Some(old_ref) = agent.secret_ref.clone() {
                let (old_endpoint, old_model) = decode_secret_ref_info(&old_ref)?;
                let new_endpoint = match p["base_url"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(raw_url) => custom_endpoint(raw_url)?,
                    None => old_endpoint.clone(),
                };
                let new_model = match p["model"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(m) => {
                        ensure!(
                            crate::keychain::safe_field(m),
                            "provider model name cannot contain spaces or quotes"
                        );
                        m.to_string()
                    }
                    None => old_model.clone(),
                };
                let new_key_input = p["api_key"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let endpoint_url =
                    url::Url::parse(&new_endpoint).context("invalid endpoint URL")?;
                let host = endpoint_url.host_str().unwrap_or("").to_ascii_lowercase();
                let is_loopback =
                    matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]");
                if let Some(k) = new_key_input {
                    if !is_loopback {
                        ensure!(k.len() >= 8, "API key is too short");
                    }
                }
                let ref_changed =
                    renaming || new_endpoint != old_endpoint || new_model != old_model;
                let (old_svc, old_acct) = old_ref
                    .split_once('/')
                    .context("invalid Keychain reference")?;
                if ref_changed {
                    let new_svc = format!(
                        "dev.holt.custom.v2.{}",
                        new_endpoint
                            .as_bytes()
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>()
                    );
                    let new_acct = format!("v2/{target_name}/{new_model}");
                    let new_ref = format!("{new_svc}/{new_acct}");
                    let key_to_store = match new_key_input {
                        Some(k) => k.to_string(),
                        None => crate::keychain::get(old_svc, old_acct).unwrap_or_else(|_| {
                            if is_loopback {
                                "local-no-key".into()
                            } else {
                                String::new()
                            }
                        }),
                    };
                    ensure!(
                        !key_to_store.is_empty(),
                        "existing API key could not be read from Keychain; enter a new API key to update this endpoint"
                    );
                    crate::keychain::set(&new_svc, &new_acct, &key_to_store)?;
                    new_keychain_created = Some((new_svc, new_acct));
                    agent.secret_ref = Some(new_ref);
                    old_keychain_to_delete = Some((old_svc.to_string(), old_acct.to_string()));
                    // Migrate hidden_models key if base URL changed.
                    let old_ep_key = normalize_endpoint_key(&old_endpoint);
                    let new_ep_key = normalize_endpoint_key(&new_endpoint);
                    if old_ep_key != new_ep_key {
                        if let Some(hidden) = config.hidden_models.remove(&old_ep_key) {
                            config.hidden_models.entry(new_ep_key).or_insert(hidden);
                        }
                    }
                } else if let Some(k) = new_key_input {
                    crate::keychain::set(old_svc, old_acct, k)?;
                }
            }

            // Rename dedicated account and agent entry when connection name changed.
            let old_dedicated_acct = format!("{old_name}-account");
            let new_dedicated_acct = format!("{target_name}-account");
            if renaming {
                if agent.secret_ref.is_some()
                    && config.accounts.contains_key(&old_dedicated_acct)
                    && !config.accounts.contains_key(&new_dedicated_acct)
                {
                    if let Some(acct_val) = config.accounts.remove(&old_dedicated_acct) {
                        config.accounts.insert(new_dedicated_acct.clone(), acct_val);
                    }
                    for a in &mut agent.accounts {
                        if a == &old_dedicated_acct {
                            *a = new_dedicated_acct.clone();
                        }
                    }
                }
                config.agents.remove(&old_name);
            }
            config.agents.insert(target_name.clone(), agent);
            if let Err(err) = config.validate().and_then(|_| config.save(&core.home)) {
                if let Some((ns, na)) = new_keychain_created {
                    let _ = crate::keychain::delete(&ns, &na);
                }
                return Err(err);
            }
            if let Some((os, oa)) = old_keychain_to_delete {
                if new_keychain_created
                    .as_ref()
                    .is_some_and(|(ns, na)| ns != &os || na != &oa)
                {
                    let _ = crate::keychain::delete(&os, &oa);
                }
            }
            // Rewrite every project's `.factory/config.yaml` route entries from old_name -> target_name.
            if renaming {
                for (proj_name, proj) in &config.projects {
                    let cfg_path = proj.path.join(crate::config::PATH);
                    let Ok(raw) = std::fs::read_to_string(&cfg_path) else {
                        continue;
                    };
                    let Ok(mut proj_cfg) = crate::config::ProjectConfig::parse(&raw) else {
                        continue;
                    };
                    let mut touched = false;
                    for route_val in proj_cfg.route.values_mut() {
                        if let crate::config::AgentRoute::Agents(list) = route_val {
                            for entry in list.iter_mut() {
                                if entry == &old_name {
                                    *entry = target_name.clone();
                                    touched = true;
                                } else if let Some(rest) =
                                    entry.strip_prefix(&format!("{old_name}:"))
                                {
                                    *entry = format!("{target_name}:{rest}");
                                    touched = true;
                                }
                            }
                        }
                    }
                    if touched {
                        if let Ok(mut doc) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&raw) {
                            if let Ok(route_yaml) = serde_yaml_ng::to_value(&proj_cfg.route) {
                                doc["route"] = route_yaml;
                                if let Ok(updated) = serde_yaml_ng::to_string(&doc) {
                                    let _ = crate::records::write_atomic(&cfg_path, &updated);
                                    let _ = foreman::run::commit(
                                        &proj.path,
                                        &format!("Owner: rename model connection {old_name} -> {target_name}"),
                                        &[crate::config::PATH],
                                    );
                                }
                            }
                        }
                        let _ = proj_name;
                    }
                }
            }
            core.notify();
            Ok(serde_json::to_value(config)?)
        }
        "add_account" => {
            let mut config = MachineConfig::load(&core.home)?;
            let requested = required(p, "id")?.trim().to_string();
            let id = id_preview(&requested);
            ensure!(
                !id.is_empty()
                    && id.len() <= 64
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
                "account name must use letters, numbers, - or _"
            );
            ensure!(!config.accounts.contains_key(&id), "account already exists");
            let model = required(p, "model")?;
            let agent = config.agents.get_mut(model).context("unknown model")?;
            ensure!(
                agent.secret_ref.is_none(),
                "custom API connections have a dedicated account"
            );
            agent.accounts.push(id.clone());
            config
                .accounts
                .insert(id.clone(), crate::config::Account::default());
            config.validate()?;
            config.save(&core.home)?;
            core.notify();
            Ok(serde_json::to_value(config)?)
        }
        "rename_account" => {
            let old = required(p, "id")?;
            let new = id_preview(required(p, "name")?);
            ensure!(
                !new.is_empty()
                    && new.len() <= 64
                    && new
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
                "account name must use letters, numbers, - or _"
            );
            ensure!(old != new, "the account name is unchanged");
            let mut config = MachineConfig::load(&core.home)?;
            let account = config.accounts.remove(old).context("unknown account")?;
            ensure!(
                !config.accounts.contains_key(&new),
                "account name already exists"
            );
            config.accounts.insert(new.clone(), account);
            for agent in config.agents.values_mut() {
                for id in &mut agent.accounts {
                    if id == old {
                        *id = new.clone();
                    }
                }
            }
            core.store()?.db.execute(
                "UPDATE run SET account=?2 WHERE account=?1",
                params![old, new],
            )?;
            core.store()?.db.execute(
                "UPDATE usage SET account=?2 WHERE account=?1",
                params![old, new],
            )?;
            core.store()?.db.execute(
                "UPDATE account_state SET account=?2 WHERE account=?1",
                params![old, new],
            )?;
            config.validate()?;
            config.save(&core.home)?;
            core.notify();
            Ok(serde_json::to_value(config)?)
        }
        "link_account" => {
            let account = required(p, "id")?;
            let model = required(p, "model")?;
            let mut config = MachineConfig::load(&core.home)?;
            ensure!(config.accounts.contains_key(account), "unknown account");
            let agent = config.agents.get_mut(model).context("unknown model")?;
            ensure!(
                agent.secret_ref.is_none(),
                "custom API connections use their Keychain account"
            );
            ensure!(
                !agent.accounts.iter().any(|id| id == account),
                "account is already attached to this model"
            );
            agent.accounts.push(account.into());
            config.validate()?;
            config.save(&core.home)?;
            core.notify();
            Ok(serde_json::to_value(config)?)
        }
        "unlink_account" => {
            let account = required(p, "id")?;
            let model = required(p, "model")?;
            let mut config = MachineConfig::load(&core.home)?;
            let agent = config.agents.get_mut(model).context("unknown model")?;
            ensure!(
                agent.accounts.iter().any(|id| id == account),
                "account is not attached to this model"
            );
            ensure!(
                agent.accounts.len() > 1,
                "a model needs at least one pacing account"
            );
            let active: i64 = core.store()?.db.query_row(
                "SELECT count(*) FROM run WHERE account=?1 AND status IN ('starting','running','checking','passed','merging','waiting_review','waiting_owner','queued')",
                [account],
                |r| r.get(0),
            )?;
            ensure!(
                active == 0,
                "stop active work before detaching this account"
            );
            agent.accounts.retain(|id| id != account);
            config.validate()?;
            config.save(&core.home)?;
            core.notify();
            Ok(serde_json::to_value(config)?)
        }
        "remove_account" => {
            let id = required(p, "id")?;
            let mut config = MachineConfig::load(&core.home)?;
            ensure!(config.accounts.contains_key(id), "unknown account");
            let active: i64 = core.store()?.db.query_row(
                "SELECT count(*) FROM run WHERE account=?1 AND status IN ('starting','running','checking','passed','merging','waiting_review','waiting_owner','queued')",
                [id],
                |r| r.get(0),
            )?;
            ensure!(
                active == 0,
                "stop or reassign active work before removing this account"
            );
            for agent in config.agents.values_mut() {
                agent.accounts.retain(|account| account != id);
            }
            let custom = config
                .agents
                .values()
                .any(|agent| agent.secret_ref.is_some() && agent.accounts.is_empty());
            ensure!(!custom, "remove the custom model instead of its account");
            config.accounts.remove(id);
            config.validate()?;
            config.save(&core.home)?;
            core.notify();
            Ok(serde_json::to_value(config)?)
        }
        "serial_ports" => {
            let mut ports = Vec::new();
            for entry in std::fs::read_dir("/dev")? {
                let p = entry?.path();
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                if name.starts_with("tty.usb")
                    || name.starts_with("cu.usb")
                    || name.starts_with("ttyACM")
                    || name.starts_with("ttyUSB")
                {
                    ports.push(p);
                }
            }
            ports.sort();
            Ok(json!(ports))
        }
        "agents_status" => {
            let config = MachineConfig::load(&core.home)?;
            let mut out = serde_json::Map::new();
            for (name, agent) in config.agents {
                let reference = agent.secret_ref.as_deref().unwrap_or_default();
                let reference = reference.replace("dev.holt.custom.", "dev.holt.custom.v2.");
                let present = reference
                    .split_once('/')
                    .is_some_and(|(service, account)| crate::keychain::has(service, account));
                out.insert(
                    name,
                    crate::adapter::call_with_env::<_, Value>(
                        &agent.adapter,
                        "status",
                        &json!({}),
                        &[
                            ("HOLT_SECRET_REF", &reference),
                            ("HOLT_SECRET_PRESENT", if present { "1" } else { "0" }),
                        ],
                    )
                    .unwrap_or_else(|e| json!({"installed":false,"error":e.to_string()})),
                );
            }
            Ok(Value::Object(out))
        }
        "adapter_status" => {
            let reference = p["secret_ref"].as_str();
            let stable_reference = reference
                .map(|reference| reference.replace("dev.holt.custom.", "dev.holt.custom.v2."));
            let present = reference
                .and_then(|reference| reference.split_once('/'))
                .is_some_and(|(service, account)| crate::keychain::has(service, account));
            crate::adapter::call_with_env::<_, Value>(
                required(p, "adapter")?,
                "status",
                &json!({}),
                &[
                    (
                        "HOLT_SECRET_REF",
                        stable_reference.as_deref().unwrap_or_default(),
                    ),
                    ("HOLT_SECRET_PRESENT", if present { "1" } else { "0" }),
                ],
            )
            .or_else(|e| Ok(json!({"installed":false,"error":e.to_string()})))
        }
        "add_custom_model" => {
            let name = required(p, "name")?.trim();
            let endpoint = custom_endpoint(
                p["base_url"]
                    .as_str()
                    .or_else(|| p["endpoint"].as_str())
                    .context("base URL is required")?,
            )?;
            let mut enabled_models: Vec<String> = p["enabled_models"]
                .as_array()
                .map(|arr| {
                    let mut v: Vec<String> = arr
                        .iter()
                        .filter_map(|x| {
                            x.as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(String::from)
                        })
                        .collect();
                    v.sort();
                    v.dedup();
                    v
                })
                .unwrap_or_default();
            let hidden_models_in: Vec<String> = p["hidden_models"]
                .as_array()
                .map(|arr| {
                    let mut v: Vec<String> = arr
                        .iter()
                        .filter_map(|x| {
                            x.as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(String::from)
                        })
                        .collect();
                    v.sort();
                    v.dedup();
                    v
                })
                .unwrap_or_default();
            let explicit_model = p["model"].as_str().unwrap_or("").trim();
            let raw_key = p["api_key"].as_str().unwrap_or("").trim();
            ensure!(
                !name.is_empty() && name.len() <= 64,
                "connection name is required"
            );
            ensure!(
                !id_preview(name).starts_with("custom-"),
                "name uses a reserved custom-connection prefix"
            );
            let endpoint_url = url::Url::parse(&endpoint).context("invalid endpoint URL")?;
            let host = endpoint_url.host_str().unwrap_or("").to_ascii_lowercase();
            let is_loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]");
            let scheme_ok = endpoint_url.scheme() == "https"
                || (endpoint_url.scheme() == "http" && is_loopback);
            ensure!(
                scheme_ok
                    && endpoint_url.host().is_some()
                    && endpoint_url.username().is_empty()
                    && endpoint_url.password().is_none()
                    && endpoint_url.fragment().is_none()
                    && endpoint_url.query().is_none(),
                "endpoint must be a credential-free HTTPS URL (or http://localhost / 127.0.0.1 for local servers)"
            );
            let api_key = if raw_key.is_empty() && is_loopback {
                "local-no-key"
            } else {
                ensure!(raw_key.len() >= 8, "API key is too short");
                raw_key
            };
            // If the caller didn't specify a model ID or pre-checked model list (e.g. quick connect
            // during onboarding), automatically probe /models so the user never has to type IDs manually.
            if explicit_model.is_empty() && enabled_models.is_empty() {
                if let Ok(models_url) = models_endpoint_url(&endpoint) {
                    let fetched = fetch_endpoint_models(&models_url, api_key).with_context(|| {
                        format!(
                            "could not auto-detect models from {models_url} — enter a Model ID manually"
                        )
                    })?;
                    let hidden_set: std::collections::BTreeSet<&str> =
                        hidden_models_in.iter().map(String::as_str).collect();
                    enabled_models = fetched
                        .into_iter()
                        .filter(|m| {
                            !hidden_set.contains(m.as_str()) && crate::keychain::safe_field(m)
                        })
                        .collect();
                }
            }
            let model_owned = if !explicit_model.is_empty() {
                explicit_model.to_string()
            } else if let Some(first) = enabled_models.first() {
                first.clone()
            } else {
                String::new()
            };
            let model = model_owned.as_str();
            ensure!(
                !model.is_empty(),
                "endpoint returned 0 models — enter a Model ID manually to connect"
            );
            ensure!(
                crate::keychain::safe_field(model),
                "provider model name cannot contain spaces or quotes"
            );
            let id = id_preview(name);
            ensure!(!id.is_empty(), "connection name needs letters or numbers");
            let service = format!(
                "dev.holt.custom.v2.{}",
                endpoint
                    .as_bytes()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>()
            );
            let account = format!("v2/{id}/{model}");
            let reference = format!("{service}/{account}");
            let route_stage_raw = p["route_stage"]
                .as_str()
                .or_else(|| p["route"].as_str())
                .unwrap_or("both");
            let route_project = p["route_project"]
                .as_bool()
                .unwrap_or(route_stage_raw != "0");
            let routed: &[&str] = match route_stage_raw {
                "build" => &["build"],
                "build_review" => &["build", "review"],
                "plan" => &["plan"],
                "review" => &["review"],
                "0" => &[],
                _ => &["plan", "review"],
            };
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut config = MachineConfig::load(&core.home)?;
            ensure!(
                !config.agents.contains_key(&id),
                "a connection with this name already exists"
            );
            crate::keychain::set(&service, &account, api_key)?;
            let account_name = format!("{id}-account");
            config.agents.insert(
                id.clone(),
                crate::config::Agent {
                    adapter: "holt-agent-api".into(),
                    accounts: vec![account_name.clone()],
                    enabled: true,
                    secret_ref: Some(reference),
                    // Allow newly added custom/API models on all stages by default (just like CLI
                    // models) so routing them to build/ui_build/plan/review always works immediately.
                    stages: None,
                    price: price(p)?,
                    vision: p.get("vision").and_then(Value::as_bool),
                    reasoning_effort: p
                        .get("reasoning_effort")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty() && s != "auto"),
                    context_window: p
                        .get("context_window")
                        .and_then(Value::as_u64)
                        .filter(|&n| n > 0),
                    max_output_tokens: p
                        .get("max_output_tokens")
                        .and_then(Value::as_u64)
                        .filter(|&n| n > 0),
                    max_turns: p
                        .get("max_turns")
                        .and_then(Value::as_u64)
                        .filter(|&n| n > 0),
                    models: if enabled_models.is_empty() {
                        Vec::new()
                    } else {
                        enabled_models.clone()
                    },
                    model_overrides: std::collections::BTreeMap::new(),
                    hide_from_stages: None,
                },
            );
            let ep_key = normalize_endpoint_key(&endpoint);
            if !hidden_models_in.is_empty() {
                config.hidden_models.insert(ep_key, hidden_models_in);
            }
            config.accounts.insert(
                account_name.clone(),
                crate::config::Account {
                    billing: Some(crate::config::Billing::Api),
                    windows: vec!["1d".into()],
                    reserve: 0.,
                    owner_hours: None,
                    monthly_cap_usd: None,
                    guess: std::collections::BTreeMap::from([("1d".into(), 1_000_000_000_000.)]),
                },
            );
            if let Err(error) = config.save(&core.home) {
                let _ = crate::keychain::delete(&service, &account);
                return Err(error);
            }
            // Only route to a project when one is actually selected & exists;
            // adding a custom endpoint with zero projects must succeed cleanly.
            let route_path = if route_project && !routed.is_empty() {
                p["project"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .and_then(|proj| core.store().ok()?.project_path(proj).ok())
            } else {
                None
            };
            if let Some(route_path) = route_path {
                let route_text = std::fs::read_to_string(route_path.join(crate::config::PATH))?;
                let mut project = crate::config::ProjectConfig::parse(&route_text)?;
                for stage in routed {
                    project.route.insert(
                        (*stage).into(),
                        crate::config::AgentRoute::Agents(vec![id.clone()]),
                    );
                }
                let mut value: serde_yaml_ng::Value = serde_yaml_ng::from_str(&route_text)?;
                value["route"] = serde_yaml_ng::to_value(project.route)?;
                let text = serde_yaml_ng::to_string(&value)?;
                crate::config::ProjectConfig::parse(&text)?;
                if let Err(error) = (|| -> Result<()> {
                    crate::records::write_atomic(&route_path.join(crate::config::PATH), &text)?;
                    foreman::run::commit(
                        &route_path,
                        &format!("Owner: route to {name}"),
                        &[crate::config::PATH],
                    )
                })() {
                    config.agents.remove(&id);
                    config.accounts.remove(&account_name);
                    let _ = config.save(&core.home);
                    let _ = crate::keychain::delete(&service, &account);
                    return Err(error.context("route custom connection"));
                }
            }
            core.notify();
            Ok(serde_json::to_value(config)?)
        }
        "remove_custom_model" => {
            let id = required(p, "name")?;
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut config = MachineConfig::load(&core.home)?;
            let agent = config
                .agents
                .remove(id)
                .context("unknown custom connection")?;
            ensure!(
                agent.secret_ref.is_some(),
                "only custom connections can be removed"
            );
            if let Some((service, account)) =
                agent.secret_ref.as_deref().and_then(|r| r.split_once('/'))
            {
                crate::keychain::delete(service, account)
                    .context("remove the custom API key from Keychain")?;
            }
            for account in agent.accounts {
                config.accounts.remove(&account);
            }
            config.save(&core.home)?;
            core.notify();
            Ok(json!(true))
        }
        "list_endpoint_models" => {
            let config = MachineConfig::load(&core.home)?;
            let (base_url, api_key) =
                if let Some(name) = p["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let agent = config.agents.get(name).context("unknown connection")?;
                    let reference = agent
                        .secret_ref
                        .as_deref()
                        .context("only custom API connections support endpoint model discovery")?;
                    let decoded_url = decode_secret_ref_endpoint(reference)?;
                    let (service, account) = reference
                        .split_once('/')
                        .context("invalid Keychain reference")?;
                    let key = crate::keychain::get(service, account).unwrap_or_default();
                    (decoded_url, key)
                } else {
                    let raw_url = p["base_url"]
                        .as_str()
                        .or_else(|| p["endpoint"].as_str())
                        .context("base URL is required")?;
                    let endpoint = custom_endpoint(raw_url)?;
                    let key = p["api_key"].as_str().unwrap_or("").trim().to_string();
                    (endpoint, key)
                };
            let models_url = models_endpoint_url(&base_url)?;
            let endpoint_key = normalize_endpoint_key(&base_url);
            let models = fetch_endpoint_models(&models_url, &api_key)?;
            let hidden = config
                .hidden_models
                .get(&endpoint_key)
                .cloned()
                .unwrap_or_default();
            let hidden_set: std::collections::BTreeSet<&str> =
                hidden.iter().map(String::as_str).collect();
            let enabled: Vec<String> = models
                .iter()
                .filter(|m| !hidden_set.contains(m.as_str()))
                .cloned()
                .collect();
            // If called for an existing connection, keep its active `models` list synced with visible models.
            if let Some(name) = p["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if let Ok(mlock) = core.repo_lock("@machine") {
                    if let Ok(_mguard) = mlock.lock() {
                        if let Ok(mut mut_cfg) = MachineConfig::load(&core.home) {
                            if let Some(a) = mut_cfg.agents.get_mut(name) {
                                if !models.is_empty() && a.models != enabled {
                                    a.models = enabled.clone();
                                    let _ = mut_cfg.save(&core.home);
                                    core.notify();
                                }
                            }
                        }
                    }
                }
            }
            Ok(json!({
                "endpoint_key": endpoint_key,
                "models_url": models_url,
                "models": models,
                "hidden": hidden,
                "enabled": enabled,
            }))
        }
        "set_endpoint_hidden_models" => {
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut config = MachineConfig::load(&core.home)?;
            let endpoint_key =
                if let Some(name) = p["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let agent = config.agents.get(name).context("unknown connection")?;
                    let reference = agent
                        .secret_ref
                        .as_deref()
                        .context("only custom API connections support hidden models")?;
                    normalize_endpoint_key(&decode_secret_ref_endpoint(reference)?)
                } else {
                    let raw_key = required(p, "endpoint_key")?.trim();
                    normalize_endpoint_key(raw_key)
                };
            let mut hidden: Vec<String> = p["hidden"]
                .as_array()
                .context("hidden must be an array")?
                .iter()
                .filter_map(|v| {
                    v.as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                })
                .collect();
            hidden.sort();
            hidden.dedup();
            let all_models: Option<Vec<String>> = p["all_models"].as_array().map(|arr| {
                let mut v: Vec<String> = arr
                    .iter()
                    .filter_map(|x| {
                        x.as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                    })
                    .collect();
                v.sort();
                v.dedup();
                v
            });
            let hidden_set: std::collections::BTreeSet<&str> =
                hidden.iter().map(String::as_str).collect();
            // Immediately sync `agent.models` for every connection pointing to this endpoint so
            // checking/unchecking a model instantly shows/hides it across Builder, Reviewer, Routing & Copilot.
            let mut updated_enabled: Option<Vec<String>> = None;
            for agent in config.agents.values_mut() {
                let matches_ep = agent
                    .secret_ref
                    .as_deref()
                    .and_then(|r| decode_secret_ref_endpoint(r).ok())
                    .is_some_and(|u| normalize_endpoint_key(&u) == endpoint_key);
                if matches_ep {
                    if let Some(ref all) = all_models {
                        let enabled: Vec<String> = all
                            .iter()
                            .filter(|m| !hidden_set.contains(m.as_str()))
                            .cloned()
                            .collect();
                        agent.models = enabled.clone();
                        updated_enabled = Some(enabled);
                    } else if !agent.models.is_empty() {
                        agent.models.retain(|m| !hidden_set.contains(m.as_str()));
                        updated_enabled = Some(agent.models.clone());
                    }
                }
            }
            if hidden.is_empty() {
                config.hidden_models.remove(&endpoint_key);
            } else {
                config
                    .hidden_models
                    .insert(endpoint_key.clone(), hidden.clone());
            }
            config.save(&core.home)?;
            core.notify();
            Ok(json!({
                "endpoint_key": endpoint_key,
                "hidden": hidden,
                "enabled": updated_enabled.unwrap_or_default(),
            }))
        }
        "test_custom_model" => {
            let id = required(p, "name")?;
            let config = MachineConfig::load(&core.home)?;
            let agent = config.agents.get(id).context("unknown connection")?;
            ensure!(
                agent.secret_ref.is_some(),
                "only custom connections can be tested"
            );
            let reference = agent
                .secret_ref
                .as_deref()
                .context("custom Keychain reference")?;
            let (configured_service, account) = reference
                .split_once('/')
                .context("custom Keychain reference")?;
            let service = if configured_service.starts_with("dev.holt.custom.v2.") {
                configured_service.to_string()
            } else {
                configured_service.replace("dev.holt.custom.", "dev.holt.custom.v2.")
            };
            let reference = if reference.starts_with("dev.holt.custom.v2.") {
                reference.to_string()
            } else {
                reference.replace("dev.holt.custom.", "dev.holt.custom.v2.")
            };
            let present = crate::keychain::has(&service, account);
            let endpoint = agent
                .secret_ref
                .as_deref()
                .and_then(|r| r.split_once('/'))
                .and_then(|(service, _)| {
                    service
                        .strip_prefix("dev.holt.custom.v2.")
                        .or_else(|| service.strip_prefix("dev.holt.custom."))
                })
                .and_then(|encoded| {
                    (0..encoded.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(encoded.get(i..i + 2)?, 16).ok())
                        .collect::<Option<Vec<_>>>()
                })
                .and_then(|bytes| String::from_utf8(bytes).ok());
            ensure!(present, "API key is missing from macOS Keychain");
            crate::adapter::call_with_env::<_, Value>(
                &agent.adapter,
                "status",
                &json!({}),
                &[
                    ("HOLT_SECRET_REF", &reference),
                    ("HOLT_SECRET_PRESENT", if present { "1" } else { "0" }),
                ],
            )
            .map(|status| json!({"status":status,"keychain_present":present,"endpoint_host":endpoint.as_deref().and_then(|url| url::Url::parse(url).ok()).and_then(|url| url.host_str().map(String::from)),"test":"validated Keychain presence and HTTPS endpoint; this button makes no paid request"}))
        }
        "add_project" => {
            let raw_path = required(p, "path")?.trim();
            let expanded_path = if let Some(rest) = raw_path.strip_prefix("~/") {
                if let Ok(home_dir) = std::env::var("HOME") {
                    PathBuf::from(home_dir).join(rest)
                } else {
                    PathBuf::from(raw_path)
                }
            } else if raw_path == "~" {
                PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| raw_path.into()))
            } else {
                PathBuf::from(raw_path)
            };
            let path = match git::root(&expanded_path) {
                Ok(root) => root.canonicalize()?,
                Err(git_err) => {
                    // If the user selected an existing non-git folder (and didn't disable auto_init),
                    // initialize a clean git repo automatically so newcomers never hit a raw git error.
                    let auto_init = p["auto_init"].as_bool().unwrap_or(true);
                    if auto_init && expanded_path.is_dir() {
                        let canonical = expanded_path.canonicalize()?;
                        git::git(&canonical, &["init", "-b", "main"])?;
                        if git::git(&canonical, &["config", "user.name"])
                            .unwrap_or_default()
                            .trim()
                            .is_empty()
                        {
                            let _ = git::git(&canonical, &["config", "user.name", "Holt Owner"]);
                        }
                        if git::git(&canonical, &["config", "user.email"])
                            .unwrap_or_default()
                            .trim()
                            .is_empty()
                        {
                            let _ =
                                git::git(&canonical, &["config", "user.email", "owner@holt.local"]);
                        }
                        if git::git(&canonical, &["rev-parse", "--verify", "HEAD"]).is_err() {
                            let _ = git::git(&canonical, &["add", "."]);
                            let _ = git::git(
                                &canonical,
                                &["commit", "--allow-empty", "-m", "Initial commit (Holt)"],
                            );
                        }
                        canonical
                    } else {
                        return Err(git_err);
                    }
                }
            };
            let explicit_name = p["name"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let name = if let Some(n) = explicit_name {
                n.to_string()
            } else {
                let raw_folder = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .context("project name")?;
                let sanitized: String = raw_folder
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                            c
                        } else {
                            '-'
                        }
                    })
                    .collect::<String>()
                    .trim_matches('-')
                    .to_string();
                if sanitized.is_empty() {
                    "project".to_string()
                } else {
                    sanitized
                }
            };
            ensure!(
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
                "project name must use letters, numbers, - or _"
            );
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            records::init::run(&path)?;
            let kickoff_model = p["kickoff_model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let ui_build_model = p["ui_build_model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let build_model = p["build_model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if kickoff_model.is_some() || ui_build_model.is_some() || build_model.is_some() {
                if let Ok(mut proj_cfg) = config::ProjectConfig::load(&path) {
                    if let Some(km) = kickoff_model {
                        proj_cfg.route.insert(
                            "kickoff".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "plan".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "ui_build".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "research".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "prioritise".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                    }
                    if let Some(um) = ui_build_model {
                        proj_cfg.route.insert(
                            "ui_build".into(),
                            config::AgentRoute::Agents(vec![um.to_string()]),
                        );
                    }
                    if let Some(bm) = build_model {
                        proj_cfg.route.insert(
                            "build".into(),
                            config::AgentRoute::Agents(vec![bm.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "review".into(),
                            config::AgentRoute::Agents(vec![bm.to_string()]),
                        );
                    }
                    if let Ok(orig_cfg) = std::fs::read_to_string(path.join(crate::config::PATH)) {
                        if let Ok(mut yval) =
                            serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&orig_cfg)
                        {
                            if let Ok(rval) = serde_yaml_ng::to_value(&proj_cfg.route) {
                                yval["route"] = rval;
                                if let Ok(text) = serde_yaml_ng::to_string(&yval) {
                                    let _ = crate::records::write_atomic(
                                        &path.join(crate::config::PATH),
                                        &text,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            foreman::run::commit(
                &path,
                "Initialize Holt project",
                &[
                    ".factory",
                    ".agents",
                    ".claude",
                    "AGENTS.md",
                    "CLAUDE.md",
                    "GEMINI.md",
                ],
            )?;
            core.store()?.db.execute("INSERT INTO project(name,path) VALUES(?1,?2) ON CONFLICT(name) DO UPDATE SET path=excluded.path",params![name,path.to_str()])?;
            core.store()?.ask(
                &name,
                "direction",
                None,
                None,
                &json!({"draft":std::fs::read_to_string(path.join(".factory/direction.md"))?}),
            )?;
            let mut machine = MachineConfig::load(&core.home)?;
            machine.projects.insert(
                name.clone(),
                config::Project {
                    path: path.clone(),
                    share: 1.,
                },
            );
            machine.save(&core.home)?;
            core.store()?
                .event(Some(&name), "project", "project registered, paused")?;
            let blueprint_run = if p["analyze"].as_bool().unwrap_or(false) {
                Some(foreman::stage::enqueue_owner(
                    core,
                    &name,
                    "@blueprint",
                    "blueprint",
                    &json!({"mode": "existing"}),
                )?)
            } else {
                None
            };
            core.notify();
            Ok(json!({"name":name,"path":path,"paused":true,"blueprint_run":blueprint_run}))
        }
        "bootstrap_new_project" => {
            let name = required(p, "name")?.trim().to_string();
            ensure!(
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
                "project name must use letters, numbers, - or _"
            );
            let raw_path = required(p, "path")?.trim();
            ensure!(!raw_path.is_empty(), "project folder path is required");
            let expanded = if let Some(rest) = raw_path.strip_prefix("~/") {
                std::path::PathBuf::from(std::env::var("HOME").context("HOME not set")?).join(rest)
            } else {
                std::path::PathBuf::from(raw_path)
            };
            std::fs::create_dir_all(&expanded)?;
            if !expanded.join(".git").exists() {
                let status = std::process::Command::new("git")
                    .args(["init", "-q", "-b", "main"])
                    .current_dir(&expanded)
                    .status()?;
                ensure!(status.success(), "git init failed");
            }
            let path = expanded.canonicalize()?;
            let pitch = required(p, "pitch")?.trim();
            let stack = p["stack"].as_str().unwrap_or("Let Holt choose").trim();
            let ui_style = p["ui_style"].as_str().unwrap_or("").trim();
            let must_haves = p["must_haves"].as_str().unwrap_or("").trim();
            let constraints = p["constraints"].as_str().unwrap_or("").trim();
            let has_head = git::git(&path, &["rev-parse", "--verify", "HEAD"]).is_ok();
            if !has_head {
                records::write_atomic(&path.join("README.md"), &format!("# {name}\n\n{pitch}\n"))?;
                git::git(&path, &["add", "README.md"])?;
                git::git(
                    &path,
                    &[
                        "-c",
                        "user.name=Holt",
                        "-c",
                        "user.email=holt@localhost",
                        "commit",
                        "-qm",
                        "Initial project scaffold",
                    ],
                )?;
            }
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            records::init::run(&path)?;
            let direction_md = format!(
                "# Direction\n\n\
                 ## Vision\n{pitch}\n\n\
                 ## Pillars\n\
                 - **Clarity**: Clean, intuitive user experience and readable code.\n\
                 - **Velocity**: Small, reversible, well-tested increments that ship fast.\n\
                 - **Quality**: Deterministic tests verify every feature before merge.\n\n\
                 ## Now\nBuild the initial working application ({stack}).{}{}\n\n\
                 ## Never\n{}\n",
                if ui_style.is_empty() {
                    String::new()
                } else {
                    format!(" Visual & UI direction: {ui_style}.")
                },
                if must_haves.is_empty() {
                    String::new()
                } else {
                    format!(" Prioritize these owner-requested features first: {must_haves}")
                },
                if constraints.is_empty() {
                    "No unnecessary bloat, unverified changes, or hardcoded secrets."
                } else {
                    constraints
                }
            );
            records::direction::Direction::parse(&direction_md)?;
            records::write_atomic(&path.join(".factory/direction.md"), &direction_md)?;
            // Instant zero-bug starter scaffold for Chrome Extension MV3 so models skip boilerplate.
            if stack.to_ascii_lowercase().contains("chrome extension")
                && !path.join("manifest.json").exists()
            {
                let manifest = json!({
                    "manifest_version": 3,
                    "name": name,
                    "version": "0.1.0",
                    "description": pitch,
                    "action": { "default_popup": "popup.html" },
                    "background": { "service_worker": "background.js", "type": "module" },
                    "permissions": ["storage", "activeTab"]
                });
                let _ = std::fs::write(
                    path.join("manifest.json"),
                    serde_json::to_string_pretty(&manifest).unwrap_or_default(),
                );
                let _ = std::fs::write(
                    path.join("background.js"),
                    "// Manifest V3 service worker\n",
                );
                let _ = std::fs::write(
                    path.join("popup.html"),
                    "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Extension</title></head><body><main id=\"app\"></main><script type=\"module\" src=\"popup.js\"></script></body></html>\n",
                );
                let _ = std::fs::write(path.join("popup.js"), "// Extension popup entry\n");
                let _ = foreman::run::commit(
                    &path,
                    "Scaffold Manifest V3 Chrome Extension starter",
                    &["manifest.json", "background.js", "popup.html", "popup.js"],
                );
            }
            let kickoff_model = p["kickoff_model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let ui_build_model = p["ui_build_model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let build_model = p["build_model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if kickoff_model.is_some() || ui_build_model.is_some() || build_model.is_some() {
                if let Ok(mut proj_cfg) = config::ProjectConfig::load(&path) {
                    if let Some(km) = kickoff_model {
                        proj_cfg.route.insert(
                            "kickoff".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "plan".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "ui_build".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "research".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "prioritise".into(),
                            config::AgentRoute::Agents(vec![km.to_string()]),
                        );
                    }
                    if let Some(um) = ui_build_model {
                        proj_cfg.route.insert(
                            "ui_build".into(),
                            config::AgentRoute::Agents(vec![um.to_string()]),
                        );
                    }
                    if let Some(bm) = build_model {
                        proj_cfg.route.insert(
                            "build".into(),
                            config::AgentRoute::Agents(vec![bm.to_string()]),
                        );
                        proj_cfg.route.insert(
                            "review".into(),
                            config::AgentRoute::Agents(vec![bm.to_string()]),
                        );
                    }
                    if let Ok(orig_cfg) = std::fs::read_to_string(path.join(crate::config::PATH)) {
                        if let Ok(mut yval) =
                            serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&orig_cfg)
                        {
                            if let Ok(rval) = serde_yaml_ng::to_value(&proj_cfg.route) {
                                yval["route"] = rval;
                                if let Ok(text) = serde_yaml_ng::to_string(&yval) {
                                    let _ = crate::records::write_atomic(
                                        &path.join(crate::config::PATH),
                                        &text,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            foreman::run::commit(
                &path,
                "Initialize new Holt app from interview",
                &[
                    ".factory",
                    ".agents",
                    ".claude",
                    "AGENTS.md",
                    "CLAUDE.md",
                    "GEMINI.md",
                ],
            )?;
            core.store()?.db.execute(
                "INSERT INTO project(name,path,approved_direction) VALUES(?1,?2,?3) ON CONFLICT(name) DO UPDATE SET path=excluded.path, approved_direction=excluded.approved_direction",
                params![name, path.to_str(), direction_md],
            )?;
            let mut machine = MachineConfig::load(&core.home)?;
            machine.projects.insert(
                name.clone(),
                config::Project {
                    path: path.clone(),
                    share: 1.,
                },
            );
            machine.save(&core.home)?;
            let interactive = p["interactive"] == true;
            let payload = json!({
                "mode": "new",
                "app_pitch": pitch,
                "stack": stack,
                "ui_style": ui_style,
                "must_haves": must_haves,
                "constraints": constraints
            });
            let (stage_item, stage_name) = if interactive {
                ("@kickoff", "kickoff")
            } else {
                ("@blueprint", "blueprint")
            };
            let run_id =
                foreman::stage::enqueue_owner(core, &name, stage_item, stage_name, &payload)?;
            core.store()?.event(
                Some(&name),
                "project_bootstrapped",
                if interactive {
                    "idea -> interactive kickoff"
                } else {
                    "interview -> blueprint"
                },
            )?;
            core.notify();
            Ok(json!({"name": name, "path": path, "blueprint_run": run_id, "stage": stage_name}))
        }
        "redo_kickoff" => {
            let (name, path) = project(core, p)?;
            let need_id = p["need_id"].as_i64().context("need_id required")?;
            let feedback = p["feedback"].as_str().unwrap_or("").trim();
            let model = p["model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "auto");
            let raw_payload: String = core.store()?.db.query_row(
                "SELECT payload FROM needs_you WHERE id=?1 AND project=?2",
                params![need_id, name],
                |r| r.get(0),
            )?;
            let orig_val: Value = serde_json::from_str(&raw_payload).unwrap_or(Value::Null);
            let mut orig_req = orig_val["original_request"].clone();
            if !orig_req.is_object() {
                orig_req = json!({ "mode": "new" });
            }
            if !feedback.is_empty() {
                let prev = orig_req["constraints"].as_str().unwrap_or("");
                let merged = if prev.is_empty() {
                    format!("Owner kickoff redo feedback: {feedback}")
                } else {
                    format!("{prev}\nOwner kickoff redo feedback: {feedback}")
                };
                orig_req["constraints"] = json!(merged);
            }
            if let Some(m) = model {
                let lock = core.repo_lock(&name)?;
                let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
                if foreman::owner::clean_main(&path).is_ok() {
                    if let Ok(orig_cfg) = std::fs::read_to_string(path.join(crate::config::PATH)) {
                        if let Ok(mut proj_cfg) = config::ProjectConfig::parse(&orig_cfg) {
                            proj_cfg.route.insert(
                                "kickoff".into(),
                                config::AgentRoute::Agents(vec![m.to_string()]),
                            );
                            if let Ok(mut yval) =
                                serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&orig_cfg)
                            {
                                if let Ok(rval) = serde_yaml_ng::to_value(&proj_cfg.route) {
                                    yval["route"] = rval;
                                    if let Ok(text) = serde_yaml_ng::to_string(&yval) {
                                        let _ = crate::records::write_atomic(
                                            &path.join(crate::config::PATH),
                                            &text,
                                        );
                                        let _ = foreman::run::commit(
                                            &path,
                                            "Owner: update kickoff model",
                                            &[crate::config::PATH],
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            core.store()?.db.execute(
                "UPDATE needs_you SET answered_at=?2, answer='redone' WHERE id=?1",
                params![need_id, crate::state::now()],
            )?;
            let run_id =
                foreman::stage::enqueue_owner(core, &name, "@kickoff", "kickoff", &orig_req)?;
            core.store()?.event(Some(&name), "redo_kickoff", feedback)?;
            Ok(json!({ "run": run_id }))
        }
        "approve_kickoff" => {
            let (name, path) = project(core, p)?;
            let need_id = p["need_id"].as_i64().context("need_id required")?;
            let selected: Vec<String> = p["selected_features"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let ui_note = p["ui_note"].as_str().unwrap_or("").trim();
            let extra_note = p["extra_note"].as_str().unwrap_or("").trim();
            // Load original kickoff payload from needs_you and mark it answered.
            let raw_payload: String = core.store()?.db.query_row(
                "SELECT payload FROM needs_you WHERE id=?1 AND project=?2",
                params![need_id, name],
                |r| r.get(0),
            )?;
            let ko_payload: Value = serde_json::from_str(&raw_payload).unwrap_or(json!({}));
            core.store()?.db.execute(
                "UPDATE needs_you SET answer=?2, answered_at=?3 WHERE id=?1",
                params![need_id, "approved", crate::state::now()],
            )?;
            {
                let lock = core.repo_lock(&name)?;
                let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
                foreman::owner::clean_factory_main(&path)?;
                let mut mem_changed = false;
                if let Some(design) = p.get("approved_design").filter(|v| v.is_object()) {
                    let _ = save_approved_design_to_factory(&path, design);
                    mem_changed = true;
                }
                if !ui_note.is_empty() {
                    mem_changed |= config::append_project_memory(&path, "ui-direction", ui_note)
                        .unwrap_or(false);
                }
                if !extra_note.is_empty() {
                    mem_changed |= config::append_project_memory(&path, "kickoff-note", extra_note)
                        .unwrap_or(false);
                }
                if mem_changed {
                    foreman::run::commit(&path, "Owner: save kickoff preferences", &[".factory"])?;
                }
            }
            let orig = &ko_payload["original_request"];
            let run_id = foreman::stage::enqueue_owner(
                core,
                &name,
                "@blueprint",
                "blueprint",
                &json!({
                    "mode": "new",
                    "app_pitch": orig["app_pitch"],
                    "stack": orig["stack"],
                    "ui_style": if ui_note.is_empty() { ko_payload["ui_direction"].clone() } else { json!(ui_note) },
                    "approved_features": selected,
                    "phases": ko_payload["phases"],
                    "owner_notes": extra_note,
                    "constraints": orig["constraints"],
                }),
            )?;
            core.store()?.event(
                Some(&name),
                "kickoff_approved",
                &format!("{} features selected -> blueprint", selected.len()),
            )?;
            core.notify();
            Ok(json!({"run": run_id}))
        }
        "analyze_project_blueprint" => {
            let (name, _path) = project(core, p)?;
            let id = foreman::stage::enqueue_owner(
                core,
                &name,
                "@blueprint",
                "blueprint",
                &json!({"mode": "existing"}),
            )?;
            core.store()?
                .event(Some(&name), "stage_requested", "blueprint")?;
            Ok(json!({"run": id}))
        }
        "evolve_blueprint" => {
            let (name, path) = project(core, p)?;
            {
                let lock = core.repo_lock(&name)?;
                let _g = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
                if crate::codebase_map::write(&path).is_ok() {
                    let _ = foreman::run::commit(
                        &path,
                        "Holt: refresh living codebase map",
                        &[crate::config::CODEBASE_MAP_PATH],
                    );
                }
            }
            let reason = p["reason"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Owner requested living blueprint, UI spec & direction evolution");
            let id = foreman::stage::enqueue_owner(
                core,
                &name,
                "@evolve",
                "evolve",
                &json!({ "reason": reason }),
            )?;
            core.store()?
                .event(Some(&name), "stage_requested", "evolve")?;
            core.notify();
            Ok(json!({"run": id}))
        }
        "revamp_project" => {
            let (name, path) = project(core, p)?;
            let note = required(p, "note")?.trim();
            ensure!(!note.is_empty(), "revamp instructions cannot be empty");
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let dir_path = path.join(".factory/direction.md");
            let current_dir = std::fs::read_to_string(&dir_path)?;
            let updated_dir = if let Some(idx) = current_dir.find("## Never") {
                format!(
                    "{}\nRevamp direction (owner-directed): {note}\n\n{}",
                    current_dir[..idx].trim_end(),
                    &current_dir[idx..]
                )
            } else {
                format!(
                    "{}\n\n## Now\nRevamp direction (owner-directed): {note}\n",
                    current_dir.trim_end()
                )
            };
            records::direction::Direction::parse(&updated_dir)?;
            records::write_atomic(&dir_path, &updated_dir)?;
            let mut commit_paths = vec![".factory/direction.md"];
            if config::append_project_memory(&path, "revamp", note).unwrap_or(false) {
                commit_paths.push(config::MEMORY_PATH);
            }
            foreman::run::commit(&path, "Owner: revamp app direction", &commit_paths)?;
            core.store()?.db.execute(
                "UPDATE project SET approved_direction=?2 WHERE name=?1",
                params![name, updated_dir],
            )?;
            let run_id = foreman::stage::enqueue_owner(
                core,
                &name,
                "@blueprint",
                "blueprint",
                &json!({"mode": "revamp", "revamp_request": note}),
            )?;
            core.store()?.event(Some(&name), "revamp_requested", note)?;
            core.notify();
            Ok(json!({"run": run_id}))
        }
        "refresh_project" => {
            let (name, path) = project(core, p)?;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            crate::views::run(&path, false)?;
            crate::sync_agents::run(&path, false)?;
            foreman::run::commit(
                &path,
                "Refresh generated project files",
                &[
                    ".factory",
                    ".agents",
                    ".claude",
                    "AGENTS.md",
                    "CLAUDE.md",
                    "GEMINI.md",
                ],
            )?;
            core.notify();
            Ok(json!(true))
        }
        "items" => {
            let (_, path) = project(core, p)?;
            Ok(json!(records::item::load(&path)?
                .into_iter()
                .map(|(_, i)| i)
                .collect::<Vec<_>>()))
        }
        "item" => {
            let (_, path) = project(core, p)?;
            let id = required(p, "id")?;
            let (file, item) = records::item::load(&path)?
                .into_iter()
                .find(|(_, i)| i.id == id)
                .context("unknown item")?;
            Ok(json!({"record":item,"text":std::fs::read_to_string(file)?}))
        }
        "ready" => {
            let (_, path) = project(core, p)?;
            Ok(serde_json::to_value(records::ready::list(&path)?)?)
        }
        "report" => {
            let (name, _) = project(core, p)?;
            Ok(json!(foreman::report::with_evidence(
                core,
                &name,
                required(p, "id")?
            )?))
        }
        "direction" => {
            let (_, path) = project(core, p)?;
            Ok(json!(std::fs::read_to_string(
                path.join(".factory/direction.md")
            )?))
        }
        "docs" => {
            let (_, path) = project(core, p)?;
            let mut docs = Vec::new();
            for doc in records::markdown_files(&path.join("docs"))? {
                let text = std::fs::read_to_string(&doc)?;
                let relative = doc.strip_prefix(&path)?.to_str().context("doc path")?;
                let header = frontmatter::parse::<records::doc::DocHeader>(&text).ok();
                let updated = git::git(&path, &["log", "-1", "--format=%ct", "--", relative])
                    .ok()
                    .and_then(|s| s.trim().parse::<i64>().ok());
                let mut code_changed = false;
                if let (Some(h), Some(updated)) = (&header, updated) {
                    for pattern in &h.paths {
                        let last = git::git(
                            &path,
                            &[
                                "log",
                                "-1",
                                "--format=%ct",
                                "--",
                                &format!(":(glob){pattern}"),
                            ],
                        )
                        .ok()
                        .and_then(|s| s.trim().parse::<i64>().ok());
                        code_changed |= last.is_some_and(|last| last > updated);
                    }
                }
                docs.push(json!({"path":relative,"text":text,"header":header,"updated":updated,"code_changed":code_changed}));
            }
            Ok(json!(docs))
        }
        "new_item" | "move_item" | "write_direction" | "write_doc" | "write_item" => {
            let (name, path) = project(core, p)?;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let mut created = None;
            match method {
                "new_item" => {
                    let kind: Kind =
                        serde_json::from_value(p.get("kind").cloned().unwrap_or(json!("idea")))?;
                    let id = records::item::new(
                        &path,
                        required(p, "title")?.into(),
                        kind,
                        p["source"].as_str().unwrap_or("owner").into(),
                    )?;
                    let bug = p["bug"].as_bool().unwrap_or(false);
                    if bug || p["body"].is_string() {
                        let file = path.join(format!(".factory/items/{id}.md"));
                        let mut text = std::fs::read_to_string(&file)?;
                        if bug {
                            text = frontmatter::set_field(&text, "bug", "true")?;
                        }
                        if let Some(body) = p["body"].as_str() {
                            text.push_str(body);
                            text.push('\n');
                        }
                        records::write_atomic(&file, &text)?;
                    }
                    created = Some(id);
                }
                "move_item" => records::item::move_item(
                    &path,
                    required(p, "id")?,
                    serde_json::from_value(p["status"].clone())?,
                    p["reason"].as_str().map(String::from),
                )?,
                "write_direction" => {
                    let text = required(p, "text")?;
                    records::direction::Direction::parse(text)?;
                    records::write_atomic(&path.join(".factory/direction.md"), text)?;
                    core.store()?.db.execute(
                        "UPDATE project SET approved_direction=NULL,paused=1 WHERE name=?1",
                        [&name],
                    )?;
                    core.store()?
                        .ask(&name, "direction", None, None, &json!({"draft":text}))?;
                }
                "write_doc" => {
                    let relative = Path::new(required(p, "path")?);
                    ensure!(
                        relative.starts_with("docs")
                            && relative.extension().is_some_and(|e| e == "md"),
                        "doc path must be docs/*.md"
                    );
                    ensure!(
                        !relative
                            .components()
                            .any(|c| matches!(c, std::path::Component::ParentDir)),
                        "path escapes repo"
                    );
                    let mut ancestor = path.join(relative);
                    while !ancestor.exists() {
                        ancestor = ancestor.parent().context("invalid doc path")?.to_path_buf();
                    }
                    ensure!(
                        ancestor.canonicalize()?.starts_with(path.canonicalize()?),
                        "doc symlink escapes project"
                    );
                    let text = required(p, "text")?;
                    let header: records::doc::DocHeader = frontmatter::parse(text)?;
                    header.validate()?;
                    records::write_atomic(&path.join(relative), text)?;
                    crate::sync_agents::run(&path, false)?;
                }
                "write_item" => {
                    let id = required(p, "id")?;
                    let text = required(p, "text")?;
                    let item = records::item::Item::parse(text)?;
                    ensure!(item.id == id, "item ID cannot change");
                    ensure!(
                        item.source == "owner",
                        "only owner records can be directly edited"
                    );
                    let target = records::item::load(&path)?
                        .into_iter()
                        .find(|(_, i)| i.id == id)
                        .context("unknown item")?
                        .0;
                    records::write_atomic(&target, text)?;
                    crate::views::run(&path, false)?;
                }
                _ => unreachable!(),
            }
            foreman::run::commit(
                &path,
                &format!("Owner: {method}"),
                &[
                    ".factory",
                    "docs",
                    "AGENTS.md",
                    "CLAUDE.md",
                    "GEMINI.md",
                    ".agents",
                    ".claude",
                ],
            )?;
            core.store()?.event(Some(&name), method, "owner edit")?;
            // The owner's own idea gets an immediate response (H-36); the app asks for it with `take: true`.
            if let Some(id) = created.as_ref().filter(|_| {
                p["take"] == true
                    && !p["bug"].as_bool().unwrap_or(false)
                    && p.get("kind").map_or(true, |k| k == "idea")
            }) {
                let route = if config::ProjectConfig::load(&path)?
                    .route
                    .contains_key("ask")
                {
                    "ask"
                } else {
                    "build"
                };
                foreman::stage::enqueue_owner(
                    core,
                    &name,
                    &format!("@take:item:{id}"),
                    "take",
                    &json!({"target":format!("item:{id}"),"idea":{"title":p["title"],"body":p["body"]},"route":route}),
                )?;
            }
            core.notify();
            Ok(created.map_or(json!(true), |id| json!({"id": id})))
        }
        "pause" | "resume" => {
            let until = p["until"].as_str().map(String::from);
            if let Some(t) = &until {
                let _: jiff::Timestamp = t.parse()?;
            }
            let projects = core.store()?.projects()?;
            for value in projects.as_array().into_iter().flatten() {
                let name = value["name"].as_str().context("project name")?;
                if p["project"].as_str().is_some_and(|s| s != name) {
                    continue;
                }
                if method == "pause" {
                    core.store()?.db.execute(
                        "UPDATE project SET paused=1,paused_until=?2 WHERE name=?1",
                        params![name, until],
                    )?;
                    core.store()?.event(Some(name), method, "")?;
                    continue;
                }
                let path = core.store()?.project_path(name)?;
                let immediate = p["immediate"].as_bool().unwrap_or(false);
                if immediate {
                    if let Ok(text) = std::fs::read_to_string(path.join(".factory/direction.md")) {
                        let _ = core.store()?.db.execute(
                            "UPDATE project SET approved_direction=?2 WHERE name=?1 AND (approved_direction IS NULL OR approved_direction != ?2)",
                            params![name, text],
                        );
                    }
                    resume_project(core, name, until.as_deref())?;
                    continue;
                }
                let text = std::fs::read_to_string(path.join(".factory/direction.md"))?;
                let approved: Option<String> = core.store()?.db.query_row(
                    "SELECT approved_direction FROM project WHERE name=?1",
                    [name],
                    |r| r.get(0),
                )?;
                ensure!(
                    approved.as_deref() == Some(&text),
                    "approve direction before starting {name}"
                );
                // The standard checks take minutes, longer than a client waits: Start answers at once,
                // checks here, and a second click while they run changes nothing.
                if !STARTING
                    .lock()
                    .map_err(|_| anyhow::anyhow!("start lock"))?
                    .insert(name.to_string())
                {
                    continue;
                }
                core.store()?.event(
                    Some(name),
                    "starting",
                    &format!("Running standard checks before starting {name}"),
                )?;
                let (core, name, until) = (core.clone(), name.to_string(), until.clone());
                std::thread::spawn(move || {
                    let result = foreman::run::check(&path, "standard")
                        .and_then(|_| resume_project(&core, &name, until.as_deref()));
                    if let Ok(mut starting) = STARTING.lock() {
                        starting.remove(&name);
                    }
                    if let Err(e) = result {
                        let detail = format!("{name} stays paused: {e:#}");
                        let _ = core
                            .store()
                            .and_then(|s| s.event(Some(&name), "start_refused", &detail));
                    }
                    core.notify();
                });
            }
            core.notify();
            Ok(json!(true))
        }
        "start_run" => {
            let id = p["id"].as_i64().context("run id")?;
            let proj_name: String = {
                let store = core.store()?;
                let run = store
                    .runs(false)?
                    .into_iter()
                    .find(|r| r.id == id)
                    .context("run missing")?;
                let paused: bool = store.db.query_row(
                    "SELECT paused FROM project WHERE name=?1",
                    [&run.project],
                    |r| r.get(0),
                )?;
                ensure!(!paused, "resume {} before starting a run", run.project);
                run.project
            };
            let active_id = foreman::owner::restart_or_start_run(
                core,
                id,
                "Owner started run",
                "Starting now (owner override)",
                None,
                false,
            )?;
            core.store()?
                .event(Some(&proj_name), "start_run", &format!("run {active_id}"))?;
            Ok(json!({ "ok": true, "run": active_id }))
        }
        "cancel_stage" => {
            let id = p["id"].as_i64().context("run id")?;
            let mut store = core.store()?;
            let run = store
                .runs(false)?
                .into_iter()
                .find(|r| r.id == id)
                .context("run missing")?;
            ensure!(run.status=="queued" && matches!(run.stage.as_str(),"plan"|"research"|"prioritise"|"direction"),"only queued proposal stages can be cancelled; stop an active run or take ownership of a build");
            store.change(id, "cancelled", "owner cancelled queued stage")?;
            drop(store);
            core.notify();
            Ok(json!(true))
        }
        "stop_run" => {
            let id = p["id"].as_i64().context("run id")?;
            let cancel_mode = p["cancel"].as_bool().unwrap_or(false);
            let active_run = { core.store()?.runs(true)?.into_iter().find(|r| r.id == id) };
            let run = match active_run {
                Some(r) => r,
                None => {
                    // Idempotent stop: if the run already finished/cancelled/paused (e.g. UI + Copilot
                    // both pressed Stop), succeed cleanly unless redirecting a live build.
                    if p.get("note").and_then(Value::as_str).is_some() {
                        anyhow::bail!("active run missing");
                    }
                    let existing = { core.store()?.runs(false)?.into_iter().find(|r| r.id == id) };
                    if let Some(ex) = existing {
                        if cancel_mode && ex.status != "cancelled" && ex.status != "merged" {
                            let _ = core.change(id, "cancelled", "stopped by owner");
                            foreman::owner::resolve_open_needs_for_run(
                                core,
                                &ex.project,
                                &ex.item,
                                ex.step,
                                id,
                                "stopped",
                            );
                            core.notify();
                        }
                        return Ok(json!(true));
                    }
                    anyhow::bail!("active run missing");
                }
            };
            if let Some(note) = p.get("note").and_then(Value::as_str) {
                ensure!(!note.trim().is_empty(), "a redirect needs a note");
                ensure!(
                    run.stage == "build" && run.agent.as_deref() != Some("owner"),
                    "only a running model build can be redirected"
                );
                ensure!(
                    matches!(run.status.as_str(), "starting" | "running" | "checking"),
                    "only a running, starting or checking build can be redirected"
                );
                ensure!(
                    run.pid.is_some(),
                    "the worker has no live process yet; try again in a moment"
                );
                core.change(id, "interrupted", "owner redirects run")?;
                if let Err(error) = foreman::owner::requeue(core, id, note, note, Some(note)) {
                    core.change(id, "needs_owner", "worker identity could not be verified")?;
                    core.store()?.ask(&run.project,"failed",Some(&run.item),Some(run.step),&json!({"run":id,"owner":false,"report":"The previous process could not be verified. Inspect it before resubmitting or retrying."}))?;
                    anyhow::bail!("{error:#}");
                }
                core.notify();
                return Ok(json!(true));
            }
            if run.status == "queued" {
                core.change(id, "cancelled", "stopped queued run")?;
                foreman::owner::resolve_open_needs_for_run(
                    core,
                    &run.project,
                    &run.item,
                    run.step,
                    id,
                    "stopped",
                );
                core.notify();
                return Ok(json!(true));
            }
            if run.status != "interrupted" {
                core.change(id, "interrupted", "owner stopped run; step held")?;
            }
            if let Some(pid) = run.pid {
                let token: Option<String> = core.store()?.db.query_row(
                    "SELECT process_token FROM run WHERE id=?1",
                    [id],
                    |r| r.get(0),
                )?;
                if !foreman::recovery::stop(pid, token.as_deref()) {
                    core.change(id, "needs_owner", "worker identity could not be verified")?;
                    core.store()?.ask(&run.project,"failed",Some(&run.item),Some(run.step),&json!({"run":id,"owner":run.agent.as_deref()==Some("owner"),"report":"The previous process could not be verified. Inspect it before resubmitting or retrying."}))?;
                    anyhow::bail!("could not verify that worker process stopped");
                }
            }
            core.store()?.db.execute(
                "UPDATE run SET pid=NULL,process_token=NULL WHERE id=?1",
                [id],
            )?;
            if cancel_mode {
                core.change(id, "cancelled", "stopped & cancelled")?;
                foreman::owner::resolve_open_needs_for_run(
                    core,
                    &run.project,
                    &run.item,
                    run.step,
                    id,
                    "stopped",
                );
                core.notify();
                return Ok(json!(true));
            }
            core.change(id, "needs_owner", "owner stopped run; step held")?;
            let mut stopped = json!({
                "run": id,
                "stopped": true,
                "report": "Stopped by owner. Resume continues from the work log.",
            });
            if run.agent.as_deref() == Some("owner") {
                stopped["owner"] = json!(true);
            }
            if run.agent.as_deref() == Some("verification") {
                stopped["verification_only"] = json!(true);
            }
            let need = core.store()?.ask(
                &run.project,
                "failed",
                Some(&run.item),
                Some(run.step),
                &stopped,
            )?;
            // The owner just pressed Stop, so show the card now rather than holding it for a sitting.
            core.store()?.db.execute(
                "UPDATE needs_you SET shown_at=coalesce(shown_at,?2) WHERE id=?1",
                rusqlite::params![need, crate::state::now()],
            )?;
            core.notify();
            Ok(json!(true))
        }
        "needs_you" => {
            foreman::ideas::reconcile(core)?;
            let store = core.store()?;
            let mut q=store.db.prepare("SELECT id,project,kind,item,step,payload,created FROM needs_you WHERE answered_at IS NULL AND shown_at IS NOT NULL ORDER BY id")?;
            let rows=q.query_map([],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"project":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,"item":r.get::<_,Option<String>>(3)?,"step":r.get::<_,Option<u32>>(4)?,"payload":serde_json::from_str::<Value>(&r.get::<_,String>(5)?).unwrap_or(Value::Null),"created":r.get::<_,String>(6)?})))?;
            Ok(json!(rows.collect::<rusqlite::Result<Vec<_>>>()?))
        }
        "reserve" => {
            let (name, path) = project(core, p)?;
            let id = required(p, "id")?;
            let release = p["release"] == true;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let remote = git::git(&path, &["remote", "get-url", "origin"]).is_ok();
            if remote {
                git::git(&path, &["fetch", "origin", "main"])?;
                if git::git(&path, &["rebase", "origin/main"]).is_err() {
                    let _ = git::git(&path, &["rebase", "--abort"]);
                    anyhow::bail!("local main has diverged from origin/main; sync it first");
                }
            }
            let me = records::item::me(&path);
            let (file, item) = records::item::load(&path)?
                .into_iter()
                .find(|(_, i)| i.id == id)
                .context("unknown item")?;
            ensure!(
                release || !records::item::reserved_elsewhere(&item, &me),
                "{id} is reserved by {}",
                item.reserved_by.as_deref().unwrap_or_default()
            );
            ensure!(
                release
                    || !matches!(
                        item.status,
                        Status::Shipped | Status::Rejected | Status::Parked
                    ),
                "only open items can be reserved"
            );
            let value = if release {
                "null".to_string()
            } else {
                serde_json::to_string(&me)?
            };
            let text =
                frontmatter::set_field(&std::fs::read_to_string(&file)?, "reserved_by", &value)?;
            records::item::Item::parse(&text)?;
            records::write_atomic(&file, &text)?;
            let verb = if release { "Release" } else { "Reserve" };
            foreman::run::commit(&path, &format!("{verb} {id}"), &[".factory"])?;
            // Git is the lock: if another machine pushed first, drop our record commit and refuse.
            if remote && git::git(&path, &["push", "origin", "main:main"]).is_err() {
                git::git(&path, &["reset", "--hard", "HEAD~1"])?;
                anyhow::bail!("origin/main moved while reserving {id}; try again");
            }
            core.notify();
            Ok(json!({"reserved_by": if release { Value::Null } else { json!(me) }}))
        }
        "draft_direction" | "research" | "prioritise" | "check_status" | "approve_idea" => {
            let (name, path) = project(core, p)?;
            let (item, stage) = match method {
                "draft_direction" => ("@direction", "direction"),
                "approve_idea" => (required(p, "id")?, "plan"),
                "research" => ("@research", "research"),
                "check_status" => ("@status", "status"),
                _ => ("@prioritise", "prioritise"),
            };
            if stage == "plan" {
                let records = records::item::load(&path)?;
                let i = &records
                    .iter()
                    .find(|(_, i)| i.id == item)
                    .context("unknown idea")?
                    .1;
                ensure!(
                    matches!(i.status, Status::Idea | Status::Considering),
                    "only an idea can be approved for planning"
                );
                ensure!(
                    !records::item::reserved_elsewhere(i, &records::item::me(&path)),
                    "{item} is reserved by {}",
                    i.reserved_by.as_deref().unwrap_or_default()
                );
            }
            let id = foreman::stage::enqueue_owner(core, &name, item, stage, p)?;
            if stage == "plan" {
                foreman::ideas::reconcile(core)?;
            }
            core.store()?.event(Some(&name), "stage_requested", stage)?;
            Ok(json!({"run":id}))
        }
        "diagnose" => {
            let need_id = p["need"].as_i64().context("need id required")?;
            let auto_fix = p["auto_fix"].as_bool().unwrap_or(false);
            let (name, item, run_id, report_text, mut request) = {
                let store = core.store()?;
                let (name, kind, item, payload): (String, String, Option<String>, String) =
                    store.db.query_row(
                        "SELECT project,kind,item,payload FROM needs_you WHERE id=?1 AND answered_at IS NULL",
                        [need_id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )?;
                ensure!(
                    matches!(kind.as_str(), "failed" | "stalled" | "conflict"),
                    "only a failed, stalled, or conflicted need can be diagnosed"
                );
                let payload: Value = serde_json::from_str(&payload)?;
                let run_id = payload["run"].as_i64().context("failed need has no run")?;
                let run = store
                    .runs(false)?
                    .into_iter()
                    .find(|r| r.id == run_id)
                    .context("failed run missing")?;
                if !auto_fix {
                    ensure!(
                        run.stage == "build"
                            && matches!(run.status.as_str(), "failed" | "needs_owner"),
                        "only a failed build run can be diagnosed"
                    );
                }
                let item = item.unwrap_or_else(|| run.item.clone());
                let report_text = format!(
                    "{} {}",
                    payload["report"].as_str().unwrap_or(""),
                    run.summary.as_deref().unwrap_or("")
                );
                // Replace the auto-queued diagnose (H-15 keeps it waiting on subscriptions) with
                // this owner-triggered request; a queued or running owner request is still refused.
                store.db.execute(
                    "UPDATE run SET status='cancelled' WHERE project=?1 AND item=?2 AND stage='diagnose' AND status='queued' AND force_start=0",
                    params![name, item],
                )?;
                let queued: i64 = store.db.query_row(
                    "SELECT count(*) FROM run WHERE project=?1 AND item=?2 AND stage='diagnose' AND status NOT IN ('merged','cancelled','needs_owner')",
                    params![name, item],
                    |r| r.get(0),
                )?;
                ensure!(queued == 0, "a diagnosis is already queued");
                let path = store.project_path(&name)?;
                let req = foreman::stage::diagnose_request(
                    &path,
                    &store,
                    need_id,
                    &run,
                    payload["report"].clone(),
                )?;
                (name, item, run_id, report_text, req)
            };
            // Instant mechanical auto-fix when user clicks "Diagnose & fix": don't waste a slow LLM
            // round-trip for known budget/turn/conflict/loop failures — raise limits & restart immediately!
            if auto_fix {
                let low = report_text.to_ascii_lowercase();
                let mechanical_fix = if low.contains("token limit")
                    || low.contains("truncated")
                    || low.contains("mid-thought")
                {
                    foreman::owner::apply_retry_budget_bump(
                        &core.home, run_id, true, true, true, false,
                    );
                    Some((
                        "Raised output token budget (2x) & disabled runaway thinking",
                        "Previous attempt hit the output/thinking token limit. Holt raised max output tokens and disabled verbose thinking — emit direct tool edits immediately.",
                    ))
                } else if low.contains("turn limit") || low.contains("ran out of turns") {
                    foreman::owner::apply_retry_budget_bump(
                        &core.home, run_id, false, true, false, false,
                    );
                    Some((
                        "Extended turn budget (+20 turns) so worker can finish cleanly",
                        "Previous attempt ran out of turns. Holt extended your turn budget — continue directly from the remaining changes without re-reading unchanged files.",
                    ))
                } else if low.contains("repeated failing tool loop") {
                    foreman::owner::apply_retry_budget_bump(
                        &core.home, run_id, true, true, false, true,
                    );
                    Some((
                        "Broke tool loop & escalated to planner route",
                        "Previous attempt got stuck repeating a failing tool call. Inspect the root error carefully and use a different approach.",
                    ))
                } else if low.contains("rebase conflict") || low.contains("merge conflict") {
                    Some((
                        "Cleared stale state & queued conflict rebase resolution",
                        "Rebase cleanly onto the target branch, resolve merge conflicts, re-run verification checks, and finish.",
                    ))
                } else {
                    None
                };
                if let Some((fix_summary, fix_note)) = mechanical_fix {
                    let active_id = foreman::owner::restart_or_start_run(
                        core,
                        run_id,
                        fix_summary,
                        "auto-fixed by diagnose",
                        Some(fix_note),
                        true,
                    )?;
                    let _ = core.store()?.event(
                        Some(&name),
                        "diagnose_auto_fixed",
                        &format!("need {need_id} -> run #{active_id}: {fix_summary}"),
                    );
                    return Ok(json!({
                        "run": active_id,
                        "auto_fixed": true,
                        "fix": fix_summary,
                    }));
                }
                request["auto_fix"] = json!(true);
            }
            let id = foreman::stage::enqueue_owner(core, &name, &item, "diagnose", &request)?;
            core.store()?
                .event(Some(&name), "diagnose", &format!("need {need_id}"))?;
            Ok(json!({"run": id, "auto_fixed": false}))
        }
        "retry_review" => Ok(
            json!({"run":foreman::verification::retry(core,p["id"].as_i64().context("build run id required")?)?}),
        ),
        "run_diff" => {
            let id = p["id"].as_i64().context("run id required")?;
            let r = core
                .store()?
                .runs(false)?
                .into_iter()
                .find(|r| r.id == id && r.stage == "build")
                .context("build missing")?;
            let repo = core.store()?.project_path(&r.project)?;
            let diff = crate::git::git(
                &repo,
                &[
                    "diff",
                    &format!("main...{}", r.branch.as_deref().context("branch missing")?),
                    "--",
                    ".",
                    ":!.factory",
                ],
            )?;
            Ok(json!({"run":r,"diff":diff}))
        }
        "approve_review" => {
            foreman::owner::approve_review(
                core,
                p["id"].as_i64().context("run id required")?,
                required(p, "note")?,
                required(p, "diff")?,
            )?;
            Ok(json!(true))
        }
        "request_changes" => {
            foreman::owner::request_changes(
                core,
                p["id"].as_i64().context("run id required")?,
                required(p, "note")?,
                required(p, "diff")?,
            )?;
            Ok(json!(true))
        }
        "merge_owner" => {
            let (name, _) = project(core, p)?;
            Ok(
                json!({"run":foreman::owner::submit(core,&name,required(p,"id")?,u32::try_from(p["step"].as_u64().context("step required")?)?,required(p,"branch")?)?}),
            )
        }
        "undo_run" => Ok(json!({"run":foreman::owner::undo(
            core,
            p["id"].as_i64().context("run id required")?,
            required(p, "reason")?
        )?})),
        "split" => {
            let (name, _) = project(core, p)?;
            Ok(
                json!({"run":foreman::owner::split(core,&name,required(p,"id")?,u32::try_from(p["step"].as_u64().context("step required")?)?)?}),
            )
        }
        "take" | "give" => {
            let (name, _) = project(core, p)?;
            foreman::owner::take(
                core,
                &name,
                required(p, "id")?,
                p["step"].as_u64().map(|n| n as u32),
                method == "take",
            )?;
            Ok(json!(true))
        }
        "complete_step" => {
            let (name, path) = project(core, p)?;
            let id = required(p, "id")?;
            let step_n = u32::try_from(p["step"].as_u64().context("step required")?)?;
            foreman::owner::clean_main(&path)?;
            let rel = format!(".factory/items/{id}.md");
            let full = path.join(&rel);
            let raw = std::fs::read_to_string(&full)?;
            let body = records::frontmatter::split(&raw)?.1.to_string();
            let mut item = records::item::Item::parse(&raw)?;
            let target = item
                .steps
                .iter_mut()
                .find(|s| s.n == step_n)
                .context("step not found")?;
            target.status = records::item::Status::Built;
            target.owner = false;
            if item.steps.iter().all(|s| {
                matches!(
                    s.status,
                    records::item::Status::Built | records::item::Status::Shipped
                )
            }) {
                item.status = records::item::Status::Built;
            }
            std::fs::write(&full, item.render(&body)?)?;
            crate::views::run(&path, false)?;
            foreman::run::commit(&path, &format!("Complete {id}/{step_n}"), &[".factory"])?;
            core.store()?
                .event(Some(&name), "owner_step_done", &format!("{id}/{step_n}"))?;
            Ok(json!(true))
        }
        "remove_project" => {
            let (name, path) = project(core, p)?;
            let delete_files = p["delete_files"] == true;
            // Stop any running worker processes for this project.
            let active_runs: Vec<(i64, Option<u32>)> = core
                .store()?
                .runs(true)?
                .into_iter()
                .filter(|r| r.project == name)
                .map(|r| (r.id, r.pid))
                .collect();
            for (_rid, pid) in &active_runs {
                if let Some(pid) = pid {
                    foreman::recovery::stop(*pid, None);
                }
            }
            if let Ok(mut procs) = core.processes.lock() {
                procs.stop_for_project(&name);
            }
            // Delete all SQLite rows for this project.
            let run_ids: Vec<i64> = core
                .store()?
                .runs(false)?
                .into_iter()
                .filter(|r| r.project == name)
                .map(|r| r.id)
                .collect();
            {
                let store = core.store()?;
                store.db.execute(
                    "DELETE FROM lock WHERE run IN (SELECT id FROM run WHERE project=?1)",
                    [&name],
                )?;
                store
                    .db
                    .execute("DELETE FROM review WHERE project=?1", [&name])?;
                store.db.execute(
                    "DELETE FROM usage WHERE run IN (SELECT id FROM run WHERE project=?1)",
                    [&name],
                )?;
                store
                    .db
                    .execute("DELETE FROM event WHERE project=?1", [&name])?;
                store
                    .db
                    .execute("DELETE FROM metric WHERE project=?1", [&name])?;
                store
                    .db
                    .execute("DELETE FROM needs_you WHERE project=?1", [&name])?;
                store
                    .db
                    .execute("DELETE FROM publication WHERE project=?1", [&name])?;
                store
                    .db
                    .execute("DELETE FROM run WHERE project=?1", [&name])?;
                store
                    .db
                    .execute("DELETE FROM project WHERE name=?1", [&name])?;
            }
            for rid in run_ids {
                let _ =
                    std::fs::remove_file(core.home.join("requests").join(format!("{rid}.json")));
            }
            // Remove project entry from machine config.yaml if present.
            if let Ok(mut mc) = config::MachineConfig::load(&core.home) {
                if mc.projects.remove(&name).is_some() {
                    let _ = mc.save(&core.home);
                }
            }
            if delete_files {
                let home = std::env::var_os("HOME").map(PathBuf::from);
                ensure!(
                    path.is_dir()
                        && path.parent().is_some()
                        && home.as_deref() != Some(path.as_path()),
                    "refusing to delete unsafe path"
                );
                // Retry remove_dir_all to handle macOS Finder/Spotlight .DS_Store races.
                let mut last_err = None;
                for _ in 0..4 {
                    match std::fs::remove_dir_all(&path) {
                        Ok(()) => {
                            last_err = None;
                            break;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            last_err = None;
                            break;
                        }
                        Err(e) => {
                            last_err = Some(e);
                            std::thread::sleep(std::time::Duration::from_millis(80));
                        }
                    }
                }
                if let Some(e) = last_err {
                    return Err(e.into());
                }
            }
            core.notify();
            Ok(json!({"removed": name, "deleted_files": delete_files}))
        }
        "delete_item" | "drop_item" => {
            let (name, path) = project(core, p)?;
            let id = required(p, "id")?.trim().to_string();
            ensure!(
                !id.is_empty() && !id.contains('/') && !id.contains(".."),
                "invalid item id"
            );
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            // Stop and cancel any active runs for this item.
            let active: Vec<(i64, Option<u32>)> = core
                .store()?
                .runs(true)?
                .into_iter()
                .filter(|r| r.project == name && r.item == id)
                .map(|r| (r.id, r.pid))
                .collect();
            for (rid, pid) in active {
                if let Some(pid) = pid {
                    foreman::recovery::stop(pid, None);
                }
                let _ = core.store()?.change(
                    rid,
                    "cancelled",
                    if method == "drop_item" {
                        "idea dropped by owner"
                    } else {
                        "item deleted by owner"
                    },
                );
            }
            let _ = core.store()?.db.execute(
                "UPDATE needs_you SET answered_at=?3, answer='deleted' WHERE project=?1 AND item=?2 AND answered_at IS NULL",
                params![name, id, crate::state::now()],
            );
            let full = path.join(format!(".factory/items/{id}.md"));
            if !full.exists() {
                // Idempotent delete: item was already removed by another caller (e.g. UI + Copilot).
                core.notify();
                return Ok(json!({
                    if method == "drop_item" { "dropped" } else { "deleted" }: id,
                    "already_deleted": true,
                    "renames": {}
                }));
            }
            std::fs::remove_file(&full)?;
            let mut dropped_ids = vec![id.clone()];
            dropped_ids.extend(records::item::purge_dropped_ideas(&path)?);
            let renames = records::item::compact_ideas(&path)?;
            sync_item_renames(core, &name, &renames, &dropped_ids)?;
            let _ = crate::views::run(&path, false);
            let commit_msg = if method == "drop_item" {
                format!("Owner: drop {id}")
            } else {
                format!("Owner: delete {id}")
            };
            let _ = foreman::run::commit(&path, &commit_msg, &[".factory"]);
            core.store()?.event(Some(&name), method, &id)?;
            core.notify();
            let rename_map: serde_json::Map<String, Value> = renames
                .into_iter()
                .map(|(old_id, new_id)| (old_id, json!(new_id)))
                .collect();
            Ok(json!({
                if method == "drop_item" { "dropped" } else { "deleted" }: id,
                "renames": rename_map
            }))
        }
        "delete_run" => {
            let run_id = p["id"].as_i64().context("run id required")?;
            let target_opt = {
                core.store()?
                    .runs(false)?
                    .into_iter()
                    .find(|r| r.id == run_id)
            };
            let Some(target) = target_opt else {
                core.notify();
                return Ok(json!({"deleted": run_id, "already_deleted": true}));
            };
            if let Some(pid) = target.pid {
                foreman::recovery::stop(pid, None);
            }
            {
                let store = core.store()?;
                store
                    .db
                    .execute("DELETE FROM lock WHERE run=?1", [run_id])?;
                store.db.execute(
                    "DELETE FROM review WHERE build_run=?1 OR review_run=?1",
                    [run_id],
                )?;
                let _ = store.db.execute(
                    "UPDATE needs_you SET answered_at=?2, answer='deleted' WHERE answered_at IS NULL AND json_extract(payload,'$.run')=?1",
                    params![run_id, crate::state::now()],
                );
                store
                    .db
                    .execute("DELETE FROM event WHERE run=?1", [run_id])?;
                store.db.execute("DELETE FROM run WHERE id=?1", [run_id])?;
            }
            let _ = std::fs::remove_file(core.home.join("requests").join(format!("{run_id}.json")));
            core.notify();
            Ok(json!({"deleted": run_id}))
        }
        "clear_copilot" => {
            let (name, _) = project(core, p)?;
            let copilot_runs: Vec<(i64, Option<u32>)> = core
                .store()?
                .runs(false)?
                .into_iter()
                .filter(|r| r.project == name && r.stage == "copilot")
                .map(|r| (r.id, r.pid))
                .collect();
            for (rid, pid) in &copilot_runs {
                if let Some(pid) = pid {
                    foreman::recovery::stop(*pid, None);
                }
                let _ =
                    std::fs::remove_file(core.home.join("requests").join(format!("{rid}.json")));
            }
            let store = core.store()?;
            store.db.execute(
                "DELETE FROM event WHERE run IN (SELECT id FROM run WHERE project=?1 AND stage='copilot')",
                [&name],
            )?;
            store.db.execute(
                "DELETE FROM run WHERE project=?1 AND stage='copilot'",
                [&name],
            )?;
            Ok(json!({"cleared": copilot_runs.len()}))
        }
        "terminal_clear_finished" => {
            let (name, _) = project(core, p)?;
            let cleared = core
                .processes
                .lock()
                .map_err(|_| anyhow::anyhow!("process lock poisoned"))?
                .clear_finished(&name);
            Ok(json!({"cleared": cleared}))
        }
        "save_skill" => {
            let raw_name = required(p, "name")?.trim();
            let safe: String = raw_name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                .take(48)
                .collect();
            ensure!(!safe.is_empty(), "valid skill name required");
            let content = required(p, "content")?;
            let dir = core.home.join(config::SKILLS_DIR);
            std::fs::create_dir_all(&dir)?;
            let target = dir.join(format!("{safe}.md"));
            records::write_atomic(&target, content)?;
            Ok(json!({"name": safe, "saved": true}))
        }
        "save_attachment" => {
            let filename = p["name"]
                .as_str()
                .unwrap_or("screenshot.png")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                .take(48)
                .collect::<String>();
            let b64 = required(p, "data_base64")?;
            let bytes = decode_base64_simple(b64)?;
            ensure!(
                bytes.len() <= 12 * 1024 * 1024,
                "attachment exceeds 12MB limit"
            );
            let dir = core.home.join("attachments");
            std::fs::create_dir_all(&dir)?;
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            let safe_name = if filename.is_empty() {
                "image.png".to_string()
            } else {
                filename
            };
            let out_path = dir.join(format!("{stamp}-{safe_name}"));
            std::fs::write(&out_path, &bytes)?;
            Ok(json!({
                "path": out_path.display().to_string(),
                "name": safe_name,
                "bytes": bytes.len(),
            }))
        }
        "checkpoints" => {
            let (_name, path) = project(core, p)?;
            let raw = git::git(&path, &["log", "-n", "30", "--format=%H%x1f%aI%x1f%s"])
                .unwrap_or_default();
            let mut out = Vec::new();
            for (idx, line) in raw.lines().enumerate() {
                let mut parts = line.split('\x1f');
                let Some(sha) = parts.next() else { continue };
                let at = parts.next().unwrap_or("");
                let msg = parts.next().unwrap_or("");
                if sha.is_empty() {
                    continue;
                }
                let stat =
                    git::git(&path, &["show", "--stat", "--format=", sha]).unwrap_or_default();
                out.push(json!({
                    "id": sha,
                    "short": &sha[..sha.len().min(7)],
                    "at": at,
                    "label": msg,
                    "is_current": idx == 0,
                    "stat": stat.trim(),
                }));
            }
            Ok(json!(out))
        }
        "restore_checkpoint" => {
            let (name, path) = project(core, p)?;
            let sha = required(p, "commit")?.trim();
            ensure!(
                sha.len() >= 7 && sha.chars().all(|c| c.is_ascii_hexdigit()),
                "invalid checkpoint id"
            );
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_main(&path)?;
            // Restore all files outside .factory from the target checkpoint commit,
            // keeping .factory board state intact while rolling back app code cleanly.
            let files_at_sha = git::git(&path, &["ls-tree", "-r", "--name-only", sha])?;
            let files_now = git::git(&path, &["ls-tree", "-r", "--name-only", "HEAD"])?;
            let target_set: std::collections::BTreeSet<&str> = files_at_sha.lines().collect();
            for f in files_now.lines() {
                if !f.starts_with(".factory/") && !target_set.contains(f) {
                    let _ = std::fs::remove_file(path.join(f));
                }
            }
            for f in &target_set {
                if !f.starts_with(".factory/") {
                    let _ = git::git(&path, &["checkout", sha, "--", f]);
                }
            }
            let label = git::git(&path, &["log", "-1", "--format=%s", sha])
                .unwrap_or_else(|_| sha.to_string());
            let _ = git::git(&path, &["add", "-A"]);
            let status = git::git(&path, &["status", "--porcelain"])?;
            if !status.trim().is_empty() {
                git::git(
                    &path,
                    &[
                        "-c",
                        "user.name=Holt",
                        "-c",
                        "user.email=holt@localhost",
                        "commit",
                        "-m",
                        &format!("Restore checkpoint: {}", label.trim()),
                    ],
                )?;
            }
            core.store()?.event(
                Some(&name),
                "restore_checkpoint",
                &format!("Restored to {}", label.trim()),
            )?;
            core.notify();
            Ok(json!({"restored": sha, "label": label.trim()}))
        }
        "approve_direction" => {
            let (name, path) = project(core, p)?;
            let store = core.store()?;
            let open: i64 = store.db.query_row(
                "SELECT count(*) FROM needs_you WHERE project=?1 AND kind='direction' AND answered_at IS NULL",
                [&name],
                |r| r.get(0),
            )?;
            ensure!(open == 0, "answer the direction draft in Needs you");
            let text = std::fs::read_to_string(path.join(".factory/direction.md"))?;
            records::direction::Direction::parse(&text)?;
            store.db.execute(
                "UPDATE project SET approved_direction=?2 WHERE name=?1",
                params![name, text],
            )?;
            store.event(
                Some(&name),
                "direction_approved",
                "owner approved direction.md as it is",
            )?;
            core.notify();
            Ok(json!(true))
        }
        "ask" => {
            let (name, path) = project(core, p)?;
            let target = required(p, "target")?;
            let question = required(p, "question")?.trim();
            ensure!(
                !question.is_empty() && question.chars().count() <= 2000,
                "ask a question of at most 2000 characters"
            );
            let frontier = p["frontier"] == true;
            let context = ask_context(core, &name, &path, target)?;
            // Cheap by default; Ask frontier runs on the plan route, the brain (H-37).
            let route = if frontier {
                "plan"
            } else if config::ProjectConfig::load(&path)?
                .route
                .contains_key("ask")
            {
                "ask"
            } else {
                "build"
            };
            let id = foreman::stage::enqueue_owner(
                core,
                &name,
                &format!("@ask:{target}"),
                "ask",
                &json!({"target":target,"question":question,"context":context,"route":route,"frontier":frontier}),
            )?;
            core.store()?.event(Some(&name), "ask", target)?;
            Ok(json!({"run":id}))
        }
        "copilot_ask" => {
            let (name, path) = project(core, p)?;
            let question = required(p, "question")?.trim();
            ensure!(
                !question.is_empty() && question.chars().count() <= 4000,
                "message must be between 1 and 4000 characters"
            );
            let context = copilot_context(core, &name, &path)?;
            let history: Vec<Value> = core
                .store()?
                .runs(false)?
                .into_iter()
                .filter(|r| r.project == name && r.stage == "copilot" && r.status == "merged")
                .take(8)
                .filter_map(|r| {
                    let req: Value = std::fs::read_to_string(
                        core.home.join("requests").join(format!("{}.json", r.id)),
                    )
                    .ok()
                    .and_then(|t| serde_json::from_str(&t).ok())?;
                    Some(json!({
                        "owner": req["question"],
                        "copilot": req["answer"]["reply"],
                        "actions": req["answer"]["actions"],
                    }))
                })
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let route = if p["fast"] == true { "build" } else { "plan" };
            let preferred_agent = p["agent"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "auto");
            let attachments: Vec<String> = p["attachments"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .take(4)
                        .collect()
                })
                .unwrap_or_default();
            let id = foreman::stage::enqueue_owner(
                core,
                &name,
                "@copilot",
                "copilot",
                &json!({
                    "target": "project",
                    "question": question,
                    "attachments": attachments,
                    "context": context,
                    "history": history,
                    "route": route,
                    "agent": preferred_agent,
                    "frontier": route == "plan",
                }),
            )?;
            core.store()?.event(Some(&name), "copilot", question)?;
            Ok(json!({"run": id}))
        }
        "answers" => {
            let (name, _) = project(core, p)?;
            let rows: Vec<Value> = core
                .store()?
                .runs(false)?
                .into_iter()
                .filter(|r| r.project == name && matches!(r.stage.as_str(), "take" | "ask" | "copilot"))
                .take(100)
                .map(|r| {
                    let request: Value = std::fs::read_to_string(
                        core.home.join("requests").join(format!("{}.json", r.id)),
                    )
                    .ok()
                    .and_then(|text| serde_json::from_str(&text).ok())
                    .unwrap_or(Value::Null);
                    json!({"run":r.id,"stage":r.stage,"status":r.status,"summary":r.summary,"agent":r.agent,
                        "started":r.started,"ended":r.ended,
                        "target":request["target"],"question":request["question"],
                        "frontier":request["frontier"],"answer":request["answer"]})
                })
                .collect();
            Ok(json!(rows))
        }
        "answer" => answer(core, p),
        "import_issues" => {
            let (name, _) = project(core, p)?;
            Ok(json!({"imported":foreman::host::import_issues(core,&name)?}))
        }
        "health" => {
            let (name, _) = project(core, p)?;
            foreman::health::view(core, &name)
        }
        "usage" => {
            let machine = MachineConfig::load(&core.home)?;
            let store = core.store()?;
            let mut q = store.db.prepare(
                "SELECT account,sum(units),sum(input),sum(output) FROM usage GROUP BY account",
            )?;
            let rows=q.query_map([],|r|Ok(json!({"account":r.get::<_,String>(0)?,"unit":if machine.accounts.get(&r.get::<_,String>(0)?).is_some_and(|a|a.monthly_cap_usd.is_some()) {"usd"}else{"tokens"},"units":r.get::<_,f64>(1)?,"input":r.get::<_,i64>(2)?,"output":r.get::<_,i64>(3)?})))?;
            Ok(json!(rows.collect::<rusqlite::Result<Vec<_>>>()?))
        }
        "analyze_workflow" => {
            let (name, _path) = project(core, p)?;
            let id = foreman::stage::enqueue_owner(core, &name, "@workflow", "workflow", p)?;
            core.store()?
                .event(Some(&name), "stage_requested", "workflow")?;
            Ok(json!({"run": id}))
        }
        "write_workflow_prompt" => {
            let (name, path) = project(core, p)?;
            let text = required(p, "text")?;
            ensure!(!text.trim().is_empty(), "workflow prompt cannot be empty");
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let wf_path = path.join(config::WORKFLOW_PROMPT_PATH);
            records::write_atomic(&wf_path, text)?;
            foreman::run::commit(
                &path,
                "Owner: update project workflow prompt",
                &[config::WORKFLOW_PROMPT_PATH],
            )?;
            core.notify();
            Ok(json!(true))
        }
        "write_project_memory" => {
            let (name, path) = project(core, p)?;
            let text = required(p, "text")?;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let mem_path = path.join(config::MEMORY_PATH);
            records::write_atomic(&mem_path, text)?;
            foreman::run::commit(
                &path,
                "Owner: update project memory",
                &[config::MEMORY_PATH],
            )?;
            core.notify();
            Ok(json!(true))
        }
        "write_global_memory" => {
            let text = required(p, "text")?;
            records::write_atomic(&core.home.join(config::GLOBAL_MEMORY_FILE), text)?;
            Ok(json!(true))
        }
        "terminal_run" => {
            let (name, path) = project(core, p)?;
            let command = required(p, "command")?;
            let background = p["background"] == true;
            let label = p["label"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(if background {
                    "Background process"
                } else {
                    "Command"
                });
            let proc_val = core
                .processes
                .lock()
                .map_err(|_| anyhow::anyhow!("process lock poisoned"))?
                .spawn(&name, &path, label, command, background, None)?;
            core.store()?.event(Some(&name), "terminal", command)?;
            core.notify();
            Ok(proc_val)
        }
        "terminal_list" => {
            let (name, _) = project(core, p)?;
            let (procs, running) = core
                .processes
                .lock()
                .map_err(|_| anyhow::anyhow!("process lock poisoned"))?
                .list(&name);
            Ok(json!({"processes": procs, "running": running}))
        }
        "terminal_stop" => {
            let id = p["id"].as_u64().context("process id required")?;
            let proc_val = core
                .processes
                .lock()
                .map_err(|_| anyhow::anyhow!("process lock poisoned"))?
                .stop(id)?;
            core.notify();
            Ok(proc_val)
        }
        "start_dev_server" => {
            let (name, path) = project(core, p)?;
            let cfg = config::ProjectConfig::load(&path).ok();
            let cmd = cfg
                .as_ref()
                .and_then(|c| c.preview.as_ref())
                .map(|pv| pv.command.as_str());
            let url = cfg
                .as_ref()
                .and_then(|c| c.preview.as_ref())
                .and_then(|pv| pv.url.as_deref());
            let proc_val = foreman::terminal::start_dev_server_shared(
                &core.processes,
                &name,
                &path,
                cmd,
                url,
            )?;
            core.store()?.event(Some(&name), "dev_server", "started")?;
            core.notify();
            Ok(proc_val)
        }
        "stop_dev_server" => {
            let (name, _) = project(core, p)?;
            let stopped = core
                .processes
                .lock()
                .map_err(|_| anyhow::anyhow!("process lock poisoned"))?
                .stop_dev_server(&name);
            core.store()?.event(Some(&name), "dev_server", "stopped")?;
            core.notify();
            Ok(json!({ "ok": true, "stopped": stopped }))
        }
        "save_memory" => {
            let (name, path) = project(core, p)?;
            let note = required(p, "note")?.trim();
            ensure!(!note.is_empty(), "memory note required");
            let source = p["source"].as_str().unwrap_or("owner");
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            config::append_project_memory(&path, source, note)?;
            let _ = foreman::run::commit(
                &path,
                &format!("{source}: save project memory"),
                &[".factory"],
            );
            core.notify();
            Ok(json!({ "ok": true }))
        }
        "quick_task" => {
            let (name, path) = project(core, p)?;
            let prompt_text = required(p, "prompt")?.trim();
            ensure!(!prompt_text.is_empty(), "quick task prompt cannot be empty");
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let title: String = prompt_text
                .lines()
                .next()
                .unwrap_or(prompt_text)
                .chars()
                .take(72)
                .collect();
            let id = records::item::new(
                &path,
                title.clone(),
                records::item::Kind::Plan,
                "owner".into(),
            )?;
            let items = records::item::load(&path)?;
            let (item_path, mut item) = items
                .into_iter()
                .find(|(_, i)| i.id == id)
                .context("quick task item missing")?;
            item.status = Status::Planned;
            item.done_when = vec![
                "Requested change is implemented cleanly".into(),
                "Existing project tests pass".into(),
            ];
            item.steps = vec![records::item::Step {
                n: 1,
                title: prompt_text.to_string(),
                effort: records::item::Effort::S,
                status: Status::Planned,
                irreversible: None,
                owner: false,
            }];
            item.validate()?;
            let rendered = item.render(prompt_text)?;
            records::write_atomic(&item_path, &rendered)?;
            let _rel = item_path
                .strip_prefix(&path)?
                .to_str()
                .context("item path")?;
            foreman::run::commit(&path, &format!("Owner: quick task {id}"), &[".factory"])?;
            let fast_lane = p["fast_lane"].as_bool().unwrap_or(true);
            let run_id = core.store()?.enqueue(&name, &id, 1)?;
            if fast_lane {
                let req_path = core.home.join("requests").join(format!("{run_id}.json"));
                let _ = records::write_atomic(
                    &req_path,
                    &json!({ "fast_lane": true, "quick_task": true }).to_string(),
                );
            }
            core.store()?.owner_start(run_id)?;
            core.store()?
                .event(Some(&name), "quick_task", &format!("{id}: {title}"))?;
            core.notify();
            Ok(json!({"id": id, "run": run_id, "fast_lane": fast_lane}))
        }
        "comment_line" => {
            let (name, path) = project(core, p)?;
            let id = required(p, "id")?;
            let file = required(p, "file")?.trim();
            let line = p["line"].as_u64().unwrap_or(1);
            let note = required(p, "note")?.trim();
            ensure!(!note.is_empty(), "comment cannot be empty");
            let formatted = format!("In `{file}` line {line}: {note}");
            // If an active build exists for this item, steer it live; otherwise append a quick follow-up step.
            let active = core.store()?.runs(true)?.into_iter().find(|r| {
                r.project == name
                    && r.item == id
                    && r.stage == "build"
                    && matches!(
                        r.status.as_str(),
                        "starting" | "running" | "checking" | "queued"
                    )
            });
            if let Some(live) = active {
                let active_id = foreman::owner::restart_or_start_run(
                    core,
                    live.id,
                    &formatted,
                    &format!("line comment on {file}:{line}"),
                    Some(&formatted),
                    false,
                )?;
                return Ok(json!({"run": active_id, "steered": true}));
            }
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let items = records::item::load(&path)?;
            let (item_path, mut item) = items
                .into_iter()
                .find(|(_, i)| i.id == id)
                .context("unknown item")?;
            let next_n = item.steps.iter().map(|s| s.n).max().unwrap_or(0) + 1;
            item.steps.push(records::item::Step {
                n: next_n,
                title: formatted.clone(),
                effort: records::item::Effort::S,
                status: Status::Planned,
                irreversible: None,
                owner: false,
            });
            if matches!(item.status, Status::Built | Status::Shipped) {
                item.status = Status::Planned;
            }
            let raw = std::fs::read_to_string(&item_path)?;
            let (_fm, body) = records::frontmatter::split(&raw)?;
            let new_body = format!(
                "{}\n\n### Line comment ({file}:{line})\n{note}\n",
                body.trim_end()
            );
            item.validate()?;
            records::write_atomic(&item_path, &item.render(&new_body)?)?;
            let rel = item_path
                .strip_prefix(&path)?
                .to_str()
                .context("item path")?;
            let commit_paths = vec![".factory"];
            let _ = config::append_project_memory(&path, &format!("comment:{file}"), note);
            let _ = rel;
            foreman::run::commit(
                &path,
                &format!("Owner: comment {id} ({file}:{line})"),
                &commit_paths,
            )?;
            let run_id = core.store()?.enqueue(&name, id, next_n)?;
            core.store()?.owner_start(run_id)?;
            core.notify();
            Ok(json!({"run": run_id, "step": next_n}))
        }
        "git_pull" => {
            let (name, path) = project(core, p)?;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            let out = crate::git::git(&path, &["pull", "--ff-only"])?;
            core.store()?.event(Some(&name), "git_pull", out.trim())?;
            Ok(json!({"output": out.trim()}))
        }
        "set_target_branch" => {
            let (name, path) = project(core, p)?;
            let branch = required(p, "branch")?.trim().to_string();
            ensure!(
                !branch.is_empty()
                    && !branch.contains("..")
                    && !branch.starts_with('-')
                    && branch
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.')),
                "invalid branch name"
            );
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            ensure!(
                foreman::run::source_status(&path)?.trim().is_empty(),
                "commit or stash uncommitted changes before switching target branch"
            );
            let exists = crate::git::git(
                &path,
                &["show-ref", "--verify", &format!("refs/heads/{branch}")],
            )
            .is_ok();
            if exists {
                crate::git::git(&path, &["switch", &branch])?;
            } else {
                crate::git::git(&path, &["switch", "-c", &branch])?;
            }
            let config_path = path.join(config::PATH);
            if config_path.is_file() {
                let raw = std::fs::read_to_string(&config_path)?;
                let mut doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&raw)?;
                if let Some(map) = doc.as_mapping_mut() {
                    let mut git_map = map
                        .get(serde_yaml_ng::Value::String("git".into()))
                        .and_then(|v| v.as_mapping())
                        .cloned()
                        .unwrap_or_default();
                    git_map.insert(
                        serde_yaml_ng::Value::String("target_branch".into()),
                        serde_yaml_ng::Value::String(branch.clone()),
                    );
                    map.insert(
                        serde_yaml_ng::Value::String("git".into()),
                        serde_yaml_ng::Value::Mapping(git_map),
                    );
                    let updated = serde_yaml_ng::to_string(&doc)?;
                    records::write_atomic(&config_path, &updated)?;
                    let _ = foreman::run::commit(
                        &path,
                        &format!("Holt: set target branch to {branch}"),
                        &[config::PATH],
                    );
                }
            }
            core.store()?.event(
                Some(&name),
                "target_branch",
                &format!("switched to {branch}"),
            )?;
            core.notify();
            Ok(json!({"branch": branch}))
        }
        "git_push" => {
            let (name, path) = project(core, p)?;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            let target = config::target_branch(&path);
            let out = crate::git::git(&path, &["push", "-u", "origin", &target])
                .or_else(|_| crate::git::git(&path, &["push"]))?;
            core.store()?.event(Some(&name), "git_push", out.trim())?;
            Ok(json!({"output": out.trim(), "branch": target}))
        }
        "create_pr" => {
            let (name, path) = project(core, p)?;
            let title = p["title"].as_str().unwrap_or("Holt updates");
            let body = p["body"]
                .as_str()
                .unwrap_or("Automated changes built and verified by Holt.");
            let out = std::process::Command::new("gh")
                .args(["pr", "create", "--title", title, "--body", body])
                .current_dir(&path)
                .output()
                .context("run gh pr create (is GitHub CLI `gh` installed?)")?;
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            ensure!(out.status.success(), "gh pr create failed: {stderr}");
            core.store()?.event(Some(&name), "pr_created", &stdout)?;
            Ok(json!({"url": stdout}))
        }
        "cloud_tools_status" => {
            let has_bin = |bin: &str| {
                std::process::Command::new("which")
                    .arg(bin)
                    .output()
                    .is_ok_and(|o| o.status.success())
            };
            let proj_path = p["project"]
                .as_str()
                .and_then(|n| core.store().ok()?.project_path(n).ok());
            let has_env_db = proj_path
                .as_ref()
                .and_then(|dir| std::fs::read_to_string(dir.join(".env")).ok())
                .is_some_and(|t| t.contains("DATABASE_URL="));
            Ok(json!({
                "tools": [
                    {"id": "cloudflare", "name": "Cloudflare", "kind": "host", "cli": "wrangler", "installed": has_bin("wrangler"), "install_cmd": "npm i -g wrangler", "login_cmd": "wrangler login", "desc": "Deploy static sites & Workers to Cloudflare Pages/Workers"},
                    {"id": "vercel", "name": "Vercel", "kind": "host", "cli": "vercel", "installed": has_bin("vercel"), "install_cmd": "npm i -g vercel", "login_cmd": "vercel login", "desc": "Instant preview & production URLs for web & Node apps"},
                    {"id": "supabase", "name": "Supabase", "kind": "db", "cli": "supabase", "installed": has_bin("supabase"), "install_cmd": "brew install supabase/tap/supabase", "login_cmd": "supabase login", "desc": "Hosted Postgres, Auth, Storage & Edge Functions"},
                    {"id": "neon", "name": "Neon", "kind": "db", "cli": "neonctl", "installed": has_bin("neonctl"), "install_cmd": "npm i -g neonctl", "login_cmd": "neonctl auth", "desc": "Serverless Postgres with instant branches & DATABASE_URL"},
                    {"id": "postgres", "name": "Postgres", "kind": "db", "cli": "psql", "installed": has_bin("psql"), "install_cmd": "brew install postgresql@16", "login_cmd": "brew services start postgresql@16", "desc": "Local or remote PostgreSQL via DATABASE_URL & schema.sql"}
                ],
                "has_database_url": has_env_db
            }))
        }
        "install_cloud_cli" => {
            let provider = required(p, "provider")?.to_ascii_lowercase();
            let (cmd, login_hint) = match provider.as_str() {
                "cloudflare" | "wrangler" => ("npm i -g wrangler", "wrangler login"),
                "vercel" => ("npm i -g vercel", "vercel login"),
                "supabase" => ("brew install supabase/tap/supabase", "supabase login"),
                "neon" | "neonctl" => ("npm i -g neonctl", "neonctl auth"),
                "postgres" | "psql" => (
                    "brew install postgresql@16",
                    "brew services start postgresql@16",
                ),
                _ => anyhow::bail!("unknown cloud provider `{provider}`"),
            };
            let out = std::process::Command::new("sh")
                .args(["-c", cmd])
                .output()
                .context("install cloud CLI")?;
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            ensure!(
                out.status.success(),
                "install failed (`{cmd}`): {}",
                combined.trim().chars().take(400).collect::<String>()
            );
            Ok(json!({
                "ok": true,
                "provider": provider,
                "login_cmd": login_hint,
                "message": format!("Installed {provider} CLI. Run `{login_hint}` once in Terminal if not signed in yet.")
            }))
        }
        "deploy_project" => {
            let (name, path) = project(core, p)?;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            let requested = p["provider"]
                .as_str()
                .unwrap_or("auto")
                .to_ascii_lowercase();
            let provider = match requested.as_str() {
                "vercel" | "cloudflare" | "wrangler" | "fly" | "flyctl" => requested,
                _ => {
                    if which_exists("vercel") {
                        "vercel".into()
                    } else if which_exists("wrangler") {
                        "wrangler".into()
                    } else if which_exists("flyctl") {
                        "flyctl".into()
                    } else {
                        anyhow::bail!("no deploy CLI installed yet; install `vercel`, `wrangler`, or `flyctl` first")
                    }
                }
            };
            let prod = p["prod"].as_bool().unwrap_or(false);
            let out = match provider.as_str() {
                "cloudflare" | "wrangler" => {
                    if path.join("wrangler.toml").is_file() || path.join("wrangler.jsonc").is_file()
                    {
                        std::process::Command::new("wrangler")
                            .args(["deploy"])
                            .current_dir(&path)
                            .output()
                            .context("run wrangler deploy (install with `npm i -g wrangler && wrangler login`)")?
                    } else {
                        let pub_dir = if path.join("dist").is_dir() {
                            "dist"
                        } else if path.join("public").is_dir() {
                            "public"
                        } else {
                            "."
                        };
                        std::process::Command::new("wrangler")
                            .args(["pages", "deploy", pub_dir, "--project-name", &name])
                            .current_dir(&path)
                            .output()
                            .context("run wrangler pages deploy (install with `npm i -g wrangler && wrangler login`)")?
                    }
                }
                "vercel" => {
                    let mut args = vec!["--yes"];
                    if prod {
                        args.push("--prod");
                    }
                    std::process::Command::new("vercel")
                        .args(&args)
                        .current_dir(&path)
                        .output()
                        .context("run vercel (install with `npm i -g vercel && vercel login`)")?
                }
                "fly" | "flyctl" => std::process::Command::new("flyctl")
                    .args(["deploy"])
                    .current_dir(&path)
                    .output()
                    .context("run flyctl deploy (install with `brew install flyctl && flyctl auth login`)")?,
                _ => {
                    anyhow::bail!("unsupported deploy host `{provider}` (use auto, cloudflare, vercel, or flyctl)")
                }
            };
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            ensure!(
                out.status.success(),
                "{provider} deploy failed: {}",
                combined.trim().chars().take(500).collect::<String>()
            );
            let live_url = combined
                .split_whitespace()
                .rev()
                .find(|tok| tok.starts_with("https://"))
                .map(|s| s.trim_end_matches(['.', ',', ')', ']']).to_string());
            let detail = live_url
                .clone()
                .unwrap_or_else(|| combined.trim().chars().take(240).collect());
            core.store()?
                .event(Some(&name), "deploy", &format!("{provider}: {detail}"))?;
            Ok(json!({
                "ok": true,
                "provider": provider,
                "url": live_url,
                "output": combined.trim().chars().take(800).collect::<String>()
            }))
        }
        "provision_db" => {
            let (name, path) = project(core, p)?;
            let provider = p["provider"]
                .as_str()
                .unwrap_or("postgres")
                .to_ascii_lowercase();
            provision_database(core, &name, &path, &provider)
        }
        "project_workflow" => {
            let (_name, path) = project(core, p)?;
            let config = config::ProjectConfig::load(&path)?;
            let detected = config::detect_profile(&path);
            let checks = config
                .level(config.default_level())
                .unwrap_or_default()
                .into_iter()
                .map(|(n, r)| json!({"name": n, "run": r}))
                .collect::<Vec<_>>();
            Ok(json!({
                "workflow": config.workflow,
                "detected_profile": detected,
                "review": config.review,
                "preview": config.preview,
                "git_merge": config.git.merge,
                "research": config.research,
                "release": config.release,
                "checks": checks
            }))
        }
        "set_project_workflow" => {
            let (name, path) = project(core, p)?;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let config_path = path.join(config::PATH);
            let raw = std::fs::read_to_string(&config_path)?;
            let mut doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(&raw)?;
            let map = doc
                .as_mapping_mut()
                .context("config root must be a mapping")?;
            let mut wf = map
                .get(serde_yaml_ng::Value::String("workflow".into()))
                .cloned()
                .unwrap_or_else(|| serde_yaml_ng::Value::Mapping(Default::default()));
            if let Some(wmap) = wf.as_mapping_mut() {
                for key in ["profile", "default_recipe", "review_failure_policy"] {
                    if let Some(v) = p[key].as_str() {
                        wmap.insert(
                            serde_yaml_ng::Value::String(key.into()),
                            serde_yaml_ng::Value::String(v.into()),
                        );
                    }
                }
                for key in [
                    "keep_code_on_retry",
                    "preview_before_release",
                    "merge_low_risk_after_checks",
                ] {
                    if let Some(v) = p[key].as_bool() {
                        wmap.insert(
                            serde_yaml_ng::Value::String(key.into()),
                            serde_yaml_ng::Value::Bool(v),
                        );
                    }
                }
            }
            map.insert(serde_yaml_ng::Value::String("workflow".into()), wf);
            if p["review_timeout_seconds"].is_u64()
                || p["fast_track_low_risk"].is_boolean()
                || p["review_mode"].is_string()
                || p["review_max_fix_rounds"].is_u64()
            {
                let mut rev = map
                    .get(serde_yaml_ng::Value::String("review".into()))
                    .cloned()
                    .unwrap_or_else(|| serde_yaml_ng::Value::Mapping(Default::default()));
                if let Some(rmap) = rev.as_mapping_mut() {
                    if let Some(secs) = p["review_timeout_seconds"].as_u64() {
                        rmap.insert(
                            serde_yaml_ng::Value::String("timeout_seconds".into()),
                            serde_yaml_ng::Value::Number(secs.into()),
                        );
                    }
                    if let Some(ft) = p["fast_track_low_risk"].as_bool() {
                        rmap.insert(
                            serde_yaml_ng::Value::String("fast_track_low_risk".into()),
                            serde_yaml_ng::Value::Bool(ft),
                        );
                    }
                    if let Some(mode) = p["review_mode"].as_str() {
                        if matches!(
                            mode,
                            "blocker_only" | "phase_end" | "skip_when_e2e_passes" | "strict"
                        ) {
                            rmap.insert(
                                serde_yaml_ng::Value::String("mode".into()),
                                serde_yaml_ng::Value::String(mode.into()),
                            );
                        }
                    }
                    if let Some(rounds) = p["review_max_fix_rounds"].as_u64() {
                        rmap.insert(
                            serde_yaml_ng::Value::String("max_fix_rounds".into()),
                            serde_yaml_ng::Value::Number(rounds.clamp(1, 3).into()),
                        );
                    }
                }
                map.insert(serde_yaml_ng::Value::String("review".into()), rev);
            }
            if let Some(cmd) = p["preview_command"].as_str() {
                let trimmed = cmd.trim();
                if trimmed.is_empty() {
                    map.remove(serde_yaml_ng::Value::String("preview".into()));
                } else {
                    let mut prev = serde_yaml_ng::Mapping::new();
                    prev.insert(
                        serde_yaml_ng::Value::String("command".into()),
                        serde_yaml_ng::Value::String(trimmed.into()),
                    );
                    if let Some(url) = p["preview_url"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        prev.insert(
                            serde_yaml_ng::Value::String("url".into()),
                            serde_yaml_ng::Value::String(url.into()),
                        );
                    }
                    map.insert(
                        serde_yaml_ng::Value::String("preview".into()),
                        serde_yaml_ng::Value::Mapping(prev),
                    );
                }
            }
            let mut kick_wave = false;
            if let Some(enabled) = p["research_enabled"].as_bool() {
                if enabled {
                    if !map.contains_key(serde_yaml_ng::Value::String("research".into())) {
                        let mut rmap = serde_yaml_ng::Mapping::new();
                        rmap.insert(
                            serde_yaml_ng::Value::String("every_seconds".into()),
                            serde_yaml_ng::Value::Number(3600u64.into()),
                        );
                        rmap.insert(
                            serde_yaml_ng::Value::String("idea_floor".into()),
                            serde_yaml_ng::Value::Number(3u64.into()),
                        );
                        map.insert(
                            serde_yaml_ng::Value::String("research".into()),
                            serde_yaml_ng::Value::Mapping(rmap),
                        );
                    }
                    // Auto-research requires Full autonomy; switch machine autonomy when owner turns it on.
                    let mut machine = MachineConfig::load(&core.home)?;
                    if machine.autonomy != config::Autonomy::Full {
                        machine.autonomy = config::Autonomy::Full;
                        machine.save(&core.home)?;
                    }
                    kick_wave = true;
                } else {
                    map.remove(serde_yaml_ng::Value::String("research".into()));
                }
            }
            if let Some(merge) = p["git_merge"].as_str() {
                if matches!(merge, "local" | "pr") {
                    let mut gmap = map
                        .get(serde_yaml_ng::Value::String("git".into()))
                        .cloned()
                        .unwrap_or_else(|| serde_yaml_ng::Value::Mapping(Default::default()));
                    if let Some(gm) = gmap.as_mapping_mut() {
                        gm.insert(
                            serde_yaml_ng::Value::String("merge".into()),
                            serde_yaml_ng::Value::String(merge.into()),
                        );
                    }
                    map.insert(serde_yaml_ng::Value::String("git".into()), gmap);
                }
            }
            let updated = serde_yaml_ng::to_string(&doc)?;
            config::ProjectConfig::parse(&updated)?;
            records::write_atomic(&config_path, &updated)?;
            foreman::run::commit(
                &path,
                "Owner: update workflow configuration",
                &[config::PATH],
            )?;
            if kick_wave {
                let waiting = records::item::load(&path)?
                    .iter()
                    .filter(|(_, i)| matches!(i.status, Status::Idea | Status::Considering))
                    .count();
                let running: i64 = core.store()?.db.query_row(
                    "SELECT count(*) FROM run WHERE project=?1 AND stage='research' AND status NOT IN ('merged','cancelled','needs_owner')",
                    [&name],
                    |r| r.get(0),
                )?;
                if waiting < 3 && running == 0 {
                    let _ = foreman::stage::enqueue_owner(
                        core,
                        &name,
                        "@research",
                        "research",
                        &json!({"wave": true, "max_ideas": 5}),
                    );
                }
            }
            core.notify();
            let config = config::ProjectConfig::load(&path)?;
            Ok(json!({
                "workflow": config.workflow,
                "review": config.review,
                "preview": config.preview,
                "git_merge": config.git.merge,
                "research": config.research
            }))
        }
        "preview_branch" => {
            let (name, path) = project(core, p)?;
            let id = required(p, "id")?;
            let open_external = p["open"].as_bool().unwrap_or(false);
            let config = config::ProjectConfig::load(&path)?;
            let runs = core.store()?.runs(false)?;
            let latest_branch = runs
                .iter()
                .find(|r| r.project == name && r.item == id && r.branch.is_some())
                .and_then(|r| r.branch.clone());
            let worktree = latest_branch
                .as_ref()
                .map(|b| {
                    core.home
                        .join("worktrees")
                        .join(&name)
                        .join(b.replace('/', "-"))
                })
                .filter(|w| w.exists())
                .unwrap_or_else(|| path.clone());
            let index_file = worktree.join("index.html");
            let mut url = config.preview.as_ref().and_then(|pr| pr.url.clone());
            let mut command = config.preview.as_ref().map(|pr| pr.command.clone());
            let mut opened = false;
            if url.is_none() && index_file.exists() {
                url = Some(format!("file://{}", index_file.display()));
                if command.is_none() {
                    command = Some(format!("open {}", index_file.display()));
                }
            }
            if open_external {
                if let Some(pr) = &config.preview {
                    let _ = std::process::Command::new("sh")
                        .arg("-c")
                        .arg(&pr.command)
                        .current_dir(&worktree)
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn();
                    opened = true;
                }
                #[cfg(target_os = "macos")]
                if let Some(target) = &url {
                    let _ = std::process::Command::new("open").arg(target).spawn();
                    opened = true;
                }
            }
            let preview_html = if index_file.exists() {
                std::fs::read_to_string(&index_file).ok()
            } else {
                None
            };
            Ok(json!({
                "worktree": worktree.display().to_string(),
                "branch": latest_branch.unwrap_or_else(|| "main".into()),
                "url": url,
                "command": command,
                "opened": opened,
                "has_html": preview_html.is_some(),
                "preview_html": preview_html
            }))
        }
        "steer_run" => {
            let (name, path) = project(core, p)?;
            let item_id = required(p, "id")?;
            let note = required(p, "note")?.trim();
            ensure!(!note.is_empty(), "steering instruction cannot be empty");
            let active = core
                .store()?
                .runs(true)?
                .into_iter()
                .find(|r| {
                    r.project == name
                        && r.item == item_id
                        && r.stage == "build"
                        && matches!(
                            r.status.as_str(),
                            "starting" | "running" | "checking" | "queued"
                        )
                })
                .context("no active build run to steer for this feature")?;
            // Live mid-run steering for active API runs: write directly to the worker's steer inbox
            // so the current build adjusts course on its very next turn without losing worktree progress.
            let is_live_api = active.status == "running"
                && active
                    .agent
                    .as_deref()
                    .and_then(|an| {
                        MachineConfig::load(&core.home)
                            .ok()?
                            .agents
                            .get(an)
                            .cloned()
                    })
                    .is_some_and(|a| a.adapter == "holt-agent-api");
            if is_live_api {
                use std::io::Write;
                let steer_dir = core.home.join("steer");
                std::fs::create_dir_all(&steer_dir)?;
                let steer_file = steer_dir.join(format!("{}.jsonl", active.id));
                let mut f = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&steer_file)?;
                writeln!(f, "{}", json!({"note": note, "at": crate::state::now()}))?;
                let _ = core.store()?.db.execute(
                    "INSERT INTO event(at,project,run,kind,detail) VALUES(?1,?2,?3,'progress',?4)",
                    params![
                        crate::state::now(),
                        name,
                        active.id,
                        format!("[steer] Queued live steering: {note}")
                    ],
                );
                core.notify();
                return Ok(json!({"run": active.id, "live": true}));
            }
            foreman::owner::requeue(
                core,
                active.id,
                note,
                &format!("owner steered live run: {note}"),
                Some(note),
            )?;
            if let Ok(lock) = core.repo_lock(&name) {
                if let Ok(_guard) = lock.try_lock() {
                    if foreman::run::source_status(&path).is_ok_and(|s| s.trim().is_empty())
                        && crate::git::git(&path, &["branch", "--show-current"])
                            .is_ok_and(|b| b.trim() == "main")
                        && config::append_project_memory(&path, &format!("steer:{item_id}"), note)
                            .unwrap_or(false)
                    {
                        let _ = foreman::run::commit(
                            &path,
                            "Holt: remember steering preference",
                            &[config::MEMORY_PATH],
                        );
                    }
                }
            }
            core.store()?
                .event(Some(&name), "steered", &format!("{item_id}: {note}"))?;
            core.notify();
            Ok(json!({"run": active.id}))
        }
        "tweak_item" => {
            let (name, path) = project(core, p)?;
            let id = required(p, "id")?;
            let note = required(p, "note")?.trim();
            ensure!(!note.is_empty(), "tweak instruction cannot be empty");
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            let records_list = records::item::load(&path)?;
            let (item_path, mut item) = records_list
                .into_iter()
                .find(|(_, i)| i.id == id)
                .context("unknown item")?;
            let next_n = item.steps.iter().map(|s| s.n).max().unwrap_or(0) + 1;
            let iter_count = item
                .steps
                .iter()
                .filter(|s| s.title.starts_with("[v") || s.title.starts_with("Tweak:"))
                .count();
            let iter_ver = iter_count + 2;
            let short_note: String = note.chars().take(72).collect();
            item.steps.push(records::item::Step {
                n: next_n,
                title: format!("[v{iter_ver}] {short_note}"),
                effort: records::item::Effort::S,
                status: Status::Planned,
                irreversible: None,
                owner: false,
            });
            if matches!(
                item.status,
                Status::Built | Status::Shipped | Status::Idea | Status::Considering
            ) {
                item.status = Status::Planned;
            }
            let raw = std::fs::read_to_string(&item_path)?;
            let (_fm, body) = records::frontmatter::split(&raw)?;
            let new_body = format!(
                "{}\n\n### Follow-up tweak (step {next_n})\n{note}\n",
                body.trim_end()
            );
            item.validate()?;
            let rendered = item.render(&new_body)?;
            records::write_atomic(&item_path, &rendered)?;
            let rel = item_path
                .strip_prefix(&path)?
                .to_str()
                .context("item path")?;
            let _ = config::append_project_memory(&path, &format!("tweak:{id}"), note);
            let _ = rel;
            foreman::run::commit(
                &path,
                &format!("Owner: tweak {id} (step {next_n})"),
                &[".factory"],
            )?;
            let run_id = core.store()?.enqueue(&name, id, next_n)?;
            core.store()?
                .db
                .execute("UPDATE run SET owner_started=1 WHERE id=?1", [run_id])?;
            core.store()?.event(
                Some(&name),
                "tweak_requested",
                &format!("{id}/{next_n}: {note}"),
            )?;
            core.notify();
            Ok(json!({"run": run_id, "step": next_n}))
        }
        "daemon_version" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "build_id": crate::BUILD_ID,
            "protocol": 2,
            "features": ["assistant_threads", "voice_api", "image_gen_api", "drop_item", "model_overrides", "doctor", "diagnostics", "settings_backup", "check_update", "appearance", "health_cleanup", "stalled_watchdog", "safety_guardrails", "notifications", "conflict_recovery", "budget_breaker", "assistant_confirm", "fast_lane_quick_edit", "in_chat_thinking", "unified_chat_harness", "design_previews", "living_blueprint", "codebase_map", "overnight_auto_heal", "blocker_only_review", "chat_live_thinking", "chat_project_tree", "cli_live_thinking", "cli_model_picker"],
        })),
        "check_update" => Ok(check_github_update()),
        "apply_update" => Ok(trigger_self_update(&core.home)?),
        "update_status" => Ok(read_update_status(&core.home)),
        "get_appearance" => Ok(get_appearance_payload(&core.home)?),
        "save_appearance" => {
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            if let Some(preset) = p["preset"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                cfg.appearance.preset = preset.to_string();
            }
            if let Some(pb) = p["panel_blur"].as_u64() {
                cfg.appearance.panel_blur = (pb as u32).min(40);
            }
            if let Some(mb) = p["main_blur"].as_u64() {
                cfg.appearance.main_blur = (mb as u32).min(40);
            }
            if let Some(tint) = p["tint"].as_u64() {
                cfg.appearance.tint = (tint as u32).clamp(15, 95);
            }
            if let Some(tone) = p["tone"].as_str().map(str::trim) {
                if matches!(tone, "warm" | "cool") {
                    cfg.appearance.tone = tone.to_string();
                }
            }
            if let Some(aw) = p.get("active_wallpaper") {
                cfg.appearance.active_wallpaper = aw
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.contains('/') && !s.contains(".."))
                    .map(String::from);
            }
            cfg.save(&core.home)?;
            core.notify();
            Ok(get_appearance_payload(&core.home)?)
        }
        "upload_wallpaper" => {
            let raw_name = required(p, "filename")?.trim();
            let data_b64 = required(p, "data_b64")?;
            let bytes = decode_base64_simple(data_b64).context("invalid wallpaper base64")?;
            ensure!(
                !bytes.is_empty() && bytes.len() <= 8 * 1024 * 1024,
                "wallpaper image must be under 8 MB"
            );
            let ext = Path::new(raw_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .filter(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp"))
                .unwrap_or_else(|| "jpg".into());
            let stem: String = Path::new(raw_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("wallpaper")
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let stem = stem.trim_matches('-');
            let safe_stem = if stem.is_empty() { "wallpaper" } else { stem };
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let final_name = format!("{safe_stem}-{ts}.{ext}");
            let dir = core.home.join("wallpapers");
            std::fs::create_dir_all(&dir)?;
            records::write_atomic(&dir.join(&final_name), "")?;
            std::fs::write(dir.join(&final_name), &bytes)?;
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            cfg.appearance.preset = "custom".into();
            cfg.appearance.active_wallpaper = Some(final_name.clone());
            cfg.save(&core.home)?;
            core.notify();
            Ok(get_appearance_payload(&core.home)?)
        }
        "delete_wallpaper" => {
            let name = required(p, "name")?.trim();
            ensure!(
                !name.is_empty() && !name.contains('/') && !name.contains(".."),
                "invalid wallpaper filename"
            );
            let target = core.home.join("wallpapers").join(name);
            if target.exists() {
                std::fs::remove_file(&target)?;
            }
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            if cfg.appearance.active_wallpaper.as_deref() == Some(name) {
                let remaining = list_wallpapers(&core.home);
                if let Some(first) = remaining.into_iter().next() {
                    cfg.appearance.active_wallpaper = Some(first);
                } else {
                    cfg.appearance.active_wallpaper = None;
                    if cfg.appearance.preset == "custom" {
                        cfg.appearance.preset = "temple".into();
                    }
                }
            }
            cfg.save(&core.home)?;
            core.notify();
            Ok(get_appearance_payload(&core.home)?)
        }
        "health_scan" => Ok(run_health_scan(core)?),
        "cleanup_health" => Ok(run_cleanup_health(core)?),
        "save_safety_config" => {
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            if let Some(b) = p["block_destructive_commands"].as_bool() {
                cfg.safety.block_destructive_commands = b;
            }
            if let Some(b) = p["sandbox_workers"].as_bool() {
                cfg.safety.sandbox_workers = b;
            }
            if let Some(arr) = p["extra_blocked_patterns"].as_array() {
                cfg.safety.extra_blocked_patterns = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
            } else if let Some(text) = p["extra_blocked_patterns"].as_str() {
                cfg.safety.extra_blocked_patterns = text
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
            }
            cfg.save(&core.home)?;
            core.notify();
            Ok(serde_json::to_value(&cfg.safety)?)
        }
        "save_notifications_config" => {
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            if let Some(b) = p["enabled"].as_bool() {
                cfg.notifications.enabled = b;
            }
            if let Some(b) = p["on_needs_you"].as_bool() {
                cfg.notifications.on_needs_you = b;
            }
            if let Some(b) = p["on_stalled"].as_bool() {
                cfg.notifications.on_stalled = b;
            }
            if let Some(b) = p["on_failed"].as_bool() {
                cfg.notifications.on_failed = b;
            }
            if let Some(b) = p["on_merged"].as_bool() {
                cfg.notifications.on_merged = b;
            }
            if let Some(b) = p["on_phase_complete"].as_bool() {
                cfg.notifications.on_phase_complete = b;
            }
            if let Some(v) = p.get("quiet_start_hour") {
                cfg.notifications.quiet_start_hour = v.as_u64().map(|n| (n as u8) % 24);
            }
            if let Some(v) = p.get("quiet_end_hour") {
                cfg.notifications.quiet_end_hour = v.as_u64().map(|n| (n as u8) % 24);
            }
            cfg.save(&core.home)?;
            core.notify();
            Ok(serde_json::to_value(&cfg.notifications)?)
        }
        "save_budget_limits" => {
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            if let Some(v) = p.get("daily_spend_cap_usd") {
                cfg.limits.daily_spend_cap_usd = v.as_f64().filter(|&n| n.is_finite() && n > 0.0);
            }
            if let Some(v) = p.get("circuit_breaker_failures") {
                if let Some(n) = v.as_u64() {
                    cfg.limits.circuit_breaker_failures = (n as u32).min(20);
                }
            }
            cfg.save(&core.home)?;
            core.notify();
            Ok(json!({
                "daily_spend_cap_usd": cfg.limits.daily_spend_cap_usd,
                "circuit_breaker_failures": cfg.limits.circuit_breaker_failures,
            }))
        }
        "assistant_confirm_actions" => {
            let thread_id = required(p, "thread_id")?.trim().to_string();
            let message_id = p["message_id"].as_u64().context("message_id required")?;
            let approve = p["approve"].as_bool().unwrap_or(false);
            let (pending, active_project) = {
                let lock = core.repo_lock("@assistant")?;
                let _g = lock.lock().map_err(|_| anyhow::anyhow!("assistant lock"))?;
                let threads = load_assistant_threads(&core.home);
                let idx = threads
                    .iter()
                    .position(|t| t["id"].as_str() == Some(&thread_id))
                    .context("conversation not found")?;
                let messages = threads[idx]["messages"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let msg_idx = messages
                    .iter()
                    .position(|m| m["id"].as_u64() == Some(message_id))
                    .context("message not found")?;
                let pending = messages[msg_idx]["pending_actions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let active_project = threads[idx]["project"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                (pending, active_project)
            };
            let mut new_receipts = Vec::new();
            if approve {
                for act in &pending {
                    new_receipts.push(execute_assistant_action(
                        core,
                        active_project.as_deref(),
                        act,
                    ));
                }
            } else {
                for act in &pending {
                    new_receipts.push(json!({
                        "type": act["type"].as_str().unwrap_or("unknown"),
                        "ok": false,
                        "detail": "Cancelled by owner",
                    }));
                }
            }
            let lock = core.repo_lock("@assistant")?;
            let _g = lock.lock().map_err(|_| anyhow::anyhow!("assistant lock"))?;
            let mut threads = load_assistant_threads(&core.home);
            let idx = threads
                .iter()
                .position(|t| t["id"].as_str() == Some(&thread_id))
                .context("conversation not found")?;
            let mut messages = threads[idx]["messages"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if let Some(msg_idx) = messages
                .iter()
                .position(|m| m["id"].as_u64() == Some(message_id))
            {
                if let Some(mobj) = messages[msg_idx].as_object_mut() {
                    let mut existing = mobj
                        .get("actions")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    existing.extend(new_receipts.clone());
                    mobj.insert("actions".into(), json!(existing));
                    mobj.insert("pending_actions".into(), json!([]));
                }
            }
            if let Some(tobj) = threads[idx].as_object_mut() {
                tobj.insert("updated_at".into(), json!(crate::state::now()));
                tobj.insert("messages".into(), json!(messages));
            }
            prune_assistant_threads(&mut threads);
            save_assistant_threads(&core.home, &threads)?;
            let summaries = summarize_assistant_threads(&mut threads);
            core.notify();
            Ok(json!({
                "threads": summaries,
                "active_thread": thread_id,
                "messages": messages,
                "receipts": new_receipts,
            }))
        }
        "doctor" => Ok(run_system_doctor(core)),
        "diagnostics_export" => {
            let report = build_diagnostics_bundle(core)?;
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let out_path = core.home.join(format!("diagnostics-{ts}.json"));
            records::write_atomic(&out_path, &serde_json::to_string_pretty(&report)?)?;
            Ok(json!({ "path": out_path.display().to_string(), "summary": report["summary"] }))
        }
        "export_settings" => {
            let cfg = MachineConfig::load(&core.home)?;
            let sanitized = export_sanitized_settings(&cfg);
            Ok(sanitized)
        }
        "import_settings" => {
            let payload = p.get("settings").unwrap_or(p);
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            let applied = import_sanitized_settings(&mut cfg, payload)?;
            cfg.save(&core.home)?;
            core.notify();
            Ok(json!({ "applied": applied }))
        }
        "voice_status" => {
            let cfg = MachineConfig::load(&core.home)?;
            let v = &cfg.voice;
            let gw = v.agent.as_deref().and_then(|n| cfg.agents.get(n));
            let gw_info = gw
                .and_then(|a| a.secret_ref.as_deref())
                .and_then(|r| decode_secret_ref_info(r).ok());
            let effective_url = v
                .base_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
                .or_else(|| gw_info.as_ref().map(|(u, _)| u.clone()));
            let effective_sref = v
                .secret_ref
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| gw.and_then(|a| a.secret_ref.as_deref()));
            let has_key = effective_sref
                .and_then(|r| r.split_once('/'))
                .is_some_and(|(s, a)| crate::keychain::has(s, a));
            let is_local = effective_url.as_deref().is_some_and(|u| {
                u.starts_with("http://localhost")
                    || u.starts_with("http://127.0.0.1")
                    || u.starts_with("http://[::1]")
            });
            Ok(json!({
                "enabled": v.enabled,
                "agent": v.agent,
                "base_url": v.base_url,
                "effective_url": effective_url,
                "model": v.model,
                "language": v.language,
                "has_key": has_key,
                "ready": v.enabled && effective_url.is_some() && (has_key || is_local),
            }))
        }
        "save_voice_config" => {
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            let enabled = p["enabled"].as_bool().unwrap_or(true);
            let agent = p["agent"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let base_url = p["base_url"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let model = p["model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let language = p["language"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if let Some(ref u) = base_url {
                let is_local = u.starts_with("http://localhost")
                    || u.starts_with("http://127.0.0.1")
                    || u.starts_with("http://[::1]");
                ensure!(
                    u.starts_with("https://") || is_local,
                    "Voice API URL must use https:// (or http://localhost)"
                );
            }
            if p["clear_key"].as_bool().unwrap_or(false) {
                let _ = crate::keychain::delete("dev.holt.voice", "default");
                cfg.voice.secret_ref = None;
            }
            if let Some(key) = p["api_key"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                crate::keychain::set("dev.holt.voice", "default", key)?;
                cfg.voice.secret_ref = Some("dev.holt.voice/default".into());
            }
            cfg.voice.enabled = enabled;
            cfg.voice.agent = agent;
            cfg.voice.base_url = base_url;
            cfg.voice.model = model;
            cfg.voice.language = language;
            cfg.save(&core.home)?;
            core.notify();
            Ok(json!({"saved": true}))
        }
        "image_gen_status" => {
            let cfg = MachineConfig::load(&core.home)?;
            let ig = &cfg.image_gen;
            let gw = ig.agent.as_deref().and_then(|n| cfg.agents.get(n));
            let gw_info = gw
                .and_then(|a| a.secret_ref.as_deref())
                .and_then(|r| decode_secret_ref_info(r).ok());
            let effective_url = ig
                .base_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
                .or_else(|| gw_info.as_ref().map(|(u, _)| u.clone()));
            let effective_sref = ig
                .secret_ref
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| gw.and_then(|a| a.secret_ref.as_deref()));
            let has_key = effective_sref
                .and_then(|r| r.split_once('/'))
                .is_some_and(|(s, a)| crate::keychain::has(s, a));
            Ok(json!({
                "provider": if ig.provider.is_empty() { "agy" } else { ig.provider.as_str() },
                "agent": ig.agent,
                "base_url": ig.base_url,
                "effective_url": effective_url,
                "model": ig.model,
                "size": ig.size,
                "has_key": has_key,
            }))
        }
        "save_image_gen_config" => {
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            let provider = p["provider"]
                .as_str()
                .map(str::trim)
                .filter(|s| matches!(*s, "agy" | "api"))
                .unwrap_or("agy")
                .to_string();
            let agent = p["agent"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let base_url = p["base_url"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let model = p["model"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let size = p["size"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if let Some(ref u) = base_url {
                let is_local = u.starts_with("http://localhost")
                    || u.starts_with("http://127.0.0.1")
                    || u.starts_with("http://[::1]");
                ensure!(
                    u.starts_with("https://") || is_local,
                    "Image API URL must use https:// (or http://localhost)"
                );
            }
            if p["clear_key"].as_bool().unwrap_or(false) {
                let _ = crate::keychain::delete("dev.holt.image_gen", "default");
                cfg.image_gen.secret_ref = None;
            }
            if let Some(key) = p["api_key"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                crate::keychain::set("dev.holt.image_gen", "default", key)?;
                cfg.image_gen.secret_ref = Some("dev.holt.image_gen/default".into());
            }
            cfg.image_gen.provider = provider;
            cfg.image_gen.agent = agent;
            cfg.image_gen.base_url = base_url;
            cfg.image_gen.model = model;
            cfg.image_gen.size = size;
            cfg.save(&core.home)?;
            core.notify();
            Ok(json!({"saved": true}))
        }
        "transcribe_audio" => {
            let cfg = MachineConfig::load(&core.home)?;
            let v = &cfg.voice;
            ensure!(
                v.enabled,
                "Voice API is not enabled. Connect it in Models → Voice & Image APIs."
            );
            let gw = v.agent.as_deref().and_then(|n| cfg.agents.get(n));
            let gw_info = gw
                .and_then(|a| a.secret_ref.as_deref())
                .and_then(|r| decode_secret_ref_info(r).ok());
            let raw_base = v
                .base_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
                .or_else(|| gw_info.as_ref().map(|(u, _)| u.clone()))
                .context("Voice API base URL is not configured")?;
            let trimmed = raw_base.trim().trim_end_matches('/');
            let endpoint = if trimmed.ends_with("/audio/transcriptions") {
                trimmed.to_string()
            } else if let Some(prefix) = trimmed.strip_suffix("/chat/completions") {
                format!("{prefix}/audio/transcriptions")
            } else if trimmed.ends_with("/v1") {
                format!("{trimmed}/audio/transcriptions")
            } else {
                format!("{trimmed}/v1/audio/transcriptions")
            };
            let sref = v
                .secret_ref
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| gw.and_then(|a| a.secret_ref.as_deref()));
            let api_key = sref
                .and_then(|r| r.split_once('/'))
                .and_then(|(s, a)| crate::keychain::get(s, a).ok())
                .unwrap_or_default();
            let model = v
                .model
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("whisper-1");
            let audio_b64 = required(p, "audio_b64")?;
            let audio_bytes = decode_base64_simple(audio_b64).context("invalid audio base64")?;
            ensure!(!audio_bytes.is_empty(), "empty audio recording");
            ensure!(
                audio_bytes.len() <= 25 * 1024 * 1024,
                "audio recording exceeds 25 MB limit"
            );
            let filename = p["filename"]
                .as_str()
                .filter(|s| !s.is_empty() && !s.contains('/') && !s.contains(".."))
                .unwrap_or("recording.webm");
            let ts_ns = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let tmp_path = std::env::temp_dir().join(format!("holt-voice-{ts_ns}-{filename}"));
            let cfg_path = std::env::temp_dir().join(format!("holt-voice-cfg-{ts_ns}.curl"));
            std::fs::write(&tmp_path, &audio_bytes)?;
            let mut cmd = std::process::Command::new("curl");
            cmd.args(["-sS", "--max-time", "60", "-X", "POST", &endpoint]);
            if !api_key.trim().is_empty() {
                if let Ok(mut f) = OpenOptions::new()
                    .create(true)
                    .truncate(true)
                    .write(true)
                    .mode(0o600)
                    .open(&cfg_path)
                {
                    let escaped = api_key.trim().replace('\\', "\\\\").replace('"', "\\\"");
                    let _ = writeln!(f, "header = \"Authorization: Bearer {escaped}\"");
                    cmd.args(["--config", &cfg_path.to_string_lossy()]);
                }
            }
            cmd.args([
                "-F",
                &format!("file=@{}", tmp_path.display()),
                "-F",
                &format!("model={model}"),
            ]);
            if let Some(lang) = v.language.as_deref().filter(|s| !s.trim().is_empty()) {
                cmd.args(["-F", &format!("language={}", lang.trim())]);
            }
            let out = cmd.output();
            let _ = std::fs::remove_file(&tmp_path);
            let _ = std::fs::remove_file(&cfg_path);
            let out = out.context("failed to invoke curl for transcription")?;
            let body = String::from_utf8_lossy(&out.stdout);
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                anyhow::bail!("Voice transcription failed: {}", err.trim());
            }
            let parsed: Value = serde_json::from_str(&body).with_context(|| {
                format!(
                    "invalid transcription response: {}",
                    body.chars().take(240).collect::<String>()
                )
            })?;
            if let Some(msg) = parsed["error"]["message"].as_str() {
                anyhow::bail!("Voice API error: {msg}");
            }
            let text = parsed["text"].as_str().unwrap_or("").trim().to_string();
            Ok(json!({ "text": text }))
        }
        "discover_cli_models" => {
            let name = required(p, "name")?.trim().to_string();
            let cfg = MachineConfig::load(&core.home)?;
            let agent = cfg
                .agents
                .get(&name)
                .with_context(|| format!("unknown agent `{name}`"))?;
            let adapter = agent.adapter.as_str();
            let (models, default_model) = discover_cli_models_for_adapter(adapter);
            Ok(json!({
                "name": name,
                "adapter": adapter,
                "models": models,
                "default_model": default_model,
                "selected": agent.models,
            }))
        }
        "assistant_history" => {
            let lock = core.repo_lock("@assistant")?;
            let _g = lock.lock().map_err(|_| anyhow::anyhow!("assistant lock"))?;
            let mut threads = load_assistant_threads(&core.home);
            let req_id = p["thread_id"].as_str().filter(|s| !s.is_empty());
            let req_proj = p["project"].as_str().map(str::trim);
            let active_idx = req_id
                .and_then(|id| threads.iter().position(|t| t["id"].as_str() == Some(id)))
                .or_else(|| {
                    req_proj.and_then(|proj| {
                        threads
                            .iter()
                            .position(|t| t["project"].as_str().unwrap_or("") == proj)
                    })
                });
            let (active_id, messages) = if let Some(idx) = active_idx {
                (
                    threads[idx]["id"].as_str().unwrap_or("default").to_string(),
                    threads[idx]["messages"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default(),
                )
            } else {
                (String::new(), Vec::new())
            };
            let summaries = summarize_assistant_threads(&mut threads);
            drop(_g);
            let snapshot = assistant_context_snapshot(core, req_proj.filter(|s| !s.is_empty()));
            Ok(json!({
                "threads": summaries,
                "active_thread": active_id,
                "messages": messages,
                "snapshot": snapshot,
            }))
        }
        "assistant_new_thread" => {
            let lock = core.repo_lock("@assistant")?;
            let _g = lock.lock().map_err(|_| anyhow::anyhow!("assistant lock"))?;
            let mut threads = load_assistant_threads(&core.home);
            let id = next_assistant_thread_id();
            let title: String = p["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("New conversation")
                .chars()
                .take(80)
                .collect();
            let proj = sanitize_project_tag(p["project"].as_str().unwrap_or(""));
            threads.insert(
                0,
                json!({
                    "id": id,
                    "title": title,
                    "project": proj,
                    "updated_at": crate::state::now(),
                    "messages": [],
                }),
            );
            prune_assistant_threads(&mut threads);
            save_assistant_threads(&core.home, &threads)?;
            let summaries = summarize_assistant_threads(&mut threads);
            core.notify();
            Ok(json!({ "threads": summaries, "active_thread": id, "messages": [] }))
        }
        "assistant_delete_thread" => {
            let target_id = required(p, "thread_id")?;
            let req_proj = p["project"].as_str().map(str::trim);
            let lock = core.repo_lock("@assistant")?;
            let _g = lock.lock().map_err(|_| anyhow::anyhow!("assistant lock"))?;
            let mut threads = load_assistant_threads(&core.home);
            threads.retain(|t| t["id"].as_str() != Some(target_id));
            if threads.is_empty() {
                threads.push(new_empty_assistant_thread());
            }
            save_assistant_threads(&core.home, &threads)?;
            let next_idx = req_proj.and_then(|proj| {
                threads
                    .iter()
                    .position(|t| t["project"].as_str().unwrap_or("") == proj)
            });
            let (active_id, messages) = if let Some(idx) = next_idx {
                (
                    threads[idx]["id"].as_str().unwrap_or("default").to_string(),
                    threads[idx]["messages"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default(),
                )
            } else if req_proj.is_some() {
                (String::new(), Vec::new())
            } else {
                (
                    threads[0]["id"].as_str().unwrap_or("default").to_string(),
                    threads[0]["messages"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default(),
                )
            };
            let summaries = summarize_assistant_threads(&mut threads);
            core.notify();
            Ok(json!({ "threads": summaries, "active_thread": active_id, "messages": messages }))
        }
        "assistant_clear" => {
            let lock = core.repo_lock("@assistant")?;
            let _g = lock.lock().map_err(|_| anyhow::anyhow!("assistant lock"))?;
            let mut threads = load_assistant_threads(&core.home);
            let req_id = p["thread_id"].as_str().filter(|s| !s.is_empty());
            let idx = req_id
                .and_then(|id| threads.iter().position(|t| t["id"].as_str() == Some(id)))
                .unwrap_or(0);
            if let Some(obj) = threads[idx].as_object_mut() {
                obj.insert("messages".into(), json!([]));
                obj.insert("title".into(), json!("New conversation"));
                obj.insert("updated_at".into(), json!(crate::state::now()));
            }
            save_assistant_threads(&core.home, &threads)?;
            let active_id = threads[idx]["id"].as_str().unwrap_or("default").to_string();
            let summaries = summarize_assistant_threads(&mut threads);
            core.notify();
            Ok(
                json!({ "cleared": true, "threads": summaries, "active_thread": active_id, "messages": [] }),
            )
        }
        "generate_design_previews" => {
            let active_project = p["project"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let prompt_text = required(p, "prompt")?.trim().to_string();
            ensure!(!prompt_text.is_empty(), "design prompt is required");
            let requested_agent = p["agent"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let count = p["count"].as_u64().unwrap_or(3).clamp(1, 3) as usize;
            let base_option = p.get("base_option").filter(|v| v.is_object());
            let (used_agent, result) = generate_design_preview_set(
                core,
                active_project.as_deref(),
                requested_agent.as_deref(),
                &prompt_text,
                count,
                base_option,
                None,
            )?;
            Ok(json!({
                "ok": true,
                "agent": used_agent,
                "summary": result["summary"],
                "options": result["options"],
            }))
        }
        "apply_design_preview" => {
            let (name, path) = project(core, p)?;
            let option = p
                .get("option")
                .filter(|v| v.is_object())
                .context("design option object is required")?;
            let note = p["note"].as_str().unwrap_or("").trim();
            let mode = p["mode"].as_str().unwrap_or("direct").trim();
            let opt_name = option["name"]
                .as_str()
                .unwrap_or("Approved Design")
                .trim()
                .to_string();
            let opt_tagline = option["tagline"].as_str().unwrap_or("").trim().to_string();
            {
                let lock = core.repo_lock(&name)?;
                let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
                foreman::owner::clean_factory_main(&path)?;
                save_approved_design_to_factory(&path, option)?;
                if !note.is_empty() {
                    let _ = config::append_project_memory(&path, "design-preview", note);
                }
                foreman::run::commit(
                    &path,
                    &format!("Owner: lock approved design preview ({opt_name})"),
                    &[".factory"],
                )?;
            }
            if mode == "spec_only" {
                core.notify();
                return Ok(json!({
                    "ok": true,
                    "mode": "spec_only",
                    "name": opt_name,
                }));
            }
            let build_prompt = format!(
                "Apply the owner-approved visual design preview \"{opt_name}\" ({opt_tagline}) across the real app.\n\
                 Read `.factory/ui-spec.md` and `.factory/approved-design-preview.html` first and match its exact color palette, CSS custom properties, typography, spacing, layout hierarchy, interactive charts/components, and visual polish while preserving all real app functionality and tests.{extra}",
                extra = if note.is_empty() {
                    String::new()
                } else {
                    format!("\nAdditional owner notes: {note}")
                }
            );
            if mode == "factory" {
                let lock = core.repo_lock(&name)?;
                let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
                foreman::owner::clean_factory_main(&path)?;
                let id = records::item::new(
                    &path,
                    format!("Apply approved design: {opt_name}"),
                    records::item::Kind::Plan,
                    "design-preview".into(),
                )?;
                let full = path.join(format!(".factory/items/{id}.md"));
                let parsed = records::item::Item::parse(&std::fs::read_to_string(&full)?)?;
                records::write_atomic(&full, &parsed.render(&build_prompt)?)?;
                crate::views::run(&path, false)?;
                foreman::run::commit(&path, &format!("Owner: design item {id}"), &[".factory"])?;
                let run_id = foreman::stage::enqueue_owner(core, &name, &id, "plan", &json!({}))?;
                core.notify();
                Ok(
                    json!({ "ok": true, "mode": "factory", "id": id, "run": run_id, "name": opt_name }),
                )
            } else {
                let res = dispatch(
                    core,
                    "quick_task",
                    &json!({ "project": name, "prompt": build_prompt, "fast_lane": true }),
                )?;
                Ok(json!({
                    "ok": true,
                    "mode": "direct",
                    "id": res["id"],
                    "run": res["run"],
                    "name": opt_name,
                }))
            }
        }
        "assistant_thinking" => {
            let tid = p["thread_id"].as_str().unwrap_or("").trim();
            Ok(chat_think_snapshot(tid))
        }
        "assistant_ask" => {
            let question = required(p, "question")?.trim().to_string();
            ensure!(!question.is_empty(), "message cannot be empty");
            ensure!(
                question.len() <= 32_768,
                "message is too large (max 32 KB per message)"
            );
            let active_project = p["project"]
                .as_str()
                .map(sanitize_project_tag)
                .filter(|s| !s.is_empty());
            let requested_agent = p["agent"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let chat_mode = p["mode"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(if active_project.is_some() {
                    "direct"
                } else {
                    "auto"
                })
                .to_string();
            let (thread_id, messages_for_model) = {
                let lock = core.repo_lock("@assistant")?;
                let _g = lock.lock().map_err(|_| anyhow::anyhow!("assistant lock"))?;
                let mut threads = load_assistant_threads(&core.home);
                let req_id = p["thread_id"].as_str().filter(|s| !s.is_empty());
                let idx = if let Some(found) =
                    req_id.and_then(|id| threads.iter().position(|t| t["id"].as_str() == Some(id)))
                {
                    found
                } else {
                    let new_id = next_assistant_thread_id();
                    let short: String = question.chars().take(44).collect();
                    threads.insert(
                        0,
                        json!({
                            "id": new_id,
                            "title": short,
                            "project": active_project.as_deref().unwrap_or(""),
                            "updated_at": crate::state::now(),
                            "messages": [],
                        }),
                    );
                    0
                };
                let tid = threads[idx]["id"].as_str().unwrap_or("default").to_string();
                let mut messages = threads[idx]["messages"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let next_msg_id = messages
                    .iter()
                    .filter_map(|m| m["id"].as_u64())
                    .max()
                    .unwrap_or(0)
                    + 1;
                let owner_msg = json!({
                    "id": next_msg_id,
                    "role": "owner",
                    "text": question,
                    "mode": chat_mode,
                    "at": crate::state::now(),
                });
                messages.push(owner_msg);
                prune_thread_messages(&mut messages);
                if let Some(obj) = threads[idx].as_object_mut() {
                    let cur_title = obj.get("title").and_then(Value::as_str).unwrap_or("");
                    if cur_title.is_empty() || cur_title == "New conversation" {
                        let short: String = question.chars().take(44).collect();
                        obj.insert("title".into(), json!(short));
                    }
                    if let Some(ref proj) = active_project {
                        obj.insert("project".into(), json!(proj));
                    }
                    obj.insert("updated_at".into(), json!(crate::state::now()));
                    obj.insert("messages".into(), json!(messages));
                }
                prune_assistant_threads(&mut threads);
                save_assistant_threads(&core.home, &threads)?;
                (tid, messages)
            };

            // Explicit Preview Design mode: generate interactive HTML/CSS design mockups directly
            // before touching any project files!
            chat_think_reset(
                &thread_id,
                requested_agent.as_deref().unwrap_or("auto"),
                if chat_mode == "preview" {
                    "Generating 3 interactive HTML/CSS design previews…"
                } else {
                    "Reading workspace context…"
                },
            );
            if chat_mode == "preview" {
                let base_option = p.get("base_option").filter(|v| v.is_object());
                let (used_agent, preview_res) = match generate_design_preview_set(
                    core,
                    active_project.as_deref(),
                    requested_agent.as_deref(),
                    &question,
                    3,
                    base_option,
                    Some(&thread_id),
                ) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = chat_think_finish(&thread_id);
                        return Err(e);
                    }
                };
                let thinking_trace = chat_think_finish(&thread_id);
                let options = preview_res["options"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let reply_text = preview_res["summary"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| {
                        format!(
                            "Here are {} interactive design preview{} — click any option to inspect it full-size, tweak it, or apply it to your app.",
                            options.len(),
                            if options.len() == 1 { "" } else { "s" }
                        )
                    });
                let (summaries, assistant_msg, messages) = append_assistant_reply(
                    core,
                    &thread_id,
                    json!({
                        "role": "assistant",
                        "text": reply_text,
                        "agent": used_agent,
                        "thinking": thinking_trace,
                        "actions": [],
                        "pending_actions": [],
                        "ui_actions": [],
                        "design_previews": options,
                        "at": crate::state::now(),
                    }),
                )?;
                core.notify();
                return Ok(json!({
                    "threads": summaries,
                    "active_thread": thread_id,
                    "message": assistant_msg,
                    "receipts": [],
                    "pending_actions": [],
                    "ui_actions": [],
                    "design_previews": assistant_msg["design_previews"],
                    "messages": messages,
                }));
            }

            let snapshot = assistant_context_snapshot(core, active_project.as_deref());
            let q_lower = question.to_ascii_lowercase();
            let fast_hint = question.chars().count() <= 200
                && chat_mode != "preview"
                && ![
                    "preview",
                    "mockup",
                    "design",
                    "create project",
                    "build",
                    "implement",
                    "revamp",
                    "refactor",
                ]
                .iter()
                .any(|kw| q_lower.contains(kw));
            chat_think_step(&thread_id, "Thinking…");
            let (used_agent, raw_reply) = match invoke_assistant_model(
                core,
                requested_agent.as_deref(),
                &messages_for_model,
                &snapshot,
                &chat_mode,
                Some(&thread_id),
                fast_hint,
            ) {
                Ok(v) => v,
                Err(e) => {
                    let _ = chat_think_finish(&thread_id);
                    return Err(e);
                }
            };
            let parsed = parse_assistant_response(&raw_reply);
            let reply_text = parsed["reply"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| raw_reply.trim().to_string());
            let actions = parsed["actions"].as_array().cloned().unwrap_or_default();
            let ui_actions = parsed["ui_actions"].as_array().cloned().unwrap_or_default();

            let mut receipts = Vec::new();
            let mut pending_actions = Vec::new();
            let mut design_previews: Vec<Value> = Vec::new();
            for act in &actions {
                if act["type"].as_str() == Some("preview_design") {
                    let dp_prompt = act["prompt"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&question);
                    let dp_proj = act["project"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .or(active_project.as_deref());
                    let requested_base_name = act["base_option_name"]
                        .as_str()
                        .or_else(|| act["option_name"].as_str())
                        .or_else(|| act["name"].as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let matched_base: Option<Value> = {
                        let prompt_low = dp_prompt.to_ascii_lowercase();
                        let q_low = question.to_ascii_lowercase();
                        messages_for_model.iter().rev().find_map(|m| {
                            m["design_previews"].as_array()?.iter().find_map(|opt| {
                                let name = opt["name"].as_str()?.trim();
                                if name.is_empty() {
                                    return None;
                                }
                                let n_low = name.to_ascii_lowercase();
                                if let Some(req) = requested_base_name {
                                    let r_low = req.to_ascii_lowercase();
                                    if n_low == r_low
                                        || n_low.contains(&r_low)
                                        || r_low.contains(&n_low)
                                    {
                                        return Some(opt.clone());
                                    }
                                } else if n_low.len() >= 3
                                    && (prompt_low.contains(&n_low) || q_low.contains(&n_low))
                                {
                                    return Some(opt.clone());
                                }
                                None
                            })
                        })
                    };
                    let default_count = if matched_base.is_some() { 1 } else { 3 };
                    let dp_count =
                        act["count"].as_u64().unwrap_or(default_count).clamp(1, 3) as usize;
                    chat_think_step(
                        &thread_id,
                        &if let Some(ref b) = matched_base {
                            format!(
                                "Regenerating \"{}\" design preview ({dp_count})…",
                                b["name"].as_str().unwrap_or("selected")
                            )
                        } else {
                            format!("Generating {dp_count} interactive HTML/CSS design mockup(s)…")
                        },
                    );
                    match generate_design_preview_set(
                        core,
                        dp_proj,
                        requested_agent.as_deref(),
                        dp_prompt,
                        dp_count,
                        matched_base.as_ref(),
                        Some(&thread_id),
                    ) {
                        Ok((_, res)) => {
                            let opts = res["options"].as_array().cloned().unwrap_or_default();
                            let n = opts.len();
                            design_previews = opts;
                            receipts.push(json!({
                                "type": "preview_design",
                                "ok": true,
                                "summary": format!("Generated {n} interactive design preview(s)")
                            }));
                        }
                        Err(e) => {
                            receipts.push(json!({
                                "type": "preview_design",
                                "ok": false,
                                "summary": e.to_string()
                            }));
                        }
                    }
                } else if is_destructive_assistant_action(act) {
                    pending_actions.push(act.clone());
                } else {
                    if let Some(t) = act["type"].as_str() {
                        chat_think_step(&thread_id, &format!("Running action: {t}…"));
                    }
                    receipts.push(execute_assistant_action(
                        core,
                        active_project.as_deref(),
                        act,
                    ));
                }
            }
            let mut final_reply_text = reply_text;
            if actions.is_empty() && design_previews.is_empty() {
                let r_low = final_reply_text.to_ascii_lowercase();
                let false_claim = (r_low.contains("firing")
                    || r_low.contains("regenerating")
                    || r_low.contains("generating")
                    || r_low.contains("spinning up"))
                    && (r_low.contains("design")
                        || r_low.contains("preview")
                        || r_low.contains("mockup"));
                if false_claim {
                    final_reply_text.push_str(
                        "\n\n> **Note:** The model did not emit a `preview_design` action in this turn, so no preview generation was actually triggered.",
                    );
                }
            }
            let thinking_trace = chat_think_finish(&thread_id);
            let (summaries, assistant_msg, messages) = append_assistant_reply(
                core,
                &thread_id,
                json!({
                    "role": "assistant",
                    "text": final_reply_text,
                    "agent": used_agent,
                    "thinking": thinking_trace,
                    "actions": receipts,
                    "pending_actions": pending_actions,
                    "ui_actions": ui_actions,
                    "design_previews": design_previews,
                    "at": crate::state::now(),
                }),
            )?;
            core.notify();
            Ok(json!({
                "threads": summaries,
                "active_thread": thread_id,
                "message": assistant_msg,
                "receipts": receipts,
                "pending_actions": pending_actions,
                "ui_actions": ui_actions,
                "design_previews": assistant_msg["design_previews"],
                "messages": messages,
            }))
        }
        "propose_wave" => {
            let (name, path) = project(core, p)?;
            {
                let lock = core.repo_lock(&name)?;
                let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
                let purged = records::item::purge_dropped_ideas(&path)?;
                let renames = records::item::compact_ideas(&path)?;
                if !purged.is_empty() || !renames.is_empty() {
                    let _ = sync_item_renames(core, &name, &renames, &purged);
                    let _ = foreman::run::commit(
                        &path,
                        "Owner: clean dropped ideas before next wave",
                        &[".factory"],
                    );
                }
            }
            let mut payload = p.clone();
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("wave".into(), json!(true));
                obj.insert("max_ideas".into(), json!(5));
            }
            let id = foreman::stage::enqueue_owner(core, &name, "@research", "research", &payload)?;
            core.store()?
                .event(Some(&name), "stage_requested", "wave_research")?;
            Ok(json!({"run": id}))
        }
        "run_log" => {
            let run_id = p["id"].as_i64().context("run id required")?;
            let store = core.store()?;
            let run = store
                .runs(false)?
                .into_iter()
                .find(|r| r.id == run_id)
                .context("unknown run")?;
            let path = store.project_path(&run.project)?;
            let mut q = store.db.prepare(
                "SELECT id,at,kind,detail,to_status FROM event WHERE run=?1 ORDER BY id DESC LIMIT 40",
            )?;
            let events = q
                .query_map([run_id], |r| {
                    Ok(json!({
                        "id": r.get::<_, i64>(0)?,
                        "at": r.get::<_, String>(1)?,
                        "kind": r.get::<_, String>(2)?,
                        "detail": r.get::<_, Option<String>>(3)?,
                        "to_status": r.get::<_, Option<String>>(4)?
                    }))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(q);
            drop(store);
            let mut work_log: Option<String> = None;
            let mut diff_stat: Option<String> = None;
            if let Some(branch) = &run.branch {
                let wt = core
                    .home
                    .join("worktrees")
                    .join(&run.project)
                    .join(branch.replace('/', "-"));
                let log_rel = format!(".factory/work/{}.md", branch.replace('/', "-"));
                work_log = std::fs::read_to_string(wt.join(&log_rel))
                    .ok()
                    .or_else(|| std::fs::read_to_string(path.join(&log_rel)).ok());
                let target = config::target_branch(&path);
                diff_stat = git::git(
                    &path,
                    &[
                        "diff",
                        "--stat",
                        &format!("{target}...{branch}"),
                        "--",
                        ".",
                        ":!.factory",
                    ],
                )
                .ok();
            }
            Ok(json!({
                "run": run,
                "events": events,
                "work_log": work_log,
                "diff_stat": diff_stat
            }))
        }
        _ => anyhow::bail!("unknown method {method}"),
    }
}
fn head(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}
fn tail(text: &str, chars: usize) -> String {
    let all: Vec<char> = text.chars().collect();
    all[all.len().saturating_sub(chars)..].iter().collect()
}
/// Full project-wide context for Holt's Project Copilot (troubleshooter + Foreman operator).
fn copilot_context(core: &Foreman, name: &str, path: &Path) -> Result<Value> {
    let store = core.store()?;
    let paused: bool = store
        .db
        .query_row("SELECT paused FROM project WHERE name=?1", [name], |r| {
            r.get(0)
        })
        .unwrap_or(false);
    let clip = |text: String, max: usize| -> String { text.chars().take(max).collect() };
    let direction = std::fs::read_to_string(path.join(".factory/direction.md"))
        .map(|s| clip(s, 3000))
        .unwrap_or_default();
    let blueprint = std::fs::read_to_string(path.join(".factory/blueprint.md"))
        .map(|s| clip(s, 4000))
        .unwrap_or_default();
    let ui_spec = std::fs::read_to_string(path.join(".factory/ui-spec.md"))
        .map(|s| clip(s, 2500))
        .unwrap_or_default();
    let memory = std::fs::read_to_string(path.join(config::MEMORY_PATH))
        .map(|s| clip(s, 2000))
        .unwrap_or_default();
    let items: Vec<Value> = records::item::load(path)
        .unwrap_or_default()
        .into_iter()
        .map(|(_, it)| {
            json!({
                "id": it.id,
                "title": it.title,
                "status": it.status,
                "impact": it.impact,
                "effort": it.effort,
                "depends_on": it.depends_on,
                "done_when": it.done_when,
                "steps": it.steps.iter().map(|s| json!({
                    "n": s.n,
                    "title": s.title,
                    "effort": s.effort,
                    "status": s.status,
                    "owner": s.owner,
                    "irreversible": s.irreversible,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let runs: Vec<Value> = store
        .runs(false)?
        .into_iter()
        .filter(|r| r.project == name)
        .take(25)
        .map(|r| {
            json!({
                "id": r.id,
                "item": r.item,
                "step": r.step,
                "stage": r.stage,
                "status": r.status,
                "agent": r.agent,
                "summary": r.summary,
                "started": r.started,
                "ended": r.ended,
            })
        })
        .collect();
    let mut nq = store.db.prepare(
        "SELECT id,kind,item,step,payload FROM needs_you WHERE project=?1 AND answered_at IS NULL ORDER BY id DESC LIMIT 15",
    )?;
    let needs: Vec<Value> = nq
        .query_map([name], |r| {
            let payload_str: String = r.get(4)?;
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "kind": r.get::<_, String>(1)?,
                "item": r.get::<_, Option<String>>(2)?,
                "step": r.get::<_, Option<u32>>(3)?,
                "payload": payload_str.chars().take(400).collect::<String>(),
            }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut eq = store.db.prepare(
        "SELECT at,run,kind,detail FROM event WHERE project=?1 ORDER BY id DESC LIMIT 25",
    )?;
    let events: Vec<Value> = eq
        .query_map([name], |r| {
            Ok(json!({
                "at": r.get::<_, String>(0)?,
                "run": r.get::<_, Option<i64>>(1)?,
                "kind": r.get::<_, String>(2)?,
                "detail": r.get::<_, String>(3)?.chars().take(240).collect::<String>(),
            }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let processes: Vec<Value> = core
        .processes
        .lock()
        .map(|p| p.list(name).0)
        .unwrap_or_default();
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten().take(40) {
            let fname = entry.file_name().to_string_lossy().to_string();
            if fname != ".git" && fname != "node_modules" && fname != "target" {
                files.push(fname);
            }
        }
    }
    files.sort();
    Ok(json!({
        "project": name,
        "path": path.display().to_string(),
        "paused": paused,
        "direction": direction,
        "blueprint": blueprint,
        "ui_spec": ui_spec,
        "memory": memory,
        "items": items,
        "runs": runs,
        "needs_you": needs,
        "recent_events": events,
        "processes": processes,
        "top_files": files,
    }))
}

/// What an Ask may see about one surface: built in code, each part capped, never the whole board (H-37).
fn ask_context(core: &Foreman, name: &str, path: &Path, target: &str) -> Result<Value> {
    let (kind, id) = target
        .split_once(':')
        .context("target is kind:id, e.g. run:12")?;
    let store = core.store()?;
    let run_context = |run_id: i64| -> Result<Value> {
        let run = store
            .runs(false)?
            .into_iter()
            .find(|r| r.id == run_id && r.project == name)
            .context("unknown run")?;
        let mut q = store.db.prepare(
            "SELECT at,kind,to_status,detail FROM event WHERE run=?1 ORDER BY id DESC LIMIT 30",
        )?;
        let events: Vec<Value> = q
            .query_map([run_id], |r| {
                Ok(
                    json!({"at":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,
                    "to":r.get::<_,Option<String>>(2)?,
                    "detail":r.get::<_,Option<String>>(3)?.map(|d| tail(&d, 2000))}),
                )
            })?
            .collect::<rusqlite::Result<_>>()?;
        let (diffstat, work_log) = match run.branch.as_deref() {
            Some(branch) if run.stage == "build" => (
                git::git(
                    path,
                    &[
                        "diff",
                        "--stat",
                        &format!("main...{branch}"),
                        "--",
                        ".",
                        ":!.factory",
                    ],
                )
                .unwrap_or_default(),
                git::git(
                    path,
                    &[
                        "show",
                        &format!("{branch}:.factory/work/{}.md", branch.replace('/', "-")),
                    ],
                )
                .unwrap_or_default(),
            ),
            _ => (String::new(), String::new()),
        };
        Ok(
            json!({"run":run,"events":events,"diffstat":tail(&diffstat, 4000),"work_log":tail(&work_log, 6000)}),
        )
    };
    Ok(match kind {
        "run" => run_context(id.parse().context("run id")?)?,
        "need" => {
            let (need, item, step, payload): (String, Option<String>, Option<u32>, String) =
                store.db.query_row(
                    "SELECT kind,item,step,payload FROM needs_you WHERE id=?1 AND project=?2",
                    params![id.parse::<i64>().context("need id")?, name],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?;
            let payload: Value = serde_json::from_str(&payload)?;
            let run = payload["run"].as_i64().map(run_context).transpose()?;
            json!({"need":need,"item":item,"step":step,"payload":tail(&payload.to_string(), 12000),"run":run})
        }
        "item" => {
            let (file, item) = records::item::load(path)?
                .into_iter()
                .find(|(_, i)| i.id == id)
                .context("unknown item")?;
            let runs: Vec<Value> = store
                .runs(false)?
                .into_iter()
                .filter(|r| r.project == name && r.item == item.id)
                .take(10)
                .map(|r| json!({"id":r.id,"step":r.step,"stage":r.stage,"status":r.status,"summary":r.summary,"agent":r.agent,"tries":r.tries}))
                .collect();
            json!({"record":head(&std::fs::read_to_string(file)?, 12000),"runs":runs})
        }
        "project" => {
            ensure!(id == name, "unknown project");
            let runs: Vec<Value> = store
                .runs(false)?
                .into_iter()
                .filter(|r| r.project == name)
                .take(15)
                .map(|r| json!({"id":r.id,"item":r.item,"step":r.step,"stage":r.stage,"status":r.status,"agent":r.agent,"summary":r.summary.map(|s| tail(&s, 300))}))
                .collect();
            let mut q = store.db.prepare(
                "SELECT id,kind,item,step FROM needs_you WHERE project=?1 AND answered_at IS NULL",
            )?;
            let needs: Vec<Value> = q
                .query_map([name], |r| {
                    Ok(json!({"id":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,
                        "item":r.get::<_,Option<String>>(2)?,"step":r.get::<_,Option<u32>>(3)?}))
                })?
                .collect::<rusqlite::Result<_>>()?;
            json!({"direction":head(&std::fs::read_to_string(path.join(".factory/direction.md"))?, 6000),
                "board":foreman::stage::board(path)?,"runs":runs,"needs":needs})
        }
        "doc" => {
            ensure!(
                id.starts_with("docs/") && id.ends_with(".md") && !id.contains(".."),
                "unknown doc"
            );
            json!({"path":id,"text":head(&std::fs::read_to_string(path.join(id))?, 16000)})
        }
        _ => anyhow::bail!("ask about a run, need, item, doc or project"),
    })
}
fn answer(core: &Arc<Foreman>, p: &Value) -> Result<Value> {
    let id = p["id"].as_i64().context("answer id")?;
    let answer = required(p, "answer")?;
    let (name,kind,item,step,payload):(String,String,Option<String>,Option<u32>,String)=core.store()?.db.query_row("SELECT project,kind,item,step,payload FROM needs_you WHERE id=?1 AND answered_at IS NULL AND shown_at IS NOT NULL",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
    let payload: Value = serde_json::from_str(&payload)?;
    let path = core.store()?.project_path(&name)?;
    let mut diagnosis: Option<(foreman::stage::Cause, String)> = None;
    match kind.as_str() {
        "direction" if answer == "redraft" => {
            ensure!(
                payload["generated"] == true,
                "only a drafted direction can be redrafted"
            );
            let note = p["note"]
                .as_str()
                .filter(|n| !n.trim().is_empty())
                .context("tell the brain what to change")?;
            let mut thread = payload["request"]["thread"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            thread.push(
                json!({"draft":payload["draft"],"questions":payload["questions"],"owner":note}),
            );
            foreman::stage::enqueue_owner(
                core,
                &name,
                "@direction",
                "direction",
                &json!({"brief":payload["request"]["brief"],"thread":thread,
                    "revise":"Revise the last draft in thread to answer the owner's latest reply. Keep what they did not ask to change."}),
            )?;
        }
        "direction" => {
            ensure!(
                answer == "approve",
                "edit direction and approve, redraft with a note, or leave it pending"
            );
            let text = std::fs::read_to_string(path.join(".factory/direction.md"))?;
            if payload["generated"] == true {
                ensure!(
                    payload["base"].as_str() == Some(text.as_str()),
                    "direction changed while drafting"
                );
                let draft = payload["draft"].as_str().context("draft missing")?;
                let lock = core.repo_lock(&name)?;
                let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
                foreman::owner::clean_main(&path)?;
                records::direction::Direction::parse(draft)?;
                records::write_atomic(&path.join(".factory/direction.md"), draft)?;
                foreman::run::commit(&path, "Owner approves drafted direction", &[".factory"])?;
            } else {
                ensure!(
                    text == payload["draft"].as_str().unwrap_or(""),
                    "direction changed; review current draft"
                );
            }
            let text = std::fs::read_to_string(path.join(".factory/direction.md"))?;
            core.store()?.db.execute(
                "UPDATE project SET approved_direction=?2 WHERE name=?1",
                params![name, text],
            )?;
            // A new direction can strand old ideas: propose rejections for the owner's idea review.
            let open = records::item::load(&path)?
                .iter()
                .any(|(_, i)| matches!(i.status, Status::Idea | Status::Considering));
            if open {
                let _ = foreman::stage::enqueue_owner(
                    core,
                    &name,
                    "@prioritise",
                    "prioritise",
                    &json!({"reason":"direction changed",
                        "prune":"For every open idea, set off_direction to a one-line reason when it no longer fits the new direction, else null."}),
                );
            }
        }
        "irreversible" | "review" => {
            ensure!(
                matches!(answer, "approve" | "park"),
                "approve this change, or park the item"
            );
            ensure!(
                answer != "park" || p["note"].as_str().is_some_and(|s| !s.trim().is_empty()),
                "parking needs a reason"
            );
        }
        "failed" => {
            if let Some(stored) = payload.get("diagnosis").filter(|value| value.is_object()) {
                let cause: foreman::stage::Cause = serde_json::from_value(stored["cause"].clone())
                    .context("stored diagnosis is invalid")?;
                let explanation = stored["explanation"]
                    .as_str()
                    .context("stored diagnosis has no explanation")?
                    .trim()
                    .to_string();
                ensure!(
                    !explanation.is_empty(),
                    "stored diagnosis has no explanation"
                );
                // Retry, park and take stay as they are; the diagnosis only gates its own actions.
                ensure!(
                    matches!(answer, "retry" | "park" | "take" | "bug" | "reverify"),
                    "choose retry, {}, park or take",
                    cause.action()
                );
                if answer == "bug" || answer == "reverify" {
                    ensure!(
                        answer == cause.action(),
                        "the stored diagnosis calls for {}, not {answer}",
                        cause.action()
                    );
                }
                diagnosis = Some((cause, explanation));
            } else {
                ensure!(
                    matches!(answer, "retry" | "park" | "take"),
                    "choose retry, park or take"
                );
            }
            if let Some((cause, explanation)) = diagnosis.as_ref() {
                match (cause, answer) {
                    (foreman::stage::Cause::MainBug | foreman::stage::Cause::Flaky, "bug") => {
                        let run_id = payload["run"].as_i64().context("failed need has no run")?;
                        let bug = file_bug(core, &name, &path, explanation)?;
                        core.store()?.db.execute(
                            "UPDATE run SET tries=0,hold=?2,pid=NULL,process_token=NULL WHERE id=?1",
                            params![run_id, bug],
                        )?;
                        core.change(run_id, "queued", explanation)?;
                    }
                    (foreman::stage::Cause::Bookkeeping, "reverify") => {
                        let run_id = payload["run"].as_i64().context("failed need has no run")?;
                        let branch = core
                            .store()?
                            .runs(false)?
                            .into_iter()
                            .find(|r| r.id == run_id)
                            .and_then(|r| r.branch)
                            .context("failed build has no branch")?;
                        let log = format!(".factory/work/{}.md", branch.replace('/', "-"));
                        foreman::verification::retry_with(core, run_id, |worktree| {
                            foreman::merge::refresh_work_log(worktree, &log)
                        })?;
                    }
                    _ => {}
                }
            }
            if answer == "retry" {
                if let Some(run_id) = payload["run"].as_i64() {
                    let agent: Option<String> = core.store()?.db.query_row(
                        "SELECT agent FROM run WHERE id=?1",
                        [run_id],
                        |r| r.get(0),
                    )?;
                    if agent.as_deref() == Some("verification") {
                        return Ok(json!({"run":foreman::verification::retry(core,run_id)?}));
                    }
                    ensure!(
                        agent.as_deref() != Some("owner"),
                        "resubmit the owner branch to verify it again"
                    );
                }
            }
            if diagnosis.is_none() {
                ensure!(
                    matches!(answer, "retry" | "park" | "take"),
                    "choose retry, park or take"
                );
            }
        }
        "health" => {
            ensure!(answer == "approve", "acknowledge the report");
        }
        "audit" => {
            ensure!(
                matches!(answer, "ok" | "missed"),
                "audit answer must be ok or missed"
            );
            ensure!(
                answer != "missed" || p["note"].as_str().is_some_and(|s| !s.trim().is_empty()),
                "a missed audit needs a note"
            );
            foreman::health::metric(
                core,
                &name,
                if answer == "missed" {
                    "audit_missed"
                } else {
                    "audit_ok"
                },
                1.,
            )?;
            core.store()?
                .event(Some(&name), "audit", p["note"].as_str().unwrap_or("ok"))?;
        }
        "ideas" => {
            ensure!(
                matches!(answer, "approve" | "dismiss"),
                "approve selected ideas, or dismiss the batch"
            );
            let batch_ids: Vec<String> = payload["items"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let approved_ids: Vec<String> = if answer == "dismiss" {
                Vec::new()
            } else {
                p.get("approved")
                    .unwrap_or(&payload["items"])
                    .as_array()
                    .context("idea ids required")?
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            };
            let items = records::item::load(&path)?;
            for id in &approved_ids {
                ensure!(
                    batch_ids.iter().any(|b| b == id),
                    "idea is not in this batch"
                );
                ensure!(
                    items.iter().any(|(_, i)| i.id == *id
                        && matches!(i.status, Status::Idea | Status::Considering)
                        && !records::item::reserved_elsewhere(i, &records::item::me(&path))),
                    "idea is no longer available"
                );
            }
            // Remove any unapproved ideas in this batch and compact remaining idea IDs
            // so dropped ideas don't leave gaps or linger in the Ideas page.
            let mut dropped_ids: Vec<String> = Vec::new();
            for id in &batch_ids {
                if approved_ids.iter().any(|a| a == id) {
                    continue;
                }
                if let Some((item_path, _)) = items.iter().find(|(_, i)| {
                    i.id == *id && matches!(i.status, Status::Idea | Status::Considering)
                }) {
                    if item_path.exists() {
                        std::fs::remove_file(item_path)?;
                        dropped_ids.push(id.clone());
                    }
                }
            }
            dropped_ids.extend(records::item::purge_dropped_ideas(&path)?);
            let renames = records::item::compact_ideas(&path)?;
            if !dropped_ids.is_empty() || !renames.is_empty() {
                sync_item_renames(core, &name, &renames, &dropped_ids)?;
                let _ = crate::views::run(&path, false);
                foreman::run::commit(&path, "Owner: dismiss idea batch", &[".factory"])?;
            }
            let rename_map: std::collections::BTreeMap<String, String> =
                renames.into_iter().collect();
            let mut approval = p.clone();
            if let Some(o) = approval.as_object_mut() {
                o.remove("changes");
            }
            for orig_id in &approved_ids {
                let id = rename_map.get(orig_id).unwrap_or(orig_id);
                // An owner's "change this" note travels with the approval to the planner.
                let mut request = json!({"approval":approval});
                if let Some(note) = p["changes"][orig_id]
                    .as_str()
                    .filter(|n| !n.trim().is_empty())
                {
                    request["owner_changes"] = json!(note);
                }
                foreman::stage::enqueue_owner(core, &name, id, "plan", &request)?;
            }
        }
        "status" => {
            ensure!(
                matches!(answer, "approve" | "dismiss"),
                "approve the checked proposals or dismiss them"
            );
            if answer == "approve" {
                let all: Vec<foreman::status::Done> =
                    serde_json::from_value(payload["done"].clone())?;
                let chosen = p["approved"]
                    .as_array()
                    .context("choose proposals")?
                    .iter()
                    .map(|n| {
                        n.as_u64()
                            .and_then(|n| all.get(n as usize).cloned())
                            .context("proposal is not in this batch")
                    })
                    .collect::<Result<Vec<_>>>()?;
                foreman::status::approve(core, &name, &path, &chosen)?;
            }
        }
        "publication" => {
            ensure!(
                answer == "retry",
                "choose retry after inspecting the host error"
            );
            let version = payload["version"].as_str().context("version missing")?;
            core.store()?.db.execute("UPDATE publication SET status='queued',attempts=0,last_try=NULL WHERE project=?1 AND version=?2",params![name,version])?;
        }
        "release" => {
            ensure!(
                matches!(answer, "approve" | "hold"),
                "choose approve or hold"
            );
            if answer == "hold" {
                return Ok(json!(true));
            }
            let version = p["version"]
                .as_str()
                .or_else(|| payload["version"].as_str())
                .context("release version required")?;
            foreman::release::approve(core, &name, &payload, item.as_deref(), version)?;
        }
        "stalled" => {
            ensure!(
                matches!(answer, "retry" | "stop" | "dismiss"),
                "choose retry, stop or dismiss"
            );
            if let Some(run_id) = payload["run"].as_i64() {
                if answer == "stop" {
                    let pid: Option<u32> = core
                        .store()?
                        .db
                        .query_row("SELECT pid FROM run WHERE id=?1", [run_id], |r| r.get(0))
                        .optional()?
                        .flatten();
                    if let Some(pid) = pid {
                        foreman::recovery::stop(pid, None);
                    }
                    core.change(run_id, "cancelled", "stopped stalled run by owner")?;
                    core.notify();
                } else if answer == "retry" {
                    foreman::owner::restart_or_start_run(
                        core,
                        run_id,
                        "Retrying stalled run",
                        "retrying stalled run by owner",
                        None,
                        true,
                    )?;
                }
            }
        }
        "conflict" => {
            ensure!(
                matches!(answer, "rebase_retry" | "park" | "dismiss"),
                "choose rebase_retry, park or dismiss"
            );
            if let Some(run_id) = payload["run"].as_i64() {
                if answer == "rebase_retry" {
                    let target = payload["target"].as_str().unwrap_or("main");
                    let files = payload["files"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    let note = if files.is_empty() {
                        format!("Rebase onto `{target}`, resolve all merge conflicts cleanly, re-run checks, and finish.")
                    } else {
                        format!("Rebase onto `{target}`, resolve merge conflicts in: {files}. Re-run checks and finish.")
                    };
                    foreman::owner::restart_or_start_run(
                        core,
                        run_id,
                        &note,
                        "rebasing & resolving conflict",
                        Some(&note),
                        false,
                    )?;
                } else if answer == "park" {
                    core.change(run_id, "cancelled", "conflict parked by owner")?;
                    core.notify();
                }
            }
        }
        "circuit_breaker" => {
            ensure!(
                matches!(answer, "resume" | "dismiss"),
                "choose resume or dismiss"
            );
            if answer == "resume" {
                core.store()?.db.execute(
                    "UPDATE project SET paused=0,paused_until=NULL WHERE name=?1",
                    [&name],
                )?;
                core.notify();
            }
        }
        "budget_cap" => {
            ensure!(
                matches!(answer, "clear_cap" | "dismiss"),
                "choose clear_cap or dismiss"
            );
            if answer == "clear_cap" {
                let lock = core.repo_lock("@machine")?;
                let _g = lock
                    .lock()
                    .map_err(|_| anyhow::anyhow!("machine config lock"))?;
                let mut cfg = MachineConfig::load(&core.home)?;
                cfg.limits.daily_spend_cap_usd = None;
                cfg.save(&core.home)?;
                core.notify();
            }
        }
        _ => anyhow::bail!("unsupported answer kind {kind}"),
    }
    if answer == "park" || (kind == "failed" && answer == "take") {
        let id = item.as_deref().context("item required")?;
        if answer == "take" {
            foreman::owner::take(core, &name, id, step, true)?;
        } else if id.starts_with('@') {
            // A board-wide stage (research, prioritise) has no item to park: parking drops its run.
            if let Some(run) = payload["run"].as_i64() {
                core.change(run, "cancelled", "owner parked")?;
            }
        } else {
            let reason = diagnosis
                .as_ref()
                .filter(|(cause, _)| matches!(cause, foreman::stage::Cause::Environment))
                .map(|(_, explanation)| explanation.clone())
                .or_else(|| p["note"].as_str().map(String::from))
                .unwrap_or_else(|| "parked by owner".into());
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&path)?;
            records::item::move_item(&path, id, Status::Parked, Some(reason))?;
            foreman::run::commit(&path, &format!("Park {id}"), &[".factory"])?;
        }
    }
    if kind == "failed" {
        foreman::owner::cancel_queued_diagnoses(core, &name, item.as_deref())?;
    }
    let saved = if kind == "irreversible" && answer == "approve" && payload["findings"].is_array() {
        json!({"approved":payload["findings"].as_array().unwrap().iter().filter_map(|f|f["fingerprint"].as_str()).collect::<Vec<_>>()} ).to_string()
    } else {
        answer.to_string()
    };
    if kind == "ideas" {
        foreman::ideas::reconcile(core)?;
    } else {
        core.store()?.db.execute(
            "UPDATE needs_you SET answer=?2,answered_at=?3 WHERE id=?1",
            params![id, saved, now()],
        )?;
    }
    if let Some(run_id) = payload["run"].as_i64() {
        let status: String =
            core.store()?
                .db
                .query_row("SELECT status FROM run WHERE id=?1", [run_id], |r| r.get(0))?;
        if status == "waiting_owner" && answer == "park" {
            core.change(run_id, "cancelled", "owner parked")?;
        } else if status == "waiting_owner"
            && payload["report"]
                .as_str()
                .is_some_and(|s| s.starts_with("Host operation failed"))
        {
            // Approving a host error retries the host step: its PR may already have merged.
            core.store()?.db.execute("UPDATE run SET host_state=json_remove(json_set(host_state,'$.errors',0),'$.last_check') WHERE id=?1",[run_id])?;
            core.change(run_id, "passed", "owner retried the host operation")?;
            core.change(run_id, "merging", "owner retried the host operation")?;
            core.notify();
        } else if status == "waiting_owner" {
            core.change(run_id, "passed", "owner approved")?;
            let core = core.clone();
            std::thread::spawn(move || {
                if let Err(e) = foreman::merge::merge(&core, run_id) {
                    let _ = foreman::run::fail(&core, run_id, &e.to_string(), 3);
                }
                core.notify();
            });
        } else if kind == "failed" && answer == "retry" {
            let agent: Option<String> =
                core.store()?
                    .db
                    .query_row("SELECT agent FROM run WHERE id=?1", [run_id], |r| r.get(0))?;
            ensure!(
                agent.as_deref() != Some("owner"),
                "resubmit the owner branch to verify it again"
            );
            let retry_note = p["note"]
                .as_str()
                .filter(|note| !note.trim().is_empty())
                .or_else(|| {
                    diagnosis
                        .as_ref()
                        .filter(|(cause, _)| matches!(cause, foreman::stage::Cause::Step))
                        .map(|(_, explanation)| explanation.as_str())
                });
            foreman::owner::restart_or_start_run(
                core,
                run_id,
                retry_note.unwrap_or(answer),
                retry_note.unwrap_or("owner requested retry"),
                retry_note,
                true,
            )?;
            if p["escalate"] == true {
                // The owner sends this step to the frontier: the plan route, started as an owner action (§7.9).
                let file = core.home.join("requests").join(format!("{run_id}.json"));
                let mut request: Value = std::fs::read_to_string(&file)
                    .ok()
                    .and_then(|text| serde_json::from_str(&text).ok())
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                request["route"] = json!("plan");
                records::write_atomic(&file, &request.to_string())?;
                core.store()?.owner_start(run_id)?;
            }
        }
    }
    core.store()?.event(Some(&name), "answer", answer)?;
    if let Some(note) = p["note"].as_str().filter(|s| !s.trim().is_empty()) {
        core.store()?.event(
            Some(&name),
            "owner_decision_note",
            &json!({"question":id,"kind":kind,"note":note}).to_string(),
        )?;
    }
    core.notify();
    Ok(json!(true))
}

/// File the bug item a diagnosis asks for, on main, ready to build.
fn file_bug(core: &Foreman, name: &str, repo: &Path, explanation: &str) -> Result<String> {
    let first = explanation.lines().next().unwrap_or("").trim();
    let title: String = first.chars().take(120).collect();
    let title = if title.is_empty() {
        "Bug found while building".to_string()
    } else {
        title
    };
    let lock = core.repo_lock(name)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    foreman::owner::clean_main(repo)?;
    let id = records::item::new(repo, title.clone(), Kind::Plan, "owner".into())?;
    let (path, mut item) = records::item::load(repo)?
        .into_iter()
        .find(|(_, i)| i.id == id)
        .context("new bug item missing")?;
    item.bug = true;
    item.done_when = vec!["The diagnosed bug is fixed and standard checks pass".into()];
    item.steps = vec![Step {
        n: 1,
        title: "Fix the diagnosed bug".into(),
        effort: Effort::S,
        status: Status::Planned,
        irreversible: None,
        owner: false,
    }];
    item.validate()?;
    records::write_atomic(
        &path,
        &item.render(&format!(
            "Filed from a failed run diagnosis.\n\n{explanation}\n"
        ))?,
    )?;
    crate::views::run(repo, false)?;
    foreman::run::commit(repo, &format!("File bug {id}"), &[".factory"])?;
    Ok(id)
}

/// Offline record editing remains available for unregistered repositories only.
pub fn managed_project(repo: &Path) -> Result<Option<String>> {
    let machine = MachineConfig::load(&config::home()?)?;
    let canonical = repo.canonicalize()?;
    Ok(machine
        .projects
        .into_iter()
        .find(|(_, p)| p.path.canonicalize().ok().as_ref() == Some(&canonical))
        .map(|(name, _)| name))
}

pub(crate) fn decode_secret_ref_info(reference: &str) -> Result<(String, String)> {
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
    let endpoint = custom_endpoint(&url)?;
    let model = account
        .strip_prefix("v2/")
        .and_then(|value| value.split_once('/'))
        .or_else(|| account.split_once('-'))
        .map(|(_, model)| model)
        .unwrap_or("")
        .to_string();
    Ok((endpoint, model))
}

fn decode_secret_ref_endpoint(reference: &str) -> Result<String> {
    decode_secret_ref_info(reference).map(|(url, _)| url)
}

fn normalize_endpoint_key(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/chat/completions")
        .or_else(|| trimmed.strip_suffix("/models"))
        .unwrap_or(trimmed)
        .trim_end_matches('/')
        .to_string()
}

fn models_endpoint_url(chat_or_base: &str) -> Result<String> {
    let base = normalize_endpoint_key(chat_or_base);
    let mut url = url::Url::parse(&base).context("invalid endpoint URL")?;
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let is_loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]");
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && is_loopback);
    ensure!(
        scheme_ok && url.host().is_some(),
        "endpoint must be HTTPS (or http://localhost / 127.0.0.1 for local servers)"
    );
    let path = url.path().trim_end_matches('/');
    let next_path = if path.is_empty() {
        "/v1/models".to_string()
    } else if path.ends_with("/models") {
        path.to_string()
    } else {
        format!("{path}/models")
    };
    url.set_path(&next_path);
    Ok(url.to_string())
}

fn parse_models_response(body: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let collect_arr = |arr: &[Value], out: &mut Vec<String>| {
        for item in arr {
            if let Some(s) = item.as_str() {
                let t = s.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            } else if let Some(s) = item["id"].as_str().or_else(|| item["name"].as_str()) {
                let t = s.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            }
        }
    };
    if let Some(arr) = val["data"].as_array() {
        collect_arr(arr, &mut out);
    } else if let Some(arr) = val["models"].as_array() {
        collect_arr(arr, &mut out);
    } else if let Some(arr) = val.as_array() {
        collect_arr(arr, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

fn fetch_endpoint_models(models_url: &str, api_key: &str) -> Result<Vec<String>> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let cfg_path = std::env::temp_dir().join(format!(
        "holt-models-{}-{}.cfg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let mut f = std::fs::File::create(&cfg_path)?;
    std::fs::set_permissions(&cfg_path, std::fs::Permissions::from_mode(0o600))?;
    if !api_key.is_empty() && api_key != "local-no-key" {
        writeln!(f, "header = \"Authorization: Bearer {api_key}\"")?;
    }
    writeln!(f, "header = \"Accept: application/json\"")?;
    drop(f);
    let output = std::process::Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            "10",
            "-w",
            "\n__HOLT_HTTP_STATUS__:%{http_code}",
            "--config",
            cfg_path.to_str().context("curl config path")?,
            models_url,
        ])
        .output();
    let _ = std::fs::remove_file(&cfg_path);
    let out = output.context("failed to run curl for model discovery")?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (body, status_str) = stdout
        .rsplit_once("\n__HOLT_HTTP_STATUS__:")
        .unwrap_or((stdout.as_ref(), "0"));
    let status: u16 = status_str.trim().parse().unwrap_or(0);
    if status >= 400 || (!out.status.success() && status == 0) {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = if !body.trim().is_empty() {
            body.trim().chars().take(240).collect::<String>()
        } else {
            stderr.trim().chars().take(240).collect::<String>()
        };
        anyhow::bail!("Could not fetch models from {models_url} (HTTP {status}): {detail}");
    }
    Ok(parse_models_response(body.trim()))
}

fn custom_endpoint(input: &str) -> Result<String> {
    let mut url = url::Url::parse(input.trim()).context("invalid base URL")?;
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let is_loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]");
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && is_loopback);
    ensure!(
        scheme_ok
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "base URL must be a credential-free HTTPS URL (or http://localhost / 127.0.0.1 for local servers)"
    );
    let path = url.path().trim_end_matches('/');
    if !path.ends_with("/chat/completions") {
        let path = if path.is_empty() {
            "/v1/chat/completions".to_string()
        } else {
            format!("{path}/chat/completions")
        };
        url.set_path(&path);
    }
    Ok(url.to_string())
}

fn decode_base64_simple(input: &str) -> Result<Vec<u8>> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let val = |b: u8| -> Result<u8> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => anyhow::bail!("invalid base64 character"),
        }
    };
    let mut out = Vec::with_capacity(cleaned.len() * 3 / 4);
    let mut i = 0;
    while i + 4 <= cleaned.len() {
        let a = val(cleaned[i])?;
        let b = val(cleaned[i + 1])?;
        out.push((a << 2) | (b >> 4));
        if cleaned[i + 2] != b'=' {
            let c = val(cleaned[i + 2])?;
            out.push((b << 4) | (c >> 2));
            if cleaned[i + 3] != b'=' {
                let d = val(cleaned[i + 3])?;
                out.push((c << 6) | d);
            }
        }
        i += 4;
    }
    Ok(out)
}

fn sync_item_renames(
    core: &Foreman,
    project: &str,
    renames: &[(String, String)],
    dropped_ids: &[String],
) -> Result<()> {
    let store = core.store()?;
    let now = crate::state::now();
    let dropped_set: std::collections::BTreeSet<&str> =
        dropped_ids.iter().map(String::as_str).collect();
    let rename_map: std::collections::BTreeMap<&str, &str> = renames
        .iter()
        .map(|(o, n)| (o.as_str(), n.as_str()))
        .collect();

    for id in dropped_ids {
        store.db.execute(
            "UPDATE needs_you SET answered_at=?3, answer='dropped' WHERE project=?1 AND item=?2 AND answered_at IS NULL",
            params![project, id, now],
        )?;
    }

    // Update open `ideas` batches so dropped IDs disappear and renamed IDs stay accurate.
    let mut open_ideas = Vec::new();
    {
        let mut q = store.db.prepare(
            "SELECT id, payload FROM needs_you WHERE project=?1 AND kind='ideas' AND answered_at IS NULL",
        )?;
        let rows = q.query_map([project], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows {
            open_ideas.push(row?);
        }
    }
    for (need_id, payload_str) in open_ideas {
        let Ok(mut payload) = serde_json::from_str::<Value>(&payload_str) else {
            continue;
        };
        let mut changed = false;
        let mut remaining_count = 0usize;
        if let Some(arr) = payload.get_mut("items").and_then(Value::as_array_mut) {
            let mut next = Vec::with_capacity(arr.len());
            for v in arr.iter() {
                if let Some(s) = v.as_str() {
                    if dropped_set.contains(s) {
                        changed = true;
                        continue;
                    }
                    if let Some(new_id) = rename_map.get(s) {
                        changed = true;
                        next.push(json!(new_id));
                    } else {
                        next.push(v.clone());
                    }
                }
            }
            remaining_count = next.len();
            *arr = next;
        }
        if let Some(arr) = payload.get_mut("ideas").and_then(Value::as_array_mut) {
            let mut next = Vec::with_capacity(arr.len());
            for v in arr.iter() {
                let mut item = v.clone();
                if let Some(s) = item.get("id").and_then(Value::as_str).map(String::from) {
                    if dropped_set.contains(s.as_str()) {
                        changed = true;
                        continue;
                    }
                    if let Some(new_id) = rename_map.get(s.as_str()) {
                        changed = true;
                        if let Some(obj) = item.as_object_mut() {
                            obj.insert("id".into(), json!(new_id));
                        }
                    }
                }
                next.push(item);
            }
            remaining_count = remaining_count.max(next.len());
            *arr = next;
        }
        if changed {
            if remaining_count == 0 {
                store.db.execute(
                    "UPDATE needs_you SET payload=?2, answered_at=?3, answer='dismiss' WHERE id=?1",
                    params![need_id, payload.to_string(), now],
                )?;
            } else {
                store.db.execute(
                    "UPDATE needs_you SET payload=?2 WHERE id=?1",
                    params![need_id, payload.to_string()],
                )?;
            }
        }
    }

    for (old_id, new_id) in renames {
        store.db.execute(
            "UPDATE needs_you SET item=?3 WHERE project=?1 AND item=?2 AND answered_at IS NULL",
            params![project, old_id, new_id],
        )?;
        store.db.execute(
            "UPDATE run SET item=?3 WHERE project=?1 AND item=?2",
            params![project, old_id, new_id],
        )?;
    }
    Ok(())
}

fn assistant_threads_path(home: &Path) -> PathBuf {
    home.join("assistant_threads.json")
}

const MAX_ASSISTANT_THREADS: usize = 60;
const MAX_MESSAGES_PER_THREAD: usize = 120;
const MAX_PREVIEW_HTML_BYTES: usize = 24_000;
const MAX_PREVIEW_MESSAGES_WITH_HTML: usize = 6;

static ASSISTANT_THREAD_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_assistant_thread_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = ASSISTANT_THREAD_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("chat-{ms}-{seq}")
}

fn sanitize_project_tag(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(64)
        .collect()
}

fn prune_thread_messages(messages: &mut Vec<Value>) {
    if messages.len() > MAX_MESSAGES_PER_THREAD {
        let drain = messages.len() - MAX_MESSAGES_PER_THREAD;
        messages.drain(0..drain);
    }
    let mut seen_preview_msgs = 0usize;
    for msg in messages.iter_mut().rev() {
        if let Some(arr) = msg.get_mut("design_previews").and_then(Value::as_array_mut) {
            if arr.is_empty() {
                continue;
            }
            seen_preview_msgs += 1;
            for opt in arr.iter_mut() {
                if let Some(obj) = opt.as_object_mut() {
                    if seen_preview_msgs > MAX_PREVIEW_MESSAGES_WITH_HTML {
                        obj.remove("html");
                    } else if let Some(html) = obj.get("html").and_then(Value::as_str) {
                        if html.len() > MAX_PREVIEW_HTML_BYTES {
                            let clipped: String =
                                html.chars().take(MAX_PREVIEW_HTML_BYTES).collect();
                            obj.insert("html".into(), json!(clipped));
                        }
                    }
                }
            }
        }
    }
}

fn prune_assistant_threads(threads: &mut Vec<Value>) {
    if threads.len() <= MAX_ASSISTANT_THREADS {
        return;
    }
    while threads.len() > MAX_ASSISTANT_THREADS {
        if let Some(empty_idx) = threads.iter().rposition(|t| {
            t["messages"]
                .as_array()
                .map(|a| a.is_empty())
                .unwrap_or(true)
        }) {
            threads.remove(empty_idx);
        } else {
            threads.pop();
        }
    }
}

fn append_assistant_reply(
    core: &Foreman,
    thread_id: &str,
    mut reply_msg: Value,
) -> Result<(Vec<Value>, Value, Vec<Value>)> {
    let lock = core.repo_lock("@assistant")?;
    let _g = lock.lock().map_err(|_| anyhow::anyhow!("assistant lock"))?;
    let mut threads = load_assistant_threads(&core.home);
    let idx = threads
        .iter()
        .position(|t| t["id"].as_str() == Some(thread_id))
        .unwrap_or(0);
    let mut messages = threads[idx]["messages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let next_id = messages
        .iter()
        .filter_map(|m| m["id"].as_u64())
        .max()
        .unwrap_or(0)
        + 1;
    if let Some(obj) = reply_msg.as_object_mut() {
        obj.insert("id".into(), json!(next_id));
    }
    messages.push(reply_msg.clone());
    prune_thread_messages(&mut messages);
    if let Some(obj) = threads[idx].as_object_mut() {
        obj.insert("updated_at".into(), json!(crate::state::now()));
        obj.insert("messages".into(), json!(messages));
    }
    prune_assistant_threads(&mut threads);
    save_assistant_threads(&core.home, &threads)?;
    let summaries = summarize_assistant_threads(&mut threads);
    Ok((summaries, reply_msg, messages))
}

fn new_empty_assistant_thread() -> Value {
    json!({
        "id": next_assistant_thread_id(),
        "title": "New conversation",
        "project": "",
        "updated_at": crate::state::now(),
        "messages": [],
    })
}

fn load_assistant_threads(home: &Path) -> Vec<Value> {
    let path = assistant_threads_path(home);
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(mut list) = serde_json::from_str::<Vec<Value>>(&text) {
            if !list.is_empty() {
                return list;
            }
            list.push(new_empty_assistant_thread());
            return list;
        }
    }
    // Migrate legacy single-thread assistant.json seamlessly if present.
    let legacy = home.join("assistant.json");
    if let Ok(text) = std::fs::read_to_string(&legacy) {
        if let Ok(msgs) = serde_json::from_str::<Vec<Value>>(&text) {
            if !msgs.is_empty() {
                let title = msgs
                    .iter()
                    .find(|m| m["role"].as_str() == Some("owner"))
                    .and_then(|m| m["text"].as_str())
                    .map(|s| s.chars().take(44).collect::<String>())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Previous chat".into());
                let threads = vec![json!({
                    "id": "chat-legacy",
                    "title": title,
                    "updated_at": crate::state::now(),
                    "messages": msgs,
                })];
                let _ = save_assistant_threads(home, &threads);
                return threads;
            }
        }
    }
    vec![new_empty_assistant_thread()]
}

fn save_assistant_threads(home: &Path, threads: &[Value]) -> Result<()> {
    let path = assistant_threads_path(home);
    records::write_atomic(&path, &serde_json::to_string_pretty(threads)?)?;
    #[cfg(unix)]
    {
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn summarize_assistant_threads(threads: &mut [Value]) -> Vec<Value> {
    threads
        .iter()
        .map(|t| {
            json!({
                "id": t["id"].as_str().unwrap_or(""),
                "title": t["title"].as_str().unwrap_or("New conversation"),
                "project": t["project"].as_str().unwrap_or(""),
                "updated_at": t["updated_at"].as_str().unwrap_or(""),
                "count": t["messages"].as_array().map(|a| a.len()).unwrap_or(0),
            })
        })
        .collect()
}

fn assistant_context_snapshot(core: &Foreman, active_project: Option<&str>) -> Value {
    let cfg = MachineConfig::load(&core.home).unwrap_or_default();
    let mut projects_summary = Vec::new();
    let mut active_runs_summary = Vec::new();
    let mut open_needs_summary = Vec::new();
    if let Ok(store) = core.store() {
        let all_runs = store.runs(false).unwrap_or_default();
        for r in all_runs
            .iter()
            .filter(|r| {
                matches!(
                    r.status.as_str(),
                    "queued"
                        | "starting"
                        | "running"
                        | "checking"
                        | "merging"
                        | "waiting_review"
                        | "failed"
                        | "needs_owner"
                )
            })
            .take(25)
        {
            let recent_events: Vec<String> = if matches!(
                r.status.as_str(),
                "failed" | "needs_owner" | "waiting_review"
            ) {
                store
                    .db
                    .prepare("SELECT kind, detail FROM event WHERE run=?1 ORDER BY id DESC LIMIT 5")
                    .ok()
                    .and_then(|mut q| {
                        q.query_map([r.id], |row| {
                            Ok(format!(
                                "{}: {}",
                                row.get::<_, String>(0)?,
                                row.get::<_, Option<String>>(1)?.unwrap_or_default()
                            ))
                        })
                        .ok()
                        .map(|rows| {
                            rows.flatten()
                                .map(|s| s.chars().take(240).collect())
                                .collect()
                        })
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            active_runs_summary.push(json!({
                "id": r.id,
                "project": r.project,
                "item": r.item,
                "step": r.step,
                "stage": r.stage,
                "status": r.status,
                "agent": r.agent,
                "branch": r.branch,
                "tries": r.tries,
                "summary": r.summary.as_deref().map(|s| s.chars().take(240).collect::<String>()),
                "recent_events": recent_events,
            }));
        }
        if let Ok(mut q) = store.db.prepare(
            "SELECT id,project,kind,item,step,payload FROM needs_you WHERE answered_at IS NULL ORDER BY id LIMIT 20",
        ) {
            if let Ok(rows) = q.query_map([], |r| {
                let raw_payload: String = r.get(5)?;
                let payload_val: Value =
                    serde_json::from_str(&raw_payload).unwrap_or(Value::Null);
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "project": r.get::<_, String>(1)?,
                    "kind": r.get::<_, String>(2)?,
                    "item": r.get::<_, Option<String>>(3)?,
                    "step": r.get::<_, Option<u32>>(4)?,
                    "payload": payload_val,
                }))
            }) {
                for row in rows.flatten() {
                    open_needs_summary.push(row);
                }
            }
        }
        for (name, proj) in &cfg.projects {
            let p_path = PathBuf::from(&proj.path);
            let is_active = active_project == Some(name.as_str());
            let paused: bool = store
                .db
                .query_row("SELECT paused FROM project WHERE name=?1", [name], |r| {
                    r.get::<_, i64>(0).map(|v| v != 0)
                })
                .unwrap_or(false);
            let items: Vec<Value> = if is_active {
                records::item::load(&p_path)
                    .unwrap_or_default()
                    .into_iter()
                    .take(30)
                    .map(|(_, i)| {
                        json!({
                            "id": i.id,
                            "title": i.title,
                            "status": i.status.as_str(),
                            "steps": i.steps.len(),
                        })
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let item_count = if is_active {
                items.len()
            } else {
                records::item::load(&p_path).map(|v| v.len()).unwrap_or(0)
            };
            let pcfg = config::ProjectConfig::load(&p_path).ok();
            let routes = pcfg
                .as_ref()
                .map(|pc| {
                    let map: serde_json::Map<String, Value> = pc
                        .route
                        .iter()
                        .filter_map(|(k, v)| match v {
                            config::AgentRoute::Agents(list) => Some((k.clone(), json!(list))),
                            _ => None,
                        })
                        .collect();
                    Value::Object(map)
                })
                .unwrap_or(json!({}));
            let workflow = pcfg.as_ref().map(|pc| {
                json!({
                    "profile": pc.workflow.profile,
                    "default_recipe": pc.workflow.default_recipe,
                    "review_failure_policy": pc.workflow.review_failure_policy,
                    "target_branch": config::target_branch(&p_path),
                })
            });
            let mut proj_json = json!({
                "name": name,
                "path": proj.path,
                "paused": paused,
                "is_active": is_active,
                "item_count": item_count,
                "items": items,
                "routes": routes,
                "workflow": workflow,
            });
            if is_active {
                if let Some(obj) = proj_json.as_object_mut() {
                    if let Ok(d) = std::fs::read_to_string(p_path.join(".factory/direction.md")) {
                        obj.insert("direction_excerpt".into(), json!(head(&d, 2500)));
                    }
                    if let Ok(b) = std::fs::read_to_string(p_path.join(".factory/brief.md")) {
                        obj.insert("brief_excerpt".into(), json!(head(&b, 1800)));
                    }
                    if let Ok(m) = std::fs::read_to_string(p_path.join(".factory/memory.md")) {
                        obj.insert("memory_excerpt".into(), json!(head(&m, 1200)));
                    }
                }
            }
            projects_summary.push(proj_json);
        }
    }
    let agents_summary: serde_json::Map<String, Value> = cfg
        .agents
        .iter()
        .map(|(name, a)| {
            (
                name.clone(),
                json!({
                    "adapter": a.adapter,
                    "enabled": a.enabled,
                    "is_api": a.secret_ref.is_some(),
                    "models": a.models,
                    "vision": a.vision,
                    "reasoning_effort": a.reasoning_effort,
                    "context_window": a.context_window,
                    "max_output_tokens": a.max_output_tokens,
                    "max_turns": a.max_turns,
                    "model_overrides": a.model_overrides,
                    "hide_from_stages": a.hide_from_stages,
                }),
            )
        })
        .collect();
    let accounts_summary: serde_json::Map<String, Value> = cfg
        .accounts
        .iter()
        .map(|(name, a)| {
            (
                name.clone(),
                json!({
                    "reserve": a.reserve,
                    "monthly_cap_usd": a.monthly_cap_usd,
                    "windows": a.windows,
                }),
            )
        })
        .collect();
    json!({
        "active_project": active_project,
        "autonomy": cfg.autonomy,
        "limits": cfg.limits,
        "image_gen": {
            "provider": cfg.image_gen.provider,
            "agent": cfg.image_gen.agent,
            "base_url": cfg.image_gen.base_url,
            "model": cfg.image_gen.model,
            "size": cfg.image_gen.size,
        },
        "voice": {
            "enabled": cfg.voice.enabled,
            "agent": cfg.voice.agent,
            "base_url": cfg.voice.base_url,
            "model": cfg.voice.model,
            "language": cfg.voice.language,
        },
        "appearance": cfg.appearance,
        "safety": cfg.safety,
        "notifications": cfg.notifications,
        "agents": agents_summary,
        "accounts": accounts_summary,
        "projects": projects_summary,
        "active_runs": active_runs_summary,
        "open_needs": open_needs_summary,
    })
}

fn assistant_system_prompt(snapshot: &Value, chat_mode: &str) -> String {
    let mode_guidance = match chat_mode {
        "direct" => "ACTIVE MODE: **Direct Edit (Coding Harness)**.\n\
         - When the user asks to edit code, fix a bug, redesign UI, or add a tweak in the active project, emit `{\"type\":\"quick_edit\",\"project\":\"<active_project>\",\"prompt\":\"Detailed exact implementation instructions\"}` so Holt executes a fast-lane build directly and refreshes Live Preview.\n\
         - When the user asks to *see design options/mockups/previews first* before changing code, emit `{\"type\":\"preview_design\",\"project\":\"<active_project>\",\"prompt\":\"Exact visual direction to mock up\",\"count\":3}` INSTEAD of editing code!\n\
         - For huge multi-feature roadmaps, you may use `create_and_build` or `revamp_app`.\n",
        "factory" => "ACTIVE MODE: **Factory Plan (Multi-Stage Autonomous Build)**.\n\
         - Break feature requests into structured Factory items using `create_and_build` (or `revamp_app` for full redesigns) so Holt's planner, parallel builders, tests, and reviewer run the full pipeline.\n\
         - If the user asks to preview visual designs first, emit `{\"type\":\"preview_design\",\"project\":\"<active_project>\",\"prompt\":\"...\",\"count\":3}`.\n",
        _ => "ACTIVE MODE: **Global Control (All Projects)**.\n\
         - Control any project, model, limit, route, dev server, or UI setting directly via `actions` / `ui_actions`.\n\
         - You can also emit `quick_edit`, `preview_design`, or `create_and_build` by specifying `\"project\":\"<name>\"`.\n",
    };
    format!(
        "You are Holt Chat, the unified AI coding harness and cross-project control center built into Holt Software Factory.\n\
         You have FULL guarded control over every project, file build, design preview, model, gateway, limit, media API, routing chain, dev server, and UI view in Holt.\n\
         {mode_guidance}\
         When the owner asks you to inspect, edit, preview designs, change settings, enable/disable models, start/stop/retry runs, create/drop items, or navigate — DO IT directly via `actions` / `ui_actions` instead of telling them to click buttons.\n\
         CRITICAL — NATURAL PROJECT DISCOVERY & CREATION WORKFLOW:\n\
         - When the user mentions a new app idea (e.g., \"I want to build a 2027 planner notebook\") WITHOUT explicitly saying \"create it now\" or giving a full spec, **DO NOT** call `create_project` yet!\n\
         - Instead, respond like a sharp, helpful design & engineering partner: briefly reflect their idea, ask **2–4 crisp clarifying questions** (visual aesthetic/vibe, core views/features, local-first vs backend, preferred routing/overnight mode), and offer to generate **3 clickable UI design previews** (`preview_design`) first so they can see & pick the look before creating anything.\n\
         - If they ask for UI inspirations or design mockups first, call `{{\"type\":\"preview_design\",\"prompt\":\"...\",\"count\":3}}` (works even before a project exists!).\n\
         - Call `create_project` ONLY once you have their direction/confirmation (or an explicit \"create project X now\" command). Always pass rich `pitch`, `ui_style`, `must_haves`, and their requested `kickoff_model`/`ui_build_model`/`build_model`, with `\"interactive\":true` so Kickoff lets them review features — and NEVER silently start building behind their back without telling them what was created.\n\
         - For simple questions (\"how does X work?\", \"what's running?\", \"give me ideas\"), answer concisely with `\"actions\":[]` — no unnecessary actions.\n\
         CRITICAL — MEMORY, DESIGN PREVIEWS & ACTION HONESTY:\n\
         - Read the `Recent Thread Memory` section at the bottom of this system prompt to remember every design preview name, palette, and executed action even if the user switched models. NEVER echo `[Design Previews ...]` or `[Actions executed ...]` tags in your reply.\n\
         - When the user asks to regenerate, refine, or tweak ONE specific named preview (e.g. \"regenerate Kite\" or \"make Kite darker\"), emit `{{\"type\":\"preview_design\",\"base_option_name\":\"Kite\",\"count\":1,\"prompt\":\"Exact changes or regeneration instructions for Kite\"}}` — NEVER regenerate 3 unrelated designs unless the user explicitly asks for 3 new ones!\n\
         - NEVER write \"firing now\", \"generating now\", or \"starting now\" unless you include the corresponding action object in `actions` in THIS EXACT JSON response. Actions run synchronously right now — if `actions` is `[]`, NOTHING runs.\n\
         NEVER invent API keys or ask to print secrets.\n\
         Respond ONLY with a valid JSON object (no surrounding prose):\n\
         {{\"reply\":\"Concise GitHub-flavored Markdown reply\",\"actions\":[...],\"ui_actions\":[...]}}\n\n\
         Available `actions` objects (include `\"project\":\"<name>\"` when targeting a specific project; defaults to active_project):\n\
         - {{\"type\":\"quick_edit\",\"project\":\"name\",\"prompt\":\"Detailed exact code/UI edit instructions\"}} — fast-lane direct edit & live preview refresh\n\
         - {{\"type\":\"preview_design\",\"project\":\"name\",\"prompt\":\"What to visually design/redesign\",\"count\":3,\"base_option_name\":\"optional existing preview name to regenerate/tweak just that 1 option\"}} — generate interactive HTML/CSS design mockups inline BEFORE touching repo code\n\
         - {{\"type\":\"set_limit\",\"max_parallel_runs\":8,\"run_max_tokens\":0,\"run_timeout_seconds\":3600,\"verify_tries\":4,\"daily_spend_cap_usd\":null,\"circuit_breaker_failures\":3,\"auto_escalate\":true,\"overnight_auto_heal\":true,\"overnight_max_waves\":2,\"ask_frontier_max_calls\":1,\"ask_frontier_agent\":\"auto\"}}\n\
         - {{\"type\":\"unlock_all_limits\"}}\n\
         - {{\"type\":\"set_autonomy\",\"autonomy\":\"split|full\"}}\n\
         - {{\"type\":\"set_safety\",\"block_destructive_commands\":true,\"sandbox_workers\":false,\"extra_blocked_patterns\":[]}}\n\
         - {{\"type\":\"set_notifications\",\"enabled\":true,\"on_needs_you\":true,\"on_stalled\":true,\"on_failed\":true,\"on_merged\":false,\"on_phase_complete\":true,\"quiet_start_hour\":22,\"quiet_end_hour\":8}}\n\
         - {{\"type\":\"toggle_model\",\"name\":\"agent_name\",\"enabled\":true}}\n\
         - {{\"type\":\"add_custom_model\",\"name\":\"my-endpoint\",\"base_url\":\"http://localhost:11434/v1\",\"model\":\"llama3:8b\",\"enabled_models\":[\"llama3:8b\"]}}\n\
         - {{\"type\":\"remove_custom_model\",\"name\":\"my-endpoint\"}}\n\
         - {{\"type\":\"update_model_settings\",\"name\":\"gateway_or_agent\",\"model_id\":\"optional_submodel\",\"vision\":true,\"reasoning_effort\":\"auto|none|low|medium|high|xhigh\",\"context_window\":128000,\"max_output_tokens\":64000,\"max_turns\":60}}\n\
         - {{\"type\":\"set_account_limits\",\"name\":\"account_name\",\"reserve\":0.0,\"monthly_cap_usd\":null,\"window_budget\":1000000000000}}\n\
         - {{\"type\":\"set_project_route\",\"project\":\"name\",\"stage\":\"kickoff|plan|ui_build|build|review|research\",\"chain\":[\"model1\",\"model2\"]}}\n\
         - {{\"type\":\"set_project_workflow\",\"project\":\"name\",\"profile\":\"auto|web|rust|node|python\",\"default_recipe\":\"fast|thorough|bug\",\"review_failure_policy\":\"retry_keep_code|retry_fresh\"}}\n\
         - {{\"type\":\"update_direction\",\"project\":\"name\",\"content\":\"Full markdown for .factory/direction.md\",\"approve\":true}}\n\
         - {{\"type\":\"update_brief\",\"project\":\"name\",\"content\":\"Full markdown for .factory/brief.md\"}}\n\
         - {{\"type\":\"set_voice_config\",\"enabled\":true,\"agent\":\"\",\"base_url\":\"https://api.openai.com/v1\",\"model\":\"whisper-1\",\"language\":\"\"}}\n\
         - {{\"type\":\"set_image_gen_config\",\"provider\":\"agy|api\",\"agent\":\"\",\"base_url\":\"\",\"model\":\"gpt-image-1\",\"size\":\"1024x1024\"}}\n\
         - {{\"type\":\"pause_project\",\"project\":\"name\"}} / {{\"type\":\"resume_project\",\"project\":\"name\"}}\n\
         - {{\"type\":\"create_project\",\"name\":\"slug\",\"path\":\"~/Documents/slug\",\"pitch\":\"Detailed app pitch\",\"ui_style\":\"Visual direction & tokens\",\"must_haves\":\"Key features\",\"kickoff_model\":\"\",\"ui_build_model\":\"\",\"build_model\":\"\",\"interactive\":true}}\n\
         - {{\"type\":\"remove_project\",\"project\":\"name\",\"delete_files\":false}}\n\
         - {{\"type\":\"add_idea\",\"project\":\"name\",\"title\":\"...\",\"body\":\"...\"}}\n\
         - {{\"type\":\"approve_idea\",\"project\":\"name\",\"id\":\"S-4\"}}\n\
         - {{\"type\":\"drop_item\",\"project\":\"name\",\"id\":\"S-4\"}}\n\
         - {{\"type\":\"delete_item\",\"project\":\"name\",\"id\":\"S-4\"}}\n\
         - {{\"type\":\"move_item\",\"project\":\"name\",\"id\":\"S-4\",\"status\":\"planned|built|parked|rejected\"}}\n\
         - {{\"type\":\"create_and_build\",\"project\":\"name\",\"title\":\"...\",\"body\":\"...\"}}\n\
         - {{\"type\":\"tweak_item\",\"project\":\"name\",\"id\":\"S-3\",\"note\":\"Exact change\"}}\n\
         - {{\"type\":\"complete_step\",\"project\":\"name\",\"item\":\"S-3\",\"step\":1}}\n\
         - {{\"type\":\"unblock_item\",\"project\":\"name\",\"item\":\"S-3\"}}\n\
         - {{\"type\":\"propose_wave\",\"project\":\"name\"}}\n\
         - {{\"type\":\"evolve_blueprint\",\"project\":\"name\",\"reason\":\"optional focus\"}} — update .factory/codebase-map.md, .factory/blueprint.md, .factory/ui-spec.md & .factory/direction.md to reflect the matured codebase\n\\
         - {{\"type\":\"redo_kickoff\",\"project\":\"name\",\"pitch\":\"Updated app pitch\"}}\n\
         - {{\"type\":\"start_run\",\"id\":12}} / {{\"type\":\"retry_run\",\"id\":12,\"note\":\"optional\"}} / {{\"type\":\"stop_run\",\"id\":12}} / {{\"type\":\"delete_run\",\"id\":12}}\n\
         - {{\"type\":\"get_run_log\",\"id\":12}} — inspect recent events, work log, and diff stat for troubleshooting a run\n\
         - {{\"type\":\"retry_need\",\"id\":5}} / {{\"type\":\"park_need\",\"id\":5}}\n\
         - {{\"type\":\"health_scan\"}} / {{\"type\":\"cleanup_health\"}} / {{\"type\":\"run_doctor\"}} / {{\"type\":\"check_update\"}} / {{\"type\":\"apply_update\"}}\n\
         - {{\"type\":\"set_target_branch\",\"project\":\"name\",\"branch\":\"feat/my-branch\"}} / {{\"type\":\"git_push\",\"project\":\"name\"}} / {{\"type\":\"create_pr\",\"project\":\"name\",\"title\":\"...\",\"body\":\"auto\"}}\n\
         - {{\"type\":\"start_dev_server\",\"project\":\"name\"}} / {{\"type\":\"stop_dev_server\",\"project\":\"name\"}} / {{\"type\":\"open_browser\",\"project\":\"name\"}}\n\
         - {{\"type\":\"deploy\",\"project\":\"name\",\"provider\":\"auto\",\"prod\":false}}\n\
         - {{\"type\":\"provision_db\",\"project\":\"name\",\"provider\":\"neon|supabase|postgres\"}}\n\
         - {{\"type\":\"run_command\",\"project\":\"name\",\"command\":\"npm test\",\"label\":\"Run tests\"}}\n\
         - {{\"type\":\"save_memory\",\"project\":\"name\",\"note\":\"Durable preference\"}}\n\n\
         Available `ui_actions` objects (applied immediately in the UI):\n\
         - {{\"type\":\"switch_view\",\"view\":\"assistant|factory|next|runs|usage|direction|workflow|models|routing|settings\"}}\n\
         - {{\"type\":\"switch_project\",\"project\":\"name\"}}\n\
         - {{\"type\":\"set_appearance\",\"preset\":\"temple|stone|umber|solid\",\"tone\":\"warm|cool\",\"panelBlur\":14,\"mainBlur\":8,\"tint\":62}}\n\
         - {{\"type\":\"open_modal\",\"modal\":\"configure-appearance|configure-voice|configure-image-gen|configure-safety|configure-budget|configure-notifications|open-doctor\"}}\n\n\
         Live Holt State Snapshot:\n{}",
        serde_json::to_string_pretty(snapshot).unwrap_or_else(|_| "{}".into())
    )
}

fn parse_assistant_response(raw: &str) -> Value {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if v.is_object() {
            return v;
        }
    }
    let stripped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim_end().strip_suffix("```").unwrap_or(s).trim())
        .unwrap_or(trimmed);
    if let Ok(v) = serde_json::from_str::<Value>(stripped) {
        if v.is_object() {
            return v;
        }
    }
    if let (Some(start), Some(end)) = (
        stripped.rfind("{\"reply\"").or_else(|| stripped.find('{')),
        stripped.rfind('}'),
    ) {
        if end > start {
            let slice = &stripped[start..=end];
            if let Ok(v) = serde_json::from_str::<Value>(slice) {
                if v.is_object() {
                    return v;
                }
            }
            for suffix in ["}", "]}", "\"}]}"] {
                let candidate = format!("{slice}{suffix}");
                if let Ok(v) = serde_json::from_str::<Value>(&candidate) {
                    if v.is_object() {
                        return v;
                    }
                }
            }
        }
    }
    json!({ "reply": trimmed, "actions": [], "ui_actions": [] })
}

struct LiveChatThinking {
    model: String,
    steps: Vec<String>,
    reasoning: String,
}

fn chat_think_store(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, LiveChatThinking>> {
    static STORE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, LiveChatThinking>>,
    > = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn chat_think_reset(thread_id: &str, model: &str, step: &str) {
    if thread_id.is_empty() {
        return;
    }
    if let Ok(mut map) = chat_think_store().lock() {
        map.insert(
            thread_id.to_string(),
            LiveChatThinking {
                model: model.to_string(),
                steps: vec![step.to_string()],
                reasoning: String::new(),
            },
        );
    }
}

fn chat_think_step(thread_id: &str, step: &str) {
    if thread_id.is_empty() {
        return;
    }
    if let Ok(mut map) = chat_think_store().lock() {
        if let Some(entry) = map.get_mut(thread_id) {
            if entry.steps.last().map(String::as_str) != Some(step) {
                entry.steps.push(step.to_string());
                if entry.steps.len() > 24 {
                    entry.steps.remove(0);
                }
            }
        }
    }
}

fn chat_think_delta(thread_id: &str, delta: &str) {
    if thread_id.is_empty() || delta.is_empty() {
        return;
    }
    if let Ok(mut map) = chat_think_store().lock() {
        if let Some(entry) = map.get_mut(thread_id) {
            entry.reasoning.push_str(delta);
            if entry.reasoning.len() > 14_000 {
                let trim_from = entry.reasoning.len() - 12_000;
                let cut = entry
                    .reasoning
                    .char_indices()
                    .find(|(idx, _)| *idx >= trim_from)
                    .map(|(idx, _)| idx)
                    .unwrap_or(0);
                entry.reasoning = entry.reasoning[cut..].to_string();
            }
        }
    }
}

fn chat_think_snapshot(thread_id: &str) -> Value {
    if let Ok(map) = chat_think_store().lock() {
        let found = if !thread_id.is_empty() {
            map.get(thread_id)
        } else {
            map.values().next()
        };
        if let Some(entry) = found {
            return json!({
                "active": true,
                "model": entry.model,
                "steps": entry.steps,
                "thinking": entry.reasoning,
            });
        }
    }
    json!({ "active": false, "model": "", "steps": [], "thinking": "" })
}

fn chat_think_finish(thread_id: &str) -> String {
    if thread_id.is_empty() {
        return String::new();
    }
    let entry = chat_think_store()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(thread_id));
    match entry {
        Some(e) => {
            let mut out = String::new();
            if !e.steps.is_empty() {
                out.push_str(&e.steps.join("\n"));
            }
            if !e.reasoning.trim().is_empty() {
                if !out.is_empty() {
                    out.push_str("\n\n");
                }
                out.push_str(e.reasoning.trim());
            }
            out.chars().take(12_000).collect()
        }
        None => String::new(),
    }
}

fn resolve_cli_binary(cli_bin: &str) -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let extra_dirs = [
        format!("{home}/.local/bin"),
        "/opt/homebrew/bin".to_string(),
        "/usr/local/bin".to_string(),
    ];
    let path_var = std::env::var("PATH").unwrap_or_default();
    for dir in path_var.split(':').map(String::from).chain(extra_dirs) {
        if dir.is_empty() {
            continue;
        }
        let cand_path = std::path::Path::new(&dir).join(cli_bin);
        if cand_path.is_file() {
            return cand_path;
        }
    }
    std::path::PathBuf::from(cli_bin)
}

fn discover_cli_models_for_adapter(adapter: &str) -> (Vec<String>, String) {
    if adapter.contains("antigravity") {
        let bin = resolve_cli_binary("agy");
        let mut models = Vec::new();
        if let Ok(out) = std::process::Command::new(&bin)
            .arg("models")
            .stdin(std::process::Stdio::null())
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for raw_line in text.lines() {
                let line = raw_line.rsplit('\r').next().unwrap_or(raw_line).trim();
                let Some(first) = line.split_whitespace().next() else {
                    continue;
                };
                if first.len() >= 4
                    && first
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
                    && (first.contains('-') || first.contains('_'))
                    && !first.eq_ignore_ascii_case("fetching")
                    && !models.iter().any(|m| m == first)
                {
                    models.push(first.to_string());
                }
            }
        }
        return (models, String::new());
    }
    if adapter.contains("codex") {
        let mut default_model = String::new();
        let mut models: Vec<String> = Vec::new();
        if let Ok(home) = std::env::var("HOME") {
            let cfg_path = std::path::Path::new(&home).join(".codex/config.toml");
            if let Ok(raw) = std::fs::read_to_string(&cfg_path) {
                for line in raw.lines() {
                    let trimmed = line.trim();
                    if let Some(rest) = trimmed.strip_prefix("model") {
                        let rest = rest.trim();
                        if let Some(val) = rest.strip_prefix('=') {
                            let v = val.trim().trim_matches('"').trim_matches('\'');
                            if !v.is_empty() {
                                default_model = v.to_string();
                                models.push(v.to_string());
                                break;
                            }
                        }
                    }
                }
            }
        }
        for preset in ["gpt-6.1-sol", "gpt-5.4", "gpt-5.3-codex", "o3", "o4-mini"] {
            if !models.iter().any(|m| m == preset) {
                models.push(preset.to_string());
            }
        }
        return (models, default_model);
    }
    if adapter.contains("claude") {
        return (
            vec![
                "claude-opus-4-6".into(),
                "claude-sonnet-4-6".into(),
                "claude-haiku-4-5".into(),
            ],
            String::new(),
        );
    }
    if adapter.contains("gemini") {
        return (
            vec!["gemini-2.5-pro".into(), "gemini-2.5-flash".into()],
            String::new(),
        );
    }
    (Vec::new(), String::new())
}

fn build_thread_memory_context(history: &[Value]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let recent = if history.len() > 16 {
        &history[history.len() - 16..]
    } else {
        history
    };
    for (idx, m) in recent.iter().enumerate() {
        let turn = idx + 1;
        if let Some(previews) = m["design_previews"].as_array() {
            if !previews.is_empty() {
                let items: Vec<String> = previews
                    .iter()
                    .enumerate()
                    .map(|(i, opt)| {
                        let name = opt["name"].as_str().unwrap_or("Untitled");
                        let tag = opt["tagline"].as_str().unwrap_or("");
                        let fonts = opt["fonts"].as_str().unwrap_or("");
                        format!(
                            "{}. \"{name}\"{}{}",
                            i + 1,
                            if tag.is_empty() {
                                String::new()
                            } else {
                                format!(" — {tag}")
                            },
                            if fonts.is_empty() {
                                String::new()
                            } else {
                                format!(" (fonts: {fonts})")
                            }
                        )
                    })
                    .collect();
                lines.push(format!(
                    "- Turn {turn} generated design previews: {}",
                    items.join("; ")
                ));
            }
        }
        if let Some(acts) = m["actions"].as_array() {
            if !acts.is_empty() {
                let items: Vec<String> = acts
                    .iter()
                    .map(|a| {
                        let ok = if a["ok"].as_bool().unwrap_or(false) {
                            "ok"
                        } else {
                            "failed"
                        };
                        let kind = a["type"].as_str().unwrap_or("action");
                        let sum = a["summary"].as_str().unwrap_or("");
                        format!("{kind} ({ok}): {sum}")
                    })
                    .collect();
                lines.push(format!(
                    "- Turn {turn} executed actions: {}",
                    items.join("; ")
                ));
            }
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nRecent Thread Memory (read-only context — NEVER echo these tags in your reply):\n{}",
            lines.join("\n")
        )
    }
}

fn invoke_assistant_model(
    core: &Foreman,
    requested: Option<&str>,
    history: &[Value],
    snapshot: &Value,
    chat_mode: &str,
    live_thread: Option<&str>,
    fast_hint: bool,
) -> Result<(String, String)> {
    let mut sys = assistant_system_prompt(snapshot, chat_mode);
    sys.push_str(&build_thread_memory_context(history));
    invoke_text_model(core, requested, &sys, history, 0.2, live_thread, fast_hint)
}

fn invoke_text_model(
    core: &Foreman,
    requested: Option<&str>,
    sys: &str,
    history: &[Value],
    temperature: f64,
    live_thread: Option<&str>,
    fast_hint: bool,
) -> Result<(String, String)> {
    let cfg = MachineConfig::load(&core.home)?;
    let ig_agent = (cfg.image_gen.provider == "api").then(|| {
        (
            cfg.image_gen.agent.as_deref().unwrap_or(""),
            cfg.image_gen.model.as_deref().unwrap_or(""),
        )
    });
    let vc_agent = cfg.voice.enabled.then(|| {
        (
            cfg.voice.agent.as_deref().unwrap_or(""),
            cfg.voice.model.as_deref().unwrap_or(""),
        )
    });
    let is_hidden_media = |agent_name: &str, model_id: &str, a: &config::Agent| -> bool {
        if let Some(ovr) = a.model_overrides.get(model_id) {
            if let Some(h) = ovr.hide_from_stages {
                return h;
            }
        }
        if let Some((ia, im)) = ig_agent {
            if ia == agent_name && im == model_id {
                return true;
            }
        }
        if let Some((va, vm)) = vc_agent {
            if va == agent_name && vm == model_id {
                return true;
            }
        }
        a.hide_from_stages == Some(true)
    };
    let mut candidates: Vec<String> = Vec::new();
    let explicit_request = requested.map(str::trim).filter(|s| !s.is_empty());
    if let Some(req) = explicit_request {
        candidates.push(req.to_string());
    }
    if explicit_request.is_none() {
        for (name, a) in &cfg.agents {
            if !a.enabled {
                continue;
            }
            if !a.models.is_empty() {
                for m in &a.models {
                    if is_hidden_media(name, m, a) {
                        continue;
                    }
                    let full = format!("{name}:{m}");
                    if !candidates.contains(&full) {
                        candidates.push(full);
                    }
                }
            } else if a.hide_from_stages != Some(true) && !candidates.contains(name) {
                candidates.push(name.clone());
            }
        }
    }
    ensure!(
        !candidates.is_empty(),
        "No enabled coding models found. Connect a CLI or API model in Models."
    );

    let mut last_err = String::new();
    for cand in candidates.into_iter().take(4) {
        let (base_name, sub_model) = cand
            .split_once(':')
            .map(|(a, b)| (a, Some(b)))
            .unwrap_or((cand.as_str(), None));
        let Some(agent_cfg) = cfg.agents.get(base_name) else {
            continue;
        };
        if let Some(ref sref) = agent_cfg.secret_ref {
            let Ok((base_url, default_model)) = decode_secret_ref_info(sref) else {
                continue;
            };
            let api_key = sref
                .split_once('/')
                .and_then(|(s, a)| crate::keychain::get(s, a).ok())
                .unwrap_or_default();
            let model_id = sub_model.unwrap_or(default_model.as_str());
            let trimmed = base_url.trim().trim_end_matches('/');
            let endpoint = if trimmed.ends_with("/chat/completions") {
                trimmed.to_string()
            } else if trimmed.ends_with("/v1") {
                format!("{trimmed}/chat/completions")
            } else {
                format!("{trimmed}/v1/chat/completions")
            };
            let mut msgs = vec![json!({ "role": "system", "content": sys })];
            let recent = if history.len() > 16 {
                &history[history.len() - 16..]
            } else {
                history
            };
            for m in recent {
                let role = if m["role"].as_str() == Some("assistant") {
                    "assistant"
                } else {
                    "user"
                };
                if let Some(t) = m["text"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    msgs.push(json!({ "role": role, "content": t }));
                }
            }
            let mut use_json_format = true;
            let mut api_reply: Option<String> = None;
            for attempt in 0..2 {
                let mut payload = json!({
                    "model": model_id,
                    "messages": msgs,
                    "temperature": temperature,
                    "stream": true
                });
                if use_json_format {
                    payload["response_format"] = json!({ "type": "json_object" });
                }
                if fast_hint {
                    payload["reasoning_effort"] = json!("low");
                }
                if attempt == 0 {
                    if let Some(tid) = live_thread {
                        chat_think_step(tid, &format!("Connected to {cand}…"));
                    }
                }
                let ts_ns = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                let body_path =
                    std::env::temp_dir().join(format!("holt-cmd-body-{ts_ns}-{attempt}.json"));
                let cfg_path =
                    std::env::temp_dir().join(format!("holt-cmd-cfg-{ts_ns}-{attempt}.curl"));
                let _ = std::fs::write(&body_path, payload.to_string());
                let mut cmd = std::process::Command::new("curl");
                cmd.args([
                    "-sS",
                    "-N",
                    "--max-time",
                    "600",
                    "-X",
                    "POST",
                    &endpoint,
                    "-H",
                    "Content-Type: application/json",
                ]);
                if !api_key.trim().is_empty() {
                    if let Ok(mut f) = OpenOptions::new()
                        .create(true)
                        .truncate(true)
                        .write(true)
                        .mode(0o600)
                        .open(&cfg_path)
                    {
                        let escaped = api_key.trim().replace('\\', "\\\\").replace('"', "\\\"");
                        let _ = writeln!(f, "header = \"Authorization: Bearer {escaped}\"");
                        cmd.args(["--config", &cfg_path.to_string_lossy()]);
                    }
                }
                cmd.args(["--data-binary", &format!("@{}", body_path.display())]);
                cmd.stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped());
                let spawned = cmd.spawn();
                match spawned {
                    Ok(mut child) => {
                        let mut raw_all = String::new();
                        let mut content_acc = String::new();
                        let mut saw_sse = false;
                        if let Some(stdout) = child.stdout.take() {
                            let reader = BufReader::new(stdout);
                            for line in reader.lines().map_while(Result::ok) {
                                raw_all.push_str(&line);
                                raw_all.push('\n');
                                let trimmed_line = line.trim();
                                if let Some(data) = trimmed_line.strip_prefix("data:") {
                                    let data = data.trim();
                                    if data.is_empty() || data == "[DONE]" {
                                        continue;
                                    }
                                    saw_sse = true;
                                    if let Ok(ev) = serde_json::from_str::<Value>(data) {
                                        let delta = &ev["choices"][0]["delta"];
                                        if let Some(rc) = delta["reasoning_content"]
                                            .as_str()
                                            .or_else(|| delta["reasoning"].as_str())
                                        {
                                            if let Some(tid) = live_thread {
                                                chat_think_delta(tid, rc);
                                            }
                                        }
                                        if let Some(c) = delta["content"].as_str() {
                                            content_acc.push_str(c);
                                        }
                                    }
                                }
                            }
                        }
                        let status_res = child.wait_with_output();
                        let _ = std::fs::remove_file(&body_path);
                        let _ = std::fs::remove_file(&cfg_path);
                        if saw_sse && !content_acc.trim().is_empty() {
                            api_reply = Some(content_acc);
                            break;
                        }
                        if let Ok(resp) = serde_json::from_str::<Value>(raw_all.trim()) {
                            if let Some(rc) = resp["choices"][0]["message"]["reasoning_content"]
                                .as_str()
                                .or_else(|| resp["choices"][0]["message"]["reasoning"].as_str())
                            {
                                if let Some(tid) = live_thread {
                                    chat_think_delta(tid, rc);
                                }
                            }
                            if let Some(content) = resp["choices"][0]["message"]["content"].as_str()
                            {
                                api_reply = Some(content.to_string());
                                break;
                            }
                            if let Some(msg) = resp["error"]["message"].as_str() {
                                if use_json_format
                                    && msg.to_ascii_lowercase().contains("response_format")
                                {
                                    use_json_format = false;
                                    continue;
                                }
                                last_err = format!("{cand}: {msg}");
                                break;
                            }
                        }
                        let stderr_msg = status_res
                            .ok()
                            .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
                            .unwrap_or_default();
                        last_err = if !stderr_msg.is_empty() {
                            format!("{cand}: {stderr_msg}")
                        } else {
                            format!("{cand}: unexpected API response")
                        };
                        break;
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&body_path);
                        let _ = std::fs::remove_file(&cfg_path);
                        last_err = format!("{cand}: {e}");
                        break;
                    }
                }
            }
            if let Some(reply) = api_reply {
                return Ok((cand, reply));
            }
        } else {
            let prompt = format!(
                "{sys}\n\nRecent conversation:\n{}\n\nAnswer the last user message strictly as JSON.",
                history
                    .iter()
                    .rev()
                    .take(16)
                    .rev()
                    .map(|m| format!("{}: {}", m["role"].as_str().unwrap_or("user"), m["text"].as_str().unwrap_or("")))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            let adapter = agent_cfg.adapter.as_str();
            let cli_bin = if adapter.contains("codex") {
                "codex"
            } else if adapter.contains("claude") {
                "claude"
            } else if adapter.contains("gemini") {
                "gemini"
            } else {
                "agy"
            };
            let resolved_bin = resolve_cli_binary(cli_bin);
            if let Some(tid) = live_thread {
                chat_think_step(tid, &format!("Connected to {cand}…"));
            }
            let ts_ns = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let codex_out_path = std::env::temp_dir().join(format!("holt-codex-last-{ts_ns}.txt"));
            let mut cmd = std::process::Command::new(&resolved_bin);
            let mut pipe_stdin = true;
            match cli_bin {
                "codex" => {
                    cmd.args([
                        "exec",
                        "--skip-git-repo-check",
                        "--ephemeral",
                        "--json",
                        "--output-last-message",
                    ]);
                    cmd.arg(&codex_out_path);
                    if let Some(m) = sub_model {
                        cmd.args(["-m", m]);
                    }
                    cmd.arg("-");
                }
                "agy" => {
                    pipe_stdin = false;
                    cmd.args(["-p", &prompt, "--output-format", "stream-json"]);
                    if let Some(m) = sub_model {
                        cmd.args(["--model", m]);
                    }
                    if fast_hint {
                        cmd.args(["--effort", "low"]);
                    }
                }
                "claude" => {
                    cmd.args(["-p"]);
                    if let Some(m) = sub_model {
                        cmd.args(["--model", m]);
                    }
                }
                "gemini" => {
                    cmd.args(["-p"]);
                    if let Some(m) = sub_model {
                        cmd.args(["-m", m]);
                    }
                }
                _ => {
                    cmd.args(["-p"]);
                }
            }
            cmd.stdin(if pipe_stdin {
                std::process::Stdio::piped()
            } else {
                std::process::Stdio::null()
            })
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
            if let Ok(mut child) = cmd.spawn() {
                if pipe_stdin {
                    if let Some(mut stdin) = child.stdin.take() {
                        use std::io::Write;
                        let _ = stdin.write_all(prompt.as_bytes());
                    }
                }
                let mut streamed_reply = String::new();
                let mut raw_stdout = String::new();
                if let Some(stdout) = child.stdout.take() {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        raw_stdout.push_str(&line);
                        raw_stdout.push('\n');
                        let t = line.trim();
                        if !t.starts_with('{') {
                            continue;
                        }
                        if let Ok(ev) = serde_json::from_str::<Value>(t) {
                            if cli_bin == "codex" {
                                match ev["type"].as_str().unwrap_or("") {
                                    "turn.started" => {
                                        if let Some(tid) = live_thread {
                                            chat_think_step(tid, "Codex is reasoning…");
                                        }
                                    }
                                    "item.started" | "item.updated" | "item.completed" => {
                                        let it = &ev["item"];
                                        match it["type"].as_str().unwrap_or("") {
                                            "reasoning" => {
                                                if let Some(txt) = it["text"]
                                                    .as_str()
                                                    .or_else(|| it["summary"].as_str())
                                                    .filter(|s| !s.trim().is_empty())
                                                {
                                                    if let Some(tid) = live_thread {
                                                        chat_think_delta(tid, &format!("{txt}\n"));
                                                    }
                                                }
                                            }
                                            "command_execution" => {
                                                if let Some(c) = it["command"].as_str() {
                                                    if let Some(tid) = live_thread {
                                                        chat_think_step(
                                                            tid,
                                                            &format!("Running: {c}"),
                                                        );
                                                    }
                                                }
                                            }
                                            "agent_message" => {
                                                if let Some(txt) = it["text"].as_str() {
                                                    if !txt.trim().is_empty() {
                                                        streamed_reply = txt.to_string();
                                                    }
                                                }
                                            }
                                            _ => {}
                                        }
                                    }
                                    "turn.completed" => {
                                        let inp = ev["usage"]["input_tokens"].as_u64().unwrap_or(0);
                                        let outp =
                                            ev["usage"]["output_tokens"].as_u64().unwrap_or(0);
                                        if inp > 0 || outp > 0 {
                                            if let Some(tid) = live_thread {
                                                chat_think_step(
                                                    tid,
                                                    &format!(
                                                        "Completed ({inp} in / {outp} out tokens)"
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            } else if cli_bin == "agy" {
                                match ev["event"].as_str().unwrap_or("") {
                                    "init" => {
                                        if let Some(tid) = live_thread {
                                            chat_think_step(tid, "Antigravity is thinking…");
                                        }
                                    }
                                    "step_update" => {
                                        let su = &ev["step_update"];
                                        let st = su["step_type"].as_str().unwrap_or("");
                                        if let Some(td) = su["thinking_delta"]
                                            .as_str()
                                            .or_else(|| su["thought_delta"].as_str())
                                            .filter(|s| !s.is_empty())
                                        {
                                            if let Some(tid) = live_thread {
                                                chat_think_delta(tid, td);
                                            }
                                        } else if (st.contains("think") || st.contains("thought"))
                                            && su["text_delta"]
                                                .as_str()
                                                .is_some_and(|s| !s.is_empty())
                                        {
                                            if let Some(tid) = live_thread {
                                                chat_think_delta(
                                                    tid,
                                                    su["text_delta"].as_str().unwrap_or(""),
                                                );
                                            }
                                        } else if st == "agent_response" {
                                            if let Some(d) = su["text_delta"].as_str() {
                                                streamed_reply.push_str(d);
                                            }
                                        } else if !st.is_empty() && st != "user_input" {
                                            if let Some(tid) = live_thread {
                                                chat_think_step(tid, &format!("Step: {st}…"));
                                            }
                                        }
                                    }
                                    "result" => {
                                        if let Some(resp) = ev["result"]["response"]
                                            .as_str()
                                            .filter(|s| !s.trim().is_empty())
                                        {
                                            streamed_reply = resp.to_string();
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                if let Ok(out) = child.wait_with_output() {
                    let from_file = if cli_bin == "codex" {
                        std::fs::read_to_string(&codex_out_path)
                            .ok()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                    } else {
                        None
                    };
                    let _ = std::fs::remove_file(&codex_out_path);
                    let final_text = from_file
                        .or_else(|| {
                            let s = streamed_reply.trim();
                            (!s.is_empty()).then(|| s.to_string())
                        })
                        .unwrap_or_else(|| raw_stdout.trim().to_string());
                    if out.status.success() && !final_text.is_empty() {
                        return Ok((cand, final_text));
                    }
                    let err_txt = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    last_err = format!(
                        "{cand}: {}",
                        if err_txt.is_empty() {
                            format!("exited with status {}", out.status)
                        } else {
                            err_txt
                        }
                    );
                } else {
                    let _ = std::fs::remove_file(&codex_out_path);
                    last_err = format!("{cand}: failed waiting for {cli_bin}");
                }
            } else {
                let _ = std::fs::remove_file(&codex_out_path);
                last_err = format!("{cand}: failed to launch {}", resolved_bin.display());
            }
        }
    }
    anyhow::bail!("All candidate models failed. Last error: {last_err}")
}

fn save_approved_design_to_factory(repo: &Path, option: &Value) -> Result<()> {
    let name = option["name"].as_str().unwrap_or("Approved Design").trim();
    let tagline = option["tagline"].as_str().unwrap_or("").trim();
    let fonts = option["fonts"].as_str().unwrap_or("").trim();
    let palette: Vec<&str> = option["palette"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let html = option["html"].as_str().unwrap_or("").trim();
    if !html.is_empty() {
        records::write_atomic(&repo.join(".factory/approved-design-preview.html"), html)?;
    }
    let ui_spec = format!(
        "# Approved UI Design Spec — {name}\n\n\
         **Direction:** {tagline}\n\n\
         **Color Palette:** {}\n\n\
         **Typography:** {}\n\n\
         ## Implementation Contract\n\
         - The owner visually reviewed and approved `.factory/approved-design-preview.html`.\n\
         - Match its exact color palette, surface elevation, typography hierarchy, border radius, layout structure, chart proportions, and interactive polish across the real app.\n\
         - Preserve all real app functionality, data bindings, and automated tests.\n",
        if palette.is_empty() {
            "See .factory/approved-design-preview.html".to_string()
        } else {
            palette.join(", ")
        },
        if fonts.is_empty() {
            "See .factory/approved-design-preview.html".to_string()
        } else {
            fonts.to_string()
        }
    );
    records::write_atomic(&repo.join(config::UI_SPEC_PATH), &ui_spec)?;
    Ok(())
}

fn generate_design_preview_set(
    core: &Foreman,
    active_project: Option<&str>,
    requested_agent: Option<&str>,
    user_prompt: &str,
    count: usize,
    base_option: Option<&Value>,
    live_thread: Option<&str>,
) -> Result<(String, Value)> {
    let mut project_context = String::new();
    if let Some(proj) = active_project {
        if let Ok(repo) = core.store().and_then(|s| s.project_path(proj)) {
            let brief = std::fs::read_to_string(repo.join(".factory/brief.md")).unwrap_or_default();
            let dir =
                std::fs::read_to_string(repo.join(".factory/direction.md")).unwrap_or_default();
            let items: Vec<String> = records::item::load(&repo)
                .unwrap_or_default()
                .into_iter()
                .take(10)
                .map(|(_, it)| format!("- {}: {}", it.id, it.title))
                .collect();
            project_context = format!(
                "Active project: {proj}\nBrief:\n{}\nDirection:\n{}\nExisting features:\n{}\n",
                brief.chars().take(1200).collect::<String>(),
                dir.chars().take(1000).collect::<String>(),
                items.join("\n")
            );
        }
    }
    let refine_note = if let Some(base) = base_option {
        format!(
            "\nThe user wants to iterate on this existing mockup option:\nName: {}\nTagline: {}\nExisting HTML snippet:\n{}\n",
            base["name"].as_str().unwrap_or(""),
            base["tagline"].as_str().unwrap_or(""),
            base["html"].as_str().unwrap_or("").chars().take(3500).collect::<String>()
        )
    } else {
        String::new()
    };
    let sys = format!(
        "You are an elite product UI designer creating {count} genuinely distinct, interactive, self-contained HTML/CSS/JS visual design mockups so the owner can SEE and CLICK the designs before any app code is built.\n\
         Return ONLY one valid JSON object with this exact shape (no markdown fences outside JSON):\n\
         {{\"summary\":\"1-sentence summary of the {count} directions\",\"options\":[{{\"id\":\"opt-1\",\"name\":\"Short evocative name\",\"tagline\":\"1-sentence aesthetic & layout rationale\",\"palette\":[\"#bg\",\"#surface\",\"#accent\",\"#secondary\",\"#ink\"],\"fonts\":\"Display + Body + Mono font names\",\"html\":\"<!doctype html><html>...</html>\"}}]}}\n\n\
         STRICT QUALITY RULES:\n\
         1. Make each of the {count} options genuinely different in atmosphere, palette, typography, and layout hierarchy (not tiny color tweaks).\n\
         2. Every `html` string MUST be a complete, self-contained `<!doctype html>` document with inline `<style>` and light inline `<script>` (interactive tabs/hover tooltips/filters/buttons work when clicked inside an iframe!).\n\
         3. Use realistic, domain-specific data matching the project/prompt (real charts using inline SVG, real KPIs, real interactive rows — NEVER lorem ipsum or empty placeholder boxes).\n\
         4. Make every mockup look responsive and crisp at both 1280px desktop and 680px preview width (`box-sizing:border-box`, zero horizontal overflow, rich visual polish).\n\
         5. Do NOT depend on external CDN scripts or images that fail offline; use clean system/editorial font stacks and inline SVG graphics/charts.\n\
         6. Keep each `html` concise and complete (under ~6,000 chars each) so all {count} options fit cleanly inside one valid JSON response.\n"
    );
    let user_msg = format!(
        "{project_context}{refine_note}\nOwner's design request:\n{user_prompt}\n\nGenerate {count} distinct interactive HTML design preview option(s) now as strict JSON."
    );
    let hist = vec![json!({ "role": "owner", "text": user_msg })];
    let (used_agent, raw) =
        invoke_text_model(core, requested_agent, &sys, &hist, 0.55, live_thread, false)?;
    let parsed = parse_assistant_response(&raw);
    let raw_opts = parsed["options"].as_array().cloned().unwrap_or_default();
    let mut cleaned_opts = Vec::new();
    for (idx, opt) in raw_opts.into_iter().take(count).enumerate() {
        let html = opt["html"].as_str().unwrap_or("").trim();
        if html.is_empty() {
            continue;
        }
        let html_bounded: String = html.chars().take(MAX_PREVIEW_HTML_BYTES).collect();
        let palette: Vec<String> = opt["palette"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();
        cleaned_opts.push(json!({
            "id": opt["id"].as_str().unwrap_or(&format!("opt-{}", idx + 1)),
            "name": opt["name"].as_str().unwrap_or(&format!("Direction {}", idx + 1)),
            "tagline": opt["tagline"].as_str().unwrap_or(""),
            "palette": palette,
            "fonts": opt["fonts"].as_str().unwrap_or(""),
            "html": html_bounded,
        }));
    }
    ensure!(
        !cleaned_opts.is_empty(),
        "model did not return any renderable HTML design previews — try again or switch to a stronger model"
    );
    let out = json!({
        "summary": parsed["summary"].as_str().unwrap_or("Interactive design previews ready."),
        "options": cleaned_opts,
    });
    // Persist latest previews outside the project's git repo for quick reload (sanitized slug).
    let preview_dir = core.home.join("design-previews");
    let _ = std::fs::create_dir_all(&preview_dir);
    let clean_slug = active_project
        .map(sanitize_project_tag)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "global".to_string());
    let preview_path = preview_dir.join(format!("{clean_slug}.json"));
    let _ = records::write_atomic(
        &preview_path,
        &serde_json::to_string_pretty(&out).unwrap_or_default(),
    );
    #[cfg(unix)]
    {
        let _ = std::fs::set_permissions(&preview_path, std::fs::Permissions::from_mode(0o600));
    }
    Ok((used_agent, out))
}

fn execute_assistant_action(
    core: &Arc<Foreman>,
    default_project: Option<&str>,
    action: &Value,
) -> Value {
    let typ = action["type"].as_str().unwrap_or("").trim();
    let proj = action["project"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(default_project);
    let require_proj = || -> Result<String> {
        proj.map(String::from)
            .context("specify which project to target")
    };

    let res: Result<String> = (|| match typ {
        "set_limit" => {
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            let mut changed = Vec::new();
            if let Some(v) = action["max_parallel_runs"].as_u64() {
                cfg.limits.max_parallel_runs = (v as usize).clamp(1, 32);
                changed.push(format!(
                    "max_parallel_runs={}",
                    cfg.limits.max_parallel_runs
                ));
            }
            if let Some(v) = action["run_max_tokens"].as_u64() {
                cfg.limits.run_max_tokens = v;
                changed.push(format!("run_max_tokens={v}"));
            }
            if let Some(v) = action["run_timeout_seconds"].as_u64() {
                cfg.limits.run_timeout_seconds = v.max(60);
                changed.push(format!(
                    "run_timeout_seconds={}",
                    cfg.limits.run_timeout_seconds
                ));
            }
            if let Some(v) = action["verify_tries"].as_u64() {
                cfg.limits.verify_tries = (v as u32).clamp(1, 20);
                changed.push(format!("verify_tries={}", cfg.limits.verify_tries));
            }
            if let Some(v) = action["auto_escalate"].as_bool() {
                cfg.limits.auto_escalate = v;
                changed.push(format!("auto_escalate={v}"));
            }
            if let Some(v) = action["overnight_auto_heal"].as_bool() {
                cfg.limits.overnight_auto_heal = v;
                changed.push(format!("overnight_auto_heal={v}"));
            }
            if let Some(v) = action["overnight_max_waves"].as_u64() {
                cfg.limits.overnight_max_waves = (v as u32).min(5);
                changed.push(format!(
                    "overnight_max_waves={}",
                    cfg.limits.overnight_max_waves
                ));
            }
            if let Some(v) = action["ask_frontier_max_calls"].as_u64() {
                cfg.limits.ask_frontier_max_calls = (v as u32).clamp(0, 20);
                changed.push(format!(
                    "ask_frontier_max_calls={}",
                    cfg.limits.ask_frontier_max_calls
                ));
            }
            if let Some(v) = action["daily_spend_cap_usd"].as_f64() {
                cfg.limits.daily_spend_cap_usd = (v.is_finite() && v > 0.0).then_some(v);
                changed.push(format!(
                    "daily_spend_cap_usd={:?}",
                    cfg.limits.daily_spend_cap_usd
                ));
            } else if action
                .get("daily_spend_cap_usd")
                .is_some_and(Value::is_null)
            {
                cfg.limits.daily_spend_cap_usd = None;
                changed.push("daily_spend_cap_usd=none".into());
            }
            if let Some(v) = action["circuit_breaker_failures"].as_u64() {
                cfg.limits.circuit_breaker_failures = (v as u32).min(20);
                changed.push(format!(
                    "circuit_breaker_failures={}",
                    cfg.limits.circuit_breaker_failures
                ));
            }
            if let Some(v) = action["ask_frontier_agent"].as_str() {
                let t = v.trim();
                cfg.limits.ask_frontier_agent = if t.is_empty() || t == "auto" {
                    None
                } else {
                    Some(t.to_string())
                };
                changed.push(format!(
                    "ask_frontier_agent={}",
                    if t.is_empty() { "auto" } else { t }
                ));
            }
            cfg.save(&core.home)?;
            Ok(if changed.is_empty() {
                "no limit fields provided".into()
            } else {
                changed.join(", ")
            })
        }
        "unlock_all_limits" => {
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            cfg.limits.max_parallel_runs = cfg.limits.max_parallel_runs.max(8);
            cfg.limits.run_max_tokens = 0;
            cfg.limits.run_timeout_seconds = cfg.limits.run_timeout_seconds.max(3600);
            cfg.limits.verify_tries = cfg.limits.verify_tries.max(4);
            for acc in cfg.accounts.values_mut() {
                acc.reserve = 0.0;
                acc.monthly_cap_usd = None;
                for w in &acc.windows {
                    acc.guess.insert(w.clone(), 1_000_000_000_000.0);
                }
            }
            cfg.save(&core.home)?;
            Ok("unlocked all limits and reserves".into())
        }
        "set_autonomy" => {
            let mode = action["autonomy"].as_str().unwrap_or("split");
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            cfg.autonomy = if mode == "full" {
                config::Autonomy::Full
            } else {
                config::Autonomy::Split
            };
            cfg.save(&core.home)?;
            Ok(format!("autonomy={mode}"))
        }
        "toggle_model" => {
            let name = action["name"]
                .as_str()
                .or_else(|| action["agent"].as_str())
                .context("model name required")?;
            let enabled = action["enabled"].as_bool().unwrap_or(true);
            dispatch(
                core,
                "set_agent_enabled",
                &json!({ "name": name, "enabled": enabled }),
            )?;
            Ok(format!("{name} enabled={enabled}"))
        }
        "add_custom_model" => {
            let mut params = action.clone();
            if let Some(obj) = params.as_object_mut() {
                obj.remove("type");
                if !obj.contains_key("base_url") {
                    anyhow::bail!("base_url required for add_custom_model");
                }
            }
            let r = dispatch(core, "add_custom_model", &params)?;
            Ok(format!(
                "connected custom model `{}`",
                r["name"].as_str().unwrap_or("endpoint")
            ))
        }
        "remove_custom_model" | "remove_connection" => {
            let name = action["name"]
                .as_str()
                .or_else(|| action["agent"].as_str())
                .context("connection name required")?;
            dispatch(core, "remove_custom_model", &json!({ "name": name }))?;
            Ok(format!("removed connection `{name}`"))
        }
        "update_model_settings" => {
            let name = action["name"]
                .as_str()
                .or_else(|| action["agent"].as_str())
                .context("model/agent name required")?;
            let mut params = action.clone();
            if let Some(obj) = params.as_object_mut() {
                obj.remove("type");
                obj.insert("name".into(), json!(name));
            }
            dispatch(core, "update_connection", &params)?;
            Ok(format!("updated settings for {name}"))
        }
        "set_safety" => {
            let mut params = action.clone();
            if let Some(obj) = params.as_object_mut() {
                obj.remove("type");
            }
            dispatch(core, "save_safety_config", &params)?;
            Ok("safety & guardrail settings updated".into())
        }
        "set_notifications" => {
            let mut params = action.clone();
            if let Some(obj) = params.as_object_mut() {
                obj.remove("type");
            }
            dispatch(core, "save_notifications_config", &params)?;
            Ok("notification settings updated".into())
        }
        "set_project_workflow" | "set_workflow" => {
            let p = require_proj()?;
            let mut params = action.clone();
            if let Some(obj) = params.as_object_mut() {
                obj.remove("type");
                obj.insert("project".into(), json!(p));
                if let Some(r) = obj.remove("recipe") {
                    obj.entry("default_recipe".to_string()).or_insert(r);
                }
            }
            dispatch(core, "set_project_workflow", &params)?;
            Ok(format!("updated workflow for {p}"))
        }
        "update_direction" => {
            let p = require_proj()?;
            let content = action["content"]
                .as_str()
                .or_else(|| action["text"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context("direction content required")?;
            let approve = action["approve"].as_bool().unwrap_or(true);
            let proj_path = core.store()?.project_path(&p)?;
            let lock = core.repo_lock(&p)?;
            let _g = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&proj_path)?;
            records::write_atomic(&proj_path.join(".factory/direction.md"), content)?;
            if approve {
                core.store()?.db.execute(
                    "UPDATE project SET approved_direction=?2 WHERE name=?1",
                    params![p, content],
                )?;
            }
            let _ = foreman::run::commit(
                &proj_path,
                "Command: update direction.md",
                &[".factory/direction.md"],
            );
            core.notify();
            Ok(if approve {
                format!("updated & approved direction for {p}")
            } else {
                format!("updated draft direction for {p}")
            })
        }
        "update_brief" => {
            let p = require_proj()?;
            let content = action["content"]
                .as_str()
                .or_else(|| action["text"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context("brief content required")?;
            let proj_path = core.store()?.project_path(&p)?;
            let lock = core.repo_lock(&p)?;
            let _g = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_factory_main(&proj_path)?;
            records::write_atomic(&proj_path.join(".factory/brief.md"), content)?;
            let _ = foreman::run::commit(
                &proj_path,
                "Command: update brief.md",
                &[".factory/brief.md"],
            );
            core.notify();
            Ok(format!("updated brief for {p}"))
        }
        "create_project" => {
            let raw_name = required(action, "name")?.trim();
            let slug: String = raw_name
                .to_ascii_lowercase()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect();
            let path = action["path"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("~/Documents/{slug}"));
            let interactive = action["interactive"].as_bool().unwrap_or(true);
            let r = dispatch(
                core,
                "bootstrap_new_project",
                &json!({
                    "name": slug,
                    "path": path,
                    "pitch": action["pitch"].as_str().unwrap_or(raw_name),
                    "ui_style": action["ui_style"].as_str().unwrap_or(""),
                    "must_haves": action["must_haves"].as_str().unwrap_or(""),
                    "constraints": action["constraints"].as_str().unwrap_or(""),
                    "kickoff_model": action["kickoff_model"].as_str().unwrap_or(""),
                    "ui_build_model": action["ui_build_model"].as_str().unwrap_or(""),
                    "build_model": action["build_model"].as_str().unwrap_or(""),
                    "interactive": interactive,
                }),
            )?;
            let created_name = r["name"].as_str().unwrap_or(&slug);
            Ok(format!("created_project:{created_name}"))
        }
        "remove_project" | "delete_project" => {
            let p = require_proj()?;
            let delete_files = action["delete_files"].as_bool().unwrap_or(false);
            dispatch(
                core,
                "remove_project",
                &json!({ "project": p, "delete_files": delete_files }),
            )?;
            Ok(format!("removed project `{p}`"))
        }
        "quick_edit" | "quick_task" => {
            let p = require_proj()?;
            let prompt = action["prompt"]
                .as_str()
                .or_else(|| action["note"].as_str())
                .or_else(|| action["title"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context("prompt required")?;
            let r = dispatch(
                core,
                "quick_task",
                &json!({ "project": p, "prompt": prompt, "fast_lane": true }),
            )?;
            Ok(format!(
                "dispatched fast-lane edit {} (run #{}) in {p}",
                r["id"].as_str().unwrap_or(""),
                r["run"].as_i64().unwrap_or(0)
            ))
        }
        "create_and_build" => {
            let p = require_proj()?;
            let title = required(action, "title")?;
            let body = action["body"].as_str().unwrap_or("");
            let r = dispatch(
                core,
                "new_item",
                &json!({ "project": p, "title": title, "body": body, "kind": "idea" }),
            )?;
            let id = r["id"].as_str().context("new item id missing")?.to_string();
            dispatch(core, "approve_idea", &json!({ "project": p, "id": id }))?;
            Ok(format!("created & started building {id} in {p}"))
        }
        "tweak_item" => {
            let p = require_proj()?;
            let id = action["id"]
                .as_str()
                .or_else(|| action["item"].as_str())
                .context("item id required")?;
            let note = action["note"]
                .as_str()
                .or_else(|| action["text"].as_str())
                .context("tweak note required")?;
            dispatch(
                core,
                "tweak_item",
                &json!({ "project": p, "id": id, "note": note }),
            )?;
            Ok(format!("queued tweak on {id} in {p}"))
        }
        "retry_run" | "restart_run" => {
            let id = action["id"]
                .as_i64()
                .or_else(|| action["run_id"].as_i64())
                .context("run id required")?;
            let note = action["note"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let active_id = foreman::owner::restart_or_start_run(
                core,
                id,
                note.unwrap_or("Command retry"),
                "command retry",
                note,
                true,
            )?;
            Ok(format!("restarted run #{active_id}"))
        }
        "get_run_log" => {
            let id = action["id"]
                .as_i64()
                .or_else(|| action["run_id"].as_i64())
                .context("run id required")?;
            let info = dispatch(core, "run_log", &json!({ "id": id }))?;
            let events: Vec<String> = info["events"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .rev()
                        .take(10)
                        .rev()
                        .map(|e| {
                            format!(
                                "[{}] {}: {}",
                                e["at"].as_str().unwrap_or(""),
                                e["kind"].as_str().unwrap_or(""),
                                e["detail"].as_str().unwrap_or("")
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let diff_stat = info["diff_stat"].as_str().unwrap_or("").trim();
            Ok(format!(
                "run #{} ({}) status={}\n{}{}",
                id,
                info["run"]["stage"].as_str().unwrap_or(""),
                info["run"]["status"].as_str().unwrap_or(""),
                events.join("\n"),
                if diff_stat.is_empty() {
                    String::new()
                } else {
                    format!("\nDiff:\n{diff_stat}")
                }
            ))
        }
        "health_scan" => {
            let h = run_health_scan(core)?;
            Ok(format!(
                "home={} MB, stale_worktrees={}, stale_diagnostics={}, reclaimable={} MB",
                h["home_mb"],
                h["stale_worktrees"]
                    .as_array()
                    .map(|a| a.len())
                    .unwrap_or(0),
                h["stale_diagnostics"],
                h["reclaimable_mb"]
            ))
        }
        "cleanup_health" => {
            let h = run_cleanup_health(core)?;
            Ok(format!(
                "freed {} MB ({} worktrees, {} files, {} logs rotated, {} events pruned)",
                h["freed_mb"],
                h["removed_worktrees"],
                h["removed_files"],
                h["rotated_logs"],
                h["pruned_events"]
            ))
        }
        "run_doctor" => {
            let d = run_system_doctor(core);
            Ok(format!(
                "doctor: {} ok, {} warn, {} err",
                d["summary"]["ok"], d["summary"]["warn"], d["summary"]["err"]
            ))
        }
        "check_update" => {
            let u = check_github_update();
            Ok(format!(
                "update_available={} current={} latest={}",
                u["update_available"], u["current"], u["latest"]
            ))
        }
        "apply_update" => {
            let u = trigger_self_update(&core.home)?;
            Ok(format!(
                "started update ({})",
                u["mode"].as_str().unwrap_or("ok")
            ))
        }
        "redo_kickoff" => {
            let p = require_proj()?;
            let pitch = action["pitch"]
                .as_str()
                .or_else(|| action["feedback"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context("pitch or feedback required")?;
            let open_kickoff_need: Option<i64> = core
                .store()?
                .db
                .query_row(
                    "SELECT id FROM needs_you WHERE project=?1 AND kind='kickoff' AND answered_at IS NULL ORDER BY id DESC LIMIT 1",
                    [&p],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(need_id) = open_kickoff_need {
                let r = dispatch(
                    core,
                    "redo_kickoff",
                    &json!({ "project": p, "need_id": need_id, "feedback": pitch }),
                )?;
                Ok(format!(
                    "restarted kickoff for {p} (run #{})",
                    r["run"].as_i64().unwrap_or(0)
                ))
            } else {
                // Cancel any active @kickoff run cleanly before enqueueing a fresh one.
                let active_kickoff: Vec<(i64, Option<u32>)> = core
                    .store()?
                    .runs(true)?
                    .into_iter()
                    .filter(|r| r.project == p && r.item == "@kickoff")
                    .map(|r| (r.id, r.pid))
                    .collect();
                for (rid, pid) in active_kickoff {
                    if let Some(pid) = pid {
                        foreman::recovery::stop(pid, None);
                    }
                    let _ = core.change(rid, "cancelled", "replaced by redo_kickoff");
                }
                let run_id = foreman::stage::enqueue_owner(
                    core,
                    &p,
                    "@kickoff",
                    "kickoff",
                    &json!({ "pitch": pitch, "redo": true }),
                )?;
                Ok(format!("restarted kickoff for {p} (run #{run_id})"))
            }
        }
        "set_account_limits" => {
            let name = required(action, "name")?;
            let lock = core.repo_lock("@machine")?;
            let _g = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut cfg = MachineConfig::load(&core.home)?;
            let acc = cfg.accounts.get_mut(name).context("unknown account")?;
            if let Some(r) = action["reserve"].as_f64() {
                acc.reserve = r.clamp(0.0, 0.9);
            }
            if action.get("monthly_cap_usd").is_some() {
                acc.monthly_cap_usd = action["monthly_cap_usd"].as_f64();
            }
            if let Some(b) = action["window_budget"].as_u64() {
                let first = acc.windows.first().cloned().unwrap_or_else(|| "5h".into());
                acc.guess.insert(first, b as f64);
            }
            cfg.save(&core.home)?;
            Ok(format!("updated account {name}"))
        }
        "set_project_route" | "set_routing" => {
            let p = require_proj()?;
            let stage = required(action, "stage")?;
            let workers = if !action["workers"].is_null() {
                action["workers"].clone()
            } else if !action["chain"].is_null() {
                action["chain"].clone()
            } else {
                action["models"].clone()
            };
            dispatch(
                core,
                "set_project_route",
                &json!({ "project": p, "stage": stage, "workers": workers }),
            )?;
            Ok(format!("{p}:{stage} route updated"))
        }
        "set_voice_config" => {
            let mut params = action.clone();
            if let Some(obj) = params.as_object_mut() {
                obj.remove("type");
                obj.remove("api_key");
            }
            dispatch(core, "save_voice_config", &params)?;
            Ok("voice dictation config updated".into())
        }
        "set_image_gen_config" => {
            let mut params = action.clone();
            if let Some(obj) = params.as_object_mut() {
                obj.remove("type");
                obj.remove("api_key");
            }
            dispatch(core, "save_image_gen_config", &params)?;
            Ok("image generation config updated".into())
        }
        "pause_project" => {
            let p = require_proj()?;
            dispatch(core, "pause", &json!({ "project": p }))?;
            Ok(format!("paused {p}"))
        }
        "resume_project" => {
            let p = require_proj()?;
            dispatch(core, "resume", &json!({ "project": p, "immediate": true }))?;
            Ok(format!("resumed {p}"))
        }
        "add_idea" => {
            let p = require_proj()?;
            let r = dispatch(
                core,
                "new_item",
                &json!({
                    "project": p,
                    "title": required(action, "title")?,
                    "body": action["body"].as_str().unwrap_or(""),
                    "kind": "idea"
                }),
            )?;
            Ok(format!(
                "added {} in {p}",
                r["id"].as_str().unwrap_or("idea")
            ))
        }
        "approve_idea" => {
            let p = require_proj()?;
            let id = required(action, "id")?;
            match dispatch(core, "approve_idea", &json!({ "project": p, "id": id })) {
                Ok(_) => Ok(format!("approved {id} in {p}")),
                Err(e) if e.to_string().contains("already queued") => {
                    Ok(format!("{id} in {p} is already approved & queued"))
                }
                Err(e) => Err(e),
            }
        }
        "drop_item" => {
            let p = require_proj()?;
            let id = required(action, "id")?;
            dispatch(core, "drop_item", &json!({ "project": p, "id": id }))?;
            Ok(format!("dropped {id} in {p}"))
        }
        "delete_item" => {
            let p = require_proj()?;
            let id = required(action, "id")?;
            dispatch(core, "delete_item", &json!({ "project": p, "id": id }))?;
            Ok(format!("deleted {id} in {p}"))
        }
        "move_item" => {
            let p = require_proj()?;
            let id = required(action, "id")?;
            let status = required(action, "status")?;
            dispatch(
                core,
                "move_item",
                &json!({ "project": p, "id": id, "status": status, "reason": "Updated via Holt Command" }),
            )?;
            Ok(format!("moved {id} → {status}"))
        }
        "propose_wave" => {
            let p = require_proj()?;
            match dispatch(core, "propose_wave", &json!({ "project": p })) {
                Ok(_) => Ok(format!("queued next-wave research for {p}")),
                Err(e) if e.to_string().contains("already queued") => {
                    Ok(format!("next-wave research is already running for {p}"))
                }
                Err(e) => Err(e),
            }
        }
        "evolve_blueprint" => {
            let p = require_proj()?;
            let reason = action["reason"].as_str().unwrap_or("");
            let r = dispatch(
                core,
                "evolve_blueprint",
                &json!({ "project": p, "reason": reason }),
            )?;
            Ok(format!(
                "started living blueprint, UI spec & direction evolution (run #{}) for {p}",
                r["run"].as_i64().unwrap_or(0)
            ))
        }
        "start_run" => {
            let id = action["id"]
                .as_i64()
                .or_else(|| action["run_id"].as_i64())
                .context("run id required")?;
            dispatch(core, "start_run", &json!({ "id": id }))?;
            Ok(format!("started run #{id}"))
        }
        "stop_run" => {
            let id = action["id"]
                .as_i64()
                .or_else(|| action["run_id"].as_i64())
                .context("run id required")?;
            dispatch(core, "stop_run", &json!({ "id": id }))?;
            Ok(format!("stopped run #{id}"))
        }
        "delete_run" => {
            let id = action["id"]
                .as_i64()
                .or_else(|| action["run_id"].as_i64())
                .context("run id required")?;
            dispatch(core, "delete_run", &json!({ "id": id }))?;
            Ok(format!("deleted run #{id}"))
        }
        "retry_need" | "park_need" => {
            let id = action["id"]
                .as_i64()
                .or_else(|| action["need_id"].as_i64())
                .context("need id required")?;
            let is_retry = typ == "retry_need";
            let row: Option<(String, Option<String>)> = core
                .store()?
                .db
                .query_row(
                    "SELECT kind, answered_at FROM needs_you WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((nkind, answered_at)) = row else {
                anyhow::bail!("need #{id} not found");
            };
            if answered_at.is_some() {
                return Ok(format!("need #{id} was already resolved"));
            }
            // Ensure shown_at is populated so `answer` accepts hidden/queued cards cleanly.
            let _ = core.store()?.db.execute(
                "UPDATE needs_you SET shown_at=coalesce(shown_at,?2) WHERE id=?1",
                params![id, now()],
            );
            let mapped_answer = if is_retry {
                match nkind.as_str() {
                    "conflict" => "rebase_retry",
                    "circuit_breaker" => "resume",
                    "budget_cap" => "clear_cap",
                    "direction" | "review" | "irreversible" | "health" => "approve",
                    _ => "retry",
                }
            } else {
                match nkind.as_str() {
                    "stalled" => "stop",
                    "circuit_breaker" | "budget_cap" => "dismiss",
                    _ => "park",
                }
            };
            let mut ans_payload = json!({ "id": id, "answer": mapped_answer });
            if mapped_answer == "park" {
                ans_payload["note"] = json!(action["note"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Parked via Holt Command"));
            }
            dispatch(core, "answer", &ans_payload)?;
            Ok(format!("resolved need #{id} ({mapped_answer})"))
        }
        "start_dev_server" => {
            let p = require_proj()?;
            let srv = dispatch(core, "start_dev_server", &json!({ "project": p }))?;
            let url = srv["url"].as_str().unwrap_or("starting…");
            Ok(format!("started dev server for {p} ({url})"))
        }
        "stop_dev_server" => {
            let p = require_proj()?;
            let r = dispatch(core, "stop_dev_server", &json!({ "project": p }))?;
            Ok(format!(
                "stopped dev server for {p} ({} stopped)",
                r["stopped"].as_u64().unwrap_or(0)
            ))
        }
        "open_browser" => {
            let p = require_proj()?;
            let srv = dispatch(core, "start_dev_server", &json!({ "project": p }))?;
            if let Some(url) = srv["url"].as_str() {
                dispatch(core, "open_url", &json!({ "url": url }))?;
                Ok(format!("opened {url}"))
            } else {
                Ok(format!("started dev server for {p}"))
            }
        }
        "deploy" => {
            let p = require_proj()?;
            dispatch(
                core,
                "deploy_project",
                &json!({
                    "project": p,
                    "provider": action["provider"].as_str().unwrap_or("auto"),
                    "prod": action["prod"].as_bool().unwrap_or(false),
                }),
            )?;
            Ok(format!("triggered deploy for {p}"))
        }
        "provision_db" => {
            let p = require_proj()?;
            dispatch(
                core,
                "provision_db",
                &json!({
                    "project": p,
                    "provider": action["provider"].as_str().unwrap_or("neon"),
                }),
            )?;
            Ok(format!("triggered db setup for {p}"))
        }
        "run_command" => {
            let p = require_proj()?;
            let cmd = required(action, "command")?;
            dispatch(
                core,
                "terminal_run",
                &json!({
                    "project": p,
                    "command": cmd,
                    "label": action["label"].as_str().unwrap_or("Command"),
                }),
            )?;
            Ok(format!("ran `{cmd}` in {p}"))
        }
        "save_memory" => {
            let p = require_proj()?;
            let note = required(action, "note")?;
            dispatch(
                core,
                "save_memory",
                &json!({ "project": p, "note": note, "source": "assistant" }),
            )?;
            Ok(format!("saved memory note for {p}"))
        }
        _ => anyhow::bail!("unsupported action `{typ}`"),
    })();

    match res {
        Ok(summary) => json!({ "type": typ, "ok": true, "summary": summary }),
        Err(e) => json!({ "type": typ, "ok": false, "summary": e.to_string() }),
    }
}

fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let clean = tag.trim().trim_start_matches('v');
    let mut parts = clean.split('.').map(|s| s.parse::<u64>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => latest.trim() != current.trim() && !latest.trim().is_empty(),
    }
}

fn locate_holt_repo() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(env_repo) = std::env::var("HOLT_REPO") {
        candidates.push(PathBuf::from(env_repo));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd);
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join("holt-software-factory"));
    }
    candidates
        .into_iter()
        .find(|p| p.join("scripts/update-app.sh").exists() && p.join(".git").exists())
}

fn check_git_commits_behind(repo: &Path) -> Option<(u64, String, String)> {
    let _ = std::process::Command::new("git")
        .args(["fetch", "-q", "origin", "main"])
        .current_dir(repo)
        .output();
    let count_out = std::process::Command::new("git")
        .args(["rev-list", "--count", "HEAD..origin/main"])
        .current_dir(repo)
        .output()
        .ok()?;
    let behind: u64 = String::from_utf8_lossy(&count_out.stdout)
        .trim()
        .parse()
        .ok()?;
    let local_sha = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(repo)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let remote_sha = std::process::Command::new("git")
        .args(["rev-parse", "--short", "origin/main"])
        .current_dir(repo)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    Some((behind, local_sha, remote_sha))
}

fn trigger_self_update(home: &Path) -> Result<Value> {
    if let Some(repo) = locate_holt_repo() {
        let log_path = home.join("update.log");
        let script = repo.join("scripts/update-app.sh");
        let cmd = format!(
            "nohup bash {} > {} 2>&1 &",
            shell_quote(&script.display().to_string()),
            shell_quote(&log_path.display().to_string())
        );
        let status = std::process::Command::new("sh")
            .args(["-c", &cmd])
            .current_dir(&repo)
            .status()
            .context("failed to start update script")?;
        ensure!(status.success(), "update script could not be launched");
        return Ok(json!({
            "started": true,
            "mode": "git_rebuild",
            "repo": repo.display().to_string(),
            "log": log_path.display().to_string(),
        }));
    }
    // Binary-only macOS install without a local git clone: download the GitHub Release zip,
    // verify SHA-256 when provided, strip quarantine, and swap Holt.app with backup/rollback.
    let info = check_github_update();
    let dl_url = info["download_url"]
        .as_str()
        .filter(|u| u.starts_with("https://") && u.ends_with(".zip"))
        .context("local Holt repo not found and no prebuilt .zip asset on the latest release")?;
    let sha_url = info["sha256_url"]
        .as_str()
        .filter(|u| u.starts_with("https://"))
        .unwrap_or("");
    let latest_tag = info["latest"].as_str().unwrap_or("latest");
    let log_path = home.join("update.log");
    let verify_step = if !sha_url.is_empty() {
        format!(
            "echo '[update] Verifying SHA-256 checksum...'; \
             curl -fsSL {} -o \"$tmp/Holt.zip.sha256\"; \
             expected=$(awk '{{print $1}}' \"$tmp/Holt.zip.sha256\"); \
             actual=$(shasum -a 256 \"$tmp/Holt.zip\" | awk '{{print $1}}'); \
             if [ \"$expected\" != \"$actual\" ]; then echo \"[update] ERROR: SHA-256 mismatch (expected $expected, got $actual)\"; exit 1; fi; ",
            shell_quote(sha_url)
        )
    } else {
        String::new()
    };
    let script = format!(
        "set -eu; echo \"[update] Starting Holt update to {}...\"; \
         tmp=$(mktemp -d /tmp/holt-upd.XXXXXX); trap 'rm -rf \"$tmp\"' EXIT; \
         echo \"[update] Downloading {}...\"; \
         curl -fsSL {} -o \"$tmp/Holt.zip\"; {verify_step}\
         echo '[update] Extracting Holt.app...'; \
         ditto -xk \"$tmp/Holt.zip\" \"$tmp/ext\"; \
         app=$(find \"$tmp/ext\" -maxdepth 3 -name 'Holt.app' | head -n 1); \
         if [ -z \"$app\" ]; then echo '[update] ERROR: Holt.app not found in zip archive'; exit 1; fi; \
         dest=\"/Applications/Holt.app\"; \
         if [ ! -w /Applications ]; then mkdir -p \"$HOME/Applications\"; dest=\"$HOME/Applications/Holt.app\"; fi; \
         echo \"[update] Installing to $dest...\"; \
         bak=\"$tmp/Holt.app.bak\"; \
         if [ -d \"$dest\" ]; then cp -R \"$dest\" \"$bak\"; fi; \
         rm -rf \"$dest\"; \
         if ! cp -R \"$app\" \"$dest\"; then echo '[update] ERROR: copy failed, rolling back'; if [ -d \"$bak\" ]; then cp -R \"$bak\" \"$dest\"; fi; exit 1; fi; \
         xattr -dr com.apple.quarantine \"$dest\" >/dev/null 2>&1 || true; \
         echo '[update] Relaunching Holt...'; \
         pkill -f 'Holt.app/Contents/MacOS/Holt' >/dev/null 2>&1 || true; \
         sleep 1; \
         open -a \"$dest\"; \
         echo '[update] DONE: Relaunched Holt successfully.'; \
         (sleep 1; launchctl kickstart -k \"gui/$(id -u)/dev.holt.foreman\" >/dev/null 2>&1 || true) &",
        latest_tag,
        dl_url,
        shell_quote(dl_url)
    );
    let cmd = format!(
        "nohup sh -c {} > {} 2>&1 </dev/null &",
        shell_quote(&script),
        shell_quote(&log_path.display().to_string())
    );
    let status = std::process::Command::new("sh")
        .args(["-c", &cmd])
        .status()
        .context("failed to launch zip self-updater")?;
    ensure!(status.success(), "zip self-updater could not be launched");
    Ok(json!({
        "started": true,
        "mode": "release_zip",
        "latest": latest_tag,
        "log": log_path.display().to_string(),
    }))
}

fn read_update_status(home: &Path) -> Value {
    let log_path = home.join("update.log");
    let text = std::fs::read_to_string(&log_path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let tail: Vec<&str> = lines.iter().rev().take(12).rev().copied().collect();
    let failed = lines
        .iter()
        .any(|l| l.contains("ERROR:") || l.contains("curl:") || l.contains("failed"));
    let done = lines.iter().any(|l| l.contains("DONE:"));
    json!({
        "ok": true,
        "done": done,
        "failed": failed,
        "lines": tail,
        "last_line": tail.last().copied().unwrap_or(""),
    })
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

fn check_github_update() -> Value {
    let current = env!("CARGO_PKG_VERSION");
    let repo = "eiffelcsy/holt-software-factory";
    let local_repo = locate_holt_repo();
    let can_self_update = local_repo.is_some();

    if let Some(ref rpath) = local_repo {
        if let Some((behind, local_sha, remote_sha)) = check_git_commits_behind(rpath) {
            if behind > 0 {
                return json!({
                    "ok": true,
                    "current": local_sha,
                    "latest": remote_sha,
                    "behind": behind,
                    "update_available": true,
                    "can_self_update": true,
                    "note": format!("{behind} new commit{} available on origin/main ({local_sha} → {remote_sha}).", if behind == 1 { "" } else { "s" }),
                    "release_url": format!("https://github.com/{repo}/commits/main"),
                    "source": "git_main",
                });
            }
        }
    }

    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let out = std::process::Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            "8",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: Holt-App",
            &api_url,
        ])
        .output();
    if let Ok(o) = out {
        if o.status.success() {
            if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) {
                if let Some(tag) = v["tag_name"].as_str() {
                    let assets = v["assets"].as_array();
                    // Prefer .zip asset first (used by one-click self-updater) before falling back to .dmg.
                    let chosen_asset = assets.and_then(|arr| {
                        arr.iter()
                            .find(|a| a["name"].as_str().unwrap_or("").ends_with(".zip"))
                            .or_else(|| {
                                arr.iter()
                                    .find(|a| a["name"].as_str().unwrap_or("").ends_with(".dmg"))
                            })
                    });
                    let asset_name = chosen_asset.and_then(|a| a["name"].as_str()).unwrap_or("");
                    let asset_url = chosen_asset
                        .and_then(|a| a["browser_download_url"].as_str())
                        .map(String::from)
                        .or_else(|| v["html_url"].as_str().map(String::from));
                    let expected_sha_name = format!("{asset_name}.sha256");
                    let sha256_url = assets.and_then(|arr| {
                        arr.iter()
                            .find(|a| a["name"].as_str() == Some(expected_sha_name.as_str()))
                            .or_else(|| {
                                arr.iter()
                                    .find(|a| a["name"].as_str().unwrap_or("").ends_with(".sha256"))
                            })
                            .and_then(|a| a["browser_download_url"].as_str())
                            .map(String::from)
                    });
                    let newer = is_newer_version(current, tag);
                    let zip_self_update = asset_url
                        .as_deref()
                        .is_some_and(|u| u.starts_with("https://") && u.ends_with(".zip"));
                    return json!({
                        "ok": true,
                        "current": current,
                        "latest": tag,
                        "update_available": newer,
                        "can_self_update": can_self_update || zip_self_update,
                        "download_url": asset_url,
                        "sha256_url": sha256_url,
                        "release_url": v["html_url"].as_str(),
                        "source": "github_release",
                    });
                }
            }
        }
    }
    json!({
        "ok": true,
        "current": current,
        "latest": current,
        "update_available": false,
        "can_self_update": can_self_update,
        "download_url": format!("https://github.com/{repo}/releases"),
        "release_url": format!("https://github.com/{repo}/releases"),
        "note": "Up to date with origin/main.",
        "source": "none",
    })
}

fn which_exists(bin: &str) -> bool {
    std::process::Command::new("sh")
        .args(["-c", &format!("command -v {bin} >/dev/null 2>&1")])
        .status()
        .is_ok_and(|s| s.success())
}

fn dir_size_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(rd) = std::fs::read_dir(path) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total = total.saturating_add(dir_size_bytes(&p));
            } else if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

fn run_system_doctor(core: &Foreman) -> Value {
    let cfg = MachineConfig::load(&core.home).unwrap_or_default();
    let mut checks = Vec::new();

    let git_ok = which_exists("git");
    let git_name = std::process::Command::new("git")
        .args(["config", "--global", "user.name"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let git_email = std::process::Command::new("git")
        .args(["config", "--global", "user.email"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    checks.push(json!({
        "id": "git",
        "label": "Git & identity",
        "status": if git_ok && !git_name.is_empty() && !git_email.is_empty() { "ok" } else if git_ok { "warn" } else { "err" },
        "detail": if !git_ok {
            "git not found on PATH".to_string()
        } else if git_name.is_empty() || git_email.is_empty() {
            "git installed, set user.name and user.email".to_string()
        } else {
            format!("{git_name} <{git_email}>")
        },
        "hint": if git_name.is_empty() || git_email.is_empty() {
            Some("git config --global user.name \"You\" && git config --global user.email \"you@example.com\"")
        } else {
            None
        }
    }));

    for (bin, label, required, hint) in [
        (
            "agy",
            "Antigravity CLI (agy)",
            false,
            "Symlink agy into ~/.local/bin/agy or add its directory to PATH",
        ),
        ("codex", "Codex CLI", false, "npm i -g @openai/codex"),
        (
            "claude",
            "Claude Code CLI",
            false,
            "npm i -g @anthropic-ai/claude-code",
        ),
        (
            "gh",
            "GitHub CLI (gh)",
            false,
            "brew install gh && gh auth login",
        ),
        ("ffmpeg", "ffmpeg (video QA)", false, "brew install ffmpeg"),
        (
            "curl",
            "curl (API & media)",
            true,
            "Install curl for OpenAI-compatible API calls",
        ),
    ] {
        let ok = which_exists(bin);
        checks.push(json!({
            "id": bin,
            "label": label,
            "status": if ok { "ok" } else if required { "err" } else { "warn" },
            "detail": if ok { "found on PATH" } else { "not found" },
            "hint": if ok { None } else { Some(hint) }
        }));
    }

    let enabled_count = cfg.agents.values().filter(|a| a.enabled).count();
    checks.push(json!({
        "id": "models",
        "label": "Enabled models",
        "status": if enabled_count > 0 { "ok" } else { "err" },
        "detail": format!("{enabled_count} enabled ({} connected)", cfg.agents.len()),
        "hint": if enabled_count == 0 { Some("Enable a CLI preset or add an API gateway in Models") } else { None }
    }));

    let home_mb = (dir_size_bytes(&core.home) as f64) / (1024.0 * 1024.0);
    checks.push(json!({
        "id": "disk",
        "label": "Holt state (~/.holt)",
        "status": if home_mb < 500.0 { "ok" } else { "warn" },
        "detail": format!("{home_mb:.1} MB · {} project(s)", cfg.projects.len()),
        "hint": None::<&str>
    }));

    let ok_n = checks.iter().filter(|c| c["status"] == "ok").count();
    let warn_n = checks.iter().filter(|c| c["status"] == "warn").count();
    let err_n = checks.iter().filter(|c| c["status"] == "err").count();

    json!({
        "checks": checks,
        "summary": { "ok": ok_n, "warn": warn_n, "err": err_n },
        "home_mb": (home_mb * 10.0).round() / 10.0,
    })
}

fn export_sanitized_settings(cfg: &MachineConfig) -> Value {
    let mut agents_out = serde_json::Map::new();
    for (name, a) in &cfg.agents {
        agents_out.insert(
            name.clone(),
            json!({
                "enabled": a.enabled,
                "stages": a.stages,
                "vision": a.vision,
                "reasoning_effort": a.reasoning_effort,
                "context_window": a.context_window,
                "max_output_tokens": a.max_output_tokens,
                "max_turns": a.max_turns,
                "models": a.models,
                "model_overrides": a.model_overrides,
                "hide_from_stages": a.hide_from_stages,
            }),
        );
    }
    json!({
        "schema": "holt-settings-v1",
        "autonomy": cfg.autonomy,
        "limits": cfg.limits,
        "accounts": cfg.accounts,
        "hidden_models": cfg.hidden_models,
        "agents": agents_out,
        "image_gen": {
            "provider": cfg.image_gen.provider,
            "agent": cfg.image_gen.agent,
            "base_url": cfg.image_gen.base_url,
            "model": cfg.image_gen.model,
            "size": cfg.image_gen.size,
        },
        "voice": {
            "enabled": cfg.voice.enabled,
            "agent": cfg.voice.agent,
            "base_url": cfg.voice.base_url,
            "model": cfg.voice.model,
            "language": cfg.voice.language,
        },
        "appearance": cfg.appearance,
        "safety": cfg.safety,
        "notifications": cfg.notifications,
    })
}

fn import_sanitized_settings(cfg: &mut MachineConfig, payload: &Value) -> Result<Vec<String>> {
    let mut applied = Vec::new();
    if let Some(lim) = payload.get("limits") {
        if let Ok(parsed) = serde_json::from_value::<config::Limits>(lim.clone()) {
            cfg.limits = parsed;
            applied.push("limits".into());
        }
    }
    if let Some(aut) = payload.get("autonomy") {
        if let Ok(parsed) = serde_json::from_value::<config::Autonomy>(aut.clone()) {
            cfg.autonomy = parsed;
            applied.push("autonomy".into());
        }
    }
    if let Some(hm) = payload.get("hidden_models") {
        if let Ok(parsed) =
            serde_json::from_value::<std::collections::BTreeMap<String, Vec<String>>>(hm.clone())
        {
            cfg.hidden_models = parsed;
            applied.push("hidden_models".into());
        }
    }
    if let Some(ig) = payload.get("image_gen").and_then(Value::as_object) {
        if let Some(p) = ig.get("provider").and_then(Value::as_str) {
            if matches!(p, "agy" | "api") {
                cfg.image_gen.provider = p.to_string();
            }
        }
        if let Some(v) = ig.get("agent") {
            cfg.image_gen.agent = v.as_str().filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(v) = ig.get("base_url") {
            cfg.image_gen.base_url = v.as_str().filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(v) = ig.get("model") {
            cfg.image_gen.model = v.as_str().filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(v) = ig.get("size") {
            cfg.image_gen.size = v.as_str().filter(|s| !s.is_empty()).map(String::from);
        }
        applied.push("image_gen".into());
    }
    if let Some(vc) = payload.get("voice").and_then(Value::as_object) {
        if let Some(e) = vc.get("enabled").and_then(Value::as_bool) {
            cfg.voice.enabled = e;
        }
        if let Some(v) = vc.get("agent") {
            cfg.voice.agent = v.as_str().filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(v) = vc.get("base_url") {
            cfg.voice.base_url = v.as_str().filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(v) = vc.get("model") {
            cfg.voice.model = v.as_str().filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(v) = vc.get("language") {
            cfg.voice.language = v.as_str().filter(|s| !s.is_empty()).map(String::from);
        }
        applied.push("voice".into());
    }
    if let Some(app) = payload.get("appearance") {
        if let Ok(parsed) = serde_json::from_value::<config::AppearanceConfig>(app.clone()) {
            cfg.appearance = parsed;
            applied.push("appearance".into());
        }
    }
    if let Some(sf) = payload.get("safety") {
        if let Ok(parsed) = serde_json::from_value::<config::SafetyConfig>(sf.clone()) {
            cfg.safety = parsed;
            applied.push("safety".into());
        }
    }
    if let Some(nf) = payload.get("notifications") {
        if let Ok(parsed) = serde_json::from_value::<config::NotificationConfig>(nf.clone()) {
            cfg.notifications = parsed;
            applied.push("notifications".into());
        }
    }
    if let Some(agents) = payload.get("agents").and_then(Value::as_object) {
        let mut updated_any = false;
        for (name, val) in agents {
            if let Some(a) = cfg.agents.get_mut(name) {
                if let Some(en) = val.get("enabled").and_then(Value::as_bool) {
                    a.enabled = en;
                }
                if let Some(v) = val.get("vision") {
                    a.vision = v.as_bool();
                }
                if let Some(v) = val.get("reasoning_effort") {
                    a.reasoning_effort = v.as_str().filter(|s| !s.is_empty()).map(String::from);
                }
                if let Some(v) = val.get("context_window") {
                    a.context_window = v.as_u64();
                }
                if let Some(v) = val.get("max_output_tokens") {
                    a.max_output_tokens = v.as_u64();
                }
                if let Some(v) = val.get("max_turns") {
                    a.max_turns = v.as_u64();
                }
                updated_any = true;
            }
        }
        if updated_any {
            applied.push("agents".into());
        }
    }
    Ok(applied)
}

fn build_diagnostics_bundle(core: &Foreman) -> Result<Value> {
    let cfg = MachineConfig::load(&core.home).unwrap_or_default();
    let doctor = run_system_doctor(core);
    let settings = export_sanitized_settings(&cfg);
    let mut recent_runs = Vec::new();
    let mut recent_events = Vec::new();
    if let Ok(store) = core.store() {
        for r in store.runs(false).unwrap_or_default().into_iter().take(40) {
            recent_runs.push(json!({
                "id": r.id,
                "project": r.project,
                "item": r.item,
                "stage": r.stage,
                "agent": r.agent,
                "status": r.status,
                "started": r.started,
                "ended": r.ended,
            }));
        }
        if let Ok(mut q) = store
            .db
            .prepare("SELECT at,project,run,kind,detail FROM event ORDER BY id DESC LIMIT 60")
        {
            if let Ok(rows) = q.query_map([], |r| {
                Ok(json!({
                    "at": r.get::<_, String>(0)?,
                    "project": r.get::<_, Option<String>>(1)?,
                    "run": r.get::<_, Option<i64>>(2)?,
                    "kind": r.get::<_, String>(3)?,
                    "detail": r.get::<_, Option<String>>(4)?,
                }))
            }) {
                for row in rows.flatten() {
                    recent_events.push(row);
                }
            }
        }
    }
    Ok(json!({
        "generated_at": crate::state::now(),
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "summary": doctor["summary"],
        "doctor": doctor,
        "settings": settings,
        "recent_runs": recent_runs,
        "recent_events": recent_events,
    }))
}

fn encode_base64_simple(bytes: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TBL[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TBL[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TBL[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn list_wallpapers(home: &Path) -> Vec<String> {
    let dir = home.join("wallpapers");
    let mut files = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let valid_ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .is_some_and(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp"));
            if valid_ext {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    files.push(name.to_string());
                }
            }
        }
    }
    files.sort();
    files.reverse();
    files
}

fn get_appearance_payload(home: &Path) -> Result<Value> {
    let cfg = MachineConfig::load(home)?;
    let app = &cfg.appearance;
    let wallpapers = list_wallpapers(home);
    let mut active_name = app.active_wallpaper.clone();
    let wallpaper_data_url = active_name.as_deref().and_then(|name| {
        if name.contains('/') || name.contains("..") {
            return None;
        }
        let path = home.join("wallpapers").join(name);
        let bytes = std::fs::read(&path).ok()?;
        let mime = match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("png") => "image/png",
            Some("webp") => "image/webp",
            _ => "image/jpeg",
        };
        Some(format!(
            "data:{mime};base64,{}",
            encode_base64_simple(&bytes)
        ))
    });
    if wallpaper_data_url.is_none() {
        active_name = None;
    }
    Ok(json!({
        "preset": app.preset,
        "panel_blur": app.panel_blur,
        "main_blur": app.main_blur,
        "tint": app.tint,
        "tone": app.tone,
        "active_wallpaper": active_name,
        "wallpapers": wallpapers,
        "wallpaper_data_url": wallpaper_data_url,
    }))
}

struct StaleHealth {
    worktrees: Vec<(String, PathBuf, u64)>,
    files: Vec<(PathBuf, u64)>,
    home_bytes: u64,
}

fn collect_stale_health(core: &Foreman) -> Result<StaleHealth> {
    let mut active_wt = std::collections::HashSet::new();
    if let Ok(store) = core.store() {
        if let Ok(mut q) = store.db.prepare(
            "SELECT project, branch FROM run WHERE status = 'running' AND branch IS NOT NULL",
        ) {
            if let Ok(rows) =
                q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            {
                for row in rows.flatten() {
                    active_wt.insert((row.0, row.1.replace('/', "-")));
                }
            }
        }
    }
    let mut stale_worktrees = Vec::new();
    let wt_root = core.home.join("worktrees");
    if let Ok(proj_dirs) = std::fs::read_dir(&wt_root) {
        for p_entry in proj_dirs.flatten() {
            let p_path = p_entry.path();
            if !p_path.is_dir() {
                continue;
            }
            let Some(proj_name) = p_path
                .file_name()
                .and_then(|s| s.to_str())
                .map(String::from)
            else {
                continue;
            };
            if let Ok(wt_dirs) = std::fs::read_dir(&p_path) {
                for w_entry in wt_dirs.flatten() {
                    let w_path = w_entry.path();
                    if !w_path.is_dir() {
                        continue;
                    }
                    let Some(wt_name) = w_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(String::from)
                    else {
                        continue;
                    };
                    if !active_wt.contains(&(proj_name.clone(), wt_name.clone())) {
                        let bytes = dir_size_bytes(&w_path);
                        stale_worktrees.push((format!("{proj_name}/{wt_name}"), w_path, bytes));
                    }
                }
            }
        }
    }
    stale_worktrees.sort_by(|a, b| a.0.cmp(&b.0));

    let mut stale_files = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&core.home) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let is_diag = name.starts_with("diagnostics-") && name.ends_with(".json");
            let is_upd_log = name == "update.log";
            if is_diag || is_upd_log {
                let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                stale_files.push((p, bytes));
            }
        }
    }
    let home_bytes = dir_size_bytes(&core.home);
    Ok(StaleHealth {
        worktrees: stale_worktrees,
        files: stale_files,
        home_bytes,
    })
}

fn run_health_scan(core: &Foreman) -> Result<Value> {
    let stale = collect_stale_health(core)?;
    let reclaim_bytes: u64 = stale
        .worktrees
        .iter()
        .map(|(_, _, b)| *b)
        .sum::<u64>()
        .saturating_add(stale.files.iter().map(|(_, b)| *b).sum::<u64>());
    let wt_labels: Vec<String> = stale.worktrees.into_iter().map(|(l, _, _)| l).collect();
    let to_mb = |b: u64| ((b as f64) / (1024.0 * 1024.0) * 100.0).round() / 100.0;
    Ok(json!({
        "stale_worktrees": wt_labels,
        "stale_diagnostics": stale.files.len(),
        "reclaimable_mb": to_mb(reclaim_bytes),
        "home_mb": to_mb(stale.home_bytes),
    }))
}

fn run_cleanup_health(core: &Foreman) -> Result<Value> {
    let stale = collect_stale_health(core)?;
    let stale_worktrees = stale.worktrees;
    let stale_files = stale.files;
    let mut removed_worktrees = 0usize;
    let mut removed_files = 0usize;
    let mut freed_bytes = 0u64;

    for (_, path, bytes) in stale_worktrees {
        if std::fs::remove_dir_all(&path).is_ok() {
            removed_worktrees += 1;
            freed_bytes = freed_bytes.saturating_add(bytes);
        }
    }
    if let Ok(store) = core.store() {
        if let Ok(mut q) = store.db.prepare("SELECT path FROM project") {
            if let Ok(rows) = q.query_map([], |r| r.get::<_, String>(0)) {
                for p in rows.flatten() {
                    let repo = PathBuf::from(p);
                    if repo.exists() {
                        let _ = git::git(&repo, &["worktree", "prune"]);
                    }
                }
            }
        }
    }
    for (path, bytes) in stale_files {
        if std::fs::remove_file(&path).is_ok() {
            removed_files += 1;
            freed_bytes = freed_bytes.saturating_add(bytes);
        }
    }
    let mut pruned_events = 0usize;
    let mut rotated_logs = 0usize;
    if let Ok(store) = core.store() {
        if let Ok((rot, pru)) = foreman::schedule::rotate_logs_and_prune_db(&core.home, &store, 30)
        {
            rotated_logs = rot;
            pruned_events = pru;
        }
        let _ = store
            .db
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;");
    }
    let freed_mb = ((freed_bytes as f64) / (1024.0 * 1024.0) * 100.0).round() / 100.0;
    Ok(json!({
        "removed_worktrees": removed_worktrees,
        "removed_files": removed_files,
        "rotated_logs": rotated_logs,
        "pruned_events": pruned_events,
        "freed_mb": freed_mb,
    }))
}

fn is_destructive_assistant_action(act: &Value) -> bool {
    matches!(
        act["type"].as_str().unwrap_or(""),
        "delete_project"
            | "remove_project"
            | "drop_item"
            | "delete_item"
            | "remove_connection"
            | "remove_custom_model"
            | "cleanup_health"
            | "stop_all_runs"
    )
}

#[cfg(test)]
mod custom_endpoint_tests {
    use super::custom_endpoint;
    #[test]
    fn accepts_base_urls_and_completion_endpoints() {
        for base in [
            "https://api.example",
            "https://api.example/v1",
            "https://api.example/v1/",
        ] {
            assert_eq!(
                custom_endpoint(base).unwrap(),
                "https://api.example/v1/chat/completions"
            );
        }
        assert_eq!(
            custom_endpoint("https://api.example/api/v2").unwrap(),
            "https://api.example/api/v2/chat/completions"
        );
        assert_eq!(
            custom_endpoint("https://api.example/v1/chat/completions").unwrap(),
            "https://api.example/v1/chat/completions"
        );
        for base in [
            "http://api.example",
            "https://user:password@api.example",
            "https://api.example?key=secret",
            "https://api.example/#secret",
        ] {
            assert!(custom_endpoint(base).is_err());
        }
    }
}

#[cfg(test)]
mod price_tests {
    use super::*;
    #[test]
    fn prices_need_both_numbers_and_blank_clears() {
        let p = price(&json!({"price_input":"0.27","price_output":1.1}))
            .unwrap()
            .unwrap();
        assert!((p.cost(1_000_000, 500_000) - 0.82).abs() < 1e-9);
        assert!(price(&json!({"price_input":"","price_output":""}))
            .unwrap()
            .is_none());
        assert!(price(&json!({"price_input":"1"})).is_err());
        assert!(price(&json!({"price_input":"-1","price_output":"1"})).is_err());
        assert!(price(&json!({"price_input":"x","price_output":"1"})).is_err());
    }
    #[test]
    fn stages_are_known_ordered_and_all_means_unrestricted() {
        assert_eq!(
            stages(&json!({"stages":["review","build"]})).unwrap(),
            Some(vec!["build".to_string(), "review".to_string()])
        );
        assert_eq!(stages(&json!({"stages":STAGES})).unwrap(), None);
        assert!(stages(&json!({"stages":[]})).is_err());
        assert!(stages(&json!({"stages":["deploy"]})).is_err());
        assert!(stages(&json!({})).is_err());
    }
    #[test]
    fn old_custom_and_opencode_connections_load_as_api() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("config.yaml"),
            "agents:\n  ds: {adapter: holt-agent-custom, accounts: [k], secret_ref: r}\n  oc: {adapter: holt-agent-opencode, accounts: [k], secret_ref: r2}\naccounts:\n  k: {windows: [1d]}\n",
        )
        .unwrap();
        let config = MachineConfig::load(home.path()).unwrap();
        assert_eq!(config.agents["ds"].adapter, "holt-agent-api");
        assert_eq!(config.agents["oc"].adapter, "holt-agent-api");
    }
    #[test]
    fn endpoint_models_url_and_response_parser_support_openai_and_ollama() {
        assert_eq!(
            models_endpoint_url("https://api.deepseek.com/v1").unwrap(),
            "https://api.deepseek.com/v1/models"
        );
        assert_eq!(
            models_endpoint_url("https://api.example.com/v1/chat/completions").unwrap(),
            "https://api.example.com/v1/models"
        );
        assert_eq!(
            models_endpoint_url("http://localhost:11434").unwrap(),
            "http://localhost:11434/v1/models"
        );
        assert_eq!(
            parse_models_response(
                r#"{"data":[{"id":"muse-glimmer-1.5"},{"id":"deepseek-chat"},{"id":"muse-glimmer-1.5"}]}"#
            ),
            vec!["deepseek-chat", "muse-glimmer-1.5"]
        );
        assert_eq!(
            parse_models_response(r#"{"models":[{"name":"llama3:8b"},{"name":"muse:latest"}]}"#),
            vec!["llama3:8b", "muse:latest"]
        );
        assert_eq!(
            parse_models_response(r#"["model-b","model-a"]"#),
            vec!["model-a", "model-b"]
        );
        assert!(models_endpoint_url("http://remote.example.com/v1").is_err());
    }
}

#[cfg(test)]
mod assistant_and_media_tests {
    use super::*;

    #[test]
    fn assistant_threads_migrate_legacy_and_persist() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        std::fs::write(
            home.join("assistant.json"),
            serde_json::to_string(&vec![json!({
                "id": 1,
                "role": "owner",
                "text": "Check status across all projects",
                "at": "2026-12-20T00:00:00Z"
            })])
            .unwrap(),
        )
        .unwrap();

        let threads = load_assistant_threads(home);
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0]["id"], "chat-legacy");
        assert_eq!(threads[0]["title"], "Check status across all projects");
        assert_eq!(threads[0]["messages"].as_array().unwrap().len(), 1);
        assert!(assistant_threads_path(home).exists());
    }

    #[test]
    fn parse_assistant_response_handles_fenced_and_plain_text() {
        let fenced = "```json\n{\"reply\":\"Done\",\"actions\":[{\"type\":\"unlock_all_limits\"}],\"ui_actions\":[]}\n```";
        let v = parse_assistant_response(fenced);
        assert_eq!(v["reply"], "Done");
        assert_eq!(v["actions"].as_array().unwrap().len(), 1);

        let plain = "All projects are idle.";
        let v2 = parse_assistant_response(plain);
        assert_eq!(v2["reply"], "All projects are idle.");
        assert!(v2["actions"].as_array().unwrap().is_empty());
    }

    #[test]
    fn daemon_version_and_media_config_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();

        let ver = dispatch(&core, "daemon_version", &json!({})).unwrap();
        assert_eq!(ver["protocol"], 2);
        assert!(ver["features"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "voice_api"));

        dispatch(
            &core,
            "save_voice_config",
            &json!({
                "enabled": true,
                "base_url": "http://localhost:8000/v1",
                "model": "whisper-large-v3-turbo",
                "language": "en"
            }),
        )
        .unwrap();
        let vs = dispatch(&core, "voice_status", &json!({})).unwrap();
        assert_eq!(vs["enabled"], true);
        assert_eq!(vs["ready"], true);
        assert_eq!(vs["model"], "whisper-large-v3-turbo");

        // Remote HTTP (non-localhost) must be rejected.
        assert!(dispatch(
            &core,
            "save_voice_config",
            &json!({ "enabled": true, "base_url": "http://example.com/v1" })
        )
        .is_err());

        dispatch(
            &core,
            "save_image_gen_config",
            &json!({
                "provider": "api",
                "base_url": "https://api.openai.com/v1",
                "model": "gpt-image-1",
                "size": "1536x1024"
            }),
        )
        .unwrap();
        let ig = dispatch(&core, "image_gen_status", &json!({})).unwrap();
        assert_eq!(ig["provider"], "api");
        assert_eq!(ig["model"], "gpt-image-1");
        assert_eq!(ig["size"], "1536x1024");
    }

    #[test]
    fn doctor_diagnostics_and_settings_backup_exclude_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();

        let doc = dispatch(&core, "doctor", &json!({})).unwrap();
        assert!(doc["checks"].as_array().unwrap().len() >= 8);
        assert!(doc["summary"]["ok"].is_u64());

        let diag = dispatch(&core, "diagnostics_export", &json!({})).unwrap();
        let diag_path = std::path::PathBuf::from(diag["path"].as_str().unwrap());
        assert!(diag_path.exists());
        let diag_text = std::fs::read_to_string(&diag_path).unwrap();
        assert!(!diag_text.contains("secret_ref"));

        let exported = dispatch(&core, "export_settings", &json!({})).unwrap();
        assert_eq!(exported["schema"], "holt-settings-v1");
        assert!(!exported.to_string().contains("secret_ref"));

        let imp = dispatch(
            &core,
            "import_settings",
            &json!({
                "settings": {
                    "limits": {
                        "max_parallel_runs": 12,
                        "verify_tries": 5,
                        "run_max_tokens": 0,
                        "run_timeout_seconds": 1800,
                        "auto_escalate": true,
                        "ask_frontier_max_calls": 2
                    },
                    "voice": {
                        "enabled": true,
                        "base_url": "http://localhost:8000/v1",
                        "model": "whisper-1"
                    }
                }
            }),
        )
        .unwrap();
        let applied = imp["applied"].as_array().unwrap();
        assert!(applied.iter().any(|x| x == "limits"));
        assert!(applied.iter().any(|x| x == "voice"));

        let cfg = MachineConfig::load(dir.path()).unwrap();
        assert_eq!(cfg.limits.max_parallel_runs, 12);
        assert_eq!(cfg.limits.ask_frontier_max_calls, 2);
        assert!(cfg.voice.enabled);
    }

    #[test]
    fn semver_update_comparison_works() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
    }

    #[test]
    fn price_cost_with_cache_handles_cached_and_fallback_rates() {
        let with_cache = config::Price {
            input: 3.0,
            output: 15.0,
            cached_input: Some(0.3),
        };
        let c1 = with_cache.cost_with_cache(1_000_000, 100_000, 500_000);
        assert!((c1 - 3.15).abs() < 1e-6);

        let without_cache = config::Price {
            input: 3.0,
            output: 15.0,
            cached_input: None,
        };
        let c2 = without_cache.cost_with_cache(1_000_000, 100_000, 500_000);
        assert!((c2 - 4.50).abs() < 1e-6);
    }

    #[test]
    fn transcribe_audio_hits_local_mock_endpoint() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 1024];
            let header_end = loop {
                let n = stream.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break buf.len();
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let hdr_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
            let content_len = hdr_str
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            while buf.len() < header_end + content_len {
                let n = stream.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = r#"{"text":"hello from mock"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        dispatch(
            &core,
            "save_voice_config",
            &json!({
                "enabled": true,
                "base_url": format!("http://127.0.0.1:{}/v1", addr.port()),
                "model": "whisper-1",
                "language": "en"
            }),
        )
        .unwrap();
        let audio_b64 = encode_base64_simple(b"RIFFmockwebm");
        let res = dispatch(
            &core,
            "transcribe_audio",
            &json!({ "audio_b64": audio_b64, "filename": "clip.webm" }),
        )
        .unwrap();
        assert_eq!(res["text"], "hello from mock");
        let _ = handle.join();
    }

    #[test]
    fn drop_item_rpc_resolves_needs_you_and_compacts_items() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(repo.join(".factory/items")).unwrap();
        std::fs::create_dir_all(repo.join(".factory/rules")).unwrap();
        assert!(std::process::Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        let _ = std::process::Command::new("git")
            .args(["config", "user.name", "holt-test"])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["config", "user.email", "holt@example.com"])
            .current_dir(&repo)
            .status();
        std::fs::write(repo.join(".factory/config.yaml"), "id_prefix: DM\n").unwrap();
        let _ = std::process::Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["commit", "-m", "init"])
            .current_dir(&repo)
            .status();

        let id1 = records::item::new(&repo, "One".into(), Kind::Idea, "test".into()).unwrap();
        let id2 = records::item::new(&repo, "Two".into(), Kind::Idea, "test".into()).unwrap();
        let id3 = records::item::new(&repo, "Three".into(), Kind::Idea, "test".into()).unwrap();
        assert_eq!(
            (id1.as_str(), id2.as_str(), id3.as_str()),
            ("DM-1", "DM-2", "DM-3")
        );

        let core = Foreman::open(&home).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO project(name,path,paused) VALUES(?1,?2,0)",
                params!["demo", repo.to_string_lossy().as_ref()],
            )
            .unwrap();
        core.store()
            .unwrap()
            .ask(
                "demo",
                "failed",
                Some("DM-2"),
                Some(1),
                &json!({"reason":"drop me"}),
            )
            .unwrap();
        core.store()
            .unwrap()
            .ask(
                "demo",
                "failed",
                Some("DM-3"),
                Some(1),
                &json!({"reason":"shift me"}),
            )
            .unwrap();
        core.store().unwrap().enqueue("demo", "DM-3", 1).unwrap();

        let res = dispatch(
            &core,
            "drop_item",
            &json!({ "project": "demo", "id": "DM-2" }),
        )
        .unwrap();
        assert_eq!(res["dropped"], "DM-2");
        assert_eq!(res["renames"]["DM-3"], "DM-2");
        assert!(!repo.join(".factory/items/DM-3.md").exists());
        assert!(repo.join(".factory/items/DM-2.md").exists());

        let store = core.store().unwrap();
        let unanswered_d3: i64 = store
            .db
            .query_row(
                "SELECT COUNT(*) FROM needs_you WHERE project='demo' AND item='DM-3' AND answered_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(unanswered_d3, 0);
        let shifted_ny: i64 = store
            .db
            .query_row(
                "SELECT COUNT(*) FROM needs_you WHERE project='demo' AND item='DM-2' AND answered_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(shifted_ny, 1);
        let shifted_run_item: String = store
            .db
            .query_row(
                "SELECT item FROM run WHERE project='demo' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(shifted_run_item, "DM-2");
    }

    #[test]
    fn appearance_and_wallpaper_library_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();

        let saved = dispatch(
            &core,
            "save_appearance",
            &json!({
                "preset": "temple",
                "panel_blur": 20,
                "main_blur": 8,
                "tint": 60,
                "tone": "cool"
            }),
        )
        .unwrap();
        assert_eq!(saved["tone"], "cool");
        assert_eq!(saved["panel_blur"], 20);
        assert_eq!(saved["main_blur"], 8);

        let b64 = encode_base64_simple(b"\x89PNG\r\n\x1a\nfake");
        let up = dispatch(
            &core,
            "upload_wallpaper",
            &json!({ "filename": "Stone.png", "data_b64": b64 }),
        )
        .unwrap();
        assert_eq!(up["preset"], "custom");
        let active = up["active_wallpaper"].as_str().unwrap().to_string();
        assert!(active.starts_with("stone-") && active.ends_with(".png"));
        assert!(up["wallpaper_data_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        assert_eq!(up["wallpapers"].as_array().unwrap().len(), 1);

        let del = dispatch(&core, "delete_wallpaper", &json!({ "name": active })).unwrap();
        assert!(del["active_wallpaper"].is_null());
        assert_eq!(del["preset"], "temple");
        assert!(del["wallpapers"].as_array().unwrap().is_empty());
    }

    #[test]
    fn health_scan_and_cleanup_remove_stale_worktrees_and_diagnostics() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let stale_wt = dir.path().join("worktrees/demo/feat-old");
        std::fs::create_dir_all(&stale_wt).unwrap();
        std::fs::write(stale_wt.join("artifact.bin"), vec![1u8; 4096]).unwrap();
        let diag = dir.path().join("diagnostics-999.json");
        std::fs::write(&diag, "{}").unwrap();
        let ulog = dir.path().join("update.log");
        std::fs::write(&ulog, "ok").unwrap();

        let scan = dispatch(&core, "health_scan", &json!({})).unwrap();
        assert_eq!(
            scan["stale_worktrees"].as_array().unwrap(),
            &vec![json!("demo/feat-old")]
        );
        assert!(scan["stale_diagnostics"].as_u64().unwrap() >= 2);

        let cleaned = dispatch(&core, "cleanup_health", &json!({})).unwrap();
        assert_eq!(cleaned["removed_worktrees"], 1);
        assert!(cleaned["removed_files"].as_u64().unwrap() >= 2);
        assert!(!stale_wt.exists());
        assert!(!diag.exists());
        assert!(!ulog.exists());
    }

    #[test]
    fn safety_notifications_budget_and_assistant_confirm_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();

        let sf = dispatch(
            &core,
            "save_safety_config",
            &json!({
                "block_destructive_commands": true,
                "sandbox_workers": true,
                "extra_blocked_patterns": "npm publish\ndocker push"
            }),
        )
        .unwrap();
        assert_eq!(sf["sandbox_workers"], true);
        assert_eq!(sf["extra_blocked_patterns"].as_array().unwrap().len(), 2);

        let nf = dispatch(
            &core,
            "save_notifications_config",
            &json!({
                "enabled": true,
                "on_needs_you": true,
                "on_stalled": true,
                "on_failed": true,
                "on_merged": true,
                "quiet_start_hour": 22,
                "quiet_end_hour": 8
            }),
        )
        .unwrap();
        assert_eq!(nf["on_merged"], true);
        let cfg = MachineConfig::load(dir.path()).unwrap();
        assert!(!cfg.notifications.allows("merged", 23));
        assert!(!cfg.notifications.allows("merged", 3));
        assert!(cfg.notifications.allows("merged", 12));

        let lim = dispatch(
            &core,
            "save_budget_limits",
            &json!({ "daily_spend_cap_usd": 15.5, "circuit_breaker_failures": 4 }),
        )
        .unwrap();
        assert_eq!(lim["daily_spend_cap_usd"], 15.5);
        assert_eq!(lim["circuit_breaker_failures"], 4);

        assert!(is_destructive_assistant_action(
            &json!({ "type": "delete_project" })
        ));
        assert!(is_destructive_assistant_action(
            &json!({ "type": "drop_item" })
        ));
        assert!(!is_destructive_assistant_action(
            &json!({ "type": "pause_project" })
        ));

        let old_ts = "2020-01-01T00:00:00Z";
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO event(at,kind,detail) VALUES(?1,'old','stale')",
                [old_ts],
            )
            .unwrap();
        let (_, pruned) =
            foreman::schedule::rotate_logs_and_prune_db(dir.path(), &core.store().unwrap(), 30)
                .unwrap();
        assert!(pruned >= 1);
    }

    #[test]
    fn command_chat_full_control_actions_and_safe_requeue() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(repo.join(".factory/items")).unwrap();
        assert!(std::process::Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        let _ = std::process::Command::new("git")
            .args(["config", "user.name", "holt-test"])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["config", "user.email", "holt@example.com"])
            .current_dir(&repo)
            .status();
        std::fs::write(repo.join(".factory/config.yaml"), "id_prefix: T\n").unwrap();
        std::fs::write(repo.join(".factory/direction.md"), "# Old\n").unwrap();
        let _ = std::process::Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["commit", "-q", "-m", "init"])
            .current_dir(&repo)
            .status();

        let core = Foreman::open(&home).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO project(name,path,paused) VALUES(?1,?2,0)",
                params!["demo", repo.to_string_lossy().as_ref()],
            )
            .unwrap();

        let r1 = execute_assistant_action(
            &core,
            Some("demo"),
            &json!({ "type": "set_limit", "daily_spend_cap_usd": 25.0, "circuit_breaker_failures": 5 }),
        );
        assert_eq!(r1["ok"], true);
        let r2 = execute_assistant_action(
            &core,
            Some("demo"),
            &json!({ "type": "update_direction", "content": "# New Direction\nShip fast.", "approve": true }),
        );
        assert_eq!(r2["ok"], true, "{r2}");
        let r3 = execute_assistant_action(
            &core,
            Some("demo"),
            &json!({ "type": "update_brief", "content": "# Brief\nSimple app." }),
        );
        assert_eq!(r3["ok"], true, "{r3}");
        assert!(repo.join(".factory/brief.md").exists());

        let r4 = execute_assistant_action(&core, Some("demo"), &json!({ "type": "health_scan" }));
        assert_eq!(r4["ok"], true);
        assert!(is_destructive_assistant_action(
            &json!({ "type": "remove_project" })
        ));
        assert!(is_destructive_assistant_action(
            &json!({ "type": "remove_custom_model" })
        ));

        let snap = assistant_context_snapshot(&core, Some("demo"));
        let prompt = assistant_system_prompt(&snap, "direct");
        assert!(prompt.contains("retry_run"));
        assert!(prompt.contains("update_direction"));
        assert!(prompt.contains("set_safety"));
        assert!(prompt.contains("settings"));

        // Safe requeue: missing item returns clear error when project has item records.
        let _ = records::item::new(&repo, "Keep".into(), Kind::Idea, "test".into()).unwrap();
        let run_id = core
            .store()
            .unwrap()
            .enqueue("demo", "MISSING-99", 1)
            .unwrap();
        let err = foreman::owner::requeue(&core, run_id, "retry", "retry", None).unwrap_err();
        assert!(err.to_string().contains("no longer exists"));

        // Safe requeue: stale branch on synthetic item clears branch and requeues cleanly.
        let syn_id = core
            .store()
            .unwrap()
            .enqueue("demo", "@research", 0)
            .unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET branch='holt/gone-branch', status='cancelled' WHERE id=?1",
                [syn_id],
            )
            .unwrap();
        foreman::owner::requeue(&core, syn_id, "retry", "retry", None).unwrap();
        let (st, br): (String, Option<String>) = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT status, branch FROM run WHERE id=?1",
                [syn_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(st, "queued");
        assert!(br.is_none());
    }

    #[test]
    fn restart_or_start_run_is_idempotent_and_adopts_active_sibling() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(repo.join(".factory/items")).unwrap();
        assert!(std::process::Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        let _ = std::process::Command::new("git")
            .args(["config", "user.name", "holt-test"])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["config", "user.email", "holt@example.com"])
            .current_dir(&repo)
            .status();
        std::fs::write(repo.join(".factory/config.yaml"), "id_prefix: T\n").unwrap();
        std::fs::write(repo.join(".factory/direction.md"), "# Test\n").unwrap();
        let _ = std::process::Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["commit", "-q", "-m", "init"])
            .current_dir(&repo)
            .status();

        let core = Foreman::open(&home).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO project(name,path,paused) VALUES(?1,?2,0)",
                params!["demo", repo.to_string_lossy().as_ref()],
            )
            .unwrap();
        let item_id =
            records::item::new(&repo, "Feature A".into(), Kind::Idea, "test".into()).unwrap();

        // Create a needs_owner run r1 and an already-queued sibling r2 for the same (project, item, step).
        let r1 = core.store().unwrap().enqueue("demo", &item_id, 1).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET status='needs_owner', summary='worker crashed' WHERE id=?1",
                [r1],
            )
            .unwrap();
        let r2 = core.store().unwrap().enqueue("demo", &item_id, 1).unwrap();
        let ts = now();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO needs_you(project,kind,item,step,payload,created,shown_at) VALUES('demo','failed',?1,1,?2,?3,?3)",
                params![item_id, json!({"run": r1, "report": "worker crashed"}).to_string(), ts],
            )
            .unwrap();

        // Calling restart_or_start_run on failed r1 must NOT fail with UNIQUE active_step conflict;
        // it must adopt active sibling r2 and close the open needs_you card.
        let active = foreman::owner::restart_or_start_run(
            &core,
            r1,
            "retry from copilot",
            "retry from copilot",
            None,
            true,
        )
        .unwrap();
        assert_eq!(active, r2);
        let open_needs: i64 = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT COUNT(*) FROM needs_you WHERE project='demo' AND answered_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(open_needs, 0);

        // Calling restart_or_start_run again on r2 (already queued) is idempotent.
        let again = foreman::owner::restart_or_start_run(
            &core,
            r2,
            "second click",
            "second click",
            None,
            false,
        )
        .unwrap();
        assert_eq!(again, r2);

        // start_run RPC and Command Chat retry_run also adopt cleanly without error.
        let rpc_res = dispatch(&core, "start_run", &json!({ "id": r1 })).unwrap();
        assert_eq!(rpc_res["ok"], true);
        assert_eq!(rpc_res["run"], r2);
        let chat_res = execute_assistant_action(
            &core,
            Some("demo"),
            &json!({ "type": "retry_run", "id": r1 }),
        );
        assert_eq!(chat_res["ok"], true, "{chat_res}");
    }

    #[test]
    fn diagnose_auto_fix_bumps_token_and_turn_budgets_and_requeues() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(repo.join(".factory/items")).unwrap();
        assert!(std::process::Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        let _ = std::process::Command::new("git")
            .args(["config", "user.name", "holt-test"])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["config", "user.email", "holt@example.com"])
            .current_dir(&repo)
            .status();
        std::fs::write(repo.join(".factory/config.yaml"), "id_prefix: T\n").unwrap();
        std::fs::write(repo.join(".factory/direction.md"), "# Test\n").unwrap();
        let _ = std::process::Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["commit", "-q", "-m", "init"])
            .current_dir(&repo)
            .status();

        let core = Foreman::open(&home).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO project(name,path,paused) VALUES(?1,?2,0)",
                params!["demo", repo.to_string_lossy().as_ref()],
            )
            .unwrap();
        let item_id =
            records::item::new(&repo, "Feature B".into(), Kind::Idea, "test".into()).unwrap();

        // Case 1: Token truncation failure -> Diagnose with auto_fix=true immediately fixes & requeues.
        let r_tok = core.store().unwrap().enqueue("demo", &item_id, 1).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET status='needs_owner', summary='worker output truncated at token limit' WHERE id=?1",
                [r_tok],
            )
            .unwrap();
        let need_tok: i64 = {
            let store = core.store().unwrap();
            let ts = now();
            store
                .db
                .execute(
                    "INSERT INTO needs_you(project,kind,item,step,payload,created,shown_at) VALUES('demo','failed',?1,1,?2,?3,?3)",
                    params![
                        item_id,
                        json!({"run": r_tok, "report": "worker output truncated at token limit"}).to_string(),
                        ts
                    ],
                )
                .unwrap();
            store.db.last_insert_rowid()
        };

        let res = dispatch(
            &core,
            "diagnose",
            &json!({ "need": need_tok, "auto_fix": true }),
        )
        .unwrap();
        assert_eq!(res["auto_fixed"], true, "{res}");
        assert_eq!(res["run"], r_tok);

        let status: String = core
            .store()
            .unwrap()
            .db
            .query_row("SELECT status FROM run WHERE id=?1", [r_tok], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "queued");

        let answered: Option<String> = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT answered_at FROM needs_you WHERE id=?1",
                [need_tok],
                |r| r.get(0),
            )
            .unwrap();
        assert!(answered.is_some());

        let req_raw =
            std::fs::read_to_string(home.join("requests").join(format!("{r_tok}.json"))).unwrap();
        let req_json: Value = serde_json::from_str(&req_raw).unwrap();
        assert_eq!(req_json["auto_bump_tokens"], true);
        assert_eq!(req_json["auto_disable_thinking"], true);
        let retry_note: Option<String> = core
            .store()
            .unwrap()
            .db
            .query_row("SELECT retry_note FROM run WHERE id=?1", [r_tok], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(retry_note.unwrap_or_default().contains("token"));

        // Case 2: Turn exhaustion failure -> Diagnose with auto_fix=true bumps turns & requeues.
        let r_turn = core.store().unwrap().enqueue("demo", &item_id, 2).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET status='needs_owner', summary='ran out of turns (reached 35 turns)' WHERE id=?1",
                [r_turn],
            )
            .unwrap();
        let need_turn: i64 = {
            let store = core.store().unwrap();
            let ts = now();
            store
                .db
                .execute(
                    "INSERT INTO needs_you(project,kind,item,step,payload,created,shown_at) VALUES('demo','failed',?1,2,?2,?3,?3)",
                    params![
                        item_id,
                        json!({"run": r_turn, "report": "ran out of turns (reached 35 turns)"}).to_string(),
                        ts
                    ],
                )
                .unwrap();
            store.db.last_insert_rowid()
        };

        let res2 = dispatch(
            &core,
            "diagnose",
            &json!({ "need": need_turn, "auto_fix": true }),
        )
        .unwrap();
        assert_eq!(res2["auto_fixed"], true, "{res2}");
        assert_eq!(res2["run"], r_turn);
        let req_raw2 =
            std::fs::read_to_string(home.join("requests").join(format!("{r_turn}.json"))).unwrap();
        let req_json2: Value = serde_json::from_str(&req_raw2).unwrap();
        assert_eq!(req_json2["auto_bump_turns"], true);
    }

    #[test]
    fn unified_dev_server_memory_stop_delete_and_need_resolution_are_conflict_free() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(repo.join(".factory/items")).unwrap();
        std::fs::write(repo.join("index.html"), "<h1>Holt Test</h1>").unwrap();
        assert!(std::process::Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
        let _ = std::process::Command::new("git")
            .args(["config", "user.name", "holt-test"])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["config", "user.email", "holt@example.com"])
            .current_dir(&repo)
            .status();
        std::fs::write(repo.join(".factory/config.yaml"), "id_prefix: T\n").unwrap();
        std::fs::write(repo.join(".factory/direction.md"), "# Test\n").unwrap();
        let _ = std::process::Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["commit", "-q", "-m", "init"])
            .current_dir(&repo)
            .status();

        let core = Foreman::open(&home).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO project(name,path,paused) VALUES(?1,?2,0)",
                params!["demo", repo.to_string_lossy().as_ref()],
            )
            .unwrap();

        // 1. Concurrent start_dev_server calls from UI + Copilot deduplicate to one live server.
        let c1 = core.clone();
        let c2 = core.clone();
        let t1 = std::thread::spawn(move || {
            dispatch(&c1, "start_dev_server", &json!({ "project": "demo" })).unwrap()
        });
        let t2 = std::thread::spawn(move || {
            dispatch(&c2, "start_dev_server", &json!({ "project": "demo" })).unwrap()
        });
        let s1 = t1.join().unwrap();
        let s2 = t2.join().unwrap();
        assert_eq!(s1["id"], s2["id"]);
        assert_eq!(s1["url"], s2["url"]);
        assert!(s1["url"].as_str().unwrap_or("").starts_with("http://"));

        // stop_dev_server stops the dev server cleanly without killing unrelated terminal commands.
        let other = dispatch(
            &core,
            "terminal_run",
            &json!({ "project": "demo", "command": "sleep 5", "label": "Other task" }),
        )
        .unwrap();
        let stopped = dispatch(&core, "stop_dev_server", &json!({ "project": "demo" })).unwrap();
        assert_eq!(stopped["stopped"], 1);
        let list = dispatch(&core, "terminal_list", &json!({ "project": "demo" })).unwrap();
        let other_proc = list["processes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == other["id"])
            .unwrap();
        assert_eq!(other_proc["running"], true);
        let _ = dispatch(&core, "terminal_stop", &json!({ "id": other["id"] }));

        // 2. Command Chat save_memory commits cleanly under repo lock (no dirty main).
        let mem = execute_assistant_action(
            &core,
            Some("demo"),
            &json!({ "type": "save_memory", "note": "Keep UI crisp" }),
        );
        assert_eq!(mem["ok"], true, "{mem}");
        let dirty = std::process::Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&dirty.stdout).trim().is_empty(),
            "save_memory left dirty working tree"
        );

        // 3. Idempotent stop_run + delete_run cleans up linked needs_you cards.
        let item_id =
            records::item::new(&repo, "Item C".into(), Kind::Idea, "test".into()).unwrap();
        let _ = std::process::Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .status();
        let _ = std::process::Command::new("git")
            .args(["commit", "-q", "-m", "add item"])
            .current_dir(&repo)
            .status();
        let rid = core.store().unwrap().enqueue("demo", &item_id, 1).unwrap();
        dispatch(&core, "stop_run", &json!({ "id": rid, "cancel": true })).unwrap();
        // Second stop_run is idempotent.
        dispatch(&core, "stop_run", &json!({ "id": rid, "cancel": true })).unwrap();

        let ts = now();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO needs_you(project,kind,item,step,payload,created,shown_at) VALUES('demo','failed',?1,1,?2,?3,?3)",
                params![item_id, json!({"run": rid, "report": "failed"}).to_string(), ts],
            )
            .unwrap();
        dispatch(&core, "delete_run", &json!({ "id": rid })).unwrap();
        // Second delete_run is idempotent and open need card was resolved.
        let del2 = dispatch(&core, "delete_run", &json!({ "id": rid })).unwrap();
        assert_eq!(del2["already_deleted"], true);
        let open_needs: i64 = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT COUNT(*) FROM needs_you WHERE project='demo' AND answered_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(open_needs, 0);

        // 4. Idempotent delete_item.
        dispatch(
            &core,
            "delete_item",
            &json!({ "project": "demo", "id": item_id }),
        )
        .unwrap();
        let di2 = dispatch(
            &core,
            "delete_item",
            &json!({ "project": "demo", "id": item_id }),
        )
        .unwrap();
        assert_eq!(di2["already_deleted"], true);

        // 5. Command Chat retry_need maps circuit_breaker -> resume and is idempotent on repeat.
        let cb_need: i64 = {
            let store = core.store().unwrap();
            let ts = now();
            store
                .db
                .execute(
                    "UPDATE project SET paused=1, paused_until='2099-01-01T00:00:00Z' WHERE name='demo'",
                    [],
                )
                .unwrap();
            store
                .db
                .execute(
                    "INSERT INTO needs_you(project,kind,payload,created) VALUES('demo','circuit_breaker','{}',?1)",
                    [ts],
                )
                .unwrap();
            store.db.last_insert_rowid()
        };
        let cb1 = execute_assistant_action(
            &core,
            Some("demo"),
            &json!({ "type": "retry_need", "id": cb_need }),
        );
        assert_eq!(cb1["ok"], true, "{cb1}");
        let cb2 = execute_assistant_action(
            &core,
            Some("demo"),
            &json!({ "type": "retry_need", "id": cb_need }),
        );
        assert_eq!(cb2["ok"], true, "{cb2}");
        let (paused, paused_until): (bool, Option<String>) = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT paused, paused_until FROM project WHERE name='demo'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(!paused);
        assert!(paused_until.is_none());
    }

    #[test]
    fn add_project_auto_initializes_non_git_folder_and_sanitizes_name() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let plain_folder = dir.path().join("My Cool App");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&plain_folder).unwrap();
        std::fs::write(plain_folder.join("index.html"), "<h1>Hello</h1>").unwrap();

        let core = Foreman::open(&home).unwrap();
        let res = dispatch(
            &core,
            "add_project",
            &json!({ "path": plain_folder.to_string_lossy().as_ref() }),
        )
        .unwrap();
        assert_eq!(res["name"], "My-Cool-App");
        assert!(plain_folder.join(".git").exists());
        assert!(plain_folder.join(".factory/config.yaml").exists());

        let ver = dispatch(&core, "daemon_version", &json!({})).unwrap();
        assert!(ver["build_id"].as_str().is_some_and(|s| !s.is_empty()));
    }

    #[test]
    fn assistant_threads_hardening_stress_and_safety() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let core = Foreman::open(&home).unwrap();

        // 1. Rapid spam: creating 100 threads in a tight loop produces 100% unique IDs and enforces
        //    the MAX_ASSISTANT_THREADS (60) cap cleanly without disk bloat.
        let mut created_ids = std::collections::BTreeSet::new();
        for i in 0..100 {
            let proj = if i % 2 == 0 { "proj-a" } else { "proj-b" };
            let r = dispatch(
                &core,
                "assistant_new_thread",
                &json!({ "project": proj, "title": format!("Thread {i}") }),
            )
            .unwrap();
            let id = r["active_thread"].as_str().unwrap().to_string();
            assert!(created_ids.insert(id), "duplicate thread ID detected");
            assert!(
                r["threads"].as_array().unwrap().len() <= MAX_ASSISTANT_THREADS,
                "thread count exceeded cap"
            );
        }

        // 2. Concurrent multi-threaded storm: 8 threads hammering create/history/delete in parallel
        //    must never corrupt assistant_threads.json or lose valid JSON structure.
        let mut handles = Vec::new();
        for t in 0..8 {
            let c = core.clone();
            handles.push(std::thread::spawn(move || {
                for j in 0..10 {
                    let r = dispatch(
                        &c,
                        "assistant_new_thread",
                        &json!({ "project": format!("p-{t}"), "title": format!("c-{t}-{j}") }),
                    )
                    .unwrap();
                    let tid = r["active_thread"].as_str().unwrap().to_string();
                    let _ = dispatch(
                        &c,
                        "assistant_history",
                        &json!({ "project": format!("p-{t}") }),
                    )
                    .unwrap();
                    if j % 3 == 0 {
                        let _ = dispatch(
                            &c,
                            "assistant_delete_thread",
                            &json!({ "thread_id": tid, "project": format!("p-{t}") }),
                        )
                        .unwrap();
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let raw_file = std::fs::read_to_string(assistant_threads_path(&home)).unwrap();
        let parsed: Vec<Value> = serde_json::from_str(&raw_file).unwrap();
        assert!(!parsed.is_empty() && parsed.len() <= MAX_ASSISTANT_THREADS);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(assistant_threads_path(&home))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "assistant_threads.json must be 0600");
        }

        // 3. Path traversal & oversized message rejection.
        assert_eq!(sanitize_project_tag("../../etc/passwd"), "etcpasswd");
        let giant = "x".repeat(40_000);
        let err = dispatch(&core, "assistant_ask", &json!({ "question": giant })).unwrap_err();
        assert!(err.to_string().contains("too large"), "{err}");

        // 4. Design preview HTML pruning: 12 preview messages -> only latest 6 retain HTML,
        //    and oversized HTML is clamped to MAX_PREVIEW_HTML_BYTES.
        let mut msgs: Vec<Value> = (0..12)
            .map(|i| {
                json!({
                    "id": i + 1,
                    "role": "assistant",
                    "text": format!("Preview {i}"),
                    "design_previews": [{
                        "id": "opt-1",
                        "name": format!("Opt {i}"),
                        "html": "<div>".to_string() + &"a".repeat(30_000) + "</div>"
                    }]
                })
            })
            .collect();
        prune_thread_messages(&mut msgs);
        let with_html = msgs
            .iter()
            .filter(|m| m["design_previews"][0].get("html").is_some())
            .count();
        assert_eq!(with_html, MAX_PREVIEW_MESSAGES_WITH_HTML);
        let kept_html = msgs.last().unwrap()["design_previews"][0]["html"]
            .as_str()
            .unwrap();
        assert!(kept_html.len() <= MAX_PREVIEW_HTML_BYTES);
    }
}
