//! Tauri shell: owns the Amber core, exposes commands and forwards engine events to the UI.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use amber_core::audio_export::{self, AudioExportPlan, AudioExportReport, AudioExportRequest, ExportPreset, ExportProgress, FfmpegInfo, ItemOutcome};
use amber_core::effects::{self, EffectInfo, SoundEffect};
use amber_core::doctor;
use amber_core::eq::{self, EqConfig, EqPreset};
use amber_core::models::*;
use amber_core::scanner::{self};
use amber_core::tag_edit::{self, TagReadResult, TagWriteItem, TagWriteResult};
use amber_core::vis::VisFrame;
use amber_core::{covers, lyrics, Amber, EngineEvent, EventCallback};
use serde::Serialize;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, State};

mod dlyrics;
mod licensing;
mod taskbar_lyrics;
mod shell_integration;
mod shortcuts;

/// Audio-only FFmpeg 7.1 (see `vendor/ffmpeg/README.md`), embedded so transcoding export
/// works out of the box without a separate installation. Each macOS slice embeds the
/// binary for its own architecture, so the universal app carries one matching copy per slice.
#[cfg(target_os = "windows")]
const BUNDLED_FFMPEG: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/vendor/ffmpeg/ffmpeg.exe"));
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const BUNDLED_FFMPEG: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/vendor/ffmpeg/macos/arm64/ffmpeg"));
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const BUNDLED_FFMPEG: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/vendor/ffmpeg/macos/x86_64/ffmpeg"));

/// Tauri only sets the small window icon (title bar). The taskbar button and Alt+Tab use the
/// big icon, so load the embedded icon resource at the system big-icon size and set it via
/// `WM_SETICON`; otherwise Windows falls back to its generic application icon.
#[cfg(target_os = "windows")]
fn apply_taskbar_icon(window: &tauri::WebviewWindow) -> Result<(), String> {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn LoadImageW(hinst: *mut c_void, name: *const u16, ty: u32, cx: i32, cy: i32, flags: u32) -> *mut c_void;
        fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    const WM_SETICON: u32 = 0x0080;
    const ICON_BIG: usize = 1;
    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTCOLOR: u32 = 0;
    const APP_ICON_RESOURCE_ID: usize = 32512; // tauri-build embeds icons/icon.ico at this id
    const SM_CXICON: i32 = 11;
    const SM_CYICON: i32 = 12;

    let hwnd = window.hwnd().map_err(|e| e.to_string())?.0;
    let (mut cx, mut cy) = unsafe { (GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON)) };
    if cx <= 0 || cy <= 0 {
        cx = 32;
        cy = 32;
    }
    let hmod = unsafe { GetModuleHandleW(std::ptr::null()) };
    let icon = unsafe {
        LoadImageW(hmod, APP_ICON_RESOURCE_ID as *const u16, IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
    };
    if icon.is_null() {
        return Err("无法加载应用图标资源".into());
    }
    // The window keeps using this HICON until it is destroyed; the handle is intentionally not freed.
    unsafe {
        SendMessageW(hwnd, WM_SETICON, ICON_BIG, icon as isize);
    }
    Ok(())
}

pub struct ExportJobSlot {
    req: AudioExportRequest,
    plan: AudioExportPlan,
    outcomes: Vec<Option<ItemOutcome>>,
    cancel: Arc<AtomicBool>,
    running: bool,
    report: Option<AudioExportReport>,
}

pub struct AppState {
    pub amber: Arc<Amber>,
    pub scanning: Arc<AtomicBool>,
    pub export_jobs: Arc<Mutex<HashMap<String, ExportJobSlot>>>,
    /// Audio files passed on the command line at launch ("Open with" / double-click) that the
    /// frontend has not consumed yet.
    pub pending_open: Arc<Mutex<Vec<String>>>,
    /// Saved main-window geometry while compact (mini) mode is active.
    pub compact: Arc<Mutex<Option<CompactSaved>>>,
    /// Tray menu items whose labels follow the live player state.
    pub tray_play: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    pub tray_compact: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    pub tray_dlyrics: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    pub tray_taskbar: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    /// Set when the user picked "quit" from the tray menu so close-to-tray lets the exit through.
    pub quitting: Arc<AtomicBool>,
    /// Previewed library-doctor repair plans waiting for confirmation (plan id → payload).
    pub doctor_plans: Arc<Mutex<HashMap<String, doctor::PendingRepair>>>,
}

#[derive(Clone, Copy)]
pub struct CompactSaved {
    pos: Option<(i32, i32)>,
    size: Option<(u32, u32)>,
    maximized: bool,
}

const COMPACT_WIDTH: f64 = 380.0;
const COMPACT_BAR_HEIGHT: f64 = 76.0;
const COMPACT_QUEUE_HEIGHT: f64 = 552.0;

type CmdResult<T> = Result<T, String>;

fn e2s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Whether a Pro feature is usable on this machine right now (activated or inside the 7-day
/// trial). Used where a free user should degrade gracefully instead of getting an error
/// (online lookups fall back to local/cached data).
fn pro_feature_allowed(state: &AppState, feature: amber_core::license::Feature) -> bool {
    let db = state.amber.db.lock().unwrap();
    amber_core::license::feature_allowed(&db, &licensing::machine_code(), feature)
}

/// Blocks a Pro-only command with the standard message (expired trial / not activated).
fn require_pro(state: &AppState, feature: amber_core::license::Feature) -> Result<(), String> {
    let db = state.amber.db.lock().unwrap();
    amber_core::license::require(&db, &licensing::machine_code(), feature)
}

fn normalize_folder(path: &str) -> PathBuf {
    let trimmed = path.trim().trim_matches('"');
    let p = PathBuf::from(trimmed);
    let canon = p.canonicalize().unwrap_or(p);
    // `canonicalize` on Windows returns verbatim paths like `\\?\E:\Music`; strip the
    // prefix so folder pickers show and store ordinary, human-readable paths.
    let s = canon.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        canon
    }
}

// ---------------------------------------------------------------------------- library commands

#[tauri::command]
async fn library_stats(state: State<'_, AppState>) -> CmdResult<LibraryStats> {
    let db = state.amber.db.lock().unwrap();
    db.library_stats().map_err(e2s)
}

#[tauri::command]
async fn list_scan_roots(state: State<'_, AppState>) -> CmdResult<Vec<ScanRoot>> {
    let db = state.amber.db.lock().unwrap();
    db.list_scan_roots().map_err(e2s)
}

#[tauri::command]
async fn add_scan_root(state: State<'_, AppState>, path: String) -> CmdResult<Vec<ScanRoot>> {
    let folder = normalize_folder(&path);
    if !folder.is_dir() {
        return Err(format!("不是有效的文件夹：{}", folder.display()));
    }
    let path_str = folder.to_string_lossy().to_string();
    let db = state.amber.db.lock().unwrap();
    db.add_scan_root(&path_str).map_err(e2s)?;
    db.list_scan_roots().map_err(e2s)
}

#[tauri::command]
async fn remove_scan_root(state: State<'_, AppState>, path: String) -> CmdResult<Vec<ScanRoot>> {
    let db = state.amber.db.lock().unwrap();
    db.remove_scan_root(&path).map_err(e2s)?;
    db.list_scan_roots().map_err(e2s)
}

#[tauri::command]
async fn scan_library(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let roots = {
        let db = state.amber.db.lock().unwrap();
        db.enabled_roots().map_err(e2s)?
    };
    if roots.is_empty() {
        return Err("还没有添加音乐文件夹".into());
    }
    if state.scanning.swap(true, Ordering::SeqCst) {
        return Err("正在扫描曲库，请稍候".into());
    }
    let amber = state.amber.clone();
    let scanning = state.scanning.clone();
    let app_handle = app.clone();
    std::thread::Builder::new()
        .name("amber-scan".into())
        .spawn(move || {
            let scan_started = std::time::Instant::now();
            startup_log(&format!("scan: begin ({} roots)", roots.len()));
            // catch_unwind so a panic inside the scan can't leave the UI overlay spinning
            // forever with the `scanning` flag stuck at true.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // Tolerate a poisoned mutex: a panic from an unrelated earlier command
                // must not permanently brick the whole library.
                let db = amber.db.lock().unwrap_or_else(|e| e.into_inner());
                let cancel = AtomicBool::new(false);
                scanner::scan_library(
                    &db,
                    &roots,
                    &|p| {
                        let _ = app_handle.emit("scan:progress", &p);
                    },
                    &cancel,
                )
            }));
            match result {
                Ok(Ok(p)) => {
                    startup_log(&format!(
                        "scan: ok in {} ms (phase={}, found={}, added={}, updated={})",
                        scan_started.elapsed().as_millis(),
                        p.phase,
                        p.total_found,
                        p.added,
                        p.updated
                    ));
                    if p.phase == "done" {
                        let _ = app_handle.emit("library:changed", ());
                    }
                }
                Ok(Err(e)) => {
                    startup_log(&format!("scan: error after {} ms: {e}", scan_started.elapsed().as_millis()));
                    let p = ScanProgress {
                        phase: "error".into(),
                        message: Some(format!("扫描失败：{e}")),
                        ..Default::default()
                    };
                    let _ = app_handle.emit("scan:progress", &p);
                }
                Err(panic) => {
                    let detail = panic
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| panic.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "未知 panic".into());
                    startup_log(&format!(
                        "scan: PANICKED after {} ms: {detail}",
                        scan_started.elapsed().as_millis()
                    ));
                    let p = ScanProgress {
                        phase: "error".into(),
                        message: Some(format!("扫描内部错误（已记录日志）：{detail}")),
                        ..Default::default()
                    };
                    let _ = app_handle.emit("scan:progress", &p);
                }
            }
            scanning.store(false, Ordering::SeqCst);
            startup_log("scan: finished");
        })
        .map_err(e2s)?;
    Ok(())
}

#[tauri::command]
async fn list_tracks(state: State<'_, AppState>, q: Option<TrackQuery>) -> CmdResult<Vec<Track>> {
    let db = state.amber.db.lock().unwrap();
    db.list_tracks(&q.unwrap_or_default()).map_err(e2s)
}

