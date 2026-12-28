//! Tauri shell: owns the Amber core, exposes commands and forwards engine events to the UI.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use amber_core::models::*;
use amber_core::scanner::{self};
use amber_core::{covers, lyrics, Amber, EngineEvent, EventCallback};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct AppState {
    pub amber: Arc<Amber>,
    pub scanning: Arc<AtomicBool>,
}

type CmdResult<T> = Result<T, String>;

fn e2s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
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
            let result = {
                let db = amber.db.lock().unwrap();
                let cancel = AtomicBool::new(false);
                scanner::scan_library(
                    &db,
                    &roots,
                    &|p| {
                        let _ = app_handle.emit("scan:progress", &p);
                    },
                    &cancel,
                )
            };
            match result {
                Ok(p) => {
                    if p.phase == "done" {
                        let _ = app_handle.emit("library:changed", ());
                    }
                }
                Err(e) => {
                    let p = ScanProgress {
                        phase: "error".into(),
                        message: Some(format!("扫描失败：{e}")),
                        ..Default::default()
                    };
                    let _ = app_handle.emit("scan:progress", &p);
                }
            }
            scanning.store(false, Ordering::SeqCst);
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

#[tauri::command]
async fn album_tracks(state: State<'_, AppState>, album: String, album_artist: Option<String>) -> CmdResult<Vec<Track>> {
    let db = state.amber.db.lock().unwrap();
    let q = TrackQuery {
        album: Some(album),
        album_artist,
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
    let allow_online = allow_online.unwrap_or(true);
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
    let db = state.amber.db.lock().unwrap();
    amber_core::playlist_io::export_playlist(&db, &req).map_err(e2s)
}

#[tauri::command]
async fn preview_playlist_import(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> CmdResult<Vec<amber_core::playlist_io::ImportFilePreview>> {
    let db = state.amber.db.lock().unwrap();
    Ok(amber_core::playlist_io::preview_import(&db, &paths))
}

#[tauri::command]
async fn import_playlist_files(
    state: State<'_, AppState>,
    req: amber_core::playlist_io::ImportRequest,
) -> CmdResult<Vec<amber_core::playlist_io::ImportOutcome>> {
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

// ---------------------------------------------------------------------------- player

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
    let allow_online = allow_online.unwrap_or(true);
    let force_refresh = force_refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        Amber::resolve_lyrics(&amber.db, track_id, allow_online, force_refresh).map_err(e2s)
    })
    .await
    .map_err(|e| format!("歌词查找任务异常：{e}"))?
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

#[tauri::command]
async fn app_info() -> HashMap<String, String> {
    let mut m = HashMap::new();
    m.insert("name".into(), "琥珀 Amber".into());
    m.insert("version".into(), env!("CARGO_PKG_VERSION").into());
    m.insert("engine".into(), "Rust + rodio/symphonia · SQLite".into());
    m
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("无法定位应用数据目录：{e}"))?;
            std::fs::create_dir_all(&data_dir).ok();
            let handle = app.handle().clone();
            let events: EventCallback = Arc::new(move |ev| match ev {
                EngineEvent::TrackStarted(track) => {
                    if let Some(state) = handle.try_state::<AppState>() {
                        let db = state.amber.db.lock().unwrap();
                        let _ = db.record_play_start(track.id);
                    }
                    let _ = handle.emit("player:track", &track);
                }
                EngineEvent::StateChanged => {
                    let _ = handle.emit("player:state", ());
                }
            });
            let amber = Amber::open(&data_dir, events)?;
            app.manage(AppState {
                amber: Arc::new(amber),
                scanning: Arc::new(AtomicBool::new(false)),
            });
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
            reorder_playlist,
            export_playlist,
            preview_playlist_import,
            import_playlist_files,
            relink_playlist_preview,
            relink_playlist_apply,
            remove_pending_item,
            reveal_path,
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
            app_info
        ])
        .run(tauri::generate_context!())
        .expect("error while running Amber");
}
