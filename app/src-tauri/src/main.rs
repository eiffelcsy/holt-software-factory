#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use serde_json::Value;
use std::{path::PathBuf, process::Command};
use tauri::{Emitter, Manager};
#[tauri::command]
fn show_main_now(app: tauri::AppHandle) {
    show_main(&app);
}
#[tauri::command]
async fn pick_folder() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "macos")]
        {
            let out = Command::new("osascript")
                .args([
                    "-e",
                    "POSIX path of (choose folder with prompt \"Choose a project folder for Holt\")",
                ])
                .output()
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                // User cancelled dialog (exit code 1, -128)
                return Ok(None);
            }
            let chosen = String::from_utf8_lossy(&out.stdout)
                .trim()
                .trim_end_matches('/')
                .to_string();
            Ok((!chosen.is_empty()).then_some(chosen))
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(None)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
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
fn resolve_user_path(bin: &std::path::Path) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    // Capture the user's real login-shell PATH with a strict 3s timeout and sentinel markers
    // so interactive shell prompts or MOTDs can never hang launch or corrupt PATH.
    let login_path = (|| -> Option<String> {
        let mut child = Command::new(&shell)
            .args([
                "-lic",
                "printf '__HOLT_PATH_START__%s__HOLT_PATH_END__' \"$PATH\"",
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            match child.try_wait() {
                Ok(Some(st)) if st.success() => break,
                Ok(Some(_)) => return None,
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let out = child.wait_with_output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let after = text.split("__HOLT_PATH_START__").nth(1)?;
        let raw = after.split("__HOLT_PATH_END__").next()?.trim();
        (!raw.is_empty()).then(|| raw.to_string())
    })()
    .unwrap_or_else(|| std::env::var("PATH").unwrap_or_default());
    let app_codex = "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS";
    let agy_bin = format!("{home}/.gemini/antigravity/bin:{home}/Library/Application Support/Antigravity/bin");
    format!(
        "{}:{home}/.cargo/bin:{home}/.local/bin:/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:{app_codex}:{agy_bin}:{login_path}",
        bin.display()
    )
}
fn install_and_start_foreman(app: &tauri::AppHandle) -> Result<(), String> {
    let binary = binary(app)?;
    let bin = binary.parent().ok_or("binary folder missing")?;
    let path = resolve_user_path(bin);
    let out = Command::new(&binary)
        .args(["foreman", "install"])
        .env("PATH", path)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    for _ in 0..50 {
        if holt::api::call("status", serde_json::json!({})).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("Foreman did not start; check ~/.holt/foreman.log".into())
}
#[tauri::command]
async fn start_foreman(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || install_and_start_foreman(&app))
        .await
        .map_err(|e| e.to_string())?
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
                                            let tooltip = if count > 0 {
                                                format!("Holt — {count} waiting")
                                            } else {
                                                "Holt".into()
                                            };
                                            let _ = tray.set_title(None::<&str>);
                                            let _ = tray.set_tooltip(Some(&tooltip));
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
#[tauri::command]
fn open_main(app: tauri::AppHandle, project: Option<String>, item: Option<String>) {
    show_main(&app);
    if let Some(popover) = app.get_webview_window("popover") {
        let _ = popover.hide();
    }
    let _ = app.emit_to(
        "main",
        "holt://navigate",
        serde_json::json!({"project":project,"item":item}),
    );
}
fn tray_image() -> tauri::image::Image<'static> {
    // Exact Holt mark from app/src/main.js (`viewBox="0 0 32 32"`):
    // M6 5v22 m20-22v22 M6 16h20 M11 5v8 m10 6v8 (rendered at 32x32 Retina template).
    let mut rgba = vec![0; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let left_bar = (5..=26).contains(&y) && (5..=7).contains(&x);
            let right_bar = (5..=26).contains(&y) && (24..=26).contains(&x);
            let crossbar = (15..=17).contains(&y) && (5..=26).contains(&x);
            let top_inner = (5..=12).contains(&y) && (10..=12).contains(&x);
            let bottom_inner = (19..=26).contains(&y) && (19..=21).contains(&x);
            if left_bar || right_bar || crossbar || top_inner || bottom_inner {
                rgba[(y * 32 + x) * 4 + 3] = 255;
            }
        }
    }
    tauri::image::Image::new_owned(rgba, 32, 32)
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
            let open_next = MenuItem::with_id(app, "open_next", "Open Next", true, None::<&str>)?;
            let open_command =
                MenuItem::with_id(app, "open_command", "Open Command", true, None::<&str>)?;
            let pause = MenuItem::with_id(app, "pause", "Pause all projects", true, None::<&str>)?;
            let resume =
                MenuItem::with_id(app, "resume", "Resume all projects", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Holt", true, Some("CmdOrCtrl+Q"))?;
            let menu = Menu::with_items(
                app,
                &[&show, &open_next, &open_command, &pause, &resume, &quit],
            )?;
            tauri::WebviewWindowBuilder::new(
                app,
                "popover",
                tauri::WebviewUrl::App("index.html?popover=1".into()),
            )
            .title("Holt quick view")
            .inner_size(420., 560.)
            .resizable(false)
            .decorations(false)
            .visible(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .build()?;
            TrayIconBuilder::with_id("factory")
                .icon_templated(tray_image())
                .tooltip("Holt")
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let tauri::tray::TrayIconEvent::Click {
                        position,
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(pop) = app.get_webview_window("popover") {
                            if pop.is_visible().unwrap_or(false) {
                                let _ = pop.hide();
                            } else {
                                let scale = pop.scale_factor().unwrap_or(1.);
                                let mut x = (position.x - 210. * scale).max(0.);
                                if let Ok(Some(m)) = pop.current_monitor() {
                                    x = x.min(
                                        (m.position().x as f64 + m.size().width as f64
                                            - 420. * scale)
                                            .max(0.),
                                    );
                                }
                                let _ = pop.set_position(tauri::PhysicalPosition::new(
                                    x,
                                    position.y + 12. * scale,
                                ));
                                let _ = pop.show();
                                let _ = pop.set_focus();
                                let _ = app.emit_to("popover", "holt://refresh", ());
                            }
                        }
                    }
                })
                .tooltip("Holt software factory")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main(app),
                    "open_next" => {
                        show_main(app);
                        let _ = app.emit("holt://navigate", "next");
                    }
                    "open_command" => {
                        show_main(app);
                        let _ = app.emit("holt://navigate", "assistant");
                    }
                    "pause" => {
                        let app = app.clone();
                        std::thread::spawn(move || {
                            if let Err(error) = holt::api::call("pause", serde_json::json!({})) {
                                let _ = app.emit("holt://error", error.to_string());
                            }
                        });
                    }
                    "resume" => {
                        let app = app.clone();
                        std::thread::spawn(move || {
                            if let Err(error) = holt::api::call("resume", serde_json::json!({})) {
                                let _ = app.emit("holt://error", error.to_string());
                            }
                        });
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            show_main(app.handle());
            // Auto-start or upgrade the local foreman on launch if it isn't running or its build_id/version
            // differs from this Holt.app bundle, preventing stale-daemon `unknown method` errors.
            let boot_handle = app.handle().clone();
            std::thread::spawn(move || {
                let needs_restart = match holt::api::call("daemon_version", serde_json::json!({})) {
                    Ok(v) => {
                        v["version"].as_str() != Some(env!("CARGO_PKG_VERSION"))
                            || v["build_id"].as_str() != Some(holt::BUILD_ID)
                    }
                    Err(_) => true,
                };
                if needs_restart {
                    let _ = install_and_start_foreman(&boot_handle);
                    let _ = boot_handle.emit("holt://refresh", ());
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "popover" && matches!(event, tauri::WindowEvent::Focused(false)) {
                let _ = window.hide();
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            api,
            start_foreman,
            subscribe,
            open_main,
            show_main_now,
            pick_folder
        ])
        .build(tauri::generate_context!())
        .expect("Holt could not start")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show_main(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
