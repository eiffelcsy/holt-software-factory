//! Read-only measurements for the native instruments; no simulated samples or scheduler mutation.
use super::*;
use crate::config::ProjectConfig;

pub fn snapshot(core: &Foreman, project: &str) -> Result<Value> {
    let path = core.store()?.project_path(project)?;
    let config = ProjectConfig::load(&path)?;
    let machine = MachineConfig::load(&core.home)?;
    let now = jiff::Timestamp::now();
    let store = core.store()?;
    let mut accounts = Vec::new();
    for (name, account) in &machine.accounts {
        let mut value = foreman::pace::telemetry(&store, name, account, now)?;
        value["agents"] = json!(machine
            .agents
            .iter()
            .filter(|(_, a)| a.accounts.contains(name))
            .map(|(n, _)| n)
            .collect::<Vec<_>>());
        accounts.push(value);
    }
    let mut query = store.db.prepare("SELECT id,at,run,account,stage,coalesce(input,0),coalesce(output,0),units FROM usage WHERE julianday(at)>=julianday('now','-30 days') ORDER BY id DESC LIMIT 10000")?;
    let samples=query.query_map([],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"at":r.get::<_,String>(1)?,"run":r.get::<_,Option<i64>>(2)?,"account":r.get::<_,String>(3)?,"stage":r.get::<_,Option<String>>(4)?,"input":r.get::<_,i64>(5)?,"output":r.get::<_,i64>(6)?,"units":r.get::<_,f64>(7)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(query);
    let mut q=store.db.prepare("SELECT id,at,run,kind,detail,to_status FROM event WHERE project=?1 ORDER BY id DESC LIMIT 200")?;
    let events=q.query_map([project],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"at":r.get::<_,String>(1)?,"run":r.get::<_,Option<i64>>(2)?,"kind":r.get::<_,String>(3)?,"detail":r.get::<_,Option<String>>(4)?,"to_status":r.get::<_,Option<String>>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut q=store.db.prepare("SELECT id,step,item,stage,status,account,model,started,ended,estimated_units,host_state FROM run WHERE project=?1 ORDER BY id DESC")?;
    let mut details=q.query_map([project],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"step":r.get::<_,u32>(1)?,"item":r.get::<_,String>(2)?,"stage":r.get::<_,String>(3)?,"status":r.get::<_,String>(4)?,"account":r.get::<_,Option<String>>(5)?,"model":r.get::<_,Option<String>>(6)?,"started":r.get::<_,Option<String>>(7)?,"ended":r.get::<_,Option<String>>(8)?,"estimated_units":r.get::<_,f64>(9)?,"host_state":r.get::<_,Option<String>>(10)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut q=store.db.prepare("SELECT build_run,review_run,risk,mode,passed,caught FROM review WHERE project=?1 ORDER BY id DESC")?;
    let reviews=q.query_map([project],|r|Ok(json!({"build_run":r.get::<_,i64>(0)?,"review_run":r.get::<_,i64>(1)?,"risk":r.get::<_,String>(2)?,"mode":r.get::<_,String>(3)?,"passed":r.get::<_,bool>(4)?,"caught":r.get::<_,bool>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut q=store.db.prepare("SELECT id,account,stage,status,started,ended FROM run WHERE started IS NOT NULL AND julianday(coalesce(ended,?1))>=julianday('now','-1 day') ORDER BY id DESC LIMIT 1000")?;
    let sessions=q.query_map([now.to_string()],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"account":r.get::<_,Option<String>>(1)?,"stage":r.get::<_,String>(2)?,"status":r.get::<_,String>(3)?,"started":r.get::<_,String>(4)?,"ended":r.get::<_,Option<String>>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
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
            .filter(|a| {
                request["different"] != true
                    || request["builder_adapter"].as_str() != Some(a.adapter.as_str())
            })
            .flat_map(|a| a.accounts.iter())
            .filter(|name| machine.accounts.contains_key(*name))
            .collect::<std::collections::BTreeSet<_>>();
        run["eligible_accounts"] = json!(accounts);
    }
    drop(store);
    Ok(
        json!({"at":now.to_string(),"accounts":accounts,"samples":samples,"events":events,"run_details":details,"account_sessions":sessions,
        "reviews":reviews,"health":foreman::health::view(core,project)?,"ready":records::ready::list(&path)?,
        "direction":std::fs::read_to_string(path.join(".factory/direction.md"))?,
        "decisions":foreman::report::decisions(&path)?,"budget_overhead":config.budget.overhead,
        "audit_rate":config.audit.rate,"limits":machine.limits,"sittings":machine.owner,
        "sample_limit":10000,"sample_truncated":samples.len()==10000}),
    )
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
}
