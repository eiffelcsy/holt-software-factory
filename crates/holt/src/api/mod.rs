//! Owner-only JSON-lines Unix socket. CLI, MCP and native app share this API.
mod ui;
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
use rusqlite::params;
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
    // Requests are bounded so a broken client cannot exhaust the daemon.
    use std::io::Read;
    reader.by_ref().take(2 * 1024 * 1024).read_line(&mut line)?;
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
    let mut stream = UnixStream::connect(home.join("holt.sock"))
        .context("start the foreman: holt foreman install")?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(120)))?;
    writeln!(
        stream,
        "{}",
        json!({"id":1,"method":method,"params":params})
    )?;
    let mut text = String::new();
    BufReader::new(stream).read_line(&mut text)?;
    let response: Value = serde_json::from_str(&text)?;
    ensure!(
        response["ok"] == true,
        "{}",
        response["error"].as_str().unwrap_or("API error")
    );
    Ok(response["result"].clone())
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
    match (read("price_input")?, read("price_output")?) {
        (None, None) => Ok(None),
        (Some(input), Some(output)) => {
            ensure!(
                [input, output].iter().all(|v| v.is_finite() && *v >= 0.),
                "prices must be zero or more"
            );
            Ok(Some(crate::config::Price { input, output }))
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
pub fn dispatch(core: &Arc<Foreman>, method: &str, p: &Value) -> Result<Value> {
    match method {
        "ui_snapshot" => ui::snapshot(core, required(p, "project")?),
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
                        | "research"
                        | "prioritise"
                        | "plan"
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
            let machine = MachineConfig::load(&core.home)?;
            for worker in &workers {
                let agent = worker.split(':').next().unwrap_or(worker);
                ensure!(
                    machine.agents.contains_key(agent),
                    "route contains unknown model {agent}"
                );
            }
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_main(&path)?;
            let original = std::fs::read_to_string(path.join(crate::config::PATH))?;
            let mut project = crate::config::ProjectConfig::parse(&original)?;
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
            core.notify();
            Ok(json!(project.route))
        }
        "project_config" | "write_project_config" | "check_project" => {
            ui::project_config(core, method, p)
        }
        "status" => {
            let store = core.store()?;
            Ok(
                json!({"running":true,"home":core.home,"projects":store.projects()?,"runs":store.runs(true)?}),
            )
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
        "update_connection" => {
            let name = required(p, "name")?;
            let (stages, price) = (stages(p)?, price(p)?);
            let lock = core.repo_lock("@machine")?;
            let _guard = lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let mut config = MachineConfig::load(&core.home)?;
            let agent = config
                .agents
                .get_mut(name)
                .context("unknown agent connection")?;
            agent.stages = stages;
            // Subscriptions are not billed per token.
            if agent.secret_ref.is_some() {
                agent.price = price;
            }
            config.validate()?;
            config.save(&core.home)?;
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
            let model = required(p, "model")?.trim();
            let api_key = required(p, "api_key")?.trim();
            ensure!(
                !name.is_empty() && name.len() <= 64,
                "connection name is required"
            );
            ensure!(!model.is_empty(), "provider model name is required");
            ensure!(
                crate::keychain::safe_field(model),
                "provider model name cannot contain spaces or quotes"
            );
            ensure!(
                !id_preview(name).starts_with("custom-"),
                "name uses a reserved custom-connection prefix"
            );
            ensure!(api_key.len() >= 8, "API key is too short");
            let endpoint_url = url::Url::parse(&endpoint).context("invalid endpoint URL")?;
            ensure!(
                endpoint_url.scheme() == "https"
                    && endpoint_url.host().is_some()
                    && endpoint_url.username().is_empty()
                    && endpoint_url.password().is_none()
                    && endpoint_url.fragment().is_none()
                    && endpoint_url.query().is_none(),
                "endpoint must be a credential-free HTTPS URL"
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
            let route_project = p["route_project"].as_bool().unwrap_or(true);
            let routed: &[&str] = match p["route_stage"].as_str().unwrap_or("both") {
                "build" => &["build"],
                "build_review" => &["build", "review"],
                "plan" => &["plan"],
                "review" => &["review"],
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
                    adapter: "holt-agent-opencode".into(),
                    accounts: vec![account_name.clone()],
                    enabled: true,
                    secret_ref: Some(reference),
                    // Only what it is routed to (builds when unrouted); the owner allows more in its settings.
                    stages: Some(if route_project {
                        routed.iter().map(|s| s.to_string()).collect()
                    } else {
                        vec!["build".into()]
                    }),
                    price: price(p)?,
                },
            );
            config.accounts.insert(
                account_name.clone(),
                crate::config::Account {
                    billing: Some(crate::config::Billing::Api),
                    windows: vec!["1d".into()],
                    reserve: 0.,
                    owner_hours: None,
                    monthly_cap_usd: None,
                    guess: std::collections::BTreeMap::from([("1d".into(), 1_000_000.)]),
                },
            );
            if let Err(error) = config.save(&core.home) {
                let _ = crate::keychain::delete(&service, &account);
                return Err(error);
            }
            let route_path = if route_project {
                Some(core.store()?.project_path(required(p, "project")?)?)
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
            let path = git::root(Path::new(required(p, "path")?))?.canonicalize()?;
            let name = p["name"]
                .as_str()
                .unwrap_or(
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .context("project name")?,
                )
                .to_string();
            ensure!(
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')),
                "project name must use letters, numbers, - or _"
            );
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_main(&path)?;
            records::init::run(&path)?;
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
            core.notify();
            Ok(json!({"name":name,"path":path,"paused":true}))
        }
        "refresh_project" => {
            let (name, path) = project(core, p)?;
            let lock = core.repo_lock(&name)?;
            let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
            foreman::owner::clean_main(&path)?;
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
            foreman::owner::clean_main(&path)?;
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
            let store = core.store()?;
            let run = store
                .runs(true)?
                .into_iter()
                .find(|r| r.id == id)
                .context("queued run missing")?;
            ensure!(
                run.status == "queued",
                "only a queued run can be started now"
            );
            let paused: bool = store.db.query_row(
                "SELECT paused FROM project WHERE name=?1",
                [&run.project],
                |r| r.get(0),
            )?;
            ensure!(!paused, "resume {} before starting a run", run.project);
            store.owner_start(id)?;
            store.db.execute(
                "UPDATE run SET summary='Starting now (owner override)' WHERE id=?1",
                [id],
            )?;
            store.event(Some(&run.project), "start_run", &format!("run {id}"))?;
            drop(store);
            core.notify();
            Ok(json!(true))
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
            let run = core
                .store()?
                .runs(true)?
                .into_iter()
                .find(|r| r.id == id)
                .context("active run missing")?;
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
                return Ok(json!(true));
            }
            core.change(id, "interrupted", "owner stopped run; step held")?;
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
            foreman::owner::clean_main(&path)?;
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
            let (name, item, request) = {
                let store = core.store()?;
                let (name, kind, item, payload): (String, String, Option<String>, String) =
                    store.db.query_row(
                        "SELECT project,kind,item,payload FROM needs_you WHERE id=?1 AND answered_at IS NULL",
                        [need_id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )?;
                ensure!(kind == "failed", "only a failed need can be diagnosed");
                let payload: Value = serde_json::from_str(&payload)?;
                let run_id = payload["run"].as_i64().context("failed need has no run")?;
                let run = store
                    .runs(false)?
                    .into_iter()
                    .find(|r| r.id == run_id)
                    .context("failed run missing")?;
                ensure!(
                    run.stage == "build" && matches!(run.status.as_str(), "failed" | "needs_owner"),
                    "only a failed build run can be diagnosed"
                );
                let item = item.context("failed need has no item")?;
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
                let request = foreman::stage::diagnose_request(
                    &path,
                    &store,
                    need_id,
                    &run,
                    payload["report"].clone(),
                )?;
                (name, item, request)
            };
            let id = foreman::stage::enqueue_owner(core, &name, &item, "diagnose", &request)?;
            core.store()?
                .event(Some(&name), "diagnose", &format!("need {need_id}"))?;
            Ok(json!({"run":id}))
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
        "answers" => {
            let (name, _) = project(core, p)?;
            let rows: Vec<Value> = core
                .store()?
                .runs(false)?
                .into_iter()
                .filter(|r| r.project == name && matches!(r.stage.as_str(), "take" | "ask"))
                .take(100)
                .map(|r| {
                    let request: Value = std::fs::read_to_string(
                        core.home.join("requests").join(format!("{}.json", r.id)),
                    )
                    .ok()
                    .and_then(|text| serde_json::from_str(&text).ok())
                    .unwrap_or(Value::Null);
                    json!({"run":r.id,"stage":r.stage,"status":r.status,"summary":r.summary,"agent":r.agent,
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
                answer == "approve",
                "approve selected ideas, or reject individual items with a reason"
            );
            let ids = p
                .get("approved")
                .unwrap_or(&payload["items"])
                .as_array()
                .context("idea ids required")?;
            let items = records::item::load(&path)?;
            for id in ids {
                let id = id.as_str().context("invalid idea id")?;
                ensure!(
                    payload["items"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|i| i == id)),
                    "idea is not in this batch"
                );
                ensure!(
                    items.iter().any(|(_, i)| i.id == id
                        && matches!(i.status, Status::Idea | Status::Considering)
                        && !records::item::reserved_elsewhere(i, &records::item::me(&path))),
                    "idea is no longer available"
                );
            }
            let mut approval = p.clone();
            if let Some(o) = approval.as_object_mut() {
                o.remove("changes");
            }
            for id in ids {
                let id = id.as_str().context("idea id")?;
                // An owner's "change this" note travels with the approval to the planner.
                let mut request = json!({"approval":approval});
                if let Some(note) = p["changes"][id].as_str().filter(|n| !n.trim().is_empty()) {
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
            foreman::owner::clean_main(&path)?;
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
            foreman::owner::requeue(
                core,
                run_id,
                retry_note.unwrap_or(answer),
                retry_note.unwrap_or("owner requested retry"),
                retry_note,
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

fn custom_endpoint(input: &str) -> Result<String> {
    let mut url = url::Url::parse(input.trim()).context("invalid base URL")?;
    ensure!(
        url.scheme() == "https"
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "base URL must be a credential-free HTTPS URL"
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
    fn old_custom_connections_load_as_opencode() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("config.yaml"),
            "agents:\n  ds: {adapter: holt-agent-custom, accounts: [k], secret_ref: r}\naccounts:\n  k: {windows: [1d]}\n",
        )
        .unwrap();
        let config = MachineConfig::load(home.path()).unwrap();
        assert_eq!(config.agents["ds"].adapter, "holt-agent-opencode");
    }
}
