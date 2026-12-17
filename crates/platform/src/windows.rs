use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, Credentials::*, *},
    Storage::FileSystem::*,
    System::{Pipes::*, Threading::*},
};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

pub trait CommandExt {
    fn process_group(&mut self, _: i32) -> &mut Self;
    fn exec(&mut self) -> io::Error;
}
impl CommandExt for Command {
    fn process_group(&mut self, _: i32) -> &mut Self {
        use std::os::windows::process::CommandExt as _;
        self.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
    }
    fn exec(&mut self) -> io::Error {
        match self.status() {
            Ok(s) => std::process::exit(s.code().unwrap_or(1)),
            Err(e) => e,
        }
    }
}

pub fn process_info(pid: u32) -> Option<(String, bool)> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut created: FILETIME = std::mem::zeroed();
        let mut exited: FILETIME = std::mem::zeroed();
        let mut kernel: FILETIME = std::mem::zeroed();
        let mut user: FILETIME = std::mem::zeroed();
        let mut code = 0;
        let ok = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) != 0
            && GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        ok.then(|| {
            (
                format!("{}:{}", created.dwHighDateTime, created.dwLowDateTime),
                code == 259,
            )
        })
    }
}

fn user_sid() -> io::Result<String> {
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut size = 0;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut size);
        let mut data = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
        let ok = GetTokenInformation(token, TokenUser, data.as_mut_ptr().cast(), size, &mut size);
        CloseHandle(token);
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let user = &*data.as_ptr().cast::<TOKEN_USER>();
        let mut text = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut len = 0;
        while *text.add(len) != 0 {
            len += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Ok(sid)
    }
}

fn pipe_name(home: &Path) -> String {
    let normalized = std::fs::canonicalize(home)
        .unwrap_or_else(|_| home.to_path_buf())
        .to_string_lossy()
        .to_lowercase();
    let hash = normalized.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!(r"\\.\pipe\holt-{hash:016x}")
}

pub fn lock_file(home: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(home.join("foreman.lock"))
}

pub struct LocalListener {
    name: Vec<u16>,
}
impl LocalListener {
    pub fn bind(home: &Path) -> io::Result<Self> {
        Ok(Self {
            name: wide(pipe_name(home)),
        })
    }
    pub fn incoming(&self) -> impl Iterator<Item = io::Result<LocalStream>> + '_ {
        std::iter::repeat_with(|| self.accept())
    }
    fn accept(&self) -> io::Result<LocalStream> {
        unsafe {
            // Explicitly grant only this owner, and reject network clients.
            let sddl = wide(format!("D:P(A;;GA;;;{})", user_sid()?));
            let mut descriptor = std::ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let attributes = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let handle = CreateNamedPipeW(
                self.name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                0,
                &attributes,
            );
            LocalFree(descriptor);
            if handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let file = File::from_raw_handle(handle);
            if ConnectNamedPipe(handle, std::ptr::null_mut()) == 0
                && GetLastError() != ERROR_PIPE_CONNECTED
            {
                return Err(io::Error::last_os_error());
            }
            Ok(LocalStream {
                file,
                timeout: None,
            })
        }
    }
}

pub struct LocalStream {
    file: File,
    timeout: Option<Duration>,
}
impl LocalStream {
    pub fn connect(home: &Path) -> io::Result<Self> {
        let name = pipe_name(home);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
                .open(&name)
            {
                Ok(file) => {
                    return Ok(Self {
                        file,
                        timeout: None,
                    })
                }
                Err(e)
                    if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e),
            }
        }
    }
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            file: self.file.try_clone()?,
            timeout: self.timeout,
        })
    }
    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.timeout = timeout;
        Ok(())
    }
}
impl Read for LocalStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Some(timeout) = self.timeout {
            let deadline = Instant::now() + timeout;
            loop {
                let mut available = 0;
                let ok = unsafe {
                    PeekNamedPipe(
                        self.file.as_raw_handle(),
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                        &mut available,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 {
                    let e = io::Error::last_os_error();
                    return if e.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) {
                        Ok(0)
                    } else {
                        Err(e)
                    };
                }
                if available > 0 {
                    let len = buf.len().min(available as usize);
                    return self.file.read(&mut buf[..len]);
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "local pipe read timed out",
                    ));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        self.file.read(buf)
    }
}
impl Write for LocalStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

