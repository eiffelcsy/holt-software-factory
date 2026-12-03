//! Initialize a repository using detected build commands, preserving existing files.
use super::write_atomic;
use anyhow::Result;
use std::path::Path;
pub fn run(repo: &Path) -> Result<()> {
    let path = repo.join(crate::config::PATH);
    if !path.exists() {
        let mut config: serde_yaml_ng::Value =
            serde_yaml_ng::from_str(include_str!("../../assets/config.yaml"))?;
        let mut manifests = Vec::new();
        let mut commands: Vec<(&str, String)> = Vec::new();
        for (manifest, locks) in [
            (
                "package.json",
                vec![
                    "package-lock.json",
                    "yarn.lock",
                    "pnpm-lock.yaml",
                    "bun.lock",
                ],
            ),
            ("Cargo.toml", vec!["Cargo.lock"]),
            ("pyproject.toml", vec!["uv.lock", "poetry.lock"]),
            ("go.mod", vec!["go.sum"]),
            ("platformio.ini", vec![]),
            ("pom.xml", vec![]),
            ("build.gradle", vec!["gradle.lockfile"]),
            ("build.gradle.kts", vec!["gradle.lockfile"]),
            ("Gemfile", vec!["Gemfile.lock"]),
            ("composer.json", vec!["composer.lock"]),
        ] {
            if !repo.join(manifest).is_file() {
                continue;
            }
            manifests.push(manifest.to_string());
            for lock in locks {
                if repo.join(lock).is_file() {
                    manifests.push(lock.to_string());
                }
            }
            match manifest {
                "Cargo.toml" => {
                    commands.extend([
                        ("lint", "cargo clippy --all-targets -- -D warnings".into()),
                        ("test", "cargo test".into()),
                        ("build", "cargo build".into()),
                    ]);
                }
                "package.json" => {
                    let v: serde_json::Value =
                        serde_json::from_str(&std::fs::read_to_string(repo.join(manifest))?)?;
                    for name in ["lint", "typecheck", "test", "build"] {
                        if v["scripts"][name].is_string() {
                            commands.push((name, format!("npm run {name}")));
                        }
                    }
                }
                "pyproject.toml" => {
                    let t = std::fs::read_to_string(repo.join(manifest))?;
                    if t.contains("ruff") {
                        commands.push(("lint", "ruff check .".into()));
                    }
                    if t.contains("pytest") {
                        commands.push(("test", "pytest".into()));
                    }
                }
                "go.mod" => commands.extend([
                    ("lint", "go vet ./...".into()),
                    ("test", "go test ./...".into()),
                ]),
                "platformio.ini" => commands.push(("test", "pio test".into())),
                _ => {}
            }
        }
        if repo.join("Makefile").is_file() {
            let t = std::fs::read_to_string(repo.join("Makefile"))?;
            for name in ["check", "test"] {
                if t.lines().any(|l| l.starts_with(&format!("{name}:"))) {
                    commands.push((name, format!("make {name}")));
                }
            }
        }
        let step = |name: &str, run: &str| {
            serde_yaml_ng::to_value(serde_json::json!({"name":name,"run":run}))
        };
        let mut quick = Vec::new();
        let mut standard = vec![serde_yaml_ng::to_value(
            serde_json::json!({"extends":"quick"}),
        )?];
        for (name, run) in commands {
            if matches!(name, "lint" | "typecheck") {
                quick.push(step(name, &run)?);
            } else {
                standard.push(step(name, &run)?);
            }
        }
        config["checks"]["quick"] = quick.into();
        config["checks"]["standard"] = standard.into();
        config["irreversible"]["manifests"] = serde_yaml_ng::to_value(manifests)?;
        let text = serde_yaml_ng::to_string(&config)?
            .lines()
            .map(|l| format!("{l} # guessed\n"))
            .collect::<String>();
        write_atomic(&path, &text)?;
    }
    for dir in ["items", "rules", "knowledge", "work", "checks"] {
        let p = repo.join(format!(".factory/{dir}/.gitkeep"));
        if !p.exists() {
            write_atomic(&p, "")?;
        }
    }
    for (name, text) in [
        (
            ".factory/direction.md",
            "# Direction\n\n## Vision\n\n## Pillars\n\n## Now\n\n## Never\n",
        ),
        (
            "AGENTS.md",
            "# Project instructions\n\nRun `holt check quick` before stopping.\n",
        ),
    ] {
        let p = repo.join(name);
        if !p.exists() {
            write_atomic(&p, text)?;
        }
    }
    crate::views::run(repo, false)?;
    crate::sync_agents::run(repo, false)?;
    println!("Initialized {}", repo.display());
    Ok(())
}
