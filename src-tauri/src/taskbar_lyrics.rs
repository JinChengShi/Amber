//! Windows taskbar lyrics strip (KuGou-style).
//!
//! A small transparent, always-on-top strip placed over the Windows taskbar, just left of the
//! tray area. The main window pushes lyric state through the `taskbar:state` event; `taskbar.js`
//! renders one karaoke line plus the Amber badge. Hovering the strip swaps the lyric for
//! playback controls (prev / play-pause / next / like / open), left-clicking opens the main
//! window, and right-clicking pops up a native menu. The window never activates (it is created
//! with `focusable(false)`), so clicking it does not steal focus from the foreground app.
//!
//! The window width follows the rendered lyric text (`taskbar_lyrics_set_width`) so the
//! transparent strip stays close to the tray instead of covering the taskbar app icons.
//! On non-Windows platforms the feature is reported as unsupported.

use std::sync::atomic::{AtomicU32, Ordering};

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::CmdResult;

pub const TL_LABEL: &str = "taskbar-lyrics";
const DEFAULT_W: f64 = 320.0;
const MIN_W: f64 = 200.0;
const MAX_W: f64 = 640.0;
/// Width of the last rendered strip in logical pixels (f32 bits); 0 means "not measured yet".
static LAST_W: AtomicU32 = AtomicU32::new(0);

fn e2s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Physical-pixel taskbar rect `(x, y, w, h)` plus the monitor scale factor.
#[cfg(target_os = "windows")]
fn taskbar_rect(app: &AppHandle) -> Option<(i32, i32, i32, i32, f64)> {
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
    Some((tb_x, tb_y, tb_w, tb_h, scale))
}

#[cfg(not(target_os = "windows"))]
fn taskbar_rect(_app: &AppHandle) -> Option<(i32, i32, i32, i32, f64)> {
    None
}

/// Left edge (physical px) of the Windows notification area (clock + tray icons), so the strip
/// can sit right next to it instead of covering tray icons on machines with many of them.
#[cfg(target_os = "windows")]
fn tray_left_physical() -> Option<i32> {
    use std::ffi::c_void;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        fn FindWindowExW(
            parent: *mut c_void,
            after: *mut c_void,
            class: *const u16,
            title: *const u16,
        ) -> *mut c_void;
        fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let tray_class = wide("Shell_TrayWnd");
    let notify_class = wide("TrayNotifyWnd");
    unsafe {
        let tray = FindWindowW(tray_class.as_ptr(), std::ptr::null());
        if tray.is_null() {
            return None;
        }
        let notify = FindWindowExW(tray, std::ptr::null_mut(), notify_class.as_ptr(), std::ptr::null());
        if notify.is_null() {
            return None;
        }
        let mut r = Rect { left: 0, top: 0, right: 0, bottom: 0 };
        if GetWindowRect(notify, &mut r) == 0 || r.left <= 0 {
            return None;
        }
        Some(r.left)
    }
}

#[cfg(not(target_os = "windows"))]
fn tray_left_physical() -> Option<i32> {
    None
}

/// Places the strip right before the tray area, width driven by the lyric text width.
fn layout_for(app: &AppHandle, logical_w: f64) -> Option<(i32, i32, u32, u32)> {
    let (tb_x, tb_y, tb_w, tb_h, scale) = taskbar_rect(app)?;
    let tray = (230.0 * scale).round() as i32;
    let min_w = (MIN_W * scale).round() as i32;
    let max_w = (MAX_W * scale).round() as i32;
    // Right edge: just left of the notification area (measured when possible, else estimated).
    let tray_edge = tray_left_physical()
        .map(|l| l - (10.0 * scale).round() as i32)
        .unwrap_or(tb_x + tb_w - tray);
    let right = tray_edge.clamp(tb_x + min_w.min(tb_w), tb_x + tb_w);
    let left_limit = tb_x + (90.0 * scale).round() as i32;
    let max_fit = (right - left_limit).max(min_w.min(tb_w));
    let mut w = ((logical_w * scale).round() as i32).clamp(min_w, max_w).min(max_fit).min(tb_w);
    if w < 1 {
        w = tb_w;
    }
    let mut x = right - w;
    if x < tb_x {
        x = tb_x;
    }
    if x + w > tb_x + tb_w {
        x = tb_x + tb_w - w;
    }
    Some((x, tb_y, w as u32, tb_h as u32))
}

fn current_logical_width() -> f64 {
    let bits = LAST_W.load(Ordering::Relaxed);
    if bits == 0 {
        DEFAULT_W
    } else {
        let v = f32::from_bits(bits) as f64;
        if v.is_finite() {
            v.clamp(MIN_W, MAX_W)
        } else {
            DEFAULT_W
        }
    }
}

fn apply_layout(win: &tauri::WebviewWindow, app: &AppHandle) {
    if let Some((x, y, w, h)) = layout_for(app, current_logical_width()) {
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
        let _ = win.set_size(tauri::PhysicalSize::new(w, h));
    }
}

fn create_window(app: &AppHandle, visible: bool) -> CmdResult<tauri::WebviewWindow> {
    let (w, h) = layout_for(app, current_logical_width())
        .map(|(_, _, w, h)| (w as f64, h as f64))
        .unwrap_or((DEFAULT_W, 40.0));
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
        // Non-activating window: clicking the strip must not steal focus from other apps.
        .focusable(false)
        .visible(visible)
        .focused(false)
        .build()
        .map_err(|e| format!("无法创建任务栏歌词窗口：{e}"))?;
    apply_layout(&win, app);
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
    .map_err(e2s)
}

