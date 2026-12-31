//! Windows taskbar lyrics strip (KuGou-style).
//!
//! A small transparent, always-on-top strip placed over the Windows taskbar, just left of the
//! centered taskbar app icons (like KuGou's taskbar lyric). The main window pushes lyric state
//! through the `taskbar:state` event; `taskbar.js` renders one karaoke line plus the Amber badge.
//! Hovering the strip swaps the lyric for playback controls (prev / play-pause / next / like /
//! open), left-clicking opens the main window, and right-clicking pops up a native menu. The
//! window never activates (it is created with `focusable(false)`), so clicking it does not steal
//! focus from the foreground app.
//!
//! The strip can be dragged along the taskbar to adjust its position; the horizontal offset is
//! persisted in the settings table (`taskbar_lyrics_dx`) and can be reset from the strip's
//! context menu. Its width follows the lyric text up to a fixed cap (long lines scroll in the
//! page), so it never covers the taskbar icons. On non-Windows platforms the feature is
//! reported as unsupported.

use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::Mutex;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::AppState;
use crate::CmdResult;

pub const TL_LABEL: &str = "taskbar-lyrics";
const SETTING_DX: &str = "taskbar_lyrics_dx";
const DEFAULT_W: f64 = 200.0;
/// Minimum width: wide enough for the 5 hover control buttons (prev / play / next / like / open).
const MIN_W: f64 = 172.0;
/// Maximum width (logical px): like KuGou's ~200 px strip, longer lyrics scroll instead of
/// stretching across the taskbar.
const MAX_W: f64 = 220.0;
/// Width of the last rendered strip in logical pixels (f32 bits); 0 means "not measured yet".
static LAST_W: AtomicU32 = AtomicU32::new(0);
/// Saved horizontal offset (logical px) relative to the default spot left of the taskbar icons.
static OFFSET_X: AtomicI32 = AtomicI32::new(0);
/// Last window rect applied by `apply_layout` (physical px), used to follow taskbar layout shifts.
static LAST_RECT: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);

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

/// Win32 helper shared by the tray / icon-group lookups.
#[cfg(target_os = "windows")]
mod win {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        pub fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        pub fn FindWindowExW(
            parent: *mut c_void,
            after: *mut c_void,
            class: *const u16,
            title: *const u16,
        ) -> *mut c_void;
        pub fn GetWindowRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        pub fn GetCursorPos(point: *mut Point) -> i32;
        pub fn GetAsyncKeyState(vk: i32) -> i16;
        fn SetWindowPos(
            hwnd: *mut c_void,
            after: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }

    const HWND_TOPMOST: *mut c_void = -1isize as *mut c_void;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_NOOWNERZORDER: u32 = 0x0200;

