//! Code gates for governed paths and dependency manifest changes.
use crate::{config::ProjectConfig, git};
use anyhow::{Context, Result};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub kind: String,
    pub path: String,
    pub name: String,
    pub fingerprint: String,
}
fn hash(text: &str) -> Result<String> {
    let mut child = Command::new("git")
        .args(["hash-object", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .context("hash stdin")?
        .write_all(text.as_bytes())?;
    let out = child.wait_with_output()?;
    anyhow::ensure!(out.status.success(), "fingerprint failed");
    Ok(String::from_utf8(out.stdout)?.trim().into())
}
fn deps(path: &str, text: &str) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    if path.ends_with("package.json") {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        for section in [
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "peerDependencies",
        ] {
            if let Some(map) = v[section].as_object() {
                names.extend(map.keys().cloned());
            }
        }
        return Some(names);
    }
    if path.ends_with("Cargo.toml") {
        let mut active = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                active = line.trim_matches(['[', ']']).split('.').any(|s| {
                    matches!(
                        s,
                        "dependencies" | "dev-dependencies" | "build-dependencies"
                    )
                });
                if active
                    && line.ends_with(']')
                    && line
                        .trim_matches(['[', ']'])
                        .split('.')
                        .next_back()
                        .is_some_and(|s| {
                            !matches!(
                                s,
                                "dependencies" | "dev-dependencies" | "build-dependencies"
                            )
                        })
                {
                    names.insert(
                        line.trim_matches(['[', ']'])
                            .split('.')
                            .next_back()?
                            .trim_matches(['\'', '"'])
                            .to_string(),
                    );
                }
                continue;
            }
            if active && !line.starts_with('#') {
                if let Some((name, _)) = line.split_once('=') {
                    names.insert(name.trim().trim_matches(['\'', '"']).to_string());
                }
            }
        }
        return Some(names);
    }
    None
}
pub fn detect(repo: &Path, base: &str, head: &str, config: &ProjectConfig) -> Result<Vec<Finding>> {
    let changed = git::git(repo, &["diff", "--name-only", &format!("{base}...{head}")])?;
    let mut findings = Vec::new();
    for path in changed.lines() {
        let mut found = Vec::new();
        for pattern in &config.irreversible.paths {
            if super::glob_set(std::slice::from_ref(pattern))?.is_match(path) {
                found.push(("path", pattern.clone()));
            }
        }
        if !config.irreversible.manifests.is_empty()
            && super::glob_set(&config.irreversible.manifests)?.is_match(path)
        {
            let old = git::git(repo, &["show", &format!("{base}:{path}")]).unwrap_or_default();
            let new = git::git(repo, &["show", &format!("{head}:{path}")]).unwrap_or_default();
            match (deps(path, &old), deps(path, &new)) {
                (Some(old), Some(new)) => {
                    for name in new.difference(&old) {
                        found.push(("dependency", name.clone()));
                    }
                }
                _ => {
                    found.push(("manifest", path.to_string()));
                }
            }
        }
        for (kind, name) in found {
            let fingerprint = hash(&format!("{kind}\n{path}\n{name}"))?;
            findings.push(Finding {
                kind: kind.into(),
                path: path.into(),
                name,
                fingerprint,
            });
        }
    }
    Ok(findings)
}
