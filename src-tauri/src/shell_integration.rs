//! OS shell integration: registers Amber as an "Open with" handler (per-user Windows registry,
//! no admin rights, never changes the user's current default player) and picks audio files out
//! of the process command line when the system launches Amber to open a file.

use std::path::{Path, PathBuf};

use serde::Serialize;

use amber_core::{scanner, unlock};

/// Bump when the registered ProgID / extension list / commands change so an existing
/// registration gets refreshed on the next launch.
const ASSOC_REV: &str = "2";

#[cfg(target_os = "windows")]
const PROG_ID: &str = "Amber.AudioFile";
#[cfg(target_os = "windows")]
const APP_NAME: &str = "琥珀 Amber";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssocStatus {
    /// Whether this OS lets Amber register itself as an "Open with" handler at runtime.
    pub supported: bool,
    /// The current executable is registered as an "Open with" handler.
    pub registered: bool,
    /// Current executable path.
    pub exe: String,
    /// Executable path stored in the registry, if any.
    pub registered_exe: Option<String>,
    /// Extensions Amber registers for (with leading dot).
    pub extensions: Vec<String>,
}

pub fn current_exe_string() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Plain audio formats plus encrypted containers Amber can decode (used for "Open with").
fn all_extensions() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = scanner::PLAYABLE_EXTENSIONS.to_vec();
    for ext in unlock::ENCRYPTED_EXTENSIONS {
        if !out.contains(ext) {
            out.push(ext);
        }
    }
    out
}

fn is_openable_audio(path: &Path) -> bool {
    scanner::is_playable_format(path) || unlock::is_encrypted_path(path)
}

fn extensions_with_dot() -> Vec<String> {
    all_extensions().iter().map(|e| format!(".{e}")).collect()
}

/// Normalizes a path coming from the OS command line (mixed or duplicate slashes such as
/// `E://Music//a.flac`, trailing separators, relative paths) so it compares and stores
/// identically to the paths written by the library scanner.
pub fn normalize_open_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"');
    let p = PathBuf::from(trimmed);
    let p = if p.is_absolute() {
        p
    } else {
        match std::env::current_dir() {
            Ok(c) => c.join(p),
            Err(_) => p,
        }
    };
    p.components().collect()
}

/// Picks audio files out of a process command line: skips flags and anything that is not an
/// existing playable audio file. Relative paths resolve against the current directory.
pub fn audio_files_from_args(args: impl IntoIterator<Item = String>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for raw in args {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('-') {
            continue;
        }
        let p = normalize_open_path(trimmed);
        if p.is_file() && is_openable_audio(&p) && !out.iter().any(|x| x == &p) {
            out.push(p);
        }
    }
    out
}

/// Entry point used by the single-instance plugin when Amber is launched a second time while
/// already running (e.g. double-clicking another audio file): focus the window and hand the
/// files to the running instance's UI.
pub fn handle_second_instance(app: &tauri::AppHandle, argv: &[String]) {
    use tauri::{Emitter, Manager};

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        #[cfg(target_os = "windows")]
        if let Ok(hwnd) = win.hwnd() {
            unsafe {
                force_foreground(hwnd.0);
            }
        }
        let _ = win.set_focus();
    }
    let files = audio_files_from_args(argv.iter().cloned());
    if !files.is_empty() {
        let paths: Vec<String> = files.iter().map(|p| p.to_string_lossy().to_string()).collect();
        let _ = app.emit("app:open-files", paths);
    }
}

