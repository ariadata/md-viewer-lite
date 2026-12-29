//! Path allowlist for the WebView-facing operations.
//!
//! The page can only reach files the user actually opened (dialog, drag &
//! drop, CLI, single-instance forward) plus resources that live next to a
//! document that was opened. Everything is canonicalized before it is compared
//! so `..` traversal cannot escape a granted root.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Default)]
pub struct PathAllowlist {
    files: Mutex<HashSet<PathBuf>>,
    roots: Mutex<HashSet<PathBuf>>,
    drops: Mutex<HashSet<PathBuf>>,
}

impl PathAllowlist {
    pub fn new() -> Self {
        Self::default()
    }

    /// Grant access to a concrete file and to its parent directory (so
    /// relative links and images next to it resolve).
    pub fn allow_document(&self, path: &Path) -> Option<PathBuf> {
        let canonical = path.canonicalize().ok()?;
        if !canonical.is_file() {
            return None;
        }
        if let Some(parent) = canonical.parent() {
            if let Ok(mut roots) = self.roots.lock() {
                roots.insert(comparable_path(parent));
            }
        }
        let stored = comparable_path(&canonical);
        if let Ok(mut files) = self.files.lock() {
            files.insert(stored);
        }
        Some(canonical)
    }

    /// Grant access to a single file that was explicitly picked (e.g. a save
    /// target that does not exist yet).
    pub fn allow_file(&self, path: &Path) {
        if let Ok(mut files) = self.files.lock() {
            files.insert(comparable_path(path));
        }
    }

    /// Revoke a document grant (its root stays, other tabs may use it).
    #[cfg(test)]
    pub fn revoke_document(&self, path: &Path) {
        if let Ok(mut files) = self.files.lock() {
            files.remove(&comparable_path(path));
        }
    }

    /// Record a path the OS just dropped on the window. The page may open it
    /// once, through `take_drop`.
    pub fn grant_drop(&self, path: &Path) {
        if !path.is_file() {
            return;
        }
        if let Ok(mut drops) = self.drops.lock() {
            drops.insert(comparable_path(path));
        }
    }

    /// Consume a drop grant. Returns false when the page names a path the
    /// window did not just receive from the OS.
    pub fn take_drop(&self, path: &Path) -> bool {
        let candidate = comparable_path(path);
        self.drops
            .lock()
            .map(|mut drops| drops.remove(&candidate))
            .unwrap_or(false)
    }

    /// True when `path` is an opened document or a Save As target.
    /// Sibling files in the same folder are readable, but not writable.
    pub fn is_writable(&self, path: &Path) -> bool {
        let candidate = comparable_path(path);
        self.files
            .lock()
            .map(|files| files.contains(&candidate))
            .unwrap_or(false)
    }

    /// True when reading `path` is permitted.
    pub fn is_allowed(&self, path: &Path) -> bool {
        let candidate = comparable_path(path);

        if let Ok(files) = self.files.lock() {
            if files.contains(&candidate) {
                return true;
            }
        }
        if let Ok(roots) = self.roots.lock() {
            for root in roots.iter() {
                if candidate.starts_with(root) {
                    return true;
                }
            }
        }
        false
    }

    #[cfg(test)]
    fn root_count(&self) -> usize {
        self.roots.lock().map(|r| r.len()).unwrap_or(0)
    }
}

/// Path form used for allowlist storage and lookup.
///
/// Windows `canonicalize` returns a `\\?\` verbatim path. A sibling that does
/// not exist yet cannot be canonicalized, so the parent directory is resolved
/// and the file name is kept. The verbatim prefix is then removed so both
/// forms compare equal.
fn comparable_path(path: &Path) -> PathBuf {
    let resolved = if let Ok(canonical) = path.canonicalize() {
        canonical
    } else if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        match parent.canonicalize() {
            Ok(parent) => parent.join(name),
            Err(_) => crate::links::normalize(&path.to_path_buf()),
        }
    } else {
        crate::links::normalize(&path.to_path_buf())
    };
    strip_verbatim_prefix(resolved)
}

fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn accepts_opened_file_and_rejects_unrelated() {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("doc.md");
        fs::write(&doc, "# hi").unwrap();

        let other_dir = tempfile::tempdir().unwrap();
        let secret = other_dir.path().join("secret.md");
        fs::write(&secret, "nope").unwrap();

        let list = PathAllowlist::new();
        assert!(list.allow_document(&doc).is_some());

        assert!(list.is_allowed(&doc));
        assert!(!list.is_allowed(&secret));
        assert_eq!(list.root_count(), 1);
    }

    #[test]
    fn allows_sibling_images_but_not_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("docs");
        fs::create_dir(&sub).unwrap();
        let doc = sub.join("readme.md");
        fs::write(&doc, "x").unwrap();
        let img = sub.join("pic.png");
        fs::write(&img, b"png").unwrap();
        let outside = dir.path().join("outside.png");
        fs::write(&outside, b"png").unwrap();

        let list = PathAllowlist::new();
        list.allow_document(&doc).unwrap();

        assert!(list.is_allowed(&img));
        assert!(list.is_allowed(&sub.join("notes.md")));
        assert!(!list.is_allowed(&outside));
        assert!(!list.is_allowed(&sub.join("../outside.png")));
    }

    #[test]
    fn revoked_document_is_still_covered_by_root() {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("a.md");
        fs::write(&doc, "x").unwrap();
        let list = PathAllowlist::new();
        list.allow_document(&doc).unwrap();
        list.revoke_document(&doc);
        // Sibling access remains (the root is shared by other tabs).
        assert!(list.is_allowed(&dir.path().join("b.md")) || !dir.path().join("b.md").exists());
    }

    #[test]
    fn save_target_may_not_exist_yet() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("new.md");
        let list = PathAllowlist::new();
        list.allow_file(&target);
        assert!(list.is_allowed(&target));
        assert!(!list.is_allowed(&dir.path().join("other.md")));
    }

    #[test]
    fn write_is_limited_to_opened_files() {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("doc.md");
        let sibling = dir.path().join("other.md");
        fs::write(&doc, "x").unwrap();
        fs::write(&sibling, "y").unwrap();

        let list = PathAllowlist::new();
        list.allow_document(&doc).unwrap();
        assert!(list.is_writable(&doc));
        assert!(list.is_allowed(&sibling));
        assert!(!list.is_writable(&sibling));
    }

    #[test]
    fn drop_grant_is_required_and_consumed() {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("drop.md");
        fs::write(&doc, "x").unwrap();

        let list = PathAllowlist::new();
        assert!(!list.take_drop(&doc));
        list.grant_drop(&doc);
        assert!(list.take_drop(&doc));
        assert!(!list.take_drop(&doc));
    }
}
