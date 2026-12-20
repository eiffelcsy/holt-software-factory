//! H-2 acceptance and regression tests using real CLI invocations and throwaway git repositories.
use holt::records::{
    frontmatter,
    item::{can_move, Item, Status},
};
use std::{
    path::Path,
    process::{Command, Output},
};
fn cli(p: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_holt"))
        .args(args)
        .current_dir(p)
        .env(
            "HOLT_HOME",
            p.with_file_name(format!("{}-home", p.file_name().unwrap().to_string_lossy())),
        )
        .output()
        .unwrap()
}
fn ok(p: &Path, args: &[&str]) -> String {
    let o = cli(p, args);
    assert!(
        o.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn write(p: &Path, name: &str, text: &str) {
    let path = p.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}
fn git(p: &Path, args: &[&str]) {
    let o = Command::new("git")
        .args(args)
        .current_dir(p)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}
fn repo() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    git(d.path(), &["init", "-q", "-b", "main"]);
    d
}
fn item(id: &str, status: &str, deps: &str) -> String {
    format!("---\nid: {id}\ntitle: Example\nkind: plan\nstatus: {status}\nimpact: H\neffort: S-M\ndepends_on: {deps}\nsource: owner\nsteps:\n  - {{ n: 1, title: first, effort: S, status: planned }}\n  - {{ n: 2, title: second, effort: S, status: planned }}\n---\nBody.\n")
}
#[test]
fn empty_init_is_green_and_idempotent() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    ok(p, &["check", "quick"]);
    ok(p, &["check", "standard"]);
    ok(p, &["check", "full"]);
    write(p, "AGENTS.md", "Owner's instructions\n");
    let config = std::fs::read_to_string(p.join(".factory/config.yaml")).unwrap();
    ok(p, &["init"]);
    assert_eq!(
        std::fs::read_to_string(p.join("AGENTS.md")).unwrap(),
        "Owner's instructions\n"
    );
    assert_eq!(
        std::fs::read_to_string(p.join(".factory/config.yaml")).unwrap(),
        config
    );
}
#[test]
fn cli_allocates_moves_and_detects_view_drift() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    write(
        p,
        ".factory/config.yaml",
        "id_prefix: H\nchecks: {quick: []}\n",
    );
    assert!(ok(p, &["new", "First"]).contains("H-1"));
    assert!(ok(p, &["new", "Second"]).contains("H-2"));
    ok(p, &["move", "H-1", "considering"]);
    assert!(!cli(p, &["move", "H-1", "shipped"]).status.success());
    assert!(!cli(p, &["move", "H-1", "parked"]).status.success());
    ok(p, &["move", "H-1", "parked", "--reason", "later"]);
    ok(p, &["check", "quick"]);
    write(p, ".factory/views/roadmap.md", "stale");
    assert!(!cli(p, &["views", "--check"]).status.success());
    ok(p, &["views"]);
    ok(p, &["check", "quick"]);
    git(p, &["add", "."]);
    git(
        p,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "init",
        ],
    );
    git(p, &["switch", "-c", "work"]);
    let o = cli(p, &["new", "No"]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("ids are allocated on main"));
}
#[test]
fn ready_steps_respect_dependencies_prior_steps_and_owner() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    write(p, ".factory/items/H-1.md", &item("H-1", "planned", "[]"));
    write(p, ".factory/items/H-2.md", &item("H-2", "planned", "[H-1]"));
    let rows: serde_json::Value = serde_json::from_str(&ok(p, &["ready", "--json"])).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["item"], "H-1");
    assert_eq!(rows[0]["step"], 1);
    let t = item("H-1", "built", "[]").replace("status: planned }", "status: built }");
    write(p, ".factory/items/H-1.md", &t);
    let rows: serde_json::Value = serde_json::from_str(&ok(p, &["ready", "--json"])).unwrap();
    assert_eq!(rows[0]["item"], "H-2");
    write(
        p,
        ".factory/items/H-2.md",
        &item("H-2", "planned", "[H-1]").replace("title: first,", "title: first, owner: true,"),
    );
    assert_eq!(ok(p, &["ready", "--json"]).trim(), "[]");
}
#[test]
fn checks_reject_invalid_records_graphs_and_paths() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    write(p, ".factory/items/H-1.md", &item("H-1", "planned", "[H-2]"));
    ok(p, &["views"]);
    assert!(!cli(p, &["check", "quick"]).status.success());
    write(p, ".factory/items/H-2.md", &item("H-2", "planned", "[H-1]"));
    ok(p, &["views"]);
    let o = cli(p, &["check", "quick"]);
    assert!(String::from_utf8_lossy(&o.stderr).contains("cycle"));
    write(p, ".factory/items/H-1.md", &item("H-1", "planned", "[]"));
    ok(p, &["views"]);
    ok(p, &["check", "quick"]);
    write(p, "docs/a.md", "# Missing header\n");
    assert!(!cli(p, &["check", "quick"]).status.success());
    write(
        p,
        "docs/a.md",
        "---\nkind: reference\npaths: [missing/**]\n---\nHi\n",
    );
    assert!(!cli(p, &["check", "quick"]).status.success());
    write(p, "docs/a.md", "---\nkind: research\n---\nHi\n");
    ok(p, &["check", "quick"]);
    write(
        p,
        ".factory/rules/r.md",
        "---\nslug: r\npaths: ['**']\nenforced_by: []\n---\nBe careful.\n",
    );
    assert!(!cli(p, &["check", "quick"]).status.success());
}
#[test]
fn edits_preserve_comments_body_and_quoted_commas() {
    let t="---\n# keep\nstatus: planned # a comment\nsteps:\n  - { n: 1, title: 'a, b', status: planned, effort: S } # keep too\n---\nBody\n";
    let next = frontmatter::set_field(t, "status", "building").unwrap();
    assert_eq!(
        next,
        t.replacen("status: planned #", "status: building #", 1)
    );
    let next = frontmatter::set_step_field(t, 1, "status", "built").unwrap();
    assert_eq!(next, t.replace("status: planned,", "status: built,"));
    assert!(frontmatter::set_step_field(t, 9, "status", "built").is_err());
    let padded = t
        .replace("status: planned #", "status:   planned   #")
        .replace("\n---\nBody", "\n\n---\nBody");
    assert_eq!(
        frontmatter::set_field(&padded, "status", "built").unwrap(),
        padded.replacen("status:   planned", "status:   built", 1)
    );
    assert_eq!(
        frontmatter::set_step_field(&padded, 1, "status", "built").unwrap(),
        padded.replace("status: planned,", "status: built,")
    );
}
#[test]
fn schemas_roundtrip_and_enforce_lifecycle() {
    let t = item("H-1", "planned", "[]");
    let i = Item::parse(&t).unwrap();
    assert_eq!(i.value_per_effort(), 2.);
    let next = format!("---\n{}---\n", serde_yaml_ng::to_string(&i).unwrap());
    assert_eq!(Item::parse(&next).unwrap().id, "H-1");
    assert!(Item::parse(&t.replace("title: Example", "typo: Example")).is_err());
    assert!(
        Item::parse(&t.replace("status: planned\nimpact", "status: rejected\nimpact")).is_err()
    );
    assert!(can_move(Status::Building, Status::Built));
    assert!(!can_move(Status::Idea, Status::Shipped));
}
#[test]
fn init_detects_manifests_locks_and_check_commands() {
    let d = repo();
    let p = d.path();
    write(
        p,
        "package.json",
        r#"{"scripts":{"lint":"a","test":"b","build":"c"}}"#,
    );
    write(p, "package-lock.json", "{}");
    write(p, "Cargo.toml", "[package]\nname='x'\nversion='0.1.0'\n");
    ok(p, &["init"]);
    let c = holt::config::ProjectConfig::load(p).unwrap();
    assert!(c
        .irreversible
        .manifests
        .contains(&"package-lock.json".into()));
    let quick = c.level("quick").unwrap();
    assert!(quick.iter().any(|(_, s)| *s == "npm run lint"));
    assert!(quick.iter().any(|(_, s)| s.contains("cargo clippy")));
    assert!(c
        .level("standard")
        .unwrap()
        .iter()
        .any(|(_, s)| *s == "cargo test"));
}
#[test]
fn effort_estimates_are_rejected_but_schedules_are_allowed() {
    for t in [
        "S (2 days)",
        "A two-day spike",
        "one week build",
        "3 hours coding effort",
    ] {
        assert!(holt::check::stale::no_time_estimate(t).is_err(), "{t}");
    }
    assert!(
        holt::check::stale::no_time_estimate("A 5 hour window; work is sized S / M / L.").is_ok()
    );
}

