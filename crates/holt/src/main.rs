//! `holt`: one binary for the CLI, the foreman, the checks and the MCP server (SPEC §12).
//!
//! Every command is a thin client: it parses arguments and calls into the library (`holt::…`).
//! Commands that change shared state go through the foreman's socket once it exists (H-5).

use clap::{Parser, Subcommand};
use holt::check::{baseline, levels, risk};
use holt::config::ProjectConfig;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// CLI commands (SPEC §12) not built yet, and the roadmap item that builds each (.factory/items/).
const LATER: &[(&str, &str)] = &[];

#[derive(Parser)]
#[command(name = "holt", about = "A lean, agent-agnostic software factory")]
enum Cli {
    #[command(name = "__worker", hide = true)]
    Worker,
    /// Manage the local foreman service.
    #[command(subcommand)]
    Foreman(ForemanCmd),
    /// Pause new work, optionally until an RFC3339 time.
    Pause {
        project: Option<String>,
        #[arg(long)]
        until: Option<String>,
    },
    /// Start or resume approved work.
    #[command(alias = "start")]
    Resume { project: Option<String> },
    /// Reserve an item or step for owner work.
    Take {
        id: String,
        #[arg(long)]
        step: Option<u32>,
    },
    /// Return an item or step to workers.
    Give {
        id: String,
        #[arg(long)]
        step: Option<u32>,
    },
    /// Reserve an item for this machine, committed and pushed so others skip it.
    Reserve {
        id: String,
        /// Drop the reservation instead, including another machine's stale one.
        #[arg(long)]
        release: bool,
    },
    /// Verify and merge a committed owner branch for an owned step.
    Merge {
        branch: String,
        #[arg(long)]
        item: String,
        #[arg(long)]
        step: u32,
    },
    /// Undo a merged build run: revert it through the queue and reopen the step.
    Undo {
        run: i64,
        #[arg(long)]
        reason: String,
    },
    /// Split a failed build step into smaller steps.
    Split {
        id: String,
        #[arg(long)]
        step: u32,
    },
    /// Draft project direction from a brief for owner approval.
    Direction { brief: String },
    /// Record an audit answer (ok or missed) for a Needs you question.
    Audit {
        id: i64,
        answer: String,
        #[arg(long)]
        note: Option<String>,
    },
    /// Open the native desktop application.
    Ui,
    /// Read decision trailers.
    Decisions,
    /// Report a local project item.
    Report { id: String },
    /// Serve MCP tools over stdio.
    Mcp,
    /// Call the local API (JSON parameters).
    Api {
        method: String,
        #[arg(default_value = "{}")]
        params: String,
    },
    /// Read the work log and commits for a step branch.
    Log { branch: String },
    /// Generate scoped agent instructions, skills and hooks.
    SyncAgents {
        #[arg(long)]
        check: bool,
    },
    /// Initialize project records and detect checks.
    Init,
    /// Create an item (IDs are allocated on main).
    New {
        title: String,
        #[arg(long, value_enum, default_value = "idea")]
        kind: holt::records::item::Kind,
        #[arg(long, default_value = "owner")]
        source: String,
    },
    /// Move an item through its lifecycle.
    Move {
        id: String,
        #[arg(value_enum)]
        status: holt::records::item::Status,
        #[arg(long)]
        reason: Option<String>,
    },
    /// List unblocked, planned steps in scheduling order.
    Ready {
        #[arg(long)]
        json: bool,
    },
    /// Regenerate roadmap, brainstorm and changelog.
    Views {
        #[arg(long)]
        check: bool,
    },
    /// Run a check level (default: the config's `default`), or one of the checks below.
    #[command(args_conflicts_with_subcommands = true)]
    Check {
        #[command(subcommand)]
        sub: Option<CheckCmd>,
        /// quick, standard, full, or any level in .factory/config.yaml
        level: Option<String>,
        /// Only print the route notes for what changed.
        #[arg(long)]
        routes: bool,
        /// Stop-hook mode: run `quick` if anything changed; red exits 2.
        #[arg(long, conflicts_with_all = ["routes", "level"])]
        stop: bool,
    },
    /// Bring records in from another process.
    #[command(subcommand)]
    Import(ImportCmd),
}

#[derive(Subcommand)]
enum ForemanCmd {
    Run,
    Install,
    Uninstall,
    Status,
    Add {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Subcommand)]
enum CheckCmd {
    /// The risk class of the change: low, normal or guarded.
    Risk {
        #[arg(long)]
        json: bool,
    },
    /// Coverage against its floors.
    Coverage {
        /// Lift the floors to today's numbers; never lowers one.
        #[arg(long)]
        raise: bool,
    },
    /// A tool's findings against their baseline.
    Findings {
        name: String,
        /// Lower the baseline to what's left; it never goes up.
        #[arg(long, conflicts_with = "init")]
        shrink: bool,
        /// Write the first baseline (refuses if one exists).
        #[arg(long)]
        init: bool,
        /// Only these files.
        files: Vec<String>,
    },
}

