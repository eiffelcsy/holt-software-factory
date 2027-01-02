//! `.factory/config.yaml` (project) and `~/.holt/config.yaml` (machine): types, load, validate. H-1, H-2, H-5.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

pub const PATH: &str = ".factory/config.yaml";
pub const WORKFLOW_PROMPT_PATH: &str = ".factory/workflow.md";
pub const BLUEPRINT_PATH: &str = ".factory/blueprint.md";
pub const UI_SPEC_PATH: &str = ".factory/ui-spec.md";
pub const CODEBASE_MAP_PATH: &str = ".factory/codebase-map.md";
pub const MEMORY_PATH: &str = ".factory/memory.md";
pub const GLOBAL_MEMORY_FILE: &str = "memory.md";
pub const SKILLS_DIR: &str = "skills";

const DEFAULT_SKILLS: &[(&str, &str)] = &[
    (
        "modern-web-craft.md",
        r#"# Modern Web & Visual Craft Skill
- **Real Artwork > Hand-Coded SVGs:** For rich scenes, atmospheric backgrounds, hero illustrations, or custom artwork, call `generate_image` to create a high-craft PNG/JPG under `public/` or `assets/` and display it with `object-fit: cover`. Layer interactive 2D `<canvas>` effects (rain, steam, particles, glow, film grain) on top using normalized cover-rect coordinates — NEVER hand-code complex illustrations out of raw `<svg>` rectangles.
- **Modern Native Web Platform:** Prefer native HTML `[popover]`, `<dialog>`, CSS custom properties, `color-mix()`, `backdrop-filter`, CSS Grid/Flex, and clean ES modules (or Vite). Keep bundles lean and fast.
- **Procedural Web Audio:** When sound/ambience fits the app, synthesize it cleanly with Web Audio API (`AudioContext`, filtered pink/brown noise, warm low-pass oscillators) with zero external MP3 dependencies.
- **Craft-First, Zero Mock Bloat:** Spend 90% of effort on real visual polish, fluid interactions, and clean architecture. Keep automated tests small and focused strictly on pure logic — NEVER write hundreds of lines of fake DOM, fake Canvas, or fake AudioContext mocks. Holt runs real headless browser smoke checks automatically.
"#,
    ),
    (
        "ui-taste-and-layout.md",
        r#"# UI Taste, Typography & Layout Skill
- **Distinct Visual Identity:** Commit to a cohesive, domain-tailored palette and typography pairing — avoid generic neon-purple AI gradients or cluttered boxes-in-boxes.
- **Hierarchy & Breathing Room:** Use a clear 4px/8px spacing scale, generous padding, readable line-height (1.5–1.7), and strong contrast (WCAG AA+).
- **Thoughtful States:** Every interactive view needs crisp hover/focus-visible states, keyboard shortcuts, clear empty states, and smooth micro-transitions (`prefers-reduced-motion` aware).
"#,
    ),
    (
        "fullstack-and-api.md",
        r#"# Full-Stack & API Craft Skill
- **Clean Contracts:** Return consistent JSON envelopes (`{ ok, data, error }`) with proper HTTP status codes, strict input validation, and parameterized SQL (never string-interpolated queries).
- **Zero-Friction Local Dev:** Support `PORT` env override, bind `127.0.0.1` by default, include a `/health` endpoint, and verify real routes using `api_smoke_test`.
- **Secrets & Persistence:** Read secrets strictly from env/Keychain (never hardcode), and use atomic writes or SQLite WAL for local persistence.
"#,
    ),
    (
        "canvas-and-games.md",
        r#"# Interactive Canvas & Games Skill
- **60fps Loop Discipline:** Clamp frame `dt` (`Math.min(dt, 0.05)`), scale canvas backing store by `Math.min(window.devicePixelRatio || 1, 2)`, and suspend RAF when `document.hidden`.
- **Aligned Overlays:** When layering `<canvas>` over an `object-fit: cover` image, compute exact cover rect `(offsetX, offsetY, drawW, drawH)` so particles, glow, and hitboxes stay locked at every aspect ratio.
- **Juicy Feedback:** Pair visual micro-feedback (easing, hitstop, particles) with lightweight procedural Web Audio SFX.
"#,
    ),
    (
        "chrome-extension-mv3.md",
        r#"# Chrome Extension (Manifest V3) Skill
- **Manifest V3 Only:** Use `manifest_version: 3`, ES-module `background.service_worker`, `chrome.storage.local`/`sync`, and minimal least-privilege permissions (`activeTab` over broad `<all_urls>`).
- **Clean Messaging:** Validate message shapes between popup/side-panel, content scripts, and service worker; never rely on persistent global variables in service workers.
"#,
    ),
    (
        "cli-and-scripts.md",
        r#"# CLI & Automation Craft Skill
- **Unix Ergonomics:** Clear `--help`, predictable exit codes (`0` success, non-zero errors), machine-readable `--json` flag, status logs to `stderr` and data to `stdout`.
- **Fast & Lean:** Avoid heavy dependencies for simple tasks; handle `SIGINT` cleanly and give actionable error messages.
"#,
    ),
    (
        "security-and-debugging.md",
        r#"# Security & Surgical Debugging Skill
- **Defense by Default:** Escape all untrusted text before inserting into HTML (no raw `innerHTML` with user data), validate file paths stay inside project roots, and never commit secrets.
- **Surgical Fixes:** Read the exact error/stack trace first, fix the root cause with minimal targeted edits, and call `ask_frontier` if you hit a tricky design or bug instead of guessing in circles.
"#,
    ),
];

