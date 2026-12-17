//! Recover interrupted runs without duplicating live workers or signalling reused PIDs.
use crate::state::Store;
use anyhow::Result;
use rusqlite::params;
#[cfg(target_os = "macos")]
fn process_info(pid: u32) -> Option<(String, bool)> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>();
    let read = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size as i32,
        )
    };
    (read == size as i32).then(|| {
        (
            format!("{}:{}", info.pbi_start_tvsec, info.pbi_start_tvusec),
            info.pbi_status != 5,
        )
    })
}
#[cfg(target_os = "linux")]
fn process_info(pid: u32) -> Option<(String, bool)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields: Vec<_> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some((
        fields.get(19)?.to_string(),
        fields.first().is_some_and(|s| *s != "Z"),
    ))
}
pub fn identity(pid: u32) -> Option<String> {
    process_info(pid).map(|(id, _)| id)
}
#[cfg(windows)]
fn process_info(pid: u32) -> Option<(String, bool)> {
    crate::platform::process_info(pid)
}
pub fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        process_info(pid).is_some_and(|(_, alive)| alive)
    }
    #[cfg(unix)]
    {
        process_info(pid).map_or_else(
            || unsafe {
                libc::kill(pid as i32, 0) == 0
                    || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
            },
            |(_, alive)| alive,
        )
    }
}
pub fn stop(pid: u32, expected: Option<&str>) -> bool {
    if !alive(pid) {
        return true;
    }
    let Some(expected) = expected else {
        return false;
    };
    if identity(pid).as_deref() != Some(expected) {
        return true;
    }
    #[cfg(unix)]
    if unsafe { libc::getpgid(pid as i32) } != pid as i32 {
        return false;
    }
    crate::platform::kill_tree(pid, false);
    for _ in 0..20 {
        if !alive(pid) || identity(pid).as_deref() != Some(expected) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    crate::platform::kill_tree(pid, true);
    for _ in 0..20 {
        if !alive(pid) || identity(pid).as_deref() != Some(expected) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    false
}
pub fn recover(store: &mut Store) -> Result<()> {
    for r in store.runs(true)? {
        if !matches!(
            r.status.as_str(),
            "starting" | "running" | "checking" | "passed" | "merging" | "interrupted"
        ) {
            continue;
        }
        let hosted: Option<String> =
            store
                .db
                .query_row("SELECT host_state FROM run WHERE id=?1", [r.id], |r| {
                    r.get(0)
                })?;
        if r.status == "merging" && hosted.is_some() {
            continue;
        }
        if r.status == "passed" && r.pid.is_none() {
            continue;
        }
        let merge_head: Option<String> =
            store
                .db
                .query_row("SELECT merge_head FROM run WHERE id=?1", [r.id], |r| {
                    r.get(0)
                })?;
        if r.status == "merging"
            && merge_head.as_deref().is_some_and(|head| {
                store.project_path(&r.project).ok().is_some_and(|path| {
                    crate::git::git(&path, &["merge-base", "--is-ancestor", head, "main"]).is_ok()
                })
            })
        {
            store.change(r.id, "interrupted", "recover committed merge")?;
            store.change(r.id, "passed", "finish committed merge metadata")?;
            continue;
        }
        let token: Option<String> =
            store
                .db
                .query_row("SELECT process_token FROM run WHERE id=?1", [r.id], |r| {
                    r.get(0)
                })?;
        let stopped = r.pid.map_or(true, |pid| stop(pid, token.as_deref()));
        if r.agent.as_deref() == Some("verification") {
            if r.status != "interrupted" {
                store.change(
                    r.id,
                    "interrupted",
                    "existing-code verification interrupted",
                )?;
            }
            if stopped {
                store.db.execute(
                    "UPDATE run SET pid=NULL,process_token=NULL WHERE id=?1",
                    [r.id],
                )?;
            } else {
                store
                    .db
                    .execute("UPDATE project SET paused=1 WHERE name=?1", [&r.project])?;
            }
            store.change(
                r.id,
                "needs_owner",
                "retry verification; never dispatch a build agent",
            )?;
            store.ask(&r.project,"failed",Some(&r.item),Some(r.step),&serde_json::json!({"run":r.id,"verification_only":true,"report":"Checks/review of an existing implementation were interrupted. Inspect any unverified process before retrying; this run cannot restart as code generation."}))?;
            continue;
        }
        if r.agent.as_deref() == Some("owner") {
            if r.status != "interrupted" {
                store.change(r.id, "interrupted", "owner verification interrupted")?;
            }
            store.change(
                r.id,
                "needs_owner",
                "resubmit the owner branch for verification",
            )?;
            store.ask(&r.project,"failed",Some(&r.item),Some(r.step),&serde_json::json!({"run":r.id,"owner":true,"report":"Owner verification was interrupted. Resubmit your committed branch; do not retry as a model build."}))?;
            continue;
        }
        if r.status != "interrupted" {
            store.change(
                r.id,
                "interrupted",
                "foreman restarted; recover from work log",
            )?;
        }
        if stopped {
            store.db.execute(
                "UPDATE run SET pid=NULL,process_token=NULL WHERE id=?1",
                [r.id],
            )?;
        } else {
            store.change(
                r.id,
                "needs_owner",
                "previous worker identity could not be verified",
            )?;
            store
                .db
                .execute("UPDATE project SET paused=1 WHERE name=?1", [&r.project])?;
            store.ask(&r.project,"failed",Some(&r.item),Some(r.step),&serde_json::json!({"run":r.id,"report":"Inspect the previous worker before retrying; no process was signalled because its identity was unverified."}))?;
        }
    }
    for r in store.runs(true)? {
        if r.status == "interrupted" {
            store.change(r.id, "queued", "recovered")?;
        }
    }
    store.db.execute("DELETE FROM lock WHERE run NOT IN (SELECT id FROM run WHERE (status='needs_owner' AND pid IS NOT NULL) OR (status='merging' AND host_state IS NOT NULL))", [])?;
    store.db.execute(
        "UPDATE run SET pid=NULL,process_token=NULL WHERE status IN ('merged','cancelled')",
        params![],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::CommandExt;
    fn sleeper() -> std::process::Command {
        #[cfg(unix)]
        {
            let mut c = holt_platform::command("sleep");
            c.arg("30");
            c
        }
        #[cfg(windows)]
        {
            let mut c = holt_platform::command("powershell.exe");
            c.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 30",
            ]);
            c
        }
    }
    #[test]
    fn recovery_stops_only_the_recorded_worker_before_requeueing() {
        let d = tempfile::tempdir().unwrap();
        let mut store = Store::open(d.path()).unwrap();
        let id = store.enqueue("test", "T-1", 1).unwrap();
        let mut child = sleeper().process_group(0).spawn().unwrap();
        let pid = child.id();
        let token = identity(pid).unwrap();
        store.change(id, "starting", "").unwrap();
        store.change(id, "running", "").unwrap();
        store
            .db
            .execute(
                "UPDATE run SET pid=?2,process_token=?3 WHERE id=?1",
                params![id, pid, token],
            )
            .unwrap();
        recover(&mut store).unwrap();
        assert_eq!(store.runs(true).unwrap()[0].status, "queued");
        assert!(child.wait().is_ok());
        assert!(!alive(pid));
    }
    #[test]
    fn owner_verification_waits_for_resubmission_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let id = store.enqueue("test", "T-1", 1).unwrap();
        store
            .db
            .execute(
                "UPDATE run SET status='checking',agent='owner' WHERE id=?1",
                [id],
            )
            .unwrap();
        recover(&mut store).unwrap();
        assert_eq!(store.runs(false).unwrap()[0].status, "needs_owner");
    }
    #[test]
    fn verification_only_runs_never_recover_as_queued_builds() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        let id = store.enqueue("test", "T-1", 1).unwrap();
        store
            .db
            .execute(
                "UPDATE run SET status='checking',agent='verification' WHERE id=?1",
                [id],
            )
            .unwrap();
        recover(&mut store).unwrap();
        assert_eq!(store.runs(false).unwrap()[0].status, "needs_owner");
        let payload: String = store
            .db
            .query_row(
                "SELECT payload FROM needs_you WHERE kind='failed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&payload).unwrap()["verification_only"],
            true
        );
    }
    #[test]
    fn a_reused_pid_is_not_signalled() {
        let mut child = sleeper().process_group(0).spawn().unwrap();
        assert!(stop(child.id(), Some("a different process")));
        assert!(child.try_wait().unwrap().is_none());
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
