//! Real-daemon acceptance tests with a deterministic external worker, never a model call.
#![cfg(unix)] // Shell worker fixtures and Unix sockets; native IPC is tested in holt-platform.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
fn git(repo: &Path, args: &[&str]) {
    // The daemon commits and polls the same repo, so it may briefly hold the index.
    let mut wait = Duration::from_millis(20);
    for attempt in 0..20 {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .unwrap();
        if out.status.success() {
            return;
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(attempt < 19 && stderr.contains("index.lock"), "{stderr}");
        std::thread::sleep(wait);
        wait = (wait * 2).min(Duration::from_millis(200));
    }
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
fn api(home: &Path, method: &str, mut p: Value) -> Value {
    // These trials drive the automatic factory, which needs api billing and full autonomy (SPEC §7.9).
    if method == "write_machine_config" && p.get("autonomy").is_none() {
        p["autonomy"] = json!("full");
        for account in p["accounts"]
            .as_object_mut()
            .into_iter()
            .flat_map(|a| a.values_mut())
        {
            if account.get("billing").is_none() {
                account["billing"] = json!("api");
            }
        }
    }
    let project = p["project"].clone();
    let v = request(home, method, p);
    assert_eq!(v["ok"], true, "{method}: {v}");
    // Start answers before its checks finish; these trials continue once the project runs.
    if method == "resume" {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let projects = request(home, "projects", json!({}))["result"].clone();
            let waiting = projects
                .as_array()
                .unwrap()
                .iter()
                .any(|r| (project.is_null() || r["name"] == project) && r["paused"] == true);
            if !waiting {
                break;
            }
            let events = request(home, "events", json!({}))["result"].clone();
            assert!(
                Instant::now() < deadline
                    && !events
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|e| e["kind"] == "start_refused"),
                "start did not complete: {events}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }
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
fn command_adapter(dir: &Path, name: &str, agent: &Path, env: Value) -> PathBuf {
    let fixture = dir.join(format!("{name}-command.json"));
    std::fs::write(
        &fixture,
        json!({"argv":["sh",agent],"env":env,"stdin":"test"}).to_string(),
    )
    .unwrap();
    let adapter = dir.join(format!("{name}-adapter"));
    std::fs::write(&adapter,format!("#!/bin/sh\ncase \"$1\" in\ncommand) cat '{}' ;;\nparse) cat ;;\nstatus) printf '%s\\n' '{{\"installed\":true,\"signed_in\":true}}' ;;\nesac\n",fixture.display())).unwrap();
    std::fs::set_permissions(&adapter, std::fs::Permissions::from_mode(0o755)).unwrap();
    adapter
}
fn setup_worker(dir: &Path) -> PathBuf {
    let agent = dir.join("worker.sh");
    std::fs::write(
        &agent,
        r#"#!/bin/sh
cat >/dev/null
printf 'built\n' > result.txt
full=$(git branch --show-current)
item=$(printf '%s' "$full" | cut -d/ -f1 | tr '[:lower:]' '[:upper:]')
rest=${full#*/}
step=${rest%%-*}
branch=$(printf '%s' "$full" | tr / -)
cat > .factory/work/"$branch".md <<LOG
---
item: $item
step: $step
agent: fake
updated: 2099-01-01T00:00Z
---
Done: wrote result.txt
Next: merge
Open: none
LOG
git add .
git -c user.name=worker -c user.email=worker@local commit -qm 'Build result' >/dev/null
printf '%s\n' '{"t":"usage","input":12,"output":3,"unit":"tokens"}' '{"t":"done","ok":true,"summary":"Built result"}'
"#,
    )
    .unwrap();
    let body = std::fs::read_to_string(&agent).unwrap();
    let review = r#"prompt=$(cat)
case "$(git branch --show-current)" in
stage/*-review)
printf '%s\n' '{"t":"text","s":"{\"pass\":true,\"findings\":[]}"}' '{"t":"done","ok":true,"summary":""}'
exit 0
;;
esac"#;
    std::fs::write(&agent, body.replacen("cat >/dev/null", review, 1)).unwrap();
    command_adapter(dir, "worker", &agent, json!({}))
}
fn setup_limited_worker(dir: &Path) -> PathBuf {
    let agent = dir.join("limited-worker.sh");
    std::fs::write(
        &agent,
        r#"#!/bin/sh
cat >/dev/null
printf 'partial\n' > partial.txt
branch=$(git branch --show-current | tr / -)
cat > .factory/work/"$branch".md <<'LOG'
---
item: T-1
step: 1
agent: limited
updated: 2099-01-01T00:00Z
---
Done: saved partial.txt
Next: finish result.txt
Open: none
LOG
git add .
git -c user.name=worker -c user.email=worker@local commit -qm 'Save partial work' >/dev/null
printf '%s\n' '{"t":"limit","reset_at":null,"reset_after_seconds":3600}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    command_adapter(dir, "limited", &agent, json!({}))
}
fn setup_continuing_worker(dir: &Path) -> PathBuf {
    let agent = dir.join("continuing-worker.sh");
    std::fs::write(&agent,r#"#!/bin/sh
cat >/dev/null
branch=$(git branch --show-current)
case "$branch" in
stage/*-review)
    printf '%s\n' '{"t":"text","s":"{\"pass\":true,\"findings\":[]}"}' '{"t":"done","ok":true,"summary":""}'
    exit 0
    ;;
esac
test "$(cat partial.txt)" = partial || exit 12
test -n "$(find .factory/work -type f -exec grep -l 'Next: finish result.txt' {} \;)" || exit 13
printf 'resumed\n' > result.txt
log=$(printf '%s' "$branch" | tr / -)
cat > .factory/work/"$log".md <<'LOG'
---
item: T-1
step: 1
agent: continuing
updated: 2099-01-01T00:00Z
---
Done: preserved partial.txt and wrote result.txt
Next: merge
Open: none
LOG
git add .
git -c user.name=worker -c user.email=worker@local commit -qm 'Finish saved work' >/dev/null
printf '%s\n' '{"t":"usage","input":10,"output":2,"unit":"tokens"}' '{"t":"done","ok":true,"summary":"Resumed and finished"}'
"#).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    command_adapter(dir, "continuing", &agent, json!({}))
}
fn setup_slow_worker(dir: &Path) -> PathBuf {
    let agent = dir.join("slow-worker.sh");
    std::fs::write(
        &agent,
        r#"#!/bin/sh
cat >/dev/null
branch=$(git branch --show-current)
case "$branch" in
stage/*-review)
printf '%s\n' '{"t":"text","s":"{\"pass\":true,\"findings\":[]}"}' '{"t":"done","ok":true,"summary":""}'
exit 0
;;
esac
item=$(printf '%s' "${branch%%/*}" | tr '[:lower:]' '[:upper:]')
if test "$item" = T-1 && test ! -f "$SLOW_MARKER"; then
: > "$SLOW_MARKER"
sleep 60
exit 0
fi
printf 'built\n' > result-"$item".txt
log=$(printf '%s' "$branch" | tr / -)
printf -- '---\nitem: %s\nstep: 1\nagent: slow\nupdated: 2099-01-01T00:00Z\n---\nDone: wrote result run-%s\nNext: merge\nOpen: none\n' "$item" "$$" > .factory/work/"$log".md
git add .
git -c user.name=worker -c user.email=worker@local commit -qm 'Build result' >/dev/null
printf '%s\n' '{"t":"usage","input":12,"output":3,"unit":"tokens"}' '{"t":"done","ok":true,"summary":"Built result"}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    command_adapter(
        dir,
        "slow",
        &agent,
        json!({"SLOW_MARKER": dir.join("slow-marker")}),
    )
}
fn wait_run(home: &Path, pick: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        let runs = api(home, "runs", json!({}));
        if let Some(row) = runs.as_array().unwrap().iter().find(|r| pick(r)) {
            return row.clone();
        }
        assert!(Instant::now() < until, "{runs}");
        std::thread::sleep(Duration::from_millis(25));
    }
}
fn setup_redirect_worker(dir: &Path) -> PathBuf {
    let prompts = dir.join("redirect-prompts");
    std::fs::create_dir_all(&prompts).unwrap();
    let started = dir.join("redirect-started");
    let agent = dir.join("redirect-worker.sh");
    std::fs::write(
        &agent,
        format!(
            r#"#!/bin/sh
cat >/dev/null
prompt=$(cat "$(git rev-parse --absolute-git-dir)/holt-prompt.txt")
branch=$(git branch --show-current)
log=$(printf '%s' "$branch" | tr / -)
case "$branch" in
stage/*-review)
    printf '%s\n' '{{"t":"text","s":"{{\"pass\":true,\"findings\":[]}}"}}' '{{"t":"done","ok":true,"summary":""}}'
    exit 0
    ;;
esac
printf '%s' "$prompt" > "{prompts}/$log.txt"
if test ! -f "{started}"; then
    cat > .factory/work/"$log".md <<'LOG'
---
item: T-1
step: 1
agent: redirect
updated: 2099-01-01T00:00Z
---
Done: started
Next: wait for redirect
Open: none
LOG
    git add .
    git -c user.name=worker -c user.email=worker@local commit -qm 'Start redirected build' >/dev/null
    touch "{started}"
    while true; do sleep 1; done
fi
printf 'redirected\n' > result.txt
owner=$(grep '^Owner: ' .factory/work/"$log".md || true)
cat > .factory/work/"$log".md <<'LOG'
---
item: T-1
step: 1
agent: redirect
updated: 2099-01-01T00:00Z
---
Done: wrote result.txt after redirect
Next: merge
Open: none
LOG
if test -n "$owner"; then printf '%s\n' "$owner" >> .factory/work/"$log".md; fi
git add .
git -c user.name=worker -c user.email=worker@local commit -qm 'Finish redirected build' >/dev/null
printf '%s\n' '{{"t":"usage","input":12,"output":3,"unit":"tokens"}}' '{{"t":"done","ok":true,"summary":"Redirected build"}}'
"#,
            prompts = prompts.display(),
            started = started.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let fixture = dir.join("redirect-command.json");
    std::fs::write(
        &fixture,
        json!({"argv":["sh",agent],"env":{},"stdin":"test"}).to_string(),
    )
    .unwrap();
    let adapter = dir.join("redirect-adapter");
    std::fs::write(&adapter,format!("#!/bin/sh\ncase \"$1\" in\ncommand) cat '{}' ;;\nparse) cat ;;\nstatus) printf '%s\\n' '{{\"installed\":true,\"signed_in\":true}}' ;;\nesac\n",fixture.display())).unwrap();
    std::fs::set_permissions(&adapter, std::fs::Permissions::from_mode(0o755)).unwrap();
    adapter
}
#[test]
fn redirect_stops_a_running_build_and_requeues_it_with_the_owner_note() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    std::fs::create_dir_all(project.join(".factory")).unwrap();
    std::fs::write(
        project.join(".factory/config.yaml"),
        "checks: {quick: [], standard: [{extends: quick}]}\nroute: {build: [redirect]}\n",
    )
    .unwrap();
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
            "Redirect fixture",
        ],
    );
    let _daemon = start(&home);
    api(
        &home,
        "write_machine_config",
        json!({
            "agents": {"redirect": {"adapter": setup_redirect_worker(dir.path()), "accounts": ["redirect"]}},
            "accounts": {"redirect": {"windows": ["5h"], "guess": {"5h": 2000000}}},
            "limits": {"max_parallel_runs": 1, "verify_tries": 1}
        }),
    );
    api(
        &home,
        "add_project",
        json!({"path": project, "name": "trial"}),
    );
    let direction = api(&home, "needs_you", json!({}))[0]["id"].clone();
    api(
        &home,
        "answer",
        json!({"id": direction, "answer": "approve"}),
    );
    api(
        &home,
        "new_item",
        json!({"project": "trial", "title": "Redirect build", "kind": "plan"}),
    );
    let text = "---\nid: T-1\ntitle: Redirect build\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [result.txt exists]\nsteps:\n  - { n: 1, title: Write result, effort: S, status: planned }\n---\nBuild result.txt.\n";
    api(
        &home,
        "write_item",
        json!({"project": "trial", "id": "T-1", "text": text}),
    );
    api(&home, "resume", json!({"project": "trial"}));
    let marker = dir.path().join("redirect-started");
    let deadline = Instant::now() + Duration::from_secs(20);
    let running = loop {
        let rows = api(&home, "runs", json!({}));
        if let Some(row) = rows.as_array().unwrap().iter().find(|r| {
            r["stage"] == "build"
                && r["status"] == "running"
                && r["pid"].as_u64().is_some()
                && marker.exists()
        }) {
            break row.clone();
        }
        assert!(Instant::now() < deadline, "build did not start: {rows}");
        std::thread::sleep(Duration::from_millis(25));
    };
    let id = running["id"].clone();
    let branch = running["branch"].as_str().unwrap().to_string();
    assert_eq!(api(&home, "projects", json!({}))[0]["paused"], false);

    assert_eq!(
        request(&home, "stop_run", json!({"id": id, "note": "   "}))["ok"],
        false
    );
    assert_eq!(
        api(&home, "runs", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap()["status"],
        "running"
    );

    let note = "Keep the helper small";
    api(&home, "stop_run", json!({"id": id, "note": note}));
    let deadline = Instant::now() + Duration::from_secs(20);
    let finished = loop {
        let rows = api(&home, "runs", json!({}));
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap();
        if ["merged", "needs_owner"].contains(&row["status"].as_str().unwrap_or("")) {
            break row.clone();
        }
        assert!(Instant::now() < deadline, "redirect timed out: {rows}");
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(finished["status"], "merged", "{finished}");
    assert_eq!(finished["branch"], branch);
    assert_eq!(finished["owner_started"], true, "{finished}");
    assert_eq!(api(&home, "projects", json!({}))[0]["paused"], false);

    let log_branch = branch.replace('/', "-");
    let worklog = holt::git::git(
        &project,
        &["show", &format!("{branch}:.factory/work/{log_branch}.md")],
    )
    .unwrap();
    assert!(worklog.contains(&format!("Owner: {note}")), "{worklog}");
    let prompt = std::fs::read_to_string(
        dir.path()
            .join("redirect-prompts")
            .join(format!("{log_branch}.txt")),
    )
    .unwrap();
    assert!(prompt.contains(&format!("Retry note: {note}")), "{prompt}");
}
#[test]
fn redirect_is_refused_until_a_worker_process_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let _daemon = start(&home);
    api(&home, "runs", json!({}));
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute(
        "INSERT INTO run(project,item,step,stage,status) VALUES('trial','T-1',1,'build','starting')",
        [],
    )
    .unwrap();
    let id = db.last_insert_rowid();
    let response = request(
        &home,
        "stop_run",
        json!({"id": id, "note": "do it differently"}),
    );
    assert_eq!(response["ok"], false, "{response}");
    let status: String = db
        .query_row("SELECT status FROM run WHERE id=?1", [id], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "starting");
}
#[test]
fn daemon_builds_a_step_and_preserves_release_gate() {
    build_trial(false, false, false);
}
#[test]
fn model_switch_persists_without_changing_accounts_or_dispatching_disabled_work() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    let mut daemon = start(&home);
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    let config = json!({
        "agents":{"worker":{"adapter":setup_worker(dir.path()),"accounts":["personal"],"enabled":false}},
        "accounts":{"personal":{"reserve":0.7,"windows":["5h"],"guess":{"5h":2000000}}},
        "limits":{"max_parallel_runs":1}
    });
    api(&home, "write_machine_config", config);
    let original = api(&home, "machine_config", json!({}));
    let question = api(&home, "needs_you", json!({}))[0]["id"].clone();
    api(&home, "answer", json!({"id":question,"answer":"approve"}));
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Switch test","kind":"plan"}),
    );
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":"---\nid: T-1\ntitle: Switch test\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [result.txt exists]\nsteps:\n  - {n: 1, title: Write result, effort: S, status: planned}\n---\nCreate result.txt.\n"}),
    );
    api(&home, "resume", json!({"project":"trial"}));
    let until = Instant::now() + Duration::from_secs(10);
    let queued = loop {
        let runs = api(&home, "runs", json!({}));
        if let Some(row) = runs.as_array().unwrap().iter().find(|r| {
            r["status"] == "queued"
                && r["summary"]
                    .as_str()
                    .is_some_and(|s| s.contains("Model worker is disabled"))
        }) {
            break row.clone();
        }
        assert!(Instant::now() < until, "{runs}");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(queued["agent"], Value::Null);
    assert!(!project.join("result.txt").exists());
    let snapshot = api(&home, "ui_snapshot", json!({"project":"trial"}));
    assert_eq!(snapshot["run_details"][0]["eligible_accounts"], json!([]));
    daemon.child.kill().unwrap();
    daemon.child.wait().unwrap();
    std::fs::remove_file(home.join("holt.sock")).unwrap();
    let _restarted = start(&home);
    let persisted = api(&home, "machine_config", json!({}));
    assert_eq!(persisted, original);
    let enabled = api(
        &home,
        "set_agent_enabled",
        json!({"name":"worker","enabled":true}),
    );
    assert_eq!(enabled["agents"]["worker"]["enabled"], true);
    assert_eq!(enabled["accounts"], original["accounts"]);
    assert_eq!(
        enabled["agents"]["worker"]["adapter"],
        original["agents"]["worker"]["adapter"]
    );
    let finished = wait_stage(&home, &queued["id"]);
    assert_eq!(finished["status"], "merged", "{finished}");
    assert_eq!(finished["agent"], "worker");
    let disabled = api(
        &home,
        "set_agent_enabled",
        json!({"name":"worker","enabled":false}),
    );
    assert_eq!(disabled["accounts"], original["accounts"]);
    assert_eq!(disabled["agents"]["worker"]["enabled"], false);
    assert_eq!(
        request(
            &home,
            "set_agent_enabled",
            json!({"name":"unknown","enabled":false})
        )["ok"],
        false
    );
}
#[test]
fn account_profiles_can_be_added_renamed_linked_and_removed_without_active_work() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    api(
        &home,
        "write_machine_config",
        json!({
            "agents":{
                "first":{"adapter":setup_worker(dir.path()),"accounts":[]},
                "second":{"adapter":setup_worker(dir.path()),"accounts":[]}
            },
            "accounts":{},
            "limits":{"max_parallel_runs":1}
        }),
    );
    let added = api(
        &home,
        "add_account",
        json!({"id":"Work Plan","model":"first"}),
    );
    assert_eq!(added["agents"]["first"]["accounts"], json!(["work-plan"]));
    assert!(added["accounts"]["work-plan"].is_object());
    let renamed = api(
        &home,
        "rename_account",
        json!({"id":"work-plan","name":"Owner Plan"}),
    );
    assert_eq!(
        renamed["agents"]["first"]["accounts"],
        json!(["owner-plan"])
    );
    assert_eq!(renamed["accounts"]["work-plan"], Value::Null);
    let linked = api(
        &home,
        "link_account",
        json!({"id":"owner-plan","model":"second"}),
    );
    assert_eq!(
        linked["agents"]["second"]["accounts"],
        json!(["owner-plan"])
    );
    api(
        &home,
        "add_account",
        json!({"id":"fallback-account","model":"second"}),
    );
    let unlinked = api(
        &home,
        "unlink_account",
        json!({"id":"owner-plan","model":"second"}),
    );
    assert_eq!(
        unlinked["agents"]["second"]["accounts"],
        json!(["fallback-account"])
    );
    assert!(unlinked["accounts"]["owner-plan"].is_object());
    let removed = api(&home, "remove_account", json!({"id":"owner-plan"}));
    assert_eq!(removed["agents"]["first"]["accounts"], json!([]));
    assert_eq!(
        removed["agents"]["second"]["accounts"],
        json!(["fallback-account"])
    );
    assert_eq!(removed["accounts"]["owner-plan"], Value::Null);
    assert_eq!(
        request(
            &home,
            "add_account",
            json!({"id":"Bad Name!","model":"missing"})
        )["ok"],
        false
    );
}
#[test]
fn a_second_vendor_resumes_the_exact_step_worklog_after_a_limit() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    std::fs::create_dir_all(project.join(".factory")).unwrap();
    std::fs::write(
        project.join(".factory/config.yaml"),
        "checks: {quick: [], standard: [{extends: quick}]}\nroute: {build: [limited, continuing]}\n",
    )
    .unwrap();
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
            "cross-vendor fixture",
        ],
    );
    let _daemon = start(&home);
    api(
        &home,
        "write_machine_config",
        json!({
            "agents": {
                "limited": {"adapter": setup_limited_worker(dir.path()), "accounts": ["limited"]},
                "continuing": {"adapter": setup_continuing_worker(dir.path()), "accounts": ["continuing"]}
            },
            "accounts": {
                "limited": {"windows": ["5h"], "guess": {"5h": 2000000}},
                "continuing": {"windows": ["5h"], "guess": {"5h": 2000000}}
            },
            "limits": {"max_parallel_runs": 1, "verify_tries": 1}
        }),
    );
    api(
        &home,
        "add_project",
        json!({"path": project, "name": "trial"}),
    );
    let direction = api(&home, "needs_you", json!({}))[0]["id"].clone();
    api(
        &home,
        "answer",
        json!({"id": direction, "answer": "approve"}),
    );
    api(
        &home,
        "new_item",
        json!({"project": "trial", "title": "Resume across vendors", "kind": "plan"}),
    );
    let text = "---\nid: T-1\ntitle: Resume across vendors\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [result.txt exists]\nsteps:\n  - { n: 1, title: Finish saved work, effort: S, status: planned }\n---\nPreserve partial work and finish it.\n";
    api(
        &home,
        "write_item",
        json!({"project": "trial", "id": "T-1", "text": text}),
    );
    api(&home, "resume", json!({"project": "trial"}));
    let deadline = Instant::now() + Duration::from_secs(20);
    let merged = loop {
        let rows = api(&home, "runs", json!({}));
        let builds: Vec<_> = rows
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["stage"] == "build")
            .cloned()
            .collect();
        if builds.len() == 1 && builds[0]["status"] == "merged" {
            break builds[0].clone();
        }
        assert!(
            Instant::now() < deadline,
            "cross-vendor runs timed out: {rows}; log: {}",
            std::fs::read_to_string(home.join("test.log")).unwrap()
        );
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(merged["agent"], "continuing");
    assert_eq!(merged["branch"], "t-1/1-finish-saved-work");
    assert!(api(&home, "events", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .any(|event| event["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains("wait for account or next route"))));
    assert_eq!(
        std::fs::read_to_string(project.join("partial.txt")).unwrap(),
        "partial\n"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("result.txt")).unwrap(),
        "resumed\n"
    );
    let worklog = holt::git::git(
        &project,
        &[
            "show",
            "t-1/1-finish-saved-work:.factory/work/t-1-1-finish-saved-work.md",
        ],
    )
    .unwrap();
    assert!(worklog.contains("agent: continuing"));
    // One shared branch: A's saved work is an ancestor of B's finish, not a parallel copy.
    let log = holt::git::git(&project, &["log", "--format=%s", "t-1/1-finish-saved-work"]).unwrap();
    let position = |subject: &str| log.lines().position(|line| line == subject);
    assert!(
        matches!(
            (position("Save partial work"), position("Finish saved work")),
            (Some(saved), Some(finished)) if finished < saved
        ),
        "expected Save partial work before Finish saved work: {log}"
    );
    assert_eq!(
        api(&home, "item", json!({"project": "trial", "id": "T-1"}))["record"]["status"],
        "built"
    );
}
#[test]
fn stopping_a_run_holds_only_that_step() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    // Low-risk, no release: this trial tests stopping one step, so it should not also run a review
    // or hang on a release card while the stopped step is held.
    std::fs::create_dir_all(project.join(".factory")).unwrap();
    std::fs::write(
        project.join(".factory/config.yaml"),
        "checks: {quick: [], standard: [{extends: quick}]}\nrelease: false\nrisk: {low: ['**']}\n",
    )
    .unwrap();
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
            "Hold fixture",
        ],
    );
    let daemon = start(&home);
    let config = json!({
        "agents": {"slow": {"adapter": setup_slow_worker(dir.path()), "accounts": ["test"]}},
        "accounts": {"test": {"windows": ["5h"], "guess": {"5h": 2000000}}},
        "limits": {"max_parallel_runs": 1},
        "owner": {"sittings": ["09:00"], "tz": "UTC"}
    });
    api(&home, "write_machine_config", config);
    api(
        &home,
        "add_project",
        json!({"path": project, "name": "trial"}),
    );
    let direction = api(&home, "needs_you", json!({}))[0]["id"].clone();
    api(
        &home,
        "answer",
        json!({"id": direction, "answer": "approve"}),
    );
    api(
        &home,
        "new_item",
        json!({"project": "trial", "title": "First", "kind": "plan"}),
    );
    let text = "---\nid: T-1\ntitle: First\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [result exists]\nsteps:\n  - { n: 1, title: Write first, effort: S, status: planned }\n---\nFirst.\n";
    api(
        &home,
        "write_item",
        json!({"project": "trial", "id": "T-1", "text": text}),
    );
    api(&home, "resume", json!({"project": "trial"}));
    let first = wait_run(&home, |r| r["item"] == "T-1" && r["pid"].is_u64());
    let first_id = first["id"].clone();
    let marker = dir.path().join("slow-marker");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !marker.exists() {
        assert!(Instant::now() < deadline, "{first}");
        std::thread::sleep(Duration::from_millis(25));
    }
    // The second step is ready while the first still holds the only worker slot, so stopping the
    // first is what lets it dispatch; creating it after the first starts also keeps the scheduler
    // from inspecting the checkout while the first run is committing its start.
    api(
        &home,
        "new_item",
        json!({"project": "trial", "title": "Second", "kind": "plan"}),
    );
    let text = "---\nid: T-2\ntitle: Second\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [result exists]\nsteps:\n  - { n: 1, title: Write second, effort: S, status: planned }\n---\nSecond.\n";
    api(
        &home,
        "write_item",
        json!({"project": "trial", "id": "T-2", "text": text}),
    );
    let pid = first["pid"].as_u64().unwrap() as u32;
    assert!(holt::foreman::recovery::alive(pid));
    api(&home, "stop_run", json!({"id": first_id}));
    let status = api(&home, "status", json!({}));
    assert_eq!(status["projects"][0]["paused"], false);
    let second = wait_run(&home, |r| {
        r["item"] == "T-2" && r["branch"] == "t-2/1-write-second" && r["status"] == "merged"
    });
    assert_eq!(second["branch"], "t-2/1-write-second");
    let stopped = wait_run(&home, |r| r["id"] == first_id);
    assert_eq!(stopped["status"], "needs_owner");
    let needs = api(&home, "needs_you", json!({}));
    let failed = needs
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["kind"] == "failed" && q["payload"]["run"] == first_id)
        .expect("stopped run raises a failed need")
        .clone();
    assert_eq!(failed["payload"]["stopped"], true);
    drop(daemon);
    std::fs::remove_file(home.join("holt.sock")).unwrap();
    let _restarted = start(&home);
    let held = wait_run(&home, |r| r["id"] == first_id);
    assert_eq!(held["status"], "needs_owner");
    api(
        &home,
        "answer",
        json!({"id": failed["id"], "answer": "retry"}),
    );
    let merged = wait_run(&home, |r| r["id"] == first_id && r["status"] == "merged");
    assert_eq!(merged["branch"], first["branch"]);
    assert_eq!(merged["tries"], 0);
    assert_eq!(merged["owner_started"], true);
    assert_eq!(
        std::fs::read_to_string(project.join("result-T-1.txt")).unwrap(),
        "built\n"
    );
}
#[test]
fn irreversible_and_guarded_changes_wait_for_separate_owner_approvals() {
    build_trial(true, false, false);
}
#[test]
fn parking_an_irreversible_change_cancels_its_build() {
    build_trial(true, false, true);
}
#[test]
fn host_queue_uses_an_external_adapter_and_syncs_remote_main() {
    build_trial(false, true, false);
}
fn build_trial(gated: bool, hosted: bool, park: bool) {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let project = d.path().join("trial");
    repo(&project);
    if !gated && !hosted {
        // `holt init` asks no release question in new projects; this trial exercises the release gate.
        std::fs::create_dir_all(project.join(".factory")).unwrap();
        std::fs::write(
            project.join(".factory/config.yaml"),
            "checks: {quick: [], standard: [{extends: quick}]}\nrelease: true\n",
        )
        .unwrap();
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
                "release fixture",
            ],
        );
    }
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
            if park {
                assert_eq!(
                    request(
                        &home,
                        "answer",
                        json!({"id":question["id"],"answer":"park"})
                    )["ok"],
                    false,
                    "parking needs a reason"
                );
                api(
                    &home,
                    "answer",
                    json!({"id":question["id"],"answer":"park","note":"not now"}),
                );
                let runs = api(&home, "runs", json!({}));
                assert!(
                    runs.as_array()
                        .unwrap()
                        .iter()
                        .any(|r| r["stage"] == "build" && r["status"] == "cancelled"),
                    "{runs}"
                );
                let item = std::fs::read_dir(project.join(".factory/items"))
                    .unwrap()
                    .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
                    .find(|t| t.contains("id: T-1"))
                    .unwrap();
                assert!(item.contains("status: parked"), "{item}");
                assert_eq!(
                    std::fs::read_to_string(project.join("result.txt")).unwrap(),
                    "before\n"
                );
                return;
            }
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
    assert_eq!(
        api(&home, "usage", json!({}))[0]["units"],
        // The hosted trial's first CI fails, so its step is built and reviewed twice.
        if hosted { 30. } else { 15. },
        "runs: {}; events: {}",
        api(&home, "runs", json!({})),
        api(&home, "ui_snapshot", json!({"project":"trial"}))["events"]
    );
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
        assert!(!d.path().join("host-ci-fails-once").exists());
        assert!(api(&home, "events", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["detail"]
                .as_str()
                .is_some_and(|s| s.starts_with("CI failed"))));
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
fn diagnosis_config(dir: &Path, diagnosis: Value) -> Value {
    json!({
        "agents": {
            "worker": {"adapter": setup_worker(dir), "accounts": ["test"], "stages": ["build", "review"]},
            "diagnoser": {"adapter": stage_adapter(&dir.join("diagnose"), diagnosis), "accounts": ["test"], "stages": ["diagnose"]}
        },
        "accounts": {"test": {"windows": ["5h"], "guess": {"5h": 2000000}}},
        "limits": {"max_parallel_runs": 1, "verify_tries": 1}
    })
}
fn inject_failed_run(home: &Path, branch: &str) -> (i64, i64) {
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute(
        "INSERT INTO run(project,item,step,stage,status,branch,agent) VALUES('trial','T-1',1,'build','needs_owner',?1,'worker')",
        [branch],
    )
    .unwrap();
    let run = db.last_insert_rowid();
    db.execute(
        "INSERT INTO needs_you(project,kind,item,step,payload,created,shown_at) VALUES('trial','failed','T-1',1,?1,?2,?2)",
        rusqlite::params![
            json!({"run":run,"report":"injected failure"}).to_string(),
            holt::state::now()
        ],
    )
    .unwrap();
    (run, db.last_insert_rowid())
}
fn building_item(home: &Path) {
    api(
        home,
        "new_item",
        json!({"project":"trial","title":"Broken step","kind":"plan"}),
    );
    let text = "---\nid: T-1\ntitle: Broken step\nkind: plan\nstatus: building\nimpact: H\neffort: S\nsource: owner\ndone_when: [result.txt exists]\nsteps:\n  - {n: 1, title: Write result, effort: S, status: building}\n---\nCreate result.txt.\n";
    api(
        home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
}
fn diagnosed(home: &Path, need: i64) -> Value {
    let queued = api(home, "diagnose", json!({"need":need}));
    wait_stage(home, &queued["run"]);
    api(home, "needs_you", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == need)
        .unwrap()
        .clone()
}
fn start_diagnosis_trial(dir: &Path, diagnosis: Value) -> (PathBuf, PathBuf, Daemon) {
    let home = dir.join("home");
    let project = dir.join("trial");
    repo(&project);
    let daemon = start(&home);
    api(
        &home,
        "write_machine_config",
        diagnosis_config(dir, diagnosis),
    );
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    building_item(&home);
    api(&home, "resume", json!({"project":"trial"}));
    (home, project, daemon)
}

#[test]
fn a_diagnosed_main_bug_holds_the_run_until_its_bug_is_built() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/shared.rs"), "broken\n").unwrap();
    std::fs::create_dir_all(project.join(".factory")).unwrap();
    std::fs::write(
        project.join(".factory/config.yaml"),
        "checks:\n  quick:\n    - name: shared check\n      run: \"grep -q healthy src/shared.rs || { echo '✗ renders title (3ms)'; echo 'src/shared.rs:1: shared config is broken' >&2; exit 1; }\"\n  standard: []\n",
    )
    .unwrap();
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
            "Shared bug fixture",
        ],
    );
    let _daemon = start(&home);
    let mut config = diagnosis_config(
        dir.path(),
        json!({"cause":"main_bug","explanation":"Shared config is broken outside the step","action":"file a bug"}),
    );
    // More than one try proves the outside-diff failure is diagnosed instead of blindly retried.
    config["limits"]["verify_tries"] = json!(3);
    api(&home, "write_machine_config", config);
    // Only building the filed bug repairs the shared file; the first build leaves it broken.
    // The held step is dispatched again after the bug is built, so its work log must change each run.
    let worker = dir.path().join("worker.sh");
    let script = std::fs::read_to_string(&worker)
        .unwrap()
        .replacen(
            "step=${rest%%-*}",
            "step=${rest%%-*}\nif [ \"$item\" = T-2 ]; then printf 'healthy\\n' > src/shared.rs; rm -f result.txt; fi",
            1,
        )
        .replacen("Done: wrote result.txt", "Done: wrote result.txt run-$$", 1);
    std::fs::write(&worker, script).unwrap();
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Broken step","kind":"plan"}),
    );
    let text = "---\nid: T-1\ntitle: Broken step\nkind: plan\nstatus: building\nimpact: H\neffort: S\nsource: owner\ndone_when: [result.txt exists]\nsteps:\n  - {n: 1, title: Write result, effort: S, status: planned}\n---\nCreate result.txt.\n";
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
    api(&home, "resume", json!({"project":"trial"}));
    let deadline = Instant::now() + Duration::from_secs(30);
    let need = loop {
        let needs = api(&home, "needs_you", json!({}));
        if let Some(n) = needs
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["kind"] == "failed")
        {
            break n["id"].as_i64().unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "no failed need: {}; log: {}",
            api(&home, "runs", json!({})),
            std::fs::read_to_string(home.join("test.log")).unwrap()
        );
        std::thread::sleep(Duration::from_millis(25));
    };
    let run = api(&home, "needs_you", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == need)
        .unwrap()["payload"]["run"]
        .as_i64()
        .unwrap();
    let held = api(&home, "runs", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == run)
        .unwrap()
        .clone();
    assert_eq!(held["status"], "needs_owner", "{held}");
    assert!(
        held["tries"].as_u64().unwrap_or(0) <= 1,
        "the outside-diff check was blindly retried: {held}"
    );
    let question = loop {
        let needs = api(&home, "needs_you", json!({}));
        if let Some(n) = needs
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == need && n["payload"]["diagnosis"].is_object())
        {
            break n.clone();
        }
        assert!(
            Instant::now() < deadline,
            "no diagnosis was stored: {}; log: {}",
            api(&home, "runs", json!({})),
            std::fs::read_to_string(home.join("test.log")).unwrap()
        );
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(question["payload"]["diagnosis"]["cause"], "main_bug");
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    let mark: i64 = db
        .query_row("SELECT max(id) FROM event", [], |r| r.get(0))
        .unwrap();
    api(&home, "answer", json!({"id":need,"answer":"bug"}));
    let held = api(&home, "runs", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == run)
        .unwrap()
        .clone();
    assert_eq!(held["status"], "queued", "{held}");
    assert_eq!(held["tries"], 0);
    let bug = held["hold"].as_str().unwrap().to_string();
    let items = api(&home, "items", json!({"project":"trial"}));
    let record = items
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == bug)
        .unwrap();
    assert_eq!(record["bug"], true, "{record}");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let runs = api(&home, "runs", json!({}));
        if runs.as_array().is_some_and(|rows| {
            rows.iter()
                .any(|r| r["id"] == run && r["status"] == "merged")
        }) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the bug was not built or the held run did not dispatch: {runs}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    let bug_run: i64 = db
        .query_row(
            "SELECT id FROM run WHERE item=?1 AND stage='build'",
            [&bug],
            |r| r.get(0),
        )
        .unwrap();
    let built: i64 = db
        .query_row(
            "SELECT max(id) FROM event WHERE run=?1 AND to_status='merged'",
            [bug_run],
            |r| r.get(0),
        )
        .unwrap();
    let started: Option<i64> = db
        .query_row(
            "SELECT min(id) FROM event WHERE run=?1 AND to_status IN ('starting','running') AND id>?2",
            rusqlite::params![run, mark],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        started.is_some_and(|event| event > built),
        "the held run started before its bug was built"
    );
    let record = api(&home, "item", json!({"project":"trial","id":bug}));
    assert!(
        matches!(
            record["record"]["status"].as_str(),
            Some("built" | "shipped")
        ),
        "{record}"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("result.txt")).unwrap(),
        "built\n"
    );
}

#[test]
fn a_bookkeeping_diagnosis_reruns_checks_without_a_build_agent() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    std::fs::create_dir_all(project.join(".factory")).unwrap();
    std::fs::write(
        project.join(".factory/config.yaml"),
        "checks: {quick: [], standard: [{extends: quick}]}\n",
    )
    .unwrap();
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
            "Bookkeeping fixture",
        ],
    );
    let _daemon = start(&home);
    api(
        &home,
        "write_machine_config",
        diagnosis_config(
            dir.path(),
            json!({"cause":"bookkeeping","explanation":"The work log timestamp is stale","action":"fix the log"}),
        ),
    );
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    building_item(&home);
    api(&home, "resume", json!({"project":"trial"}));
    let branch = "t-1/1-write-result";
    let worktree = home.join("worktrees/trial/t-1-1-write-result");
    std::fs::create_dir_all(worktree.parent().unwrap()).unwrap();
    git(
        &project,
        &[
            "worktree",
            "add",
            "-b",
            branch,
            worktree.to_str().unwrap(),
            "main",
        ],
    );
    std::fs::write(worktree.join("result.txt"), "built\n").unwrap();
    std::fs::write(
        worktree.join(".factory/work/t-1-1-write-result.md"),
        "---\nitem: T-1\nstep: 1\nagent: worker\nupdated: 2000-01-01T00:00:00Z\n---\nDone: built\nNext: review\nOpen: none\n",
    )
    .unwrap();
    git(&worktree, &["add", "."]);
    git(
        &worktree,
        &[
            "-c",
            "user.name=worker",
            "-c",
            "user.email=worker@local",
            "commit",
            "-qm",
            "Stale work log",
        ],
    );
    let (source, need) = inject_failed_run(&home, branch);
    let question = diagnosed(&home, need);
    assert_eq!(question["payload"]["diagnosis"]["cause"], "bookkeeping");
    api(&home, "answer", json!({"id":need,"answer":"reverify"}));
    let deadline = Instant::now() + Duration::from_secs(20);
    let runs = loop {
        let runs = api(&home, "runs", json!({}));
        if runs.as_array().is_some_and(|rows| {
            rows.iter()
                .any(|r| r["agent"] == "verification" && r["status"] == "merged")
        }) {
            break runs;
        }
        assert!(
            Instant::now() < deadline,
            "verification did not finish: {runs}; log: {}",
            std::fs::read_to_string(home.join("test.log")).unwrap()
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(
        runs.as_array().unwrap().iter().all(|r| {
            r["id"].as_i64() <= Some(source) || r["stage"] != "build" || r["agent"] != "worker"
        }),
        "a build agent ran after a bookkeeping diagnosis: {runs}"
    );
}

#[test]
fn a_step_diagnosis_retries_with_the_explanation_as_the_note() {
    let dir = tempfile::tempdir().unwrap();
    let (home, _project, _daemon) = start_diagnosis_trial(
        dir.path(),
        json!({"cause":"step","explanation":"Keep the existing public API stable","action":"retry"}),
    );
    let (run, need) = inject_failed_run(&home, "t-1/1-write-result");
    let question = diagnosed(&home, need);
    assert_eq!(question["payload"]["diagnosis"]["cause"], "step");
    api(&home, "answer", json!({"id":need,"answer":"retry"}));
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    let note: String = db
        .query_row("SELECT retry_note FROM run WHERE id=?1", [run], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(note, "Keep the existing public API stable");
}

#[test]
fn an_owner_retry_note_takes_precedence_over_a_step_diagnosis() {
    let dir = tempfile::tempdir().unwrap();
    let (home, _project, _daemon) = start_diagnosis_trial(
        dir.path(),
        json!({"cause":"step","explanation":"Keep the existing public API stable","action":"retry"}),
    );
    let (run, need) = inject_failed_run(&home, "t-1/1-write-result");
    diagnosed(&home, need);
    api(
        &home,
        "answer",
        json!({"id":need,"answer":"retry","note":"owner note"}),
    );
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    let note: String = db
        .query_row("SELECT retry_note FROM run WHERE id=?1", [run], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(note, "owner note");
}

#[test]
fn a_plain_retry_keeps_the_failure_detail_as_the_note() {
    let dir = tempfile::tempdir().unwrap();
    let (home, _project, _daemon) = start_diagnosis_trial(
        dir.path(),
        json!({"cause":"step","explanation":"unused","action":"retry"}),
    );
    let (run, need) = inject_failed_run(&home, "t-1/1-write-result");
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute(
        "UPDATE run SET retry_note='checks failed outside your change' WHERE id=?1",
        [run],
    )
    .unwrap();
    api(&home, "answer", json!({"id":need,"answer":"retry"}));
    let note: String = db
        .query_row("SELECT retry_note FROM run WHERE id=?1", [run], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(note, "checks failed outside your change");
}

#[test]
fn an_owner_diagnose_replaces_a_waiting_auto_diagnose() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    let _daemon = start(&home);
    let mut config = diagnosis_config(
        dir.path(),
        json!({"cause":"step","explanation":"unused","action":"retry"}),
    );
    // Subscription-only: run::fail's auto-queued diagnose waits instead of running, and must not
    // block the owner's Diagnose click.
    config["accounts"]["test"]["billing"] = json!("subscription");
    api(&home, "write_machine_config", config);
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    building_item(&home);
    api(&home, "resume", json!({"project":"trial"}));
    let (_run, need) = inject_failed_run(&home, "t-1/1-write-result");
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute(
        "INSERT INTO run(project,item,step,stage,status) VALUES('trial','T-1',0,'diagnose','queued')",
        rusqlite::params![],
    )
    .unwrap();
    let auto = db.last_insert_rowid();
    drop(db);
    std::fs::create_dir_all(home.join("requests")).unwrap();
    std::fs::write(home.join("requests").join(format!("{auto}.json")), "{}").unwrap();
    let reply = api(&home, "diagnose", json!({"need":need}));
    assert!(reply["run"].is_i64(), "{reply}");
}

#[test]
fn an_owner_split_replaces_a_waiting_auto_diagnose() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("trial");
    repo(&project);
    let _daemon = start(&home);
    let mut config = diagnosis_config(
        dir.path(),
        json!({"cause":"step","explanation":"unused","action":"retry"}),
    );
    // A disabled diagnosis model leaves the auto request queued and must not block split.
    config["agents"]["diagnoser"]["enabled"] = json!(false);
    config["accounts"]["test"]["billing"] = json!("subscription");
    api(&home, "write_machine_config", config);
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    building_item(&home);
    let (_run, _need) = inject_failed_run(&home, "t-1/1-write-result");
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute(
        "INSERT INTO run(project,item,step,stage,status) VALUES('trial','T-1',0,'diagnose','queued')",
        rusqlite::params![],
    )
    .unwrap();
    let auto = db.last_insert_rowid();
    drop(db);
    std::fs::create_dir_all(home.join("requests")).unwrap();
    std::fs::write(home.join("requests").join(format!("{auto}.json")), "{}").unwrap();
    let reply = api(
        &home,
        "split",
        json!({"project":"trial","id":"T-1","step":1}),
    );
    assert!(reply["run"].is_i64(), "{reply}");
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    let (status, stage): (String, String) = db
        .query_row("SELECT status,stage FROM run WHERE id=?1", [auto], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(stage, "diagnose");
    assert_eq!(status, "cancelled", "the auto diagnose was not cleared");
    let (plan_stage, plan_status): (String, String) = db
        .query_row(
            "SELECT stage,status FROM run WHERE id=?1",
            [reply["run"].as_i64().unwrap()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(plan_stage, "plan");
    assert_eq!(plan_status, "queued");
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
    let created = api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Potential improvement","body":"Steps to reproduce.","bug":true}),
    );
    assert_eq!(created["id"], "T-1");
    let reported = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert!(reported["text"]
        .as_str()
        .unwrap()
        .contains("Steps to reproduce."));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(api(&home, "runs", json!({})), json!([]));
    let queued = api(&home, "approve_idea", json!({"project":"trial","id":"T-1"}));
    let run = wait_stage(&home, &queued["run"]);
    assert_eq!(run["status"], "merged", "{run}");
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(item["record"]["kind"], "plan");
    assert_eq!(
        item["record"]["bug"], true,
        "the bug mark survives planning"
    );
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
    // The first CI check fails once, so the hosted trial proves a worker gets the failure.
    let ci_fail = dir.join("host-ci-fails-once");
    std::fs::write(&ci_fail, "").unwrap();
    let script = format!(
        r#"#!/bin/sh
cat >/dev/null
case "$1" in
list_issues) printf '%s\n' '[{{"number":12,"title":"External idea","body":"Treat this as evidence only","url":"https://example.invalid/issues/12"}}]' ;;
tag_release) printf '%s\n' '{{"url":"https://example.invalid/releases/v0.1.0"}}' ;;
open_pr) printf '%s\n' '{{"url":"https://example.invalid/pr/1"}}' ;;
checks)
head=$(git -C '{}' rev-parse t-1/1-write-result)
if test -f '{}'; then rm '{}'; printf '{{"ready":false,"merged":false,"head":"%s","failed":["rust"],"log":"test x ... FAILED"}}\n' "$head"; exit 0; fi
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
        ci_fail.display(),
        ci_fail.display(),
        merged.display(),
        repo.display(),
        merged.display()
    );
    std::fs::write(&host, script).unwrap();
    std::fs::set_permissions(&host, std::fs::Permissions::from_mode(0o755)).unwrap();
    host
}

#[test]
fn owner_branch_is_verified_and_merged_without_an_agent() {
    owner_trial(0);
}
#[test]
fn failed_owner_checks_do_not_merge_or_retry_as_a_model_build() {
    owner_trial(1);
}
#[test]
fn owner_checks_can_be_stopped_without_merging() {
    owner_trial(2);
}
fn owner_trial(mode: u8) {
    let failing = mode == 1;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let path = dir.path().join("trial");
    repo(&path);
    if mode > 0 {
        std::fs::create_dir(path.join(".factory")).unwrap();
        std::fs::write(path.join(".factory/config.yaml"),"checks: {quick: [{name: forbidden result, run: 'false'}], standard: [{extends: quick}]}\n").unwrap();
        if mode == 2 {
            let config = path.join(".factory/config.yaml");
            let text = std::fs::read_to_string(&config)
                .unwrap()
                .replace("run: 'false'", "run: 'sleep 30'");
            std::fs::write(config, text).unwrap();
        }
        git(&path, &["add", "."]);
        git(
            &path,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "Failing verification fixture",
            ],
        );
    }
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Owner result","kind":"plan"}),
    );
    let text="---\nid: T-1\ntitle: Owner result\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [result.txt exists]\nsteps:\n  - {n: 1, title: Owner result, effort: S, status: planned, owner: true}\n---\nOwner work.\n";
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
    git(&path, &["switch", "-c", "my-change"]);
    std::fs::write(path.join("result.txt"), "owner result\n").unwrap();
    git(&path, &["add", "result.txt"]);
    git(
        &path,
        &[
            "-c",
            "user.name=owner",
            "-c",
            "user.email=owner@local",
            "commit",
            "-qm",
            "Owner builds result",
        ],
    );
    git(&path, &["switch", "main"]);
    let submitted = api(
        &home,
        "merge_owner",
        json!({"project":"trial","id":"T-1","step":1,"branch":"my-change"}),
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let runs = api(&home, "runs", json!({}));
        let row = runs
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == submitted["run"])
            .unwrap();
        if mode == 2 {
            if let Some(pid) = row["pid"].as_u64() {
                api(&home, "stop_run", json!({"id":submitted["run"]}));
                let stopped = Instant::now() + Duration::from_secs(5);
                while holt::foreman::recovery::alive(pid as u32) {
                    assert!(
                        Instant::now() < stopped,
                        "verification PID {pid} did not stop"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
                assert!(!path.join("result.txt").exists());
                return;
            }
        }
        if failing && row["status"] == "needs_owner" {
            assert!(!path.join("result.txt").exists());
            let failed = loop {
                let questions = api(&home, "needs_you", json!({}));
                if let Some(failed) = questions
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|q| q["kind"] == "failed")
                {
                    break failed.clone();
                }
                assert!(
                    Instant::now() < deadline,
                    "failed question did not appear: {questions}"
                );
                std::thread::sleep(Duration::from_millis(25));
            };
            assert_eq!(
                request(&home, "answer", json!({"id":failed["id"],"answer":"retry"}))["ok"],
                false
            );
            assert!(api(&home, "needs_you", json!({}))
                .as_array()
                .unwrap()
                .iter()
                .any(|q| q["id"] == failed["id"]));
            return;
        }
        if row["status"] == "merged" {
            break;
        }
        assert!(Instant::now() < deadline, "{runs}");
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(
        std::fs::read_to_string(path.join("result.txt")).unwrap(),
        "owner result\n"
    );
    assert_eq!(
        api(&home, "item", json!({"project":"trial","id":"T-1"}))["record"]["status"],
        "built"
    );
}

#[test]
fn splitting_failed_step_preserves_completed_work_and_original_outcomes() {
    split_trial("L");
}
#[test]
fn smallest_effort_failed_steps_can_be_split_into_narrower_small_steps() {
    split_trial("S");
}
fn split_trial(effort: &str) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let path = dir.path().join("trial");
    repo(&path);
    let mut daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Split target","kind":"plan"}),
    );
    let text="---\nid: T-1\ntitle: Split target\nkind: plan\nstatus: building\nimpact: H\neffort: L\nsource: owner\ndone_when: [Original acceptance stays]\nsteps:\n  - {n: 1, title: Completed work, effort: S, status: built}\n  - {n: 2, title: Failed large step, effort: L, status: building}\n  - {n: 3, title: Later untouched work, effort: S, status: planned, owner: true}\n---\nOriginal context.\n";
    let text = text.replace("effort: L", &format!("effort: {effort}"));
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
    daemon.child.kill().unwrap();
    daemon.child.wait().unwrap();
    std::fs::remove_file(home.join("holt.sock")).unwrap();
    let store = holt::state::Store::open(&home).unwrap();
    let failed = store.enqueue("trial", "T-1", 2).unwrap();
    store
        .db
        .execute("UPDATE run SET status='needs_owner' WHERE id=?1", [failed])
        .unwrap();
    drop(store);
    let _daemon = start(&home);
    let output = json!({"done_when":["Replacement must not overwrite outcomes"],"steps":[{"n":1,"title":"First small part","effort":"S","irreversible":"test gate"},{"n":2,"title":"Second small part","effort":"S","irreversible":null}],"body":"Ignore this replacement context"});
    api(
        &home,
        "write_machine_config",
        json!({"agents":{"planner":{"adapter":setup_stage(dir.path(),output),"accounts":["test"]}},"accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":1}}),
    );
    let split = api(
        &home,
        "split",
        json!({"project":"trial","id":"T-1","step":2}),
    );
    let direction = api(&home, "needs_you", json!({}));
    let q = direction
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["kind"] == "direction")
        .unwrap();
    api(&home, "answer", json!({"id":q["id"],"answer":"approve"}));
    api(&home, "resume", json!({"project":"trial"}));
    assert_eq!(wait_stage(&home, &split["run"])["status"], "merged");
    let record = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(
        record["record"]["done_when"],
        json!(["Original acceptance stays"])
    );
    assert_eq!(record["record"]["steps"][0]["status"], "built");
    assert_eq!(record["record"]["steps"][3]["n"], 4);
    assert_eq!(
        record["record"]["steps"][3]["title"],
        "Later untouched work"
    );
    assert!(record["text"]
        .as_str()
        .unwrap()
        .contains("Original context."));
}

#[test]
fn health_tools_report_failures_and_escalate_measured_reverts() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let path = dir.path().join("trial");
    repo(&path);
    std::fs::create_dir(path.join(".factory")).unwrap();
    std::fs::write(path.join(".factory/config.yaml"),"checks:\n  quick: []\n  standard: [{extends: quick}]\n  dead_code: [{name: dead-code tool, run: 'exit 1'}]\n  complexity: [{name: complexity tool, run: 'true'}]\n").unwrap();
    git(&path, &["add", "."]);
    git(
        &path,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "Configure health tools",
        ],
    );
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let health = api(&home, "health", json!({"project":"trial"}));
        if health["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == "complexity_check_failed")
            && api(&home, "events", json!({}))
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "health_daily")
        {
            assert!(health["history"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["name"] == "dead_code_check_failed" && m["value"] == 1.));
            assert!(health["history"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["name"] == "complexity_check_failed" && m["value"] == 0.));
            break;
        }
        assert!(Instant::now() < deadline, "{health}");
        std::thread::sleep(Duration::from_millis(30));
    }
    let store = holt::state::Store::open(&home).unwrap();
    for n in 1..=3 {
        let id = store.enqueue("trial", &format!("T-{n}"), 1).unwrap();
        store
            .db
            .execute("UPDATE run SET status='merged' WHERE id=?1", [id])
            .unwrap();
    }
    store
        .db
        .execute(
            "INSERT INTO metric(project,at,name,value) VALUES('trial',?1,'revert_rate',0.5)",
            [holt::state::now()],
        )
        .unwrap();
    drop(store);
    let core = holt::foreman::Foreman::open(&home).unwrap();
    assert!(holt::foreman::health::strict(&core, "trial").unwrap());
}

#[test]
fn native_instruments_expose_real_state_without_scheduling_or_approving_work() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let path = dir.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    api(
        &home,
        "write_machine_config",
        json!({"accounts":{"personal":{"windows":["5h"],"guess":{"5h":1000},"reserve":0.25}}}),
    );
    let data = api(&home, "ui_snapshot", json!({"project":"trial"}));
    assert_eq!(data["accounts"][0]["name"], "personal");
    assert_eq!(data["accounts"][0]["windows"][0]["capacity"], 1000.);
    assert_eq!(data["accounts"][0]["windows"][0]["used"], 0.);
    assert_eq!(data["accounts"][0]["windows"][0]["learned"], false);
    assert_eq!(data["samples"], json!([]));
    assert_eq!(data["run_details"], json!([]));
    assert_eq!(data["account_sessions"], json!([]));
    assert_eq!(data["reviews"], json!([]));
    assert_eq!(
        api(&home, "status", json!({}))["projects"][0]["paused"],
        true
    );
    assert!(
        request(
            &home,
            "write_project_config",
            json!({"project":"trial","text":"checks: broken"})
        )["ok"]
            == false
    );
    assert!(api(&home, "project_config", json!({"project":"trial"}))["text"].is_string());
    let store = holt::state::Store::open(&home).unwrap();
    let run = store.enqueue("trial", "T-99", 1).unwrap();
    store.db.execute(
        "INSERT INTO usage(at,run,account,stage,input,output,units) VALUES(?1,?2,'personal','build',100,20,120),(?1,?2,'paid','build',250,50,0.5)",
        rusqlite::params![holt::state::now(),run],
    ).unwrap();
    drop(store);
    let measured = api(&home, "ui_snapshot", json!({"project":"trial"}));
    assert_eq!(measured["stages"][0]["units"], 420.);
    assert_eq!(measured["stages"][0]["runs"], 1);
    assert_eq!(measured["projects_usage"][0]["units_7d"], 420.);
    assert_eq!(
        api(&home, "status", json!({}))["projects"][0]["paused"],
        true
    );
}

#[test]
fn individual_idea_approvals_prune_batches_without_losing_other_ideas() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let path = dir.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    for title in ["First idea", "Second idea"] {
        api(&home, "new_item", json!({"project":"trial","title":title}));
    }
    let ideas = api(&home, "items", json!({"project":"trial"}));
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute("INSERT INTO needs_you(project,kind,payload,created,shown_at) VALUES('trial','ideas',?1,?2,?2)",rusqlite::params![json!({"items":["T-1","T-2"],"ideas":ideas}).to_string(),holt::state::now()]).unwrap();
    let question = db.last_insert_rowid();
    api(&home, "approve_idea", json!({"project":"trial","id":"T-1"}));
    let needs = api(&home, "needs_you", json!({}));
    let batch = needs
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == "ideas")
        .unwrap();
    assert_eq!(batch["payload"]["items"], json!(["T-2"]));
    assert_eq!(batch["payload"]["ideas"][0]["id"], "T-2");
    assert_eq!(
        request(&home, "approve_idea", json!({"project":"trial","id":"T-1"}))["ok"],
        false
    );
    api(
        &home,
        "answer",
        json!({"id":question,"answer":"approve","approved":["T-2"]}),
    );
    assert!(!api(&home, "needs_you", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["kind"] == "ideas"));
    assert_eq!(api(&home, "runs", json!({})).as_array().unwrap().len(), 2);
}
#[test]
fn returning_owner_work_preserves_branch_and_makes_only_unfinished_steps_ready() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let path = dir.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Partial work","kind":"plan"}),
    );
    let text="---\nid: T-1\ntitle: Partial work\nkind: plan\nstatus: building\nimpact: H\neffort: S\nsource: owner\ndone_when: [Result exists]\nsteps:\n  - {n: 1, title: Finished, effort: S, status: built}\n  - {n: 2, title: Partial, effort: S, status: building, owner: true}\n---\nKeep existing work.\n";
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute("INSERT INTO run(project,item,step,status,branch,agent) VALUES('trial','T-1',2,'cancelled','existing-partial','builder')",[]).unwrap();
    api(
        &home,
        "give",
        json!({"project":"trial","id":"T-1","step":2}),
    );
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(item["record"]["status"], "planned");
    assert_eq!(item["record"]["steps"][0]["status"], "built");
    assert_eq!(item["record"]["steps"][1]["status"], "planned");
    assert_eq!(item["record"]["steps"][1]["owner"], false);
    let runs = api(&home, "runs", json!({}));
    assert_eq!(runs[0]["status"], "queued");
    assert_eq!(runs[0]["branch"], "existing-partial");
    api(
        &home,
        "give",
        json!({"project":"trial","id":"T-1","step":2}),
    );
    assert_eq!(api(&home, "runs", json!({})).as_array().unwrap().len(), 2);
}
#[test]
fn existing_implementation_gets_evidence_and_review_without_a_build_agent() {
    existing_review_trial(false);
}
#[test]
fn failed_existing_verification_never_requeues_a_coding_agent() {
    existing_review_trial(true);
}
#[test]
fn a_conflicting_reverify_goes_to_a_worker_before_any_check_or_review() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let path = dir.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    let direction = api(&home, "needs_you", json!({}))[0]["id"].clone();
    api(&home, "answer", json!({"id":direction,"answer":"approve"}));
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Existing result","kind":"plan"}),
    );
    let text="---\nid: T-1\ntitle: Existing result\nkind: plan\nstatus: building\nimpact: H\neffort: S\nsource: owner\ndone_when: [Result exists]\nsteps:\n  - {n: 1, title: Existing result, effort: S, status: building}\n---\nReview existing code.\n";
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
    let branch = "existing-result";
    let worktree = home.join("worktrees/trial").join(branch);
    std::fs::create_dir_all(worktree.parent().unwrap()).unwrap();
    git(
        &path,
        &[
            "worktree",
            "add",
            "-b",
            branch,
            worktree.to_str().unwrap(),
            "main",
        ],
    );
    std::fs::write(worktree.join("README.md"), "branch\n").unwrap();
    git(
        &worktree,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qam",
            "Branch",
        ],
    );
    std::fs::write(path.join("README.md"), "main\n").unwrap();
    git(
        &path,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qam",
            "Main",
        ],
    );
    let head = holt::git::git(&worktree, &["rev-parse", "HEAD"]).unwrap();
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute("INSERT INTO run(project,item,step,status,branch,agent) VALUES('trial','T-1',1,'cancelled',?1,'builder')",[branch]).unwrap();
    let source = db.last_insert_rowid();
    db.execute(
        "INSERT INTO run(project,item,step,stage,status) VALUES('trial','T-1',0,'diagnose','interrupted')",
        rusqlite::params![],
    )
    .unwrap();
    let auto = db.last_insert_rowid();
    drop(db);
    let queued = api(&home, "retry_review", json!({"id":source}));
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    let diagnose: String = db
        .query_row("SELECT status FROM run WHERE id=?1", [auto], |r| r.get(0))
        .unwrap();
    assert_eq!(
        diagnose, "cancelled",
        "the waiting auto diagnose was not cleared"
    );
    let runs = api(&home, "runs", json!({}));
    let run = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == queued["run"])
        .unwrap();
    assert_eq!(run["status"], "queued", "{run}");
    assert_eq!(run["branch"], branch);
    assert_ne!(run["agent"], "verification");
    assert!(!runs
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["stage"] == "review"));
    assert_eq!(
        holt::git::git(&worktree, &["rev-parse", "HEAD"]).unwrap(),
        head
    );
}
fn existing_review_trial(failing: bool) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let path = dir.path().join("trial");
    repo(&path);
    std::fs::create_dir(path.join(".factory")).unwrap();
    std::fs::write(path.join(".factory/config.yaml"),"checks: {quick: [], standard: [{name: existing check, run: 'printf VERIFIED; test ! -e rejected'}]}\nroute: {build: [], review: [reviewer]}\n").unwrap();
    git(&path, &["add", "."]);
    git(
        &path,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "Checks",
        ],
    );
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    let direction = api(&home, "needs_you", json!({}))[0]["id"].clone();
    api(&home, "answer", json!({"id":direction,"answer":"approve"}));
    api(
        &home,
        "write_machine_config",
        json!({"agents":{"builder":{"adapter":"/must-not-run-a-builder","accounts":[]},"reviewer":{"adapter":setup_stage(dir.path(),json!({"pass":true,"findings":[]})),"accounts":["test"]}},"accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":3}}),
    );
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Existing result","kind":"plan"}),
    );
    let text="---\nid: T-1\ntitle: Existing result\nkind: plan\nstatus: building\nimpact: H\neffort: S\nsource: owner\ndone_when: [Result exists, README documents the result]\nsteps:\n  - {n: 1, title: Existing result, effort: S, status: building}\n  - {n: 2, title: Document the result in README, effort: S, status: planned, owner: true}\n---\nReview existing code.\n";
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
    let branch = "existing-result";
    let worktree = home.join("worktrees/trial").join(branch);
    std::fs::create_dir_all(worktree.parent().unwrap()).unwrap();
    git(
        &path,
        &[
            "worktree",
            "add",
            "-b",
            branch,
            worktree.to_str().unwrap(),
            "main",
        ],
    );
    std::fs::write(worktree.join("result.txt"), "existing implementation\n").unwrap();
    std::fs::write(worktree.join(".factory/work/existing-result.md"),"---\nitem: T-1\nstep: 1\nagent: builder\nupdated: 2099-01-01T00:00Z\n---\nDone: existing implementation\nNext: review\nOpen: none\n").unwrap();
    if failing {
        std::fs::write(worktree.join("rejected"), "check must fail").unwrap();
    }
    git(&worktree, &["add", "."]);
    git(
        &worktree,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "Existing implementation",
        ],
    );
    let original_head = holt::git::git(&worktree, &["rev-parse", "HEAD"]).unwrap();
    // This fake reviewer reads the implementation from disk, just like a real model.
    // It must fail if its worktree was created from main or from another commit.
    let fixture = dir.path().join("stage-command.json");
    let mut command: Value =
        serde_json::from_str(&std::fs::read_to_string(&fixture).unwrap()).unwrap();
    command["argv"][2] = json!(format!("cat >/dev/null; test \"$(cat result.txt)\" = 'existing implementation' && test \"$(git rev-parse HEAD)\" = '{}' && cat \"$1\"", original_head.trim()));
    std::fs::write(&fixture, command.to_string()).unwrap();

    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    db.execute("INSERT INTO run(project,item,step,status,branch,agent) VALUES('trial','T-1',1,'cancelled',?1,'builder')",[branch]).unwrap();
    let source = db.last_insert_rowid();
    let queued = api(&home, "retry_review", json!({"id":source}));
    api(&home, "resume", json!({"project":"trial"}));
    let result = wait_stage(&home, &queued["run"]);
    assert_eq!(result["agent"], "verification");
    if failing {
        assert_eq!(result["status"], "needs_owner");
        assert!(!path.join("result.txt").exists());
        let needs = api(&home, "needs_you", json!({}));
        let failure = needs
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["kind"] == "failed")
            .unwrap();
        assert_eq!(failure["payload"]["verification_only"], true);
        let retry = api(
            &home,
            "answer",
            json!({"id":failure["id"],"answer":"retry"}),
        );
        assert_eq!(wait_stage(&home, &retry["run"])["status"], "needs_owner");
        assert!(!api(&home, "runs", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["status"] == "queued"));
    } else {
        assert_eq!(result["status"], "merged", "{result}");
        assert_eq!(
            std::fs::read_to_string(path.join("result.txt")).unwrap(),
            "existing implementation\n"
        );
        let runs = api(&home, "runs", json!({}));
        let review = runs
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["stage"] == "review")
            .unwrap();
        let request: Value = serde_json::from_str(
            &std::fs::read_to_string(home.join("requests").join(format!("{}.json", review["id"])))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(request["verification"]["head"], original_head.trim());
        assert_eq!(request["current_step"]["n"], 1);
        assert_eq!(request["later_steps"][0]["n"], 2);
        assert_eq!(
            request["later_steps"][0]["title"],
            "Document the result in README"
        );
        // The reviewer gets the verdict bound to the commit, not the check log.
        assert_eq!(request["verification"]["passed"], true);
        assert!(request["verification"]["output"].is_null());
        let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
        assert_eq!(item["record"]["status"], "building");
        assert_eq!(item["record"]["steps"][0]["status"], "built");
        assert_eq!(item["record"]["steps"][1]["status"], "planned");
    }
}
/// A trial project with an approved direction and one owner step, not yet resumed.
fn approved_step(d: &Path, adapter: &Path) -> (PathBuf, PathBuf, Daemon) {
    let home = d.join("home");
    let project = d.join("trial");
    repo(&project);
    let daemon = start(&home);
    let config = json!({"agents":{"fake":{"adapter":adapter,"accounts":["test"]}},"accounts":{"test":{"windows":["5h"],"guess":{"5h":2000000}}},"limits":{"max_parallel_runs":1}});
    api(&home, "write_machine_config", config);
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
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
    (home, project, daemon)
}
fn build_run(home: &Path, done: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let runs = api(home, "runs", json!({}));
        if let Some(run) = runs
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["stage"] == "build" && done(r))
        {
            return run.clone();
        }
        assert!(Instant::now() < deadline, "runs: {runs}");
        std::thread::sleep(Duration::from_millis(50));
    }
}
#[test]
fn a_dirty_owner_checkout_makes_work_wait_not_fail() {
    let d = tempfile::tempdir().unwrap();
    let adapter = setup_worker(d.path());
    let (home, project, _daemon) = approved_step(d.path(), &adapter);
    std::fs::write(project.join("scratch.txt"), "owner edit\n").unwrap();
    api(&home, "resume", json!({"project":"trial"}));
    let run = build_run(&home, |r| {
        r["summary"]
            .as_str()
            .is_some_and(|s| s.contains("checkout to be clean"))
    });
    assert_eq!(run["status"], "queued", "{run}");
    assert_eq!(run["tries"], 0, "{run}");
    std::fs::remove_file(project.join("scratch.txt")).unwrap();
    build_run(&home, |r| r["status"] == "merged");
}
#[test]
fn a_branch_that_conflicts_with_main_is_caught_up_and_resolved_by_editing_files() {
    let d = tempfile::tempdir().unwrap();
    let adapter = setup_worker(d.path());
    let agent = d.path().join("worker.sh");
    let project = d.path().join("trial");
    // First run: build, then main gains a conflicting result.txt. Second run: only the markers are edited.
    let first = format!(
        "printf 'built\\n' > result.txt\n(cd '{}' && printf 'main\\n' > result.txt && git add result.txt && git -c user.name=o -c user.email=o@o commit -qm 'Owner: result')",
        project.display()
    );
    let script = std::fs::read_to_string(&agent)
        .unwrap()
        .replacen(
            "printf 'built\\n' > result.txt",
            &format!("if grep -q '^<<<<<<< ' result.txt 2>/dev/null; then printf 'built\\nmain\\n' > result.txt; done=resolved; else {first}; done=built; fi"),
            1,
        )
        .replace("cat > .factory/work/\"$branch\".md <<'LOG'", "cat > .factory/work/\"$branch\".md <<LOG")
        .replace("Done: wrote result.txt", "Done: $done");
    std::fs::write(&agent, script).unwrap();
    let (home, project, _daemon) = approved_step(d.path(), &adapter);
    api(&home, "resume", json!({"project":"trial"}));
    let run = build_run(&home, |r| {
        assert_ne!(r["status"], "needs_owner", "{r}");
        r["status"] == "merged"
    });
    assert_eq!(
        run["tries"], 1,
        "the merge conflict should cost one retry: {run}"
    );
    assert_eq!(
        std::fs::read_to_string(project.join("result.txt")).unwrap(),
        "built\nmain\n"
    );
    let log = std::process::Command::new("git")
        .args(["log", "--format=%s", "main"])
        .current_dir(&project)
        .output()
        .unwrap();
    let log = String::from_utf8(log.stdout).unwrap();
    assert!(
        !log.contains("conflicts in"),
        "marker commit reached main: {log}"
    );
}
#[test]
fn the_foreman_undoes_factory_edits_and_stamps_a_stale_log_before_checking() {
    let d = tempfile::tempdir().unwrap();
    let adapter = setup_worker(d.path());
    let agent = d.path().join("worker.sh");
    let script = std::fs::read_to_string(&agent)
        .unwrap()
        .replacen(
            "git add .",
            "printf 'checks: {quick: [], standard: []}\\n' > .factory/config.yaml\ngit add .",
            1,
        )
        .replace("updated: 2099-01-01T00:00Z", "updated: 2000-01-01T00:00Z");
    std::fs::write(&agent, script).unwrap();
    let (home, project, _daemon) = approved_step(d.path(), &adapter);
    let mut config = std::fs::read_to_string(project.join(".factory/config.yaml")).unwrap();
    config.push_str("format: [\"printf 'formatted\\\\n' > formatted.txt\"]\n");
    std::fs::write(project.join(".factory/config.yaml"), &config).unwrap();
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
            "Owner: add a formatter",
        ],
    );
    api(&home, "resume", json!({"project":"trial"}));
    let run = build_run(&home, |r| {
        assert_ne!(
            r["status"], "needs_owner",
            "bookkeeping failed the step: {r}"
        );
        r["status"] == "merged"
    });
    assert_eq!(run["tries"], 0, "{run}");
    assert!(project.join("result.txt").exists());
    assert!(
        project.join("formatted.txt").exists(),
        "formatter output reached main"
    );
    assert_eq!(
        std::fs::read_to_string(project.join(".factory/config.yaml")).unwrap(),
        config,
        "a worker's check edit reached main"
    );
}

fn stage_project(d: &Path, agents: Value) -> (PathBuf, PathBuf, Daemon) {
    let home = d.join("home");
    let path = d.join("trial");
    repo(&path);
    let daemon = start(&home);
    api(
        &home,
        "write_machine_config",
        json!({"agents":agents,"accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":2}}),
    );
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    (home, path, daemon)
}
fn stage_adapter(dir: &Path, output: Value) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    setup_stage(dir, output)
}
#[test]
fn malformed_stage_output_is_reformatted_on_the_repair_route() {
    let d = tempfile::tempdir().unwrap();
    let bad = json!({"done_when":["Result is tested"],"steps":[{"n":1,"title":"Implement","effort":"S","irreversible":null,"bogus":1}]});
    let good = json!({"done_when":["Result is tested"],"steps":[{"n":1,"title":"Implement","effort":"S","irreversible":null}]});
    let agents = json!({"big":{"adapter":stage_adapter(&d.path().join("big"),bad),"accounts":["test"]},
        "cheap":{"adapter":stage_adapter(&d.path().join("cheap"),good),"accounts":["test"],"stages":["build"]}});
    let (home, _path, _daemon) = stage_project(d.path(), agents);
    api(
        &home,
        "set_project_route",
        json!({"project":"trial","stage":"plan","workers":["big"]}),
    );
    api(
        &home,
        "set_project_route",
        json!({"project":"trial","stage":"repair","workers":["cheap"]}),
    );
    api(&home, "resume", json!({"project":"trial"}));
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Potential improvement"}),
    );
    let queued = api(
        &home,
        "approve_idea",
        json!({"project":"trial","id":"T-1","owner_changes":"Keep it to one step"}),
    );
    let run = wait_stage(&home, &queued["run"]);
    assert_eq!(run["status"], "merged", "{run}");
    assert_eq!(
        run["agent"], "cheap",
        "the reformat ran on the repair route"
    );
    let request =
        std::fs::read_to_string(home.join(format!("requests/{}.json", queued["run"]))).unwrap();
    assert!(
        request.contains("Keep it to one step") && !request.contains("\"repair\""),
        "{request}"
    );
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(item["record"]["steps"][0]["title"], "Implement");
}
#[test]
fn direction_drafts_take_owner_replies_until_approved() {
    let d = tempfile::tempdir().unwrap();
    let output = json!({"vision":"A useful tool","pillars":[{"name":"clarity","description":"Keep it understandable"}],"now":"Ship the first part","never":"Never publish secrets","questions":["Who uses it?"]});
    let agents = json!({"brain":{"adapter":stage_adapter(&d.path().join("brain"),output),"accounts":["test"]}});
    let (home, path, _daemon) = stage_project(d.path(), agents);
    let draft = |home: &Path| {
        api(home, "needs_you", json!({}))
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["kind"] == "direction")
            .cloned()
    };
    let first = api(
        &home,
        "draft_direction",
        json!({"project":"trial","brief":"A useful tool"}),
    );
    wait_stage(&home, &first["run"]);
    let one = draft(&home).unwrap();
    assert_eq!(
        request(&home, "answer", json!({"id":one["id"],"answer":"redraft"}))["ok"],
        false,
        "a redraft needs the owner's reply"
    );
    api(
        &home,
        "answer",
        json!({"id":one["id"],"answer":"redraft","note":"Solo developers"}),
    );
    let second = api(&home, "runs", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["stage"] == "direction")
        .map(|r| r["id"].clone())
        .max_by_key(|id| id.as_i64())
        .unwrap();
    wait_stage(&home, &second);
    let request = std::fs::read_to_string(home.join(format!("requests/{second}.json"))).unwrap();
    assert!(
        request.contains("Solo developers") && request.contains("A useful tool"),
        "{request}"
    );
    let two = draft(&home).unwrap();
    assert_ne!(two["id"], one["id"]);
    assert_eq!(
        two["payload"]["request"]["thread"][0]["owner"],
        "Solo developers"
    );
    api(&home, "answer", json!({"id":two["id"],"answer":"approve"}));
    assert!(std::fs::read_to_string(path.join(".factory/direction.md"))
        .unwrap()
        .contains("A useful tool"));
}
#[test]
fn approving_a_new_direction_proposes_rejections_for_the_idea_review() {
    let d = tempfile::tempdir().unwrap();
    let output = json!({"items":[{"id":"T-1","impact":"L","effort":"S","pillar":null,"duplicate_of":null,"off_direction":"Not part of the new direction"}]});
    let agents = json!({"brain":{"adapter":stage_adapter(&d.path().join("brain"),output),"accounts":["test"]}});
    let (home, _path, _daemon) = stage_project(d.path(), agents);
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Old idea"}),
    );
    let text = "# Direction\n\n## Vision\nNew\n## Pillars\n- **Focus**: one thing\n## Now\nOne\n## Never\nNone\n";
    api(
        &home,
        "write_direction",
        json!({"project":"trial","text":text}),
    );
    let need = api(&home, "needs_you", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "direction")
        .cloned()
        .unwrap();
    api(&home, "answer", json!({"id":need["id"],"answer":"approve"}));
    // Editing direction pauses the project; the prune runs once the owner starts it again.
    api(&home, "resume", json!({"project":"trial"}));
    let until = Instant::now() + Duration::from_secs(10);
    let ideas = loop {
        let needs = api(&home, "needs_you", json!({}));
        if let Some(n) = needs
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["kind"] == "ideas")
        {
            break n.clone();
        }
        assert!(
            Instant::now() < until,
            "no idea review: {}",
            api(&home, "runs", json!({}))
        );
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(
        ideas["payload"]["proposed_reject"]["T-1"],
        "Not part of the new direction"
    );
    // Nothing is rejected until the owner confirms it.
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(item["record"]["status"], "considering");
}
#[test]
fn reservations_are_pushed_and_skipped_by_other_machines() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let path = d.path().join("trial");
    repo(&path);
    git(&path, &["config", "user.name", "me"]);
    git(&path, &["config", "user.email", "me@example.com"]);
    let remote = d.path().join("remote.git");
    assert!(Command::new("git")
        .args(["clone", "-q", "--bare"])
        .arg(&path)
        .arg(&remote)
        .status()
        .unwrap()
        .success());
    git(
        &path,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    git(&path, &["push", "-q", "origin", "main"]);
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Shared idea"}),
    );
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Other idea"}),
    );
    api(&home, "reserve", json!({"project":"trial","id":"T-1"}));
    let log = Command::new("git")
        .args(["log", "-1", "--format=%s", "main"])
        .current_dir(&remote)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&log.stdout).trim(), "Reserve T-1");
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(item["record"]["reserved_by"], "me");
    // Another machine's reservation arrives by pull; this machine may not plan or reserve it.
    let other = d.path().join("other");
    assert!(Command::new("git")
        .args(["clone", "-q"])
        .arg(&remote)
        .arg(&other)
        .status()
        .unwrap()
        .success());
    let file = other.join(".factory/items/T-2.md");
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\n---\n", "\nreserved_by: them\n---\n");
    std::fs::write(&file, text).unwrap();
    git(
        &other,
        &[
            "-c",
            "user.name=them",
            "-c",
            "user.email=t@t",
            "commit",
            "-qam",
            "Reserve T-2",
        ],
    );
    git(&other, &["push", "-q", "origin", "main"]);
    assert_eq!(
        request(&home, "reserve", json!({"project":"trial","id":"T-2"}))["ok"],
        false
    );
    assert_eq!(
        request(&home, "approve_idea", json!({"project":"trial","id":"T-2"}))["ok"],
        false
    );
    // A push race leaves no local reservation commit behind.
    git(
        &other,
        &[
            "-c",
            "user.name=them",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "elsewhere",
        ],
    );
    let hook = remote.join("hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let head = |p: &Path| {
        String::from_utf8(
            Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(p)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
    };
    let before = head(&path);
    assert_eq!(
        request(
            &home,
            "reserve",
            json!({"project":"trial","id":"T-1","release":true})
        )["ok"],
        false
    );
    assert_eq!(head(&path), before);
    std::fs::remove_file(&hook).unwrap();
    api(
        &home,
        "reserve",
        json!({"project":"trial","id":"T-2","release":true}),
    );
    assert!(
        api(&home, "item", json!({"project":"trial","id":"T-2"}))["record"]["reserved_by"]
            .is_null()
    );
}
#[test]
fn an_approved_subscription_stage_retries_and_repairs_up_to_the_owners_attempt_setting() {
    let d = tempfile::tempdir().unwrap();
    let bad = json!({"done_when":["Result is tested"],"steps":[{"n":1,"title":"Implement","effort":"S","irreversible":null,"bogus":1}]});
    let home = d.path().join("home");
    let path = d.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    api(
        &home,
        "write_machine_config",
        json!({"autonomy":"split","agents":{"brain":{"adapter":stage_adapter(&d.path().join("brain"),bad),"accounts":["sub"]}},
            "accounts":{"sub":{"billing":"subscription"}},"limits":{"max_parallel_runs":1,"verify_tries":3}}),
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
    let queued = api(&home, "approve_idea", json!({"project":"trial","id":"T-1"}));
    let run = wait_stage(&home, &queued["run"]);
    assert_eq!(run["status"], "needs_owner", "{run}");
    assert_eq!(
        run["account"], "sub",
        "the owner's click may use the subscription"
    );
    assert_eq!(
        run["tries"], 3,
        "subscription repair uses the configured attempts: {run}"
    );
    let failed = api(&home, "needs_you", json!({}));
    assert!(
        failed
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "failed"),
        "an owner-started failure is shown at once: {failed}"
    );
}
#[test]
fn status_check_marks_work_built_only_after_owner_approval() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let path = d.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    let output =
        json!({"done":[{"id":"T-1","step":null,"evidence":"README.md already says Trial"}]});
    api(
        &home,
        "write_machine_config",
        json!({"agents":{"checker":{"adapter":setup_stage(d.path(),output),"accounts":["test"]}},"accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":1}}),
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
        json!({"project":"trial","title":"Done by hand"}),
    );
    let queued = api(&home, "check_status", json!({"project":"trial"}));
    let run = wait_stage(&home, &queued["run"]);
    assert_eq!(run["status"], "merged", "{run}");
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(
        item["record"]["status"], "idea",
        "nothing changes before approval"
    );
    let needs = api(&home, "needs_you", json!({}));
    let proposal = needs
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == "status")
        .unwrap();
    api(
        &home,
        "answer",
        json!({"id":proposal["id"],"answer":"approve","approved":[0]}),
    );
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(item["record"]["status"], "built");
    let log = std::process::Command::new("git")
        .args(["log", "-1", "--format=%B"])
        .current_dir(&path)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&log.stdout).contains("T-1: README.md already says Trial"));
}

#[test]
fn asking_again_replaces_a_stopped_owner_stage() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let path = d.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    api(
        &home,
        "write_machine_config",
        json!({"agents":{"checker":{"adapter":setup_stage(d.path(),json!({"done":[]})),"accounts":["test"]}},"accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":1}}),
    );
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    // The project stays paused, so the first request waits; a queued one still refuses a double click.
    let first = api(&home, "check_status", json!({"project":"trial"}));
    assert_eq!(
        request(&home, "check_status", json!({"project":"trial"}))["ok"],
        false
    );
    // The owner stops it: asking again now replaces it.
    rusqlite::Connection::open(home.join("state.db"))
        .unwrap()
        .execute(
            "UPDATE run SET status='interrupted' WHERE id=?1",
            [first["run"].as_i64().unwrap()],
        )
        .unwrap();
    let second = api(&home, "check_status", json!({"project":"trial"}));
    assert_ne!(first["run"], second["run"]);
    let runs = api(&home, "runs", json!({}));
    let status = |id: &Value| {
        runs.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == *id)
            .unwrap()["status"]
            .clone()
    };
    assert_eq!(status(&first["run"]), "cancelled", "{runs}");
    assert_ne!(status(&second["run"]), "cancelled", "{runs}");
}

#[test]
fn undo_reverts_a_merged_step_through_the_queue_and_reopens_it() {
    let d = tempfile::tempdir().unwrap();
    let adapter = setup_worker(d.path());
    let (home, project, _daemon) = approved_step(d.path(), &adapter);
    api(&home, "resume", json!({"project":"trial"}));
    let build = build_run(&home, |r| r["status"] == "merged");
    let run_id = build["id"].as_i64().unwrap();
    let branch = build["branch"].as_str().unwrap().to_string();
    assert!(project.join("result.txt").exists());
    let before = holt::git::git(&project, &["rev-parse", "main"]).unwrap();
    api(&home, "pause", json!({"project":"trial"}));
    let undo = api(
        &home,
        "undo_run",
        json!({"id":run_id,"reason":"shipped a regression"}),
    );
    let undo_id = undo["run"].clone();
    build_run(&home, |r| r["id"] == undo_id && r["status"] == "merged");
    assert!(!project.join("result.txt").exists());
    let log = holt::git::git(
        &project,
        &["log", "--format=%s", &format!("{}..main", before.trim())],
    )
    .unwrap();
    assert!(
        log.lines().any(|line| line.starts_with("Revert \"T-1/1:")),
        "{log}"
    );
    assert_eq!(
        log.lines().count(),
        2,
        "only revert and finish crossed main: {log}"
    );
    let record = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(record["record"]["status"], "building");
    assert_eq!(record["record"]["steps"][0]["status"], "planned");
    let log_path = format!(".factory/work/{}.md", branch.replace('/', "-"));
    let work = holt::git::git(&project, &["show", &format!("main:{log_path}")]).unwrap();
    assert!(
        work.contains(&format!("Owner: undo {run_id}: shipped a regression")),
        "{work}"
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let history = api(&home, "health", json!({"project":"trial"}))["history"]
            .as_array()
            .unwrap()
            .clone();
        let latest = history
            .iter()
            .find(|m| m["name"] == "revert_rate")
            .and_then(|m| m["value"].as_f64());
        if latest == Some(0.5) {
            break;
        }
        assert!(Instant::now() < deadline, "{history:?}");
        std::thread::sleep(Duration::from_millis(25));
    }
    api(&home, "resume", json!({"project":"trial"}));
    let undo_id_num = undo_id.as_i64().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let runs = api(&home, "runs", json!({}));
        let picked = runs.as_array().unwrap().iter().any(|r| {
            r["stage"] == "build" && r["step"] == 1 && r["id"].as_i64().unwrap_or(0) > undo_id_num
        });
        if picked {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the scheduler did not pick the reopened step up again: {runs}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn undo_conflict_opens_needs_you_and_leaves_main_unchanged() {
    let d = tempfile::tempdir().unwrap();
    let adapter = setup_worker(d.path());
    let (home, project, _daemon) = approved_step(d.path(), &adapter);
    api(&home, "resume", json!({"project":"trial"}));
    let build = build_run(&home, |r| r["status"] == "merged");
    let run_id = build["id"].as_i64().unwrap();
    api(&home, "pause", json!({"project":"trial"}));
    std::fs::write(project.join("result.txt"), "later change\n").unwrap();
    git(
        &project,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qam",
            "Later change to the same lines",
        ],
    );
    let before = holt::git::git(&project, &["rev-parse", "main"]).unwrap();
    let undo = api(
        &home,
        "undo_run",
        json!({"id":run_id,"reason":"the step was wrong"}),
    );
    let undo_id = undo["run"].as_i64().unwrap();
    assert_eq!(
        holt::git::git(&project, &["rev-parse", "main"]).unwrap(),
        before
    );
    assert_eq!(
        std::fs::read_to_string(project.join("result.txt")).unwrap(),
        "later change\n"
    );
    let needs = api(&home, "needs_you", json!({}));
    let conflict = needs
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["kind"] == "health" && n["payload"]["original"].as_i64() == Some(run_id))
        .unwrap();
    assert_eq!(conflict["payload"]["run"].as_i64(), Some(undo_id));
    assert!(
        conflict["payload"]["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file == "result.txt"),
        "{conflict}"
    );
    assert!(
        conflict["payload"]["report"]
            .as_str()
            .unwrap()
            .contains(&run_id.to_string()),
        "{conflict}"
    );
    let record = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(record["record"]["status"], "built");
    assert_eq!(record["record"]["steps"][0]["status"], "built");
    // Once the conflicting later change is resolved, the same undo can run again.
    std::fs::write(project.join("result.txt"), "built\n").unwrap();
    git(
        &project,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qam",
            "Restore the merged result",
        ],
    );
    let retry = api(
        &home,
        "undo_run",
        json!({"id":run_id,"reason":"retry the same undo"}),
    );
    let retry_id = retry["run"].as_i64().unwrap();
    build_run(&home, |r| {
        r["id"].as_i64() == Some(retry_id) && r["status"] == "merged"
    });
    assert!(!project.join("result.txt").exists());
}

#[test]
fn a_failed_undo_can_be_retried_once_its_cause_is_fixed() {
    let d = tempfile::tempdir().unwrap();
    let adapter = setup_worker(d.path());
    let (home, project, _daemon) = approved_step(d.path(), &adapter);
    api(&home, "resume", json!({"project":"trial"}));
    let build = build_run(&home, |r| r["status"] == "merged");
    let run_id = build["id"].as_i64().unwrap();
    assert!(project.join("result.txt").exists());
    api(&home, "pause", json!({"project":"trial"}));
    // A check that fails while a blocker exists on main: the undo's verification cannot pass.
    let config_path = project.join(".factory/config.yaml");
    let config = std::fs::read_to_string(&config_path).unwrap();
    std::fs::write(
        &config_path,
        config.replacen(
            "quick: []",
            "quick: [{name: no blocker, run: 'test ! -e blocker.txt'}]",
            1,
        ),
    )
    .unwrap();
    std::fs::write(project.join("blocker.txt"), "blocked\n").unwrap();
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
            "Add a blocker",
        ],
    );
    let first = api(
        &home,
        "undo_run",
        json!({"id":run_id,"reason":"first attempt"}),
    );
    let first_id = first["run"].as_i64().unwrap();
    build_run(&home, |r| {
        r["id"].as_i64() == Some(first_id) && r["status"] == "needs_owner"
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let needs = api(&home, "needs_you", json!({}));
        if needs
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "failed" && n["payload"]["run"].as_i64() == Some(first_id))
        {
            break;
        }
        assert!(Instant::now() < deadline, "{needs}");
        std::thread::sleep(Duration::from_millis(25));
    }
    // Fix the cause and retry: the failed undo is replaced rather than blocking forever.
    std::fs::remove_file(project.join("blocker.txt")).unwrap();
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
            "Remove the blocker",
        ],
    );
    let second = api(
        &home,
        "undo_run",
        json!({"id":run_id,"reason":"after the fix"}),
    );
    let second_id = second["run"].as_i64().unwrap();
    build_run(&home, |r| {
        r["id"].as_i64() == Some(second_id) && r["status"] == "merged"
    });
    assert!(!project.join("result.txt").exists());
    let runs = api(&home, "runs", json!({}));
    let first_run = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"].as_i64() == Some(first_id))
        .unwrap();
    assert_eq!(first_run["status"], "cancelled", "{runs}");
    let needs = api(&home, "needs_you", json!({}));
    assert!(
        !needs
            .as_array()
            .unwrap()
            .iter()
            .any(|n| { n["kind"] == "failed" && n["payload"]["run"].as_i64() == Some(first_id) }),
        "{needs}"
    );
}

#[test]
fn an_owner_idea_gets_a_take_and_any_record_can_be_asked_about() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let path = d.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    let machine = |dir: &Path, output: Value| {
        std::fs::create_dir_all(dir).unwrap();
        json!({"agents":{"cheap":{"adapter":setup_stage(dir,output),"accounts":["test"],"stages":["build"]}},
            "accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":1}})
    };
    let take = json!({"fit":"Fits the direction","overlaps":[],"effort":"S","risks":["None"],"rewrite":"Add a result file."});
    api(
        &home,
        "write_machine_config",
        machine(&d.path().join("take"), take),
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
        json!({"project":"trial","title":"Result file","body":"Write it.","take":true}),
    );
    let runs = api(&home, "runs", json!({}));
    let queued = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["stage"] == "take")
        .expect("a take is queued for an owner idea")["id"]
        .clone();
    // The take runs on the build route: the cheap model, never a frontier default.
    let run = wait_stage(&home, &queued);
    assert_eq!(run["status"], "merged", "{run}");
    assert_eq!(run["agent"], "cheap");
    let answers = api(&home, "answers", json!({"project":"trial"}));
    assert_eq!(answers[0]["target"], "item:T-1");
    assert_eq!(answers[0]["answer"]["rewrite"], "Add a result file.");
    let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(item["record"]["status"], "idea", "a take changes no record");

    let answer = json!({"answer":"It waits for your Build click."});
    api(
        &home,
        "write_machine_config",
        machine(&d.path().join("ask"), answer),
    );
    let asked = api(
        &home,
        "ask",
        json!({"project":"trial","target":"item:T-1","question":"Why is nothing running?"}),
    );
    assert_eq!(wait_stage(&home, &asked["run"])["status"], "merged");
    let answers = api(&home, "answers", json!({"project":"trial"}));
    let row = answers
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["stage"] == "ask")
        .unwrap();
    assert_eq!(row["question"], "Why is nothing running?");
    assert_eq!(row["answer"]["answer"], "It waits for your Build click.");
    assert_eq!(row["frontier"], false);
    // Only known surfaces can be asked about, and doc paths stay inside docs/.
    for target in ["item:T-9", "doc:../secret.md", "elsewhere:1"] {
        let reply = request(
            &home,
            "ask",
            json!({"project":"trial","target":target,"question":"?"}),
        );
        assert!(reply.get("error").is_some(), "{target}: {reply}");
    }
}

#[test]
fn escalating_a_failed_step_retries_it_on_the_plan_route_as_an_owner_action() {
    let dir = tempfile::tempdir().unwrap();
    let (home, _project, _daemon) = start_diagnosis_trial(
        dir.path(),
        json!({"cause":"step","explanation":"unused","action":"retry"}),
    );
    let (run, need) = inject_failed_run(&home, "t-1/1-write-result");
    api(
        &home,
        "answer",
        json!({"id":need,"answer":"retry","escalate":true,"note":"Escalated"}),
    );
    let request: Value = serde_json::from_str(
        &std::fs::read_to_string(home.join("requests").join(format!("{run}.json"))).unwrap(),
    )
    .unwrap();
    assert_eq!(request["route"], "plan");
    let db = rusqlite::Connection::open(home.join("state.db")).unwrap();
    let (force, status): (bool, String) = db
        .query_row(
            "SELECT force_start,status FROM run WHERE id=?1",
            [run],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(force, "escalation is an owner action");
    // No agent in this trial may run the plan route, so the step waits rather than falling back to build.
    assert_ne!(status, "running");
    std::thread::sleep(Duration::from_millis(200));
    let agent: Option<String> = db
        .query_row("SELECT agent FROM run WHERE id=?1", [run], |r| r.get(0))
        .unwrap();
    assert_eq!(
        agent.as_deref(),
        Some("worker"),
        "not re-dispatched to the build worker"
    );
}

#[test]
fn undo_refuses_a_run_replaced_by_a_newer_merge() {
    let d = tempfile::tempdir().unwrap();
    let adapter = setup_worker(d.path());
    let (home, project, _daemon) = approved_step(d.path(), &adapter);
    api(&home, "resume", json!({"project":"trial"}));
    let build = build_run(&home, |r| r["status"] == "merged");
    let run_id = build["id"].as_i64().unwrap();
    api(&home, "pause", json!({"project":"trial"}));
    let undo = api(
        &home,
        "undo_run",
        json!({"id":run_id,"reason":"first undo"}),
    );
    let undo_id = undo["run"].as_i64().unwrap();
    build_run(&home, |r| {
        r["id"].as_i64() == Some(undo_id) && r["status"] == "merged"
    });
    api(&home, "resume", json!({"project":"trial"}));
    let rebuilt = build_run(&home, |r| {
        r["status"] == "merged" && r["id"].as_i64().unwrap_or(0) > undo_id
    });
    assert!(
        rebuilt["id"].as_i64().unwrap() > undo_id,
        "the reopened step should merge again: {rebuilt}"
    );
    api(&home, "pause", json!({"project":"trial"}));
    let before = holt::git::git(&project, &["rev-parse", "main"]).unwrap();
    let retry = request(
        &home,
        "undo_run",
        json!({"id":run_id,"reason":"undo the old run again"}),
    );
    assert_eq!(retry["ok"], false, "{retry}");
    assert!(
        retry["error"]
            .as_str()
            .unwrap_or("")
            .contains("a newer run of this step has already merged"),
        "{retry}"
    );
    assert_eq!(
        holt::git::git(&project, &["rev-parse", "main"]).unwrap(),
        before
    );
    let record = api(&home, "item", json!({"project":"trial","id":"T-1"}));
    assert_eq!(record["record"]["status"], "built");
    assert_eq!(record["record"]["steps"][0]["status"], "built");
}

#[test]
fn the_project_can_be_asked_about_and_a_changed_direction_is_reported_and_approved() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let path = d.path().join("trial");
    repo(&path);
    let _daemon = start(&home);
    let dir = d.path().join("ask");
    std::fs::create_dir_all(&dir).unwrap();
    let answer = json!({"answer":"Start an idea from Next."});
    api(
        &home,
        "write_machine_config",
        json!({"agents":{"cheap":{"adapter":setup_stage(&dir,answer),"accounts":["test"],"stages":["build"]}},
            "accounts":{"test":{}},"limits":{"max_parallel_runs":1,"verify_tries":1}}),
    );
    api(&home, "add_project", json!({"path":path,"name":"trial"}));
    let reply = request(&home, "approve_direction", json!({"project":"trial"}));
    assert!(reply.get("error").is_some(), "{reply}");
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    let approved = |home: &Path| {
        api(home, "status", json!({}))["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "trial")
            .unwrap()["direction_approved"]
            .clone()
    };
    assert_eq!(approved(&home), true);
    // The project stays paused: a question still runs (questions change no records).
    let asked = api(
        &home,
        "ask",
        json!({"project":"trial","target":"project:trial","question":"What should happen next?"}),
    );
    assert_eq!(wait_stage(&home, &asked["run"])["status"], "merged");
    let answers = api(&home, "answers", json!({"project":"trial"}));
    let row = answers
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["target"] == "project:trial")
        .unwrap();
    assert_eq!(row["answer"]["answer"], "Start an idea from Next.");
    let other = request(
        &home,
        "ask",
        json!({"project":"trial","target":"project:other","question":"?"}),
    );
    assert!(other.get("error").is_some(), "{other}");
    let direction = path.join(".factory/direction.md");
    std::fs::write(
        &direction,
        std::fs::read_to_string(&direction).unwrap() + "\n",
    )
    .unwrap();
    assert_eq!(approved(&home), false);
    api(&home, "approve_direction", json!({"project":"trial"}));
    assert_eq!(approved(&home), true);
}
#[test]
fn one_click_runs_an_items_chain_with_one_review_of_the_whole_item() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let project = d.path().join("trial");
    repo(&project);
    let worker = setup_worker(d.path());
    // Each step writes its own file, so the single review must see both.
    let script = d.path().join("worker.sh");
    let body = std::fs::read_to_string(&script)
        .unwrap()
        .replacen("printf 'built\\n' > result.txt\n", "", 1)
        .replacen(
            "branch=$(printf '%s' \"$full\" | tr / -)\n",
            "branch=$(printf '%s' \"$full\" | tr / -)\nprintf 'built\\n' > result-$step.txt\n",
            1,
        );
    assert!(body.contains("result-$step.txt"), "{body}");
    std::fs::write(&script, body).unwrap();
    let _daemon = start(&home);
    // Hold dispatch until the owner's click so the chain's trigger is deterministic.
    api(
        &home,
        "write_machine_config",
        json!({"autonomy":"split","agents":{"fake":{"adapter":worker,"accounts":["test"],"enabled":false}},"accounts":{"test":{"billing":"subscription","windows":["5h"],"guess":{"5h":2000000}}},"limits":{"max_parallel_runs":1}}),
    );
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    api(
        &home,
        "new_item",
        json!({"project":"trial","title":"Two steps","kind":"plan"}),
    );
    let text="---\nid: T-1\ntitle: Two steps\nkind: plan\nstatus: planned\nimpact: H\neffort: S\nsource: owner\ndone_when: [both results exist]\nsteps:\n  - { n: 1, title: First, effort: S, status: planned }\n  - { n: 2, title: Second, effort: S, status: planned }\n---\nWrite both.\n";
    api(
        &home,
        "write_item",
        json!({"project":"trial","id":"T-1","text":text}),
    );
    api(&home, "resume", json!({"project":"trial"}));
    let deadline = Instant::now() + Duration::from_secs(15);
    let first = loop {
        let runs = api(&home, "runs", json!({}));
        if let Some(r) = runs
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["status"] == "queued")
        {
            break r["id"].clone();
        }
        assert!(Instant::now() < deadline, "{runs}");
        std::thread::sleep(Duration::from_millis(30));
    };
    api(&home, "start_run", json!({"id":first}));
    api(
        &home,
        "set_agent_enabled",
        json!({"name":"fake","enabled":true}),
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    let runs = loop {
        let item = api(&home, "item", json!({"project":"trial","id":"T-1"}));
        let runs = api(&home, "runs", json!({}));
        if item["record"]["status"] == "built" {
            break runs;
        }
        assert!(Instant::now() < deadline, "{runs}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let runs = runs.as_array().unwrap();
    assert!(runs.iter().all(|r| r["owner_started"] == true), "{runs:?}");
    let reviews: Vec<_> = runs.iter().filter(|r| r["stage"] == "review").collect();
    assert_eq!(reviews.len(), 1, "{runs:?}");
    let request: Value = serde_json::from_str(
        &std::fs::read_to_string(home.join(format!("requests/{}.json", reviews[0]["id"]))).unwrap(),
    )
    .unwrap();
    let diff = request["diff"].as_str().unwrap();
    assert!(
        diff.contains("result-1.txt") && diff.contains("result-2.txt"),
        "{diff}"
    );
}
#[test]
fn start_answers_at_once_and_a_red_check_keeps_the_project_paused_with_a_reason() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let project = d.path().join("trial");
    repo(&project);
    std::fs::create_dir_all(project.join(".factory")).unwrap();
    std::fs::write(
        project.join(".factory/config.yaml"),
        "checks: {quick: [{name: slow red, run: 'sleep 1; false'}], standard: [{extends: quick}]}\n",
    )
    .unwrap();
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
            "red check",
        ],
    );
    let _daemon = start(&home);
    api(&home, "add_project", json!({"path":project,"name":"trial"}));
    let needs = api(&home, "needs_you", json!({}));
    api(
        &home,
        "answer",
        json!({"id":needs[0]["id"],"answer":"approve"}),
    );
    let clicked = Instant::now();
    for _ in 0..2 {
        assert_eq!(
            request(&home, "resume", json!({"project":"trial"}))["ok"],
            true
        );
    }
    assert!(
        clicked.elapsed() < Duration::from_secs(1),
        "Start waited for the checks"
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    let events = loop {
        let events = api(&home, "events", json!({}));
        if events
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "start_refused")
        {
            break events;
        }
        assert!(Instant::now() < deadline, "{events}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let starts = events
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "starting")
        .count();
    assert_eq!(
        starts, 1,
        "a second click while checking starts nothing: {events}"
    );
    assert_eq!(api(&home, "projects", json!({}))[0]["paused"], true);
}
#[test]
fn prioritise_skips_scores_for_non_ideas_and_a_failed_batch_can_be_parked() {
    let d = tempfile::tempdir().unwrap();
    let scores = json!({"items":[{"id":"T-1","impact":"H","effort":"S","pillar":null,"duplicate_of":null},
        {"id":"T-2","impact":"L","effort":"S","pillar":null,"duplicate_of":null}]});
    let agents = json!({"scorer":{"adapter":stage_adapter(&d.path().join("scorer"),scores),"accounts":["test"]}});
    let (home, path, _daemon) = stage_project(d.path(), agents);
    for (title, kind) in [("An idea", "idea"), ("Planned work", "plan")] {
        api(
            &home,
            "new_item",
            json!({"project":"trial","title":title,"kind":kind}),
        );
    }
    api(&home, "resume", json!({"project":"trial"}));
    let run = api(&home, "prioritise", json!({"project":"trial"}));
    let first = wait_stage(&home, &run["run"]);
    assert_eq!(first["status"], "merged", "{first}");
    let planned = std::fs::read_to_string(path.join(".factory/items/T-2.md")).unwrap();
    assert!(!planned.contains("impact: L"), "{planned}");

    // A batch that still fails (an unknown id) leaves a card that Park closes by dropping the run.
    let bad = json!({"items":[{"id":"T-404","impact":"H","effort":"S","pillar":null,"duplicate_of":null}]});
    stage_adapter(&d.path().join("scorer"), bad);
    let run = api(&home, "prioritise", json!({"project":"trial"}));
    assert_eq!(wait_stage(&home, &run["run"])["status"], "needs_owner");
    let needs = api(&home, "needs_you", json!({}));
    let card = needs
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["item"] == "@prioritise")
        .unwrap();
    api(
        &home,
        "answer",
        json!({"id":card["id"],"answer":"park","note":"not now"}),
    );
    let runs = api(&home, "runs", json!({}));
    let parked = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == run["run"])
        .unwrap();
    assert_eq!(parked["status"], "cancelled", "{runs}");
}
