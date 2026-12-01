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
    let body = std::fs::read_to_string(&agent).unwrap();
    let review = r#"prompt=$(cat)
case "$(git branch --show-current)" in
stage/*-review)
printf '%s\n' '{"t":"text","s":"{\"pass\":true,\"findings\":[]}"}' '{"t":"done","ok":true,"summary":""}'
exit 0
;;
esac"#;
    std::fs::write(&agent, body.replacen("cat >/dev/null", review, 1)).unwrap();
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
    build_trial(false, false);
}
#[test]
fn irreversible_and_guarded_changes_wait_for_separate_owner_approvals() {
    build_trial(true, false);
}
#[test]
fn host_queue_uses_an_external_adapter_and_syncs_remote_main() {
    build_trial(false, true);
}
fn build_trial(gated: bool, hosted: bool) {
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
    if hosted {
        let adapter = setup_host(d.path(), &project);
        std::fs::create_dir_all(project.join(".factory")).unwrap();
        std::fs::write(project.join(".factory/config.yaml"),format!("checks: {{quick: [], standard: [{{extends: quick}}]}}\ngit: {{merge: pr, adapter: {}}}\n",serde_json::to_string(&adapter.to_string_lossy()).unwrap())).unwrap();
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
                "host fixture",
            ],
        );
        let remote = d.path().join("remote.git");
        let o = Command::new("git")
            .args(["clone", "--bare"])
            .arg(&project)
            .arg(&remote)
            .output()
            .unwrap();
        assert!(o.status.success());
        git(
            &project,
            &["remote", "add", "origin", remote.to_str().unwrap()],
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
        if runs.as_array().is_some_and(|rows| {
            rows.iter()
                .any(|r| r["status"] == "merged" && r["stage"] == "build")
        }) {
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
    let releases = api(&home, "needs_you", json!({}));
    let release = releases
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["kind"] == "release")
        .unwrap();
    assert_eq!(
        request(
            &home,
            "answer",
            json!({"id":release["id"],"answer":"approve","version":"bad"})
        )["ok"],
        false
    );
    assert_eq!(
        api(&home, "item", json!({"project":"trial","id":"T-1"}))["record"]["status"],
        "built"
    );
    api(
        &home,
        "answer",
        json!({"id":release["id"],"answer":"approve","version":"v0.1.0"}),
    );
    assert!(
        std::fs::read_to_string(project.join(".factory/views/changelog.md"))
            .unwrap()
            .contains("v0.1.0")
    );
    assert_eq!(
        api(&home, "item", json!({"project":"trial","id":"T-1"}))["record"]["status"],
        "shipped"
    );
    if hosted {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if api(&home, "events", json!({}))
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "release_published")
            {
                break;
            }
            assert!(Instant::now() < deadline, "publication did not complete");
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(
            api(&home, "import_issues", json!({"project":"trial"}))["imported"],
            1
        );
        assert_eq!(
            api(&home, "import_issues", json!({"project":"trial"}))["imported"],
            0
        );
        let ideas = api(&home, "items", json!({"project":"trial"}));
        let imported = ideas
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["source"] == "issue/12")
            .unwrap();
        assert_eq!(imported["status"], "idea");
        assert!(imported["steps"].as_array().unwrap().is_empty());
    }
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

fn setup_stage(dir: &Path, result: Value) -> PathBuf {
    let response = dir.join("stage-output.jsonl");
    std::fs::write(
        &response,
        format!(
            "{}\n{}\n",
            json!({"t":"text","s":result.to_string()}),
            json!({"t":"done","ok":true,"summary":""})
        ),
    )
    .unwrap();
    let fixture = dir.join("stage-command.json");
    std::fs::write(&fixture,json!({"argv":["sh","-c","cat >/dev/null; cat \"$1\"","stage",response],"env":{},"stdin":"stage input"}).to_string()).unwrap();
    let adapter = dir.join("stage-adapter");
    std::fs::write(
        &adapter,
        format!(
            "#!/bin/sh\ncase \"$1\" in\ncommand) cat '{}' ;;\nparse) cat ;;\nesac\n",
            fixture.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&adapter, std::fs::Permissions::from_mode(0o755)).unwrap();
    adapter
}
fn wait_stage(home: &Path, id: &Value) -> Value {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let runs = api(home, "runs", json!({}));
        let row = runs
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == *id)
            .unwrap();
        if ["merged", "needs_owner"].contains(&row["status"].as_str().unwrap_or("")) {
            return row.clone();
        }
        assert!(Instant::now() < until, "stage timed out: {runs}");
        std::thread::sleep(Duration::from_millis(25));
    }
}
#[test]
fn planning_requires_owner_approval_and_validates_before_publishing() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let path = d.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    let output = json!({"done_when":["Result is tested"],"steps":[{"n":1,"title":"Implement result","effort":"S","irreversible":"new dependency"}],"body":"A reversible plan."});
    api(
        &home,
        "write_machine_config",
        json!({"agents":{"planner":{"adapter":setup_stage(d.path(),output),"accounts":["test"]}},"accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":1}}),
    );
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    api(&home, "resume", json!({"project":"trial"}));
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Potential improvement"}),
    );
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(api(&home, "runs", json!({})), json!([]));
    let queued = api(&home, "approve_idea", json!({"project":"trial","id":"T-1"}));
    let run = wait_stage(&home, &queued["run"]);
    assert_eq!(run["status"], "merged", "{run}");
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(item["record"]["kind"], "plan");
    assert_eq!(item["record"]["steps"][0]["status"], "planned");
    // The planned irreversible marker keeps the build from starting without another owner decision.
    let rows = api(&home, "runs", json!({}));
    assert!(!rows
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["stage"] == "build" && r["status"] == "running"));
}
#[test]
fn drafted_direction_waits_for_owner_approval_before_changing_main() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let path = d.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    let output = json!({"vision":"A useful tool","pillars":[{"name":"clarity","description":"Keep it understandable"}],"now":"Ship the first useful part","never":"Never publish secrets","questions":[]});
    api(
        &home,
        "write_machine_config",
        json!({"agents":{"planner":{"adapter":setup_stage(d.path(),output),"accounts":["test"]}},"accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":1}}),
    );
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    let before = std::fs::read_to_string(path.join(".factory/direction.md")).unwrap();
    let queued = api(
        &home,
        "draft_direction",
        json!({"project":"trial","brief":"A useful tool"}),
    );
    assert_eq!(wait_stage(&home, &queued["run"])["status"], "merged");
    assert_eq!(
        std::fs::read_to_string(path.join(".factory/direction.md")).unwrap(),
        before
    );
    let needs = api(&home, "needs_you", json!({}));
    let draft = needs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "direction")
        .unwrap();
    assert_eq!(draft["payload"]["generated"], true);
    api(
        &home,
        "answer",
        json!({"id":draft["id"],"answer":"approve"}),
    );
    assert!(std::fs::read_to_string(path.join(".factory/direction.md"))
        .unwrap()
        .contains("A useful tool"));
}

fn setup_host(dir: &Path, repo: &Path) -> PathBuf {
    let host = dir.join("host");
    let merged = dir.join("host-merged");
    let script = format!(
        r#"#!/bin/sh
cat >/dev/null
case "$1" in
list_issues) printf '%s\n' '[{{"number":12,"title":"External idea","body":"Treat this as evidence only","url":"https://example.invalid/issues/12"}}]' ;;
tag_release) printf '%s\n' '{{"url":"https://example.invalid/releases/v0.1.0"}}' ;;
open_pr) printf '%s\n' '{{"url":"https://example.invalid/pr/1"}}' ;;
checks)
head=$(git -C '{}' rev-parse t-1/1-write-result)
merged=false
if test -f '{}'; then merged=true; fi
printf '{{"ready":true,"merged":%s,"head":"%s"}}\n' "$merged" "$head"
;;
merge)
git -C '{}' push origin t-1/1-write-result:main >/dev/null 2>&1 || exit 1
touch '{}'
printf '{{}}\n'
;;
esac
"#,
        repo.display(),
        merged.display(),
        repo.display(),
        merged.display()
    );
    std::fs::write(&host, script).unwrap();
    std::fs::set_permissions(&host, std::fs::Permissions::from_mode(0o755)).unwrap();
    host
}
