//! Fast, zero-token living codebase map & live CSS design-token extractor.
//! Writes `.factory/codebase-map.md` after every merged build so planners, builders,
//! and reviewers always see the real current modules, live CSS tokens, hotspots, and test files.

use crate::records::{self, item::Status};
use anyhow::Result;
use std::collections::BTreeSet;
use std::path::Path;

const HOTSPOT_LINES: usize = 450;
const MAX_FILES_LISTED: usize = 90;
const MAX_CSS_TOKENS: usize = 50;

/// Primary stylesheet path (smallest-depth tracked `.css` file containing `:root` or tokens).
pub fn primary_css_file(repo: &Path) -> Option<String> {
    let files = tracked_source_files(repo);
    let mut css_files: Vec<(usize, bool, String)> = Vec::new();
    for rel in files {
        if !rel.ends_with(".css") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(repo.join(&rel)) else {
            continue;
        };
        let has_tokens = content.contains(":root") || content.contains("--");
        let depth = rel.matches('/').count();
        css_files.push((depth, !has_tokens, rel));
    }
    css_files.sort();
    css_files.into_iter().next().map(|(_, _, rel)| rel)
}

fn tracked_source_files(repo: &Path) -> Vec<String> {
    let raw = crate::git::git(
        repo,
        &["ls-files", "--cached", "--others", "--exclude-standard"],
    )
    .unwrap_or_default();
    raw.lines()
        .map(str::trim)
        .filter(|f| {
            !f.is_empty()
                && !f.starts_with(".factory/")
                && !f.starts_with(".agents/")
                && !f.starts_with(".claude/")
                && !f.starts_with("node_modules/")
                && !f.contains("/node_modules/")
                && !f.starts_with("target/")
                && !f.contains("/target/")
                && !f.starts_with("dist/")
                && !f.contains("/dist/")
                && !f.starts_with(".git/")
        })
        .map(String::from)
        .collect()
}

fn extract_css_tokens(content: &str) -> (Vec<(String, String)>, Vec<String>, Vec<String>) {
    let mut tokens = Vec::new();
    let mut seen_tok = BTreeSet::new();
    let mut fonts = Vec::new();
    let mut seen_font = BTreeSet::new();
    let mut classes = Vec::new();
    let mut seen_cls = BTreeSet::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("--") {
            if let Some((k, rest)) = trimmed.split_once(':') {
                let name = k.trim();
                let val = rest.split(';').next().unwrap_or("").trim();
                if !name.is_empty()
                    && !val.is_empty()
                    && val.len() <= 96
                    && seen_tok.insert(name.to_string())
                {
                    tokens.push((name.to_string(), val.to_string()));
                }
            }
        }
        if let Some(rest) = trimmed.strip_prefix("font-family:") {
            let val = rest.split(';').next().unwrap_or("").trim();
            if !val.is_empty() && val.len() <= 96 && seen_font.insert(val.to_string()) {
                fonts.push(val.to_string());
            }
        }
        if trimmed.starts_with('.') && trimmed.contains('{') {
            let sel = trimmed.split('{').next().unwrap_or("").trim();
            for part in sel.split([',', ' ', '>', ':', '[']) {
                let p = part.trim();
                if p.starts_with('.')
                    && p.len() >= 3
                    && p.len() <= 32
                    && p[1..]
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    && seen_cls.insert(p.to_string())
                    && classes.len() < 36
                {
                    classes.push(p.to_string());
                }
            }
        }
    }
    (tokens, fonts, classes)
}

