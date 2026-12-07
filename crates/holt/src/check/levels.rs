//! Run a check level: every command runs, failures are collected, routes add notes. H-1.

use crate::config::ProjectConfig;
use crate::git;
use anyhow::Result;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::os::fd::AsFd;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

/// `holt check [level] [--routes]`: run every command of the level (one failure doesn't hide another), print the
/// summary, then the route notes for what changed. Exit 1 if any command failed.
pub fn run(
    repo: &Path,
    config: &ProjectConfig,
    level: Option<&str>,
    routes_only: bool,
) -> Result<u8> {
    if !routes_only {
        super::stale::run(repo, config)?;
        crate::foreman::resource::check(repo, config, level.unwrap_or(config.default_level()))?;
        if let Err(e) = crate::records::worklog::check(repo) {
            eprintln!("{e:#}");
            return Ok(2);
        }
    }
    let mut results = Vec::new();
    if !routes_only {
        let steps = match config.level(level.unwrap_or(config.default_level())) {
            Ok(steps) => steps,
            Err(e) => {
                eprintln!("{e}");
                return Ok(2);
            }
        };
        for (name, cmd) in steps {
            println!("\n▶ {name}: {cmd}");
            let started = Instant::now();
            // Each check's stderr stays under its own header, where the failed-file scan reads it.
            let stderr =
                std::process::Stdio::from(std::io::stdout().as_fd().try_clone_to_owned()?);
            let ok = Command::new("sh")
                .args(["-c", cmd])
                .current_dir(repo)
                .env("FORCE_COLOR", "0")
                .stderr(stderr)
                .status()
                .is_ok_and(|s| s.success());
            results.push((name, ok, started.elapsed().as_secs_f64()));
        }
    }
    let changed = git::changed_files(repo, &config.base);
    let notes = route_notes(config, &changed)?;

    println!("\n── check ──");
    for (name, ok, secs) in &results {
        println!("{} {name} ({secs:.1}s)", if *ok { '✓' } else { '✗' });
    }
    if !notes.is_empty() {
        println!(
            "\nThis change also needs ({} files changed since {}):",
            changed.len(),
            config.base
        );
        for n in notes {
            println!("• {n}");
        }
    }
    let failed: Vec<_> = results.iter().filter(|r| !r.1).map(|r| r.0).collect();
    if failed.is_empty() {
        return Ok(0);
    }
    println!("\n{} failed: {}", failed.len(), failed.join(", "));
    Ok(1)
}

/// The `say` of every route whose `when` matches a changed file not in its `unless`, and whose `unless_changed`
/// matches none.
pub fn route_notes<'a>(config: &'a ProjectConfig, changed: &[String]) -> Result<Vec<&'a str>> {
    let mut notes = Vec::new();
    for r in &config.routes {
        let (when, unless, proof) = (
            super::glob_set(&r.when)?,
            super::glob_set(&r.unless)?,
            super::glob_set(&r.unless_changed)?,
        );
        let hit = changed
            .iter()
            .any(|f| when.is_match(f) && !unless.is_match(f));
        if hit && !changed.iter().any(|f| proof.is_match(f)) {
            notes.push(r.say.as_str());
        }
    }
    Ok(notes)
}

/// `holt check --stop`, every agent's stop hook (SPEC §12): with uncommitted changes, run `quick`; red → its last 60
/// lines on stderr and exit 2, so the agent keeps working. The same red state twice lets the agent stop, so a check it
/// can't fix never traps it, and a state already checked green is not run again.
pub fn stop(repo: &Path) -> Result<u8> {
    let status = git::git(repo, &["status", "--porcelain"])?;
    let step_branch =
        crate::records::worklog::step_branch(git::git(repo, &["branch", "--show-current"])?.trim())
            .is_some();
    if status.trim().is_empty() && !step_branch {
        return Ok(0);
    }
    // Include untracked bytes and HEAD: both can change while porcelain stays identical.
    let mut h = DefaultHasher::new();
    (
        status,
        git::git(repo, &["diff", "HEAD"]).unwrap_or_default(),
    )
        .hash(&mut h);
    git::git(repo, &["rev-parse", "HEAD"])
        .unwrap_or_default()
        .hash(&mut h);
    for file in git::git(repo, &["ls-files", "--others", "--exclude-standard"])?.lines() {
        std::fs::read(repo.join(file))
            .unwrap_or_default()
            .hash(&mut h);
    }
    let hash = format!("{:016x}", h.finish());
    let mark = repo
        .join(git::git(repo, &["rev-parse", "--git-dir"])?.trim())
        .join("holt-stop");
    let last = std::fs::read_to_string(&mark).unwrap_or_default();
    if last.split_whitespace().nth(1) == Some(hash.as_str()) {
        return Ok(0);
    }
    let out = Command::new(std::env::current_exe()?)
        .args(["check", "quick"])
        .current_dir(repo)
        .output()?;
    let green = out.status.success();
    std::fs::write(
        &mark,
        format!("{} {hash}\n", if green { "ok" } else { "red" }),
    )?;
    if green {
        return Ok(0);
    }
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<_> = text.trim().lines().collect();
    eprintln!(
        "holt check quick is red, so this isn't done yet. Fix it (or say plainly why it can't be fixed):\n\n{}",
        lines[lines.len().saturating_sub(60)..].join("\n")
    );
    Ok(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_with_unless_and_unless_changed() {
        let c = ProjectConfig::parse(
            r#"
routes:
  - { when: ["src/**"], unless: ["**/__tests__/**"], say: app }
  - { when: ["src/**"], unless_changed: ["docs/**"], say: docs }
"#,
        )
        .unwrap();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(route_notes(&c, &s(&["src/a.ts"])).unwrap(), ["app", "docs"]);
        assert_eq!(
            route_notes(&c, &s(&["src/__tests__/a.ts"])).unwrap(),
            ["docs"]
        );
        assert_eq!(
            route_notes(&c, &s(&["src/a.ts", "docs/x.md"])).unwrap(),
            ["app"]
        );
        assert!(route_notes(&c, &s(&["README.md"])).unwrap().is_empty());
    }
}
