//! The daemon: one timer, picks work, starts runs, merges, reports (SPEC §7). H-5 onward.

pub mod merge;
pub mod pace;
pub mod prompt;
pub mod report;
pub mod run;
pub mod schedule;
pub mod service;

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
}
impl Foreman {
    pub fn open(home: &Path) -> Result<Arc<Self>> {
        std::fs::create_dir_all(home)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(home, std::fs::Permissions::from_mode(0o700))?;
        let mut store = Store::open(home)?;
        for r in store.runs(true)? {
            if matches!(
                r.status.as_str(),
                "starting" | "running" | "checking" | "merging"
            ) {
                store.change(
                    r.id,
                    "interrupted",
                    "foreman restarted; resume from work log",
                )?;
            }
        }
        for r in store.runs(true)? {
            if r.status == "interrupted" {
                store.change(r.id, "queued", "recovered")?;
            }
        }
        store.db.execute("DELETE FROM lock", [])?;
        Ok(Arc::new(Self {
            home: home.into(),
            store: Mutex::new(store),
            wake: (Mutex::new(false), Condvar::new()),
            stopping: AtomicBool::new(false),
            repo_locks: Mutex::new(BTreeMap::new()),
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
pub fn run(home: &Path) -> Result<()> {
    let listener = crate::api::bind(home)?;
    let core = Foreman::open(home)?;
    let background = core.clone();
    std::thread::spawn(move || background.scheduler());
    crate::api::serve(listener, core).context("foreman socket")
}
