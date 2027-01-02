//! Read-only measurements for the native instruments; no simulated samples or scheduler mutation.
use super::*;
use crate::config::ProjectConfig;

// Adapters own provider-specific protocols. Cache briefly so ordinary UI refreshes are inexpensive.
fn provider_cache(
) -> &'static std::sync::Mutex<std::collections::BTreeMap<String, (std::time::Instant, Value)>> {
    use std::{
        collections::BTreeMap,
        sync::{Mutex, OnceLock},
        time::Instant,
    };
    static CACHE: OnceLock<Mutex<BTreeMap<String, (Instant, Value)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Non-blocking lookup of the adapter's most recently observed CLI quota utilization (0..=100).
pub fn cached_used_percent(adapter: &str) -> Option<f64> {
    let cache = provider_cache().lock().ok()?;
    let (at, report) = cache.get(adapter)?;
    if at.elapsed() > std::time::Duration::from_secs(600) || report["available"] != true {
        return None;
    }
    report["windows"]
        .as_array()?
        .iter()
        .filter_map(|w| w["used_percent"].as_f64())
        .reduce(f64::max)
}

fn provider_in_flight() -> &'static std::sync::Mutex<std::collections::BTreeSet<String>> {
    use std::{
        collections::BTreeSet,
        sync::{Mutex, OnceLock},
    };
    static FLIGHT: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    FLIGHT.get_or_init(|| Mutex::new(BTreeSet::new()))
}

type DbSig = (i64, i64, i64, i64);
type SnapshotEntry = (u64, DbSig, std::time::Instant, Value);
type SnapshotCacheMap = std::collections::BTreeMap<String, SnapshotEntry>;

fn snapshot_cache() -> &'static std::sync::Mutex<SnapshotCacheMap> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<SnapshotCacheMap>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(SnapshotCacheMap::new()))
}

