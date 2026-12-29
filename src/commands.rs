//! Commands exposed to the page.
//!
//! The WebView executes whatever lands in the preview, so every command that
//! takes a path goes through `PathAllowlist` first.

use crate::links::{self, LinkResolution};
use crate::markdown::{self, RenderResult};
use crate::settings::{self, AppSettings};
use crate::state::{AppState, FilePayload, SaveResult};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};
use tauri_plugin_opener::OpenerExt;

// ---------- reading ----------

#[tauri::command]
pub fn get_initial_file(state: State<'_, AppState>) -> Option<FilePayload> {
    let initial = state.initial_file.lock().ok().and_then(|mut g| g.take());
    if let Some(payload) = initial.as_ref() {
        state.allowlist.allow_document(Path::new(&payload.path));
        let _ = state.watch.watch(Path::new(&payload.path));
        state.remember_opened(&payload.path);
    }
    initial
}

#[tauri::command]
pub fn read_file(state: State<'_, AppState>, path: String) -> Result<FilePayload, String> {
    let path_buf = PathBuf::from(&path);
    if !state.allowlist.is_allowed(&path_buf) {
        crate::log_debug(&format!("read_file denied: {path}"));
        return Err(format!("access denied: {path}"));
    }
    let payload = FilePayload::from_path(&path)?;
    state.allowlist.allow_document(&path_buf);
    state.watch.watch(&path_buf)?;
    state.remember_opened(&payload.path);
    Ok(payload)
}

/// Open a file the window just received from an OS drop.
/// The path is accepted only when the drop handler recorded it.
#[tauri::command]
pub fn allow_dropped_file(state: State<'_, AppState>, path: String) -> Result<FilePayload, String> {
    if !state.allowlist.take_drop(Path::new(&path)) {
        crate::log_debug(&format!("allow_dropped_file denied: {path}"));
        return Err(format!("access denied: {path}"));
    }
    let payload = FilePayload::from_path(&path)?;
    state.allowlist.allow_document(Path::new(&path));
    state.watch.watch(Path::new(&path))?;
    state.remember_opened(&payload.path);
    Ok(payload)
}

#[tauri::command]
pub async fn open_file_dialog(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<FilePayload>, String> {
    let state = state.inner();
    // The blocking dialog runs off the main thread: WebView2 lives on it.
    let picked = tauri::async_runtime::spawn_blocking(move || {
        window
            .dialog()
            .file()
            .set_parent(&window)
            .add_filter(
                "Markdown",
                &["md", "markdown", "txt", "text", "log", "mdown", "mdx", "rst"],
            )
            .add_filter("All Files", &["*"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;

    let Some(file) = picked else {
        return Ok(None);
    };
    let path = file.to_string();
    let payload = FilePayload::from_path(&path)?;
    state.allowlist.allow_document(Path::new(&path));
    state.watch.watch(Path::new(&path))?;
    state.remember_opened(&payload.path);
    Ok(Some(payload))
}

// ---------- writing ----------

fn write_document(state: &AppState, path: &str, content: &str) -> SaveResult {
    let path_buf = PathBuf::from(path);
    if !state.allowlist.is_writable(&path_buf) {
        return SaveResult::error(format!("access denied: {path}"));
    }
    match std::fs::write(&path_buf, content.as_bytes()) {
        Ok(_) => {
            state.allowlist.allow_file(&path_buf);
            state.allowlist.allow_document(&path_buf);
            let _ = state.watch.watch(&path_buf);
            state.remember_opened(path);
            crate::log_debug(&format!("saved {path}"));
            SaveResult::ok(path)
        }
        Err(e) => SaveResult::error(e.to_string()),
    }
}

#[tauri::command]
pub fn save_file(state: State<'_, AppState>, path: String, content: String) -> SaveResult {
    write_document(state.inner(), &path, &content)
}

#[tauri::command]
pub async fn save_file_dialog(
    window: WebviewWindow,
    state: State<'_, AppState>,
    content: String,
    suggested_name: String,
) -> Result<SaveResult, String> {
    let state = state.inner();
    let suggested = if suggested_name.trim().is_empty() {
        "untitled.md".to_string()
    } else {
        suggested_name
    };
    let picked = tauri::async_runtime::spawn_blocking(move || {
        window
            .dialog()
            .file()
            .set_parent(&window)
            .add_filter("Markdown", &["md", "markdown"])
            .add_filter("Text", &["txt"])
            .add_filter("All Files", &["*"])
            .set_file_name(suggested)
            .blocking_save_file()
    })
    .await
    .map_err(|e| e.to_string())?;

    let Some(file) = picked else {
        return Ok(SaveResult::canceled());
    };
    let path = file.to_string();
    state.allowlist.allow_file(Path::new(&path));
    Ok(write_document(state, &path, &content))
}

#[tauri::command]
pub async fn confirm_discard(window: WebviewWindow, message: String) -> bool {
    let msg = if message.trim().is_empty() {
        "You have unsaved changes. Discard them?".to_string()
    } else {
        message
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        window
            .dialog()
            .message(msg)
            .title("Unsaved changes")
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Discard".to_string(),
                "Cancel".to_string(),
            ))
            .blocking_show_with_result()
    })
    .await
    .unwrap_or(MessageDialogResult::Cancel);
    matches!(result, MessageDialogResult::Ok | MessageDialogResult::Yes)
        || matches!(&result, MessageDialogResult::Custom(s) if s == "Discard")
}

#[tauri::command]
pub async fn info_dialog(window: WebviewWindow, title: String, message: String) -> bool {
    tauri::async_runtime::spawn_blocking(move || {
        window.dialog().message(message).title(title).blocking_show()
    })
    .await
    .unwrap_or(false)
}

// ---------- OS integration ----------

#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:"))
    {
        crate::log_debug(&format!("open_external refused: {url}"));
        return false;
    }
    app.opener().open_url(url, None::<&str>).is_ok()
}

#[tauri::command]
pub fn open_system_path(app: AppHandle, state: State<'_, AppState>, path: String) -> bool {
    if path.trim().is_empty() {
        return false;
    }
    let p = PathBuf::from(&path);
    if !p.exists() || !state.allowlist.is_allowed(&p) {
        crate::log_debug(&format!("open_system_path denied: {path}"));
        return false;
    }
    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
        if links::is_blocked_open_extension(ext) {
            crate::log_debug(&format!("open_system_path blocked executable: {path}"));
            return false;
        }
    }
    app.opener().open_path(path, None::<&str>).is_ok()
}

