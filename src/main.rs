#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! MD Viewer Lite — Rust + Tauri 2 + WebView2.
//!
//! Startup order matters:
//! 1. parse the CLI so the initial file can be read before the window exists,
//! 2. honour `windowMode` / `-new-window` before the single-instance plugin
//!    can swallow this process,
//! 3. register the image protocol and the watcher,
//! 4. build the native menu.

mod assets;
mod commands;
mod links;
mod markdown;
mod menu;
mod paths;
mod settings;
mod state;
mod watch;

use state::{AppState, FilePayload};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{Emitter, Manager};

/// Single-instance forwarding is only enabled when the user did not ask for an
/// independent process. The plugin registers its platform lock at build time,
/// so the decision has to be taken before `Builder::default()` runs; the flag
/// below carries it into the plugin callback without a second lock.
static FORWARD_ENABLED: Mutex<bool> = Mutex::new(true);

const LOG_MAX_BYTES: u64 = 1_048_576;

pub fn log_path() -> PathBuf {
    settings::settings_dir().join("md-viewer-lite.log")
}

pub fn log_debug(msg: &str) {
    let dir = settings::settings_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = log_path();
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > LOG_MAX_BYTES {
            let _ = std::fs::write(&path, b"");
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(f, "[{ts}] [PID {}] {msg}", std::process::id());
    }
}

fn clean_arg(raw: &str) -> String {
    raw.trim().trim_matches('"').trim_matches('\'').trim().to_string()
}

fn has_new_window_flag(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| {
        let a = clean_arg(a);
        a == "-new-window" || a == "--new-window"
    })
}

/// First argument that looks like an existing file, resolved against the
/// process cwd so `md-viewer-lite readme.md` works from a shell.
pub fn find_file_arg(args: &[String]) -> String {
    for raw in args.iter().skip(1) {
        let arg = clean_arg(raw);
        if arg.is_empty() || arg.starts_with('-') {
            continue;
        }
        let lower = arg.to_ascii_lowercase();
        if lower.ends_with(".exe") || lower.ends_with(".dll") {
            continue;
        }
        let candidate = PathBuf::from(&arg);
        let resolved = if candidate.is_absolute() {
            candidate
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(&candidate)
        };
        if resolved.is_file() {
            return resolved.to_string_lossy().to_string();
        }
        // Keep UNC-ish paths that exist as given (Windows).
        if Path::new(&arg).is_file() {
            return arg;
        }
    }
    String::new()
}

pub fn set_forward_enabled(enabled: bool) {
    if let Ok(mut flag) = FORWARD_ENABLED.lock() {
        *flag = enabled;
    }
}

