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
    if path.ends_with("pyproject.toml") {
        return super::python::dependencies(text);
    }
    if path.ends_with("go.mod") {
        return go_deps(text);
    }
    if path.ends_with("platformio.ini") {
        return platformio_deps(text);
    }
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

fn go_deps(text: &str) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let mut block = false;
    for line in text.lines() {
        let line = line.split_once("//").map_or(line, |(code, _)| code).trim();
        if line.is_empty() {
            continue;
        }
        if block && line == ")" {
            block = false;
            continue;
        }
        let fields: Vec<_> = line.split_whitespace().collect();
        let requirement = if block {
            fields.as_slice()
        } else {
            match fields.as_slice() {
                ["require", "("] => {
                    block = true;
                    continue;
                }
                ["require", rest @ ..] => rest,
                ["module" | "go" | "toolchain", value] if !value.contains(['(', ')', '"', '`']) => {
                    continue;
                }
                // Other directives and quoted/block syntax need manifest review.
                _ => return None,
            }
        };
        let [name, version] = requirement else {
            return None;
        };
        if !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/.-_~".contains(&b))
            || !version.starts_with('v')
            || !version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        {
            return None;
        }
        names.insert((*name).to_string());
    }
    (!block).then_some(names)
}

fn platformio_deps(text: &str) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let mut section = false;
    let mut active = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if line.starts_with('[') {
            if !line.ends_with(']') || line.len() <= 2 {
                return None;
            }
            section = true;
            active = false;
            continue;
        }
        let option = line.split_once('=').filter(|(key, _)| {
            !key.trim().is_empty()
                && key
                    .trim()
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
        let value = if let Some((key, value)) = option {
            if !section {
                return None;
            }
            active = key.trim().eq_ignore_ascii_case("lib_deps");
            if !active {
                continue;
            }
            value.trim()
        } else if active && raw.starts_with(char::is_whitespace) {
            line
        } else {
            // Unknown option syntax could hide a dependency declaration.
            return None;
        };
        let value = value.split_once(';').map_or(value, |(code, _)| code).trim();
        if value.is_empty() {
            continue;
        }
        for entry in value.split(',') {
            let (name, version) = entry
                .trim()
                .split_once('@')
                .map_or((entry.trim(), None), |(n, v)| (n.trim(), Some(v.trim())));
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" /_.-".contains(&b))
                || name.starts_with(['/', '.'])
                || name.ends_with('/')
                || name.matches('/').count() > 1
                || version.is_some_and(|v| {
                    v.is_empty()
                        || !v
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b" .-+^~<>=*".contains(&b))
                })
            {
                return None;
            }
            names.insert(name.to_string());
        }
    }
    Some(names)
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
    let decisions = git::git(repo, &["log", "--format=%B", &format!("{base}..{head}")])?;
    for line in decisions
        .lines()
        .filter(|l| l.starts_with("Decision:") && l.contains("| irreversible"))
    {
        findings.push(Finding {
            kind: "decision".into(),
            path: "commit".into(),
            name: line.into(),
            fingerprint: hash(&format!("decision\n{line}"))?,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_dependency_names() {
        let old = "module example.com/app\ngo 1.23\nrequire (\n example.com/a v1.0.0 // indirect\n example.com/removed v1.0.0\n)\n";
        let new = "module example.com/app\ngo 1.24\nrequire example.com/a v1.2.0\nrequire (\n example.com/added v2.0.0\n)\n";
        let old = deps("go.mod", old).expect("Go require block");
        let new = deps("go.mod", new).expect("Go require directives");
        assert_eq!(
            new.difference(&old).cloned().collect::<Vec<_>>(),
            ["example.com/added"]
        );
        assert!(deps("go.mod", "require (\n example.com/a v1.0.0\n").is_none());
        assert!(deps("go.mod", "require example.com/a\n").is_none());
        for text in [
            "require (example.com/a v1.0.0)",
            "replace example.com/a => ../a",
            "require \"example.com/a\" v1.0.0",
            "require (\nrequire example.com/a v1.0.0\n)",
        ] {
            assert!(deps("go.mod", text).is_none(), "{text}");
        }
    }

    #[test]
    fn platformio_dependency_names() {
        let old = "[env:board]\nlib_deps = owner/Library Name@^1.0, Removed@1.0\n";
        let new =
            "[env:board]\nplatform = test\nlib_deps =\n owner/Library Name @ ~2.0\n Added@3.0\n";
        let old = deps("platformio.ini", old).expect("inline libraries");
        let new = deps("platformio.ini", new).expect("multiline libraries");
        assert_eq!(new.difference(&old).cloned().collect::<Vec<_>>(), ["Added"]);
        for value in [
            "${common.lib_deps}",
            "https://example.com/lib.git",
            "file://local",
            "owner/Lib@",
            "Lib,,Other",
            "https://example.com/lib?ref=main",
        ] {
            assert!(
                deps("platformio.ini", &format!("[env:x]\nlib_deps = {value}\n")).is_none(),
                "{value}"
            );
        }
        assert!(deps(
            "platformio.ini",
            "[env:x]\nlib_deps =\n https://example.com/lib?ref=main\n"
        )
        .is_none());
        assert!(deps("platformio.ini", "[env:x]\nlib_deps: A\n").is_none());
    }

    #[test]
    fn existing_manifest_dependency_names() {
        assert_eq!(
            deps(
                "package.json",
                r#"{"dependencies":{"a":"1"},"devDependencies":{"b":"2"}}"#
            )
            .unwrap(),
            BTreeSet::from(["a".into(), "b".into()])
        );
        assert_eq!(
            deps(
                "Cargo.toml",
                "[dependencies]\na = \"1\"\n[target.'cfg(unix)'.build-dependencies]\nb = \"2\"\n"
            )
            .unwrap(),
            BTreeSet::from(["a".into(), "b".into()])
        );
    }

    #[test]
    fn dependency_gates_go_platformio_and_python() {
        for (path, old, bumped, added, ambiguous) in [
            (
                "pyproject.toml",
                "[project]\ndependencies = ['a>=1']\n",
                "[project]\ndependencies = ['a>=2']\n",
                "[project]\ndependencies = ['b>=1']\n",
                "[project]\ndependencies = unknown\n",
            ),
            (
                "go.mod",
                "require example.com/a v1.0.0\n",
                "require (\nexample.com/a v1.1.0\n)\n",
                "require example.com/b v1.0.0\n",
                "require (\n",
            ),
            (
                "platformio.ini",
                "[env:x]\nlib_deps = A@1\n",
                "[env:x]\nlib_deps =\n A@>=2\n",
                "[env:x]\nlib_deps = B@1\n",
                "[env:x]\nlib_deps = ${common.lib_deps}\n",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let repo = dir.path();
            git::git(repo, &["init", "-b", "main"]).unwrap();
            git::git(repo, &["config", "user.email", "test@example.com"]).unwrap();
            git::git(repo, &["config", "user.name", "Test"]).unwrap();
            let commit = |text: &str| {
                std::fs::write(repo.join(path), text).unwrap();
                git::git(repo, &["add", path]).unwrap();
                git::git(repo, &["commit", "--allow-empty", "-m", "fixture"]).unwrap();
                git::git(repo, &["rev-parse", "HEAD"])
                    .unwrap()
                    .trim()
                    .to_string()
            };
            let base = commit(old);
            let mut config = ProjectConfig::parse("base: main").unwrap();
            config.irreversible.paths.clear();
            config.irreversible.manifests = vec![path.into()];
            for text in [bumped, ""] {
                let head = commit(text);
                assert!(detect(repo, &base, &head, &config).unwrap().is_empty());
            }
            let head = commit(added);
            let findings = detect(repo, &base, &head, &config).unwrap();
            assert_eq!(findings.len(), 1);
            assert_eq!(findings[0].kind, "dependency");
            let head = commit(ambiguous);
            let findings = detect(repo, &base, &head, &config).unwrap();
            assert_eq!(findings.len(), 1);
            assert_eq!(findings[0].kind, "manifest");
            git::git(
                repo,
                &[
                    "commit",
                    "--allow-empty",
                    "-m",
                    "Owner decision",
                    "-m",
                    "Decision: external contract | irreversible",
                ],
            )
            .unwrap();
            let findings = detect(repo, "HEAD~1", "HEAD", &config).unwrap();
            assert_eq!(findings.len(), 1);
            assert_eq!(findings[0].kind, "decision");
        }
    }
}
