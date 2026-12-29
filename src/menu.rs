//! Native menu (File / Edit / View / Help).
//!
//! Labels and accelerators match v2 exactly. Two additions are visually quiet:
//! `File > Open Recent` and `View > Table of Contents`.

use crate::commands;
use crate::settings::AppSettings;
use crate::state::AppState;
use std::path::Path;
use tauri::menu::{
    CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder, Submenu, SubmenuBuilder,
};
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_dialog::DialogExt;

const RECENT_MENU_ID: &str = "file_recent";

fn emit_cmd(app: &AppHandle<Wry>, cmd: &str) {
    let _ = app.emit("edit-command", cmd);
}

/// Open a known path in the running window, or spawn a window in
/// `windowMode=windows`.
pub fn open_path(app: &AppHandle<Wry>, path: &str) {
    let state = app.state::<AppState>();
    let windows_mode = state
        .settings
        .lock()
        .map(|s| s.window_mode == "windows")
        .unwrap_or(false);
    if windows_mode {
        let _ = crate::spawn_new_window(path);
        return;
    }
    match crate::state::FilePayload::from_path(path) {
        Ok(payload) => {
            state.allowlist.allow_document(Path::new(path));
            let _ = state.watch.watch(Path::new(path));
            state.remember_opened(path);
            let _ = app.emit("file-opened", payload);
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
            }
        }
        Err(err) => crate::log_debug(&format!("open_path failed for {path}: {err}")),
    }
}

