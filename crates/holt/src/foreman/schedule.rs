//! Pick ready work; wake on state changes and account reset times.
use super::{pace, Foreman};
use crate::{
    config::{MachineConfig, ProjectConfig},
    records::item,
};
use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use std::{sync::Arc, time::Duration};
pub fn tick(core: &Arc<Foreman>) -> Result<Duration> {
    let machine = MachineConfig::load(&core.home)?;
    let mut wait = Duration::from_secs(86400);
    let projects = core.store()?.projects()?;
    for project in projects.as_array().into_iter().flatten() {
        let Some(name) = project["name"].as_str() else {
            continue;
        };
        if let Some(until) = project["paused_until"]
            .as_str()
            .and_then(|s| s.parse::<jiff::Timestamp>().ok())
        {
            let delta = until.as_second() - jiff::Timestamp::now().as_second();
            if delta <= 0 {
                core.store()?.db.execute(
                    "UPDATE project SET paused=0,paused_until=NULL WHERE name=?1",
                    [name],
                )?;
            } else {
                wait = wait.min(Duration::from_secs(delta as u64));
                continue;
            }
        } else if project["paused"] == true {
            continue;
        }
        let path = core.store()?.project_path(name)?;
        let approved: Option<String> = core.store()?.db.query_row(
            "SELECT approved_direction FROM project WHERE name=?1",
            [name],
            |r| r.get(0),
        )?;
        if approved.as_deref()
            != Some(&std::fs::read_to_string(
                path.join(".factory/direction.md"),
            )?)
        {
            continue;
        }
        let config = ProjectConfig::load(&path)?;
        let steps = crate::records::ready::list(&path)?;
        for step in steps {
            let store = core.store()?;
            let existing:i64=store.db.query_row("SELECT count(*) FROM run WHERE project=?1 AND item=?2 AND step=?3 AND status!='cancelled'",params![name,step.item,step.step],|r|r.get(0))?;
            if existing == 0 {
                store.enqueue(name, &step.item, step.step)?;
            }
        }
        let queued: Vec<_> = core
            .store()?
            .runs(true)?
            .into_iter()
            .filter(|r| r.project == name && r.status == "queued")
            .collect();
        for run in queued.into_iter().rev() {
            let active = core
                .store()?
                .runs(true)?
                .into_iter()
                .filter(|r| {
                    matches!(
                        r.status.as_str(),
                        "starting" | "running" | "checking" | "passed" | "merging"
                    )
                })
                .count();
            if active >= machine.limits.max_parallel_runs {
                break;
            }
            let items = item::load(&path)?;
            let Some((_, item)) = items.iter().find(|(_, i)| i.id == run.item) else {
                continue;
            };
            let Some(step) = item.steps.iter().find(|s| s.n == run.step) else {
                continue;
            };
            if step.owner {
                continue;
            }
            if step.irreversible.is_some() {
                let answered:Option<i64>=core.store()?.db.query_row("SELECT id FROM needs_you WHERE project=?1 AND item=?2 AND step=?3 AND kind='irreversible' AND answer='approve'",params![name,run.item,run.step],|r|r.get(0)).optional()?;
                if answered.is_none() {
                    core.store()?.ask(
                        name,
                        "irreversible",
                        Some(&run.item),
                        Some(run.step),
                        &serde_json::json!({"choice":step.irreversible,"run":run.id}),
                    )?;
                    continue;
                }
            }
            let effort = serde_yaml_ng::to_string(&step.effort)?.trim().to_string();
            let route = config
                .route
                .get("build")
                .cloned()
                .unwrap_or_else(|| machine.agents.keys().cloned().collect());
            let mut selected = None;
            for worker in route {
                let (agent, model) = worker
                    .split_once(':')
                    .map_or((worker.as_str(), None), |(a, m)| (a, Some(m.to_string())));
                let Some(a) = machine.agents.get(agent) else {
                    continue;
                };
                for account_name in &a.accounts {
                    let Some(account) = machine.accounts.get(account_name) else {
                        continue;
                    };
                    let store = core.store()?;
                    let estimate = pace::estimate(&store, &effort)?;
                    if pace::can_start(
                        &store,
                        account_name,
                        account,
                        estimate,
                        jiff::Timestamp::now(),
                    )? {
                        selected = Some((
                            agent.to_string(),
                            a.adapter.clone(),
                            account_name.clone(),
                            model.clone(),
                        ));
                        break;
                    }
                    let reset: Option<String> = store
                        .db
                        .query_row(
                            "SELECT empty_until FROM account_state WHERE account=?1",
                            [account_name],
                            |r| r.get(0),
                        )
                        .optional()?
                        .flatten();
                    let due = reset
                        .and_then(|s| s.parse::<jiff::Timestamp>().ok())
                        .map(|t| t.as_second() - jiff::Timestamp::now().as_second())
                        .unwrap_or(300)
                        .max(1);
                    wait = wait.min(Duration::from_secs(due as u64));
                }
                if selected.is_some() {
                    break;
                }
            }
            let Some((agent, adapter, account, model)) = selected else {
                continue;
            };
            core.store()?.db.execute(
                "UPDATE run SET agent=?2,account=?3,model=?4 WHERE id=?1",
                params![run.id, agent, account, model],
            )?;
            core.change(run.id, "starting", "dispatching worker")?;
            let core = core.clone();
            let name = name.to_string();
            let machine = machine.clone();
            let effort = effort.clone();
            std::thread::spawn(move || {
                if let Err(e) = super::run::execute(
                    &core,
                    &machine,
                    run.id,
                    &name,
                    &adapter,
                    model.as_deref(),
                    &effort,
                ) {
                    let _ = super::run::fail(
                        &core,
                        run.id,
                        &format!("{e:#}"),
                        machine.limits.verify_tries,
                    );
                }
                core.notify();
            });
        }
    }
    Ok(wait)
}
