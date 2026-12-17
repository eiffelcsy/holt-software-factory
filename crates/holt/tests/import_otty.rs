//! End to end: `holt import otty` on a temp repo built from excerpts of Otty's real files (tests/fixtures/otty).

use std::path::Path;
use std::process::Command;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/otty");

fn git(dir: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap()
            .success(),
        "{args:?}"
    );
}

fn otty() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let w = |path: &str, text: &str| {
        std::fs::create_dir_all(p.join(path).parent().unwrap()).unwrap();
        std::fs::write(p.join(path), text).unwrap();
    };
    for f in ["BRAINSTORM", "DEVLOG", "CHANGELOG", "RULES"] {
        w(
            &format!("docs/{f}.md"),
            &std::fs::read_to_string(format!("{FIX}/{f}.md")).unwrap(),
        );
    }
    // The excerpts omit the effort rule's coverage row; supply its H-2 enforcement.
    let rules = p.join("docs/RULES.md");
    let mut text = std::fs::read_to_string(&rules).unwrap();
    text.push_str("| Estimates are effort | holt check: no time estimates in records or docs. |\n");
    std::fs::write(rules, text).unwrap();
    w(
        "CLAUDE.md",
        &std::fs::read_to_string(format!("{FIX}/CLAUDE.md")).unwrap(),
    );
    w("docs/DESIGN.md", "# Design\n");
    w("docs/STRAY.md", "# Stray\n");
    w("package.json", "{ \"scripts\": { \"lint\": \"node tools/verify/lint.mjs\", \"risk\": \"node tools/verify/risk.mjs\" } }\n");
    w("tools/verify/verify.mjs", "//\n");
    w(
        "tools/verify/baseline/lint.json",
        "{\n  \"a.ts::r\": 1\n}\n",
    );
    w("verify.config.mjs", "export default {}\n");
    for f in [
        "src/main/loop.ts",
        "src/main/files/index.ts",
        "src/main/store/db.ts",
        "src/main/__tests__/allowedTools.test.ts",
    ] {
        w(f, "//\n");
    }
    git(p, &["init", "-q", "-b", "main"]);
    git(p, &["add", "-A"]);
    git(
        p,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "otty",
        ],
    );
    d
}

fn read(d: &Path, p: &str) -> String {
    std::fs::read_to_string(d.join(p)).unwrap_or_else(|_| panic!("{p} missing"))
}

/// Front matter of a record, parsed as YAML.
fn front(text: &str) -> serde_yaml_ng::Value {
    let rest = text.strip_prefix("---\n").unwrap();
    serde_yaml_ng::from_str(&rest[..rest.find("\n---\n").unwrap()]).unwrap()
}

