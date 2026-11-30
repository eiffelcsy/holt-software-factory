//! Real-daemon acceptance tests with a deterministic external worker, never a model call.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
struct Daemon {
    child: Child,
    home: PathBuf,
}
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn request(home: &Path, method: &str, p: Value) -> Value {
    let mut stream = UnixStream::connect(home.join("holt.sock")).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    writeln!(stream, "{}", json!({"id":1,"method":method,"params":p})).unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
fn api(home: &Path, method: &str, p: Value) -> Value {
    let v = request(home, method, p);
    assert_eq!(v["ok"], true, "{method}: {v}");
    v["result"].clone()
}
fn start(home: &Path) -> Daemon {
    std::fs::create_dir_all(home).unwrap();
    let log = std::fs::File::create(home.join("test.log")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_holt"))
        .args(["foreman", "run"])
        .env("HOLT_HOME", home)
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .unwrap();
    let mut daemon = Daemon {
        child,
        home: home.into(),
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !home.join("holt.sock").exists() {
        assert!(
            Instant::now() < deadline && daemon.child.try_wait().unwrap().is_none(),
            "daemon failed: {}",
            std::fs::read_to_string(home.join("test.log")).unwrap()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    daemon
}
fn repo(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    git(path, &["init", "-q", "-b", "main"]);
    std::fs::write(path.join("README.md"), "Trial\n").unwrap();
    git(path, &["add", "."]);
    git(
        path,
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
}
fn setup_worker(dir: &Path) -> PathBuf {
    let agent = dir.join("worker.sh");
    std::fs::write(&agent,"#!/bin/sh\ncat >/dev/null\nprintf 'built\\n' > result.txt\nbranch=$(git branch --show-current | tr / -)\ncat > .factory/work/\"$branch\".md <<'LOG'\n---\nitem: T-1\nstep: 1\nagent: fake\nupdated: 2099-01-01T00:00Z\n---\nDone: wrote result.txt\nNext: merge\nOpen: none\nLOG\ngit add .\ngit -c user.name=worker -c user.email=worker@local commit -qm 'Build result' >/dev/null\nprintf '%s\\n' '{\"t\":\"usage\",\"input\":12,\"output\":3,\"unit\":\"tokens\"}' '{\"t\":\"done\",\"ok\":true,\"summary\":\"Built result\"}'\n").unwrap();
    let fixture = dir.join("command.json");
    std::fs::write(
        &fixture,
        json!({"argv":["sh",agent],"env":{},"stdin":"test"}).to_string(),
    )
    .unwrap();
    let adapter = dir.join("adapter");
    std::fs::write(&adapter,format!("#!/bin/sh\ncase \"$1\" in\ncommand) cat '{}' ;;\nparse) cat ;;\nstatus) printf '%s\\n' '{{\"installed\":true,\"signed_in\":true}}' ;;\nesac\n",fixture.display())).unwrap();
    std::fs::set_permissions(&adapter, std::fs::Permissions::from_mode(0o755)).unwrap();
    adapter
}
#[test]
fn daemon_builds_a_step_and_preserves_release_gate() {
    build_trial(false);
}
#[test]
fn irreversible_and_guarded_changes_wait_for_separate_owner_approvals() {
    build_trial(true);
}
fn build_trial(gated: bool) {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let project = d.path().join("trial");
    repo(&project);
    if gated {
        std::fs::create_dir_all(project.join(".factory")).unwrap();
        std::fs::write(project.join(".factory/config.yaml"),"checks: {quick: [], standard: [{extends: quick}]}\nrisk: {guarded: [result.txt]}\nirreversible: {paths: [result.txt]}\n").unwrap();
        std::fs::write(project.join("result.txt"), "before\n").unwrap();
        git(&project, &["add", "."]);
        git(
            &project,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "governed fixture",
            ],
        );
    }
    let daemon = start(&home);
    let config = json!({"agents":{"fake":{"adapter":setup_worker(d.path()),"accounts":["test"]}},"accounts":{"test":{"windows":["5h"],"guess":{"5h":2000000}}},"limits":{"max_parallel_runs":1}});
    api(&home, "write_machine_config", config);
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    assert_eq!(
        request(&home, "resume", json!({"project":"trial"}))["ok"],
        false
    );
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Build result","kind":"plan"}),
    );
    let text="---\nid: T-1\ntitle: Build result\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [result.txt exists]\nsteps:\n  - { n: 1, title: Write result, effort: S, status: planned }\n---\nCreate result.txt.\n";
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
    api(&home, "resume", json!({"project":"trial"}));
    if gated {
        for kind in ["irreversible", "review"] {
            let deadline = Instant::now() + Duration::from_secs(15);
            let question = loop {
                let needs = api(&home, "needs_you", json!({}));
                if let Some(n) = needs.as_array().unwrap().iter().find(|n| n["kind"] == kind) {
                    break n.clone();
                }
                assert!(
                    Instant::now() < deadline,
                    "missing {kind}: {}",
                    api(&home, "runs", json!({}))
                );
                std::thread::sleep(Duration::from_millis(30));
            };
            assert_eq!(
                std::fs::read_to_string(project.join("result.txt")).unwrap(),
                "before\n"
            );
            api(
                &home,
                "answer",
                json!({"id":question["id"],"answer":"approve"}),
            );
        }
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let runs = api(&home, "runs", json!({}));
        if runs
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["status"] == "merged"))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "runs: {runs}; log: {}",
            std::fs::read_to_string(home.join("test.log")).unwrap()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        std::fs::read_to_string(project.join("result.txt")).unwrap(),
        "built\n"
    );
    assert_eq!(
        api(&home, "item", json!({"project":"trial","id":"T-1"}))["record"]["status"],
        "built"
    );
    assert_eq!(api(&home, "usage", json!({}))[0]["units"], 15.);
    assert!(api(&home, "needs_you", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["kind"] == "release"));
    assert!(api(&home, "digest", json!({}))
        .as_str()
        .unwrap()
        .contains("Merged steps: 1"));
    drop(daemon);
}
#[test]
fn singleton_and_invalid_config_do_not_disrupt_the_daemon() {
    let d = tempfile::tempdir().unwrap();
    let daemon = start(d.path());
    let second = Command::new(env!("CARGO_BIN_EXE_holt"))
        .args(["foreman", "run"])
        .env("HOLT_HOME", &daemon.home)
        .output()
        .unwrap();
    assert!(!second.status.success());
    assert_eq!(
        request(
            &daemon.home,
            "write_machine_config",
            json!({"limits":{"max_parallel_runs":0}})
        )["ok"],
        false
    );
    assert_eq!(api(&daemon.home, "status", json!({}))["running"], true);
    assert!(!daemon.home.join("config.yaml").exists());
}
