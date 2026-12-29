//! Settings and recent-file persistence.
//!
//! The file format extends the v1/v2 schema: old files that only carry
//! `windowMode` and `pageWidth` must keep loading.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_RECENT: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppSettings {
    #[serde(rename = "windowMode", default = "default_window_mode")]
    pub window_mode: String,
    #[serde(rename = "pageWidth", default = "default_page_width")]
    pub page_width: String,
    #[serde(rename = "recentFiles", default)]
    pub recent_files: Vec<String>,
    #[serde(rename = "showToc", default)]
    pub show_toc: bool,
}

fn default_window_mode() -> String {
    "tabs".to_string()
}

fn default_page_width() -> String {
    "standard".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            window_mode: default_window_mode(),
            page_width: default_page_width(),
            recent_files: Vec::new(),
            show_toc: false,
        }
    }
}

impl AppSettings {
    /// Clamp every field to a supported value. Unknown values fall back to the
    /// defaults instead of corrupting the UI.
    pub fn normalized(mut self) -> Self {
        if self.window_mode != "windows" {
            self.window_mode = "tabs".to_string();
        }
        if self.page_width != "wide" && self.page_width != "full" {
            self.page_width = "standard".to_string();
        }
        self.recent_files.retain(|p| !p.trim().is_empty());
        self.recent_files.dedup();
        if self.recent_files.len() > MAX_RECENT {
            self.recent_files.truncate(MAX_RECENT);
        }
        self
    }

    /// Move `path` to the front of the recent list.
    pub fn push_recent(&mut self, path: &str) {
        let path = path.trim();
        if path.is_empty() {
            return;
        }
        self.recent_files.retain(|p| !same_path(p, path));
        self.recent_files.insert(0, path.to_string());
        if self.recent_files.len() > MAX_RECENT {
            self.recent_files.truncate(MAX_RECENT);
        }
    }

    /// Recent files that still exist on disk.
    pub fn existing_recent(&self) -> Vec<String> {
        self.recent_files
            .iter()
            .filter(|p| Path::new(p).is_file())
            .cloned()
            .collect()
    }
}

fn same_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace('\\', "/").to_lowercase();
    norm(a) == norm(b)
}

/// `%APPDATA%\md-viewer-lite` on Windows, XDG config elsewhere.
pub fn settings_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("md-viewer-lite")
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let home = std::env::var("HOME").unwrap_or_default();
                PathBuf::from(home).join(".config")
            })
            .join("md-viewer-lite")
    }
}

pub fn settings_path() -> PathBuf {
    settings_dir().join("settings.json")
}

/// Parse settings JSON. Unknown fields are ignored so newer settings files
/// stay readable by older builds.
pub fn parse_settings(json: &str) -> AppSettings {
    serde_json::from_str::<AppSettings>(json)
        .map(AppSettings::normalized)
        .unwrap_or_default()
}

pub fn load_settings() -> AppSettings {
    match fs::read_to_string(settings_path()) {
        Ok(data) => parse_settings(&data),
        Err(_) => AppSettings::default(),
    }
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let dir = settings_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("create settings dir: {e}"))?;
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(settings_path(), json).map_err(|e| format!("write settings: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_old_schema_with_two_keys() {
        let s = parse_settings(r#"{"windowMode":"windows","pageWidth":"wide"}"#);
        assert_eq!(s.window_mode, "windows");
        assert_eq!(s.page_width, "wide");
        assert!(s.recent_files.is_empty());
        assert!(!s.show_toc);
    }

    #[test]
    fn loads_new_schema() {
        let s = parse_settings(
            r#"{"windowMode":"tabs","pageWidth":"full","recentFiles":["C:\\a.md"],"showToc":true}"#,
        );
        assert_eq!(s.page_width, "full");
        assert_eq!(s.recent_files, vec!["C:\\a.md".to_string()]);
        assert!(s.show_toc);
    }

    #[test]
    fn invalid_values_fall_back() {
        let s = parse_settings(r#"{"windowMode":"bogus","pageWidth":"huge"}"#);
        assert_eq!(s.window_mode, "tabs");
        assert_eq!(s.page_width, "standard");
    }

    #[test]
    fn broken_json_uses_defaults() {
        assert_eq!(parse_settings("{not json"), AppSettings::default());
    }

    #[test]
    fn recent_files_are_capped_and_deduped() {
        let mut s = AppSettings::default();
        for i in 0..(MAX_RECENT + 4) {
            s.push_recent(&format!("/tmp/f{i}.md"));
        }
        assert_eq!(s.recent_files.len(), MAX_RECENT);
        assert_eq!(s.recent_files[0], format!("/tmp/f{}.md", MAX_RECENT + 3));

        s.push_recent(&format!("/tmp/f{}.md", MAX_RECENT + 3));
        assert_eq!(s.recent_files.len(), MAX_RECENT);
        let count = s
            .recent_files
            .iter()
            .filter(|p| *p == &format!("/tmp/f{}.md", MAX_RECENT + 3))
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn recent_files_skip_missing() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.md");
        fs::write(&real, "x").unwrap();
        let mut s = AppSettings::default();
        s.push_recent("/definitely/not/here.md");
        s.push_recent(&real.to_string_lossy());
        let existing = s.existing_recent();
        assert_eq!(existing.len(), 1);
        assert!(existing[0].ends_with("real.md"));
    }

    #[test]
    fn roundtrips_through_json() {
        let mut s = AppSettings::default();
        s.push_recent("/tmp/x.md");
        s.show_toc = true;
        let json = serde_json::to_string(&s).unwrap();
        let back = parse_settings(&json);
        assert_eq!(back, s.normalized());
    }
}