    /// Re-asserts topmost z-order above the Windows taskbar itself (both are topmost; the
    /// taskbar re-raises itself when its layout changes, which would hide the strip).
    pub fn raise_topmost(hwnd: *mut c_void) {
        if hwnd.is_null() {
            return;
        }
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Rect of the primary taskbar's child window with the given class name.
    pub fn tray_child_rect(class: &str) -> Option<Rect> {
        let tray_class = wide("Shell_TrayWnd");
        let child_class = wide(class);
        unsafe {
            let tray = FindWindowW(tray_class.as_ptr(), std::ptr::null());
            if tray.is_null() {
                return None;
            }
            let child = FindWindowExW(tray, std::ptr::null_mut(), child_class.as_ptr(), std::ptr::null());
            if child.is_null() {
                return None;
            }
            let mut r = Rect::default();
            if GetWindowRect(child, &mut r) == 0 {
                return None;
            }
            if r.right <= r.left || r.bottom <= r.top {
                return None;
            }
            Some(r)
        }
    }

    /// Left edge of the notification area (clock + tray icons).
    pub fn tray_left() -> Option<i32> {
        tray_child_rect("TrayNotifyWnd").map(|r| r.left)
    }

    /// Left edge of the taskbar app-icon group (the centered Start + pinned/running apps).
    /// Win11 wraps it in `ReBarWindow32`; older shells expose a `Start` button child.
    pub fn icons_left() -> Option<i32> {
        for class in ["ReBarWindow32", "Start"] {
            if let Some(r) = tray_child_rect(class) {
                return Some(r.left);
            }
        }
        None
    }

    pub fn cursor() -> Option<Point> {
        let mut p = Point::default();
        if unsafe { GetCursorPos(&mut p) } == 0 {
            None
        } else {
            Some(p)
        }
    }

    pub fn left_button_down() -> bool {
        unsafe { (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0 }
    }
}

/// Right edge (physical px) of the strip when it sits at its default spot: just left of the
/// taskbar app-icon group (KuGou position), falling back to left of the notification area on
/// left-aligned taskbars where there is not enough room before the icon group.
#[cfg(target_os = "windows")]
fn anchor_right_physical(tb_x: i32, tb_w: i32, scale: f64) -> i32 {
    let gap = (30.0 * scale).round() as i32;
    let min_w = (MIN_W * scale).round() as i32;
    if let Some(icons) = win::icons_left() {
        // Only use the icon-group anchor when the strip fits to its left (centered taskbar).
        if icons - tb_x >= min_w + gap + (8.0 * scale).round() as i32 {
            return icons - gap;
        }
    }
    if let Some(tray) = win::tray_left() {
        return tray - (10.0 * scale).round() as i32;
    }
    tb_x + tb_w - (230.0 * scale).round() as i32
}

#[cfg(not(target_os = "windows"))]
fn anchor_right_physical(_tb_x: i32, _tb_w: i32, _scale: f64) -> i32 {
    0
}

/// Layout in physical pixels: `(x, y, w, h, default_x, scale)`.
/// `logical_w` is the window width requested by the page; `offset_logical` shifts it along the
/// taskbar from the default anchor.
fn layout_for(app: &AppHandle, logical_w: f64, offset_logical: i32) -> Option<(i32, i32, i32, i32, i32, f64)> {
    let (tb_x, tb_y, tb_w, tb_h, scale) = taskbar_rect(app)?;
    let anchor = anchor_right_physical(tb_x, tb_w, scale);
    let min_w = (MIN_W * scale).round() as i32;
    let max_w = (MAX_W * scale).round() as i32;
    let margin = (4.0 * scale).round() as i32;
    let left_floor = tb_x + margin;
    // Never overflow the taskbar's left edge; cap the width so long lyrics scroll in place.
    let fit = (anchor - left_floor).max(min_w).min(max_w).min(tb_w);
    let mut w = ((logical_w * scale).round() as i32).clamp(min_w, max_w).min(fit);
    if w < 1 {
        w = tb_w;
    }
    let default_x = anchor - w;
    let offset = (offset_logical as f64 * scale).round() as i32;
    let right_limit = win_right_limit(tb_x, tb_w, scale);
    let min_x = left_floor;
    let max_x = (right_limit - w).max(min_x);
    let x = (default_x + offset).clamp(min_x, max_x);
    Some((x, tb_y, w, tb_h, default_x, scale))
}

/// Right-most x the strip may reach: left of the tray icons when known.
fn win_right_limit(tb_x: i32, tb_w: i32, #[allow(unused_variables)] scale: f64) -> i32 {
    #[cfg(target_os = "windows")]
    if let Some(tray) = win::tray_left() {
        return tray - (4.0 * scale).round() as i32;
    }
    tb_x + tb_w - (4.0 * scale).round() as i32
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

/// Applies the current layout to the window; returns the applied logical width.
fn apply_layout(win: &tauri::WebviewWindow, app: &AppHandle) -> Option<f64> {
    let offset = OFFSET_X.load(Ordering::Relaxed);
    let (x, y, w, h, _default_x, scale) = layout_for(app, current_logical_width(), offset)?;
    let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = win.set_size(tauri::PhysicalSize::new(w as u32, h as u32));
    *LAST_RECT.lock().unwrap() = Some((x, y, w, h));
    Some(w as f64 / scale)
}

/// Keeps the strip above the taskbar in z-order (the taskbar is topmost too and re-raises itself
/// when its icon area changes, which would otherwise bury the strip).
fn raise_window(win: &tauri::WebviewWindow) {
    #[cfg(target_os = "windows")]
    if let Ok(hwnd) = win.hwnd() {
        win::raise_topmost(hwnd.0 as *mut std::ffi::c_void);
    }
}

/// Loads the persisted drag offset (`taskbar_lyrics_dx`) from the settings table.
fn load_offset(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(db) = state.amber.db.lock() {
            if let Ok(Some(v)) = db.get_setting(SETTING_DX) {
                if let Ok(dx) = v.trim().parse::<i32>() {
                    OFFSET_X.store(dx.clamp(-4096, 4096), Ordering::Relaxed);
                }
            }
        }
    }
}

fn store_offset(state: &AppState, dx: i32) {
    OFFSET_X.store(dx, Ordering::Relaxed);
    if let Ok(db) = state.amber.db.lock() {
        let _ = db.set_setting(SETTING_DX, &dx.to_string());
    }
}

fn create_window(app: &AppHandle, visible: bool) -> CmdResult<tauri::WebviewWindow> {
    let (w, h) = layout_for(app, current_logical_width(), OFFSET_X.load(Ordering::Relaxed))
        .map(|(_, _, w, h, _, _)| (w as f64, h as f64))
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
    raise_window(&win);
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
    load_offset(app);
    if let Err(e) = create_window(app, false) {
        eprintln!("[amber] taskbar lyrics precreate: {e}");
    }
    start_watcher(app);
}

fn show_internal(app: &AppHandle) -> CmdResult<()> {
    if !cfg!(target_os = "windows") {
        return Err("任务栏歌词目前仅支持 Windows".into());
    }
    load_offset(app);
    if let Some(win) = app.get_webview_window(TL_LABEL) {
        apply_layout(&win, app);
        let _ = win.show();
        raise_window(&win);
        let _ = app.emit("tb_lyrics:opened", ());
        crate::schedule_tray_ui(app);
        return Ok(());
    }
    let handle = app.clone();
    app.run_on_main_thread(move || match create_window(&handle, true) {
        Ok(_) => {
            let _ = handle.emit("tb_lyrics:opened", ());
            crate::schedule_tray_ui(&handle);
        }
        Err(e) => {
            eprintln!("[amber] taskbar lyrics window: {e}");
            let _ = handle.emit("tb_lyrics:error", e);
            crate::schedule_tray_ui(&handle);
        }
    })
    .map_err(e2s)
}

fn hide_internal(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(TL_LABEL) {
        let _ = win.hide();
    }
    let _ = app.emit("tb_lyrics:closed", ());
    // Keep the tray entry ("任务栏歌词" / "关闭任务栏歌词") in sync with the strip right away, no
    // matter whether it was toggled from the tray, the settings switch or the strip's menu.
    crate::schedule_tray_ui(app);
}

/// Background watcher: keeps the visible strip above the Windows taskbar and follows taskbar
/// icon-group shifts (centered group moves when icons are added / removed or search expands).
fn start_watcher(app: &AppHandle) {
    if !cfg!(target_os = "windows") {
        return;
    }
    let handle = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(900));
        let Some(win) = handle.get_webview_window(TL_LABEL) else { continue };
        if !win.is_visible().unwrap_or(false) {
            continue;
        }
        raise_window(&win);
        #[cfg(target_os = "windows")]
        {
            if DRAG.lock().unwrap().is_some() {
                continue;
            }
            let offset = OFFSET_X.load(Ordering::Relaxed);
            if let Some((x, y, w, h, _default_x, _scale)) = layout_for(&handle, current_logical_width(), offset) {
                let cur = *LAST_RECT.lock().unwrap();
                if cur != Some((x, y, w, h)) {
                    let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
                    let _ = win.set_size(tauri::PhysicalSize::new(w as u32, h as u32));
                    *LAST_RECT.lock().unwrap() = Some((x, y, w, h));
                }
            }
        }
    });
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