#[tauri::command]
async fn count_tracks(state: State<'_, AppState>, q: Option<TrackQuery>) -> CmdResult<i64> {
    let db = state.amber.db.lock().unwrap();
    db.count_tracks(&q.unwrap_or_default()).map_err(e2s)
}

#[tauri::command]
async fn get_track(state: State<'_, AppState>, id: i64) -> CmdResult<Option<Track>> {
    let db = state.amber.db.lock().unwrap();
    db.track_by_id(id).map_err(e2s)
}

#[tauri::command]
async fn list_albums(state: State<'_, AppState>) -> CmdResult<Vec<AlbumSummary>> {
    let db = state.amber.db.lock().unwrap();
    db.list_albums().map_err(e2s)
}

#[tauri::command]
async fn list_artists(state: State<'_, AppState>) -> CmdResult<Vec<ArtistSummary>> {
    let db = state.amber.db.lock().unwrap();
    db.list_artists().map_err(e2s)
}

#[tauri::command]
async fn list_genres(state: State<'_, AppState>) -> CmdResult<Vec<(String, i64)>> {
    let db = state.amber.db.lock().unwrap();
    db.list_genres().map_err(e2s)
}

/// Tracks of an album, matched by album title (see `Db::list_albums` for the grouping rule).
#[tauri::command]
async fn album_tracks(state: State<'_, AppState>, album: String) -> CmdResult<Vec<Track>> {
    let db = state.amber.db.lock().unwrap();
    let q = TrackQuery {
        album: Some(album),
        sort: Some("album".into()),
        ..Default::default()
    };
    db.list_tracks(&q).map_err(e2s)
}

#[tauri::command]
async fn artist_tracks(state: State<'_, AppState>, artist: String, sort: Option<String>) -> CmdResult<Vec<Track>> {
    let db = state.amber.db.lock().unwrap();
    let q = TrackQuery {
        artist: Some(artist),
        sort: sort.or_else(|| Some("album".into())),
        ..Default::default()
    };
    db.list_tracks(&q).map_err(e2s)
}

#[tauri::command]
async fn search_library(state: State<'_, AppState>, q: String, limit: Option<i64>) -> CmdResult<SearchResults> {
    let db = state.amber.db.lock().unwrap();
    db.search(&q, limit.unwrap_or(50)).map_err(e2s)
}

#[tauri::command]
async fn cover_data(state: State<'_, AppState>, key: String) -> CmdResult<Option<String>> {
    let db = state.amber.db.lock().unwrap();
    Ok(covers::cover_data_url(&db.covers_dir, &key))
}

/// Directory holding cached cover / artist images, with a trailing separator. The UI turns
/// `<dir><key>.img` into an `asset://` URL so images load straight from disk (no IPC / base64).
#[tauri::command]
async fn covers_dir(state: State<'_, AppState>) -> CmdResult<String> {
    let db = state.amber.db.lock().unwrap();
    let dir = db.covers_dir.to_string_lossy();
    let sep = std::path::MAIN_SEPARATOR;
    if dir.ends_with(['/', '\\']) {
        Ok(dir.to_string())
    } else {
        Ok(format!("{dir}{sep}"))
    }
}

#[tauri::command]
async fn list_artist_images(state: State<'_, AppState>) -> CmdResult<HashMap<String, String>> {
    let db = state.amber.db.lock().unwrap();
    db.all_artist_images().map_err(e2s)
}

#[tauri::command]
async fn get_artist_image(
    state: State<'_, AppState>,
    artist: String,
    allow_online: Option<bool>,
    force_refresh: Option<bool>,
) -> CmdResult<ArtistImage> {
    // Network lookup is blocking; keep it off the async runtime's worker threads.
    let amber = state.amber.clone();
    // 在线搜索歌手图片是专业版功能；免费版仍会返回已缓存到本机的照片。
    let allow_online = allow_online.unwrap_or(true) && pro_feature_allowed(&state, amber_core::license::Feature::OnlineImages);
    let force_refresh = force_refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        Amber::resolve_artist_image(&amber.db, &artist, allow_online, force_refresh).map_err(e2s)
    })
    .await
    .map_err(|e| format!("歌手照片查找任务异常：{e}"))?
}

// ---------------------------------------------------------------------------- favorites / history

#[tauri::command]
async fn toggle_favorite(state: State<'_, AppState>, track_id: i64) -> CmdResult<bool> {
    let db = state.amber.db.lock().unwrap();
    db.toggle_favorite(track_id).map_err(e2s)
}

#[tauri::command]
async fn list_liked(state: State<'_, AppState>) -> CmdResult<Vec<Track>> {
    let db = state.amber.db.lock().unwrap();
    db.list_liked().map_err(e2s)
}

#[tauri::command]
async fn list_recent(state: State<'_, AppState>, limit: Option<i64>) -> CmdResult<Vec<Track>> {
    let db = state.amber.db.lock().unwrap();
    db.list_recent(limit.unwrap_or(80)).map_err(e2s)
}

#[tauri::command]
async fn list_top(state: State<'_, AppState>, limit: Option<i64>) -> CmdResult<Vec<Track>> {
    let db = state.amber.db.lock().unwrap();
    db.list_top(limit.unwrap_or(80)).map_err(e2s)
}

// ---------------------------------------------------------------------------- playlists

#[tauri::command]
async fn list_playlists(state: State<'_, AppState>) -> CmdResult<Vec<PlaylistSummary>> {
    let db = state.amber.db.lock().unwrap();
    db.list_playlists().map_err(e2s)
}

#[tauri::command]
async fn create_playlist(state: State<'_, AppState>, name: String) -> CmdResult<i64> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("歌单名不能为空".into());
    }
    let db = state.amber.db.lock().unwrap();
    db.create_playlist(&name).map_err(e2s)
}

#[tauri::command]
async fn rename_playlist(state: State<'_, AppState>, id: i64, name: String) -> CmdResult<()> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("歌单名不能为空".into());
    }
    let db = state.amber.db.lock().unwrap();
    db.rename_playlist(id, &name).map_err(e2s)
}

#[tauri::command]
async fn delete_playlist(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    let db = state.amber.db.lock().unwrap();
    db.delete_playlist(id).map_err(e2s)
}

#[tauri::command]
async fn playlist_detail(state: State<'_, AppState>, id: i64) -> CmdResult<Option<PlaylistDetail>> {
    let db = state.amber.db.lock().unwrap();
    db.playlist_detail(id).map_err(e2s)
}

#[tauri::command]
async fn add_to_playlist(state: State<'_, AppState>, playlist_id: i64, track_ids: Vec<i64>) -> CmdResult<usize> {
    let db = state.amber.db.lock().unwrap();
    db.add_to_playlist(playlist_id, &track_ids).map_err(e2s)
}

#[tauri::command]
async fn remove_from_playlist(state: State<'_, AppState>, playlist_id: i64, track_id: i64) -> CmdResult<usize> {
    let db = state.amber.db.lock().unwrap();
    db.remove_from_playlist(playlist_id, track_id).map_err(e2s)
}

#[tauri::command]
async fn remove_tracks_from_playlist(state: State<'_, AppState>, playlist_id: i64, track_ids: Vec<i64>) -> CmdResult<usize> {
    let db = state.amber.db.lock().unwrap();
    db.remove_tracks_from_playlist(playlist_id, &track_ids).map_err(e2s)
}

#[tauri::command]
async fn reorder_playlist(state: State<'_, AppState>, playlist_id: i64, ordered_track_ids: Vec<i64>) -> CmdResult<()> {
    let db = state.amber.db.lock().unwrap();
    db.reorder_playlist(playlist_id, &ordered_track_ids).map_err(e2s)
}

// ---------------------------------------------------------------------------- playlist export / import

#[tauri::command]
async fn export_playlist(
    state: State<'_, AppState>,
    req: amber_core::playlist_io::ExportRequest,
) -> CmdResult<amber_core::playlist_io::ExportResult> {
    require_pro(&state, amber_core::license::Feature::PlaylistIo)?;
    let db = state.amber.db.lock().unwrap();
    amber_core::playlist_io::export_playlist(&db, &req).map_err(e2s)
}

#[tauri::command]
async fn export_all_playlists(
    state: State<'_, AppState>,
    req: amber_core::playlist_io::ExportAllRequest,
) -> CmdResult<amber_core::playlist_io::ExportAllResult> {
    require_pro(&state, amber_core::license::Feature::PlaylistIo)?;
    let db = state.amber.db.lock().unwrap();
    amber_core::playlist_io::export_all_playlists(&db, &req).map_err(e2s)
}

#[tauri::command]
async fn preview_playlist_import(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> CmdResult<Vec<amber_core::playlist_io::ImportFilePreview>> {
    require_pro(&state, amber_core::license::Feature::PlaylistIo)?;
    let db = state.amber.db.lock().unwrap();
    Ok(amber_core::playlist_io::preview_import(&db, &paths))
}

#[tauri::command]
async fn import_playlist_files(
    state: State<'_, AppState>,
    req: amber_core::playlist_io::ImportRequest,
) -> CmdResult<Vec<amber_core::playlist_io::ImportOutcome>> {
    require_pro(&state, amber_core::license::Feature::PlaylistIo)?;
    let db = state.amber.db.lock().unwrap();
    Ok(amber_core::playlist_io::import_files(&db, &req))
}

#[tauri::command]
async fn relink_playlist_preview(
    state: State<'_, AppState>,
    playlist_id: i64,
    root_dir: String,
) -> CmdResult<amber_core::playlist_io::RelinkPreview> {
    let db = state.amber.db.lock().unwrap();
    amber_core::playlist_io::relink_preview(&db, playlist_id, &root_dir).map_err(e2s)
}

#[tauri::command]
async fn relink_playlist_apply(
    state: State<'_, AppState>,
    playlist_id: i64,
    assignments: Vec<amber_core::playlist_io::RelinkAssignment>,
) -> CmdResult<amber_core::playlist_io::RelinkApplyResult> {
    let db = state.amber.db.lock().unwrap();
    amber_core::playlist_io::relink_apply(&db, playlist_id, &assignments).map_err(e2s)
}

#[tauri::command]
async fn remove_pending_item(state: State<'_, AppState>, pending_id: i64) -> CmdResult<()> {
    let db = state.amber.db.lock().unwrap();
    db.remove_pending_item(pending_id).map_err(e2s)?;
    Ok(())
}

/// Opens a file's folder (selecting it) or opens a folder in the system file manager.
// ---------------------------------------------------------------------------- tag editor (MusicTag)

/// Expands picked files/folders into a de-duplicated list of editable audio files.
#[tauri::command]
async fn tag_collect_paths(paths: Vec<String>) -> CmdResult<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || tag_edit::collect_audio_files(&paths))
        .await
        .map_err(|e| format!("收集文件任务异常：{e}"))
}

