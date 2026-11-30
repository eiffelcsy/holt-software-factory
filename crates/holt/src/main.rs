//! `holt`: one binary for the CLI, the foreman, the checks and the MCP server (SPEC §12).
//!
//! Every command is a thin client: it parses arguments and calls into the library (`holt::…`).
//! Commands that change shared state go through the foreman's socket once it exists (H-5).

use clap::{Parser, Subcommand};
use holt::check::{baseline, levels, risk};
use holt::config::ProjectConfig;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// CLI commands (SPEC §12) not built yet, and the roadmap item that builds each (docs/implementation.md).
const LATER: &[(&str, &str)] = &[
    ("log", "H-4"),
    ("sync-agents", "H-3"),
    ("decisions", "H-5"),
    ("report", "H-5"),
    ("foreman", "H-5"),
    ("pause", "H-5"),
    ("resume", "H-5"),
    ("start", "H-5"),
    ("mcp", "H-5"),
    ("take", "H-6"),
    ("give", "H-6"),
    ("merge", "H-6"),
    ("audit", "H-6"),
    ("direction", "H-8"),
    ("ui", "H-10"),
];

#[derive(Parser)]
#[command(name = "holt", about = "A lean, agent-agnostic software factory")]
enum Cli {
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
        eprintln!("holt {name}: not built yet ({item} in docs/implementation.md)");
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
        Cli::Init => {
            holt::records::init::run(&repo_here()?)?;
            Ok(0)
        }
        Cli::New {
            title,
            kind,
            source,
        } => {
            holt::records::item::new(&repo_here()?, title, kind, source)?;
            Ok(0)
        }
        Cli::Move { id, status, reason } => {
            holt::records::item::move_item(&repo_here()?, &id, status, reason)?;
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