/// Build (or rebuild) the whole application menu.
pub fn build_menu(app: &AppHandle<Wry>) -> tauri::Result<()> {
    let settings = app
        .state::<AppState>()
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let recent = app.state::<AppState>().recent_files();

    // ---- File ----
    let new_tab = MenuItemBuilder::with_id("file_new_tab", "New Tab")
        .accelerator("CmdOrCtrl+t")
        .build(app)?;
    let new_window_item = MenuItemBuilder::with_id("file_new_window", "New Window")
        .accelerator("CmdOrCtrl+Shift+n")
        .build(app)?;
    let open_item = MenuItemBuilder::with_id("file_open", "Open…")
        .accelerator("CmdOrCtrl+o")
        .build(app)?;
    let open_new = MenuItemBuilder::with_id("file_open_new", "Open in New Window…")
        .accelerator("CmdOrCtrl+Shift+o")
        .build(app)?;
    let recent_menu = build_recent_submenu(app, &recent)?;
    let close_tab = MenuItemBuilder::with_id("file_close_tab", "Close Tab")
        .accelerator("CmdOrCtrl+w")
        .build(app)?;
    let save = MenuItemBuilder::with_id("file_save", "Save")
        .accelerator("CmdOrCtrl+s")
        .build(app)?;
    let save_as = MenuItemBuilder::with_id("file_save_as", "Save As…")
        .accelerator("CmdOrCtrl+Shift+s")
        .build(app)?;
    let print = MenuItemBuilder::with_id("file_print", "Save as PDF / Print…")
        .accelerator("CmdOrCtrl+p")
        .build(app)?;
    let quit = MenuItemBuilder::with_id("file_quit", "Quit")
        .accelerator("CmdOrCtrl+q")
        .build(app)?;

    let file_menu = SubmenuBuilder::new(app, "File")
        .items(&[
            &new_tab,
            &new_window_item,
            &open_item,
            &open_new,
            &recent_menu,
        ])
        .separator()
        .item(&close_tab)
        .separator()
        .items(&[&save, &save_as])
        .separator()
        .item(&print)
        .separator()
        .item(&quit)
        .build()?;

    // ---- Edit ----
    let select_all = MenuItemBuilder::with_id("edit_select_all", "Select All")
        .accelerator("CmdOrCtrl+a")
        .build(app)?;
    let find = MenuItemBuilder::with_id("edit_find", "Find")
        .accelerator("CmdOrCtrl+f")
        .build(app)?;
    let find_next = MenuItemBuilder::with_id("edit_find_next", "Find Next")
        .accelerator("F3")
        .build(app)?;
    let find_prev = MenuItemBuilder::with_id("edit_find_prev", "Find Previous")
        .accelerator("Shift+F3")
        .build(app)?;

    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .item(&select_all)
        .separator()
        .items(&[&find, &find_next, &find_prev])
        .build()?;

    // ---- View ----
    let refresh = MenuItemBuilder::with_id("view_refresh", "Refresh")
        .accelerator("CmdOrCtrl+r")
        .build(app)?;
    let toggle_source = MenuItemBuilder::with_id("view_toggle_source", "Toggle Source Editor")
        .accelerator("CmdOrCtrl+e")
        .build(app)?;
    let toc = CheckMenuItemBuilder::with_id("view_toc", "Table of Contents")
        .checked(settings.show_toc)
        .build(app)?;

    let dir_auto = CheckMenuItemBuilder::with_id("dir_auto", "Auto (Detect)")
        .checked(true)
        .build(app)?;
    let dir_rtl = CheckMenuItemBuilder::with_id("dir_rtl", "Right to Left (RTL)").build(app)?;
    let dir_ltr = CheckMenuItemBuilder::with_id("dir_ltr", "Left to Right (LTR)").build(app)?;
    let dir_menu = SubmenuBuilder::new(app, "Text Direction")
        .items(&[&dir_auto, &dir_rtl, &dir_ltr])
        .build()?;

    let w_standard = CheckMenuItemBuilder::with_id("pw_standard", "Standard (920px)")
        .checked(settings.page_width == "standard")
        .build(app)?;
    let w_wide = CheckMenuItemBuilder::with_id("pw_wide", "Wide (1280px)")
        .checked(settings.page_width == "wide")
        .build(app)?;
    let w_full = CheckMenuItemBuilder::with_id("pw_full", "Full Width (100%)")
        .checked(settings.page_width == "full")
        .build(app)?;
    let width_menu = SubmenuBuilder::new(app, "Page Width")
        .items(&[&w_standard, &w_wide, &w_full])
        .build()?;

    let mode_tabs = CheckMenuItemBuilder::with_id("wm_tabs", "Multi-Tab (Single Window)")
        .checked(settings.window_mode != "windows")
        .build(app)?;
    let mode_windows = CheckMenuItemBuilder::with_id("wm_windows", "Multi-Window (Independent Windows)")
        .checked(settings.window_mode == "windows")
        .build(app)?;
    let window_mode_menu = SubmenuBuilder::new(app, "Window Mode")
        .items(&[&mode_tabs, &mode_windows])
        .build()?;

    let fullscreen = MenuItemBuilder::with_id("view_fullscreen", "Fullscreen")
        .accelerator("F11")
        .build(app)?;

    let view_menu = SubmenuBuilder::new(app, "View")
        .items(&[&refresh, &toggle_source, &toc])
        .separator()
        .item(&dir_menu)
        .item(&width_menu)
        .separator()
        .item(&window_mode_menu)
        .separator()
        .item(&fullscreen)
        .build()?;

    // ---- Help ----
    let about = MenuItemBuilder::with_id("help_about", "About MD Viewer Lite").build(app)?;
    let help_menu = SubmenuBuilder::new(app, "Help").item(&about).build()?;

    let menu = MenuBuilder::new(app)
        .items(&[&file_menu, &edit_menu, &view_menu, &help_menu])
        .build()?;
    app.set_menu(menu)?;
    app.on_menu_event(move |app_handle, event| {
        handle_menu_event(app_handle, event.id().0.as_str());
    });
    Ok(())
}

