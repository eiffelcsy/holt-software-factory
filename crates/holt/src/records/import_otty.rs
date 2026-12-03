//! `holt import otty <path>`: Otty's process docs split into records (SPEC §14). One-off: deleted after Otty adopts
//! Holt. Its fixtures in `tests/fixtures/otty/` are excerpts of Otty's real files, so it can change without Otty.
//!
//! Reads DEVLOG (plans, roadmap, architecture, smoke checklist), CHANGELOG (shipped work), BRAINSTORM (ideas, vision,
//! pillars), RULES + CLAUDE.md (rules). Writes items, rules, direction.md, checks/smoke.md, config and baselines; adds
//! doc headers; points Otty's scripts and hooks at `holt`; deletes what Holt replaces. Prose that is no record is kept
//! in `docs/notes.md`. The repo must be clean, so `git diff` shows every change and `git checkout .` undoes it.

use super::write_atomic;
use crate::git;
use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub fn run(path: &Path) -> Result<u8> {
    let repo = git::root(path)?;
    if !git::git(&repo, &["status", "--porcelain"])?
        .trim()
        .is_empty()
    {
        bail!("{} has uncommitted changes: commit or stash them first, so the import is one reviewable diff", repo.display());
    }
    let read = |p: &str| {
        std::fs::read_to_string(repo.join(p))
            .with_context(|| format!("{p} is missing: is this Otty?"))
    };
    let src = Sources {
        claude: read("CLAUDE.md")?,
        rules: read("docs/RULES.md")?,
        devlog: read("docs/DEVLOG.md")?,
        changelog: read("docs/CHANGELOG.md")?,
        brainstorm: read("docs/BRAINSTORM.md")?,
    };
    let tracked: Vec<String> = git::git(&repo, &["ls-files"])?
        .lines()
        .map(String::from)
        .collect();
    let mut plan = import(&src, &tracked)?;

    // Files outside the five sources: copied, headed, edited or deleted as they are on disk.
    for (from, to) in [
        (
            "tools/verify/baseline/coverage.json",
            ".factory/baselines/coverage.json",
        ),
        (
            "tools/verify/baseline/lint.json",
            ".factory/baselines/findings-lint.json",
        ),
    ] {
        match std::fs::read_to_string(repo.join(from)) {
            Ok(t) => plan.write(to, t),
            Err(_) => plan.warn(format!("{from} not found: no baseline moved to {to}")),
        }
    }
    for (doc, header) in DOC_HEADERS {
        let p = format!("docs/{doc}");
        match std::fs::read_to_string(repo.join(&p)) {
            Ok(t) if t.starts_with("---\n") => {}
            Ok(t) => plan.write(&p, format!("---\n{header}\n---\n{t}")),
            Err(_) => plan.warn(format!("{p} not found: no header added")),
        }
    }
    let headed: BTreeSet<_> = DOC_HEADERS
        .iter()
        .map(|(d, _)| format!("docs/{d}"))
        .chain(DELETE.iter().map(|d| d.to_string()))
        .collect();
    for f in &tracked {
        if f.starts_with("docs/")
            && f.ends_with(".md")
            && !f[5..].contains('/')
            && !headed.contains(f)
        {
            plan.warn(format!(
                "{f} has no doc header (reference, review or research): add one"
            ));
        }
    }
    for (file, from, to) in EDITS {
        match std::fs::read_to_string(repo.join(file)) {
            Ok(t) if t.contains(from) => {
                let base = plan.pending(file).unwrap_or(t);
                plan.write(file, base.replace(from, to));
            }
            _ => plan.warn(format!(
                "{file}: didn't find {from:?}; change it by hand to {to:?}"
            )),
        }
    }
    if std::fs::read_to_string(repo.join(".github/workflows/ci.yml"))
        .is_ok_and(|t| t.contains("npm run lint") || t.contains("npm run coverage"))
    {
        plan.warn("CI runs `npm run lint` / `npm run coverage`, which now call holt: install holt in .github/workflows/ci.yml before them".into());
    }
    for f in &tracked {
        if DELETE.contains(&f.as_str()) || f.starts_with("tools/verify/") {
            plan.changes.push((f.clone(), None));
        }
    }

    for (p, text) in &plan.changes {
        let full = repo.join(p);
        match text {
            Some(t) => write_atomic(&full, t)?,
            None => std::fs::remove_file(&full).with_context(|| p.clone())?,
        }
    }
    let _ = std::fs::remove_dir_all(repo.join("tools/verify")); // only empty dirs are left by now
    let count = |pre: &str| {
        plan.changes
            .iter()
            .filter(|(p, t)| p.starts_with(pre) && t.is_some())
            .count()
    };
    println!(
        "Imported: {} items, {} rules, direction.md, checks/smoke.md, config and baselines; {} files deleted.",
        count(".factory/items/"),
        count(".factory/rules/"),
        plan.changes.iter().filter(|(_, t)| t.is_none()).count()
    );
    for w in &plan.warnings {
        eprintln!("warning: {w}");
    }
    crate::views::run(&repo, false)?;
    println!("Next: review with `git diff`; then `holt sync-agents` (CLAUDE.md, nested AGENTS.md, the stop hook) and `holt check`.");
    Ok(0)
}