#[test]
fn record_headers_roundtrip_and_reject_unknown_fields() {
    fn roundtrip<T: serde::Serialize + serde::de::DeserializeOwned>(yaml: &str) {
        let value: T = serde_yaml_ng::from_str(yaml).unwrap();
        let next = serde_yaml_ng::to_string(&value).unwrap();
        let _: T = serde_yaml_ng::from_str(&next).unwrap();
        assert!(serde_yaml_ng::from_str::<T>(&format!("{yaml}\nunknown_field: typo\n")).is_err());
    }
    roundtrip::<holt::records::rule::Rule>("slug: r\npaths: ['**']\nenforced_by: ['cargo test']\n");
    roundtrip::<holt::records::doc::DocHeader>("kind: reference\npaths: ['src/**']\n");
    roundtrip::<holt::records::knowledge::Knowledge>("type: preference\n");
    roundtrip::<holt::records::worklog::WorkLog>(
        "item: H-1\nstep: 1\nagent: test\nupdated: 2026-11-30T12:00Z\n",
    );
}

#[test]
fn ready_order_uses_value_then_depth_then_committed_age() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    // Use distinct committed timestamps so IDs and filesystem order cannot determine age.
    write(p, ".factory/items/H-8.md", &item("H-8", "planned", "[]"));
    git(p, &["add", "."]);
    let commit = |date: &str| {
        let o = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "item",
            ])
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .current_dir(p)
            .output()
            .unwrap();
        assert!(o.status.success());
    };
    commit("2026-11-01T00:00:00Z");
    write(p, ".factory/items/H-2.md", &item("H-2", "planned", "[]"));
    git(p, &["add", "."]);
    commit("2026-11-02T00:00:00Z");
    write(
        p,
        ".factory/items/H-1.md",
        &item("H-1", "planned", "[]").replace("impact: H", "impact: M"),
    );
    write(p, ".factory/items/H-9.md", &item("H-9", "built", "[]"));
    write(p, ".factory/items/H-3.md", &item("H-3", "planned", "[H-9]"));
    let rows = holt::records::ready::list(p).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.item.as_str()).collect::<Vec<_>>(),
        ["H-8", "H-2", "H-3", "H-1"]
    );
}

