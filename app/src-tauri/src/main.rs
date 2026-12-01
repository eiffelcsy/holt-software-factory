#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use serde_json::Value;
use std::{path::PathBuf, process::Command};
use tauri::{Emitter, Manager};
#[tauri::command]
async fn api(method: String, params: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        holt::api::call(&method, params).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}
fn binary(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let resource = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("bin/holt");
    if resource.exists() {
        return Ok(resource);
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/release/holt");
    if dev.exists() {
        return Ok(dev);
    }
    Err("Bundled foreman is missing".into())
}
#[tauri::command]
async fn start_foreman(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move||{
        let binary=binary(&app)?;
        let bin=binary.parent().ok_or("binary folder missing")?;
        let path=std::env::var("PATH").unwrap_or_default();
        let home=std::env::var("HOME").map_err(|e|e.to_string())?;
        let app_codex="/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS";
        let path=format!("{}:{home}/.cargo/bin:{home}/.local/bin:/usr/local/bin:/opt/homebrew/bin:{app_codex}:{path}",bin.display());
        let out=Command::new(&binary).args(["foreman","install"]).env("PATH",path).output().map_err(|e|e.to_string())?;
        if !out.status.success(){return Err(String::from_utf8_lossy(&out.stderr).into_owned());}
        for _ in 0..50 {if holt::api::call("status",serde_json::json!({})).is_ok(){return Ok(());}std::thread::sleep(std::time::Duration::from_millis(100));}
        Err("Foreman did not start; check ~/.holt/foreman.log".into())
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn subscribe(app: tauri::AppHandle) {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        let mut cursor = 0i64;
        loop {
            if let Ok(home) = holt::config::home() {
                if let Ok(mut stream) =
                    std::os::unix::net::UnixStream::connect(home.join("holt.sock"))
                {
                    let request =
                        serde_json::json!({"id":1,"method":"subscribe","params":{"after":cursor}});
                    if writeln!(stream, "{request}").is_ok() {
                        for line in BufReader::new(stream).lines() {
                            let Ok(line) = line else {
                                break;
                            };
                            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                                if let Some(event) = v.get("event") {
                                    cursor = event["id"].as_i64().unwrap_or(cursor);
                                    let _ = app.emit("holt://event", event);
                                    if let Ok(needs) =
                                        holt::api::call("needs_you", serde_json::json!({}))
                                    {
                                        if let Some(tray) = app.tray_by_id("factory") {
                                            let count = needs.as_array().map_or(0, Vec::len);
                                            let title = if count > 0 {
                                                format!("Holt · {count}")
                                            } else {
                                                "Holt".into()
                                            };
                                            let _ = tray.set_title(Some(&title));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}
fn show_main(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            use tauri::{
                menu::{Menu, MenuItem},
                tray::TrayIconBuilder,
            };
            let show =
                MenuItem::with_id(app, "show", "Show Holt", true, Some("CmdOrCtrl+Shift+H"))?;
            let pause = MenuItem::with_id(app, "pause", "Pause all projects", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Holt", true, Some("CmdOrCtrl+Q"))?;
            let menu = Menu::with_items(app, &[&show, &pause, &quit])?;
            TrayIconBuilder::with_id("factory")
                .title("Holt")
                .tooltip("Holt software factory")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main(app),
                    "pause" => {
                        let app = app.clone();
                        std::thread::spawn(move || {
                            if let Err(error) = holt::api::call("pause", serde_json::json!({})) {
                                let _ = app.emit("holt://error", error.to_string());
                            }
                        });
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![api, start_foreman, subscribe])
        .run(tauri::generate_context!())
        .expect("Holt could not start");
}