/// Reads editable tags for the given files; failures are reported per file instead of aborting.
#[tauri::command]
async fn tag_read_files(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<Vec<TagReadResult>> {
    let amber = state.amber.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::with_capacity(paths.len());
        for p in paths {
            let path = std::path::PathBuf::from(&p);
            match tag_edit::read_file(&path) {
                Ok(info) => {
                    let in_library = {
                        let db = amber.db.lock().unwrap();
                        db.track_id_by_path(&p).ok().flatten().is_some()
                    };
                    out.push(TagReadResult { path: p, ok: true, error: None, info: Some(info), in_library });
                }
                Err(e) => out.push(TagReadResult {
                    path: p,
                    ok: false,
                    error: Some(e),
                    info: None,
                    in_library: false,
                }),
            }
        }
        out
    })
    .await
    .map_err(|e| format!("读取标签任务异常：{e}"))
}

/// Writes tag fields (and optional cover change) into each file and refreshes library rows.
/// Every file is written independently; one failure does not stop the rest.
#[tauri::command]
async fn tag_write_files(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<TagWriteItem>,
) -> CmdResult<Vec<TagWriteResult>> {
    {
        let db = state.amber.db.lock().unwrap();
        amber_core::license::require(&db, &licensing::machine_code(), amber_core::license::Feature::TagWrite)?;
    }
    let amber = state.amber.clone();
    let (out, library_touched) = tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::with_capacity(items.len());
        let mut library_touched = false;
        for item in items {
            let path = std::path::PathBuf::from(&item.path);
            match tag_edit::write_file(&path, &item.fields, item.cover.as_ref()) {
                Ok(info) => {
                    let updated = {
                        let db = amber.db.lock().unwrap();
                        match tag_edit::sync_library_track(&db, &path) {
                            Ok(v) => v,
                            Err(e) => {
                                // The file itself was written; only the index refresh failed.
                                let _ = e;
                                false
                            }
                        }
                    };
                    library_touched |= updated;
                    out.push(TagWriteResult {
                        path: item.path,
                        ok: true,
                        error: None,
                        info: Some(info),
                        library_updated: updated,
                    });
                }
                Err(e) => out.push(TagWriteResult {
                    path: item.path,
                    ok: false,
                    error: Some(e),
                    info: None,
                    library_updated: false,
                }),
            }
        }
        (out, library_touched)
    })
    .await
    .map_err(|e| format!("写入标签任务异常：{e}"))?;
    if library_touched {
        let _ = app.emit("library:changed", ());
    }
    Ok(out)
}

/// First embedded cover of a file as a data URL (for the tag editor cover preview).
#[tauri::command]
async fn tag_cover_data(path: String) -> CmdResult<Option<String>> {
    let p = std::path::PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || tag_edit::embedded_cover_data_url(&p))
        .await
        .map_err(|e| format!("读取封面任务异常：{e}"))
}

/// Reads a local image selected as the new cover into a data URL for preview.
#[tauri::command]
async fn tag_read_image(path: String) -> CmdResult<String> {
    let p = std::path::PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || tag_edit::image_data_url(&p))
        .await
        .map_err(|e| format!("读取图片任务异常：{e}"))?
}

// ---------------------------------------------------------------------------- system tray (tray icon)

const TRAY_ID: &str = "amber-tray";
/// Kugou-style default: closing the window keeps Amber running in the notification area.
const CLOSE_TO_TRAY_DEFAULT: bool = true;

fn tray_icon() -> Option<Image<'static>> {
    Image::from_bytes(include_bytes!("../icons/32x32.png")).ok()
}

/// Brings the main window back from the tray (or from a minimized state) and gives it focus.
fn tray_show_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn tray_tooltip(snap: &PlayerSnapshot) -> String {
    let mut tip = match &snap.current {
        Some(t) if snap.status == "paused" => format!("琥珀音乐（已暂停）- {} - {}", t.title, t.artist),
        Some(t) => format!("琥珀音乐 - {} - {}", t.title, t.artist),
        None => "琥珀音乐 · 本地音乐播放器".to_string(),
    };
    // Windows truncates tray tooltips after 127 UTF-16 units; keep some margin.
    const MAX_CHARS: usize = 110;
    if tip.chars().count() > MAX_CHARS {
        tip = tip.chars().take(MAX_CHARS - 1).collect::<String>() + "…";
    }
    tip
}

/// Refreshes the tray tooltip and dynamic menu labels ("播放/暂停", "精简模式/退出精简模式").
fn update_tray_ui(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let snap = state.amber.engine.snapshot();
    if let Some(item) = state.tray_play.lock().unwrap().as_ref() {
        let _ = item.set_text(if snap.status == "playing" { "暂停" } else { "播放" });
        let _ = item.set_enabled(snap.current.is_some() || snap.queue_len > 0);
    }
    let compact = state.compact.lock().unwrap().is_some();
    if let Some(item) = state.tray_compact.lock().unwrap().as_ref() {
        let _ = item.set_text(if compact { "退出精简模式" } else { "精简模式" });
    }
    if let Some(item) = state.tray_dlyrics.lock().unwrap().as_ref() {
        let _ = item.set_text(if dlyrics::is_open(app) { "关闭桌面歌词" } else { "桌面歌词" });
    }
    if let Some(item) = state.tray_taskbar.lock().unwrap().as_ref() {
        let _ = item.set_text(if taskbar_lyrics::is_window_open(app) { "关闭任务栏歌词" } else { "任务栏歌词" });
    }
    let _ = tray.set_tooltip(Some(tray_tooltip(&snap)));
}

/// Engine events fire on the playback thread; hop to the main thread before touching the tray.
/// Also called from the taskbar-lyrics module whenever the strip is shown or hidden so the tray
/// entry text never disagrees with the actual window state.
pub(crate) fn schedule_tray_ui(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || update_tray_ui(&handle));
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "tray_show", "显示主窗口", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let play = MenuItem::with_id(app, "tray_play", "播放", false, None::<&str>)?;
    let prev = MenuItem::with_id(app, "tray_prev", "上一首", true, None::<&str>)?;
    let next = MenuItem::with_id(app, "tray_next", "下一首", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let compact = MenuItem::with_id(app, "tray_compact", "精简模式", true, None::<&str>)?;
    let dlyrics_item = MenuItem::with_id(app, "tray_dlyrics", "桌面歌词", true, None::<&str>)?;
    let taskbar_item = MenuItem::with_id(app, "tray_taskbar_lyrics", "任务栏歌词", true, None::<&str>)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "tray_quit", "退出琥珀", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&show, &sep1, &play, &prev, &next, &sep2, &compact, &dlyrics_item, &taskbar_item, &sep3, &quit],
    )?;
    if let Some(state) = app.try_state::<AppState>() {
        *state.tray_play.lock().unwrap() = Some(play.clone());
        *state.tray_compact.lock().unwrap() = Some(compact.clone());
        *state.tray_dlyrics.lock().unwrap() = Some(dlyrics_item.clone());
        *state.tray_taskbar.lock().unwrap() = Some(taskbar_item.clone());
    }
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("琥珀音乐 · 本地音乐播放器")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray_show" => tray_show_window(app),
            "tray_play" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.amber.engine.toggle();
                }
            }
            "tray_prev" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.amber.engine.prev();
                }
            }
            "tray_next" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.amber.engine.next();
                }
            }
            "tray_compact" => {
                // The frontend owns compact-mode layout; tell it to enter or leave compact mode.
                tray_show_window(app);
                let in_compact = app
                    .try_state::<AppState>()
                    .map(|s| s.compact.lock().unwrap().is_some())
                    .unwrap_or(false);
                let _ = app.emit("tray:action", if in_compact { "compact-exit" } else { "compact-enter" });
            }
            "tray_dlyrics" => {
                dlyrics::toggle_from_shortcut(app);
            }
            "tray_taskbar_lyrics" => {
                taskbar_lyrics::toggle_from_shortcut(app);
            }
            // Native context menu popped up by right-clicking the taskbar lyric strip.
            "tb_menu_dlyrics" => {
                dlyrics::toggle_from_shortcut(app);
            }
            "tb_menu_close" => {
                taskbar_lyrics::hide_from_menu(app);
            }
            "tb_menu_reset_pos" => {
                taskbar_lyrics::reset_from_menu(app);
            }
            "tb_menu_open" => {
                tray_show_window(app);
            }
            "tb_menu_settings" => {
                tray_show_window(app);
                let _ = app.emit("tb_lyrics:navigate", "settings");
            }
            "tray_quit" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.quitting.store(true, Ordering::SeqCst);
                    state.amber.engine.stop();
                }
                let _ = app.remove_tray_by_id(TRAY_ID);
                app.exit(0);
            }
            _ => {}
        })
        // Left click restores the player; right click opens the menu.
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
            | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => {
                tray_show_window(tray.app_handle())
            }
            _ => {}
        });
    if let Some(icon) = tray_icon() {
        builder = builder.icon(icon);
    }
    builder.build(app)?;
    Ok(())
}

// ---------------------------------------------------------------------------- compact (mini) window