fn build_recent_submenu(app: &AppHandle<Wry>, recent: &[String]) -> tauri::Result<Submenu<Wry>> {
    let mut builder = SubmenuBuilder::with_id(app, RECENT_MENU_ID, "Open Recent");
    if recent.is_empty() {
        let empty = MenuItemBuilder::with_id("recent_empty", "No Recent Files")
            .enabled(false)
            .build(app)?;
        return builder.item(&empty).build();
    }
    let mut items: Vec<tauri::menu::MenuItem<Wry>> = Vec::new();
    for (idx, path) in recent.iter().enumerate() {
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        let label = format!("{idx}. {name}");
        items.push(MenuItemBuilder::with_id(format!("recent:{idx}"), label).build(app)?);
    }
    let refs: Vec<&dyn tauri::menu::IsMenuItem<Wry>> =
        items.iter().map(|i| i as &dyn tauri::menu::IsMenuItem<Wry>).collect();
    builder = builder.items(&refs);
    let clear = MenuItemBuilder::with_id("recent_clear", "Clear Recent Files").build(app)?;
    builder.separator().item(&clear).build()
}

/// Refresh only the recent-files submenu (targeted edit, no full menu swap).
pub fn refresh_recent_menu(app: &AppHandle<Wry>, state: &AppState) {
    let recent = state.recent_files();
    let Some(menu) = app.menu() else {
        return;
    };
    let Some(sub) = menu.get(RECENT_MENU_ID).and_then(|k| k.as_submenu().cloned()) else {
        return;
    };
    // Deferred: never mutate the menu synchronously inside a menu event.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(120));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = clear_submenu(&sub);
            if recent.is_empty() {
                if let Ok(item) = MenuItemBuilder::with_id("recent_empty", "No Recent Files")
                    .enabled(false)
                    .build(&handle)
                {
                    let _ = sub.append(&item);
                }
                return;
            }
            for (idx, path) in recent.iter().enumerate() {
                let name = Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.clone());
                if let Ok(item) =
                    MenuItemBuilder::with_id(format!("recent:{idx}"), format!("{idx}. {name}"))
                        .build(&handle)
                {
                    let _ = sub.append(&item);
                }
            }
            if let Ok(sep) = tauri::menu::PredefinedMenuItem::separator(&handle) {
                let _ = sub.append(&sep);
            }
            if let Ok(clear) = MenuItemBuilder::with_id("recent_clear", "Clear Recent Files")
                .build(&handle)
            {
                let _ = sub.append(&clear);
            }
        });
    });
}

fn clear_submenu(sub: &Submenu<Wry>) -> tauri::Result<()> {
    while !sub.items()?.is_empty() {
        if sub.remove_at(0)?.is_none() {
            break;
        }
    }
    Ok(())
}

/// Update the window-mode radio group.
pub fn set_window_mode_checked(app: &AppHandle<Wry>, settings: &AppSettings) {
    let _ = set_checked(app, "wm_tabs", settings.window_mode != "windows");
    let _ = set_checked(app, "wm_windows", settings.window_mode == "windows");
}

/// Update the page-width radio group.
pub fn set_page_width_checked(app: &AppHandle<Wry>, settings: &AppSettings) {
    let _ = set_checked(app, "pw_standard", settings.page_width == "standard");
    let _ = set_checked(app, "pw_wide", settings.page_width == "wide");
    let _ = set_checked(app, "pw_full", settings.page_width == "full");
}

pub fn set_toc_checked(app: &AppHandle<Wry>, show: bool) {
    let _ = set_checked(app, "view_toc", show);
}

fn set_checked(app: &AppHandle<Wry>, id: &str, value: bool) -> Option<()> {
    let menu = app.menu()?;
    let item = menu.get(id)?.as_check_menuitem().cloned()?;
    let _ = item.set_checked(value);
    Some(())
}

fn set_dir_checked(app: &AppHandle<Wry>, which: &str) {
    let _ = set_checked(app, "dir_auto", which == "auto");
    let _ = set_checked(app, "dir_rtl", which == "rtl");
    let _ = set_checked(app, "dir_ltr", which == "ltr");
}

