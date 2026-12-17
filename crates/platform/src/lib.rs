//! OS facilities shared by the engine and agent adapters; no provider policy.
use std::{
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[cfg(unix)]
pub use std::os::unix::process::CommandExt;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// Resolve Windows npm shims as well as executable CLIs, without shell interpolation.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let program = program.as_ref();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let found = find_executable(program).unwrap_or_else(|| PathBuf::from(program));
        let mut cmd = if found
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("ps1"))
        {
            let mut cmd = Command::new("powershell.exe");
            cmd.args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(found);
            cmd
        } else {
            Command::new(found)
        };
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW for background helpers.
        cmd
    }
    #[cfg(not(windows))]
    Command::new(program)
}

pub fn find_executable(program: impl AsRef<OsStr>) -> Option<PathBuf> {
    let program = Path::new(program.as_ref());
    let dirs: Vec<PathBuf> = if program.components().count() > 1 || program.is_absolute() {
        vec![PathBuf::new()]
    } else {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect()
    };
    for dir in dirs {
        let path = dir.join(program);
        #[cfg(not(windows))]
        if path.is_file() {
            return Some(path);
        }
        #[cfg(windows)]
        if path.extension().is_none() {
            for ext in ["exe", "com", "cmd", "bat", "ps1"] {
                let candidate = path.with_extension(ext);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        #[cfg(windows)]
        if path.extension().is_some() && path.is_file() {
            return Some(path);
        }
    }
    None
}

pub fn shell(text: &str) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = command(find_executable("pwsh").unwrap_or_else(|| "powershell.exe".into()));
        // Commands are an explicit owner/project shell request. Arguments elsewhere use Command.
        cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &format!("& {{ {text} }}; $holtOk=$?; if ($null -ne $LASTEXITCODE) {{ exit $LASTEXITCODE }}; if (-not $holtOk) {{ exit 1 }}")]);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = command("sh");
        cmd.args(["-c", text]);
        cmd
    }
}

pub fn open(target: impl AsRef<OsStr>) -> io::Result<()> {
    #[cfg(windows)]
    {
        command("explorer.exe").arg(target).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        command("open").arg(target).spawn()?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        command("xdg-open").arg(target).spawn()?;
    }
    Ok(())
}

pub fn kill_tree(pid: u32, force: bool) {
    #[cfg(unix)]
    unsafe {
        libc::kill(
            -(pid as i32),
            if force { libc::SIGKILL } else { libc::SIGTERM },
        );
    }
    #[cfg(windows)]
    {
        let _ = force;
        let _ = command("taskkill.exe")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

pub fn stdout_stdio() -> io::Result<Stdio> {
    #[cfg(unix)]
    {
        use std::os::fd::AsFd;
        Ok(Stdio::from(std::io::stdout().as_fd().try_clone_to_owned()?))
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;
        Ok(Stdio::from(
            std::io::stdout().as_handle().try_clone_to_owned()?,
        ))
    }
}

pub fn private_dir(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn directory_link(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        if std::os::windows::fs::symlink_dir(target, link).is_ok() {
            return Ok(());
        }
        // Junctions need no Developer Mode or administrator privilege.
        let destination =
            std::fs::canonicalize(link.parent().unwrap_or(Path::new(".")).join(target))?;
        let link = std::path::absolute(link)?;
        let text = format!(
            "\"mklink /J \"{}\" \"{}\"\"",
            link.display(),
            destination.display()
        );
        let output = command("cmd.exe")
            .args(["/d", "/s", "/c"])
            .raw_arg(text)
            .output()?;
        if output.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(
                String::from_utf8_lossy(&output.stderr).into_owned(),
            ))
        }
    }
}

pub fn stdin_byte(byte: &mut [u8; 1]) -> io::Result<usize> {
    #[cfg(unix)]
    {
        let n = unsafe { libc::read(libc::STDIN_FILENO, byte.as_mut_ptr().cast(), 1) };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{
            Storage::FileSystem::ReadFile,
            System::Console::{GetStdHandle, STD_INPUT_HANDLE},
        };
        let mut read = 0;
        if ReadFile(
            GetStdHandle(STD_INPUT_HANDLE),
            byte.as_mut_ptr(),
            1,
            &mut read,
            std::ptr::null_mut(),
        ) == 0
        {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(109) {
                Ok(0)
            } else {
                Err(err)
            }
        } else {
            Ok(read as usize)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_preserves_failures_and_arguments() {
        assert!(!shell("exit 7").status().unwrap().success());
        let out = shell("echo 'hello world'").output().unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("hello world"));
    }
}