/// Controls the frameless compact player window. `mode` is one of:
/// `enter` (save geometry + shrink to the floating bar), `queue` / `bar` (switch between the
/// expanded queue panel and the bar), `drag` (let the user drag the frameless window), `exit`
/// (restore decorations, geometry and maximized state).
#[tauri::command]
async fn compact_window(app: AppHandle, state: State<'_, AppState>, mode: String) -> CmdResult<()> {
    let win = app.get_webview_window("main").ok_or("找不到主窗口")?;
    match mode.as_str() {
        "enter" => {
            let already = state.compact.lock().unwrap().is_some();
            if !already {
                let maximized = win.is_maximized().unwrap_or(false);
                if maximized {
                    let _ = win.unmaximize();
                    std::thread::sleep(std::time::Duration::from_millis(90));
                }
                let pos = win.outer_position().ok().map(|p| (p.x, p.y));
                // `set_size` resizes the client (inner) area once decorations are back, so save the
                // inner size here; restoring it reproduces the exact pre-compact client area.
                let size = win.inner_size().ok().map(|s| (s.width, s.height));
                *state.compact.lock().unwrap() = Some(CompactSaved { pos, size, maximized });
                let _ = win.set_min_size(Some(LogicalSize::new(300.0, 56.0)));
                let _ = win.set_resizable(false);
                let _ = win.set_decorations(false);
                let _ = win.set_shadow(true);
                let _ = win.set_always_on_top(true);
                win.set_size(LogicalSize::new(COMPACT_WIDTH, COMPACT_BAR_HEIGHT))
                    .map_err(e2s)?;
            }
            let _ = win.set_focus();
        }
        "queue" => {
            if state.compact.lock().unwrap().is_some() {
                win.set_size(LogicalSize::new(COMPACT_WIDTH, COMPACT_QUEUE_HEIGHT))
                    .map_err(e2s)?;
            }
        }
        "bar" => {
            if state.compact.lock().unwrap().is_some() {
                win.set_size(LogicalSize::new(COMPACT_WIDTH, COMPACT_BAR_HEIGHT))
                    .map_err(e2s)?;
            }
        }
        "drag" => {
            let _ = win.start_dragging();
        }
        "exit" => {
            let saved = state.compact.lock().unwrap().take();
            // The main window is frameless (custom in-app title bar), so decorations stay off.
            let _ = win.set_always_on_top(false);
            let _ = win.set_shadow(true);
            let _ = win.set_min_size(Some(LogicalSize::new(1024.0, 680.0)));
            let _ = win.set_resizable(true);
            if let Some(s) = saved {
                if let Some((w, h)) = s.size {
                    let _ = win.set_size(PhysicalSize::new(w, h));
                }
                if let Some((x, y)) = s.pos {
                    let _ = win.set_position(PhysicalPosition::new(x, y));
                }
                if s.maximized {
                    let _ = win.maximize();
                }
            }
            let _ = win.set_focus();
        }
        other => return Err(format!("未知的窗口模式：{other}")),
    }
    // Menu label "精简模式 / 退出精简模式" and the tray tooltip follow the mode.
    schedule_tray_ui(&app);
    Ok(())
}

/// Controls the frameless main window from the custom title bar.
#[tauri::command]
async fn window_control(app: AppHandle, action: String) -> CmdResult<()> {
    let win = app.get_webview_window("main").ok_or("找不到主窗口")?;
    match action.as_str() {
        "minimize" => win.minimize().map_err(e2s)?,
        "toggle_maximize" => {
            if win.is_maximized().unwrap_or(false) {
                win.unmaximize().map_err(e2s)?;
            } else {
                win.maximize().map_err(e2s)?;
            }
        }
        "close" => win.close().map_err(e2s)?,
        "drag" => win.start_dragging().map_err(e2s)?,
        other => return Err(format!("未知的窗口操作：{other}")),
    }
    Ok(())
}

#[tauri::command]
fn window_maximized(app: AppHandle) -> CmdResult<bool> {
    let win = app.get_webview_window("main").ok_or("找不到主窗口")?;
    Ok(win.is_maximized().unwrap_or(false))
}

#[tauri::command]
async fn reveal_path(path: String) -> CmdResult<()> {
    let p = std::path::Path::new(path.trim());
    if p.is_dir() {
        return open_folder_path(p).map_err(|e| format!("无法打开文件夹：{e}"));
    }
    if !p.exists() {
        return Err("文件已不存在，可能被移动或删除了".into());
    }
    reveal_path_impl(p).map_err(|e| format!("无法打开文件所在目录：{e}"))
}

#[cfg(target_os = "windows")]
fn open_folder_path(path: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new("explorer.exe").arg(path).spawn().map(|_| ())
}