fn db_signature(store: &crate::state::Store) -> DbSig {
    store
        .db
        .query_row(
            "SELECT (SELECT coalesce(max(id),0) FROM event), (SELECT coalesce(max(id),0) FROM usage), (SELECT coalesce(max(id),0) FROM run), (SELECT coalesce(max(id),0) FROM needs_you)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap_or((0, 0, 0, 0))
}

fn git_info_cache(
) -> &'static std::sync::Mutex<std::collections::BTreeMap<PathBuf, (std::time::Instant, Value)>> {
    use std::{
        collections::BTreeMap,
        sync::{Mutex, OnceLock},
        time::Instant,
    };
    static CACHE: OnceLock<Mutex<BTreeMap<PathBuf, (Instant, Value)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Non-blocking provider quota lookup: returns cached value immediately and refreshes expired
/// adapters on a background thread so UI polls and the SQLite store lock never stall for 5-30s.
fn provider_usage(adapter: &str) -> Value {
    use std::time::{Duration, Instant};
    let mut cached: Option<(Instant, Value)> = None;
    if let Ok(cache) = provider_cache().lock() {
        if let Some(entry) = cache.get(adapter) {
            if entry.0.elapsed() < Duration::from_secs(120) {
                return entry.1.clone();
            }
            cached = Some(entry.clone());
        }
    }
    let should_spawn = provider_in_flight()
        .lock()
        .map(|mut set| set.insert(adapter.to_string()))
        .unwrap_or(false);
    if should_spawn {
        let adapter_name = adapter.to_string();
        std::thread::spawn(move || {
            let report = crate::adapter::call::<_, Value>(&adapter_name, "quota", &json!({}))
                .ok()
                .filter(|value| value.is_object())
                .unwrap_or_else(|| {
                    json!({"available":false,"reason":"Subscription limits unavailable from this adapter"})
                });
            if let Ok(mut cache) = provider_cache().lock() {
                cache.insert(adapter_name.clone(), (Instant::now(), report));
            }
            if let Ok(mut set) = provider_in_flight().lock() {
                set.remove(&adapter_name);
            }
        });
    }
    cached.map(|(_, report)| report).unwrap_or_else(
        || json!({"available":false,"loading":true,"reason":"Refreshing subscription limits…"}),
    )
}

fn cached_git_info(path: &Path) -> Value {
    use std::time::{Duration, Instant};
    if let Ok(cache) = git_info_cache().lock() {
        if let Some((at, info)) = cache.get(path) {
            if at.elapsed() < Duration::from_secs(10) {
                return info.clone();
            }
        }
    }
    let git_branch = crate::git::git(path, &["branch", "--show-current"])
        .unwrap_or_default()
        .trim()
        .to_string();
    let git_remote = crate::git::git(path, &["remote", "get-url", "origin"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let (git_ahead, git_behind) = if git_remote.is_some() {
        crate::git::git(
            path,
            &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
        )
        .ok()
        .and_then(|s| {
            let mut parts = s.split_whitespace();
            let a = parts.next()?.parse::<u64>().ok()?;
            let b = parts.next()?.parse::<u64>().ok()?;
            Some((a, b))
        })
        .unwrap_or((0, 0))
    } else {
        (0, 0)
    };
    let info = json!({
        "branch": git_branch,
        "remote": git_remote,
        "ahead": git_ahead,
        "behind": git_behind,
    });
    if let Ok(mut cache) = git_info_cache().lock() {
        cache.insert(path.to_path_buf(), (Instant::now(), info.clone()));
    }
    info
}

pub fn snapshot(core: &Foreman, project: &str) -> Result<Value> {
    use std::time::{Duration, Instant};
    let project_trimmed = project.trim();
    let rev = core.revision();
    let cache_key = format!("{}::{}", core.home.display(), project_trimmed);
    let db_sig = core
        .store()
        .map(|s| db_signature(&s))
        .unwrap_or((0, 0, 0, 0));
    // Fast path: when Foreman revision + SQLite primary-key watermarks are unchanged within 8s, return cached snapshot (<0.3ms).
    let live_proc_count = core
        .processes
        .lock()
        .map(|pm| pm.list(project_trimmed).1)
        .unwrap_or(0);
    if let Ok(cache) = snapshot_cache().lock() {
        if let Some((cached_rev, cached_sig, at, val)) = cache.get(&cache_key) {
            if *cached_rev == rev
                && *cached_sig == db_sig
                && at.elapsed() < Duration::from_secs(8)
                && val["running_processes_count"].as_u64() == Some(live_proc_count as u64)
            {
                return Ok(val.clone());
            }
        }
    }
    let machine = MachineConfig::load(&core.home)?;
    let now = jiff::Timestamp::now();
    // Run non-blocking provider quota lookups BEFORE acquiring the global SQLite store mutex.
    let provider_usage = machine
        .agents
        .iter()
        .map(|(name, agent)| (name.clone(), provider_usage(&agent.adapter)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let cutoff_30d = (now - jiff::SignedDuration::from_hours(30 * 24)).to_string();
    let cutoff_7d = (now - jiff::SignedDuration::from_hours(7 * 24)).to_string();
    let cutoff_1d = (now - jiff::SignedDuration::from_hours(24)).to_string();
    let month_start = format!("{}-01T00:00:00Z", &now.to_string()[..7]);
    let store = core.store()?;
    let mut accounts = Vec::new();
    for (name, account) in &machine.accounts {
        let mut value = foreman::pace::telemetry(&store, name, account, now)?;
        let reports = machine
            .agents
            .iter()
            .filter(|(_, agent)| agent.accounts.contains(name))
            .filter_map(|(agent, _)| provider_usage.get(agent))
            .collect::<Vec<_>>();
        value["provider_usage"] = reports
            .iter()
            .find(|report| report["available"] == true)
            .copied()
            .or_else(|| reports.first().copied())
            .cloned()
            .unwrap_or_else(
                || json!({"available":false,"reason":"No connection reports subscription limits"}),
            );
        let (samples, input, output, cache_read, cost): (i64, i64, i64, i64, Option<f64>) = store.db.query_row(
            "SELECT count(*),coalesce(sum(input),0),coalesce(sum(output),0),coalesce(sum(cache_read),0),sum(cost_usd) FROM usage WHERE account=?1 AND at>=?2",
            params![name, &cutoff_30d],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        let month_cost: Option<f64> = store.db.query_row(
            "SELECT sum(cost_usd) FROM usage WHERE account=?1 AND at>=?2",
            params![name, &month_start],
            |r| r.get(0),
        )?;
        value["cost_30d"] = json!(cost);
        value["cost_month"] = json!(month_cost);
        value["billing"] = json!(machine.billing(name));
        value["samples_30d"] = json!(samples);
        value["input_30d"] = json!(input);
        value["output_30d"] = json!(output);
        value["cache_read_30d"] = json!(cache_read);
        value["agents"] = json!(machine
            .agents
            .iter()
            .filter(|(_, a)| a.accounts.contains(name))
            .map(|(n, _)| n)
            .collect::<Vec<_>>());
        accounts.push(value);
    }
    let mut query = store.db.prepare("SELECT u.id,u.at,u.run,u.account,u.stage,coalesce(u.input,0),coalesce(u.output,0),u.units,u.cost_usd,r.model,r.agent FROM usage u LEFT JOIN run r ON r.id=u.run WHERE u.at>=?1 ORDER BY u.id DESC LIMIT 2000")?;
    let samples=query.query_map([&cutoff_30d],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"at":r.get::<_,String>(1)?,"run":r.get::<_,Option<i64>>(2)?,"account":r.get::<_,String>(3)?,"stage":r.get::<_,Option<String>>(4)?,"input":r.get::<_,i64>(5)?,"output":r.get::<_,i64>(6)?,"units":r.get::<_,f64>(7)?,"cost":r.get::<_,Option<f64>>(8)?,"model":r.get::<_,Option<String>>(9)?,"agent":r.get::<_,Option<String>>(10)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(query);
    let mut q=store.db.prepare("SELECT id,account,stage,status,started,ended FROM run WHERE started IS NOT NULL AND coalesce(ended,?1)>=?2 ORDER BY id DESC LIMIT 500")?;
    let sessions=q.query_map(params![now.to_string(), &cutoff_1d],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"account":r.get::<_,Option<String>>(1)?,"stage":r.get::<_,String>(2)?,"status":r.get::<_,String>(3)?,"started":r.get::<_,String>(4)?,"ended":r.get::<_,Option<String>>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut q=store.db.prepare("SELECT r.project,coalesce(sum(coalesce(u.input,0)+coalesce(u.output,0)),0),count(distinct u.run) FROM usage u JOIN run r ON r.id=u.run WHERE u.at>=?1 GROUP BY r.project ORDER BY sum(coalesce(u.input,0)+coalesce(u.output,0)) DESC")?;
    let projects_usage=q.query_map([&cutoff_7d],|r|Ok(json!({"project":r.get::<_,String>(0)?,"units_7d":r.get::<_,f64>(1)?,"runs":r.get::<_,i64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    // Allow Usage, Models, and global memory/skills to load cleanly even with zero projects.
    if project_trimmed.is_empty() {
        let mut q = store.db.prepare("SELECT r.stage,coalesce(nullif(r.model,''),r.agent),count(*),sum(r.status='merged'),sum(r.status='merged' AND r.tries=0),coalesce(sum(u.input),0),coalesce(sum(u.output),0),sum(u.cost),r.agent FROM run r LEFT JOIN (SELECT run,sum(input) input,sum(output) output,sum(cost_usd) cost FROM usage GROUP BY run) u ON u.run=r.id WHERE r.agent IS NOT NULL AND r.agent NOT IN ('owner','verification') GROUP BY r.stage,coalesce(nullif(r.model,''),r.agent),r.agent ORDER BY r.stage,coalesce(nullif(r.model,''),r.agent)")?;
        let global_route_stats = q
            .query_map([], |r| {
                Ok(json!({
                    "stage": r.get::<_, String>(0)?,
                    "agent": r.get::<_, String>(1)?,
                    "runs": r.get::<_, i64>(2)?,
                    "merged": r.get::<_, i64>(3)?,
                    "first_pass": r.get::<_, i64>(4)?,
                    "input": r.get::<_, i64>(5)?,
                    "output": r.get::<_, i64>(6)?,
                    "cost_usd": r.get::<_, Option<f64>>(7)?,
                    "gateway": r.get::<_, Option<String>>(8)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(q);
        let mut q = store.db.prepare("SELECT coalesce(u.stage,'build'),coalesce(sum(coalesce(u.input,0)+coalesce(u.output,0)),0),count(distinct u.run) FROM usage u WHERE u.at>=?1 GROUP BY coalesce(u.stage,'build') ORDER BY sum(coalesce(u.input,0)+coalesce(u.output,0)) DESC")?;
        let global_stages = q
            .query_map([&cutoff_30d], |r| {
                Ok(json!({
                    "stage": r.get::<_, String>(0)?,
                    "units": r.get::<_, f64>(1)?,
                    "runs": r.get::<_, i64>(2)?,
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(q);
        drop(store);
        let global_memory =
            std::fs::read_to_string(core.home.join(config::GLOBAL_MEMORY_FILE)).ok();
        config::ensure_default_skills(&core.home);
        let mut skills = Vec::new();
        if let Ok(entries) = std::fs::read_dir(core.home.join(config::SKILLS_DIR)) {
            let mut paths: Vec<_> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
                .collect();
            paths.sort();
            for sp in paths {
                if let (Some(name), Ok(content)) = (
                    sp.file_stem().and_then(|s| s.to_str()),
                    std::fs::read_to_string(&sp),
                ) {
                    skills.push(json!({"name": name, "content": content}));
                }
            }
        }
        let val = json!({
            "at": now.to_string(),
            "accounts": accounts,
            "samples": samples,
            "stages": global_stages,
            "projects_usage": projects_usage,
            "events": [],
            "run_details": [],
            "account_sessions": sessions,
            "routing_log": [],
            "reviews": [],
            "route_stats": global_route_stats,
            "limits": machine.limits,
            "sittings": machine.owner,
            "global_memory": global_memory,
            "skills": skills,
            "processes": [],
            "running_processes_count": 0,
            "sample_limit": 10000,
            "sample_truncated": samples.len() == 10000,
        });
        if let Ok(mut cache) = snapshot_cache().lock() {
            cache.insert(cache_key, (rev, db_sig, Instant::now(), val.clone()));
        }
        return Ok(val);
    }
    let path = store.project_path(project_trimmed)?;
    let config = ProjectConfig::load(&path)?;
    let mut q=store.db.prepare("SELECT id,at,run,kind,detail,to_status FROM event WHERE project=?1 ORDER BY id DESC LIMIT 200")?;
    let events=q.query_map([project],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"at":r.get::<_,String>(1)?,"run":r.get::<_,Option<i64>>(2)?,"kind":r.get::<_,String>(3)?,"detail":r.get::<_,Option<String>>(4)?,"to_status":r.get::<_,Option<String>>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut q=store.db.prepare("SELECT id,step,item,stage,status,account,model,started,ended,estimated_units,host_state FROM run WHERE project=?1 ORDER BY id DESC LIMIT 300")?;
    let mut details=q.query_map([project],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"step":r.get::<_,u32>(1)?,"item":r.get::<_,String>(2)?,"stage":r.get::<_,String>(3)?,"status":r.get::<_,String>(4)?,"account":r.get::<_,Option<String>>(5)?,"model":r.get::<_,Option<String>>(6)?,"started":r.get::<_,Option<String>>(7)?,"ended":r.get::<_,Option<String>>(8)?,"estimated_units":r.get::<_,f64>(9)?,"host_state":r.get::<_,Option<String>>(10)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut q=store.db.prepare("SELECT build_run,review_run,risk,mode,passed,caught FROM review WHERE project=?1 ORDER BY id DESC LIMIT 200")?;
    let reviews=q.query_map([project],|r|Ok(json!({"build_run":r.get::<_,i64>(0)?,"review_run":r.get::<_,i64>(1)?,"risk":r.get::<_,String>(2)?,"mode":r.get::<_,String>(3)?,"passed":r.get::<_,bool>(4)?,"caught":r.get::<_,bool>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    // First-pass verified rate, tokens and cost per stage, agent and exact model (H-35).
    let mut q=store.db.prepare("SELECT r.stage,coalesce(nullif(r.model,''),r.agent),count(*),sum(r.status='merged'),sum(r.status='merged' AND r.tries=0),coalesce(sum(u.input),0),coalesce(sum(u.output),0),sum(u.cost),r.agent FROM run r LEFT JOIN (SELECT run,sum(input) input,sum(output) output,sum(cost_usd) cost FROM usage GROUP BY run) u ON u.run=r.id WHERE r.project=?1 AND r.agent IS NOT NULL AND r.agent NOT IN ('owner','verification') GROUP BY r.stage,coalesce(nullif(r.model,''),r.agent),r.agent ORDER BY r.stage,coalesce(nullif(r.model,''),r.agent)")?;
    let route_stats=q.query_map([project],|r|Ok(json!({"stage":r.get::<_,String>(0)?,"agent":r.get::<_,String>(1)?,"runs":r.get::<_,i64>(2)?,"merged":r.get::<_,i64>(3)?,"first_pass":r.get::<_,i64>(4)?,"input":r.get::<_,i64>(5)?,"output":r.get::<_,i64>(6)?,"cost_usd":r.get::<_,Option<f64>>(7)?,"gateway":r.get::<_,Option<String>>(8)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut q=store.db.prepare("SELECT coalesce(u.stage,'build'),coalesce(sum(coalesce(u.input,0)+coalesce(u.output,0)),0),count(distinct u.run) FROM usage u JOIN run r ON r.id=u.run WHERE r.project=?1 AND u.at>=?2 GROUP BY coalesce(u.stage,'build') ORDER BY sum(coalesce(u.input,0)+coalesce(u.output,0)) DESC")?;
    let stages=q.query_map(params![project_trimmed, &cutoff_30d],|r|Ok(json!({"stage":r.get::<_,String>(0)?,"units":r.get::<_,f64>(1)?,"runs":r.get::<_,i64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut route_log: Vec<Value> = Vec::new();
    {
        let mut query = store.db.prepare(
            "SELECT id,project,item,stage,status,agent,account,model,summary,started,ended FROM run WHERE project=?1 ORDER BY id DESC LIMIT 200",
        )?;
        let rows=query.query_map([project],|r|Ok(json!({
            "id":r.get::<_,i64>(0)?,"project":r.get::<_,String>(1)?,"item":r.get::<_,String>(2)?,
            "stage":r.get::<_,String>(3)?,"status":r.get::<_,String>(4)?,"agent":r.get::<_,Option<String>>(5)?,
            "account":r.get::<_,Option<String>>(6)?,"model":r.get::<_,Option<String>>(7)?,
            "summary":r.get::<_,Option<String>>(8)?,"started":r.get::<_,Option<String>>(9)?,
            "ended":r.get::<_,Option<String>>(10)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        drop(query);
        for run in rows {
            let id = run["id"].as_i64().unwrap_or_default();
            let item = run["item"].as_str().unwrap_or("");
            let stage = run["stage"].as_str().unwrap_or("");
            let status = run["status"].as_str().unwrap_or("");
            let summary = run["summary"].clone();
            let route: Vec<String> = config
                .route
                .get(stage)
                .and_then(|route| match route {
                    crate::config::AgentRoute::Agents(names) => Some(names.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| machine.agents.keys().cloned().collect());
            let selected = !run["agent"].is_null();
            route_log.push(json!({
                "id":id,"started":run["started"],"ended":run["ended"],"project":project,"item":item,"stage":stage,"status":status,
                "requested":if run["agent"].is_null() {json!("foreman")} else {run["agent"].clone()},
                "selected":selected,"agent":run["agent"],"account":run["account"],"model":run["model"],
                "route":route,"reason":summary
            }));
        }
    }
    // Release SQLite store lock BEFORE reading per-run request JSON files from disk!
    drop(store);
    for run in &mut details {
        let request = if run["stage"] == "review" {
            bounded(
                &core
                    .home
                    .join("requests")
                    .join(format!("{}.json", run["id"])),
            )
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        if run["stage"] == "review" {
            run["build_run"] = request["build_run"].clone();
            run["review_mode"] = request["mode"].clone();
        }
        let workers = match config.route.get(run["stage"].as_str().unwrap_or("")) {
            Some(config::AgentRoute::Agents(names)) => names.clone(),
            _ => machine.agents.keys().cloned().collect(),
        };
        let accounts = workers
            .iter()
            .filter_map(|name| machine.agents.get(name.split(':').next().unwrap_or(name)))
            .filter(|agent| agent.enabled)
            .filter(|a| {
                request["different"] != true
                    || request["builder_adapter"].as_str() != Some(a.adapter.as_str())
            })
            .flat_map(|a| a.accounts.iter())
            .filter(|name| machine.accounts.contains_key(*name))
            .collect::<std::collections::BTreeSet<_>>();
        run["eligible_accounts"] = json!(accounts);
    }
    let detected_profile = config::detect_profile(&path);
    let workflow_prompt_path = path.join(config::WORKFLOW_PROMPT_PATH);
    let workflow_prompt_exists = workflow_prompt_path.exists();
    let workflow_prompt = std::fs::read_to_string(&workflow_prompt_path).unwrap_or_default();
    let blueprint_path = path.join(config::BLUEPRINT_PATH);
    let blueprint = std::fs::read_to_string(&blueprint_path).ok();
    let ui_spec = std::fs::read_to_string(path.join(config::UI_SPEC_PATH)).ok();
    let codebase_map = std::fs::read_to_string(path.join(config::CODEBASE_MAP_PATH)).ok();
    let memory = std::fs::read_to_string(path.join(config::MEMORY_PATH)).ok();
    let global_memory = std::fs::read_to_string(core.home.join(config::GLOBAL_MEMORY_FILE)).ok();
    config::ensure_default_skills(&core.home);
    let mut skills = Vec::new();
    if let Ok(entries) = std::fs::read_dir(core.home.join(config::SKILLS_DIR)) {
        let mut paths: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .collect();
        paths.sort();
        for sp in paths {
            if let (Some(name), Ok(content)) = (
                sp.file_stem().and_then(|s| s.to_str()),
                std::fs::read_to_string(&sp),
            ) {
                skills.push(json!({"name": name, "content": content}));
            }
        }
    }
    let (processes, running_processes_count) = core
        .processes
        .lock()
        .map(|pm| pm.list(project))
        .unwrap_or_default();
    let git_info = cached_git_info(&path);
    let default_checks = config
        .level(config.default_level())
        .unwrap_or_default()
        .into_iter()
        .map(|(n, r)| json!({"name": n, "run": r}))
        .collect::<Vec<_>>();
    let payload = json!({"at":now.to_string(),"accounts":accounts,"samples":samples,"stages":stages,"projects_usage":projects_usage,"events":events,"run_details":details,"account_sessions":sessions,"routing_log":route_log,
        "reviews":reviews,"route_stats":route_stats,"health":foreman::health::view(core,project)?,"ready":records::ready::list(&path)?,
        "direction":std::fs::read_to_string(path.join(".factory/direction.md"))?,
        "decisions":foreman::report::decisions(&path)?,"budget_overhead":config.budget.overhead,
        "audit_rate":config.audit.rate,"limits":machine.limits,"sittings":machine.owner,
        "workflow":config.workflow,"detected_profile":detected_profile,"preview":config.preview,
        "workflow_prompt":workflow_prompt,"workflow_prompt_saved":workflow_prompt_exists,
        "blueprint":blueprint,"ui_spec":ui_spec,"codebase_map":codebase_map,"memory":memory,"global_memory":global_memory,"skills":skills,
        "processes":processes,"running_processes_count":running_processes_count,"git_info":git_info,
        "review_config":config.review,"git_merge":config.git.merge,"default_checks":default_checks,
        "research_config":config.research,"release":config.release,
        "sample_limit":2000,"sample_truncated":samples.len()==2000});
    if let Ok(mut cache) = snapshot_cache().lock() {
        cache.insert(cache_key, (rev, db_sig, Instant::now(), payload.clone()));
    }
    Ok(payload)
}
fn bounded(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take(256 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}
pub fn item(core: &Foreman, project: &str, id: &str) -> Result<Value> {
    let path = core.store()?.project_path(project)?;
    let record = records::item::load(&path)?
        .into_iter()
        .find(|(_, i)| i.id == id)
        .context("unknown item")?;
    let runs = core
        .store()?
        .runs(false)?
        .into_iter()
        .filter(|r| r.project == project && r.item == id)
        .collect::<Vec<_>>();
    let mut evidence = Vec::new();
    for run in &runs {
        let Some(branch) = &run.branch else { continue };
        let worktree = core
            .home
            .join("worktrees")
            .join(project)
            .join(branch.replace('/', "-"));
        let log_path = format!(".factory/work/{}.md", branch.replace('/', "-"));
        let work_log =
            bounded(&worktree.join(&log_path)).or_else(|| bounded(&path.join(&log_path)));
        let checks = git::git(&worktree, &["rev-parse", "--absolute-git-dir"])
            .ok()
            .and_then(|d| bounded(&Path::new(d.trim()).join("holt-checks.txt")));
        let diff = git::git(
            &path,
            &[
                "diff",
                "--stat",
                &format!("main...{branch}"),
                "--",
                ".",
                ":!.factory",
            ],
        )
        .ok();
        evidence.push(
            json!({"run":run.id,"step":run.step,"work_log":work_log,"checks":checks,"diff":diff}),
        );
    }
    let history = git::git(
        &path,
        &[
            "log",
            "-12",
            "--format=%h %ad %s",
            "--date=short",
            "--",
            record
                .0
                .strip_prefix(&path)?
                .to_str()
                .context("item path")?,
        ],
    )?;
    Ok(
        json!({"evidence":evidence,"history":history,"report":foreman::report::with_evidence(core,project,id)?}),
    )
}
pub fn project_config(core: &Foreman, method: &str, p: &Value) -> Result<Value> {
    let (name, path) = project(core, p)?;
    if method == "project_config" {
        return Ok(json!({"text":std::fs::read_to_string(path.join(config::PATH))?}));
    }
    let lock = core.repo_lock(&name)?;
    let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
    foreman::owner::clean_main(&path)?;
    if method == "check_project" {
        crate::sync_agents::run(&path, false)?;
        foreman::run::commit(
            &path,
            "Refresh agent files for project checks",
            &[
                ".factory",
                ".agents",
                ".claude",
                "AGENTS.md",
                "CLAUDE.md",
                "GEMINI.md",
            ],
        )?;
        return Ok(json!({"output":foreman::run::check(&path,"standard")?}));
    }
    let text = required(p, "text")?;
    ProjectConfig::parse(text)?;
    records::write_atomic(&path.join(config::PATH), text)?;
    foreman::run::commit(
        &path,
        "Owner: update project configuration",
        &[config::PATH],
    )?;
    core.notify();
    Ok(json!(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_windows_use_scheduler_anchors_and_never_invent_samples() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::state::Store::open(dir.path()).unwrap();
        let now: jiff::Timestamp = "2026-12-01T10:00Z".parse().unwrap();
        let account = config::Account::default();
        foreman::pace::initialise(&store, "a", &account, now).unwrap();
        store.db.execute("INSERT INTO usage(at,account,units,input,output) VALUES('2026-12-01T10:01Z','a',120,100,20)",[]).unwrap();
        let at: jiff::Timestamp = "2026-12-01T10:02Z".parse().unwrap();
        let data = foreman::pace::telemetry(&store, "a", &account, at).unwrap();
        assert_eq!(data["windows"][0]["used"], 120.);
        assert_eq!(data["windows"][0]["reset"], "2026-12-01T15:00:00Z");
        assert_eq!(data["windows"][0]["learned"], false);
        assert_eq!(data["reserved"], 0.);
    }
    #[test]
    fn monthly_telemetry_uses_the_same_utc_month_boundary_as_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::state::Store::open(dir.path()).unwrap();
        let account = config::Account {
            windows: vec![],
            monthly_cap_usd: Some(10.),
            ..config::Account::default()
        };
        store.db.execute("INSERT INTO usage(at,account,units) VALUES('2026-11-30T23:59:00Z','paid',2),('2026-12-01T00:01:00Z','paid',0.5),('2026-12-02T00:00:00Z','paid',3)",[]).unwrap();
        let now = "2026-12-01T00:02:00Z".parse().unwrap();
        let measured = foreman::pace::telemetry(&store, "paid", &account, now).unwrap();
        assert_eq!(measured["month_used"], 0.5);
        assert!(foreman::pace::can_finish(&store, "paid", &account, 1., now).unwrap());
    }
}