#[test]
fn generated_instructions_are_scoped_checked_and_preserve_owner_settings() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    write(p, "src/area/a.rs", "// test\n");
    write(
        p,
        ".factory/rules/r.md",
        "---\nslug: r\npaths: [src/area/**]\nenforced_by: [test]\n---\nUse the area helper.\n",
    );
    write(
        p,
        "docs/reference.md",
        "---\nkind: reference\npaths: [src/area/**]\n---\nDetails.\n",
    );
    write(
        p,
        ".claude/settings.json",
        r#"{"permissions":{"allow":["Bash(cargo test)"]},"hooks":{"PostToolUse":[]}}"#,
    );
    ok(p, &["sync-agents"]);
    ok(p, &["sync-agents", "--check"]);
    ok(p, &["check", "quick"]);
    let generated = std::fs::read_to_string(p.join("src/area/AGENTS.md")).unwrap();
    assert!(generated.contains("Use the area helper") && generated.contains("docs/reference.md"));
    let settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(p.join(".claude/settings.json")).unwrap())
            .unwrap();
    assert_eq!(settings["permissions"]["allow"][0], "Bash(cargo test)");
    assert!(settings["hooks"]["PostToolUse"].is_array());
    write(p, "src/area/AGENTS.md", &(generated.clone() + "drift\n"));
    assert!(!cli(p, &["check", "quick"]).status.success());
    ok(p, &["sync-agents"]);
    std::fs::remove_file(p.join(".factory/rules/r.md")).unwrap();
    std::fs::remove_file(p.join("docs/reference.md")).unwrap();
    ok(p, &["sync-agents"]);
    assert!(!p.join("src/area/AGENTS.md").exists());
    write(
        p,
        ".factory/rules/r.md",
        "---\nslug: r\npaths: [src/area/**]\nenforced_by: [test]\n---\nUse helper.\n",
    );
    write(p, "src/area/AGENTS.md", "Handwritten\n");
    assert!(!cli(p, &["sync-agents"]).status.success());
    assert_eq!(
        std::fs::read_to_string(p.join("src/area/AGENTS.md")).unwrap(),
        "Handwritten\n"
    );
}

