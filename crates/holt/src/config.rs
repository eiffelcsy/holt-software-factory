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
    pub route: BTreeMap<String, AgentRoute>,
    pub research: Option<Research>,
    #[serde(default)]
    pub needs: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub git: GitConfig,
    #[serde(default)]
    pub review: Review,
    #[serde(default)]
    pub audit: Audit,
    #[serde(default)]
    pub budget: Budget,
    #[serde(default)]
    pub irreversible: Irreversible,
    /// Check levels by name, plus `default: <level>`.
    #[serde(default)]
    pub checks: BTreeMap<String, Level>,
    /// Formatter commands the foreman runs on a step branch before its checks, e.g. `cargo fmt --all`.
    #[serde(default)]
    pub format: Vec<String>,
    #[serde(default)]
    pub risk: Risk,
    #[serde(default)]
    pub routes: Vec<Route>,
    pub coverage: Option<Coverage>,
    #[serde(default)]
    pub findings: Vec<Findings>,
    /// Ask the owner to approve a release once items are built; `false` makes merge the end of the loop.
    #[serde(default = "default_release")]
    pub release: bool,
}

fn default_base() -> String {
    "origin/main".into()
}

fn default_release() -> bool {
    true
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
        anyhow::ensure!(
            (0.0..=1.).contains(&config.budget.overhead),
            "budget.overhead must be between 0 and 1"
        );
        anyhow::ensure!(
            matches!(config.git.merge.as_str(), "local" | "pr"),
            "git.merge must be local or pr"
        );
        anyhow::ensure!(
            config.git.merge != "pr" || config.git.adapter.is_some(),
            "PR merge mode requires a host adapter"
        );
        anyhow::ensure!(
            (0.0..=1.0).contains(&config.audit.rate),
            "audit.rate must be between 0 and 1"
        );
        if let Some(r) = &config.research {
            anyhow::ensure!(
                r.every_seconds > 0
                    && r.every_seconds <= i64::MAX as u64
                    && (1..=10).contains(&r.idea_floor),
                "invalid research schedule"
            );
        }

        for (stage, route) in &config.route {
            if let AgentRoute::ReviewPolicy { vendor } = route {
                anyhow::ensure!(
                    stage == "review" && vendor == "different_from_builder",
                    "only review supports vendor: different_from_builder"
                );
            }
        }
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
    fn release_question_is_on_unless_turned_off() {
        assert!(ProjectConfig::parse("checks: {quick: []}").unwrap().release);
        assert!(
            !ProjectConfig::parse("checks: {quick: []}\nrelease: false")
                .unwrap()
                .release
        );
    }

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

#[derive(Debug, Clone, serde::Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct MachineConfig {
    pub agents: BTreeMap<String, Agent>,
    pub accounts: BTreeMap<String, Account>,
    pub projects: BTreeMap<String, Project>,
    pub limits: Limits,
    pub owner: Owner,
    pub notifier: Option<String>,
    pub runners: BTreeMap<String, Runner>,
    pub devices: BTreeMap<String, Device>,
    pub autonomy: Autonomy,
}
/// Who may start which runs automatically (SPEC §7.9).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Autonomy {
    /// Brain stages run on owner action; muscle runs automatically on api accounts.
    #[default]
    Split,
    /// Every stage runs automatically, on api accounts only.
    Full,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Billing {
    Subscription,
    Api,
}
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub adapter: String,
    #[serde(default)]
    pub accounts: Vec<String>,
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// Non-secret Keychain locator for owner-defined adapters.
    #[serde(default)]
    pub secret_ref: Option<String>,
    /// Stages this connection can safely execute; `None` means all stages.
    #[serde(default)]
    pub stages: Option<Vec<String>>,
    /// Owner-entered USD per million tokens; when set it decides the run's dollar cost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
}
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub input: f64,
    pub output: f64,
}
impl Price {
    // shortcut: cached input is billed at the full input price, upgrade when a provider's cache discount matters.
    pub fn cost(&self, input: u64, output: u64) -> f64 {
        (input as f64 * self.input + output as f64 * self.output) / 1_000_000.
    }
}
fn enabled() -> bool {
    true
}
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Account {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing: Option<Billing>,
    pub windows: Vec<String>,
    pub reserve: f64,
    pub owner_hours: Option<String>,
    pub monthly_cap_usd: Option<f64>,
    pub guess: BTreeMap<String, f64>,
}
impl Default for Account {
    fn default() -> Self {
        Self {
            billing: None,
            windows: vec!["5h".into(), "7d".into()],
            reserve: 0.3,
            owner_hours: None,
            monthly_cap_usd: None,
            guess: BTreeMap::from([("5h".into(), 2_000_000.), ("7d".into(), 20_000_000.)]),
        }
    }
}
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub path: std::path::PathBuf,
    #[serde(default = "one")]
    pub share: f64,
}
fn one() -> f64 {
    1.
}
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub max_parallel_runs: usize,
    pub verify_tries: u32,
    pub run_max_tokens: u64,
    pub run_timeout_seconds: u64,
}
impl Limits {
    /// `0` records the owner's no-cap choice while retaining a large safety bound.
    #[must_use]
    pub fn effective_run_tokens(&self) -> u64 {
        if self.run_max_tokens == 0 {
            100_000_000
        } else {
            self.run_max_tokens
        }
    }
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_parallel_runs: 2,
            verify_tries: 3,
            run_max_tokens: 3_000_000,
            run_timeout_seconds: 3600,
        }
    }
}
pub fn home() -> Result<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("HOLT_HOME") {
        return Ok(path.into());
    }
    Ok(
        std::path::PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
            .join(".holt"),
    )
}
impl MachineConfig {
    /// An account's billing; unlabelled, it fails safe: any CLI agent using it makes it a subscription,
    /// and only an account used solely by owner-defined API connections counts as api.
    #[must_use]
    pub fn billing(&self, account: &str) -> Billing {
        if let Some(billing) = self.accounts.get(account).and_then(|a| a.billing) {
            return billing;
        }
        let mut users = self
            .agents
            .values()
            .filter(|a| a.accounts.iter().any(|n| n == account))
            .peekable();
        if users.peek().is_some() && users.all(|a| a.secret_ref.is_some()) {
            Billing::Api
        } else {
            Billing::Subscription
        }
    }
    pub fn load(home: &Path) -> Result<Self> {
        let p = home.join("config.yaml");
        if !p.exists() {
            return Ok(Self::default());
        }
        let mut c: Self = serde_yaml_ng::from_str(&std::fs::read_to_string(p)?)?;
        // Custom connections now run through opencode; the stored connection is unchanged.
        for agent in c.agents.values_mut() {
            if agent.adapter == "holt-agent-custom" {
                agent.adapter = "holt-agent-opencode".into();
            }
        }
        c.validate()?;
        Ok(c)
    }
    pub fn validate(&self) -> Result<()> {
        let c = self;
        anyhow::ensure!(
            c.limits.max_parallel_runs > 0 && c.limits.run_timeout_seconds > 0,
            "limits must be positive"
        );
        for (name, a) in &c.agents {
            anyhow::ensure!(
                a.price.map_or(true, |p| [p.input, p.output]
                    .iter()
                    .all(|v| v.is_finite() && *v >= 0.)),
                "agent {name}: prices must be zero or more"
            );
            for account in &a.accounts {
                anyhow::ensure!(
                    c.accounts.contains_key(account),
                    "agent {name}: unknown account {account}"
                );
            }
        }
        for sitting in &c.owner.sittings {
            crate::foreman::pace::minutes(sitting)?;
        }
        if c.owner.tz != "local" {
            jiff::tz::TimeZone::get(&c.owner.tz)?;
        }
        for a in c.accounts.values() {
            crate::foreman::pace::validate_hours(a)?;
            anyhow::ensure!(
                a.monthly_cap_usd.map_or(true, |v| v.is_finite() && v > 0.),
                "monthly cap must be positive"
            );
            anyhow::ensure!(
                !a.windows.is_empty() || a.monthly_cap_usd.is_some(),
                "an account needs windows or a monthly cap"
            );
            for w in &a.windows {
                crate::foreman::pace::seconds(w)?;
            }
            anyhow::ensure!(
                a.guess.values().all(|n| n.is_finite() && *n > 0.),
                "account guesses must be positive"
            );
            anyhow::ensure!(
                (0.0..=1.0).contains(&a.reserve),
                "reserve must be between 0 and 1"
            );
        }
        for device in c.devices.values() {
            anyhow::ensure!(
                device.runner == "local" || c.runners.contains_key(&device.runner),
                "unknown device runner"
            );
        }
        for p in c.projects.values() {
            anyhow::ensure!(
                p.share.is_finite() && p.share > 0.,
                "project shares must be positive"
            );
        }
        Ok(())
    }
    pub fn save(&self, home: &Path) -> Result<()> {
        self.validate()?;
        crate::records::write_atomic(&home.join("config.yaml"), &serde_yaml_ng::to_string(self)?)
    }
}