/// Spawn an independent instance (`-new-window`), optionally with a file.
pub fn spawn_new_window(file_path: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("-new-window");
    if !file_path.trim().is_empty() {
        cmd.arg(file_path);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    log_debug(&format!("spawn_new_window for '{file_path}'"));
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let explicit_new_window = has_new_window_flag(&args);
    let settings = settings::load_settings();
    let tabs_mode = settings.window_mode != "windows";
    // A second launch must only be swallowed when this app is a single-window
    // instance by configuration.
    let forward_enabled = tabs_mode && !explicit_new_window;
    if let Ok(mut flag) = FORWARD_ENABLED.lock() {
        *flag = forward_enabled;
    }
    let target_file = find_file_arg(&args);

    log_debug(&format!(
        "start: mode={} newWindow={} forward={} file='{}'",
        settings.window_mode, explicit_new_window, forward_enabled, target_file
    ));

    let initial = if target_file.is_empty() {
        None
    } else {
        FilePayload::from_path(&target_file).ok()
    };

    let initial_for_setup = initial.clone();

    let mut builder = tauri::Builder::default();
    // Single-instance is registered first, and only when this process should
    // own the tabs-mode lock. Windows mode and `-new-window` must start an
    // independent process, so they skip the plugin entirely.
    if forward_enabled {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let argv_new_window = has_new_window_flag(&argv);
            let allowed = FORWARD_ENABLED.lock().map(|f| *f).unwrap_or(false);
            if argv_new_window || !allowed {
                // Second launch asked for its own process. Re-spawn with the
                // same args; the child sees `-new-window` / windows mode and
                // does not take the lock.
                let exe = std::env::current_exe().unwrap_or_default();
                let mut cmd = std::process::Command::new(exe);
                for a in argv.iter().skip(1) {
                    cmd.arg(a);
                }
                if !argv_new_window {
                    cmd.arg("-new-window");
                }
                let _ = cmd.spawn();
                return;
            }
            let path = find_file_arg(&argv);
            if path.is_empty() {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.unminimize();
                    let _ = win.show();
                    let _ = win.set_focus();
                }
                return;
            }
            menu::open_path(app, &path);
        }));
    }

    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_uri_scheme_protocol(markdown::ASSET_SCHEME, |ctx, request| {
            assets::handle(ctx, request)
        })
        .on_window_event(|window, event| {
            let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event else {
                return;
            };
            let state = window.state::<AppState>();
            let mut first = None;
            for path in paths {
                if path.is_file() {
                    state.allowlist.grant_drop(path);
                    if first.is_none() {
                        first = Some(path.to_string_lossy().to_string());
                    }
                }
            }
            if let Some(path) = first {
                let _ = window.emit("native-file-drop", path);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_file,
            commands::read_file,
            commands::allow_dropped_file,
            commands::open_file_dialog,
            commands::save_file,
            commands::save_file_dialog,
            commands::confirm_discard,
            commands::info_dialog,
            commands::open_external,
            commands::open_system_path,
            commands::reveal_in_explorer,
            commands::resolve_link,
            commands::render_markdown,
            commands::set_doc_path,
            commands::unwatch_file,
            commands::get_settings,
            commands::set_window_mode,
            commands::set_page_width,
            commands::set_show_toc,
            commands::get_recent_files,
            commands::clear_recent_files,
            commands::show_main_window,
            commands::set_window_title,
            commands::new_window,
            commands::notify_dir_changed,
            commands::quit_app,
            commands::app_version,
            commands::toggle_fullscreen,
            commands::refresh_menus,
            commands::print_page,
            commands::debug_log,
        ])
        .setup(move |app| {
            let state = AppState::new(initial_for_setup);
            if let Some(payload) = state.initial_file.lock().unwrap().as_ref() {
                state.allowlist.allow_document(Path::new(&payload.path));
            }
            app.manage(state);

            // File watching: forward disk changes to the page.
            let handle = app.handle().clone();
            let watch = &app.state::<AppState>().watch;
            if let Err(err) = watch.start(move |events| {
                let payload: Vec<watch::WatchEvent> = events;
                let _ = handle.emit("file-external-change", payload);
            }) {
                log_debug(&format!("watcher init failed: {err}"));
            }

            menu::build_menu(app.handle())?;

            // The window stays hidden until the page calls show_main_window.
            // If the page never gets that far, reveal it anyway so a script
            // error cannot leave the process running with no window.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(2500));
                if let Some(win) = handle.get_webview_window("main") {
                    if !win.is_visible().unwrap_or(false) {
                        log_debug("startup fallback: showing main window");
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_file_arg_and_skips_flags() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.md");
        std::fs::write(&file, "# a").unwrap();
        let args = vec![
            "app.exe".to_string(),
            "-new-window".to_string(),
            "\"quoted\"".to_string(),
            file.to_string_lossy().to_string(),
        ];
        let found = find_file_arg(&args);
        assert!(found.ends_with("a.md"));
    }

    #[test]
    fn resolves_relative_path_against_cwd() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("rel.md");
        std::fs::write(&file, "# rel").unwrap();
        let prev = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir.path()).unwrap();
        let found = find_file_arg(&["app.exe".to_string(), "rel.md".to_string()]);
        std::env::set_current_dir(prev).unwrap();
        assert!(found.ends_with("rel.md"), "{found}");
    }

    #[test]
    fn detects_new_window_flag() {
        let args = vec!["app.exe".into(), "--new-window".into()];
        assert!(has_new_window_flag(&args));
        let args = vec!["app.exe".into(), "file.md".into()];
        assert!(!has_new_window_flag(&args));
    }

    #[test]
    fn log_lives_in_the_app_settings_dir() {
        let path = log_path();
        assert!(path.starts_with(settings::settings_dir()));
        assert_eq!(path.file_name().unwrap(), "md-viewer-lite.log");
        assert_ne!(path, std::env::temp_dir().join("md-viewer-lite.log"));
    }
}