fn hide_internal(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(TL_LABEL) {
        let _ = win.hide();
    }
    let _ = app.emit("tb_lyrics:closed", ());
}

/// Tray menu / shortcut entry: toggles the strip and lets the main window sync its setting.
pub fn toggle_from_shortcut(app: &AppHandle) {
    if is_window_open(app) {
        hide_internal(app);
    } else {
        let _ = show_internal(app);
    }
}

/// True when the strip window exists and is currently visible.
pub fn is_window_open(app: &AppHandle) -> bool {
    app.get_webview_window(TL_LABEL)
        .map(|w| w.is_visible().unwrap_or(false))
        .unwrap_or(false)
}

/// Hides the strip from the context menu (main window syncs the persisted switch on the event).
pub fn hide_from_menu(app: &AppHandle) {
    hide_internal(app);
}

/// Shows and focuses the main window (clicking the strip badge / menu entry).
fn open_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Windows 11/10 taskbar light theme flag (`SystemUsesLightTheme`), used to pick text colors.
#[cfg(target_os = "windows")]
fn system_uses_light_taskbar() -> bool {
    use std::ffi::c_void;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: *mut c_void,
            subkey: *const u16,
            value: *const u16,
            flags: u32,
            ty: *mut u32,
            data: *mut c_void,
            data_size: *mut u32,
        ) -> i32;
    }
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let hkey = 0x8000_0001usize as *mut c_void; // HKEY_CURRENT_USER
    let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = wide("SystemUsesLightTheme");
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let rc = unsafe {
        RegGetValueW(
            hkey,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    rc == 0 && data != 0
}

#[cfg(not(target_os = "windows"))]
fn system_uses_light_taskbar() -> bool {
    false
}

#[tauri::command]
pub async fn taskbar_lyrics_show(app: AppHandle) -> CmdResult<()> {
    show_internal(&app)
}

#[tauri::command]
pub async fn taskbar_lyrics_hide(app: AppHandle) -> CmdResult<()> {
    hide_internal(&app);
    Ok(())
}

#[tauri::command]
pub async fn taskbar_lyrics_toggle(app: AppHandle) -> CmdResult<bool> {
    if taskbar_lyrics_status(app.clone()) {
        hide_internal(&app);
        Ok(false)
    } else {
        show_internal(&app)?;
        Ok(true)
    }
}

#[tauri::command]
pub fn taskbar_lyrics_status(app: AppHandle) -> bool {
    is_window_open(&app)
}

#[tauri::command]
pub fn taskbar_lyrics_supported() -> bool {
    cfg!(target_os = "windows")
}

/// True when the Windows taskbar uses the light theme (strip colors follow it like KuGou does).
#[tauri::command]
pub fn taskbar_theme_light() -> bool {
    system_uses_light_taskbar()
}

/// Resizes the strip window to fit the rendered lyric text (keeps it anchored left of the tray).
#[tauri::command]
pub async fn taskbar_lyrics_set_width(app: AppHandle, width: f64) -> CmdResult<()> {
    let w = if width.is_finite() { width.clamp(MIN_W, MAX_W) } else { DEFAULT_W };
    LAST_W.store((w as f32).to_bits(), Ordering::Relaxed);
    if let Some(win) = app.get_webview_window(TL_LABEL) {
        apply_layout(&win, &app);
    }
    Ok(())
}

/// Strip interaction: open the main window (left click on the lyric / badge).
#[tauri::command]
pub async fn taskbar_lyrics_open_main(app: AppHandle) -> CmdResult<()> {
    open_main(&app);
    Ok(())
}

/// Strip interaction: like / unlike the current track (same path as the global shortcut).
#[tauri::command]
pub async fn taskbar_lyrics_like(app: AppHandle) -> CmdResult<()> {
    crate::shortcuts::handle_action(&app, "like");
    Ok(())
}

/// Right-click context menu on the strip (native Windows popup, KuGou-style entries).
#[tauri::command]
pub async fn taskbar_lyrics_menu(app: AppHandle) -> CmdResult<()> {
    if !cfg!(target_os = "windows") {
        return Err("任务栏歌词目前仅支持 Windows".into());
    }
    let Some(win) = app.get_webview_window(TL_LABEL) else {
        return Ok(());
    };
    let dly_label = if crate::dlyrics::is_open(&app) { "关闭桌面歌词" } else { "显示桌面歌词" };
    let dly = MenuItem::with_id(&app, "tb_menu_dlyrics", dly_label, true, None::<&str>).map_err(e2s)?;
    let close = MenuItem::with_id(&app, "tb_menu_close", "关闭任务栏歌词", true, None::<&str>).map_err(e2s)?;
    let open = MenuItem::with_id(&app, "tb_menu_open", "打开琥珀主界面", true, None::<&str>).map_err(e2s)?;
    let settings = MenuItem::with_id(&app, "tb_menu_settings", "任务栏歌词设置…", true, None::<&str>).map_err(e2s)?;
    let sep = PredefinedMenuItem::separator(&app).map_err(e2s)?;
    let menu = Menu::with_items(&app, &[&dly, &close, &sep, &open, &settings]).map_err(e2s)?;
    win.popup_menu(&menu).map_err(e2s)
}