/// Resets the dragged position back to the default spot (strip context menu).
pub fn reset_from_menu(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        store_offset(&state, 0);
    } else {
        OFFSET_X.store(0, Ordering::Relaxed);
    }
    if let Some(win) = app.get_webview_window(TL_LABEL) {
        apply_layout(&win, app);
    }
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

/// Resizes the strip window to fit the rendered lyric text (clamped to the cap and to the free
/// taskbar space) and returns the applied logical width so the page knows whether to scroll.
#[tauri::command]
pub async fn taskbar_lyrics_set_width(app: AppHandle, width: f64) -> CmdResult<f64> {
    let w = if width.is_finite() { width.clamp(MIN_W, MAX_W) } else { DEFAULT_W };
    LAST_W.store((w as f32).to_bits(), Ordering::Relaxed);
    if let Some(win) = app.get_webview_window(TL_LABEL) {
        if let Some(applied) = apply_layout(&win, &app) {
            return Ok(applied);
        }
    }
    Ok(w)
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

// ---------------------------------------------------------------------------- dragging

#[cfg(target_os = "windows")]
#[derive(Clone, Copy)]
struct DragState {
    start_cursor_x: i32,
    start_win_x: i32,
    win_y: i32,
    last_x: i32,
    default_x: i32,
    min_x: i32,
    max_x: i32,
    scale: f64,
}

#[cfg(target_os = "windows")]
static DRAG: Mutex<Option<DragState>> = Mutex::new(None);

/// Starts a horizontal drag of the strip along the taskbar (pointerdown after the drag
/// threshold is crossed). Uses the OS cursor position so it stays accurate while the window moves.
#[tauri::command]
pub async fn taskbar_lyrics_drag_start(app: AppHandle) -> CmdResult<()> {
    #[cfg(target_os = "windows")]
    {
        let win = app.get_webview_window(TL_LABEL).ok_or("任务栏歌词窗口不存在")?;
        let pos = win.outer_position().map_err(e2s)?;
        let size = win.outer_size().map_err(e2s)?;
        let cursor = win::cursor().ok_or("无法读取鼠标位置")?;
        let (tb_x, _tb_y, tb_w, _tb_h, scale) = taskbar_rect(&app).ok_or("无法获取任务栏位置")?;
        let margin = (4.0 * scale).round() as i32;
        let right_limit = win_right_limit(tb_x, tb_w, scale);
        let min_x = tb_x + margin;
        let max_x = (right_limit - size.width as i32).max(min_x);
        let w_logical = size.width as f64 / scale;
        let default_x = layout_for(&app, w_logical, 0).map(|l| l.4).unwrap_or(pos.x);
        *DRAG.lock().unwrap() = Some(DragState {
            start_cursor_x: cursor.x,
            start_win_x: pos.x,
            win_y: pos.y,
            last_x: pos.x,
            default_x,
            min_x,
            max_x,
            scale,
        });
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        Err("任务栏歌词目前仅支持 Windows".into())
    }
}

/// Moves the strip following the cursor; when the primary button was released, ends the drag.
/// Returns `true` while still dragging.
#[tauri::command]
pub async fn taskbar_lyrics_drag_tick(app: AppHandle, state: State<'_, AppState>) -> CmdResult<bool> {
    #[cfg(target_os = "windows")]
    {
        let Some(d) = *DRAG.lock().unwrap() else { return Ok(false) };
        let Some(cursor) = win::cursor() else { return Ok(true) };
        let x = (d.start_win_x + (cursor.x - d.start_cursor_x)).clamp(d.min_x, d.max_x);
        if let Some(win) = app.get_webview_window(TL_LABEL) {
            let _ = win.set_position(tauri::PhysicalPosition::new(x, d.win_y));
        }
        if let Some(slot) = DRAG.lock().unwrap().as_mut() {
            slot.last_x = x;
        }
        if let Some(rect) = LAST_RECT.lock().unwrap().as_mut() {
            rect.0 = x;
        }
        if !win::left_button_down() {
            finalize_drag(&app, &state);
            return Ok(false);
        }
        Ok(true)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, state);
        Ok(false)
    }
}

