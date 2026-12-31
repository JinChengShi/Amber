//! Windows taskbar lyrics strip.
//!
//! A small transparent, always-on-top, click-through window placed over an empty stretch of the
//! Windows taskbar (right of the app icons, left of the notification area). The main window
//! pushes the same payload as the desktop-lyrics overlay through the `taskbar:state` event;
//! `taskbar.js` renders a single karaoke line inside it. On non-Windows platforms the feature is
//! reported as unsupported.

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::CmdResult;

pub const TL_LABEL: &str = "taskbar-lyrics";
const DEFAULT_W: f64 = 420.0;
const DEFAULT_H: f64 = 40.0;

/// Physical-pixel layout `(x, y, width, height)` for the taskbar strip on the primary monitor.
#[cfg(target_os = "windows")]
fn taskbar_layout(app: &AppHandle) -> Option<(i32, i32, u32, u32)> {
    let mon = app.primary_monitor().ok().flatten()?;
    let scale = mon.scale_factor();
    let full_pos = mon.position();
    let full = mon.size();
    let work = mon.work_area();
    let full_x = full_pos.x;
    let full_y = full_pos.y;
    let full_right = full_x + full.width as i32;
    let full_bottom = full_y + full.height as i32;
    let work_x = work.position.x;
    let work_y = work.position.y;
    let work_right = work_x + work.size.width as i32;
    let work_bottom = work_y + work.size.height as i32;

    // Locate the taskbar strip by subtracting the work area from the full monitor bounds.
    let (tb_x, tb_y, tb_w, tb_h) = if work_bottom < full_bottom {
        (full_x, work_bottom, full.width as i32, full_bottom - work_bottom)
    } else if work_y > full_y {
        (full_x, full_y, full.width as i32, work_y - full_y)
    } else if work_x > full_x {
        (full_x, full_y, work_x - full_x, full.height as i32)
    } else if work_right < full_right {
        (work_right, full_y, full_right - work_right, full.height as i32)
    } else {
        // Auto-hidden taskbar: fall back to a standard bottom strip.
        let h = ((48.0 * scale).round() as i32).max(24);
        (full_x, full_bottom - h, full.width as i32, h)
    };
    if tb_w <= 0 || tb_h <= 0 {
        return None;
    }

    // The strip sits right of the centered/left app icons and left of the tray clock.
    let tray_reserve = (230.0 * scale).round() as i32;
    let min_w = (220.0 * scale).round() as i32;
    let max_w = (640.0 * scale).round() as i32;
    let tray_left = tb_x + tb_w - tray_reserve;
    let mut x = tb_x + ((tb_w as f64) * 0.58).round() as i32;
    let mut right = tray_left;
    if right - x < min_w {
        // Narrow taskbar / scaled screen: use the free stretch left of the tray instead.
        x = tb_x + ((tb_w as f64) * 0.26).round() as i32;
        right = (tb_x + tb_w).min(tray_left + min_w);
        if right - x < min_w {
            x = tb_x;
            right = tb_x + tb_w;
        }
    }
    let w = (right - x).clamp(min_w.min(tb_w), max_w.max(1)) as u32;
    let w = w.min(tb_w as u32);
    let x = if x + w as i32 > tb_x + tb_w { tb_x + tb_w - w as i32 } else { x };
    Some((x, tb_y, w, tb_h as u32))
}

#[cfg(not(target_os = "windows"))]
fn taskbar_layout(_app: &AppHandle) -> Option<(i32, i32, u32, u32)> {
    None
}

fn apply_layout(win: &tauri::WebviewWindow, app: &AppHandle) {
    if let Some((x, y, w, h)) = taskbar_layout(app) {
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
        let _ = win.set_size(tauri::PhysicalSize::new(w, h));
    }
}

fn create_window(app: &AppHandle, visible: bool) -> CmdResult<tauri::WebviewWindow> {
    let (w, h) = taskbar_layout(app)
        .map(|(_, _, w, h)| (w as f64, h as f64))
        .unwrap_or((DEFAULT_W, DEFAULT_H));
    let scale = app.primary_monitor().ok().flatten().map(|m| m.scale_factor()).unwrap_or(1.0);
    let win = WebviewWindowBuilder::new(app, TL_LABEL, WebviewUrl::App("taskbar.html".into()))
        .title("琥珀任务栏歌词")
        .inner_size(w / scale, h / scale)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focusable(false)
        .visible(visible)
        .focused(false)
        .build()
        .map_err(|e| format!("无法创建任务栏歌词窗口：{e}"))?;
    apply_layout(&win, app);
    let _ = win.set_ignore_cursor_events(true);
    let _ = win.set_focusable(false);
    Ok(win)
}

/// Called once from the app setup hook: builds the hidden strip so toggling it later is instant.
pub fn precreate(app: &AppHandle) {
    if !cfg!(target_os = "windows") {
        return;
    }
    if app.get_webview_window(TL_LABEL).is_some() {
        return;
    }
    if let Err(e) = create_window(app, false) {
        eprintln!("[amber] taskbar lyrics precreate: {e}");
    }
}

fn show_internal(app: &AppHandle) -> CmdResult<()> {
    if !cfg!(target_os = "windows") {
        return Err("任务栏歌词目前仅支持 Windows".into());
    }
    if let Some(win) = app.get_webview_window(TL_LABEL) {
        apply_layout(&win, app);
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.show();
        let _ = app.emit("tb_lyrics:opened", ());
        return Ok(());
    }
    let handle = app.clone();
    app.run_on_main_thread(move || match create_window(&handle, true) {
        Ok(_) => {
            let _ = handle.emit("tb_lyrics:opened", ());
        }
        Err(e) => {
            eprintln!("[amber] taskbar lyrics window: {e}");
            let _ = handle.emit("tb_lyrics:error", e);
        }
    })
    .map_err(|e| e.to_string())
}

fn hide_internal(app: &AppHandle) -> CmdResult<()> {
    if let Some(win) = app.get_webview_window(TL_LABEL) {
        let _ = win.hide();
    }
    let _ = app.emit("tb_lyrics:closed", ());
    Ok(())
}

#[tauri::command]
pub async fn taskbar_lyrics_show(app: AppHandle) -> CmdResult<()> {
    show_internal(&app)
}

#[tauri::command]
pub async fn taskbar_lyrics_hide(app: AppHandle) -> CmdResult<()> {
    hide_internal(&app)
}

#[tauri::command]
pub async fn taskbar_lyrics_toggle(app: AppHandle) -> CmdResult<bool> {
    if taskbar_lyrics_status(app.clone()) {
        hide_internal(&app)?;
        Ok(false)
    } else {
        show_internal(&app)?;
        Ok(true)
    }
}

#[tauri::command]
pub fn taskbar_lyrics_status(app: AppHandle) -> bool {
    app.get_webview_window(TL_LABEL)
        .map(|w| w.is_visible().unwrap_or(false))
        .unwrap_or(false)
}

#[tauri::command]
pub fn taskbar_lyrics_supported() -> bool {
    cfg!(target_os = "windows")
}