#[cfg(target_os = "macos")]
fn open_folder_path(path: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new("open").arg(path).spawn().map(|_| ())
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn open_folder_path(path: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new("xdg-open").arg(path).spawn().map(|_| ())
}

// ---------------------------------------------------------------------------- audio export

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ExportProgressEvent {
    job_id: String,
    #[serde(flatten)]
    progress: ExportProgress,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ExportDoneEvent {
    job_id: String,
    report: AudioExportReport,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ExportStartResult {
    job_id: String,
}

fn next_export_job_id() -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("exp-{}-{}", amber_core::db::now_ms(), SEQ.fetch_add(1, Ordering::Relaxed))
}

#[tauri::command]
async fn export_audio_preview(state: State<'_, AppState>, req: AudioExportRequest) -> CmdResult<amber_core::audio_export::AudioExportPreview> {
    let db = state.amber.db.lock().unwrap();
    let plan = audio_export::plan_audio_export(&db, &req).map_err(e2s)?;
    Ok(plan.preview())
}

#[tauri::command]
async fn export_audio_start(app: AppHandle, state: State<'_, AppState>, req: AudioExportRequest) -> CmdResult<ExportStartResult> {
    {
        let db = state.amber.db.lock().unwrap();
        amber_core::license::require(&db, &licensing::machine_code(), amber_core::license::Feature::AudioExport)?;
    }
    let plan = {
        let db = state.amber.db.lock().unwrap();
        audio_export::plan_audio_export(&db, &req).map_err(e2s)?
    };
    audio_export::validate_for_start(&plan, &req).map_err(e2s)?;
    audio_export::ensure_target_dir(&plan.target_dir).map_err(e2s)?;

    let job_id = next_export_job_id();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = state.export_jobs.lock().unwrap();
        if jobs.values().any(|j| j.running) {
            return Err("已有导出任务正在进行，请等待完成或取消。".into());
        }
        if jobs.len() > 12 {
            let mut finished: Vec<String> = jobs.iter().filter(|(_, j)| !j.running).map(|(k, _)| k.clone()).collect();
            finished.sort();
            let remove_n = jobs.len().saturating_sub(8).min(finished.len());
            for id in finished.into_iter().take(remove_n) {
                jobs.remove(&id);
            }
        }
        let mut outcomes: Vec<Option<ItemOutcome>> = vec![None; plan.entries.len()];
        for e in &plan.entries {
            if e.skip {
                outcomes[e.index] = Some(ItemOutcome::skipped(e, e.skip_reason.as_deref().unwrap_or("已跳过")));
            }
        }
        jobs.insert(
            job_id.clone(),
            ExportJobSlot { req: req.clone(), plan, outcomes, cancel: cancel.clone(), running: true, report: None },
        );
    }
    spawn_export_worker(app, state.amber.clone(), state.export_jobs.clone(), job_id.clone(), Vec::new());
    Ok(ExportStartResult { job_id })
}

#[tauri::command]
fn export_audio_cancel(state: State<'_, AppState>, job_id: String) -> CmdResult<()> {
    let jobs = state.export_jobs.lock().unwrap();
    let Some(job) = jobs.get(&job_id) else {
        return Err("导出任务不存在或已结束".into());
    };
    job.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn export_audio_retry(app: AppHandle, state: State<'_, AppState>, job_id: String) -> CmdResult<()> {
    let indices: Vec<usize> = {
        let mut jobs = state.export_jobs.lock().unwrap();
        let Some(job) = jobs.get_mut(&job_id) else {
            return Err("导出任务不存在".into());
        };
        if job.running {
            return Err("导出任务正在进行中".into());
        }
        let mut idx: Vec<usize> = job
            .outcomes
            .iter()
            .enumerate()
            .filter_map(|(i, o)| match o {
                Some(o) if o.status == "failed" || o.status == "cancelled" => Some(i),
                None => Some(i),
                _ => None,
            })
            .filter(|&i| job.plan.entries.get(i).map(|e| !e.skip).unwrap_or(false))
            .collect();
        if idx.is_empty() {
            return Err("没有需要重试的曲目".into());
        }
        for i in &idx {
            job.outcomes[*i] = None;
        }
        idx.sort_unstable();
        job.running = true;
        job.cancel = Arc::new(AtomicBool::new(false));
        job.report = None;
        idx
    };
    spawn_export_worker(app, state.amber.clone(), state.export_jobs.clone(), job_id, indices);
    Ok(())
}

fn spawn_export_worker(
    app: AppHandle,
    amber: Arc<Amber>,
    jobs: Arc<Mutex<HashMap<String, ExportJobSlot>>>,
    job_id: String,
    only: Vec<usize>,
) {
    let spawn_res = std::thread::Builder::new().name("amber-export".into()).spawn(move || {
        let (req, plan, cancel, indices) = {
            let guard = match jobs.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let Some(job) = guard.get(&job_id) else { return };
            let idx: Vec<usize> = if only.is_empty() {
                job.plan.entries.iter().filter(|e| !e.skip).map(|e| e.index).collect()
            } else {
                only.clone()
            };
            (job.req.clone(), job.plan.clone(), job.cancel.clone(), idx)
        };
        let covers_dir = {
            let db = match amber.db.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            db.covers_dir.clone()
        };
        let started = Instant::now();
        let app_cb = app.clone();
        let jid_cb = job_id.clone();
        let cb = move |p: ExportProgress| {
            let _ = app_cb.emit("export:progress", ExportProgressEvent { job_id: jid_cb.clone(), progress: p });
        };
        let results = audio_export::execute_entries(&plan, &req, &covers_dir, &indices, &cb, &cancel);
        {
            let mut guard = match jobs.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(job) = guard.get_mut(&job_id) {
                for o in &results {
                    if let Some(slot) = job.outcomes.get_mut(o.index) {
                        *slot = Some(o.clone());
                    }
                }
                for e in &plan.entries {
                    if job.outcomes[e.index].is_none() {
                        job.outcomes[e.index] = Some(if e.skip {
                            ItemOutcome::skipped(e, e.skip_reason.as_deref().unwrap_or("已跳过"))
                        } else {
                            ItemOutcome::cancelled(e)
                        });
                    }
                }
            }
        }
        let outcomes_all: Vec<ItemOutcome> = {
            let guard = match jobs.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            guard
                .get(&job_id)
                .map(|job| job.outcomes.iter().flatten().cloned().collect())
                .unwrap_or_default()
        };
        let lyrics_cache: HashMap<i64, String> = {
            let ok_ids: Vec<i64> = outcomes_all.iter().filter(|o| o.status == "ok").map(|o| o.track_id).collect();
            let mut m = HashMap::new();
            if let Ok(db) = amber.db.lock() {
                for &id in &ok_ids {
                    if let Ok(Some((_, payload, _))) = db.get_lyrics_cache(id) {
                        m.insert(id, payload);
                    }
                }
            }
            if req.sidecars.lrc {
                // Tracks that were never opened in the lyrics view have no cached lyrics yet.
                // Resolve them now (local first, then online when the user enabled it) so the
                // "歌词 .lrc" checkbox actually produces files for the selected songs.
                let pending: Vec<i64> = ok_ids.into_iter().filter(|id| !m.contains_key(id)).collect();
                if !pending.is_empty() {
                    let workers = 4usize.min(pending.len());
                    let queue = Mutex::new(pending.into_iter());
                    let fetched: Mutex<Vec<(i64, String)>> = Mutex::new(Vec::new());
                    std::thread::scope(|scope| {
                        for _ in 0..workers {
                            scope.spawn(|| loop {
                                let next = queue.lock().unwrap().next();
                                let Some(id) = next else { break };
                                if let Ok(doc) = Amber::resolve_lyrics(&amber.db, id, true, false) {
                                    if !doc.lines.is_empty() {
                                        if let Ok(payload) = serde_json::to_string(&doc) {
                                            fetched.lock().unwrap().push((id, payload));
                                        }
                                    }
                                }
                            });
                        }
                    });
                    for (id, payload) in fetched.into_inner().unwrap_or_default() {
                        m.insert(id, payload);
                    }
                }
            }
            m
        };
        let _ = app.emit(
            "export:progress",
            ExportProgressEvent {
                job_id: job_id.clone(),
                progress: ExportProgress {
                    phase: "sidecars".into(),
                    done: outcomes_all.len(),
                    total: plan.entries.len(),
                    bytes_done: 0,
                    bytes_total: 0,
                    ..Default::default()
                },
            },
        );
        let sidecars = audio_export::finalize_sidecars(&covers_dir, &plan, &req, &outcomes_all, &lyrics_cache);
        let elapsed = started.elapsed().as_millis() as u64;
        let report = audio_export::build_report(&job_id, &plan, &req, &outcomes_all, &sidecars, elapsed);
        {
            let mut guard = match jobs.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Some(job) = guard.get_mut(&job_id) {
                job.running = false;
                job.report = Some(report.clone());
            }
        }
        let _ = app.emit("export:done", ExportDoneEvent { job_id: job_id.clone(), report });
    });
    if let Err(e) = spawn_res {
        eprintln!("spawn export worker failed: {e}");
    }
}

#[tauri::command]
async fn export_list_disks() -> Vec<amber_core::audio_export::DiskInfo> {
    tauri::async_runtime::spawn_blocking(audio_export::list_disks).await.unwrap_or_default()
}

#[tauri::command]
async fn export_ffmpeg_info(custom: Option<String>) -> FfmpegInfo {
    tauri::async_runtime::spawn_blocking(move || audio_export::ffmpeg_probe(custom.as_deref())).await.unwrap_or(FfmpegInfo {
        found: false,
        path: None,
        version: String::new(),
        encoders: Vec::new(),
        bundled: false,
    })
}

#[tauri::command]
async fn export_presets(state: State<'_, AppState>) -> CmdResult<Vec<ExportPreset>> {
    let db = state.amber.db.lock().unwrap();
    Ok(audio_export::all_presets(&db))
}

#[tauri::command]
async fn export_save_preset(state: State<'_, AppState>, preset: ExportPreset) -> CmdResult<Vec<ExportPreset>> {
    let db = state.amber.db.lock().unwrap();
    audio_export::save_preset(&db, &preset).map_err(e2s)
}

#[tauri::command]
async fn export_delete_preset(state: State<'_, AppState>, id: String) -> CmdResult<Vec<ExportPreset>> {
    let db = state.amber.db.lock().unwrap();
    audio_export::delete_preset(&db, &id).map_err(e2s)
}

#[tauri::command]
fn export_suggest_dir() -> String {
    audio_export::suggest_export_dir()
}

// ---------------------------------------------------------------------------- shell integration

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenFilesResult {
    ids: Vec<i64>,
    skipped: usize,
    #[serde(default)]
    errors: Vec<String>,
}

#[tauri::command]
fn file_association_status() -> shell_integration::AssocStatus {
    shell_integration::status()
}

#[tauri::command]
fn register_file_associations() -> CmdResult<shell_integration::AssocStatus> {
    shell_integration::register(true)
}

#[tauri::command]
fn unregister_file_associations() -> shell_integration::AssocStatus {
    shell_integration::unregister()
}

#[tauri::command]
fn open_default_apps_settings() -> CmdResult<()> {
    shell_integration::open_default_apps_settings()
}

/// Files handed to Amber at launch (Explorer "Open with" / double-click). Consumed once by the UI.
#[tauri::command]
fn take_pending_open(state: State<'_, AppState>) -> Vec<String> {
    let mut queued = state.pending_open.lock().unwrap();
    std::mem::take(&mut *queued)
}

/// Indexes audio files handed over by the OS (if they are not in the library yet) and returns
/// their track ids so the UI can start playback right away.
#[tauri::command]
async fn open_audio_files(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<OpenFilesResult> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut skipped = 0usize;
    for raw in paths {
        let trimmed = raw.trim().trim_matches('"');
        if trimmed.is_empty() {
            continue;
        }
        let p = shell_integration::normalize_open_path(trimmed);
        if p.is_file() && (scanner::is_playable_format(&p) || amber_core::unlock::is_encrypted_path(&p)) {
            if !files.iter().any(|x| x == &p) {
                files.push(p);
            }
        } else {
            skipped += 1;
        }
    }
    let report = {
        let db = state.amber.db.lock().unwrap();
        scanner::import_files_report(&db, &files).map_err(e2s)?
    };
    skipped += files.len().saturating_sub(report.ids.len());
    Ok(OpenFilesResult { ids: report.ids, skipped, errors: report.errors })
}

// ---------------------------------------------------------------------------- player

/// Information about the decrypted-audio cache (encrypted containers are decoded on demand).
#[tauri::command]
async fn unlock_cache_info(state: State<'_, AppState>) -> CmdResult<amber_core::unlock::UnlockCacheInfo> {
    let data_dir = state.amber.db.lock().unwrap().data_dir.clone();
    Ok(amber_core::unlock::cache_info(&data_dir))
}

/// Removes cached plaintext copies and forgets stored cache paths so they are rebuilt on demand.
#[tauri::command]
async fn clear_unlock_cache(state: State<'_, AppState>) -> CmdResult<amber_core::unlock::UnlockCacheInfo> {
    let db = state.amber.db.lock().unwrap();
    amber_core::unlock::clear_cache(&db.data_dir)?;
    db.clear_play_paths().map_err(e2s)?;
    Ok(amber_core::unlock::cache_info(&db.data_dir))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UnlockStatus {
    cache: amber_core::unlock::UnlockCacheInfo,
    qqmusic: amber_core::unlock::qqmusic::QqMusicStatus,
    kugou_db: bool,
    kugou_db_path: Option<String>,
}

fn unlock_status_now(data_dir: &std::path::Path) -> UnlockStatus {
    let db_path = amber_core::unlock::kugou_db::default_db_path();
    UnlockStatus {
        cache: amber_core::unlock::cache_info(data_dir),
        qqmusic: amber_core::unlock::qqmusic::status(),
        kugou_db: db_path.is_some(),
        kugou_db_path: db_path.map(|p| p.to_string_lossy().to_string()),
    }
}

/// Status shown at the top of the "encrypted audio unlock / export" page.
#[tauri::command]
async fn unlock_status(state: State<'_, AppState>) -> CmdResult<UnlockStatus> {
    let data_dir = state.amber.db.lock().unwrap().data_dir.clone();
    Ok(unlock_status_now(&data_dir))
}

/// Sets (or clears, with an empty path) the Kugou database file used to decode KGG tracks. Needed
/// on systems without the Windows default location (macOS), where the path is picked in the UI.
#[tauri::command]
async fn set_kugou_db(state: State<'_, AppState>, path: Option<String>) -> CmdResult<UnlockStatus> {
    let db = state.amber.db.lock().unwrap();
    let raw = path.unwrap_or_default();
    let trimmed = raw.trim().trim_matches('"').to_string();
    if trimmed.is_empty() {
        amber_core::unlock::kugou_db::set_user_db_path(None);
        db.set_setting("kugou_db_path", "").map_err(e2s)?;
    } else {
        let p = PathBuf::from(&trimmed);
        if !p.is_file() {
            return Err(format!("找不到数据库文件：{trimmed}"));
        }
        amber_core::unlock::kugou_db::check_database_file(&p)?;
        amber_core::unlock::kugou_db::set_user_db_path(Some(p.clone()));
        db.set_setting("kugou_db_path", &p.to_string_lossy()).map_err(e2s)?;
    }
    Ok(unlock_status_now(&db.data_dir))
}

/// Expands files / folders into supported candidates and reports their container type and cache state.
#[tauri::command]
async fn unlock_collect(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<Vec<amber_core::unlock::tool::UnlockCandidate>> {
    let data_dir = state.amber.db.lock().unwrap().data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || amber_core::unlock::tool::collect_candidates(&paths, &data_dir))
        .await
        .map_err(e2s)
}

/// Unlocks one file into the output folder (plaintext in its real container, or MP3).
#[tauri::command]
async fn unlock_export(
    state: State<'_, AppState>,
    req: amber_core::unlock::tool::UnlockExportRequest,
) -> CmdResult<amber_core::unlock::tool::UnlockExportResult> {
    require_pro(&state, amber_core::license::Feature::UnlockExport)?;
    let data_dir = state.amber.db.lock().unwrap().data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || amber_core::unlock::tool::export_one(&data_dir, &req))
        .await
        .map_err(e2s)
}

/// Imports the given files into the library index (decoding into the plaintext cache as needed).
#[tauri::command]
async fn unlock_import(
    state: State<'_, AppState>,
    paths: Vec<String>,
    ekey: Option<String>,
) -> CmdResult<Vec<amber_core::unlock::tool::UnlockImportItem>> {
    let amber = state.amber.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = amber.db.lock().unwrap();
        amber_core::unlock::tool::import_paths(&db, &paths, ekey.as_deref())
    })
    .await
    .map_err(e2s)?
}