#[derive(Subcommand)]
enum ImportCmd {
    /// Split Otty's DEVLOG, BRAINSTORM, CHANGELOG and RULES into records (SPEC §14).
    Otty { path: PathBuf },
    /// Agent memory files (front matter `type: user|feedback|project|reference`) into .factory/knowledge/.
    Memory {
        dir: PathBuf,
        /// The repo to write into (default: the current one).
        #[arg(long)]
        repo: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let first = std::env::args().nth(1).unwrap_or_default();
    if let Some((name, item)) = LATER.iter().find(|(n, _)| *n == first) {
        eprintln!("holt {name}: not built yet ({item} in .factory/items/)");
        return ExitCode::from(2);
    }
    match run(Cli::parse()) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("holt: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn repo_here() -> anyhow::Result<PathBuf> {
    holt::git::root(Path::new("."))
}

fn run(cli: Cli) -> anyhow::Result<u8> {
    match cli {
        Cli::Worker => {
            holt::foreman::agent::worker()?;
            Ok(0)
        }
        Cli::Foreman(cmd) => {
            match cmd {
                ForemanCmd::Run => holt::foreman::run(&holt::config::home()?)?,
                ForemanCmd::Install => holt::foreman::service::install(&holt::config::home()?)?,
                ForemanCmd::Uninstall => holt::foreman::service::uninstall()?,
                ForemanCmd::Status => {
                    println!("{}", holt::api::call("status", serde_json::json!({}))?)
                }
                ForemanCmd::Add { path, name } => println!(
                    "{}",
                    holt::api::call(
                        "add_project",
                        serde_json::json!({"path":std::fs::canonicalize(path)?,"name":name})
                    )?
                ),
            }
            Ok(0)
        }
        Cli::Pause { project, until } => {
            println!(
                "{}",
                holt::api::call(
                    "pause",
                    serde_json::json!({"project":project,"until":until})
                )?
            );
            Ok(0)
        }
        Cli::Resume { project } => {
            println!(
                "{}",
                holt::api::call("resume", serde_json::json!({"project":project}))?
            );
            Ok(0)
        }
        Cli::Take { id, step } => {
            owner_action("take", id, step)?;
            Ok(0)
        }
        Cli::Give { id, step } => {
            owner_action("give", id, step)?;
            Ok(0)
        }
        Cli::Reserve { id, release } => {
            let project = holt::api::managed_project(&repo_here()?)?
                .ok_or_else(|| anyhow::anyhow!("register the project with the foreman first"))?;
            holt::api::call(
                "reserve",
                serde_json::json!({"project":project,"id":id,"release":release}),
            )?;
            Ok(0)
        }
        Cli::Split { id, step } => {
            owner_action("split", id, Some(step))?;
            Ok(0)
        }
        Cli::Merge { branch, item, step } => {
            let project = holt::api::managed_project(&repo_here()?)?
                .ok_or_else(|| anyhow::anyhow!("register the project first"))?;
            println!(
                "{}",
                holt::api::call(
                    "merge_owner",
                    serde_json::json!({"project":project,"id":item,"step":step,"branch":branch})
                )?
            );
            Ok(0)
        }
        Cli::Undo { run, reason } => {
            println!(
                "{}",
                holt::api::call("undo_run", serde_json::json!({"id":run,"reason":reason}))?
            );
            Ok(0)
        }
        Cli::Audit { id, answer, note } => {
            holt::api::call(
                "answer",
                serde_json::json!({"id":id,"answer":answer,"note":note}),
            )?;
            Ok(0)
        }
        Cli::Direction { brief } => {
            let project = holt::api::managed_project(&repo_here()?)?
                .ok_or_else(|| anyhow::anyhow!("register the project first"))?;
            println!(
                "{}",
                holt::api::call(
                    "draft_direction",
                    serde_json::json!({"project":project,"brief":brief})
                )?
            );
            Ok(0)
        }
        Cli::Ui => {
            let exe = std::env::current_exe()?;
            #[cfg(windows)]
            let candidates = [
                exe.parent().map(|p| p.join("../Holt.exe")),
                exe.parent().map(|p| p.join("../../dist/windows/Holt.exe")),
            ];
            #[cfg(unix)]
            let candidates = [
                exe.parent()
                    .and_then(|p| p.parent())
                    .map(|p| p.join("../dist/Holt.app/Contents/MacOS/Holt")),
                exe.parent().map(|p| p.join("../../MacOS/Holt")),
            ];
            if let Some(path) = candidates.into_iter().flatten().find(|p| p.exists()) {
                holt_platform::command(path).spawn()?;
            } else {
                #[cfg(windows)]
                anyhow::bail!("build or install Holt.exe first: scripts/build-app.ps1");
                #[cfg(unix)]
                {
                    let status = holt_platform::command("open")
                        .args(["-a", "Holt"])
                        .status()?;
                    anyhow::ensure!(status.success(), "build or install the native app first");
                }
            }
            Ok(0)
        }
        Cli::Decisions => {
            print!("{}", holt::foreman::report::decisions(&repo_here()?)?);
            Ok(0)
        }
        Cli::Report { id } => {
            print!("{}", holt::foreman::report::item(&repo_here()?, &id)?);
            Ok(0)
        }
        Cli::Mcp => {
            holt::mcp::run()?;
            Ok(0)
        }
        Cli::Api { method, params } => {
            let params = if params == "-" {
                std::io::read_to_string(std::io::stdin())?
            } else {
                params
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&holt::api::call(
                    &method,
                    serde_json::from_str(&params)?
                )?)?
            );
            Ok(0)
        }
        Cli::Log { branch } => {
            print!("{}", holt::records::worklog::log(&repo_here()?, &branch)?);
            Ok(0)
        }
        Cli::SyncAgents { check } => {
            holt::sync_agents::run(&repo_here()?, check)?;
            Ok(0)
        }
        Cli::Init => {
            holt::records::init::run(&repo_here()?)?;
            Ok(0)
        }
        Cli::New {
            title,
            kind,
            source,
        } => {
            let repo = repo_here()?;
            if let Some(project) = holt::api::managed_project(&repo)? {
                holt::api::call(
                    "new_item",
                    serde_json::json!({"project":project,"title":title,"kind":kind,"source":source}),
                )?;
            } else {
                holt::records::item::new(&repo, title, kind, source)?;
            }
            Ok(0)
        }
        Cli::Move { id, status, reason } => {
            let repo = repo_here()?;
            if let Some(project) = holt::api::managed_project(&repo)? {
                holt::api::call(
                    "move_item",
                    serde_json::json!({"project":project,"id":id,"status":status,"reason":reason}),
                )?;
            } else {
                holt::records::item::move_item(&repo, &id, status, reason)?;
            }
            Ok(0)
        }
        Cli::Views { check } => {
            holt::views::run(&repo_here()?, check)?;
            Ok(0)
        }
        Cli::Ready { json } => {
            let ready = holt::records::ready::list(&repo_here()?)?;
            if json {
                println!("{}", serde_json::to_string(&ready)?);
            } else {
                for r in ready {
                    println!("{}/{}  {:.2}  {}", r.item, r.step, r.value, r.title);
                }
            }
            Ok(0)
        }
        Cli::Check { stop: true, .. } => levels::stop(&repo_here()?),
        Cli::Check {
            sub, level, routes, ..
        } => {
            let repo = repo_here()?;
            let config = ProjectConfig::load(&repo)?;
            match sub {
                None => levels::run(&repo, &config, level.as_deref(), routes),
                Some(CheckCmd::Risk { json }) => risk::run(&repo, &config, json),
                Some(CheckCmd::Coverage { raise }) => baseline::coverage(&repo, &config, raise),
                Some(CheckCmd::Findings {
                    name,
                    shrink,
                    init,
                    files,
                }) => {
                    let mode = match (shrink, init) {
                        (true, _) => baseline::Mode::Shrink,
                        (_, true) => baseline::Mode::Init,
                        _ => baseline::Mode::Check,
                    };
                    baseline::findings(&repo, &config, &name, mode, &files)
                }
            }
        }
        Cli::Import(ImportCmd::Otty { path }) => holt::records::import_otty::run(&path),
        Cli::Import(ImportCmd::Memory { dir, repo }) => {
            let repo = match repo {
                Some(r) => r,
                None => repo_here()?,
            };
            holt::records::knowledge::import_memory(&dir, &repo)
        }
    }
}

fn owner_action(method: &str, id: String, step: Option<u32>) -> anyhow::Result<()> {
    let project = holt::api::managed_project(&repo_here()?)?
        .ok_or_else(|| anyhow::anyhow!("register the project with the foreman first"))?;
    holt::api::call(
        method,
        serde_json::json!({"project":project,"id":id,"step":step}),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Cli, LATER};
    use clap::CommandFactory;

    #[test]
    fn commands_are_unique_and_planned() {
        Cli::command().debug_assert();
        for (i, (name, item)) in LATER.iter().enumerate() {
            assert!(!LATER[..i].iter().any(|(n, _)| n == name), "{name} twice");
            assert!(item.starts_with("H-"), "{name} has no roadmap item");
            assert!(
                Cli::command().find_subcommand(name).is_none(),
                "{name} is built: drop it from LATER"
            );
        }
    }
}