#[tauri::command]
pub fn reveal_in_explorer(app: AppHandle, state: State<'_, AppState>, path: String) -> bool {
    let p = PathBuf::from(&path);
    if !p.exists() || !state.allowlist.is_allowed(&p) {
        return false;
    }
    app.opener().reveal_item_in_dir(p).is_ok()
}

// ---------- links ----------

#[tauri::command]
pub fn resolve_link(
    state: State<'_, AppState>,
    link: String,
    current_path: String,
) -> LinkResolution {
    let base = if current_path.trim().is_empty() {
        state.app_start_dir.to_string_lossy().to_string()
    } else {
        current_path
    };
    let resolution = links::resolve_link(&link, &base);
    if matches!(
        resolution.kind.as_str(),
        "internal" | "external_file" | "folder" | "not_found"
    ) {
        if let Some(p) = resolution.resolved_path.as_ref() {
            let path = Path::new(p);
            // Relative targets next to an opened document stay inside an
            // allowed root. Anything else is rejected.
            if !state.allowlist.is_allowed(path) {
                return LinkResolution {
                    kind: "not_found".into(),
                    resolved_path: resolution.resolved_path,
                    name: resolution.name,
                    anchor: resolution.anchor,
                    exists: false,
                    error: Some("access denied".into()),
                };
            }
        }
    }
    resolution
}

// ---------- rendering ----------

#[tauri::command]
pub fn render_markdown(
    state: State<'_, AppState>,
    source: String,
    doc_path: Option<String>,
) -> RenderResult {
    render_impl(state.inner(), &source, doc_path.as_deref())
}

pub fn render_impl(state: &AppState, source: &str, doc_path: Option<&str>) -> RenderResult {
    let doc_buf = doc_path.map(PathBuf::from);
    let mut assets = match state.assets.lock() {
        Ok(a) => a,
        Err(_) => return RenderResult {
            html: String::new(),
            has_code: false,
            has_mermaid: false,
        },
    };
    markdown::render(source, doc_buf.as_deref(), &mut assets).into_result()
}

#[tauri::command]
pub fn set_doc_path(state: State<'_, AppState>, path: String) {
    let p = PathBuf::from(&path);
    if !p.is_file() || !state.allowlist.is_allowed(&p) {
        crate::log_debug(&format!("set_doc_path denied: {path}"));
        return;
    }
    state.allowlist.allow_document(&p);
    let _ = state.watch.watch(&p);
}