/// Ensure `<home>/skills/*.md` default craft skills exist.
pub fn ensure_default_skills(home: &Path) {
    let dir = home.join(SKILLS_DIR);
    let _ = std::fs::create_dir_all(&dir);
    for (name, content) in DEFAULT_SKILLS {
        let target = dir.join(name);
        if !target.exists() {
            let _ = std::fs::write(target, content);
        }
    }
}

fn skill_matches_project(file_name: &str, repo: &Path, dir_hint: &str) -> bool {
    let is_builtin = DEFAULT_SKILLS.iter().any(|(n, _)| *n == file_name);
    if !is_builtin {
        return true; // Always include custom user skills!
    }
    if file_name == "security-and-debugging.md" {
        return true;
    }
    let has_manifest = repo.join("manifest.json").exists();
    let has_html = repo.join("index.html").exists() || repo.join("public/index.html").exists();
    let has_server = repo.join("server.js").exists()
        || repo.join("app.py").exists()
        || repo.join("main.py").exists()
        || dir_hint.contains("api")
        || dir_hint.contains("backend")
        || dir_hint.contains("server");
    let has_canvas = dir_hint.contains("canvas")
        || dir_hint.contains("game")
        || dir_hint.contains("scene")
        || dir_hint.contains("timer")
        || dir_hint.contains("visual")
        || dir_hint.contains("lofi");
    let is_cli = (repo.join("Cargo.toml").exists() || dir_hint.contains("cli")) && !has_html;
    match file_name {
        "chrome-extension-mv3.md" => has_manifest || dir_hint.contains("extension"),
        "modern-web-craft.md" | "ui-taste-and-layout.md" => has_html || !is_cli,
        "canvas-and-games.md" => has_canvas,
        "fullstack-and-api.md" => has_server,
        "cli-and-scripts.md" => is_cli,
        _ => true,
    }
}

