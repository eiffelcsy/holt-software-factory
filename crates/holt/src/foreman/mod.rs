//! The daemon: one timer, picks work, starts runs, merges, reports (SPEC §7). H-5 onward.

pub mod agent;
pub mod health;
pub mod host;
pub mod ideas;
pub mod merge;
pub mod owner;
pub mod pace;
pub mod prompt;
pub mod recovery;
pub mod release;
pub mod report;
pub mod resource;
pub mod review;
pub mod run;
pub mod schedule;
pub mod service;
pub mod sitting;
pub mod stage;
pub mod status;
pub mod terminal;
pub mod verification;

use crate::state::Store;
use anyhow::{Context, Result};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    time::Duration,
};
pub struct Foreman {
    pub home: PathBuf,
    pub store: Mutex<Store>,
    pub wake: (Mutex<bool>, Condvar),
    pub stopping: AtomicBool,
    repo_locks: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
    /// Shared git config per repo: the baseline taken when its first agent started, and how many run now.
    git_configs: Mutex<BTreeMap<PathBuf, (String, usize)>>,
    /// Managed terminal commands and background dev servers per project.
    pub processes: Mutex<terminal::ProcessManager>,
}
impl Foreman {
    pub fn open(home: &Path) -> Result<Arc<Self>> {
        crate::platform::private_dir(home)?;
        let mut store = Store::open(home)?;
        // Old versions did not distinguish provider resets from guessed five-hour waits.
        // Recheck those once; cooldowns written by the new policy carry their provenance.
        let legacy = store.db.execute("UPDATE account_state SET empty_until=NULL WHERE empty_until IS NOT NULL AND CASE WHEN json_valid(learned) THEN json_extract(learned,'$.cooldown_version') IS NULL ELSE 1 END", [])?;
        if legacy > 0 {
            store.event(
                None,
                "limit_policy_upgrade",
                "Rechecking legacy cooldowns whose provider reset source was not recorded",
            )?;
        }
        recovery::recover(&mut store)?;
        Ok(Arc::new(Self {
            home: home.into(),
            store: Mutex::new(store),
            wake: (Mutex::new(false), Condvar::new()),
            stopping: AtomicBool::new(false),
            repo_locks: Mutex::new(BTreeMap::new()),
            git_configs: Mutex::new(BTreeMap::new()),
            processes: Mutex::new(terminal::ProcessManager::default()),
        }))
    }
    pub fn store(&self) -> Result<MutexGuard<'_, Store>> {
        self.store
            .lock()
            .map_err(|_| anyhow::anyhow!("state lock poisoned"))
    }
    pub fn notify(&self) {
        if let Ok(mut wake) = self.wake.0.lock() {
            *wake = true;
            self.wake.1.notify_all();
        }
    }
    pub fn repo_lock(&self, name: &str) -> Result<Arc<Mutex<()>>> {
        Ok(self
            .repo_locks
            .lock()
            .map_err(|_| anyhow::anyhow!("repo lock poisoned"))?
            .entry(name.into())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone())
    }
    pub fn change(&self, id: i64, to: &str, detail: &str) -> Result<()> {
        self.store()?.change(id, to, detail)?;
        self.notify();
        Ok(())
    }
    pub fn waiting(&self, id: i64, reason: &str) -> Result<()> {
        let store = self.store()?;
        let changed = store.db.execute(
            "UPDATE run SET summary=?2 WHERE id=?1 AND status IN ('queued','passed') AND summary IS NOT ?2",
            rusqlite::params![id, reason],
        )?;
        if changed > 0 {
            store.db.execute("INSERT INTO event(at,run,project,kind,detail) SELECT ?2,id,project,'waiting',?3 FROM run WHERE id=?1",rusqlite::params![id,crate::state::now(),reason])?;
        }
        drop(store);
        if changed > 0 {
            self.notify();
        }
        Ok(())
    }
    pub fn scheduler(self: Arc<Self>) {
        while !self.stopping.load(Ordering::Relaxed) {
            let wait = match schedule::tick(&self) {
                Ok(wait) => wait,
                Err(e) => {
                    if let Ok(s) = self.store() {
                        let _ = s.event(None, "scheduler_error", &format!("{e:#}"));
                    }
                    Duration::from_secs(300)
                }
            };
            let lock = self.wake.0.lock();
            let Ok(mut signaled) = lock else {
                break;
            };
            if !*signaled {
                let Ok((guard, _)) = self.wake.1.wait_timeout(signaled, wait) else {
                    break;
                };
                signaled = guard;
            }
            *signaled = false;
        }
    }
}
pub fn notify_desktop(title: &str, body: &str) {
    if cfg!(test) || !cfg!(target_os = "macos") {
        return;
    }
    let clean = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', " ")
    };
    let script = format!(
        "display notification \"{}\" with title \"{}\"",
        clean(body),
        clean(title)
    );
    let _ = holt_platform::command("osascript")
        .args(["-e", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

pub fn run(home: &Path) -> Result<()> {
    let listener = crate::api::bind(home)?;
    let core = Foreman::open(home)?;
    let background = core.clone();
    std::thread::spawn(move || background.scheduler());
    crate::api::serve(listener, core).context("foreman socket")
}
