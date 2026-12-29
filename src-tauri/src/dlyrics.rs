//! Floating desktop-lyrics window: transparent, always-on-top, skippable taskbar entry.
//! The main window pushes lyric + style state through the `dlyrics:state` event; this module
//! only owns the native window lifecycle (create / hide / resize / click-through / drag).
//!
//! The window is created hidden once during app setup and then shown / hidden on demand.
//! Creating a second webview after startup proved unreliable on Windows (WebView2 controller
//! creation could stall), while setup-time creation is fast and deterministic.

use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::CmdResult;

pub const DL_LABEL: &str = "desktop-lyrics";
const DL_WIDTH: f64 = 880.0;
const DL_HEIGHT_ONE: f64 = 104.0;
const DL_HEIGHT_TWO: f64 = 168.0;

fn saved_setting(app: &AppHandle, key: &str) -> Option<String> {
    let state = app.try_state::<crate::AppState>()?;
    let db = state.amber.db.lock().ok()?;
    db.get_setting(key).ok().flatten()
}

/// True when the lyrics window exists and is currently visible.
pub fn is_open(app: &AppHandle) -> bool {
    app.get_webview_window(DL_LABEL)
        .map(|w| w.is_visible().unwrap_or(false))
        .unwrap_or(false)
}

/// Height derived from the persisted line count + font size (mirrors `dlyricsHeight` in app.js).
fn initial_height(app: &AppHandle) -> f64 {
    let size = saved_setting(app, "dlyrics_size")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| (18.0..=84.0).contains(v))
        .unwrap_or(36.0);
    if saved_setting(app, "dlyrics_lines").as_deref() == Some("1") {
        (size * 1.45 + 46.0).round().max(DL_HEIGHT_ONE)
    } else {
        (size * 2.85 + 62.0).round().max(DL_HEIGHT_TWO)
    }
}

fn default_position(app: &AppHandle, height: f64) -> (f64, f64) {
    if let Ok(Some(mon)) = app.primary_monitor() {
        let scale = mon.scale_factor();
        let w = mon.size().width as f64 / scale;
        let h = mon.size().height as f64 / scale;
        let x0 = mon.position().x as f64 / scale;
        let y0 = mon.position().y as f64 / scale;
        return (x0 + (w - DL_WIDTH) / 2.0, y0 + h - height - 96.0);
    }
    (260.0, 560.0)
}

fn create_window(app: &AppHandle, visible: bool) -> CmdResult<tauri::WebviewWindow> {
    let height = initial_height(app);
    let (sx, sy) = (saved_setting(app, "dlyrics_x"), saved_setting(app, "dlyrics_y"));
    let pos = match (sx.and_then(|v| v.parse::<f64>().ok()), sy.and_then(|v| v.parse::<f64>().ok())) {
        (Some(x), Some(y)) => (x, y),
        _ => default_position(app, height),
    };
    let win = WebviewWindowBuilder::new(app, DL_LABEL, WebviewUrl::App("lyrics.html".into()))
        .title("琥珀桌面歌词")
        .inner_size(DL_WIDTH, height)
        .position(pos.0, pos.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(visible)
        .focused(false)
        .build()
        .map_err(|e| format!("无法创建桌面歌词窗口：{e}"))?;
    let locked = saved_setting(app, "dlyrics_locked").as_deref() == Some("1");
    let _ = win.set_ignore_cursor_events(locked);
    Ok(win)
}

/// Called once from the app setup hook: builds the hidden overlay so showing it later is instant.
pub fn precreate(app: &AppHandle) {
    if app.get_webview_window(DL_LABEL).is_some() {
        return;
    }
    if let Err(e) = create_window(app, false) {
        eprintln!("[amber] desktop lyrics precreate: {e}");
    }
}

fn show_internal(app: &AppHandle) -> CmdResult<()> {
    if let Some(win) = app.get_webview_window(DL_LABEL) {
        let _ = win.show();
        let _ = app.emit("dlyrics:opened", ());
        return Ok(());
    }
    // Overlay was destroyed externally: rebuild it on the event-loop thread.
    let handle = app.clone();
    app.run_on_main_thread(move || match create_window(&handle, true) {
        Ok(_) => {
            let _ = handle.emit("dlyrics:opened", ());
        }
        Err(e) => {
            eprintln!("[amber] desktop lyrics window: {e}");
            let _ = handle.emit("dlyrics:error", e);
        }
    })
    .map_err(|e| e.to_string())
}

fn hide_internal(app: &AppHandle) -> CmdResult<()> {
    if let Some(win) = app.get_webview_window(DL_LABEL) {
        let _ = win.hide();
    }
    let _ = app.emit("dlyrics:closed", ());
    Ok(())
}

/// Used by the global shortcut / tray menu: toggles the lyrics overlay and lets the main window
/// sync its persisted `dlyrics_enabled` setting through `dlyrics:opened` / `dlyrics:closed`.
pub fn toggle_from_shortcut(app: &AppHandle) {
    if is_open(app) {
        let _ = hide_internal(app);
    } else {
        let _ = show_internal(app);
    }
}

#[tauri::command]
pub async fn dlyrics_show(app: AppHandle) -> CmdResult<()> {
    show_internal(&app)
}

#[tauri::command]
pub async fn dlyrics_hide(app: AppHandle) -> CmdResult<()> {
    hide_internal(&app)
}

#[tauri::command]
pub async fn dlyrics_toggle(app: AppHandle) -> CmdResult<bool> {
    if is_open(&app) {
        hide_internal(&app)?;
        Ok(false)
    } else {
        show_internal(&app)?;
        Ok(true)
    }
}

#[tauri::command]
pub fn dlyrics_status(app: AppHandle) -> bool {
    is_open(&app)
}

#[tauri::command]
pub fn dlyrics_set_height(app: AppHandle, height: f64) -> CmdResult<()> {
    let Some(win) = app.get_webview_window(DL_LABEL) else { return Ok(()) };
    let h = height.clamp(64.0, 420.0);
    win.set_size(LogicalSize::new(DL_WIDTH, h)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn dlyrics_set_click_through(app: AppHandle, on: bool) -> CmdResult<()> {
    let Some(win) = app.get_webview_window(DL_LABEL) else { return Ok(()) };
    win.set_ignore_cursor_events(on).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn dlyrics_drag(app: AppHandle) -> CmdResult<()> {
    let Some(win) = app.get_webview_window(DL_LABEL) else { return Ok(()) };
    win.start_dragging().map_err(|e| e.to_string())
}

/// Saves the current logical position so the lyrics bar reopens where it was left.
pub fn remember_position(app: &AppHandle, x: f64, y: f64) {
    let Some(state) = app.try_state::<crate::AppState>() else { return };
    if let Ok(db) = state.amber.db.lock() {
        let _ = db.set_setting("dlyrics_x", &format!("{x:.1}"));
        let _ = db.set_setting("dlyrics_y", &format!("{y:.1}"));
    };
}

/// Re-centers the lyrics bar horizontally on the primary monitor (used by "回到屏幕底部居中").
#[tauri::command]
pub fn dlyrics_reset_position(app: AppHandle) -> CmdResult<()> {
    let Some(win) = app.get_webview_window(DL_LABEL) else { return Ok(()) };
    let height = win
        .outer_size()
        .map(|s| s.height as f64 / win.scale_factor().unwrap_or(1.0))
        .unwrap_or_else(|_| initial_height(&app));
    let (x, y) = default_position(&app, height);
    win.set_position(LogicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    remember_position(&app, x, y);
    Ok(())
}