/// Ends the drag (pointerup / pointercancel) and persists the resulting offset.
#[tauri::command]
pub async fn taskbar_lyrics_drag_end(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    #[cfg(target_os = "windows")]
    {
        finalize_drag(&app, &state);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, state);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn finalize_drag(_app: &AppHandle, state: &AppState) {
    let Some(d) = DRAG.lock().unwrap().take() else { return };
    if d.scale <= 0.0 {
        return;
    }
    let dx = (((d.last_x - d.default_x) as f64) / d.scale).round() as i32;
    store_offset(state, dx.clamp(-4096, 4096));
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
    let reset = MenuItem::with_id(&app, "tb_menu_reset_pos", "重置歌词位置", true, None::<&str>).map_err(e2s)?;
    let open = MenuItem::with_id(&app, "tb_menu_open", "打开琥珀主界面", true, None::<&str>).map_err(e2s)?;
    let settings = MenuItem::with_id(&app, "tb_menu_settings", "任务栏歌词设置…", true, None::<&str>).map_err(e2s)?;
    let sep = PredefinedMenuItem::separator(&app).map_err(e2s)?;
    let menu = Menu::with_items(&app, &[&dly, &close, &reset, &sep, &open, &settings]).map_err(e2s)?;
    win.popup_menu(&menu).map_err(e2s)
}
