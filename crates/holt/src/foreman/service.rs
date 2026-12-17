//! Install the user service; no root privileges or network listener.
use anyhow::{ensure, Result};
use std::path::Path;
#[cfg(target_os = "macos")]
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
pub fn install(home: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        if crate::api::call_at(home, "status", serde_json::json!({})).is_ok() {
            return Ok(());
        }
        std::fs::create_dir_all(home)?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("foreman.log"))?;
        let child = holt_platform::command(std::env::current_exe()?)
            .args(["foreman", "run"])
            .env("HOLT_HOME", home)
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        let pid = child.id();
        crate::records::write_atomic(
            &home.join("foreman-process.json"),
            &serde_json::json!({"pid":pid, "identity":super::recovery::identity(pid)}).to_string(),
        )?;
        return Ok(());
    }
    #[cfg(unix)]
    {
        let executable = std::env::current_exe()?;
        let user_home = std::path::PathBuf::from(
            std::env::var_os("HOME").ok_or_else(|| anyhow::anyhow!("HOME required"))?,
        );
        let path_env = std::env::var("PATH").unwrap_or_default();
        #[cfg(target_os = "macos")]
        {
            let file = user_home.join("Library/LaunchAgents/dev.holt.foreman.plist");
            let text=format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>dev.holt.foreman</string><key>ProgramArguments</key><array><string>{}</string><string>foreman</string><string>run</string></array><key>EnvironmentVariables</key><dict><key>HOLT_HOME</key><string>{}</string><key>PATH</key><string>{}</string></dict><key>RunAtLoad</key><true/><key>KeepAlive</key><true/><key>StandardOutPath</key><string>{}/foreman.log</string><key>StandardErrorPath</key><string>{}/foreman.log</string></dict></plist>\n",xml(&executable.to_string_lossy()),xml(&home.to_string_lossy()),xml(&path_env),xml(&home.to_string_lossy()),xml(&home.to_string_lossy()));
            crate::records::write_atomic(&file, &text)?;
            let domain = format!("gui/{}", unsafe { libc::geteuid() });
            let _ = holt_platform::command("launchctl")
                .args(["bootout", &format!("{domain}/dev.holt.foreman")])
                .output();
            let status = holt_platform::command("launchctl")
                .arg("bootstrap")
                .arg(domain)
                .arg(file)
                .status()?;
            ensure!(status.success(), "launchctl bootstrap failed");
        }
        #[cfg(target_os = "linux")]
        {
            let file = user_home.join(".config/systemd/user/holt-foreman.service");
            let text=format!("[Unit]\nDescription=Holt foreman\n[Service]\nExecStart={} foreman run\nEnvironment=HOLT_HOME={}\nEnvironment=PATH={}\nRestart=on-failure\n[Install]\nWantedBy=default.target\n",executable.display(),home.display(),path_env);
            crate::records::write_atomic(&file, &text)?;
            ensure!(
                holt_platform::command("systemctl")
                    .args(["--user", "daemon-reload"])
                    .status()?
                    .success(),
                "systemd reload failed"
            );
            ensure!(
                holt_platform::command("systemctl")
                    .args(["--user", "enable", "--now", "holt-foreman.service"])
                    .status()?
                    .success(),
                "systemd enable failed"
            );
        }
        Ok(())
    }
}
pub fn uninstall() -> Result<()> {
    #[cfg(windows)]
    {
        let home = crate::config::home()?;
        let record: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(home.join("foreman-process.json"))?)?;
        ensure!(
            super::recovery::stop(
                record["pid"]
                    .as_u64()
                    .ok_or_else(|| anyhow::anyhow!("foreman pid missing"))? as u32,
                record["identity"].as_str()
            ),
            "foreman could not stop"
        );
        std::fs::remove_file(home.join("foreman-process.json"))?;
    }
    #[cfg(target_os = "macos")]
    {
        let status = holt_platform::command("launchctl")
            .args([
                "bootout",
                &format!("gui/{}/dev.holt.foreman", unsafe { libc::geteuid() }),
            ])
            .status()?;
        ensure!(status.success(), "launchctl bootout failed");
        let home = std::env::var("HOME")?;
        std::fs::remove_file(Path::new(&home).join("Library/LaunchAgents/dev.holt.foreman.plist"))?;
    }
    #[cfg(target_os = "linux")]
    {
        ensure!(
            holt_platform::command("systemctl")
                .args(["--user", "disable", "--now", "holt-foreman.service"])
                .status()?
                .success(),
            "systemd disable failed"
        );
        std::fs::remove_file(
            Path::new(&std::env::var("HOME")?).join(".config/systemd/user/holt-foreman.service"),
        )?;
    }
    Ok(())
}
