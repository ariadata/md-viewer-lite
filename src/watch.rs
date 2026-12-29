//! Disk watching for open tabs.
//!
//! One watchdog watches the parent directories of every open document. Events
//! are debounced and forwarded to the page as `file-external-change`; the page
//! decides whether a clean tab reloads or a dirty tab only shows a notice.

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A burst of writes is collapsed into a single notification.
const DEBOUNCE: Duration = Duration::from_millis(350);
/// Upper bound for how long a notification may be held back.
const MAX_HOLD: Duration = Duration::from_millis(1200);

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct WatchEvent {
    pub path: String,
    pub kind: String,
}

/// Files that are irrelevant for reload decisions.
pub fn is_relevant(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with('~')
        || lower.ends_with(".swp")
        || lower.ends_with(".swx")
        || lower.ends_with(".tmp")
        || lower.ends_with(".bak")
        || lower.ends_with(".crdownload")
        || lower.starts_with(".goutputstream")
        || lower.starts_with(".#")
    {
        return false;
    }
    let mut in_junk_dir = false;
    for comp in path.components() {
        if let Component::Normal(seg) = comp {
            let seg = seg.to_string_lossy().to_lowercase();
            if matches!(
                seg.as_str(),
                ".git" | ".hg" | ".svn" | "node_modules" | "target" | ".idea" | ".cache"
            ) {
                in_junk_dir = true;
                break;
            }
        }
    }
    !in_junk_dir
}

fn normalize_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    {
        s.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        s
    }
}

type SharedTargets = Arc<Mutex<HashMap<String, PathBuf>>>;

pub struct WatchService {
    watcher: Mutex<Option<RecommendedWatcher>>,
    /// document key -> dir watched for it
    targets: Mutex<HashMap<String, PathBuf>>,
    /// Same map, shared with the event thread.
    shared: SharedTargets,
}

impl WatchService {
    pub fn new() -> Self {
        Self {
            watcher: Mutex::new(None),
            targets: Mutex::new(HashMap::new()),
            shared: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Start (or reuse) the watcher. `on_event` runs on a background thread.
    pub fn start<F>(&self, on_event: F) -> notify::Result<()>
    where
        F: Fn(Vec<WatchEvent>) + Send + 'static,
    {
        let mut guard = self.watcher.lock().unwrap();
        if guard.is_some() {
            return Ok(());
        }
        let (tx, rx) = channel::<notify::Result<Event>>();
        let watcher = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })?;
        let shared = Arc::clone(&self.shared);
        std::thread::Builder::new()
            .name("mv-watch".into())
            .spawn(move || drain_events(rx, shared, on_event))
            .ok();
        *guard = Some(watcher);
        Ok(())
    }

    pub fn watch(&self, file: &Path) -> Result<(), String> {
        let dir = file
            .parent()
            .map(|p| p.to_path_buf())
            .ok_or_else(|| "file has no parent directory".to_string())?;
        let key = normalize_key(file);
        let mut targets = self.targets.lock().unwrap();
        if targets.contains_key(&key) {
            return Ok(());
        }
        // Watching the directory catches editors that save via write+rename.
        if let Some(w) = self.watcher.lock().unwrap().as_mut() {
            let _ = w.watch(&dir, RecursiveMode::NonRecursive);
        }
        self.shared.lock().unwrap().insert(key.clone(), dir.clone());
        targets.insert(key, dir);
        Ok(())
    }

    pub fn unwatch(&self, file: &Path) {
        let key = normalize_key(file);
        let mut targets = self.targets.lock().unwrap();
        let Some(dir) = targets.remove(&key) else {
            return;
        };
        self.shared.lock().unwrap().remove(&key);
        let still_used = targets.values().any(|d| *d == dir);
        if !still_used {
            if let Some(w) = self.watcher.lock().unwrap().as_mut() {
                let _ = w.unwatch(&dir);
            }
        }
    }

    /// True when `path` is registered as an open document.
    #[cfg(test)]
    pub fn is_watched(&self, path: &Path) -> bool {
        let key = normalize_key(path);
        self.targets
            .lock()
            .map(|t| t.contains_key(&key))
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub fn watched_count(&self) -> usize {
        self.targets.lock().map(|t| t.len()).unwrap_or(0)
    }
}

impl Default for WatchService {
    fn default() -> Self {
        Self::new()
    }
}

fn drain_events(
    rx: Receiver<notify::Result<Event>>,
    shared: SharedTargets,
    on_event: impl Fn(Vec<WatchEvent>),
) {
    // document key -> (first event time, last event time, kind)
    let mut pending: HashMap<String, (Instant, Instant, String)> = HashMap::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(Ok(event)) => {
                for path in event.paths {
                    if !is_relevant(&path) {
                        continue;
                    }
                    let key = normalize_key(&path);
                    let watched = shared.lock().unwrap().contains_key(&key);
                    if !watched {
                        continue;
                    }
                    let kind = if path.exists() { "changed" } else { "removed" };
                    let now = Instant::now();
                    pending
                        .entry(key)
                        .and_modify(|(_, last, k)| {
                            *last = now;
                            *k = kind.to_string();
                        })
                        .or_insert((now, now, kind.to_string()));
                }
            }
            Ok(Err(_)) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        let ready: Vec<WatchEvent> = pending
            .iter()
            .filter(|(_, (first, last, _))| {
                last.elapsed() >= DEBOUNCE || first.elapsed() >= MAX_HOLD
            })
            .map(|(path, (_, _, kind))| WatchEvent {
                path: path.clone(),
                kind: kind.clone(),
            })
            .collect();
        if !ready.is_empty() {
            for ev in &ready {
                pending.remove(&ev.path);
            }
            on_event(ready);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_editor_noise() {
        assert!(!is_relevant(Path::new("/tmp/readme.md~")));
        assert!(!is_relevant(Path::new("/tmp/.readme.md.swp")));
        assert!(!is_relevant(Path::new("/tmp/.#readme.md")));
        assert!(!is_relevant(Path::new("/tmp/x.tmp")));
        assert!(!is_relevant(Path::new("/repo/.git/COMMIT_EDITMSG")));
        assert!(!is_relevant(Path::new("/repo/node_modules/x/readme.md")));
    }

    #[test]
    fn accepts_normal_markdown() {
        assert!(is_relevant(Path::new("/tmp/readme.md")));
        assert!(is_relevant(Path::new(r"C:\notes\روز-نوشت.md")));
    }

    #[test]
    fn watches_and_unwatches() {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("a.md");
        std::fs::write(&doc, "x").unwrap();

        let svc = WatchService::new();
        svc.start(|_| {}).unwrap();
        svc.watch(&doc).unwrap();
        assert!(svc.is_watched(&doc));
        assert_eq!(svc.watched_count(), 1);
        svc.unwatch(&doc);
        assert!(!svc.is_watched(&doc));
        assert_eq!(svc.watched_count(), 0);
    }
}