#[tauri::command]
pub fn unwatch_file(state: State<'_, AppState>, path: String) {
    state.forget_opened(&path);
}

// ---------- settings ----------

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings.lock().map(|s| s.clone()).unwrap_or_default()
}

fn update_settings(state: &AppState, mutate: impl FnOnce(&mut AppSettings)) -> Option<AppSettings> {
    let snapshot = {
        let mut guard = state.settings.lock().ok()?;
        mutate(&mut guard);
        guard.clone()
    };
    let _ = settings::save_settings(&snapshot);
    Some(snapshot)
}

#[tauri::command]
pub fn set_window_mode(app: AppHandle, state: State<'_, AppState>, mode: String) -> bool {
    let mode = if mode == "windows" { "windows" } else { "tabs" };
    let Some(snapshot) = update_settings(state.inner(), |s| s.window_mode = mode.to_string())
    else {
        return false;
    };
    let _ = app.emit("window-mode-changed", snapshot.window_mode.clone());
    crate::menu::set_window_mode_checked(&app, &snapshot);
    crate::set_forward_enabled(snapshot.window_mode != "windows");
    if snapshot.window_mode == "windows" {
        // Release the single-instance lock so the next launch is not swallowed.
        tauri_plugin_single_instance::destroy(&app);
    }
    true
}

#[tauri::command]
pub fn set_page_width(app: AppHandle, state: State<'_, AppState>, width: String) -> bool {
    let width = if width == "wide" || width == "full" {
        width
    } else {
        "standard".to_string()
    };
    let Some(snapshot) = update_settings(state.inner(), |s| s.page_width = width.clone()) else {
        return false;
    };
    let _ = app.emit("page-width-changed", snapshot.page_width.clone());
    crate::menu::set_page_width_checked(&app, &snapshot);
    true
}

#[tauri::command]
pub fn set_show_toc(app: AppHandle, state: State<'_, AppState>, show: bool) -> bool {
    let Some(snapshot) = update_settings(state.inner(), |s| s.show_toc = show) else {
        return false;
    };
    let _ = app.emit("toc-visibility-changed", snapshot.show_toc);
    crate::menu::set_toc_checked(&app, snapshot.show_toc);
    true
}

#[tauri::command]
pub fn get_recent_files(state: State<'_, AppState>) -> Vec<String> {
    state.recent_files()
}

#[tauri::command]
pub fn clear_recent_files(app: AppHandle, state: State<'_, AppState>) -> bool {
    if update_settings(state.inner(), |s| s.recent_files.clear()).is_none() {
        return false;
    }
    crate::menu::refresh_recent_menu(&app, state.inner());
    true
}

// ---------- window / process control ----------

/// Reveal the main window after the page has drawn its first frame.
/// The window starts hidden so the user never sees the empty WebView shell.
#[tauri::command]
pub fn show_main_window(window: WebviewWindow) {
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

#[tauri::command]
pub fn set_window_title(window: WebviewWindow, title: String) {
    let t = if title.trim().is_empty() {
        "MD Viewer Lite".to_string()
    } else {
        title
    };
    let _ = window.set_title(&t);
}

#[tauri::command]
pub fn new_window(state: State<'_, AppState>, file_path: String) -> Result<(), String> {
    if !file_path.trim().is_empty() && !state.allowlist.is_allowed(Path::new(&file_path)) {
        crate::log_debug(&format!("new_window denied: {file_path}"));
        return Err(format!("access denied: {file_path}"));
    }
    crate::spawn_new_window(&file_path)
}

#[tauri::command]
pub fn notify_dir_changed(state: State<'_, AppState>, dir: String) {
    if let Ok(mut guard) = state.dir_mode.lock() {
        *guard = dir;
    }
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
pub fn toggle_fullscreen(window: WebviewWindow) -> bool {
    let current = window.is_fullscreen().unwrap_or(false);
    let _ = window.set_fullscreen(!current);
    !current
}

#[tauri::command]
pub fn refresh_menus(app: AppHandle, state: State<'_, AppState>) {
    crate::menu::refresh_recent_menu(&app, state.inner());
}

#[tauri::command]
pub fn print_page(window: WebviewWindow) {
    let _ = window.eval("window.print();");
}

#[tauri::command]
pub fn debug_log(message: String) {
    crate::log_debug(&message);
}
