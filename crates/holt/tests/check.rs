//! End to end: `holt check` on a throwaway git repo.

use std::path::Path;
use std::process::{Command, Output};

fn holt(repo: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_holt"))
        .args(args)
        .current_dir(repo)
        .env(
            "HOLT_HOME",
            repo.with_file_name(format!(
                "{}-home",
                repo.file_name().unwrap().to_string_lossy()
            )),
        )
        .output()
        .unwrap()
}

fn sh(repo: &Path, cmd: &str) {
    assert!(
        Command::new("sh")
            .args(["-c", cmd])
            .current_dir(repo)
            .status()
            .unwrap()
            .success(),
        "{cmd}"
    );
}

fn repo() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join(".factory")).unwrap();
    std::fs::write(
        d.path().join(".factory/config.yaml"),
        r#"
base: main
checks:
  default: quick
  quick: [{ name: fine, run: "true" }, { name: fixed, run: "test -f fixed" }]
  full: [{ extends: quick }, { name: more, run: "true" }]
risk: { guarded: ["src/safe/**"], low: ["**/*.md"] }
routes: [{ when: ["src/**"], say: "Run the eval." }]
"#,
    )
    .unwrap();
    sh(
        d.path(),
        "git init -q -b main && git add -A && git -c user.name=t -c user.email=t@t commit -qm init",
    );
    d
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn a_level_runs_every_command_then_routes() {
    let d = repo();
    sh(
        d.path(),
        "mkdir -p src/safe && touch src/safe/a.rs README.md",
    );
    let o = holt(d.path(), &["check", "full"]);
    assert_eq!(o.status.code(), Some(1));
    let t = text(&o);
    assert!(
        t.contains("✓ fine") && t.contains("✗ fixed") && t.contains("✓ more"),
        "{t}"
    );
    assert!(
        t.contains("• Run the eval.") && t.contains("1 failed: fixed"),
        "{t}"
    );
    assert_eq!(holt(d.path(), &["check", "nope"]).status.code(), Some(2));

    let o = holt(d.path(), &["check", "risk", "--json"]);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        r#"{"class":"guarded","files":["src/safe/a.rs"],"changed":2}"#
    );
    let o = holt(d.path(), &["check", "--routes"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
}

#[test]
fn stop_mode_lets_an_agent_go_on_the_second_identical_red() {
    let d = repo();
    assert_eq!(
        holt(d.path(), &["check", "--stop"]).status.code(),
        Some(0),
        "nothing changed"
    );
    sh(d.path(), "touch work");
    let o = holt(d.path(), &["check", "--stop"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        text(&o).contains("isn't done yet") && text(&o).contains("✗ fixed"),
        "{}",
        text(&o)
    );
    assert_eq!(
        holt(d.path(), &["check", "--stop"]).status.code(),
        Some(0),
        "same red twice"
    );
    sh(d.path(), "echo more > work2");
    assert_eq!(
        holt(d.path(), &["check", "--stop"]).status.code(),
        Some(2),
        "a new change is checked again"
    );
    sh(d.path(), "touch fixed");
    assert_eq!(holt(d.path(), &["check", "--stop"]).status.code(), Some(0));
}