#[test]
fn root_scoped_references_preserve_canonical_instructions() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    write(p, "AGENTS.md", "# Owner instructions\nKeep this.\n");
    write(
        p,
        "docs/root.md",
        "---\nkind: reference\npaths: ['**']\n---\nRoot reference.\n",
    );
    ok(p, &["sync-agents"]);
    ok(p, &["sync-agents", "--check"]);
    let root = std::fs::read_to_string(p.join("AGENTS.md")).unwrap();
    assert!(root.starts_with("# Owner instructions\nKeep this.\n"));
    assert!(root.contains(".factory/root-instructions.md"));
}

#[test]
fn step_branches_need_fresh_complete_work_logs_even_when_clean() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    git(p, &["add", "."]);
    git(
        p,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "initial",
        ],
    );
    git(p, &["switch", "-c", "h-1/1-example"]);
    assert_eq!(cli(p, &["check", "quick"]).status.code(), Some(2));
    assert_eq!(cli(p, &["check", "--stop"]).status.code(), Some(2));
    let path = ".factory/work/h-1-1-example.md";
    write(p,path,"---\nitem: H-1\nstep: 1\nagent: test\nupdated: 2000-01-01T00:00Z\n---\nDone: initial\nNext: test\nOpen: none\n");
    assert_eq!(cli(p, &["check", "quick"]).status.code(), Some(2));
    let text = std::fs::read_to_string(p.join(path))
        .unwrap()
        .replace("2000-01-01", "2099-01-01");
    write(p, path, &text);
    ok(p, &["check", "quick"]);
    ok(p, &["log", "h-1/1-example"]);
    write(p, path, &text.replace("Open: none\n", ""));
    assert_eq!(cli(p, &["check", "quick"]).status.code(), Some(2));
}

#[test]
fn dropping_idea_compacts_ids_and_reuses_numbers_after_shipped() {
    let d = repo();
    let p = d.path();
    ok(p, &["init"]);
    write(
        p,
        ".factory/config.yaml",
        "id_prefix: S\nchecks: {quick: []}\n",
    );
    for n in 1..=3 {
        write(
            p,
            &format!(".factory/items/S-{n}.md"),
            &item(&format!("S-{n}"), "shipped", "[]"),
        );
    }
    for n in 4..=8 {
        let deps = if n == 8 { "[S-6]" } else { "[]" };
        write(
            p,
            &format!(".factory/items/S-{n}.md"),
            &format!("---\nid: S-{n}\ntitle: Idea {n}\nkind: idea\nstatus: idea\nimpact: M\neffort: S\ndepends_on: {deps}\nsource: research/2026-12-20\nsteps: []\n---\nBody {n}.\n"),
        );
    }

    // Drop S-7 and compact: S-8 must shift down to S-7.
    std::fs::remove_file(p.join(".factory/items/S-7.md")).unwrap();
    let renames = holt::records::item::compact_ideas(p).unwrap();
    assert_eq!(renames, vec![("S-8".to_string(), "S-7".to_string())]);
    assert!(!p.join(".factory/items/S-8.md").exists());
    let s7 =
        Item::parse(&std::fs::read_to_string(p.join(".factory/items/S-7.md")).unwrap()).unwrap();
    assert_eq!(s7.id, "S-7");
    assert_eq!(s7.title, "Idea 8");

    // Next allocated idea after dropping S-7 (so S-4..S-7 remain) should be S-8.
    let next = holt::records::item::new(
        p,
        "Wave idea".into(),
        holt::records::item::Kind::Idea,
        "owner".into(),
    )
    .unwrap();
    assert_eq!(next, "S-8");

    // Simulate legacy parked/dropped ideas S-4..S-8 and verify next wave restarts at S-4 (right after shipped S-3).
    for n in 4..=8 {
        write(
            p,
            &format!(".factory/items/S-{n}.md"),
            &format!("---\nid: S-{n}\ntitle: Old dropped {n}\nkind: idea\nstatus: parked\nreason: Dropped by owner\nimpact: M\neffort: S\ndepends_on: []\nsource: research/2026-12-20\nsteps: []\n---\nBody.\n"),
        );
    }
    let purged = holt::records::item::purge_dropped_ideas(p).unwrap();
    assert_eq!(purged.len(), 5);
    let after_drop = holt::records::item::new(
        p,
        "Fresh wave idea".into(),
        holt::records::item::Kind::Idea,
        "owner".into(),
    )
    .unwrap();
    assert_eq!(after_drop, "S-4");
}
