//! The one wrapper around the `git` CLI: diff, worktrees, trailers, rebase, fast-forward, tags. H-1.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Run `git <args>` in `repo` and return stdout; a non-zero exit is an error with git's stderr.
pub fn git(repo: &Path, args: &[&str]) -> Result<String> {
    git_env(repo, args, &[])
}
/// Run Git with per-command metadata overrides, without mutating the process environment.
pub fn git_env(repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String> {
    let out = Command::new("git")
        .envs(env.iter().copied())
        .args(args)
        .current_dir(repo)
        .output()
        .context("git is not installed")?;
    if !out.status.success() {
        bail!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The top of the work tree that holds `dir`.
pub fn root(dir: &Path) -> Result<PathBuf> {
    Ok(PathBuf::from(
        git(dir, &["rev-parse", "--show-toplevel"])?.trim(),
    ))
}

/// Files changed against `base`, committed or not, plus untracked ones. A git error gives no files.
pub fn changed_files(repo: &Path, base: &str) -> Vec<String> {
    let lines = |args: &[&str]| -> Vec<String> {
        git(repo, args)
            .map(|s| {
                s.lines()
                    .filter(|l| !l.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut files = match lines(&["merge-base", "HEAD", base]).first() {
        Some(mb) => lines(&["diff", "--name-only", mb]),
        None => Vec::new(),
    };
    for f in lines(&["ls-files", "--others", "--exclude-standard"]) {
        if !files.contains(&f) {
            files.push(f);
        }
    }
    files
}
