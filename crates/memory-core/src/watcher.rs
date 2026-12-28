use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::db::LIVE_SIGNAL_FILE_NAME;
use crate::error::{MemoryError, Result};

/// Returns `true` when `path` is a live DB signal file inside `MemoryHome`
/// (`.live-signal`, `memory.db-wal`, or `memory.db`), ignoring `memory.db-shm`,
/// `config.json`, `organize.lock`, and temporary files to prevent read-induced self-trigger loops.
pub fn is_db_signal_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    lower == LIVE_SIGNAL_FILE_NAME || lower == "memory.db-wal" || lower == "memory.db"
}

/// Debounced filesystem watcher over existing agent session roots or a `MemoryHome` DB directory.
pub struct MemoryWatcher {
    stop_flag: Arc<AtomicBool>,
    _watcher: Option<RecommendedWatcher>,
    handle: Option<JoinHandle<()>>,
    watched_dirs: Vec<PathBuf>,
}

impl MemoryWatcher {
    /// Start watching every existing directory in `dirs`. Missing directories are skipped gracefully.
    /// `on_batch` receives deduplicated changed paths after `debounce` window of quiet.
    pub fn start<F>(dirs: Vec<PathBuf>, debounce: Duration, mut on_batch: F) -> Result<Self>
    where
        F: FnMut(Vec<PathBuf>) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })
        .map_err(|e| MemoryError::Sync(format!("failed initializing file watcher: {e}")))?;

        let mut watched_dirs = Vec::new();
        for dir in dirs {
            if dir.exists() {
                if watcher.watch(&dir, RecursiveMode::Recursive).is_ok() {
                    watched_dirs.push(dir);
                }
            }
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop_flag);
        let handle = thread::Builder::new()
            .name("memory-recall-watcher".to_string())
            .spawn(move || {
                let mut pending: HashSet<PathBuf> = HashSet::new();
                let mut last_event: Option<Instant> = None;

                while !thread_stop.load(Ordering::Relaxed) {
                    let wait = if last_event.is_some() {
                        Duration::from_millis(100)
                    } else {
                        Duration::from_millis(250)
                    };
                    match rx.recv_timeout(wait) {
                        Ok(Ok(ev)) => {
                            for p in ev.paths {
                                pending.insert(p);
                            }
                            last_event = Some(Instant::now());
                        }
                        Ok(Err(_)) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }

                    if let Some(t) = last_event {
                        if !pending.is_empty() && t.elapsed() >= debounce {
                            let batch: Vec<PathBuf> = pending.drain().collect();
                            last_event = None;
                            on_batch(batch);
                        }
                    }
                }
            })
            .map_err(|e| MemoryError::Sync(format!("failed spawning watcher thread: {e}")))?;

        Ok(Self {
            stop_flag,
            _watcher: Some(watcher),
            handle: Some(handle),
            watched_dirs,
        })
    }

    /// Start a non-recursive filesystem watcher over `home_dir` that fires `on_signal`
    /// (debounced by `debounce`) whenever `.live-signal`, `memory.db-wal`, or `memory.db`
    /// receives a non-access filesystem event.
    pub fn start_db_signal<F>(
        home_dir: PathBuf,
        debounce: Duration,
        mut on_signal: F,
    ) -> Result<Self>
    where
        F: FnMut() + Send + 'static,
    {
        std::fs::create_dir_all(&home_dir)?;

        let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })
        .map_err(|e| MemoryError::Sync(format!("failed initializing db signal watcher: {e}")))?;

        watcher
            .watch(&home_dir, RecursiveMode::NonRecursive)
            .map_err(|e| MemoryError::Sync(format!("failed watching db signal dir: {e}")))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop_flag);
        let handle = thread::Builder::new()
            .name("memory-recall-db-watcher".to_string())
            .spawn(move || {
                let mut last_event: Option<Instant> = None;

                while !thread_stop.load(Ordering::Relaxed) {
                    let wait = match last_event {
                        Some(t) => debounce
                            .saturating_sub(t.elapsed())
                            .max(Duration::from_millis(1)),
                        None => Duration::from_millis(250),
                    };
                    match rx.recv_timeout(wait) {
                        Ok(Ok(ev)) => {
                            if matches!(ev.kind, EventKind::Access(_)) {
                                continue;
                            }
                            if ev.paths.iter().any(|p| is_db_signal_path(p)) {
                                last_event = Some(Instant::now());
                            }
                        }
                        Ok(Err(_)) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }

                    if let Some(t) = last_event {
                        if t.elapsed() >= debounce {
                            last_event = None;
                            on_signal();
                        }
                    }
                }
            })
            .map_err(|e| MemoryError::Sync(format!("failed spawning db signal watcher thread: {e}")))?;

        Ok(Self {
            stop_flag,
            _watcher: Some(watcher),
            handle: Some(handle),
            watched_dirs: vec![home_dir],
        })
    }

    pub fn watched_dirs(&self) -> &[PathBuf] {
        &self.watched_dirs
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        self._watcher.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for MemoryWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}