#[test]
fn import_splits_ottys_docs_into_records() {
    let d = otty();
    let p = d.path();
    let o = Command::new(env!("CARGO_BIN_EXE_holt"))
        .args(["import", "otty", "."])
        .current_dir(p)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{err}");
    assert!(err.contains("docs/STRAY.md has no doc header"), "{err}");

    // Every item's front matter is valid YAML with the fields H-2 reads.
    let mut items = std::collections::BTreeMap::new();
    for e in std::fs::read_dir(p.join(".factory/items")).unwrap() {
        let t = std::fs::read_to_string(e.unwrap().path()).unwrap();
        let f = front(&t);
        for k in [
            "id",
            "title",
            "kind",
            "status",
            "impact",
            "effort",
            "depends_on",
            "source",
            "done_when",
            "steps",
        ] {
            assert!(f.get(k).is_some(), "{k} missing in {t}");
        }
        items.insert(f["id"].as_str().unwrap().to_string(), (f, t));
    }
    let item = |id: &str| items.get(id).unwrap_or_else(|| panic!("{id} not imported"));

    // DEVLOG entries keep their ids, sizes from the roadmap, and Done-when lines.
    let (f, t) = item("D-87");
    assert_eq!(
        (
            f["kind"].as_str(),
            f["status"].as_str(),
            f["effort"].as_str()
        ),
        (Some("plan"), Some("planned"), Some("L"))
    );
    assert_eq!(f["title"].as_str(), Some("Long work stays in its chat"));
    assert_eq!(f["done_when"][0].as_str(), Some("Spec 14's \"Done when\"."));
    assert!(t.contains("**Build (L).**"));
    let (f, _) = item("D-14");
    assert_eq!(f["status"].as_str(), Some("parked"));
    assert_eq!(f["reason"].as_str(), Some("skipped for now, by choice"));
    assert_eq!(f["done_when"].as_sequence().unwrap().len(), 6);
    assert_eq!(item("D-48").0["status"].as_str(), Some("building"));

    // CHANGELOG: Unreleased bullets are built; release parts are shipped, with the release in the body.
    assert_eq!(item("D-89").0["status"].as_str(), Some("built"));
    let (f, t) = item("D-84");
    assert_eq!(
        (f["status"].as_str(), f["title"].as_str()),
        (Some("shipped"), Some("A cove with life"))
    );
    assert!(t.contains("Released in 0.6.0 (2026-11-26)."), "{t}");

    // BRAINSTORM: rows become ideas with pillars; pointers to plans are duplicates; research rows are untrusted.
    let ideas: Vec<_> = items
        .values()
        .filter(|(f, _)| f["kind"].as_str() == Some("idea"))
        .collect();
    let find = |s: &str| {
        ideas
            .iter()
            .find(|(_, t)| t.contains(s))
            .unwrap_or_else(|| panic!("no idea with {s}"))
    };
    let (f, _) = find("Feed Otty: drop files");
    assert_eq!(
        (
            f["status"].as_str(),
            f["pillar"].as_str(),
            f["effort"].as_str()
        ),
        (Some("shipped"), Some("alive"), Some("S–M"))
    );
    let (f, _) = find("Intent classifier for no-prompt captures");
    assert_eq!(
        (f["status"].as_str(), f["reason"].as_str()),
        (Some("rejected"), Some("duplicate of D-1"))
    );
    let (f, _) = find("Full computer-use actions");
    assert_eq!(f["status"].as_str(), Some("parked"));
    let (f, _) = find("**Tiny first step**");
    assert_eq!(
        (f["source"].as_str(), f["pillar"].as_str()),
        (Some("research/2026-11-29"), Some("able"))
    );
    let (f, _) = find("Continuous screen watching");
    assert_eq!(f["status"].as_str(), Some("rejected"));
    assert!(f["reason"]
        .as_str()
        .unwrap()
        .starts_with("it would send passwords"));

    // Rules: one per CLAUDE.md bullet; area rules leave AGENTS.md, repo-wide ones stay.
    let r = read(p, ".factory/rules/the-tool-loop-is-src-main-loop.md");
    let f = front(&r);
    assert_eq!(f["paths"][0].as_str(), Some("src/main/loop.ts"));
    assert!(f["enforced_by"][0]
        .as_str()
        .unwrap()
        .starts_with("Test `allowedTools.test.ts`"));
    let f = front(&read(p, ".factory/rules/target-is-macos.md"));
    assert!(f["enforced_by"][0]
        .as_str()
        .unwrap()
        .starts_with("prose — it says where things run"));
    assert_eq!(
        front(&read(p, ".factory/rules/attachments.md"))["paths"][0].as_str(),
        Some("src/main/files/**")
    );
    let agents = read(p, "AGENTS.md");
    assert!(agents.starts_with("# Otty — notes for agents"));
    assert!(agents.contains("- Target is macOS") && !agents.contains("- The tool loop is"));

    // The rest: direction, checklist, docs, config, baselines, scripts; replaced files are gone.
    let dir = read(p, ".factory/direction.md");
    assert!(
        dir.contains("## Vision\n\nA small otter")
            && dir.contains("- **Alive**: it feels like a pet"),
        "{dir}"
    );
    assert!(dir.contains("## Now\n\n**Priority (2026-11-24)"));
    assert!(read(p, ".factory/checks/smoke.md").contains("1. `npm install && npm run dev`"));
    assert!(
        read(p, "docs/architecture.md").starts_with("---\nkind: reference\npaths: [src/**]\n---\n")
    );
    assert!(read(p, "docs/notes.md").contains("## BRAINSTORM › Concept notes"));
    assert!(read(p, "docs/DESIGN.md")
        .starts_with("---\nkind: reference\npaths: [src/renderer/**]\n---\n# Design"));
    holt::config::ProjectConfig::parse(&read(p, ".factory/config.yaml")).unwrap();
    assert_eq!(
        read(p, ".factory/baselines/findings-lint.json"),
        "{\n  \"a.ts::r\": 1\n}\n"
    );
    assert!(read(p, "package.json")
        .contains("\"lint\": \"holt check findings lint\", \"risk\": \"holt check risk\""));
    for gone in [
        "docs/DEVLOG.md",
        "docs/RULES.md",
        "verify.config.mjs",
        "tools/verify",
    ] {
        assert!(!p.join(gone).exists(), "{gone} still there");
    }

    // The excerpt fixture omits most app files. Supply the paths its real config governs,
    // and resolve the importer's explicit unclassified-doc warning before validation.
    std::fs::write(
        p.join("docs/STRAY.md"),
        "---\nkind: research\n---\n# Stray\n",
    )
    .unwrap();
    let config = holt::config::ProjectConfig::load(p).unwrap();
    for pattern in config.risk.guarded.iter().chain(&config.risk.low) {
        let sample = pattern
            .replace("**/", "fixture/")
            .replace("**", "fixture")
            .replace('*', "fixture");
        let path = p.join(sample);
        if !path.exists() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "// fixture\n").unwrap();
        }
    }
    std::fs::create_dir_all(p.join("src/renderer")).unwrap();
    std::fs::write(p.join("src/renderer/index.ts"), "// fixture\n").unwrap();
    holt::check::stale::run(p, &config).unwrap();
    // Replace only the synthetic link-placeholder directory with the generated link.
    std::fs::remove_dir_all(p.join(".claude/skills")).unwrap();
    std::fs::write(p.join(".claude/settings.json"), "{}\n").unwrap();
    holt::sync_agents::run(p, false).unwrap();
    holt::check::stale::run(p, &config).unwrap();
    let scoped = holt::records::markdown_files(&p.join("src"))
        .unwrap()
        .into_iter()
        .find(|f| f.file_name().is_some_and(|n| n == "AGENTS.md"))
        .unwrap();
    let saved = std::fs::read_to_string(&scoped).unwrap();
    std::fs::write(&scoped, format!("{saved}drift\n")).unwrap();
    assert!(holt::check::stale::run(p, &config).is_err());
    holt::sync_agents::run(p, false).unwrap();
    let roadmap = read(p, ".factory/views/roadmap.md");
    assert!(roadmap.contains("D-87") && roadmap.contains("Long work stays in its chat"));
    assert!(read(p, ".factory/views/brainstorm.md").contains("Tiny first step"));
    assert!(read(p, ".factory/views/changelog.md").contains("0.6.0 (2026-11-26)"));

    // A second run refuses: the tree is no longer clean.
    let o = Command::new(env!("CARGO_BIN_EXE_holt"))
        .args(["import", "otty", "."])
        .current_dir(p)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
}