pub struct Sources {
    pub claude: String,
    pub rules: String,
    pub devlog: String,
    pub changelog: String,
    pub brainstorm: String,
}

#[derive(Default)]
pub struct Plan {
    /// Path → new text, or `None` to delete. Later writes to a path replace earlier ones.
    pub changes: Vec<(String, Option<String>)>,
    pub warnings: Vec<String>,
}

impl Plan {
    fn write(&mut self, path: &str, text: String) {
        self.changes.retain(|(p, _)| p != path);
        self.changes.push((path.to_string(), Some(text)));
    }
    fn pending(&self, path: &str) -> Option<String> {
        self.changes
            .iter()
            .find(|(p, _)| p == path)
            .and_then(|(_, t)| t.clone())
    }
    fn warn(&mut self, w: String) {
        self.warnings.push(w);
    }
    pub fn get(&self, path: &str) -> Option<&str> {
        self.changes
            .iter()
            .find(|(p, _)| p == path)
            .and_then(|(_, t)| t.as_deref())
    }
}

/// SPEC §14: DESIGN and REQUIREMENTS govern code; AUTONOMY and EFFICIENCY are background; the rest are reviews,
/// emptied into items once, then deleted.
const DOC_HEADERS: &[(&str, &str)] = &[
    ("DESIGN.md", "kind: reference\npaths: [src/renderer/**]"),
    ("REQUIREMENTS.md", "kind: reference\npaths: [src/**]"),
    ("AUTONOMY.md", "kind: research"),
    ("EFFICIENCY.md", "kind: research"),
    ("UX_REVIEW.md", "kind: review"),
    ("FIRST_RUN.md", "kind: review"),
    ("LAUNCH_READINESS.md", "kind: review"),
];

/// Replaced by records or by `holt check`.
const DELETE: &[&str] = &[
    "docs/BRAINSTORM.md",
    "docs/DEVLOG.md",
    "docs/CHANGELOG.md",
    "docs/RULES.md",
    "verify.config.mjs",
    "src/__tests__/rules/coverage.test.ts", // every rule has enforced_by: a record check
    "src/__tests__/rules/docsDrift.test.ts", // stale paths and the effort scale: record checks (H-2)
];

/// (file, from, to): Otty's scripts, hooks and config pointed at `holt`.
const EDITS: &[(&str, &str, &str)] = &[
    ("package.json", "node tools/verify/coverage.mjs", "holt check coverage"),
    ("package.json", "node tools/verify/lint.mjs", "holt check findings lint"),
    ("package.json", "node tools/verify/verify.mjs standard", "holt check standard"),
    ("package.json", "node tools/verify/verify.mjs quick", "holt check quick"),
    ("package.json", "node tools/verify/verify.mjs full", "holt check full"),
    ("package.json", "node tools/verify/risk.mjs", "holt check risk"),
    ("knip.json", "    \"tools/verify/**/*.mjs\",\n", ""),
    ("knip.json", "\"ignoreBinaries\": [", "\"ignoreBinaries\": [\"holt\", "),
    ("tsconfig.node.json", ", \"tools/verify/**/*\"]", "]"),
    ("tools/smoke/__tests__/coverage.test.ts", "docs/DEVLOG.md", ".factory/checks/smoke.md"),
    (
        ".claude/settings.json",
        "      \"Bash(node tools/verify/lint.mjs:*)\",\n      \"Bash(node tools/verify/verify.mjs:*)\",\n",
        "      \"Bash(holt check:*)\",\n",
    ),
    (".claude/settings.json", "node \\\"$CLAUDE_PROJECT_DIR/tools/verify/hooks/on-stop.mjs\\\"", "holt check --stop"),
    (
        ".claude/settings.json",
        "    \"PostToolUse\": [\n      {\n        \"matcher\": \"Edit|Write|MultiEdit\",\n        \"hooks\": [{ \"type\": \"command\", \"command\": \"node \\\"$CLAUDE_PROJECT_DIR/tools/verify/hooks/after-edit.mjs\\\"\", \"timeout\": 60 }]\n      }\n    ],\n",
        "",
    ),
];