fn extract_symbols(rel: &str, content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let is_js = rel.ends_with(".js")
        || rel.ends_with(".mjs")
        || rel.ends_with(".ts")
        || rel.ends_with(".tsx")
        || rel.ends_with(".jsx");
    let is_rs = rel.ends_with(".rs");
    let is_py = rel.ends_with(".py");
    for line in content.lines() {
        let t = line.trim();
        let sym = if is_js {
            t.strip_prefix("export async function ")
                .or_else(|| t.strip_prefix("export function "))
                .or_else(|| t.strip_prefix("export class "))
                .or_else(|| t.strip_prefix("export const "))
                .or_else(|| t.strip_prefix("export default function "))
                .or_else(|| t.strip_prefix("async function "))
                .or_else(|| t.strip_prefix("function "))
                .and_then(|s| s.split(['(', ' ', '=', '{', '<']).next())
        } else if is_rs {
            t.strip_prefix("pub async fn ")
                .or_else(|| t.strip_prefix("pub fn "))
                .or_else(|| t.strip_prefix("pub struct "))
                .or_else(|| t.strip_prefix("pub enum "))
                .and_then(|s| s.split(['(', '<', ' ', '{', ';']).next())
        } else if is_py {
            t.strip_prefix("async def ")
                .or_else(|| t.strip_prefix("def "))
                .or_else(|| t.strip_prefix("class "))
                .and_then(|s| s.split(['(', ':', ' ']).next())
        } else {
            None
        };
        if let Some(name) = sym.map(str::trim).filter(|s| {
            !s.is_empty()
                && s.len() <= 48
                && !s.starts_with('_')
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }) {
            if seen.insert(name.to_string()) {
                out.push(name.to_string());
                if out.len() >= 6 {
                    break;
                }
            }
        }
    }
    out
}

fn is_code_file(rel: &str) -> bool {
    [
        ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx", ".css", ".html", ".rs", ".py", ".go",
        ".svelte", ".vue", ".sql", ".json",
    ]
    .iter()
    .any(|ext| rel.ends_with(ext))
}

fn is_test_file(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || lower.ends_with("e2e.json")
}

