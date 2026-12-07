//! Measured health and bounded corrective actions, assembled without model calls.
use super::{run, Foreman};
use crate::{
    check::size::Stats,
    git,
    records::{
        self,
        item::{Effort, Kind, Status, Step},
    },
};
use anyhow::{Context, Result};
use rusqlite::params;
use serde_json::{json, Value};
pub fn metric(core: &Foreman, project: &str, name: &str, value: f64) -> Result<()> {
    core.store()?.db.execute(
        "INSERT INTO metric(project,at,name,value) VALUES(?1,?2,?3,?4)",
        params![project, crate::state::now(), name, value],
    )?;
    Ok(())
}
pub fn strict(core: &Foreman, project: &str) -> Result<bool> {
    let count: i64 = core.store()?.db.query_row(
        "SELECT count(*) FROM metric WHERE project=?1 AND name='audit_missed' AND value>0",
        [project],
        |r| r.get(0),
    )?;
    let reverted:bool=core.store()?.db.query_row("SELECT coalesce((SELECT value FROM metric WHERE project=?1 AND name='revert_rate' ORDER BY rowid DESC LIMIT 1),0)>0.2 AND (SELECT count(*) FROM run WHERE project=?1 AND stage='build' AND status='merged')>=3",[project],|r|r.get(0))?;
    let missed_bugs: bool = core.store()?.db.query_row(
        "SELECT coalesce((SELECT value FROM metric WHERE project=?1 AND name='missed_bugs' ORDER BY rowid DESC LIMIT 1),0)>0",
        [project],
        |r| r.get(0),
    )?;
    Ok(count > 0 || reverted || missed_bugs)
}
pub fn record(
    core: &Foreman,
    project: &str,
    stats: Option<&Stats>,
    finishing: Option<i64>,
) -> Result<()> {
    let repo = core.store()?.project_path(project)?;
    let config = crate::config::ProjectConfig::load(&repo)?;
    let items = records::item::load(&repo)?;
    let missed_bugs: f64 = core.store()?.db.query_row(
        "SELECT coalesce(sum(value),0) FROM metric WHERE project=?1 AND name='audit_missed'",
        [project],
        |row| row.get(0),
    )?;
    metric(core, project, "missed_bugs", missed_bugs)?;
    let approved: usize = items
        .iter()
        .filter(|(_, item)| {
            matches!(
                item.status,
                Status::Planned | Status::Building | Status::Built | Status::Shipped
            )
        })
        .count();
    if let Some(direction) = std::fs::read_to_string(repo.join(".factory/direction.md"))
        .ok()
        .map(|text| crate::records::direction::Direction::parse(&text))
        .transpose()?
    {
        let off_direction = items
            .iter()
            .filter(|(_, item)| {
                matches!(
                    item.status,
                    Status::Planned | Status::Building | Status::Built | Status::Shipped
                ) && item.pillar.as_deref().map_or(true, |pillar| {
                    !direction.pillars.contains(&pillar.to_ascii_lowercase())
                })
            })
            .count() as f64;
        metric(
            core,
            project,
            "work_off_direction",
            off_direction / approved.max(1) as f64,
        )?;
    }
    let (input,output,overhead):(f64,f64,f64)=core.store()?.db.query_row("SELECT coalesce(sum(u.input),0),coalesce(sum(u.output),0),coalesce(sum(CASE WHEN u.stage!='build' THEN u.input+u.output ELSE 0 END),0) FROM usage u JOIN run r ON r.id=u.run WHERE r.project=?1",[project],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let builds: i64 = core.store()?.db.query_row(
        "SELECT count(*) FROM run WHERE project=?1 AND stage='build' AND (status='merged' OR id=?2)",
        params![project, finishing],
        |r| r.get(0),
    )?;
    let failures: i64 = core.store()?.db.query_row(
        "SELECT count(*) FROM event e JOIN run r ON r.id=e.run WHERE e.project=?1 AND e.to_status='failed' AND r.stage='build'",
        [project],
        |r| r.get(0),
    )?;
    let failure_rate = failures as f64 / (builds + failures).max(1) as f64;
    metric(core, project, "tokens", input + output)?;
    metric(
        core,
        project,
        "overhead",
        overhead / (input + output).max(1.),
    )?;
    metric(core, project, "verify_failure_rate", failure_rate)?;
    let overhead_ratio = overhead / (input + output).max(1.);
    let stretch = if overhead_ratio > config.budget.overhead {
        if config.budget.overhead > 0. {
            (overhead_ratio / config.budget.overhead)
                .ceil()
                .clamp(2., 8.)
        } else {
            8.
        }
    } else {
        1.
    };
    metric(core, project, "research_interval_multiplier", stretch)?;
    let mut health_failures = Vec::new();
    for level in ["dead_code", "complexity"] {
        if config.checks.contains_key(level) {
            let result = run::check(&repo, level);
            metric(
                core,
                project,
                &format!("{level}_check_failed"),
                if result.is_ok() { 0. } else { 1. },
            )?;
            if let Err(error) = result {
                health_failures.push(format!("{level}: {error:#}"));
                core.store()?.event(
                    Some(project),
                    "health_check_failed",
                    &format!("{level}: {error:#}"),
                )?;
            }
        }
    }

    if !health_failures.is_empty() {
        core.store()?.ask(
            project,
            "health",
            None,
            None,
            &json!({"title":"Health checks need attention","report":health_failures.join("\n\n")}),
        )?;
    }
    let shipped = items
        .iter()
        .filter(|(_, i)| i.status == Status::Shipped)
        .count();
    if shipped > 0 {
        metric(
            core,
            project,
            "tokens_per_shipped_item",
            (input + output) / shipped as f64,
        )?;
    }
    let reverts = git::git(&repo, &["log", "--format=%s"])?
        .lines()
        .filter(|s| s.starts_with("Revert \""))
        .count();
    metric(
        core,
        project,
        "revert_rate",
        reverts as f64 / builds.max(1) as f64,
    )?;
    if let Some(stats) = stats {
        metric(
            core,
            project,
            "net_lines",
            stats.added as f64 - stats.deleted as f64,
        )?;
        metric(core, project, "duplication", stats.duplication)?;
        let old: Vec<String> = {
            let store = core.store()?;
            let mut q=store.db.prepare("SELECT detail FROM event WHERE project=?1 AND kind='merge_stats' ORDER BY id DESC LIMIT 10")?;
            let rows = q
                .query_map([project], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            rows
        };
        let overlap = stats
            .files
            .iter()
            .filter(|f| {
                old.iter().any(|s| {
                    serde_json::from_str::<Value>(s).ok().is_some_and(|v| {
                        v["files"]
                            .as_array()
                            .is_some_and(|files| files.iter().any(|p| p == *f))
                    })
                })
            })
            .count();
        metric(
            core,
            project,
            "churn",
            overlap as f64 / stats.files.len().max(1) as f64,
        )?;
        core.store()?
            .event(Some(project), "merge_stats", &serde_json::to_string(stats)?)?;
        if stats.duplication > 0.2 && stats.added.saturating_sub(stats.deleted) > 150 {
            let existing = items.iter().any(|(_, i)| {
                i.source.starts_with("health/")
                    && !matches!(
                        i.status,
                        Status::Built | Status::Shipped | Status::Parked | Status::Rejected
                    )
            });
            if !existing {
                let id = records::item::new(
                    &repo,
                    "Reduce measured duplication".into(),
                    Kind::Plan,
                    format!("health/{}", &crate::state::now()[..10]),
                )?;
                let (path, mut item) = records::item::load(&repo)?
                    .into_iter()
                    .find(|(_, i)| i.id == id)
                    .context("health item missing")?;
                item.effort = Effort::S;
                item.done_when=vec!["Reduce the measured duplicate block without changing behaviour; standard checks pass".into()];
                item.steps = vec![Step {
                    n: 1,
                    title: "Extract the repeated block".into(),
                    effort: Effort::S,
                    status: Status::Planned,
                    irreversible: None,
                    owner: false,
                }];
                records::write_atomic(&path,&item.render(&format!("Measured duplication: {:.1}%. Restrict work to {}. Do not add dependencies.",stats.duplication*100.,stats.files.join(", ")))?)?;
            }
        }
    }
    if failure_rate > 0.3 && failures >= 3 {
        records::write_atomic(&repo.join(".factory/knowledge/smaller-steps.md"),"---\ntype: lesson\n---\nRepeated verification failures were measured. Prefer smaller independently verifiable steps and narrow tests.\n")?;
    }
    crate::views::run(&repo, false)?;
    run::commit(&repo, "Record measured health actions", &[".factory"])?;
    Ok(())
}
pub fn view(core: &Foreman, project: &str) -> Result<Value> {
    let store = core.store()?;
    let mut q = store.db.prepare(
        "SELECT name,value,at FROM metric WHERE project=?1 ORDER BY rowid DESC LIMIT 300",
    )?;
    let rows=q.query_map([project],|r|Ok(json!({"name":r.get::<_,String>(0)?,"value":r.get::<_,f64>(1)?,"at":r.get::<_,String>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"history":rows}))
}

pub fn nightly(
    core: &Foreman,
    machine: &crate::config::MachineConfig,
) -> Result<std::time::Duration> {
    let tz = if machine.owner.tz == "local" {
        jiff::tz::TimeZone::system()
    } else {
        jiff::tz::TimeZone::get(&machine.owner.tz)?
    };
    let now = jiff::Timestamp::now().to_zoned(tz.clone());
    let day = now.date().to_string();
    let tomorrow = now
        .date()
        .tomorrow()?
        .at(0, 0, 0, 0)
        .to_zoned(tz)?
        .timestamp();
    let projects = core.store()?.projects()?;
    for p in projects.as_array().into_iter().flatten() {
        let Some(name) = p["name"].as_str() else {
            continue;
        };
        let seen: i64 = core.store()?.db.query_row(
            "SELECT count(*) FROM event WHERE project=?1 AND kind='health_daily' AND detail=?2",
            params![name, day],
            |r| r.get(0),
        )?;
        if seen > 0 {
            continue;
        }
        let lock = core.repo_lock(name)?;
        let _guard = lock.lock().map_err(|_| anyhow::anyhow!("repo lock"))?;
        let repo = core.store()?.project_path(name)?;
        if super::owner::clean_main(&repo).is_ok() {
            if let Err(e) = record(core, name, None, None) {
                core.store()?
                    .event(Some(name), "health_error", &e.to_string())?;
            }
        }
        core.store()?.event(Some(name), "health_daily", &day)?;
    }
    Ok(std::time::Duration::from_secs(
        (tomorrow.as_second() - now.timestamp().as_second()).max(1) as u64,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measured_overhead_stretches_research_instead_of_immediately_repeating_it() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git::git(&repo, &["init", "-b", "main"]).unwrap();
        records::write_atomic(
            &repo.join(".factory/config.yaml"),
            "budget: {overhead: 0.15}\nresearch: {every_seconds: 60, idea_floor: 1}\n",
        )
        .unwrap();
        run::commit(&repo, "initial", &["."]).unwrap();
        let core = Foreman::open(&dir.path().join("home")).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO project(name,path) VALUES('test',?1)",
                [repo.to_str().unwrap()],
            )
            .unwrap();
        let id = core
            .store()
            .unwrap()
            .enqueue_stage("test", "@research", "research")
            .unwrap();
        let now = crate::state::now();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE run SET status='merged',ended=?2 WHERE id=?1",
                params![id, now],
            )
            .unwrap();
        core.store().unwrap().db.execute("INSERT INTO usage(at,run,account,stage,input,output,units) VALUES(?1,?2,'test','research',900,100,1000)",params![now,id]).unwrap();
        record(&core, "test", None, None).unwrap();
        let multiplier: f64 = core
            .store()
            .unwrap()
            .db
            .query_row(
                "SELECT value FROM metric WHERE name='research_interval_multiplier'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(multiplier, 7.);
        let config = crate::config::ProjectConfig::load(&repo).unwrap();
        let machine = crate::config::MachineConfig {
            autonomy: crate::config::Autonomy::Full,
            ..Default::default()
        };
        let due = super::super::stage::automatic(&core, &machine, "test", &repo, &config).unwrap();
        assert!(due.as_secs() > 360);
    }
    #[test]
    fn digest_flags_direction_drift_and_missed_bugs_raise_review_strictness() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git::git(&repo, &["init", "-b", "main"]).unwrap();
        records::write_atomic(
            &repo.join(".factory/config.yaml"),
            "checks: {quick: [], standard: [{extends: quick}]}\n",
        )
        .unwrap();
        records::write_atomic(&repo.join(".factory/direction.md"), "# Direction\n\n## Vision\nUseful work.\n\n## Pillars\n- **clarity**: plain language\n\n## Now\nShip.\n\n## Never\nNo secrets.\n").unwrap();
        let mut item = records::item::Item::parse("---\nid: T-1\ntitle: Aligned task\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [works]\nsteps: []\n---\n").unwrap();
        item.pillar = Some("unknown".into());
        records::write_atomic(
            &repo.join(".factory/items/T-1.md"),
            &item.render("Aligned task.").unwrap(),
        )
        .unwrap();
        run::commit(&repo, "initial", &["."]).unwrap();
        let core = Foreman::open(&dir.path().join("home")).unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "INSERT INTO project(name,path,paused,approved_direction) VALUES('test',?1,1,?2)",
                params![
                    repo.to_str().unwrap(),
                    std::fs::read_to_string(repo.join(".factory/direction.md")).unwrap()
                ],
            )
            .unwrap();
        record(&core, "test", None, None).unwrap();
        let off: f64 = core.store().unwrap().db.query_row(
            "SELECT value FROM metric WHERE project='test' AND name='work_off_direction' ORDER BY rowid DESC LIMIT 1",
            [],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(off, 1.);
        let digest = super::super::report::digest(&core).unwrap();
        assert!(digest.contains("work off direction (%): 100.0"), "{digest}");
        metric(&core, "test", "audit_missed", 1.).unwrap();
        record(&core, "test", None, None).unwrap();
        assert!(strict(&core, "test").unwrap());
    }
}