#[tauri::command]
async fn player_play_tracks(state: State<'_, AppState>, track_ids: Vec<i64>, start_index: Option<usize>) -> CmdResult<()> {
    if track_ids.is_empty() {
        return Err("没有可播放的曲目".into());
    }
    let playables = {
        let db = state.amber.db.lock().unwrap();
        db.playables_for_ids(&track_ids).map_err(e2s)?
    };
    if playables.is_empty() {
        return Err("曲目已不在曲库中".into());
    }
    let start = start_index.unwrap_or(0).min(playables.len() - 1);
    state.amber.engine.play(playables, start);
    Ok(())
}

#[tauri::command]
fn player_toggle(state: State<'_, AppState>) {
    state.amber.engine.toggle();
}

#[tauri::command]
async fn player_play_next(state: State<'_, AppState>, track_id: i64) -> CmdResult<()> {
    let playable = {
        let db = state.amber.db.lock().unwrap();
        db.playables_for_ids(&[track_id]).map_err(e2s)?.pop()
    };
    let Some(track) = playable else {
        return Err("曲目已不在曲库中".into());
    };
    state.amber.engine.play_next(track);
    Ok(())
}

/// Shows the track's file in the system file manager (Explorer / Finder).
#[tauri::command]
async fn reveal_in_folder(state: State<'_, AppState>, track_id: i64) -> CmdResult<()> {
    let path = {
        let db = state.amber.db.lock().unwrap();
        db.track_by_id(track_id).map_err(e2s)?.map(|t| t.path)
    };
    let Some(path) = path else {
        return Err("曲目已不在曲库中".into());
    };
    let p = std::path::Path::new(&path);
    if !p.exists() {
        return Err("文件已不存在，可能被移动或删除了".into());
    }
    reveal_path_impl(p).map_err(|e| format!("无法打开文件所在目录：{e}"))
}

#[cfg(target_os = "windows")]
fn reveal_path_impl(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Explorer needs `/select,"<path>"` un-escaped in one raw argument so paths with spaces work.
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(|_| ())
}

#[cfg(target_os = "macos")]
fn reveal_path_impl(path: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()
        .map(|_| ())
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
fn reveal_path_impl(path: &std::path::Path) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(path);
    std::process::Command::new("xdg-open").arg(dir).spawn().map(|_| ())
}
#[tauri::command]
fn player_pause(state: State<'_, AppState>) {
    state.amber.engine.pause();
}
#[tauri::command]
fn player_resume(state: State<'_, AppState>) {
    state.amber.engine.resume();
}
#[tauri::command]
fn player_next(state: State<'_, AppState>) {
    state.amber.engine.next();
}
#[tauri::command]
fn player_prev(state: State<'_, AppState>) {
    state.amber.engine.prev();
}
#[tauri::command]
fn player_seek(state: State<'_, AppState>, position_ms: i64) {
    state.amber.engine.seek(position_ms);
}
#[tauri::command]
async fn player_set_volume(state: State<'_, AppState>, volume: f32) -> CmdResult<()> {
    let v = volume.clamp(0.0, 1.0);
    state.amber.engine.set_volume(v);
    let db = state.amber.db.lock().unwrap();
    let _ = db.set_setting("volume", &format!("{v:.3}"));
    Ok(())
}
/// Selects a real-time playback sound effect and remembers it across restarts.
/// Returns the canonical effect id that was applied.
#[tauri::command]
fn player_set_effect(state: State<'_, AppState>, effect: String) -> CmdResult<String> {
    let fx = SoundEffect::from_id(&effect).ok_or_else(|| format!("未知音效：{effect}"))?;
    state.amber.engine.set_effect(fx);
    let db = state.amber.db.lock().unwrap();
    let _ = db.set_setting("sound_effect", fx.as_str());
    Ok(fx.as_str().to_string())
}
/// All selectable effects (excluding "off") in display order, for the effect picker UI.
#[tauri::command]
fn get_sound_effects() -> Vec<EffectInfo> {
    effects::catalog()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EqState {
    config: EqConfig,
    presets: Vec<EqPreset>,
    custom: Vec<EqPreset>,
}

/// Current equalizer configuration plus builtin and user-saved presets.
#[tauri::command]
async fn get_eq(state: State<'_, AppState>) -> CmdResult<EqState> {
    let db = state.amber.db.lock().unwrap();
    let config = db
        .get_setting("eq_config")
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<EqConfig>(&raw).ok())
        .unwrap_or_default()
        .sanitized();
    let custom = db
        .get_setting("eq_custom")
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<EqPreset>>(&raw).ok())
        .unwrap_or_default();
    Ok(EqState {
        config,
        presets: eq::builtin_presets(),
        custom,
    })
}

/// Applies the equalizer immediately (lock-free, next audio frame) and persists it.
#[tauri::command]
async fn set_eq(state: State<'_, AppState>, config: EqConfig) -> CmdResult<EqConfig> {
    let cfg = config.sanitized();
    state.amber.eq.update(&cfg);
    let raw = serde_json::to_string(&cfg).map_err(e2s)?;
    let db = state.amber.db.lock().unwrap();
    db.set_setting("eq_config", &raw).map_err(e2s)?;
    Ok(cfg)
}
// ---------------------------------------------------------------------------- output prefs

fn read_output_prefs(state: &State<'_, AppState>) -> OutputPrefs {
    let db = state.amber.db.lock().unwrap();
    OutputPrefs {
        exclusive: db.get_setting("output_mode").ok().flatten().as_deref() == Some("exclusive"),
        follow_rate: db.get_setting("rate_follow").ok().flatten().as_deref() != Some("0"),
    }
}

/// Current output backend preferences (exclusive / sample-rate following).
#[tauri::command]
fn get_output_prefs(state: State<'_, AppState>) -> OutputPrefs {
    read_output_prefs(&state)
}

/// Applies the output preferences immediately (re-opens the stream for the current track if
/// playing, keeping the position) and persists them.
#[tauri::command]
async fn set_output_prefs(state: State<'_, AppState>, prefs: OutputPrefs) -> CmdResult<OutputPrefs> {
    {
        let db = state.amber.db.lock().unwrap();
        db.set_setting("output_mode", if prefs.exclusive { "exclusive" } else { "shared" }).map_err(e2s)?;
        db.set_setting("rate_follow", if prefs.follow_rate { "1" } else { "0" }).map_err(e2s)?;
    }
    state.amber.engine.set_output_prefs(prefs);
    Ok(prefs)
}

/// Latest visualisation frame (spectrum bands, oscilloscope samples, stereo RMS/peak meters).
#[tauri::command]
fn get_vis_frame(state: State<'_, AppState>) -> VisFrame {
    state.amber.vis.frame()
}

#[tauri::command]
fn player_cycle_repeat(state: State<'_, AppState>) {
    state.amber.engine.cycle_repeat();
}
#[tauri::command]
fn player_toggle_shuffle(state: State<'_, AppState>) {
    state.amber.engine.toggle_shuffle();
}
/// mode: "order" | "repeat_all" | "repeat_one" | "shuffle".
/// Shuffle keeps repeating so a shuffled queue never stops until the user picks another mode.
#[tauri::command]
fn player_set_mode(state: State<'_, AppState>, mode: String) {
    let (repeat, shuffle) = match mode.as_str() {
        "order" => (RepeatMode::Off, false),
        "repeat_all" => (RepeatMode::All, false),
        "repeat_one" => (RepeatMode::One, false),
        "shuffle" => (RepeatMode::All, true),
        _ => return,
    };
    state.amber.engine.set_mode(repeat, shuffle);
}
#[tauri::command]
fn player_play_index(state: State<'_, AppState>, index: usize) {
    state.amber.engine.play_index(index);
}
#[tauri::command]
fn player_stop(state: State<'_, AppState>) {
    state.amber.engine.stop();
}
#[tauri::command]
fn player_state(state: State<'_, AppState>) -> PlayerSnapshot {
    state.amber.engine.snapshot()
}
#[tauri::command]
fn player_queue(state: State<'_, AppState>) -> QueueSnapshot {
    state.amber.engine.queue()
}

// ---------------------------------------------------------------------------- settings

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> CmdResult<HashMap<String, String>> {
    let db = state.amber.db.lock().unwrap();
    db.all_settings().map_err(e2s)
}

#[tauri::command]
async fn set_setting(state: State<'_, AppState>, key: String, value: String) -> CmdResult<()> {
    let db = state.amber.db.lock().unwrap();
    db.set_setting(&key, &value).map_err(e2s)
}

// ---------------------------------------------------------------------------- lyrics

#[tauri::command]
async fn get_lyrics(
    state: State<'_, AppState>,
    track_id: i64,
    allow_online: Option<bool>,
    force_refresh: Option<bool>,
) -> CmdResult<LyricsDoc> {
    // `resolve_lyrics` may perform blocking HTTP requests (online sources), so it must
    // never run on the async runtime's worker threads.
    let amber = state.amber.clone();
    let requested_online = allow_online.unwrap_or(true);
    // 在线歌词是专业版功能：免费版只查内嵌 / 同目录 .lrc / .krc 与本机缓存。
    let online_locked = requested_online && !pro_feature_allowed(&state, amber_core::license::Feature::OnlineLyrics);
    let allow_online = requested_online && !online_locked;
    let force_refresh = force_refresh.unwrap_or(false);
    let mut doc = tauri::async_runtime::spawn_blocking(move || {
        Amber::resolve_lyrics(&amber.db, track_id, allow_online, force_refresh).map_err(e2s)
    })
    .await
    .map_err(|e| format!("歌词查找任务异常：{e}"))??;
    if online_locked && doc.lines.is_empty() && doc.message.as_deref() == Some("本地没有歌词") {
        doc.message = Some("在线歌词是专业版功能，7 天试用已结束，当前未激活。请到「设置 → 授权激活」输入激活码；本地歌词与手动导入不受影响。".into());
    }
    Ok(doc)
}