pub fn credential_get(service: &str, account: &str) -> io::Result<String> {
    unsafe {
        let mut credential = std::ptr::null_mut();
        if CredReadW(
            wide(format!("Holt:{service}/{account}")).as_ptr(),
            CRED_TYPE_GENERIC,
            0,
            &mut credential,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let data = std::slice::from_raw_parts(
            (*credential).CredentialBlob,
            (*credential).CredentialBlobSize as usize,
        )
        .to_vec();
        CredFree(credential.cast());
        String::from_utf8(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}
pub fn credential_set(service: &str, account: &str, secret: &str) -> io::Result<()> {
    unsafe {
        let target = wide(format!("Holt:{service}/{account}"));
        let username = wide(account);
        let mut value: CREDENTIALW = std::mem::zeroed();
        value.Type = CRED_TYPE_GENERIC;
        value.TargetName = target.as_ptr().cast_mut();
        value.UserName = username.as_ptr().cast_mut();
        value.CredentialBlobSize = secret.len() as u32;
        value.CredentialBlob = secret.as_ptr().cast_mut();
        value.Persist = CRED_PERSIST_LOCAL_MACHINE;
        if CredWriteW(&value, 0) == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}
pub fn credential_delete(service: &str, account: &str) -> io::Result<()> {
    unsafe {
        if CredDeleteW(
            wide(format!("Holt:{service}/{account}")).as_ptr(),
            CRED_TYPE_GENERIC,
            0,
        ) == 0
            && GetLastError() != ERROR_NOT_FOUND
        {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directory_links_work_without_developer_mode() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("source & spaces");
        let link = dir.path().join("link & spaces");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("record.txt"), "record").unwrap();
        crate::directory_link(&target, &link).unwrap();
        assert_eq!(
            std::fs::read_to_string(link.join("record.txt")).unwrap(),
            "record"
        );
        // Remove only the link before TempDir cleans up the real directory.
        std::fs::remove_dir(&link).unwrap();
    }
    #[test]
    fn owned_background_process_can_be_stopped() {
        let mut child = crate::command("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 30",
            ])
            .spawn()
            .unwrap();
        assert!(process_info(child.id()).unwrap().1);
        crate::kill_tree(child.id(), true);
        assert!(!child.wait().unwrap().success());
    }
    #[test]
    fn batch_shims_preserve_quoted_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("test tool.cmd");
        std::fs::write(&shim, "@echo off\r\necho \"%~1\"\r\necho \"%~2\"\r\n").unwrap();
        let out = crate::command(&shim)
            .args(["hello world", "a&b"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace('\r', ""),
            "\"hello world\"\n\"a&b\"\n"
        );
    }
    #[test]
    fn named_pipe_roundtrip_and_exclusive_lock() {
        let dir = tempfile::tempdir().unwrap();
        let lock = lock_file(dir.path()).unwrap();
        assert!(lock_file(dir.path()).is_err());
        let listener = LocalListener::bind(dir.path()).unwrap();
        let server = std::thread::spawn(move || {
            let mut stream = listener.incoming().next().unwrap().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut buf = [0; 4];
            stream.read_exact(&mut buf).unwrap();
            assert_eq!(&buf, b"ping");
            stream.write_all(b"pong").unwrap();
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut client = loop {
            match LocalStream::connect(dir.path()) {
                Ok(s) => break s,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                Err(e) => panic!("{e}"),
            }
        };
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        client.write_all(b"ping").unwrap();
        let mut buf = [0; 4];
        client.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"pong");
        server.join().unwrap();
        drop(lock);
        assert!(lock_file(dir.path()).is_ok());
    }
    #[test]
    fn process_identity_uses_creation_time() {
        let (identity, alive) = process_info(std::process::id()).unwrap();
        assert!(!identity.is_empty());
        assert!(alive);
    }
    #[test]
    fn credential_roundtrip_is_owner_scoped() {
        let name = format!("holt-test-{}", std::process::id());
        credential_set(&name, "test", "a-temporary-test-value").unwrap();
        let result = credential_get(&name, "test");
        credential_delete(&name, "test").unwrap();
        assert_eq!(result.unwrap(), "a-temporary-test-value");
        assert!(credential_get(&name, "test").is_err());
    }
}