/// Read auto-matched global (`<home>/skills/*.md`) and project (`.factory/skills/*.md`) skills up to `max_chars`.
pub fn read_skills(home: Option<&Path>, repo: &Path, max_chars: usize) -> Option<String> {
    let dir_hint = std::fs::read_to_string(repo.join(".factory/direction.md"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut dirs = Vec::new();
    if let Some(h) = home {
        ensure_default_skills(h);
        dirs.push(h.join(SKILLS_DIR));
    }
    dirs.push(repo.join(".factory").join(SKILLS_DIR));
    let mut combined = String::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .collect();
        files.sort();
        for f in files {
            let fname = f.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !skill_matches_project(fname, repo, &dir_hint) {
                continue;
            }
            if let Ok(txt) = std::fs::read_to_string(&f) {
                let t = txt.trim();
                if !t.is_empty() {
                    if !combined.is_empty() {
                        combined.push_str("\n\n");
                    }
                    combined.push_str(t);
                }
            }
        }
    }
    if combined.is_empty() {
        None
    } else if combined.chars().count() <= max_chars {
        Some(combined)
    } else {
        Some(combined.chars().take(max_chars).collect())
    }
}

/// Read the tail of global user memory (`<home>/memory.md`) for cross-project prompt injection.
pub fn read_global_memory(home: &Path, max_chars: usize) -> Option<String> {
    let text = std::fs::read_to_string(home.join(GLOBAL_MEMORY_FILE)).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() <= max_chars {
        Some(trimmed.to_string())
    } else {
        let kept: String = trimmed
            .chars()
            .rev()
            .take(max_chars)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        Some(format!("…\n{kept}"))
    }
}

/// Read the tail of `.factory/memory.md` (up to `max_chars`) for prompt injection.
pub fn read_project_memory(repo: &Path, max_chars: usize) -> Option<String> {
    let text = std::fs::read_to_string(repo.join(MEMORY_PATH)).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() <= max_chars {
        Some(trimmed.to_string())
    } else {
        let kept: String = trimmed
            .chars()
            .rev()
            .take(max_chars)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        Some(format!("…\n{kept}"))
    }
}

/// Append a concise learned rule/preference to `.factory/memory.md` (deduplicated by line).
pub fn append_project_memory(repo: &Path, category: &str, entry: &str) -> Result<bool> {
    let clean: String = entry
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if clean.is_empty() {
        return Ok(false);
    }
    let short: String = clean.chars().take(280).collect();
    let mem_path = repo.join(MEMORY_PATH);
    let existing = std::fs::read_to_string(&mem_path).unwrap_or_else(|_| {
        "# Project Memory\n\nLearned preferences, design rules, and review catches automatically remembered by Holt.\n".to_string()
    });
    if existing.contains(&short) {
        return Ok(false);
    }
    let updated = format!("{}\n- **[{category}]** {short}\n", existing.trim_end());
    crate::records::write_atomic(&mem_path, &updated)?;
    Ok(true)
}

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
    /// Project-type workflow profile, recipe defaults, and fast-track review guardrails.
    #[serde(default)]
    pub workflow: WorkflowConfig,
    /// Optional local preview command/URL for one-click "Try it" on built branches.
    #[serde(default)]
    pub preview: Option<PreviewConfig>,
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

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImageGenConfig {
    /// `"agy"` (default) uses Antigravity's built-in image generator; `"api"` calls an OpenAI-compatible `/images/generations` endpoint.
    #[serde(default = "default_image_gen_provider")]
    pub provider: String,
    /// Optional connected custom gateway name to reuse its `base_url` and `secret_ref`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// Optional standalone Keychain secret_ref when not reusing a connected gateway.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<String>,
}

fn default_image_gen_provider() -> String {
    "agy".into()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VoiceConfig {
    /// Whether API voice transcription is enabled for chatbox dictation.
    pub enabled: bool,
    /// Optional connected custom gateway name to reuse its `base_url` and `secret_ref`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Optional standalone Keychain secret_ref when not reusing a connected gateway.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SafetyConfig {
    pub block_destructive_commands: bool,
    pub sandbox_workers: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_blocked_patterns: Vec<String>,
}
impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            block_destructive_commands: true,
            sandbox_workers: false,
            extra_blocked_patterns: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NotificationConfig {
    pub enabled: bool,
    pub on_needs_you: bool,
    pub on_stalled: bool,
    pub on_failed: bool,
    pub on_merged: bool,
    pub on_phase_complete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_start_hour: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_end_hour: Option<u8>,
}
impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            on_needs_you: true,
            on_stalled: true,
            on_failed: true,
            on_merged: false,
            on_phase_complete: true,
            quiet_start_hour: None,
            quiet_end_hour: None,
        }
    }
}
impl NotificationConfig {
    /// Returns true if desktop notifications should fire for `kind` at `hour_local` (0..=23).
    #[must_use]
    pub fn allows(&self, kind: &str, hour_local: u8) -> bool {
        if !self.enabled {
            return false;
        }
        let event_allowed = match kind {
            "stalled" => self.on_stalled,
            "failed" | "conflict" | "circuit_breaker" | "budget_cap" => self.on_failed,
            "merged" => self.on_merged,
            "phase_complete" => self.on_phase_complete,
            _ => self.on_needs_you,
        };
        if !event_allowed {
            return false;
        }
        if let (Some(start), Some(end)) = (self.quiet_start_hour, self.quiet_end_hour) {
            let h = hour_local % 24;
            let s = start % 24;
            let e = end % 24;
            let in_quiet = if s < e {
                h >= s && h < e
            } else if s > e {
                h >= s || h < e
            } else {
                false
            };
            if in_quiet {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppearanceConfig {
    pub preset: String,
    pub panel_blur: u32,
    pub main_blur: u32,
    pub tint: u32,
    pub tone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_wallpaper: Option<String>,
}
impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            preset: "temple".into(),
            panel_blur: 14,
            main_blur: 8,
            tint: 62,
            tone: "warm".into(),
            active_wallpaper: None,
        }
    }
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
    /// Per-endpoint list of model IDs the owner chose to hide from custom endpoint pickers.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden_models: BTreeMap<String, Vec<String>>,
    /// Image generation backend (`agy` default, or OpenAI-compatible `/images/generations`).
    #[serde(default)]
    pub image_gen: ImageGenConfig,
    /// Voice dictation transcription API configuration (OpenAI/Groq/local Whisper-compatible).
    #[serde(default)]
    pub voice: VoiceConfig,
    /// Smoked-stone appearance settings and active custom wallpaper filename.
    #[serde(default)]
    pub appearance: AppearanceConfig,
    /// Worker command guardrails and macOS sandbox-exec confinement settings.
    #[serde(default)]
    pub safety: SafetyConfig,
    /// Desktop notification event filters and Quiet Hours.
    #[serde(default)]
    pub notifications: NotificationConfig,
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
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModelOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u64>,
    /// When true, hides this model from coding stages (Kickoff/Plan/UI Build/Build/Review/Critic)
    /// while keeping it available for Image Generation or Voice Dictation APIs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_from_stages: Option<bool>,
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
    /// Whether this model accepts image/screenshot inputs for Visual QA. `None` = auto-detect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    /// Reasoning effort override (`auto`, `none`, `low`, `medium`, `high`, `xhigh`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    /// Optional model context window hint (tokens) used to scale file reads and history pruning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// Optional per-turn max output tokens override (`0` or `None` uses runner defaults with auto fallback).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    /// Optional per-model max tool turns override (`0` or `None` uses stage default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_turns: Option<u64>,
    /// Enabled/visible model IDs discovered on this custom endpoint (expanded as `agent:model` in routes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// Independent per-model settings overrides keyed by exact model ID within a custom gateway.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_overrides: BTreeMap<String, ModelOverride>,
    /// When true, hides this connection from coding stages while keeping it usable for media APIs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_from_stages: Option<bool>,
}
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input: Option<f64>,
}
impl Price {
    pub fn cost(&self, input: u64, output: u64) -> f64 {
        self.cost_with_cache(input, output, 0)
    }
    /// Computes USD cost billing `cache_read` tokens at `cached_input` (falling back to `input` when unset).
    pub fn cost_with_cache(&self, input: u64, output: u64, cache_read: u64) -> f64 {
        let cached = cache_read.min(input);
        let uncached = input.saturating_sub(cached);
        let cache_rate = self.cached_input.unwrap_or(self.input);
        (uncached as f64 * self.input + cached as f64 * cache_rate + output as f64 * self.output)
            / 1_000_000.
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
            reserve: 0.0,
            owner_hours: None,
            monthly_cap_usd: None,
            guess: BTreeMap::from([("5h".into(), 200_000_000.), ("7d".into(), 2_000_000_000.)]),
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
fn default_ask_frontier_calls() -> u32 {
    1
}
fn default_circuit_breaker_failures() -> u32 {
    3
}
#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub max_parallel_runs: usize,
    pub verify_tries: u32,
    pub run_max_tokens: u64,
    pub run_timeout_seconds: u64,
    pub auto_escalate: bool,
    #[serde(default = "default_ask_frontier_calls")]
    pub ask_frontier_max_calls: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_frontier_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_spend_cap_usd: Option<f64>,
    #[serde(default = "default_circuit_breaker_failures")]
    pub circuit_breaker_failures: u32,
    /// Unattended overnight mode: auto-retry API & subscription failures, auto-diagnose & self-heal
    /// stuck builds, and auto-start escalated / phase-end evolve runs without halting for clicks.
    #[serde(default)]
    pub overnight_auto_heal: bool,
    /// Optional bounded auto-continue next waves (0 = off, 1..=5 = max auto-proposed waves per day).
    #[serde(default)]
    pub overnight_max_waves: u32,
}
impl Limits {
    /// `0` records the owner's no-cap choice while retaining a large safety bound.
    #[must_use]
    pub fn effective_run_tokens(&self) -> u64 {
        if self.run_max_tokens == 0 {
            500_000_000
        } else {
            self.run_max_tokens
        }
    }
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_parallel_runs: 8,
            verify_tries: 4,
            run_max_tokens: 0,
            run_timeout_seconds: 3600,
            auto_escalate: true,
            ask_frontier_max_calls: 1,
            ask_frontier_agent: None,
            daily_spend_cap_usd: None,
            circuit_breaker_failures: 3,
            overnight_auto_heal: false,
            overnight_max_waves: 0,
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
        // Custom API connections run through holt-agent-api; migrate legacy adapter names on load.
        for agent in c.agents.values_mut() {
            if matches!(
                agent.adapter.as_str(),
                "holt-agent-custom" | "holt-agent-opencode"
            ) {
                agent.adapter = "holt-agent-api".into();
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
    /// Target branch Holt rebases onto and merges features into (defaults to "main").
    pub target_branch: String,
}
impl Default for GitConfig {
    fn default() -> Self {
        Self {
            merge: "local".into(),
            adapter: None,
            target_branch: "main".into(),
        }
    }
}

/// Returns the configured target branch for a project repo, defaulting to `"main"`.
pub fn target_branch(repo: &Path) -> String {
    ProjectConfig::load(repo)
        .ok()
        .map(|c| c.git.target_branch.trim().to_string())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "main".into())
}

fn default_review_mode() -> String {
    "blocker_only".into()
}
fn default_review_max_fix_rounds() -> u32 {
    1
}

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Review {
    pub prune_after: usize,
    /// Seconds a queued review may wait before Holt escalates to owner review / fallback (never auto-approves).
    pub timeout_seconds: u64,
    /// When true, low-risk changes with passing checks skip blocking model review (backed by Undo merge).
    pub fast_track_low_risk: bool,
    /// Review depth mode: "blocker_only" (default), "phase_end", "skip_when_e2e_passes", or "strict".
    #[serde(default = "default_review_mode")]
    pub mode: String,
    /// Maximum review-fix rounds per step before accepting verified-green builds (default 1).
    #[serde(default = "default_review_max_fix_rounds")]
    pub max_fix_rounds: u32,
}
impl Default for Review {
    fn default() -> Self {
        Self {
            prune_after: 10,
            timeout_seconds: 120,
            fast_track_low_risk: true,
            mode: default_review_mode(),
            max_fix_rounds: default_review_max_fix_rounds(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkflowConfig {
    /// Detected or configured project archetype: auto, web, api, cli, mobile.
    pub profile: String,
    /// Default workflow recipe: fast, bug, careful.
    pub default_recipe: String,
    /// Preserve completed implementation commits on check/review retry.
    pub keep_code_on_retry: bool,
    /// Offer branch preview before release/merge when preview is available.
    pub preview_before_release: bool,
    /// Allow low-risk changes to merge once local checks (and any required review) pass.
    pub merge_low_risk_after_checks: bool,
    /// Review failure recovery: retry_keep_code or ask_owner.
    pub review_failure_policy: String,
}
impl Default for WorkflowConfig {
    fn default() -> Self {
        Self {
            profile: "auto".into(),
            default_recipe: "fast".into(),
            keep_code_on_retry: true,
            preview_before_release: true,
            merge_low_risk_after_checks: true,
            review_failure_policy: "retry_keep_code".into(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewConfig {
    /// Shell command to launch or build a local preview inside the worktree.
    pub command: String,
    /// Optional URL to open once the preview starts (e.g. http://127.0.0.1:4173).
    #[serde(default)]
    pub url: Option<String>,
    /// Seconds to wait for the preview server to start before opening the URL.
    #[serde(default = "default_preview_ready")]
    pub ready_seconds: u64,
}
fn default_preview_ready() -> u64 {
    2
}

/// Synthesize a project-specific workflow blueprint & system prompt by analyzing the repository.
pub fn synthesize_workflow_prompt(repo: &Path, config: &ProjectConfig) -> String {
    let profile = if config.workflow.profile == "auto" {
        detect_profile(repo)
    } else {
        config.workflow.profile.as_str()
    };
    let checks: Vec<String> = config
        .level(config.default_level())
        .unwrap_or_default()
        .into_iter()
        .map(|(n, r)| format!("- `{n}`: `{r}`"))
        .collect();
    let checks_block = if checks.is_empty() {
        "- Run the repository's local test suite before merging.".to_string()
    } else {
        checks.join("\n")
    };
    let (stack_notes, feature_rules, preview_rule) = match profile {
        "web" => (
            "Web / UI application (HTML/CSS/JS or frontend framework).",
            "1. Keep UI and state changes small, semantic, and accessible.\n2. Update or add a focused automated test for every user-visible behavior.\n3. Verify layout responsiveness and avoid introducing unnecessary runtime dependencies.",
            "Every built feature should be immediately previewable in the local browser/worktree.",
        ),
        "api" => (
            "Backend API or service.",
            "1. Define request/response contracts and error cases before coding.\n2. Write unit and integration tests covering happy paths and edge cases.\n3. Guard schema, auth, and migration paths with explicit review.",
            "Expose curl/test verification evidence in the work log.",
        ),
        "cli" => (
            "CLI tool, Rust crate, or library.",
            "1. Keep public interfaces minimal and backward-compatible.\n2. Run formatting, lint/clippy, and unit/integration tests on every step.\n3. Keep steps strictly scoped to single modules or commands.",
            "Verify CLI output and exit codes deterministically.",
        ),
        "mobile" => (
            "Mobile application.",
            "1. Keep UI components and navigation flows modular and testable.\n2. Verify build compilation and unit tests before handing off.\n3. Flag native permission or manifest changes as guarded.",
            "Build a runnable local simulator/emulator artifact where configured.",
        ),
        _ => (
            "General software project.",
            "1. Break every feature into small, reversible steps.\n2. Pair every code change with a deterministic test.\n3. Keep unrelated files untouched.",
            "Verify locally and merge cleanly once checks pass.",
        ),
    };
    format!(
        "# Project Workflow & System Prompt\n\n\
         ## Detected Project Profile\n\
         - **Profile:** `{profile}` — {stack_notes}\n\
         - **Merge policy:** `{}` (fast-track low-risk green builds: `{}`)\n\
         - **Review budget:** {}s\n\n\
         ## Pipeline Stages\n\
         1. **Scope (Smart Planner):** Read `direction.md` and this workflow. Break the idea into small (<10 min) micro-steps naming exact files, symbols, and acceptance checks.\n\
         2. **Build (Coding Workhorse):** Implement each step in an isolated worktree following the feature rules below.\n\
         3. **Verify (Local Runner):** Run deterministic project checks on the exact commit:\n{checks_block}\n\
         4. **Review / Fast-Track:** Auto-merge normal reversible changes on green checks (Undo merge available); route guarded/sensitive changes to focused model or owner review.\n\
         5. **Preview & Iterate:** {preview_rule}\n\n\
         ## Feature Execution Rules (System Prompt)\n\
         {feature_rules}\n",
        config.git.merge,
        config.workflow.merge_low_risk_after_checks,
        config.review.timeout_seconds,
    )
}

/// Detect the most suitable project workflow profile from repository files.
pub fn detect_profile(repo: &Path) -> &'static str {
    if repo.join("ios").exists()
        || repo.join("android").exists()
        || repo.join("app.json").exists()
        || repo.join("pubspec.yaml").exists()
    {
        return "mobile";
    }
    if repo.join("index.html").exists()
        || repo.join("vite.config.ts").exists()
        || repo.join("vite.config.js").exists()
        || repo.join("next.config.js").exists()
        || repo.join("next.config.mjs").exists()
        || repo.join("next.config.ts").exists()
        || repo.join("app/src/index.html").exists()
    {
        return "web";
    }
    if repo.join("Cargo.toml").exists() || repo.join("go.mod").exists() {
        return "cli";
    }
    if repo.join("package.json").exists() || repo.join("pyproject.toml").exists() {
        return "api";
    }
    "web"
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