// ---- the pure part: five texts in, files out ---------------------------------------------------------------------

struct Item {
    id: u32,
    title: String,
    kind: &'static str,
    status: &'static str,
    impact: String,
    effort: String,
    pillar: Option<String>,
    depends_on: Vec<u32>,
    source: String,
    reason: Option<String>,
    done_when: Vec<String>,
    body: String,
}

pub fn import(src: &Sources, tracked: &[String]) -> Result<Plan> {
    let mut plan = Plan::default();
    let mut notes = String::from(
        "---\nkind: research\n---\n# Otty notes\n\nProse from DEVLOG and BRAINSTORM that is not a record, kept as written by \
         `holt import otty`. Move what still steers into direction.md, items or a reference doc.\n",
    );
    let mut note = |from: &str, heading: &str, body: &str| {
        if !body.trim().is_empty() {
            notes.push_str(&format!(
                "\n## {from} › {}\n\n{}\n",
                if heading.is_empty() { "top" } else { heading },
                body.trim()
            ));
        }
    };
    let mut next_id = [&src.devlog, &src.changelog, &src.brainstorm]
        .iter()
        .flat_map(|t| d_ids(t))
        .max()
        .unwrap_or(0)
        + 1;
    let mut items: Vec<Item> = Vec::new();

    // BRAINSTORM rows that point at a plan carry its impact and effort.
    let mut sizes: BTreeMap<u32, (String, String)> = BTreeMap::new();
    for (_, body) in sections(&src.brainstorm, "## ") {
        for row in idea_rows(&body) {
            let low = row[3].to_lowercase();
            if low.starts_with('→') || low.starts_with("shipped") {
                if let Some(id) = d_ids(&row[3]).first() {
                    sizes
                        .entry(*id)
                        .or_insert((impact(&row[1]), effort(&row[2]).0));
                }
            }
        }
    }

    // DEVLOG: one plan item per entry, sized and linked from the roadmap table.
    let devlog = sections(&src.devlog, "## ");
    let mut roadmap: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut now = String::new();
    for (heading, body) in &devlog {
        if heading == "Roadmap" {
            let (rows, rest) = table(body, "ID");
            for r in rows {
                if let Some(id) = d_ids(&r[0]).first() {
                    roadmap.insert(*id, r);
                }
            }
            now = rest;
        }
    }
    for (heading, body) in &devlog {
        let id = heading
            .strip_prefix("D-")
            .and_then(|h| h.split(' ').next())
            .and_then(|n| n.parse::<u32>().ok());
        match (id, heading.as_str()) {
            (Some(id), _) => {
                let after = heading.split_once(" · ").map_or(heading.as_str(), |x| x.1);
                let at = after
                    .find(['⏳', '📐', '🔨', '🧪', '⏸'])
                    .unwrap_or(after.len());
                let row = roadmap.get(&id);
                let mark = &after[at..];
                let status = match mark.chars().next() {
                    Some('🔨') => "building",
                    Some('🧪') => "built",
                    Some('⏸') => "parked",
                    _ => "planned",
                };
                let (eff, raw_eff) =
                    effort(row.map_or("", |r| r.get(4).map_or("", |s| s.as_str())));
                if row.is_none() {
                    plan.warn(format!("D-{id} has no roadmap row: effort guessed M"));
                }
                let reason = (status == "parked").then(|| {
                    let r = row.and_then(|r| r.get(2)).map_or(mark, |s| s.as_str());
                    r.trim_start_matches('⏸').trim().to_string()
                });
                let mut body = body.trim().to_string();
                if let Some(raw) = raw_eff {
                    body.push_str(&format!("\n\nSize when imported: {raw}"));
                }
                if !mark.is_empty() && status != "parked" {
                    body.push_str(&format!(
                        "\n\nStatus when imported: {}",
                        row.and_then(|r| r.get(2)).map_or(mark, |s| s.as_str())
                    ));
                }
                if let Some(summary) = row.and_then(|r| r.get(1)) {
                    body = format!("Roadmap: {summary}\n\n{body}");
                }
                items.push(Item {
                    id,
                    title: after[..at].trim().to_string(),
                    kind: "plan",
                    status,
                    impact: sizes.get(&id).map_or("M".into(), |s| s.0.clone()),
                    effort: eff,
                    pillar: None,
                    depends_on: row.map_or(vec![], |r| r.get(3).map_or(vec![], |d| d_ids(d))),
                    source: "owner".into(),
                    reason,
                    done_when: done_when(&body),
                    body,
                });
            }
            (None, "Roadmap") => note("DEVLOG", "Roadmap", ""),
            (None, h) if h.starts_with("Architecture") => plan.write(
                "docs/architecture.md",
                format!(
                    "---\nkind: reference\npaths: [src/**]\n---\n# Otty — architecture\n\n{}\n",
                    body.trim()
                ),
            ),
            (None, "Smoke-test checklist") => plan.write(
                ".factory/checks/smoke.md",
                format!("## Smoke-test checklist\n\n{}\n", body.trim()),
            ),
            (None, h) => note("DEVLOG", h, body),
        }
    }
    let planned: BTreeSet<u32> = items.iter().map(|i| i.id).collect();

    // CHANGELOG: one shipped item per release section (or per `###` part of one); Unreleased bullets are built.
    let mut claim = |ids: &[u32], used: &mut BTreeSet<u32>| -> u32 {
        match ids {
            [one] if !used.contains(one) => {
                used.insert(*one);
                *one
            }
            _ => {
                next_id += 1;
                next_id - 1
            }
        }
    };
    let mut used = planned.clone();
    for (heading, body) in sections(&src.changelog, "## ") {
        if heading.is_empty() {
            continue; // the title and "what has shipped, newest first"
        }
        let mut parts: Vec<(String, String, &'static str, String)> = Vec::new(); // (title, paren, status, text)
        if heading == "Unreleased" {
            for b in bullets(&body) {
                parts.push((title_of(&b), String::new(), "built", b));
            }
        } else {
            let (_, title) = heading
                .split_once(" — ")
                .unwrap_or((heading.as_str(), heading.as_str()));
            let subs = sections(&body, "### ");
            for (sub, text) in subs {
                // The part's own `(D-84, 2026-11-26)`, else the release's.
                let (t, paren) = split_paren(if sub.is_empty() { title } else { &sub });
                if !text.trim().is_empty() {
                    parts.push((t, paren, "shipped", text));
                }
            }
        }
        for (title, context, status, text) in parts {
            let ids = d_ids(if status == "built" { &text } else { &context });
            let id = claim(&ids, &mut used);
            let mut body = String::new();
            if status == "shipped" {
                let (version, _) = heading.split_once(" — ").unwrap_or((&heading, ""));
                let date = dates(&context)
                    .or_else(|| dates(&heading))
                    .unwrap_or_default();
                body.push_str(&format!(
                    "Released in {version}{}.\n\n",
                    if date.is_empty() {
                        String::new()
                    } else {
                        format!(" ({date})")
                    }
                ));
            }
            let others: Vec<String> = ids
                .iter()
                .filter(|i| **i != id)
                .map(|i| format!("D-{i}"))
                .collect();
            if !others.is_empty() {
                body.push_str(&format!("Part of {}.\n\n", others.join(", ")));
            }
            body.push_str(text.trim());
            let (imp, eff) = sizes.get(&id).cloned().unwrap_or(("M".into(), "M".into()));
            items.push(Item {
                id,
                title,
                kind: "plan",
                status,
                impact: imp,
                effort: eff,
                pillar: None,
                depends_on: vec![],
                source: "owner".into(),
                reason: None,
                done_when: vec![],
                body,
            });
        }
    }

    // BRAINSTORM: vision and pillars → direction.md; idea rows and the parked list → items; the rest → notes.
    let mut vision = String::new();
    let mut pillars = String::new();
    for (heading, body) in sections(&src.brainstorm, "## ") {
        let pillar = ["Alive", "Aware", "Able"]
            .iter()
            .find(|p| heading.starts_with(*p))
            .map(|p| p.to_lowercase());
        let source = match (heading.starts_with("Ideas from research"), dates(&heading)) {
            (true, Some(d)) => format!("research/{d}"),
            _ => "owner".into(),
        };
        if heading.starts_with("The vision") {
            let mut rest = String::new();
            for l in body.lines() {
                if let Some(v) = l.strip_prefix("> ") {
                    vision.push_str(v);
                    vision.push('\n');
                } else if l
                    .split_once(". **")
                    .is_some_and(|(n, _)| n.parse::<u32>().is_ok())
                {
                    pillars.push_str(&format!("- {}\n", l.split_once(". ").unwrap().1));
                } else {
                    rest.push_str(l);
                    rest.push('\n');
                }
            }
            note("BRAINSTORM", &heading, &rest);
            continue;
        }
        if heading.starts_with("Parked / rejected") {
            let mut rest = String::new();
            for b in bullets(&body) {
                let lower = b.to_lowercase();
                let status = if lower.contains("*rejected") {
                    "rejected"
                } else if lower.contains("*parked") {
                    "parked"
                } else {
                    rest.push_str(&format!("- {b}\n"));
                    continue;
                };
                // `- **Title.** *Rejected:* why` or `*Rejected* (narrowed …). Why`: the reason is what follows.
                let key = if status == "rejected" {
                    ["*Rejected", "*rejected"]
                } else {
                    ["*Parked", "*parked"]
                };
                let at = key.iter().find_map(|k| b.find(k)).unwrap_or(0);
                let reason = b[at + 1..]
                    .split_once('*')
                    .map_or("", |x| x.1)
                    .trim_start_matches(':')
                    .trim();
                let reason = Some(reason.lines().next().unwrap_or("").to_string());
                items.push(idea(
                    &mut next_id,
                    title_of(&b),
                    status,
                    "M",
                    "M",
                    None,
                    &source,
                    reason,
                    &heading,
                    &b,
                    None,
                ));
            }
            note("BRAINSTORM", &heading, &rest);
            continue;
        }
        let (rows, rest) = table(&body, "Idea");
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|r| r.len() >= 4 && !r[0].is_empty())
            .collect();
        if rows.is_empty() {
            note("BRAINSTORM", &heading, &body);
            continue;
        }
        for r in rows {
            let (status, reason) = idea_status(&r[3]);
            let (eff, raw) = effort(&r[2]);
            let state = (r[3].trim() != status).then_some(r[3].as_str());
            let mut text = r[0].clone();
            if let Some(raw) = raw {
                text.push_str(&format!("\n\nSize when imported: {raw}"));
            }
            // Research rows name it: `**Tiny first step** (Able): …`.
            let named = ["Alive", "Aware", "Able"]
                .iter()
                .find(|p| r[0].contains(&format!("({p})")))
                .map(|p| p.to_lowercase());
            let p = pillar.clone().or(named);
            items.push(idea(
                &mut next_id,
                title_of(&r[0]),
                status,
                &impact(&r[1]),
                &eff,
                p,
                &source,
                reason,
                &heading,
                &text,
                state,
            ));
        }
        note("BRAINSTORM", &heading, &rest);
    }

    // Links only to items that exist; the rest stay in the body's prose.
    let ids: BTreeSet<u32> = items.iter().map(|i| i.id).collect();
    for i in &mut items {
        i.depends_on.retain(|d| ids.contains(d) && *d != i.id);
    }
    if ids.len() != items.len() {
        bail!("two imported items got the same id: a bug in the importer");
    }
    for i in &items {
        plan.write(&format!(".factory/items/D-{}.md", i.id), render(i));
    }

    // RULES + CLAUDE.md: one rule per bullet, `enforced_by` from its row; bullets for one area leave AGENTS.md.
    let rows: BTreeMap<String, String> = src
        .rules
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| Rule |") && !l.starts_with("| ---"))
        .filter_map(|l| {
            cells(l)
                .filter(|c| c.len() >= 2)
                .map(|c| (c[0].clone(), c[1].clone()))
        })
        .collect();
    let mut agents = String::new();
    let mut slugs = BTreeSet::new();
    for line in src.claude.lines() {
        let Some(bullet) = line.strip_prefix("- ") else {
            agents.push_str(&line.replace("notes for Claude", "notes for agents"));
            agents.push('\n');
            continue;
        };
        let h = handle(bullet);
        let mut slug = slugify(&h);
        while !slugs.insert(slug.clone()) {
            slug.push_str("-2");
        }
        let enforced = match rows.get(&h) {
            Some(by) if by.to_lowercase().starts_with("prose only") => {
                format!(
                    "prose — {}",
                    by[10..].trim_start_matches([':', '.', ' ']).trim()
                )
            }
            Some(by) => by.clone(),
            None => {
                plan.warn(format!(
                    "rule {slug}: no row in RULES.md, so no enforced_by (holt check will fail it)"
                ));
                String::new()
            }
        };
        let paths = rule_paths(bullet, tracked);
        if paths == ["**"] {
            agents.push_str(line);
            agents.push('\n');
        }
        let quoted = |v: &[String]| v.iter().map(|s| q(s)).collect::<Vec<_>>().join(", ");
        let by = if enforced.is_empty() {
            vec![]
        } else {
            vec![enforced]
        };
        plan.write(
            &format!(".factory/rules/{slug}.md"),
            format!(
                "---\nslug: {slug}\npaths: [{}]\nenforced_by: [{}]\n---\n{}\n",
                quoted(&paths),
                quoted(&by),
                bullet.trim()
            ),
        );
    }
    plan.write("AGENTS.md", agents);

    plan.write(
        ".factory/direction.md",
        format!(
            "# Direction\n\n## Vision\n\n{}\n## Pillars\n\n{}\n## Now\n\n{}\n\n## Never\n\n- To fill in: what Otty never does or becomes.\n",
            vision,
            pillars,
            now.trim()
        ),
    );
    plan.write(
        ".factory/config.yaml",
        include_str!("../../assets/otty/config.yaml").to_string(),
    );
    plan.write("docs/notes.md", notes);
    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
fn idea(
    next_id: &mut u32,
    title: String,
    status: &'static str,
    impact: &str,
    effort: &str,
    pillar: Option<String>,
    source: &str,
    reason: Option<String>,
    section: &str,
    text: &str,
    state: Option<&str>,
) -> Item {
    *next_id += 1;
    let mut body = format!("From BRAINSTORM › {section}.\n\n{}", text.trim());
    if let Some(s) = state {
        body.push_str(&format!("\n\nStatus when imported: {s}"));
    }
    Item {
        id: *next_id - 1,
        title,
        kind: "idea",
        status,
        impact: impact.into(),
        effort: effort.into(),
        pillar,
        depends_on: vec![],
        source: source.into(),
        reason,
        done_when: vec![],
        body,
    }
}

fn render(i: &Item) -> String {
    let mut y = format!(
        "---\nid: D-{}\ntitle: {}\nkind: {}\nstatus: {}\nimpact: {}\neffort: {}\n",
        i.id,
        q(&i.title),
        i.kind,
        i.status,
        i.impact,
        i.effort
    );
    if let Some(p) = &i.pillar {
        y.push_str(&format!("pillar: {p}\n"));
    }
    let deps: Vec<_> = i.depends_on.iter().map(|d| format!("D-{d}")).collect();
    y.push_str(&format!(
        "depends_on: [{}]\nsource: {}\n",
        deps.join(", "),
        i.source
    ));
    if let Some(r) = &i.reason {
        y.push_str(&format!("reason: {}\n", q(r)));
    }
    if i.done_when.is_empty() {
        y.push_str("done_when: []\n");
    } else {
        y.push_str("done_when:\n");
        for d in &i.done_when {
            y.push_str(&format!("  - {}\n", q(d)));
        }
    }
    format!("{y}steps: []\n---\n{}\n", i.body.trim())
}

/// A YAML scalar that is always safe: a JSON string is a valid double-quoted YAML string.
fn q(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

// ---- small text helpers ------------------------------------------------------------------------------------------

/// `(heading, body)` for each section starting with `mark` (e.g. `"## "`); the text before the first has heading "".
fn sections(text: &str, mark: &str) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), String::new())];
    let mut fenced = false;
    for line in text.lines() {
        if line.starts_with("```") {
            fenced = !fenced;
        }
        match line.strip_prefix(mark) {
            Some(h) if !fenced => out.push((h.trim().to_string(), String::new())),
            _ => {
                let body = &mut out.last_mut().unwrap().1;
                body.push_str(line);
                body.push('\n');
            }
        }
    }
    out.retain(|(h, b)| !h.is_empty() || !b.trim().is_empty());
    out
}

