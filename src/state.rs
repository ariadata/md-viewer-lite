//! Shared application state.

use crate::markdown::AssetRegistry;
use crate::paths::PathAllowlist;
use crate::settings::AppSettings;
use crate::watch::WatchService;
use std::path::PathBuf;
use std::sync::Mutex;

/// Data exchanged with the page for one document.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FilePayload {
    pub path: String,
    pub name: String,
    pub content: String,
    #[serde(rename = "isUntitled", default)]
    pub is_untitled: bool,
}

impl FilePayload {
    pub fn from_path(path: &str) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path))?;
        let name = std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string());
        Ok(Self {
            path: path.to_string(),
            name,
            content: text,
            is_untitled: false,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SaveResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canceled: Option<bool>,
}

impl SaveResult {
    pub fn ok(path: &str) -> Self {
        let name = std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        Self {
            ok: true,
            path: Some(path.to_string()),
            name: Some(name),
            error: None,
            canceled: None,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            path: None,
            name: None,
            error: Some(message.into()),
            canceled: None,
        }
    }

    pub fn canceled() -> Self {
        Self {
            ok: false,
            path: None,
            name: None,
            error: None,
            canceled: Some(true),
        }
    }
}

/// Everything the backend needs while serving the page.
pub struct AppState {
    /// Document handed to the page on startup (CLI / single-instance forward).
    pub initial_file: Mutex<Option<FilePayload>>,
    /// Active text direction mode, mirrored from the page for the menu.
    pub dir_mode: Mutex<String>,
    pub settings: Mutex<AppSettings>,
    pub assets: Mutex<AssetRegistry>,
    pub allowlist: PathAllowlist,
    /// Last successful render, used to flag image reloads for the same file.
    pub watch: WatchService,
    pub app_start_dir: PathBuf,
}

impl AppState {
    pub fn new(initial: Option<FilePayload>) -> Self {
        let settings = crate::settings::load_settings();
        let state = Self {
            initial_file: Mutex::new(initial),
            dir_mode: Mutex::new("auto".to_string()),
            settings: Mutex::new(settings),
            assets: Mutex::new(AssetRegistry::new()),
            allowlist: PathAllowlist::new(),
            watch: WatchService::new(),
            app_start_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        };
        state
    }

    pub fn remember_opened(&self, path: &str) {
        let _ = self.allowlist.allow_document(std::path::Path::new(path));
        let _ = self.watch.watch(std::path::Path::new(path));
        let mut guard = self.settings.lock().unwrap();
        guard.push_recent(path);
        let snapshot = guard.clone();
        drop(guard);
        let _ = crate::settings::save_settings(&snapshot);
    }

    pub fn forget_opened(&self, path: &str) {
        self.watch.unwatch(std::path::Path::new(path));
    }

    pub fn recent_files(&self) -> Vec<String> {
        self.settings
            .lock()
            .map(|s| s.existing_recent())
            .unwrap_or_default()
    }
}
