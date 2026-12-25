use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use crate::error::{MemoryError, Result};

/// Debounced filesystem watcher over existing agent session roots.
pub struct MemoryWatcher {
    stop_flag: Arc<AtomicBool>,
    _watcher: RecommendedWatcher,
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
            _watcher: watcher,
            handle: Some(handle),
            watched_dirs,
        })
    }

    pub fn watched_dirs(&self) -> &[PathBuf] {
        &self.watched_dirs
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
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