fn cells(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    let inner = t.strip_prefix('|')?;
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    Some(inner.split(" | ").map(|c| c.trim().to_string()).collect())
}

/// The rows of every table in `body` whose first header cell is `first`, and the body without those tables.
fn table(body: &str, first: &str) -> (Vec<Vec<String>>, String) {
    let (mut rows, mut rest, mut inside) = (Vec::new(), String::new(), false);
    for line in body.lines() {
        match cells(line) {
            Some(c) if c.first().map(String::as_str) == Some(first) => inside = true,
            Some(c) if inside => {
                if !c.iter().all(|x| x.chars().all(|ch| ch == '-' || ch == ':')) {
                    rows.push(c);
                }
            }
            _ => {
                inside = false;
                rest.push_str(line);
                rest.push('\n');
            }
        }
    }
    (rows, rest)
}

fn idea_rows(body: &str) -> Vec<Vec<String>> {
    table(body, "Idea")
        .0
        .into_iter()
        .filter(|r| r.len() >= 4)
        .collect()
}

/// `- ` bullets, with their indented continuation lines and sub-bullets folded in.
fn bullets(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in body.lines() {
        if let Some(b) = line.strip_prefix("- ") {
            out.push(b.to_string());
        } else if line.starts_with(' ') && !line.trim().is_empty() {
            if let Some(last) = out.last_mut() {
                last.push('\n');
                last.push_str(line);
            }
        }
    }
    out
}