/// Brings an existing window to the front. Explorer launched the second instance with foreground
/// rights, but by the time the first instance receives the hand-off Windows has usually locked
/// foreground changes, so `SetForegroundWindow` alone silently fails and the user sees the new
/// process exit with no window appearing. Temporarily joining the foreground thread's input queue
/// and toggling topmost works around that lock.
#[cfg(target_os = "windows")]
unsafe fn force_foreground(hwnd: *mut std::ffi::c_void) {
    #[link(name = "user32")]
    extern "system" {
        fn IsIconic(hwnd: *mut std::ffi::c_void) -> i32;
        fn ShowWindow(hwnd: *mut std::ffi::c_void, cmd: i32) -> i32;
        fn GetForegroundWindow() -> *mut std::ffi::c_void;
        fn GetWindowThreadProcessId(hwnd: *mut std::ffi::c_void, pid: *mut u32) -> u32;
        fn GetCurrentThreadId() -> u32;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
        fn BringWindowToTop(hwnd: *mut std::ffi::c_void) -> i32;
        fn SetForegroundWindow(hwnd: *mut std::ffi::c_void) -> i32;
        fn SetWindowPos(
            hwnd: *mut std::ffi::c_void,
            after: *mut std::ffi::c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn SwitchToThisWindow(hwnd: *mut std::ffi::c_void, alt_tab: i32);
    }

    const SW_RESTORE: i32 = 9;
    const SW_SHOW: i32 = 5;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    let topmost = -1isize as *mut std::ffi::c_void; // HWND_TOPMOST
    let not_topmost = -2isize as *mut std::ffi::c_void; // HWND_NOTOPMOST

    if IsIconic(hwnd) != 0 {
        ShowWindow(hwnd, SW_RESTORE);
    } else {
        ShowWindow(hwnd, SW_SHOW);
    }

    let fg = GetForegroundWindow();
    let fg_thread = if fg.is_null() {
        0
    } else {
        GetWindowThreadProcessId(fg, std::ptr::null_mut())
    };
    let cur_thread = GetCurrentThreadId();
    let attached = fg_thread != 0
        && fg_thread != cur_thread
        && AttachThreadInput(cur_thread, fg_thread, 1) != 0;

    SetWindowPos(hwnd, topmost, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
    SetWindowPos(hwnd, not_topmost, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
    BringWindowToTop(hwnd);
    SetForegroundWindow(hwnd);
    SwitchToThisWindow(hwnd, 1);

    if attached {
        AttachThreadInput(cur_thread, fg_thread, 0);
    }
}

// ---------------------------------------------------------------------------- Windows registry

#[cfg(target_os = "windows")]
fn exe_name_of(exe: &str) -> String {
    Path::new(exe)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("amber.exe")
        .to_string()
}

#[cfg(target_os = "windows")]
pub fn status() -> AssocStatus {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let exe = current_exe_string();
    let name = exe_name_of(&exe);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let registered_exe = hkcu
        .open_subkey(format!(r"Software\Classes\Applications\{name}"))
        .ok()
        .and_then(|k| k.get_value::<String, _>("AmberExePath").ok());
    let registered = registered_exe
        .as_deref()
        .map(|r| r.eq_ignore_ascii_case(&exe))
        .unwrap_or(false);
    AssocStatus {
        supported: true,
        registered,
        exe,
        registered_exe,
        extensions: extensions_with_dot(),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn status() -> AssocStatus {
    AssocStatus {
        supported: false,
        registered: false,
        exe: current_exe_string(),
        registered_exe: None,
        extensions: extensions_with_dot(),
    }
}

#[cfg(target_os = "windows")]
fn notify_shell() {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(
            w_event_id: i32,
            u_flags: u32,
            dw_item1: *const std::ffi::c_void,
            dw_item2: *const std::ffi::c_void,
        );
    }
    // SHCNE_ASSOCCHANGED = 0x08000000, SHCNF_IDLIST = 0
    unsafe {
        SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null());
    }
}

#[cfg(target_os = "windows")]
fn is_current_registered() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let exe = current_exe_string();
    let name = exe_name_of(&exe);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(k) = hkcu.open_subkey(format!(r"Software\Classes\Applications\{name}")) else {
        return false;
    };
    let path_ok = k
        .get_value::<String, _>("AmberExePath")
        .map(|v| v.eq_ignore_ascii_case(&exe))
        .unwrap_or(false);
    let rev_ok = k
        .get_value::<String, _>("AmberAssocRevision")
        .map(|v| v == ASSOC_REV)
        .unwrap_or(false);
    path_ok && rev_ok
}

#[cfg(target_os = "windows")]
fn write_registry() -> std::io::Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let exe = current_exe_string();
    let name = exe_name_of(&exe);
    let open_cmd = format!("\"{exe}\" \"%1\"");
    let icon = format!("\"{exe}\",0");
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    // 1) HKCU\Software\Classes\Applications\<exe>: lets Explorer list Amber under "Open with".
    let (app, _) = hkcu.create_subkey(format!(r"Software\Classes\Applications\{name}"))?;
    app.set_value("FriendlyAppName", &APP_NAME)?;
    app.set_value("DefaultIcon", &icon)?;
    app.set_value("AmberExePath", &exe)?;
    app.set_value("AmberAssocRevision", &ASSOC_REV)?;
    let (cmd, _) = app.create_subkey(r"shell\open\command")?;
    cmd.set_value("", &open_cmd)?;
    let (types, _) = app.create_subkey("SupportedTypes")?;
    for ext in all_extensions() {
        types.set_value(format!(".{ext}"), &"")?;
    }

    // 2) ProgID + per-extension OpenWithProgids: adds Amber to each audio file's "Open with"
    //    list without touching the user's existing default handler.
    let (prog, _) = hkcu.create_subkey(format!(r"Software\Classes\{PROG_ID}"))?;
    prog.set_value("", &"琥珀音频文件")?;
    prog.set_value("DefaultIcon", &icon)?;
    let (pcmd, _) = prog.create_subkey(r"shell\open\command")?;
    pcmd.set_value("", &open_cmd)?;
    for ext in all_extensions() {
        let (k, _) = hkcu.create_subkey(format!(r"Software\Classes\.{ext}\OpenWithProgids"))?;
        k.set_value(PROG_ID, &"")?;
    }

    // 3) Capabilities + RegisteredApplications: Amber shows up in Settings → Default apps so
    //    the user can choose it as the default player there.
    let (cap, _) = hkcu.create_subkey(r"Software\Amber\Capabilities")?;
    cap.set_value("ApplicationName", &APP_NAME)?;
    cap.set_value("ApplicationDescription", &"本地音乐播放器 琥珀 Amber")?;
    cap.set_value("ApplicationIcon", &icon)?;
    let (fa, _) = cap.create_subkey("FileAssociations")?;
    for ext in all_extensions() {
        fa.set_value(format!(".{ext}"), &PROG_ID)?;
    }
    let (reg_apps, _) = hkcu.create_subkey(r"Software\RegisteredApplications")?;
    reg_apps.set_value("Amber", &r"Software\Amber\Capabilities")?;
    Ok(())
}

/// Registers Amber in the current user's "Open with" menu. Skips work when the running
/// executable is already registered (unless `force`). Returns the resulting status.
#[cfg(target_os = "windows")]
pub fn register(force: bool) -> Result<AssocStatus, String> {
    if !force && is_current_registered() {
        return Ok(status());
    }
    write_registry().map_err(|e| format!("注册“打开方式”失败：{e}"))?;
    notify_shell();
    Ok(status())
}

#[cfg(not(target_os = "windows"))]
pub fn register(_force: bool) -> Result<AssocStatus, String> {
    Ok(status())
}

/// Removes the per-user "Open with" registration for the current executable name and ProgID.
#[cfg(target_os = "windows")]
pub fn unregister() -> AssocStatus {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS};
    use winreg::RegKey;

    let exe = current_exe_string();
    let name = exe_name_of(&exe);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\Applications\{name}"));
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID}"));
    for ext in all_extensions() {
        if let Ok(k) =
            hkcu.open_subkey_with_flags(format!(r"Software\Classes\.{ext}\OpenWithProgids"), KEY_ALL_ACCESS)
        {
            let _ = k.delete_value(PROG_ID);
        }
    }
    let _ = hkcu.delete_subkey_all(r"Software\Amber\Capabilities");
    let _ = hkcu.delete_subkey(r"Software\Amber");
    if let Ok(k) = hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_ALL_ACCESS) {
        let _ = k.delete_value("Amber");
    }
    notify_shell();
    status()
}

#[cfg(not(target_os = "windows"))]
pub fn unregister() -> AssocStatus {
    status()
}

/// Opens the OS "Default apps" settings so the user can promote Amber to the default player.
pub fn open_default_apps_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:defaultapps?registeredAppUser=Amber")
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("无法打开系统默认应用设置：{e}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("当前系统请在系统设置中调整默认应用".into())
    }
}
