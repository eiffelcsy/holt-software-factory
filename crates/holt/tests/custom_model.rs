#![cfg(unix)] // Unix daemon fixture; provider HTTP policy tests also run natively on Windows.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::{Child, Command, Stdio},
    time::Duration,
};
struct Daemon(Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn request(home: &std::path::Path, method: &str, params: Value) -> Value {
    let mut stream = UnixStream::connect(home.join("holt.sock")).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    writeln!(
        stream,
        "{}",
        json!({"id":1,"method":method,"params":params})
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn ready(home: &std::path::Path) -> Child {
    std::fs::create_dir_all(home).unwrap();
    let daemon = Command::new(env!("CARGO_BIN_EXE_holt"))
        .args(["foreman", "run"])
        .env("HOLT_HOME", home)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while !home.join("holt.sock").exists() {
        assert!(std::time::Instant::now() < until, "daemon socket");
        std::thread::sleep(Duration::from_millis(20));
    }
    daemon
}

#[test]
fn custom_connection_rejects_insecure_or_credentialed_endpoints() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let _daemon = Daemon(ready(&home));
    for endpoint in [
        "http://api.example/v1/chat/completions",
        "https://user:pass@api.example/v1/chat/completions",
        "https://api.example/v1/chat/completions?token=secret",
    ] {
        let result = request(
            &home,
            "add_custom_model",
            json!({"name":"test","endpoint":endpoint,"model":"m","api_key":"test-secret","project":"x"}),
        );
        assert_eq!(result["ok"], false, "{endpoint}");
        let error = result["error"].as_str().unwrap();
        assert!(
            error.contains("HTTPS") || error.contains("credential"),
            "{error}"
        );
        assert!(!error.contains("test-secret"));
    }
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires interactive macOS Keychain approval"]
fn custom_route_edit_preserves_existing_stages() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(repo.join(".factory")).unwrap();
    std::fs::write(repo.join("README.md"), "Custom route fixture\n").unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["add", "."],
        vec![
            "-c",
            "user.name=test",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "initial",
        ],
    ] {
        assert!(Command::new("git")
            .args(args)
            .current_dir(&repo)
            .status()
            .unwrap()
            .success());
    }
    holt::records::init::run(&repo).unwrap();
    assert!(Command::new("git")
        .args(["add", "."])
        .current_dir(&repo)
        .status()
        .unwrap()
        .success());
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=t@t",
            "commit",
            "-qam",
            "initialize",
        ])
        .current_dir(&repo)
        .status()
        .unwrap();
    assert!(status.success());
    let _daemon = Daemon(ready(&home));
    let store = {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            match holt::state::Store::open(&home) {
                Ok(store) => break store,
                Err(error) if std::time::Instant::now() < deadline => {
                    eprintln!("waiting for daemon schema migration: {error:#}");
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => panic!("daemon schema migration did not settle: {error:#}"),
            }
        }
    };
    store
        .db
        .execute(
            "INSERT INTO project(name,path,approved_direction) VALUES('trial',?1,'fixture')",
            [repo.to_str().unwrap()],
        )
        .unwrap();
    drop(store);
    let route_path = repo.join(".factory/config.yaml");
    let text = std::fs::read_to_string(&route_path).unwrap();
    let mut config: serde_yaml_ng::Value = serde_yaml_ng::from_str(&text).unwrap();
    config["route"] = serde_yaml_ng::from_str("{build: [codex], review: [antigravity]}").unwrap();
    std::fs::write(&route_path, serde_yaml_ng::to_string(&config).unwrap()).unwrap();
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=t@t",
            "commit",
            "-qam",
            "route",
        ])
        .current_dir(&repo)
        .status()
        .unwrap();
    assert!(status.success());
    let result = request(
        &home,
        "add_custom_model",
        json!({
            "name":"route test",
            "endpoint":"https://api.example.test/v1/chat/completions",
            "model":"model-test",
            "api_key":"test-secret-key",
            "project":"trial",
            "route_project":true,
            "route_stage":"plan"
        }),
    );
    assert_eq!(result["ok"], true, "{result}");
    let project_config =
        holt::config::ProjectConfig::load(&repo).expect("project config after route edit");
    assert!(matches!(
        project_config.route.get("build"),
        Some(holt::config::AgentRoute::Agents(agents)) if agents == &vec!["codex".to_string()]
    ));
    assert!(matches!(
        project_config.route.get("review"),
        Some(holt::config::AgentRoute::Agents(agents)) if agents == &vec!["antigravity".to_string()]
    ));
    assert!(matches!(
        project_config.route.get("plan"),
        Some(holt::config::AgentRoute::Agents(agents)) if agents == &vec!["route-test".to_string()]
    ));
    assert_eq!(
        request(&home, "remove_custom_model", json!({"name":"route-test"}))["ok"],
        true
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires interactive macOS Keychain approval"]
fn custom_provider_base_url_stores_only_a_keychain_reference() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let _daemon = Daemon(ready(&home));
    let result = request(
        &home,
        "add_custom_model",
        json!({
            "name":format!("API fixture {}", std::process::id()),
            "base_url":"https://api.example.test/v1/",
            "model":"vendor/model-name",
            "api_key":"disposable-test-key-not-a-real-credential",
            "route_project":false
        }),
    );
    assert_eq!(result["ok"], true, "{result}");
    let agents = result["result"]["agents"].as_object().unwrap();
    let (id, agent) = agents.iter().next().unwrap();
    let reference = agent["secret_ref"].as_str().unwrap();
    let (service, account) = reference.split_once('/').unwrap();
    assert!(account.ends_with("/vendor/model-name"));
    assert!(holt::keychain::has(service, account));
    let config = std::fs::read_to_string(home.join("config.yaml")).unwrap();
    assert!(!config.contains("disposable-test-key"));
    assert!(!result.to_string().contains("disposable-test-key"));
    let encoded = service
        .strip_prefix("dev.holt.custom.v2.")
        .unwrap_or_else(|| service.strip_prefix("dev.holt.custom.").unwrap());
    let decoded = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        String::from_utf8(decoded).unwrap(),
        "https://api.example.test/v1/chat/completions"
    );
    assert_eq!(
        request(&home, "remove_custom_model", json!({"name":id}))["ok"],
        true
    );
    assert!(!holt::keychain::has(service, account));
}
