//! `.factory/config.yaml` (project) and `~/.holt/config.yaml` (machine): types, load, validate. H-1, H-2, H-5.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

pub const PATH: &str = ".factory/config.yaml";

/// The project config. Unknown keys are an error, so a typo fails loudly.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectConfig {
    /// Diff base for changed files.
    #[serde(default = "default_base")]
    pub base: String,
    /// Item id prefix (H-2); default: the repo name's first letter.
    pub id_prefix: Option<String>,
    #[serde(default)]
    pub irreversible: Irreversible,
    /// Check levels by name, plus `default: <level>`.
    #[serde(default)]
    pub checks: BTreeMap<String, Level>,
    #[serde(default)]
    pub risk: Risk,
    #[serde(default)]
    pub routes: Vec<Route>,
    pub coverage: Option<Coverage>,
    #[serde(default)]
    pub findings: Vec<Findings>,
}

fn default_base() -> String {
    "origin/main".into()
}

/// One entry under `checks`: a level's commands, or the `default` level's name.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Level {
    Default(String),
    Steps(Vec<Step>),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Step {
    Run(Command),
    Extends(Extends),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub name: String,
    pub run: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extends {
    pub extends: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Risk {
    #[serde(default)]
    pub guarded: Vec<String>,
    #[serde(default)]
    pub low: Vec<String>,
}

/// A note printed after a check when the change touches `when` (minus `unless`), unless it also touches
/// `unless_changed` (the proof is in the change).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub when: Vec<String>,
    #[serde(default)]
    pub unless: Vec<String>,
    #[serde(default)]
    pub unless_changed: Vec<String>,
    pub say: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coverage {
    /// `lcov.info` or istanbul's `coverage-summary.json`, told apart by file name.
    pub report: String,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Findings {
    pub name: String,
    /// Lints the whole repo as is; files given on the command line are appended.
    pub run: String,
    pub format: Format,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Checkstyle,
    Sarif,
    Jsonl,
}

impl ProjectConfig {
    pub fn load(repo: &Path) -> Result<Self> {
        let path = repo.join(PATH);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("no {PATH} in {} (holt init writes one)", repo.display()))?;
        Self::parse(&text).with_context(|| format!("{PATH} is invalid"))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let config: Self = serde_yaml_ng::from_str(text)?;
        for (name, level) in &config.checks {
            if (name == "default") != matches!(level, Level::Default(_)) {
                bail!("checks.{name}: a level is a list of {{name, run}} or {{extends}}; only `default` is a name");
            }
        }
        Ok(config)
    }

    pub fn default_level(&self) -> &str {
        match self.checks.get("default") {
            Some(Level::Default(name)) => name,
            _ => "standard",
        }
    }

    /// A level's commands as (name, run), with `extends` inlined.
    pub fn level(&self, name: &str) -> Result<Vec<(&str, &str)>> {
        self.level_at(name, 0)
    }

    fn level_at(&self, name: &str, depth: usize) -> Result<Vec<(&str, &str)>> {
        if depth > 8 {
            bail!("checks: `extends` loops through {name}");
        }
        let Some(Level::Steps(steps)) = self.checks.get(name) else {
            let levels: Vec<_> = self
                .checks
                .keys()
                .filter(|k| *k != "default")
                .map(String::as_str)
                .collect();
            bail!("no level \"{name}\". Levels: {}", levels.join(", "));
        };
        let mut out = Vec::new();
        for step in steps {
            match step {
                Step::Run(c) => out.push((c.name.as_str(), c.run.as_str())),
                Step::Extends(e) => out.extend(self.level_at(&e.extends, depth + 1)?),
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otty_config_parses_and_extends_inline() {
        let c = ProjectConfig::parse(include_str!("../assets/otty/config.yaml")).unwrap();
        assert_eq!(c.default_level(), "standard");
        let standard = c.level("standard").unwrap();
        let full = c.level("full").unwrap();
        assert_eq!(&full[..standard.len()], &standard[..]);
        assert_eq!(full.len(), standard.len() + 2);
        assert_eq!(c.findings[0].name, "lint");
    }

    #[test]
    fn typos_and_bad_levels_fail() {
        assert!(ProjectConfig::parse("bsae: main\n").is_err());
        assert!(ProjectConfig::parse("checks: { quick: [{ name: a, run: b, x: 1 }] }").is_err());
        assert!(ProjectConfig::parse("checks: { default: [] }").is_err());
        assert!(ProjectConfig::parse("checks: { quick: fast }").is_err());
        let c =
            ProjectConfig::parse("checks: { a: [{ extends: b }], b: [{ extends: a }] }").unwrap();
        assert!(c.level("a").is_err());
        assert!(c.level("nope").is_err());
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Irreversible {
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub manifests: Vec<String>,
}
