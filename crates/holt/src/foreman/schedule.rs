//! Pick ready work; wake on state changes and account reset times.
use super::{pace, Foreman};
use crate::{
    config::{Billing, MachineConfig, ProjectConfig},
    records::item,
};
use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    },
    time::Duration,
};
static LAST_MAINTENANCE_SECS: AtomicI64 = AtomicI64::new(0);

pub fn tick(core: &Arc<Foreman>) -> Result<Duration> {
    let machine = MachineConfig::load(&core.home)?;
    let now_s = jiff::Timestamp::now().as_second();
    let prev_s = LAST_MAINTENANCE_SECS.load(Ordering::Relaxed);
    if now_s - prev_s >= 3600
        && LAST_MAINTENANCE_SECS
            .compare_exchange(prev_s, now_s, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    {
        if let Ok(store) = core.store() {
            let _ = rotate_logs_and_prune_db(&core.home, &store, 30);
        }
    }
    core.store()?.expire_owner_starts()?;
    detect_stalled_runs(core, &machine)?;
    super::ideas::reconcile(core)?;
    super::review::reconcile(core)?;
    let passed: Vec<_> = core
        .store()?
        .runs(true)?
        .into_iter()
        .filter(|r| r.stage == "build" && r.status == "passed")
        .collect();
    for run in passed {
        if let Err(e) = super::merge::merge(core, run.id) {
            super::run::fail(core, run.id, &e.to_string(), machine.limits.verify_tries)?;
        }
    }

    let mut wait = super::host::tick(core)?.min(
        super::sitting::tick(core, &machine)?
            .min(super::stage::tick(core, &machine)?)
            .min(super::health::nightly(core, &machine)?),
    );
    let projects = core.store()?.projects()?;
    let mut ordered = projects
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            Ok((
                p.clone(),
                project_ratio(&*core.store()?, &machine, p["name"].as_str().unwrap_or(""))?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    ordered.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (project, _) in &ordered {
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
        let exceeded = { daily_spend_exceeded(&*core.store()?, &machine)? };
        if let Some((spent, cap)) = exceeded {
            let store = core.store()?;
            let open_cap: i64 = store
                .db
                .query_row(
                    "SELECT count(*) FROM needs_you WHERE project=?1 AND kind='budget_cap' AND answered_at IS NULL",
                    [name],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if open_cap == 0 {
                let payload = serde_json::json!({
                    "spent_usd": (spent * 100.0).round() / 100.0,
                    "cap_usd": cap,
                    "reason": format!("Daily spend (${spent:.2}) reached your ${cap:.2} daily cap. Raise or clear the cap to resume new runs."),
                });
                let _ = store.ask(name, "budget_cap", None, None, &payload);
                super::notify_event(
                    &core.home,
                    "budget_cap",
                    &format!("Holt · Daily budget cap reached (${cap:.2})"),
                    &format!("Paused new runs on {name} after spending ${spent:.2} today."),
                );
            }
            continue;
        }
        wait = wait.min(super::stage::automatic(
            core, &machine, name, &path, &config,
        )?);
        let steps = crate::records::ready::list(&path)?;
        for step in steps {
            let store = core.store()?;
            // A merged run neither blocks a reopened step nor means the step is still ready.
            let existing:i64=store.db.query_row("SELECT count(*) FROM run WHERE project=?1 AND item=?2 AND step=?3 AND status NOT IN ('cancelled','merged')",params![name,step.item,step.step],|r|r.get(0))?;
            if existing == 0 {
                let id = store.enqueue(name, &step.item, step.step)?;
                // One Build click runs its item's chain (SPEC §7.9): a step whose item's last merged run was
                // owner-started is part of that click. A failure ends it, since its retry needs another click.
                let chained: bool = store.db.query_row("SELECT coalesce((SELECT force_start FROM run WHERE project=?1 AND item=?2 AND status='merged' AND stage IN ('plan','build') ORDER BY id DESC LIMIT 1),0)",params![name,step.item],|r|r.get(0))?;
                if chained {
                    store.owner_start(id)?;
                }
            }
        }
        let queued: Vec<_> = core
            .store()?
            .runs(true)?
            .into_iter()
            .filter(|r| r.project == name && r.status == "queued" && r.stage == "build")
            .collect();
        let target_branch = crate::config::target_branch(&path);
        if !queued.is_empty()
            && (!super::run::source_status(&path)?.trim().is_empty()
                || crate::git::git(&path, &["branch", "--show-current"])?.trim() != target_branch)
        {
            for run in &queued {
                core.waiting(
                    run.id,
                    &format!("Waiting for the project checkout to be clean and on {target_branch}"),
                )?;
            }
            wait = wait.min(Duration::from_secs(1));
            continue;
        }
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
                core.waiting(run.id, "Waiting for another worker to finish")?;
                break;
            }
            let items = item::load(&path)?;
            if let Some(hold) = &run.hold {
                let ready = items.iter().any(|(_, i)| {
                    i.id == *hold
                        && matches!(
                            i.status,
                            crate::records::item::Status::Built
                                | crate::records::item::Status::Shipped
                        )
                });
                if !ready {
                    core.waiting(
                        run.id,
                        "Waiting for the linked bug item to be built or shipped",
                    )?;
                    continue;
                }
            }
            let Some((_, item)) = items.iter().find(|(_, i)| i.id == run.item) else {
                continue;
            };
            // Conflict-aware parallel scheduling: serialize builds whose planned files_touched overlap
            // with an already-active build in the same project; let disjoint features run in parallel.
            if !item.files_touched.is_empty() {
                let active_builds: Vec<_> = core
                    .store()?
                    .runs(true)?
                    .into_iter()
                    .filter(|r| {
                        r.project == name
                            && r.stage == "build"
                            && r.item != run.item
                            && matches!(
                                r.status.as_str(),
                                "starting" | "running" | "checking" | "passed" | "merging"
                            )
                    })
                    .collect();
                let conflict = active_builds.iter().find_map(|active_run| {
                    let (_, other) = items.iter().find(|(_, i)| i.id == active_run.item)?;
                    let shared: Vec<&str> = item
                        .files_touched
                        .iter()
                        .filter(|f| other.files_touched.iter().any(|o| o == *f))
                        .map(String::as_str)
                        .collect();
                    if shared.is_empty() {
                        None
                    } else {
                        Some((other.id.as_str(), shared.join(", ")))
                    }
                });
                if let Some((other_id, shared)) = conflict {
                    core.waiting(
                        run.id,
                        &format!("Waiting for {other_id} to finish overlapping files ({shared})"),
                    )?;
                    continue;
                }
            }
            let Some(step) = item.steps.iter().find(|s| s.n == run.step) else {
                continue;
            };
            if step.owner
                || !matches!(
                    item.status,
                    crate::records::item::Status::Planned | crate::records::item::Status::Building
                )
            {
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
            let Some(resources) =
                super::resource::locks(&machine, &config, &["build", "quick", "standard"])
            else {
                continue;
            };
            if !super::resource::available(&*core.store()?, &resources, run.id)? {
                continue;
            }
            let effort = serde_yaml_ng::to_string(&step.effort)?.trim().to_string();
            let machine_lock = core.repo_lock("@machine")?;
            let machine_guard = machine_lock
                .lock()
                .map_err(|_| anyhow::anyhow!("machine config lock"))?;
            let machine = MachineConfig::load(&core.home)?;
            let force_start: bool = core.store()?.db.query_row(
                "SELECT force_start FROM run WHERE id=?1",
                [run.id],
                |r| r.get(0),
            )?;
            let mut route = build_route(&core.home, run.id);
            if route == "build" && config.route.contains_key("ui_build") && is_ui_build(item, step)
            {
                route = "ui_build".into();
            }
            let (selected, due) =
                select_with_pace(core, &machine, &config, &route, &effort, None, force_start)?;
            wait = wait.min(due);
            let Some(selected) = selected else {
                let stage_matches = |agent: &crate::config::Agent, st: &str| {
                    let canonical = match st {
                        "copilot" | "copilot_override" | "kickoff" | "blueprint" | "evolve"
                        | "workflow" | "direction" | "take" | "ask" | "prioritise" => "plan",
                        "ui_build" => "build",
                        other => other,
                    };
                    agent.stages.as_ref().map_or(true, |stages| {
                        st == "repair"
                            || st == "copilot_override"
                            || stages
                                .iter()
                                .any(|allowed| allowed == st || allowed == canonical)
                    })
                };
                let eligible = match config.route.get(route.as_str()) {
                    Some(crate::config::AgentRoute::Agents(names))
                        if names.iter().any(|n| {
                            machine
                                .agents
                                .get(n.split(':').next().unwrap_or(n))
                                .is_some_and(|a| !a.enabled || stage_matches(a, &route))
                        }) =>
                    {
                        names.iter().any(|n| {
                            machine
                                .agents
                                .get(n.split(':').next().unwrap_or(n))
                                .is_some_and(|agent| agent.enabled && stage_matches(agent, &route))
                        })
                    }
                    _ => machine
                        .agents
                        .values()
                        .any(|agent| agent.enabled && stage_matches(agent, &route)),
                };
                core.waiting(
                    run.id,
                    &if eligible && !force_start && !api_route(&machine, &config, &route, None) {
                        "No api account in the build route; press Start now to run it on your subscription".into()
                    } else if eligible {
                        format!(
                            "Waiting for account pacing or reset; scheduler retries in {} seconds",
                            due.as_secs()
                        )
                    } else {
                        format!(
                            "No enabled model is allowed for the {route} stage — open Models in the sidebar to enable one or allow it for {route}"
                        )
                    },
                )?;
                continue;
            };
            let Selection {
                agent,
                adapter,
                account,
                model,
                estimate,
            } = selected;
            core.store()?.db.execute(
                "UPDATE run SET agent=?2,account=?3,model=?4,estimated_units=?5 WHERE id=?1",
                params![run.id, agent, account, model, estimate],
            )?;
            core.store()?.start(run.id, &resources)?;
            drop(machine_guard);
            core.notify();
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

/// True ONLY for initial UI foundation / design-system shell builds, full revamps,
/// or explicit `[UI Polish]` waves — so Phase 2+ feature builds offload to the cheap `build` workhorse.
fn is_ui_build(item: &crate::records::item::Item, step: &crate::records::item::Step) -> bool {
    let step_lower = step.title.to_ascii_lowercase();
    let title_lower = item.title.to_ascii_lowercase();
    // Quick v2/v3 iterations go to the fast workhorse unless explicitly a full redesign/revamp.
    if step_lower.starts_with("[v") || step_lower.starts_with("tweak:") {
        return step_lower.contains("revamp") || step_lower.contains("redesign");
    }
    // Feature #1 (step 1) of a new blueprint establishes the UI design system & shell.
    if item.id.ends_with("-1") && step.n == 1 && item.source.starts_with("blueprint") {
        return true;
    }
    // Explicit UI-dedicated waves or revamps.
    [
        "[ui polish]",
        "ui foundation",
        "ui shell",
        "design system",
        "revamp",
        "redesign",
    ]
    .iter()
    .any(|kw| title_lower.contains(kw) || step_lower.contains(kw))
}

/// The route a build run uses: `build`, or the one an owner escalation stored in its request file (§7.8).
pub fn build_route(home: &std::path::Path, run: i64) -> String {
    std::fs::read_to_string(home.join("requests").join(format!("{run}.json")))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value["route"].as_str().map(String::from))
        .unwrap_or_else(|| "build".into())
}

/// True when some enabled account in the stage's route may run automatically.
/// Whether an agent selection could ever pick automatically runs on an api account.
pub fn api_route(
    machine: &MachineConfig,
    config: &ProjectConfig,
    stage: &str,
    excluded: Option<&str>,
) -> bool {
    let route = match config.route.get(stage) {
        Some(crate::config::AgentRoute::Agents(agents))
            if agents.iter().any(|w| {
                machine
                    .agents
                    .contains_key(w.split(':').next().unwrap_or(w))
            }) =>
        {
            agents.clone()
        }
        // If a cloned/existing repo references model names that don't exist on this machine,
        // automatically fall back to the user's own configured models instead of stalling.
        _ => machine.agents.keys().cloned().collect(),
    };
    route.iter().any(|worker| {
        machine
            .agents
            .get(worker.split(':').next().unwrap_or(worker))
            .is_some_and(|agent| {
                agent.enabled
                    && excluded != Some(agent.adapter.as_str())
                    && !agent.stages.as_ref().is_some_and(|stages| {
                        stage != "repair" && !stages.iter().any(|s| s == stage)
                    })
                    && agent.accounts.iter().any(|a| {
                        machine.billing(a) == Billing::Api
                            || machine.accounts.get(a).is_some_and(pace::is_unlimited)
                    })
            })
    })
}
pub struct Selection {
    pub agent: String,
    pub adapter: String,
    pub account: String,
    pub model: Option<String>,
    pub estimate: f64,
}
struct Ranking {
    dollars_last: bool,
    urgency: u64,
    cli_used_pct: f64,
    order: usize,
    account_units: f64,
}
pub fn select(
    core: &Foreman,
    machine: &MachineConfig,
    config: &ProjectConfig,
    stage: &str,
    effort: &str,
    excluded: Option<&str>,
) -> Result<(Option<Selection>, Duration)> {
    select_with_pace(core, machine, config, stage, effort, excluded, false)
}
pub fn select_with_pace(
    core: &Foreman,
    machine: &MachineConfig,
    config: &ProjectConfig,
    stage: &str,
    effort: &str,
    excluded: Option<&str>,
    owner: bool,
) -> Result<(Option<Selection>, Duration)> {
    let stage_allowed = |agent: &crate::config::Agent, st: &str| {
        let canonical = match st {
            "copilot" | "copilot_override" | "kickoff" | "blueprint" | "evolve" | "workflow"
            | "direction" | "take" | "ask" | "prioritise" => "plan",
            "ui_build" => "build",
            other => other,
        };
        agent.stages.as_ref().map_or(true, |stages| {
            st == "repair"
                || st == "copilot_override"
                || stages
                    .iter()
                    .any(|allowed| allowed == st || allowed == canonical)
        })
    };
    let route = match config.route.get(stage) {
        Some(crate::config::AgentRoute::Agents(agents))
            if agents.iter().any(|w| {
                machine
                    .agents
                    .get(w.split(':').next().unwrap_or(w))
                    .is_some_and(|a| !a.enabled || stage_allowed(a, stage))
            }) =>
        {
            agents.clone()
        }
        // If a project's route only references missing model names OR models whose stage filter
        // excludes this stage, automatically fall back to the user's other enabled models.
        _ => machine.agents.keys().cloned().collect(),
    };
    let now = jiff::Timestamp::now();
    let mut candidates = Vec::new();
    let mut wait = Duration::from_secs(86400);
    for (order, worker) in route.iter().enumerate() {
        let (name, model) = worker
            .split_once(':')
            .map_or((worker.as_str(), None), |(a, m)| (a, Some(m.to_string())));
        let Some(agent) = machine.agents.get(name).filter(|agent| agent.enabled) else {
            continue;
        };
        if !stage_allowed(agent, stage) {
            continue;
        }
        if excluded == Some(agent.adapter.as_str()) {
            continue;
        }
        for account_name in &agent.accounts {
            let Some(account) = machine.accounts.get(account_name) else {
                continue;
            };
            // Subscriptions run only when the owner acts, unless explicitly unlocked to Unlimited.
            if !owner
                && machine.billing(account_name) == Billing::Subscription
                && !pace::is_unlimited(account)
            {
                continue;
            }
            if account.monthly_cap_usd.is_some() {
                let status: serde_json::Value =
                    crate::adapter::call(&agent.adapter, "status", &serde_json::json!({}))?;
                if !status["units"]
                    .as_array()
                    .is_some_and(|units| units.iter().any(|u| u == "usd"))
                {
                    continue;
                }
            }
            let cli_used = crate::api::ui::cached_used_percent(&agent.adapter);
            if cli_used.is_some_and(|pct| pct >= 99.5) {
                wait = wait.min(Duration::from_secs(300));
                continue;
            }
            let store = core.store()?;
            pace::initialise(&store, account_name, account, now)?;
            let estimate = pace::estimate_for(&store, account_name, account, effort)?;
            let due = pace::next_due(&store, account_name, account, now)?;
            let urgency = if due <= 2700 { due } else { u64::MAX };
            let unpaced = owner || matches!(stage, "review" | "prioritise");
            let available = if unpaced {
                pace::can_finish(&store, account_name, account, estimate, now)?
            } else {
                pace::can_start(&store, account_name, account, estimate, now)?
            };
            if available {
                let ranking = Ranking {
                    dollars_last: account.monthly_cap_usd.is_some(),
                    urgency,
                    cli_used_pct: cli_used.unwrap_or(0.0),
                    order,
                    account_units: pace::telemetry(&store, account_name, account, now)?["windows"]
                        .as_array()
                        .and_then(|windows| windows.first())
                        .and_then(|window| window["used"].as_f64())
                        .unwrap_or_default(),
                };
                candidates.push((
                    ranking,
                    Selection {
                        agent: name.into(),
                        adapter: agent.adapter.clone(),
                        account: account_name.clone(),
                        model: model.clone(),
                        estimate,
                    },
                ));
            } else {
                let due = if unpaced {
                    due
                } else {
                    pace::next_start(&store, account_name, account, estimate, now)?
                };
                wait = wait.min(Duration::from_secs(due));
            }
        }
    }
    let explicit_route = config.route.contains_key(stage);
    candidates.sort_by(|a, b| {
        if explicit_route {
            a.0.order
                .cmp(&b.0.order)
                .then_with(|| a.0.dollars_last.cmp(&b.0.dollars_last))
                .then_with(|| a.0.urgency.cmp(&b.0.urgency))
                .then_with(|| a.0.cli_used_pct.total_cmp(&b.0.cli_used_pct))
                .then_with(|| b.0.account_units.total_cmp(&a.0.account_units))
        } else {
            a.0.dollars_last
                .cmp(&b.0.dollars_last)
                .then_with(|| a.0.urgency.cmp(&b.0.urgency))
                .then_with(|| a.0.cli_used_pct.total_cmp(&b.0.cli_used_pct))
                .then_with(|| b.0.account_units.total_cmp(&a.0.account_units))
                .then_with(|| a.0.order.cmp(&b.0.order))
        }
    });
    Ok((candidates.into_iter().next().map(|(_, s)| s), wait))
}
fn project_ratio(store: &crate::state::Store, machine: &MachineConfig, name: &str) -> Result<f64> {
    let share = machine.projects.get(name).map_or(1., |p| p.share);
    let now = jiff::Timestamp::now();
    let since = now
        .checked_sub(jiff::SignedDuration::from_hours(168))?
        .to_string();
    let mut ratio = 0.;
    for (account, a) in &machine.accounts {
        let denominator = a.monthly_cap_usd.unwrap_or_else(|| {
            a.windows
                .iter()
                .filter_map(|w| pace::seconds(w).ok().map(|s| (s, w)))
                .max_by_key(|(s, _)| *s)
                .and_then(|(_, w)| a.guess.get(w).copied())
                .unwrap_or(20_000_000.)
        });
        let actual:f64=store.db.query_row("SELECT coalesce(sum(u.units),0) FROM usage u JOIN run r ON r.id=u.run WHERE r.project=?1 AND u.account=?2 AND julianday(u.at)>=julianday(?3)",params![name,account,since],|r|r.get(0))?;
        let reserved:f64=store.db.query_row("SELECT coalesce(sum(max(0,estimated_units-coalesce((SELECT sum(units) FROM usage WHERE usage.run=run.id),0))),0) FROM run WHERE project=?1 AND account=?2 AND status IN ('starting','running','checking','passed','merging')",params![name,account],|r|r.get(0))?;
        ratio += (actual + reserved) / denominator;
    }
    Ok(ratio / share)
}

/// Flag active runs that have produced zero progress/events for longer than `threshold_secs`
/// so the owner gets a non-destructive Retry / Stop / Keep waiting card in Next.
fn detect_stalled_runs(core: &Arc<Foreman>, machine: &MachineConfig) -> Result<()> {
    let threshold_secs = machine.limits.run_timeout_seconds.clamp(300, 900) as i64;
    let now_ts = jiff::Timestamp::now().as_second();
    let store = core.store()?;
    let active: Vec<_> = store
        .runs(true)?
        .into_iter()
        .filter(|r| matches!(r.status.as_str(), "starting" | "running" | "checking"))
        .collect();
    for r in active {
        let last_event: Option<String> = store
            .db
            .query_row("SELECT max(at) FROM event WHERE run=?1", [r.id], |row| {
                row.get(0)
            })
            .optional()?
            .flatten();
        let last_str = last_event.as_deref().or(r.started.as_deref());
        let Some(last_ts) = last_str.and_then(|s| s.parse::<jiff::Timestamp>().ok()) else {
            continue;
        };
        let idle = now_ts - last_ts.as_second();
        if idle <= threshold_secs {
            continue;
        }
        // Avoid spamming if a stalled prompt was recently answered ("keep") or is already open.
        let recent_prompt: Option<String> = store
            .db
            .query_row(
                "SELECT max(created) FROM needs_you WHERE project=?1 AND kind='stalled' AND item IS ?2 AND step IS ?3",
                params![r.project, r.item, r.step],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        if let Some(prev_ts) = recent_prompt.and_then(|s| s.parse::<jiff::Timestamp>().ok()) {
            if now_ts - prev_ts.as_second() < threshold_secs {
                continue;
            }
        }
        let payload = serde_json::json!({
            "run": r.id,
            "stage": r.stage,
            "agent": r.agent,
            "idle_seconds": idle,
            "reason": format!(
                "No worker activity for {}m {}s — retry, switch model, or stop this run.",
                idle / 60,
                idle % 60
            ),
        });
        let item_opt = (!r.item.is_empty()).then_some(r.item.as_str());
        store.ask(&r.project, "stalled", item_opt, Some(r.step), &payload)?;
        let _ = store.event(
            Some(&r.project),
            "stalled_detected",
            &format!("run #{} ({}) idle {}s", r.id, r.stage, idle),
        );
        let title = format!("Holt · {} stalled", r.project);
        let body = format!(
            "{} ({}) has been idle for {}m {}s.",
            if r.item.is_empty() { "Run" } else { &r.item },
            r.stage,
            idle / 60,
            idle % 60
        );
        let home_clone = core.home.clone();
        std::thread::spawn(move || {
            super::notify_event(&home_clone, "stalled", &title, &body);
        });
    }
    Ok(())
}

/// Rotates oversized logs (>5 MB), prunes SQLite `event` rows older than `keep_days`,
/// and garbage-collects finished worktrees older than 1 hour.
pub fn rotate_logs_and_prune_db(
    home: &Path,
    store: &crate::state::Store,
    keep_days: i64,
) -> Result<(usize, usize)> {
    const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
    let mut rotated = 0usize;
    for name in ["foreman.log", "foreman.err", "update.log"] {
        let path = home.join(name);
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > MAX_LOG_BYTES {
                let backup = home.join(format!("{name}.1"));
                let _ = std::fs::remove_file(&backup);
                if std::fs::rename(&path, &backup).is_ok() {
                    let _ = std::fs::write(&path, "");
                    rotated += 1;
                }
            }
        }
    }
    let cutoff =
        (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(keep_days * 24)).to_string();
    let pruned = store.db.execute(
        "DELETE FROM event WHERE at < ?1 AND (run IS NULL OR run NOT IN (SELECT id FROM run WHERE status IN ('queued','starting','running','checking','passed','merging')))",
        [&cutoff],
    )?;
    let mut keep_wt = std::collections::HashSet::new();
    if let Ok(mut q) = store.db.prepare(
        "SELECT project, branch FROM run WHERE status IN ('queued','starting','running','checking','passed','merging','waiting_review') AND branch IS NOT NULL",
    ) {
        if let Ok(rows) =
            q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        {
            for row in rows.flatten() {
                keep_wt.insert((row.0, row.1.replace('/', "-")));
            }
        }
    }
    let wt_root = home.join("worktrees");
    if let Ok(projs) = std::fs::read_dir(&wt_root) {
        for pe in projs.flatten() {
            let pp = pe.path();
            let Some(pname) = pp.file_name().and_then(|s| s.to_str()).map(String::from) else {
                continue;
            };
            if let Ok(wts) = std::fs::read_dir(&pp) {
                for we in wts.flatten() {
                    let wp = we.path();
                    if !wp.is_dir() {
                        continue;
                    }
                    let Some(wname) = wp.file_name().and_then(|s| s.to_str()).map(String::from)
                    else {
                        continue;
                    };
                    if keep_wt.contains(&(pname.clone(), wname)) {
                        continue;
                    }
                    let old_enough = we
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age > Duration::from_secs(3600));
                    if old_enough {
                        let _ = std::fs::remove_dir_all(&wp);
                    }
                }
            }
        }
    }
    Ok((rotated, pruned))
}

fn daily_spend_exceeded(
    store: &crate::state::Store,
    machine: &MachineConfig,
) -> Result<Option<(f64, f64)>> {
    let Some(cap) = machine.limits.daily_spend_cap_usd.filter(|&c| c > 0.0) else {
        return Ok(None);
    };
    let spent: f64 = store
        .db
        .query_row(
            "SELECT COALESCE(SUM(cost_usd), 0.0) FROM usage WHERE substr(at, 1, 10) = date('now')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0.0);
    if spent >= cap {
        Ok(Some((spent, cap)))
    } else {
        Ok(None)
    }
}

/// Pauses `project` if the last `N` finished runs all failed without merging.
pub fn check_circuit_breaker(
    core: &Foreman,
    project: &str,
    machine: &MachineConfig,
) -> Result<bool> {
    let threshold = machine.limits.circuit_breaker_failures;
    if threshold == 0 {
        return Ok(false);
    }
    let store = core.store()?;
    let mut stmt = store.db.prepare(
        "SELECT status, summary FROM run WHERE project=?1 AND status IN ('merged','needs_owner','failed') ORDER BY id DESC LIMIT ?2",
    )?;
    let rows: Vec<(String, Option<String>)> = stmt
        .query_map(params![project, threshold as i64], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() < threshold as usize || rows.iter().any(|(st, _)| st == "merged") {
        return Ok(false);
    }
    let open_cb: i64 = store
        .db
        .query_row(
            "SELECT count(*) FROM needs_you WHERE project=?1 AND kind='circuit_breaker' AND answered_at IS NULL",
            [project],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if open_cb > 0 {
        return Ok(false);
    }
    store
        .db
        .execute("UPDATE project SET paused=1 WHERE name=?1", [project])?;
    let last_err = rows
        .first()
        .and_then(|(_, s)| s.as_deref())
        .unwrap_or("consecutive worker failures");
    let payload = serde_json::json!({
        "failures": threshold,
        "last_error": last_err,
        "reason": format!(
            "Auto-paused {project} after {threshold} consecutive failed runs (latest: {last_err}). Check model/API health before resuming."
        ),
    });
    store.ask(project, "circuit_breaker", None, None, &payload)?;
    let _ = store.event(
        Some(project),
        "circuit_breaker",
        &format!("auto-paused after {threshold} consecutive failures"),
    );
    drop(stmt);
    drop(store);
    let home_clone = core.home.clone();
    let title = format!("Holt · {project} auto-paused");
    let body = format!("Circuit breaker tripped after {threshold} consecutive failures.");
    std::thread::spawn(move || {
        super::notify_event(&home_clone, "circuit_breaker", &title, &body);
    });
    core.notify();
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_review_finishes_existing_work_without_relaxing_account_caps() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let machine:MachineConfig=serde_json::from_value(serde_json::json!({"agents":{"fake":{"adapter":"unused","accounts":["a"]}},"accounts":{"a":{"windows":["5h"],"guess":{"5h":2000000},"billing":"api"}}})).unwrap();
        let config = ProjectConfig::parse("checks: {quick: []}").unwrap();
        let now = jiff::Timestamp::now();
        pace::initialise(&core.store().unwrap(), "a", &machine.accounts["a"], now).unwrap();
        core.store().unwrap().db.execute("INSERT INTO usage(at,account,stage,effort,units) VALUES(?1,'a','build','L',300000)",[now.to_string()]).unwrap();
        assert!(select(&core, &machine, &config, "build", "S", None)
            .unwrap()
            .0
            .is_none());
        assert!(select(&core, &machine, &config, "review", "S", None)
            .unwrap()
            .0
            .is_some());
        assert!(select(&core, &machine, &config, "prioritise", "S", None)
            .unwrap()
            .0
            .is_some());
        core.store()
            .unwrap()
            .db
            .execute("UPDATE usage SET units=1999999", [])
            .unwrap();
        assert!(select(&core, &machine, &config, "review", "S", None)
            .unwrap()
            .0
            .is_none());
        core.store()
            .unwrap()
            .db
            .execute("UPDATE usage SET units=0", [])
            .unwrap();
        core.store()
            .unwrap()
            .db
            .execute(
                "UPDATE account_state SET empty_until=?1",
                [now.checked_add(jiff::SignedDuration::from_hours(1))
                    .unwrap()
                    .to_string()],
            )
            .unwrap();
        assert!(select(&core, &machine, &config, "review", "S", None)
            .unwrap()
            .0
            .is_none());
        assert!(
            select_with_pace(&core, &machine, &config, "build", "S", None, true)
                .unwrap()
                .0
                .is_none()
        );
    }
    #[test]
    fn force_start_bypasses_soft_pacing_while_keeping_hard_caps() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let machine:MachineConfig=serde_json::from_value(serde_json::json!({"agents":{"fake":{"adapter":"unused","accounts":["a"]}},"accounts":{"a":{"windows":["5h"],"guess":{"5h":2000000}}}})).unwrap();
        let config = ProjectConfig::parse("checks: {quick: []}").unwrap();
        let now = jiff::Timestamp::now();
        pace::initialise(&core.store().unwrap(), "a", &machine.accounts["a"], now).unwrap();
        core.store().unwrap().db.execute("INSERT INTO usage(at,account,stage,effort,units) VALUES(?1,'a','build','L',300000)",[now.to_string()]).unwrap();
        assert!(
            select_with_pace(&core, &machine, &config, "build", "S", None, false)
                .unwrap()
                .0
                .is_none()
        );
        assert!(
            select_with_pace(&core, &machine, &config, "build", "S", None, true)
                .unwrap()
                .0
                .is_some()
        );
    }
    #[test]
    fn disabled_models_are_excluded_from_routing_and_review_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let machine: MachineConfig = serde_json::from_value(serde_json::json!({
            "agents": {
                "off": {"adapter": "disabled-adapter", "accounts": ["a"], "enabled": false},
                "on": {"adapter": "enabled-adapter", "accounts": ["b"], "enabled": true}
            },
            "accounts": {
                "a": {"windows": ["5h"], "guess": {"5h": 2000000}, "billing": "api"},
                "b": {"windows": ["5h"], "guess": {"5h": 2000000}, "billing": "api"}
            }
        }))
        .unwrap();
        let config =
            ProjectConfig::parse("checks: {quick: []}\nroute: {build: [off, on]}").unwrap();
        let now = jiff::Timestamp::now();
        for account in ["a", "b"] {
            pace::initialise(
                &core.store().unwrap(),
                account,
                &machine.accounts[account],
                now,
            )
            .unwrap();
        }
        let selected = select(&core, &machine, &config, "build", "S", None)
            .unwrap()
            .0
            .unwrap();
        assert_eq!(selected.agent, "on");
        assert_eq!(selected.adapter, "enabled-adapter");
        let fallback = select(
            &core,
            &machine,
            &config,
            "review",
            "S",
            Some("disabled-adapter"),
        )
        .unwrap()
        .0
        .unwrap();
        assert_eq!(fallback.agent, "on");
        assert_eq!(fallback.adapter, "enabled-adapter");
        assert!(select(
            &core,
            &machine,
            &config,
            "review",
            "S",
            Some("enabled-adapter")
        )
        .unwrap()
        .0
        .is_none());
        let off_route = ProjectConfig::parse("route: {build: [off]}").unwrap();
        assert!(
            select_with_pace(&core, &machine, &off_route, "build", "S", None, true)
                .unwrap()
                .0
                .is_none()
        );
    }
    #[test]
    fn nothing_automatic_lands_on_a_subscription() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let machine: MachineConfig = serde_json::from_value(serde_json::json!({
            "agents": {
                "cli": {"adapter": "claude", "accounts": ["sub"]},
                "custom": {"adapter": "openai-compatible", "accounts": ["key"], "secret_ref": "holt-custom:x"}
            },
            "accounts": {
                "sub": {"windows": ["5h"], "guess": {"5h": 2000000}},
                "key": {"windows": ["5h"], "guess": {"5h": 2000000}}
            }
        }))
        .unwrap();
        // Fail-safe default: a CLI account is a subscription, a key-only account is api.
        assert_eq!(machine.billing("sub"), Billing::Subscription);
        assert_eq!(machine.billing("key"), Billing::Api);
        let now = jiff::Timestamp::now();
        for account in ["sub", "key"] {
            pace::initialise(
                &core.store().unwrap(),
                account,
                &machine.accounts[account],
                now,
            )
            .unwrap();
        }
        let cli = ProjectConfig::parse("checks: {quick: []}\nroute: {build: [cli]}").unwrap();
        for stage in ["build", "review", "plan", "research", "repair"] {
            assert!(select(&core, &machine, &cli, stage, "S", None)
                .unwrap()
                .0
                .is_none_or(|s| s.agent == "custom"));
        }
        assert_eq!(
            select_with_pace(&core, &machine, &cli, "build", "S", None, true)
                .unwrap()
                .0
                .unwrap()
                .agent,
            "cli"
        );
        let both = ProjectConfig::parse("route: {build: [cli, custom]}").unwrap();
        assert_eq!(
            select(&core, &machine, &both, "build", "S", None)
                .unwrap()
                .0
                .unwrap()
                .agent,
            "custom"
        );
        assert!(api_route(&machine, &both, "build", None));
        assert!(!api_route(&machine, &cli, "build", None));
        // The review card must not blame capacity when only the subscription can review.
        assert!(!api_route(
            &machine,
            &both,
            "build",
            Some("openai-compatible")
        ));
        let mut builder_only = machine.clone();
        builder_only.agents.get_mut("custom").unwrap().stages = Some(vec!["build".into()]);
        assert!(!api_route(
            &builder_only,
            &ProjectConfig::parse("checks: {quick: []}").unwrap(),
            "review",
            None
        ));
    }

    #[test]
    fn build_route_defaults_to_build_and_follows_an_escalation() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(build_route(dir.path(), 7), "build");
        std::fs::create_dir_all(dir.path().join("requests")).unwrap();
        std::fs::write(
            dir.path().join("requests/7.json"),
            r#"{"builder_adapter":"x"}"#,
        )
        .unwrap();
        assert_eq!(build_route(dir.path(), 7), "build");
        std::fs::write(
            dir.path().join("requests/7.json"),
            r#"{"builder_adapter":"x","route":"plan"}"#,
        )
        .unwrap();
        assert_eq!(build_route(dir.path(), 7), "plan");
    }

    #[test]
    fn copilot_override_respects_selected_agent_even_with_stage_filter() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let mut machine: MachineConfig = serde_json::from_value(serde_json::json!({
            "agents": {
                "antigravity": {"adapter": "antigravity", "accounts": ["agy-sub"]},
                "deepseek": {"adapter": "holt-agent-api", "accounts": ["ds-api"], "stages": ["build", "review"]}
            },
            "accounts": {
                "agy-sub": {"windows": ["5h"], "guess": {"5h": 2000000}},
                "ds-api": {"windows": ["1d"], "guess": {"1d": 2000000}}
            }
        }))
        .unwrap();
        // Even when deepseek is restricted to [build, review] and antigravity has no stage filter,
        // an explicit copilot_override must pick deepseek rather than falling back to antigravity.
        let mut cfg = ProjectConfig::parse("checks: {quick: []}").unwrap();
        cfg.route.insert(
            "copilot_override".into(),
            crate::config::AgentRoute::Agents(vec!["deepseek".into()]),
        );
        let picked = select_with_pace(&core, &machine, &cfg, "copilot_override", "S", None, true)
            .unwrap()
            .0
            .expect("should select deepseek");
        assert_eq!(picked.agent, "deepseek");
        // Also verify when stages only lists [plan, review]
        machine.agents.get_mut("deepseek").unwrap().stages =
            Some(vec!["plan".into(), "review".into()]);
        let picked2 = select_with_pace(&core, &machine, &cfg, "copilot_override", "S", None, true)
            .unwrap()
            .0
            .expect("should select deepseek");
        assert_eq!(picked2.agent, "deepseek");
    }

    #[test]
    fn unlimited_subscription_runs_automatically_on_build_without_switching() {
        let dir = tempfile::tempdir().unwrap();
        let core = Foreman::open(dir.path()).unwrap();
        let machine: MachineConfig = serde_json::from_value(serde_json::json!({
            "agents": {
                "antigravity": {"adapter": "antigravity", "accounts": ["agy-sub"]},
                "deepseek": {"adapter": "openai-compatible", "accounts": ["ds-api"], "secret_ref": "holt-custom:x"}
            },
            "accounts": {
                "agy-sub": {"windows": ["5h", "7d"], "guess": {"5h": 1000000000000.0, "7d": 1000000000000.0}},
                "ds-api": {"windows": ["1d"], "guess": {"1d": 1000000000000.0}}
            }
        }))
        .unwrap();
        let cfg = ProjectConfig::parse("route: {build: [antigravity, deepseek]}").unwrap();
        assert!(api_route(&machine, &cfg, "build", None));
        let picked = select(&core, &machine, &cfg, "build", "S", None)
            .unwrap()
            .0
            .expect("should select antigravity automatically");
        assert_eq!(picked.agent, "antigravity");
    }
}