fn pick_file_async(app: &AppHandle<Wry>, then: impl FnOnce(String) + Send + 'static) {
    let app = app.clone();
    if let Some(win) = app.get_webview_window("main") {
        win.dialog()
            .file()
            .set_parent(&win)
            .add_filter(
                "Markdown",
                &["md", "markdown", "txt", "text", "log", "mdown", "mdx", "rst"],
            )
            .add_filter("All Files", &["*"])
            .pick_file(move |picked| {
                if let Some(path) = picked {
                    then(path.to_string());
                }
            });
    }
}

fn handle_menu_event(app: &AppHandle<Wry>, id: &str) {
    crate::log_debug(&format!("menu event: {id}"));
    if let Some(rest) = id.strip_prefix("recent:") {
        let idx = rest.parse::<usize>().unwrap_or(usize::MAX);
        let state = app.state::<AppState>();
        let path = state.recent_files().get(idx).cloned();
        if let Some(path) = path {
            open_path(app, &path);
        }
        return;
    }

    match id {
        "file_new_tab" => emit_cmd(app, "new-tab"),
        "file_new_window" => {
            let _ = crate::spawn_new_window("");
        }
        "file_open" => {
            let app_handle = app.clone();
            pick_file_async(app, move |path| open_path(&app_handle, &path));
        }
        "file_open_new" => {
            pick_file_async(app, |path| {
                let _ = crate::spawn_new_window(&path);
            });
        }
        "recent_clear" => {
            if let Ok(mut guard) = app.state::<AppState>().settings.lock() {
                guard.recent_files.clear();
                let snapshot = guard.clone();
                drop(guard);
                let _ = crate::settings::save_settings(&snapshot);
            }
            refresh_recent_menu(app, app.state::<AppState>().inner());
        }
        "file_close_tab" => emit_cmd(app, "close-tab"),
        "file_save" => emit_cmd(app, "save"),
        "file_save_as" => emit_cmd(app, "save-as"),
        "file_print" => emit_cmd(app, "print"),
        "file_quit" => app.exit(0),
        "edit_select_all" => emit_cmd(app, "select-all"),
        "edit_find" => emit_cmd(app, "find"),
        "edit_find_next" => emit_cmd(app, "find-next"),
        "edit_find_prev" => emit_cmd(app, "find-prev"),
        "view_refresh" => emit_cmd(app, "refresh"),
        "view_toggle_source" => emit_cmd(app, "toggle-source"),
        "view_toc" => {
            let state = app.state::<AppState>();
            let next = state
                .settings
                .lock()
                .map(|s| !s.show_toc)
                .unwrap_or(true);
            commands::set_show_toc(app.clone(), state, next);
        }
        "dir_auto" | "dir_rtl" | "dir_ltr" => {
            let which = match id {
                "dir_rtl" => "rtl",
                "dir_ltr" => "ltr",
                _ => "auto",
            };
            set_dir_checked(app, which);
            emit_cmd(app, &format!("dir-{which}"));
        }
        "pw_standard" | "pw_wide" | "pw_full" => {
            let width = match id {
                "pw_wide" => "wide",
                "pw_full" => "full",
                _ => "standard",
            };
            commands::set_page_width(app.clone(), app.state::<AppState>(), width.to_string());
        }
        "wm_tabs" | "wm_windows" => {
            let mode = if id == "wm_windows" { "windows" } else { "tabs" };
            commands::set_window_mode(app.clone(), app.state::<AppState>(), mode.to_string());
        }
        "view_fullscreen" => {
            if let Some(win) = app.get_webview_window("main") {
                let next = !win.is_fullscreen().unwrap_or(false);
                let _ = win.set_fullscreen(next);
            }
        }
        "help_about" => {
            let version = env!("CARGO_PKG_VERSION");
            if let Some(win) = app.get_webview_window("main") {
                win.dialog()
                    .message(format!(
                        "MD Viewer Lite\nVersion {version}\n\nOffline Markdown viewer with bidirectional RTL/LTR support."
                    ))
                    .title("About MD Viewer Lite")
                    .show(|_| {});
            }
        }
        "recent_empty" => {}
        _ => {}
    }
}