/// Every `D-<n>` in the text, in order, once each.
fn d_ids(text: &str) -> Vec<u32> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = text[i..].find("D-") {
        let s = i + p;
        let mut e = s + 2;
        while e < b.len() && b[e].is_ascii_digit() {
            e += 1;
        }
        if e > s + 2 && (s == 0 || !b[s - 1].is_ascii_alphanumeric()) {
            if let Ok(n) = text[s + 2..e].parse() {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        i = s + 2;
    }
    out
}

/// The last `yyyy-mm-dd` in the text.
fn dates(text: &str) -> Option<String> {
    let b = text.as_bytes();
    (0..b.len().saturating_sub(9))
        .rev()
        .find(|&i| {
            (0..10).all(|k| {
                if k == 4 || k == 7 {
                    b[i + k] == b'-'
                } else {
                    b[i + k].is_ascii_digit()
                }
            }) && (i == 0 || !b[i - 1].is_ascii_digit())
        })
        .map(|i| text[i..i + 10].to_string())
}

/// `Title (D-84, 2026-11-26)` → (`Title`, `D-84, 2026-11-26`).
fn split_paren(h: &str) -> (String, String) {
    match h
        .trim_end()
        .strip_suffix(')')
        .and_then(|t| t.rfind(" (").map(|i| (&h[..i], &t[i + 2..])))
    {
        Some((t, p)) => (t.trim().to_string(), p.to_string()),
        None => (h.trim().to_string(), String::new()),
    }
}

/// A short title from a long idea or bullet: its first clause, at most about 90 characters.
fn title_of(text: &str) -> String {
    let t = text.lines().next().unwrap_or("").replace("**", "");
    let t = t.trim();
    let cut = [": ", ". ", " (", " — ", "; "]
        .iter()
        .filter_map(|s| t.find(s))
        .filter(|&i| i >= 4)
        .min()
        .unwrap_or(t.len());
    let t = t[..cut].trim_end_matches(['.', ':']);
    if t.chars().count() <= 90 {
        return t.to_string();
    }
    let mut s: String = t.chars().take(88).collect();
    if let Some(sp) = s.rfind(' ') {
        s.truncate(sp);
    }
    format!("{s}…")
}

/// The last H, M or L token: "H → M" (re-scored) is M.
fn impact(cell: &str) -> String {
    cell.split(|c: char| !c.is_ascii_alphabetic())
        .rfind(|w| matches!(*w, "H" | "M" | "L"))
        .unwrap_or("M")
        .to_string()
}

/// The effort at the start of a cell, and the cell itself when it said more than that (kept in the body).
fn effort(cell: &str) -> (String, Option<String>) {
    let c = cell.trim().replace('-', "–");
    for e in ["S–M", "M–L", "S", "M", "L"] {
        if c.starts_with(e) && !c[e.len()..].starts_with(|ch: char| ch.is_alphanumeric()) {
            return (
                e.to_string(),
                (c.len() > e.len()).then(|| cell.trim().to_string()),
            );
        }
    }
    (
        "M".into(),
        (!cell.trim().is_empty()).then(|| cell.trim().to_string()),
    )
}

fn idea_status(s: &str) -> (&'static str, Option<String>) {
    let low = s.trim().to_lowercase();
    let rest = || {
        Some(
            s.trim()[s.trim().find([' ', ':']).unwrap_or(s.trim().len())..]
                .trim_start_matches([':', ',', ' '])
                .to_string(),
        )
    };
    if low.starts_with("shipped") {
        ("shipped", None)
    } else if low.starts_with("considering") {
        ("considering", None)
    } else if low.starts_with("parked") {
        ("parked", rest())
    } else if low.starts_with("rejected") {
        ("rejected", rest())
    } else if low.starts_with('→') {
        match d_ids(s).first() {
            Some(id) => ("rejected", Some(format!("duplicate of D-{id}"))),
            None => ("considering", None),
        }
    } else {
        ("idea", None)
    }
}

/// The "Done when" lines of a DEVLOG entry: the paragraph after `**Done when.**`, or the list under it.
fn done_when(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = body.lines();
    while let Some(l) = lines.next() {
        let t = l.trim();
        let inline = match t.strip_prefix("**Done when") {
            Some(r) => r
                .trim_start_matches(['.', ':'])
                .trim_start_matches("**")
                .trim(),
            None if t == "### Done when" => "",
            None => continue,
        };
        if !inline.is_empty() {
            out.push(inline.to_string());
            continue;
        }
        for l in lines.by_ref().skip_while(|l| l.trim().is_empty()) {
            let item = l.trim().strip_prefix("- ").or_else(|| {
                l.trim()
                    .split_once(". ")
                    .filter(|(n, _)| n.parse::<u32>().is_ok())
                    .map(|x| x.1)
            });
            match item {
                Some(i) => out.push(i.to_string()),
                None => break,
            }
        }
    }
    out
}

/// A rule's handle, as Otty's rule-coverage test made it: its words before the first `:(,.;—` if five or fewer,
/// otherwise its first four words (backticks and bold left out).
fn handle(bullet: &str) -> String {
    let text: String = bullet.chars().filter(|c| *c != '`' && *c != '*').collect();
    let text = text.trim();
    let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    if let Some(i) = text.find([':', '(', ',', '.', ';', '—']) {
        let lead = words(&text[..i]);
        if !lead.is_empty() && lead.len() <= 5 {
            return lead.join(" ");
        }
    }
    words(text)
        .into_iter()
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Where a rule applies: the repo paths it names in backticks (a file, or `dir/**`), found from the root or as the
/// tail of a tracked path (`store/db.ts`). None → `**`, the whole repo.
fn rule_paths(bullet: &str, tracked: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, part) in bullet.split('`').enumerate() {
        let name = part.trim_end_matches('/');
        if i % 2 == 0
            || name.is_empty()
            || name.contains(' ')
            || !(part.contains('/') || name.contains('.'))
        {
            continue;
        }
        let found = if tracked.iter().any(|f| f == name) {
            Some(name.to_string())
        } else if tracked.iter().any(|f| f.starts_with(&format!("{name}/"))) {
            Some(format!("{name}/**"))
        } else if let Some(f) = tracked.iter().find(|f| f.ends_with(&format!("/{name}"))) {
            Some(f.clone())
        } else {
            tracked.iter().find_map(|f| {
                f.find(&format!("/{name}/"))
                    .map(|at| format!("{}/**", &f[..at + 1 + name.len()]))
            })
        };
        if let Some(p) = found {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    if out.is_empty() {
        out.push("**".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(d_ids("D-1, D-12 and AD-3, D-1 (D-9)"), [1, 12, 9]);
        assert_eq!(
            dates("0.6.0 — x (D-84, 2026-11-26)").as_deref(),
            Some("2026-11-26")
        );
        assert_eq!(
            split_paren("A cove with life (D-84, 2026-11-26)"),
            ("A cove with life".into(), "D-84, 2026-11-26".into())
        );
        assert_eq!(
            effort("L (step 1: M)"),
            ("L".into(), Some("L (step 1: M)".into()))
        );
        assert_eq!(effort("S-M").0, "S–M");
        assert_eq!(effort("S each").0, "S");
        assert_eq!(effort("Medium"), ("M".into(), Some("Medium".into())));
        assert_eq!(impact("H → M"), "M");
        assert_eq!(
            handle("Target is macOS, but development may happen"),
            "Target is macOS"
        );
        assert_eq!(
            handle("The tool loop is `src/main/loop.ts`, shared by chat turns"),
            "The tool loop is src/main/loop"
        );
        assert_eq!(
            handle("Electron 45 has an **async, W3C-style clipboard API**"),
            "Electron 45 has an async"
        );
        assert_eq!(
            handle("Logs and diagnostics (D-50): main's `console.warn`"),
            "Logs and diagnostics"
        );
        assert_eq!(
            handle("UX for non-technical users comes first: friendly copy"),
            "UX for non-technical users"
        );
        assert_eq!(
            slugify("The tool loop is src/main/loop"),
            "the-tool-loop-is-src-main-loop"
        );
        assert_eq!(
            idea_status("→ D-1 (part)"),
            ("rejected", Some("duplicate of D-1".into()))
        );
        assert_eq!(
            idea_status("parked: the overlay gets most of it")
                .1
                .as_deref(),
            Some("the overlay gets most of it")
        );
        assert_eq!(
            title_of("**Otty's den**: a pet home in the panel"),
            "Otty's den"
        );
    }

    #[test]
    fn rule_paths_resolve_like_ottys_docs_drift() {
        let t: Vec<String> = [
            "src/main/loop.ts",
            "src/main/store/db.ts",
            "src/main/files/a.ts",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(
            rule_paths("`src/main/loop.ts` and `store/db.ts`", &t),
            ["src/main/loop.ts", "src/main/store/db.ts"]
        );
        assert_eq!(
            rule_paths("Attachments (`src/main/files/`)", &t),
            ["src/main/files/**"]
        );
        assert_eq!(rule_paths("`files/` too", &t), ["src/main/files/**"]);
        assert_eq!(rule_paths("`npm run dev` and `otty.db`", &t), ["**"]);
    }

    #[test]
    fn done_when_forms() {
        assert_eq!(
            done_when("x\n\n**Done when.** Spec 14's \"Done when\".\n"),
            ["Spec 14's \"Done when\"."]
        );
        assert_eq!(
            done_when("### Done when\n\n- one\n- two\n\nmore"),
            ["one", "two"]
        );
        assert_eq!(done_when("**Done when.**\n1. a\n2. b\n"), ["a", "b"]);
    }
}