fn save_manual_lyrics(state: &AppState, track_id: i64, raw: &str) -> CmdResult<LyricsDoc> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("歌词内容为空".into());
    }
    let synced = text.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with('[') && l.find(']').map(|e| l[1..e].contains(':')).unwrap_or(false)
    });
    let lines = lyrics::parse_lrc(text);
    if lines.is_empty() {
        return Err("没有解析到有效歌词".into());
    }
    let now = amber_core::db::now_ms();
    let doc = LyricsDoc {
        track_id,
        source: "manual".into(),
        kind: if synced { "synced".into() } else { "plain".into() },
        lines,
        fetched_at: now,
        message: None,
        online_attempted: false,
    };
    let db = state.amber.db.lock().unwrap();
    let payload = serde_json::to_string(&doc).map_err(e2s)?;
    db.save_lyrics_cache(track_id, "manual", &payload, now).map_err(e2s)?;
    db.set_track_lyrics_source(track_id, true, "manual").map_err(e2s)?;
    Ok(doc)
}

#[tauri::command]
fn save_manual_lyrics_cmd(state: State<'_, AppState>, track_id: i64, text: String) -> CmdResult<LyricsDoc> {
    save_manual_lyrics(&state, track_id, &text)
}

#[tauri::command]
fn import_lyrics_file(state: State<'_, AppState>, track_id: i64, path: String) -> CmdResult<LyricsDoc> {
    let bytes = std::fs::read(&path).map_err(|e| format!("无法读取歌词文件：{e}"))?;
    let text = lyrics::decode_text(&bytes);
    save_manual_lyrics(&state, track_id, &text)
}

#[tauri::command]
async fn clear_lyrics_cache(state: State<'_, AppState>) -> CmdResult<usize> {
    let db = state.amber.db.lock().unwrap();
    db.clear_lyrics_cache().map_err(e2s)
}

// ---------------------------------------------------------------------------- doctor / misc

#[tauri::command]
async fn doctor_summary(state: State<'_, AppState>) -> CmdResult<HashMap<String, i64>> {
    let db = state.amber.db.lock().unwrap();
    let items = db.doctor_summary().map_err(e2s)?;
    Ok(items.into_iter().collect())
}

/// Full five-category health check with per-issue detail lists (hashes duplicate-size files).
#[tauri::command]
async fn doctor_report(state: State<'_, AppState>) -> CmdResult<doctor::DoctorReport> {
    let amber = state.amber.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = amber.db.lock().unwrap();
        doctor::report(
            &db,
            &doctor::ReportOptions { hash_duplicates: true, detail: true },
        )
        .map_err(e2s)
    })
    .await
    .map_err(|e| format!("体检任务异常：{e}"))?
}

/// Builds a repair preview (before → after) for missing metadata / cover / lyrics. No file is
/// written here; the plan is cached server-side until `doctor_apply` or replaced.
#[tauri::command]
async fn doctor_preview(
    state: State<'_, AppState>,
    req: Option<doctor::PlanRequest>,
) -> CmdResult<doctor::DoctorPlan> {
    require_pro(&state, amber_core::license::Feature::TagWrite)?;
    let req = req.unwrap_or_default();
    let amber = state.amber.clone();
    let pending = tauri::async_runtime::spawn_blocking(move || {
        let db = amber.db.lock().unwrap();
        let source = doctor::OnlineSource::new();
        doctor::build_plan(&db, &req, &source, amber_core::db::now_ms())
    })
    .await
    .map_err(|e| format!("生成修复预览任务异常：{e}"))?
    .map_err(e2s)?;
    let plan = pending.plan.clone();
    {
        let mut plans = state.doctor_plans.lock().unwrap();
        if plans.len() >= 8 {
            let mut ids: Vec<String> = plans.keys().cloned().collect();
            ids.sort();
            for id in ids.into_iter().take(plans.len().saturating_sub(7)) {
                plans.remove(&id);
            }
        }
        plans.insert(plan.id.clone(), pending);
    }
    Ok(plan)
}

/// Writes the selected preview items to disk, recording a rollback journal for the batch.
#[tauri::command]
async fn doctor_apply(
    state: State<'_, AppState>,
    plan_id: String,
    selected: Vec<i64>,
) -> CmdResult<doctor::ApplyResult> {
    require_pro(&state, amber_core::license::Feature::TagWrite)?;
    let pending = {
        let plans = state.doctor_plans.lock().unwrap();
        plans
            .get(&plan_id)
            .cloned()
            .ok_or_else(|| "修复预览已过期，请重新生成预览".to_string())?
    };
    let amber = state.amber.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let db = amber.db.lock().unwrap();
        doctor::apply_plan(&db, &pending, &selected, amber_core::db::now_ms())
    })
    .await
    .map_err(|e| format!("写入修复任务异常：{e}"))?
    .map_err(e2s)?;
    state.doctor_plans.lock().unwrap().remove(&plan_id);
    Ok(res)
}

/// Rolls back all still-applied items of a doctor batch.
#[tauri::command]
async fn doctor_rollback(state: State<'_, AppState>, batch_id: i64) -> CmdResult<doctor::RollbackResult> {
    require_pro(&state, amber_core::license::Feature::TagWrite)?;
    let amber = state.amber.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = amber.db.lock().unwrap();
        doctor::rollback_batch(&db, batch_id, amber_core::db::now_ms()).map_err(e2s)
    })
    .await
    .map_err(|e| format!("回滚任务异常：{e}"))?
}

/// Recent repair batches (newest first, up to 20).
#[tauri::command]
async fn doctor_batches(state: State<'_, AppState>) -> CmdResult<Vec<doctor::DoctorBatchInfo>> {
    let amber = state.amber.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = amber.db.lock().unwrap();
        doctor::list_batches(&db).map_err(e2s)
    })
    .await
    .map_err(|e| format!("读取修复记录任务异常：{e}"))?
}

#[tauri::command]
async fn app_info() -> HashMap<String, String> {
    let mut m = HashMap::new();
    m.insert("name".into(), "琥珀 Amber".into());
    m.insert("version".into(), env!("CARGO_PKG_VERSION").into());
    m.insert("engine".into(), "Rust + rodio/symphonia · SQLite".into());
    m
}

