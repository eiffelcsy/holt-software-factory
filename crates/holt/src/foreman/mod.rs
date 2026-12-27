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
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    time::Duration,
};
pub struct Foreman {
    pub home: PathBuf,
    pub store: Mutex<Store>,
    pub wake: (Mutex<bool>, Condvar),
    pub stopping: AtomicBool,
    pub revision: AtomicU64,
    repo_locks: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
    /// Shared git config per repo: the baseline taken when its first agent started, and how many run now.
    git_configs: Mutex<BTreeMap<PathBuf, (String, usize)>>,
    /// Managed terminal commands and background dev servers per project.
    pub processes: Mutex<terminal::ProcessManager>,
}
impl Foreman {
    pub fn open(home: &Path) -> Result<Arc<Self>> {
        std::fs::create_dir_all(home)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(home, std::fs::Permissions::from_mode(0o700))?;
        let mut store = Store::open(home)?;
        recovery::recover(&mut store)?;
        Ok(Arc::new(Self {
            home: home.into(),
            store: Mutex::new(store),
            wake: (Mutex::new(false), Condvar::new()),
            stopping: AtomicBool::new(false),
            revision: AtomicU64::new(1),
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
        self.revision.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut wake) = self.wake.0.lock() {
            *wake = true;
            self.wake.1.notify_all();
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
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
    let _ = std::process::Command::new("osascript")
        .args(["-e", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn current_local_hour() -> u8 {
    let ts = jiff::Timestamp::now();
    let zoned = ts.to_zoned(jiff::tz::TimeZone::system());
    zoned.hour().clamp(0, 23) as u8
}

/// Sends a desktop notification if enabled by `MachineConfig::notifications` and outside Quiet Hours.
pub fn notify_event(home: &Path, kind: &str, title: &str, body: &str) {
    let machine = crate::config::MachineConfig::load(home).unwrap_or_default();
    if !machine.notifications.allows(kind, current_local_hour()) {
        return;
    }
    if let Some(notifier) = &machine.notifier {
        let _: anyhow::Result<serde_json::Value> = crate::adapter::call(
            notifier,
            "notify",
            &serde_json::json!({ "title": title, "body": body, "open_url": null }),
        );
    } else {
        notify_desktop(title, body);
    }
}

pub fn run(home: &Path) -> Result<()> {
    let listener = crate::api::bind(home)?;
    let core = Foreman::open(home)?;
    let background = core.clone();
    std::thread::spawn(move || background.scheduler());
    crate::api::serve(listener, core).context("foreman socket")
}