/// Builds the full Markdown content for `.factory/codebase-map.md`.
pub fn generate(repo: &Path) -> Result<String> {
    let files = tracked_source_files(repo);
    let mut out =
        String::from("# Living Codebase Map (auto-generated after merges — do not hand-edit)\n\n");

    // 1. Shipped & active features snapshot.
    if let Ok(items) = records::item::load(repo) {
        let shipped: Vec<String> = items
            .iter()
            .filter(|(_, i)| matches!(i.status, Status::Built | Status::Shipped))
            .map(|(_, i)| format!("{}: {}", i.id, i.title))
            .collect();
        let active: Vec<String> = items
            .iter()
            .filter(|(_, i)| matches!(i.status, Status::Planned | Status::Building))
            .map(|(_, i)| format!("{} ({}): {}", i.id, i.status.as_str(), i.title))
            .collect();
        if !shipped.is_empty() || !active.is_empty() {
            out.push_str("## Feature State\n");
            if !shipped.is_empty() {
                out.push_str(&format!(
                    "- **Shipped ({}):** {}\n",
                    shipped.len(),
                    shipped.join(" · ")
                ));
            }
            if !active.is_empty() {
                out.push_str(&format!(
                    "- **Active ({}):** {}\n",
                    active.len(),
                    active.join(" · ")
                ));
            }
            out.push('\n');
        }
    }

    // 2. Live CSS Design System Tokens & Component Classes.
    let mut all_tokens: Vec<(String, String)> = Vec::new();
    let mut seen_tok = BTreeSet::new();
    let mut all_fonts: Vec<String> = Vec::new();
    let mut seen_font = BTreeSet::new();
    let mut all_classes: Vec<String> = Vec::new();
    let mut seen_cls = BTreeSet::new();
    let mut css_sources: Vec<String> = Vec::new();
    for rel in &files {
        if !rel.ends_with(".css") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(repo.join(rel)) else {
            continue;
        };
        css_sources.push(rel.clone());
        let (toks, fonts, classes) = extract_css_tokens(&content);
        for (k, v) in toks {
            if all_tokens.len() < MAX_CSS_TOKENS && seen_tok.insert(k.clone()) {
                all_tokens.push((k, v));
            }
        }
        for f in fonts {
            if all_fonts.len() < 8 && seen_font.insert(f.clone()) {
                all_fonts.push(f);
            }
        }
        for c in classes {
            if all_classes.len() < 36 && seen_cls.insert(c.clone()) {
                all_classes.push(c);
            }
        }
    }
    if !all_tokens.is_empty() || !css_sources.is_empty() {
        out.push_str(
            "## Live Design System & CSS Tokens (reuse these — never invent off-theme colors)\n",
        );
        if !css_sources.is_empty() {
            out.push_str(&format!("- **Stylesheets:** {}\n", css_sources.join(", ")));
        }
        if !all_fonts.is_empty() {
            out.push_str(&format!("- **Font stacks:** {}\n", all_fonts.join(" | ")));
        }
        if !all_tokens.is_empty() {
            out.push_str("- **CSS custom properties:** ");
            let pairs: Vec<String> = all_tokens
                .iter()
                .map(|(k, v)| format!("`{k}: {v}`"))
                .collect();
            out.push_str(&pairs.join(", "));
            out.push('\n');
        }
        if !all_classes.is_empty() {
            out.push_str(&format!(
                "- **Existing component classes:** `{}`\n",
                all_classes.join("`, `")
            ));
        }
        out.push('\n');
    }

    // 3. Module inventory, line counts, key exports, and hotspot warnings.
    let mut mod_lines = Vec::new();
    let mut test_files = Vec::new();
    let mut hotspots = Vec::new();
    for rel in &files {
        if is_test_file(rel) {
            test_files.push(rel.clone());
        }
        if !is_code_file(rel) || mod_lines.len() >= MAX_FILES_LISTED {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(repo.join(rel)) else {
            continue;
        };
        let line_count = content.lines().count();
        let syms = extract_symbols(rel, &content);
        let hotspot_tag = if line_count >= HOTSPOT_LINES && !rel.ends_with(".json") {
            hotspots.push(format!("{rel} ({line_count} lines)"));
            " **[HOTSPOT — prefer new module]**"
        } else {
            ""
        };
        let sym_str = if syms.is_empty() {
            String::new()
        } else {
            format!(" — exports: `{}`", syms.join("`, `"))
        };
        mod_lines.push(format!(
            "- `{rel}` ({line_count} lines){hotspot_tag}{sym_str}"
        ));
    }
    if !mod_lines.is_empty() {
        out.push_str("## Modules & Files\n");
        out.push_str(&mod_lines.join("\n"));
        out.push_str("\n\n");
    }
    if !hotspots.is_empty() {
        out.push_str(&format!(
            "## Modularity Warnings\nAvoid bloating these files further — extract focused sibling modules instead: {}\n\n",
            hotspots.join(", ")
        ));
    }
    if !test_files.is_empty() {
        out.push_str(&format!(
            "## Existing Automated Tests (add regression tests here)\n- {}\n",
            test_files.join("\n- ")
        ));
    }
    Ok(out)
}

/// Regenerates and atomically writes `.factory/codebase-map.md`.
pub fn write(repo: &Path) -> Result<String> {
    let md = generate(repo)?;
    if repo.join(".factory").is_dir() {
        records::write_atomic(&repo.join(crate::config::CODEBASE_MAP_PATH), &md)?;
    }
    Ok(md)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_tokens_symbols_tests_and_hotspots() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["config", "user.name", "t"],
            vec!["config", "user.email", "t@t"],
        ] {
            assert!(std::process::Command::new("git")
                .args(args)
                .current_dir(repo)
                .status()
                .unwrap()
                .success());
        }
        std::fs::create_dir_all(repo.join("css")).unwrap();
        std::fs::create_dir_all(repo.join("js")).unwrap();
        std::fs::create_dir_all(repo.join("tests")).unwrap();
        std::fs::write(
            repo.join("css/tokens.css"),
            ":root {\n  --bg: #16120f;\n  --accent: #e5b366;\n  font-family: 'Fraunces', serif;\n}\n.card { padding: 12px; }\n.btn-primary { color: #fff; }\n",
        )
        .unwrap();
        let big = format!(
            "export function renderDashboard() {{}}\nexport const STATE = {{}};\n{}",
            "// line\n".repeat(460)
        );
        std::fs::write(repo.join("js/app.js"), big).unwrap();
        std::fs::write(repo.join("tests/app.test.js"), "test('ok', () => {});\n").unwrap();

        let md = generate(repo).unwrap();
        assert!(md.contains("--bg: #16120f"), "{md}");
        assert!(md.contains("--accent: #e5b366"), "{md}");
        assert!(md.contains(".card"), "{md}");
        assert!(md.contains("renderDashboard"), "{md}");
        assert!(md.contains("[HOTSPOT"), "{md}");
        assert!(md.contains("tests/app.test.js"), "{md}");
        assert_eq!(primary_css_file(repo).as_deref(), Some("css/tokens.css"));
    }
}