#[derive(Debug, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Research {
    pub every_seconds: u64,
    #[serde(default = "three")]
    pub idea_floor: usize,
}
fn three() -> usize {
    3
}

#[derive(Debug, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Budget {
    pub overhead: f64,
}
impl Default for Budget {
    fn default() -> Self {
        Self { overhead: 0.15 }
    }
}

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Owner {
    pub sittings: Vec<String>,
    pub tz: String,
}
impl Default for Owner {
    fn default() -> Self {
        Self {
            sittings: vec![],
            tz: "local".into(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runner {
    pub labels: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub runner: String,
    pub port: String,
}

#[derive(Debug, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GitConfig {
    pub merge: String,
    pub adapter: Option<String>,
}
impl Default for GitConfig {
    fn default() -> Self {
        Self {
            merge: "local".into(),
            adapter: None,
        }
    }
}

#[derive(Debug, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Review {
    pub prune_after: usize,
}
impl Default for Review {
    fn default() -> Self {
        Self { prune_after: 10 }
    }
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum AgentRoute {
    Agents(Vec<String>),
    ReviewPolicy { vendor: String },
}

#[derive(Debug, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Audit {
    pub rate: f64,
}
impl Default for Audit {
    fn default() -> Self {
        Self { rate: 0.1 }
    }
}
impl Audit {
    pub fn sample(&self, item: &str) -> bool {
        let hash = item.bytes().fold(2166136261u32, |h, b| {
            (h ^ u32::from(b)).wrapping_mul(16777619)
        });
        f64::from(hash) / 4294967296.0 < self.rate
    }
}

#[cfg(test)]
mod audit_tests {
    #[test]
    fn audit_sampling_is_configurable_and_deterministic() {
        let none = super::Audit { rate: 0. };
        let all = super::Audit { rate: 1. };
        assert!(!none.sample("H-1"));
        assert!(all.sample("H-1"));
        let a = super::Audit::default();
        assert_eq!(a.sample("H-10"), a.sample("H-10"));
        assert!(super::ProjectConfig::parse("audit: {rate: 2}").is_err());
    }
}

#[cfg(test)]
mod agent_tests {
    #[test]
    fn existing_agents_default_to_enabled_and_can_be_disabled() {
        let mut machine: super::MachineConfig = serde_json::from_value(serde_json::json!({
            "agents": {"codex": {"adapter": "holt-agent-codex", "accounts": ["personal"]}},
            "accounts": {"personal": {}}
        }))
        .unwrap();
        assert!(machine.agents["codex"].enabled);

        machine.agents.get_mut("codex").unwrap().enabled = false;
        let saved = serde_json::to_value(&machine).unwrap();
        let again: super::MachineConfig = serde_json::from_value(saved).unwrap();
        assert!(!again.agents["codex"].enabled);
        assert_eq!(again.agents["codex"].adapter, "holt-agent-codex");
        assert_eq!(again.agents["codex"].accounts, ["personal"]);
        assert_eq!(again.agents["codex"].stages, None);
        assert_eq!(again.agents["codex"].secret_ref, None);
    }
}