/// Appends a line to the app data dir's `startup.log`. The debug build owns a console
/// that vanishes when Explorer starts it, so without this trace a "flashes and exits" launch
/// leaves no evidence of how far startup got.
pub fn startup_log(msg: &str) {
    use std::io::Write;

    let dir = match std::env::var_os("APPDATA") {
        Some(v) => PathBuf::from(v).join("app.amber.player"),
        None => {
            // Windows-less platforms: mirror the layout of Tauri's app_data_dir so the
            // log sits next to the database the user already knows how to find.
            let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
                return;
            };
            if cfg!(target_os = "macos") {
                home.join("Library/Application Support/app.amber.player")
            } else {
                home.join(".local/share/app.amber.player")
            }
        }
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("startup.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = writeln!(file, "[{ts}] pid={} {msg}", std::process::id());
}

/// Restores the previous playback session (queue, current track, position, repeat/shuffle) in a
/// paused state so the app opens on the song the user last listened to. Tracks that were removed
/// from the library or whose files vanished are skipped and the index is remapped.
fn restore_last_session(amber: &Amber) -> bool {
    let raw = match amber.db.lock().unwrap_or_else(|e| e.into_inner()).get_setting("last_session") {
        Ok(v) => v,
        Err(_) => None,
    };
    let Some(raw) = raw else { return false };
    let Ok(sess) = serde_json::from_str::<PlaybackSession>(&raw) else { return false };
    if sess.queue.is_empty() {
        return false;
    }
    let fetched = match amber.db.lock().unwrap_or_else(|e| e.into_inner()).playables_for_ids(&sess.queue) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let playables: Vec<PlayableTrack> = fetched
        .into_iter()
        .filter(|t| std::path::Path::new(&t.path).is_file())
        .collect();
    if playables.is_empty() {
        return false;
    }
    let index = match sess.queue.get(sess.index).and_then(|id| playables.iter().position(|t| t.id == *id)) {
        Some(i) => i,
        None => {
            let before = sess.queue[..sess.index.min(sess.queue.len())]
                .iter()
                .filter(|id| playables.iter().any(|t| t.id == **id))
                .count();
            before.saturating_sub(1).min(playables.len() - 1)
        }
    };
    amber
        .engine
        .restore_session(playables, index, sess.position_ms.max(0) as u64, sess.repeat, sess.shuffle);
    true
}

/// Persists the live playback session when it changed since the last call.
fn save_last_session(amber: &Amber, last: &mut String) {
    let sess = amber.engine.session_state();
    if sess.queue.is_empty() {
        return;
    }
    let Ok(json) = serde_json::to_string(&sess) else { return };
    if json == *last {
        return;
    }
    *last = json.clone();
    if let Ok(db) = amber.db.lock() {
        let _ = db.set_setting("last_session", &json);
    }
}

pub fn run() {
    startup_log("run() begin");
    // Filled in by setup() so the final session can be flushed after the event loop exits.
    let session_cell: Arc<Mutex<Option<Arc<Amber>>>> = Arc::new(Mutex::new(None));
    let session_cell_setup = session_cell.clone();
    let builder = tauri::Builder::default();
    startup_log("builder created");
    let builder = builder
        // Must be the first plugin: a second launch (e.g. opening another audio file while Amber
        // is running) hands its command line to the running window instead of starting a copy.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            startup_log(&format!("second-instance callback argv={argv:?}"));
            shell_integration::handle_second_instance(app, &argv);
        }));
    startup_log("single-instance plugin added");
    let result = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // Kugou-style close-to-tray: the close button hides the window and keeps playing.
        // Disable with the `close_to_tray=0` setting, or quit explicitly from the tray menu.
        .on_window_event(|window, event| {
            // Desktop lyrics window keeps its own lifecycle: remember where it was dragged to,
            // and tell the main window when it disappears (closed from its toolbar / tray).
            if window.label() == dlyrics::DL_LABEL {
                match event {
                    tauri::WindowEvent::Moved(pos) => {
                        let scale = window.scale_factor().unwrap_or(1.0);
                        dlyrics::remember_position(window.app_handle(), pos.x as f64 / scale, pos.y as f64 / scale);
                    }
                    tauri::WindowEvent::Destroyed => {
                        let app = window.app_handle();
                        let _ = app.emit("dlyrics:closed", ());
                        schedule_tray_ui(app);
                    }
                    _ => {}
                }
                return;
            }
            let tauri::WindowEvent::CloseRequested { api, .. } = event else { return };
            let app = window.app_handle();
            let Some(state) = app.try_state::<AppState>() else { return };
            if state.quitting.load(Ordering::SeqCst) {
                return;
            }
            let close_to_tray = state
                .amber
                .db
                .lock()
                .unwrap()
                .get_setting("close_to_tray")
                .ok()
                .flatten()
                .map(|v| v != "0")
                .unwrap_or(CLOSE_TO_TRAY_DEFAULT);
            if close_to_tray {
                api.prevent_close();
                let _ = window.hide();
                let _ = app.emit("tray:hidden", ());
            }
        })
        .setup(move |app| {
            startup_log("setup begin");
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("无法定位应用数据目录：{e}"))?;
            std::fs::create_dir_all(&data_dir).ok();
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            {
                if let Some(ffmpeg) = audio_export::ensure_bundled_ffmpeg(&data_dir, BUNDLED_FFMPEG) {
                    startup_log(&format!("setup: bundled ffmpeg -> {}", ffmpeg.display()));
                    audio_export::set_bundled_ffmpeg_path(ffmpeg);
                } else {
                    startup_log("setup: bundled ffmpeg unavailable");
                }
            }
            #[cfg(target_os = "windows")]
            {
                // Make Amber available in Explorer's "Open with" menu (per-user registry).
                // Idempotent: skips the write when this executable is already registered.
                if let Err(e) = shell_integration::register(false) {
                    eprintln!("[amber] {e}");
                }
            }
            startup_log("setup: opening core");
            let launch_files: Vec<String> = shell_integration::audio_files_from_args(std::env::args().skip(1))
                .into_iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect();
            let handle = app.handle().clone();
            let events: EventCallback = Arc::new(move |ev| match ev {
                EngineEvent::TrackStarted(track) => {
                    if let Some(state) = handle.try_state::<AppState>() {
                        let db = state.amber.db.lock().unwrap();
                        let _ = db.record_play_start(track.id);
                    }
                    let _ = handle.emit("player:track", &track);
                    schedule_tray_ui(&handle);
                }
                EngineEvent::StateChanged => {
                    let _ = handle.emit("player:state", ());
                    schedule_tray_ui(&handle);
                }
            });
            let amber = Arc::new(Amber::open(&data_dir, events).map_err(|e| {
                startup_log(&format!("setup: Amber::open failed: {e}"));
                e
            })?);
            startup_log("setup: core opened");
            // Restore the Kugou database chosen in the unlock page (survives restarts even when
            // the app is launched from Finder / the desktop, where shell env vars are absent).
            let saved_kugou = amber.db.lock().unwrap().get_setting("kugou_db_path").ok().flatten();
            if let Some(raw) = saved_kugou {
                let trimmed = raw.trim();
                let p = PathBuf::from(trimmed);
                if trimmed.is_empty() || !p.is_file() {
                    let _ = amber.db.lock().unwrap().set_setting("kugou_db_path", "");
                } else {
                    amber_core::unlock::kugou_db::set_user_db_path(Some(p));
                }
            }
            if let Ok(mut slot) = session_cell_setup.lock() {
                *slot = Some(amber.clone());
            }
            let had_launch_files = !launch_files.is_empty();
            app.manage(AppState {
                amber: amber.clone(),
                scanning: Arc::new(AtomicBool::new(false)),
                export_jobs: Arc::new(Mutex::new(HashMap::new())),
                pending_open: Arc::new(Mutex::new(launch_files)),
                compact: Arc::new(Mutex::new(None)),
                tray_play: Arc::new(Mutex::new(None)),
                tray_compact: Arc::new(Mutex::new(None)),
                tray_dlyrics: Arc::new(Mutex::new(None)),
                tray_taskbar: Arc::new(Mutex::new(None)),
                quitting: Arc::new(AtomicBool::new(false)),
                doctor_plans: Arc::new(Mutex::new(HashMap::new())),
            });
            // "恢复上次会话": once the window is up, put the last queue / track / position back
            // (paused, not playing) unless the launch itself asked to play a file. A background
            // writer keeps the saved session up to date while the app runs.
            {
                let amber_bg = amber.clone();
                let _ = std::thread::Builder::new()
                    .name("amber-session".into())
                    .spawn(move || {
                        if !had_launch_files {
                            std::thread::sleep(std::time::Duration::from_millis(350));
                            if restore_last_session(&amber_bg) {
                                startup_log("session: restored last playback session");
                            }
                        }
                        let mut last = String::new();
                        loop {
                            save_last_session(&amber_bg, &mut last);
                            std::thread::sleep(std::time::Duration::from_millis(1200));
                        }
                    });
            }
            startup_log("setup: tray");
            match setup_tray(app.handle()) {
                Ok(()) => update_tray_ui(app.handle()),
                Err(e) => {
                    eprintln!("[amber] tray: {e}");
                    startup_log(&format!("setup: tray failed: {e}"));
                }
            }
            // Build the desktop-lyrics overlay hidden up front so toggling it later is instant.
            dlyrics::precreate(app.handle());
            taskbar_lyrics::precreate(app.handle());
            #[cfg(target_os = "windows")]
            if let Some(window) = app.get_webview_window("main") {
                if let Err(e) = apply_taskbar_icon(&window) {
                    eprintln!("[amber] taskbar icon: {e}");
                }
            }
            startup_log("setup ok");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library_stats,
            list_scan_roots,
            add_scan_root,
            remove_scan_root,
            scan_library,
            list_tracks,
            count_tracks,
            get_track,
            list_albums,
            list_artists,
            list_genres,
            album_tracks,
            artist_tracks,
            search_library,
            cover_data,
            covers_dir,
            list_artist_images,
            get_artist_image,
            toggle_favorite,
            list_liked,
            list_recent,
            list_top,
            list_playlists,
            create_playlist,
            rename_playlist,
            delete_playlist,
            playlist_detail,
            add_to_playlist,
            remove_from_playlist,
            remove_tracks_from_playlist,
            reorder_playlist,
            export_playlist,
            export_all_playlists,
            preview_playlist_import,
            import_playlist_files,
            relink_playlist_preview,
            relink_playlist_apply,
            remove_pending_item,
            reveal_path,
            tag_collect_paths,
            tag_read_files,
            tag_write_files,
            tag_cover_data,
            tag_read_image,
            compact_window,
            window_control,
            window_maximized,
            shortcuts::global_shortcuts_apply,
            dlyrics::dlyrics_show,
            dlyrics::dlyrics_hide,
            dlyrics::dlyrics_toggle,
            dlyrics::dlyrics_status,
            dlyrics::dlyrics_set_height,
            dlyrics::dlyrics_set_click_through,
            dlyrics::dlyrics_drag,
            dlyrics::dlyrics_reset_position,
            taskbar_lyrics::taskbar_lyrics_show,
            taskbar_lyrics::taskbar_lyrics_hide,
            taskbar_lyrics::taskbar_lyrics_toggle,
            taskbar_lyrics::taskbar_lyrics_status,
            taskbar_lyrics::taskbar_lyrics_supported,
            taskbar_lyrics::taskbar_lyrics_set_width,
            taskbar_lyrics::taskbar_lyrics_open_main,
            taskbar_lyrics::taskbar_lyrics_like,
            taskbar_lyrics::taskbar_lyrics_menu,
            taskbar_lyrics::taskbar_lyrics_drag_start,
            taskbar_lyrics::taskbar_lyrics_drag_tick,
            taskbar_lyrics::taskbar_lyrics_drag_end,
            taskbar_lyrics::taskbar_theme_light,
            export_audio_preview,
            export_audio_start,
            export_audio_cancel,
            export_audio_retry,
            export_list_disks,
            export_ffmpeg_info,
            export_presets,
            export_save_preset,
            export_delete_preset,
            export_suggest_dir,
            file_association_status,
            register_file_associations,
            unregister_file_associations,
            open_default_apps_settings,
            take_pending_open,
            open_audio_files,
            unlock_cache_info,
            clear_unlock_cache,
            unlock_status,
            set_kugou_db,
            unlock_collect,
            unlock_export,
            unlock_import,
            licensing::license_status,
            licensing::license_activate,
            licensing::license_remove,
            player_play_tracks,
            player_play_next,
            reveal_in_folder,
            player_toggle,
            player_pause,
            player_resume,
            player_next,
            player_prev,
            player_seek,
            player_set_volume,
            player_set_effect,
            get_sound_effects,
            get_eq,
            set_eq,
            get_output_prefs,
            set_output_prefs,
            get_vis_frame,
            player_cycle_repeat,
            player_toggle_shuffle,
            player_set_mode,
            player_play_index,
            player_stop,
            player_state,
            player_queue,
            get_settings,
            set_setting,
            get_lyrics,
            save_manual_lyrics_cmd,
            import_lyrics_file,
            clear_lyrics_cache,
            doctor_summary,
            doctor_report,
            doctor_preview,
            doctor_apply,
            doctor_rollback,
            doctor_batches,
            app_info
        ])
        .run(tauri::generate_context!());
    match &result {
        Ok(()) => startup_log("event loop exited normally"),
        Err(e) => startup_log(&format!("tauri run error: {e}")),
    }
    // Flush the final playback position / queue so the next launch resumes exactly here.
    if let Ok(slot) = session_cell.lock() {
        if let Some(amber) = slot.as_ref() {
            let mut last = String::new();
            save_last_session(amber, &mut last);
            startup_log("session: saved on exit");
        }
    }
    result.expect("error while running Amber");
}
