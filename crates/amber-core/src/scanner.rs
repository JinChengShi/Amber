//! Recursive library scanner. Reads tags and embedded covers, writes only into Amber's index/cache.
//! User audio files are opened read-only and never modified.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::Result;
use lofty::prelude::*;
use lofty::tag::ItemKey;
use walkdir::WalkDir;

use crate::covers;
use crate::db::{Db, NewTrack, UNKNOWN_ALBUM, UNKNOWN_ARTIST};
use crate::models::ScanProgress;
use crate::unlock::{self, UnlockOptions};

/// Extensions indexed by the scanner. Playback support depends on the decoder backend.
/// Encrypted containers (NCM / KGM / KWM / QMC ...) are indexed as well and decoded on demand.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "wave", "ogg", "oga", "opus", "m4a", "mp4", "aac", "aiff", "aif", "ape",
    "wv", "dsf", "dff", "mka", "wma",
];

pub fn is_audio_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if AUDIO_EXTENSIONS.contains(&ext.as_str()) || unlock::is_encrypted_ext(&ext) {
        return true;
    }
    // Some downloaded files keep a wrong/missing extension; fall back to container magic.
    unlock::detect_kind(path).is_some()
}

/// Extensions the playback backend can decode and that Amber registers as an "Open with" handler.
pub const PLAYABLE_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "wave", "ogg", "oga", "m4a", "mp4", "aac", "aiff", "aif",
];

/// Whether Amber can currently decode this extension for playback (v0.1 backend: rodio/symphonia).
pub fn is_playable_format(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    PLAYABLE_EXTENSIONS.contains(&ext.as_str())
}

fn is_hidden_dir(name: &str) -> bool {
    // Hidden / system folders plus build-artifact folders from common dev toolchains:
    // a music library should never contain these, and walking them can mean millions
    // of files (a single `node_modules` or Rust `target` can stall a scan for minutes).
    name.starts_with('.')
        || matches!(
            name,
            "$RECYCLE.BIN" | "System Volume Information" | "node_modules" | "target" | "__MACOSX"
        )
}

/// Heuristic sniff for audio content in files that have no extension (e.g. leftovers from
/// download scripts). Only used to give the user a helpful hint after a zero-result scan.
fn sniff_audio_magic(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut buf = [0u8; 12];
    let Ok(n) = f.read(&mut buf) else { return false };
    let b = &buf[..n];
    if n < 2 {
        return false;
    }
    b.starts_with(b"ID3")
        || b.starts_with(b"fLaC")
        || b.starts_with(b"OggS")
        || (n >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE")
        || (n >= 8 && &b[4..8] == b"ftyp")
        || b.starts_with(b"MAC ")
        || b.starts_with(b"wvpk")
        || b.starts_with(b"DSD ")
        || b.starts_with(b"FRM8")
        || b.starts_with(b"MThd")
        || (b[0] == 0xFF && (b[1] & 0xE0) == 0xE0)
}

fn clean(s: Option<&str>) -> Option<String> {
    s.map(|v| v.trim().trim_matches('\0').trim().to_string())
        .filter(|v| !v.is_empty())
}

fn find_sidecar_cover(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut candidates: Vec<(u8, PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_file() {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
            let rank = match stem.as_str() {
                "cover" => 0,
                "folder" => 1,
                "front" => 2,
                "album" => 3,
                "albumart" => 4,
                _ => continue,
            };
            candidates.push((rank, path));
        }
    }
    candidates.sort_by_key(|(rank, _)| *rank);
    let (_, path) = candidates.into_iter().next()?;
    // Guardrail: sidecar cover files should be reasonably small.
    let size = std::fs::metadata(&path).ok()?.len();
    if size > 12_000_000 {
        return None;
    }
    Some(path)
}

/// Reads tags / cover for one file. Encrypted containers are decoded into the plaintext cache
/// first; `Err` carries a user-readable reason when the container cannot be unlocked.
fn read_track(
    path: &Path,
    covers_dir: &Path,
    data_dir: &Path,
    unlock_opts: &UnlockOptions,
    sidecar_cache: &mut HashMap<PathBuf, Option<PathBuf>>,
) -> Result<NewTrack, String> {
    let path_str = path.to_string_lossy().to_string();
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let src_ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // Size / mtime always refer to the user's source file so rescans detect changes.
    let meta = std::fs::metadata(path).ok();
    let file_size = meta.as_ref().map(|m| m.len() as i64).unwrap_or(0);
    let mtime = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    // Ordinary files are read in place; encrypted containers are read from their cache copy.
    let mut read_path = path.to_path_buf();
    let mut format = src_ext;
    let mut play_path = String::new();
    let mut src_kind = String::new();
    let mut container = unlock::UnlockedMeta::default();
    if unlock::is_encrypted_path(path) {
        let unlocked = unlock::ensure_cached(data_dir, path, unlock_opts)?;
        src_kind = unlocked.kind.code().to_string();
        format = unlocked.ext.clone();
        play_path = unlocked.path.to_string_lossy().to_string();
        read_path = unlocked.path;
        container = unlocked.meta;
    }

    let mut title: Option<String> = None;
    let mut artist: Option<String> = None;
    let mut album: Option<String> = None;
    let mut album_artist: Option<String> = None;
    let mut genre: Option<String> = None;
    let mut track_no = 0i32;
    let mut disc_no = 0i32;
    let mut year = 0i32;
    let mut duration_ms = 0i64;
    let mut sample_rate = 0i32;
    let mut bit_depth = 0i32;
    let mut bitrate = 0i32;
    let mut channels = 0i32;
    let mut has_embedded_lyrics = false;
    let mut cover_key: Option<String> = None;

    if let Ok(tagged) = lofty::read_from_path(&read_path) {
        let props = tagged.properties();
        duration_ms = props.duration().as_millis() as i64;
        sample_rate = props.sample_rate().unwrap_or(0) as i32;
        bit_depth = props.bit_depth().unwrap_or(0) as i32;
        bitrate = props.audio_bitrate().unwrap_or(0) as i32;
        channels = props.channels().unwrap_or(0) as i32;

        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            title = clean(tag.title().as_deref());
            artist = clean(tag.artist().as_deref());
            album = clean(tag.album().as_deref());
            genre = clean(tag.genre().as_deref());
            album_artist = clean(tag.get_string(ItemKey::AlbumArtist));
            track_no = tag.track().unwrap_or(0) as i32;
            disc_no = tag.disk().unwrap_or(0) as i32;
            year = tag
                .date()
                .map(|d| d.year as i32)
                .or_else(|| {
                    tag.get_string(ItemKey::Year)
                        .and_then(|s| s.trim().get(0..4).and_then(|y| y.parse::<i32>().ok()))
                })
                .unwrap_or(0);
            if clean(tag.get_string(ItemKey::Lyrics)).is_some()
                || clean(tag.get_string(ItemKey::UnsyncLyrics)).is_some()
            {
                has_embedded_lyrics = true;
            }
            // Embedded cover art: prefer the front cover, fall back to the first picture.
            let pictures = tag.pictures();
            if !pictures.is_empty() {
                let pic = pictures
                    .iter()
                    .find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront)
                    .unwrap_or(&pictures[0]);
                cover_key = covers::store_cover(covers_dir, pic.data());
            }
        }
    }

    // Container metadata (NCM JSON block) fills gaps left by missing/partial tags.
    if title.is_none() {
        title = clean(container.title.as_deref());
    }
    if artist.is_none() {
        artist = clean(container.artist.as_deref());
    }
    if album.is_none() {
        album = clean(container.album.as_deref());
    }
    if cover_key.is_none() {
        if let Some(bytes) = container.cover.as_deref().filter(|b| !b.is_empty()) {
            cover_key = covers::store_cover(covers_dir, bytes);
        }
    }

    // Sidecar cover from the source folder when there is no embedded art.
    if cover_key.is_none() {
        if let Some(dir) = path.parent() {
            let dir_buf = dir.to_path_buf();
            let sidecar = sidecar_cache
                .entry(dir_buf.clone())
                .or_insert_with(|| find_sidecar_cover(&dir_buf));
            if let Some(sc) = sidecar.clone() {
                if let Ok(bytes) = std::fs::read(&sc) {
                    cover_key = covers::store_cover(covers_dir, &bytes);
                }
            }
        }
    }

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let title = title.unwrap_or_else(|| {
        if stem.is_empty() {
            filename.clone()
        } else {
            stem
        }
    });
    let artist = artist.unwrap_or_else(|| UNKNOWN_ARTIST.to_string());
    let album = album.unwrap_or_else(|| UNKNOWN_ALBUM.to_string());
    let album_artist = album_artist.unwrap_or_else(|| artist.clone());
    let genre = genre.unwrap_or_else(|| crate::db::UNKNOWN_GENRE.to_string());

    Ok(NewTrack {
        path: path_str,
        filename,
        title,
        artist,
        album,
        album_artist,
        track_no,
        disc_no,
        year,
        genre,
        duration_ms,
        format,
        sample_rate,
        bit_depth,
        bitrate,
        channels,
        file_size,
        mtime,
        cover_key,
        has_embedded_lyrics,
        play_path,
        src_kind,
    })
}

/// Re-reads tags / cover for one plain audio file and refreshes its existing library row.
/// Used after the tag editor writes metadata, so albums, artists and search reflect the change.
/// Returns `true` when a library row existed and was updated.
pub fn refresh_track(db: &Db, path: &Path) -> Result<bool, String> {
    if unlock::is_encrypted_path(path) {
        return Err("加密音频不支持直接写入标签".into());
    }
    let path_str = path.to_string_lossy().to_string();
    if db.track_light(&path_str).map_err(|e| e.to_string())?.is_none() {
        return Ok(false);
    }
    let mut sidecar_cache = HashMap::new();
    let nt = read_track(
        path,
        &db.covers_dir,
        &db.data_dir,
        &UnlockOptions::default(),
        &mut sidecar_cache,
    )?;
    if nt.cover_key.is_none() {
        db.clear_track_cover(&nt.path).map_err(|e| e.to_string())?;
    }
    db.upsert_track(&nt, crate::db::now_ms()).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Scans the given folders, updating the index incrementally. Never writes to audio files.
pub fn scan_library(
    db: &Db,
    roots: &[String],
    progress: &dyn Fn(ScanProgress),
    cancel: &AtomicBool,
) -> Result<ScanProgress> {
    let started = Instant::now();
    let scan_ts = crate::db::now_ms();
    let mut total = ScanProgress {
        phase: "scanning".into(),
        root: String::new(),
        processed: 0,
        total_found: 0,
        added: 0,
        updated: 0,
        skipped: 0,
        missing: 0,
        unlock_failed: 0,
        current: String::new(),
        elapsed_ms: 0,
        message: None,
    };

    let mut empty_notes: Vec<String> = Vec::new();
    let mut unlock_notes: Vec<String> = Vec::new();

    for root in roots {
        let root_path = Path::new(root);
        total.root = root.clone();
        if !root_path.exists() {
            total.message = Some(format!("文件夹不存在：{root}"));
            total.phase = "error".into();
            total.elapsed_ms = started.elapsed().as_millis() as u64;
            progress(total.clone());
            empty_notes.push(format!("文件夹不存在：{root}"));
            // Still fall through: other roots may be valid.
            continue;
        }
        // Collect candidate audio files first so the UI can show a meaningful total.
        let mut files: Vec<PathBuf> = Vec::new();
        let mut other_files = 0usize;
        let mut extless_audio = 0usize;
        // Directory walking of a large folder can take minutes. Heartbeat the UI while
        // walking so the scan overlay shows live counts instead of a frozen spinner.
        let mut last_walk_emit = Instant::now();
        for entry in WalkDir::new(root_path)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if e.file_type().is_dir() {
                    let name = e.file_name().to_string_lossy();
                    !is_hidden_dir(&name)
                } else {
                    true
                }
            })
            .flatten()
        {
            if entry.file_type().is_file() {
                let p = entry.path();
                if is_audio_file(p) {
                    files.push(p.to_path_buf());
                } else {
                    other_files += 1;
                    if p.extension().is_none() && sniff_audio_magic(p) {
                        extless_audio += 1;
                    }
                }
                if last_walk_emit.elapsed().as_millis() >= 250 {
                    let mut beat = total.clone();
                    beat.current = format!(
                        "正在检查文件夹…已发现 {} 个音频文件",
                        files.len()
                    );
                    beat.total_found = total.total_found + files.len();
                    progress(beat);
                    last_walk_emit = Instant::now();
                }
            }
        }
        // Stable order: by path, so album/track ordering stays predictable in progress output.
        files.sort_by(|a, b| a.to_string_lossy().to_lowercase().cmp(&b.to_string_lossy().to_lowercase()));
        total.total_found += files.len();

        if files.is_empty() {
            let mut msg = format!(
                "在「{}」中没有找到受支持的音频文件（支持 mp3、flac、wav、m4a、ogg、ape 等，以及 ncm、kgm、kgma、vpr、kwm、kgg、qmc/qflac/mflac/mgg 等加密格式）。",
                root.trim_end_matches(['\\', '/'])
            );
            if extless_audio > 0 {
                msg.push_str(&format!(
                    "其中发现 {extless_audio} 个没有扩展名的音频文件，加上 .mp3 / .flac 后缀后重新扫描即可识别。"
                ));
            } else if other_files > 0 {
                msg.push_str(&format!(
                    "该文件夹下只有 {other_files} 个其他文件；没有找到可识别的音频文件。"
                ));
            }
            empty_notes.push(msg);
        }

        enum Job {
            Skip,
            Update,
            Insert,
        }

        // Tags and cover art are read in parallel across a small worker pool; SQLite writes
        // stay on this thread because the connection is single-threaded. Chunking keeps the
        // progress events flowing and bounds memory for very large libraries.
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(2, 16);
        let chunk_size = (workers * 4).max(8);
        let tx = db.conn.unchecked_transaction()?;
        let mut pos = 0usize;
        while pos < files.len() {
            if cancel.load(Ordering::Relaxed) {
                drop(tx);
                total.phase = "cancelled".into();
                total.message = Some("扫描已取消，未完成的部分将在下次扫描补齐".into());
                total.elapsed_ms = started.elapsed().as_millis() as u64;
                progress(total.clone());
                return Ok(total);
            }
            let end = (pos + chunk_size).min(files.len());
            let chunk = &files[pos..end];
            pos = end;

            // 1) Cheap DB lookups: unchanged files are touched and skipped, the rest need a read.
            let mut plan: Vec<Job> = Vec::with_capacity(chunk.len());
            for file in chunk {
                let path_str = file.to_string_lossy().to_string();
                let meta = std::fs::metadata(file).ok();
                let file_size = meta.as_ref().map(|m| m.len() as i64).unwrap_or(0);
                let mtime = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                match db.track_light(&path_str)? {
                    Some((_id, size, old_mtime, missing)) if size == file_size && old_mtime == mtime && !missing => {
                        db.touch_track(&path_str, scan_ts)?;
                        total.skipped += 1;
                        plan.push(Job::Skip);
                    }
                    Some(_) => plan.push(Job::Update),
                    None => plan.push(Job::Insert),
                }
            }

            // 2) Read tags / covers for files that changed or are new, in parallel.
            let todo: Vec<usize> = plan
                .iter()
                .enumerate()
                .filter_map(|(i, job)| (!matches!(job, Job::Skip)).then_some(i))
                .collect();
            let mut read_map: HashMap<usize, NewTrack> = HashMap::new();
            let mut failed: Vec<(usize, String)> = Vec::new();
            if !todo.is_empty() {
                let covers_dir = db.covers_dir.clone();
                let data_dir = db.data_dir.clone();
                let per = todo.len().div_ceil(workers).max(1);
                let parts: Vec<Vec<(usize, PathBuf)>> = todo
                    .chunks(per)
                    .map(|idx| idx.iter().map(|&i| (i, chunk[i].clone())).collect())
                    .collect();
                let part_count = parts.len();

                // Workers report through a channel instead of join(): a single malformed or
                // dataless file (e.g. an iCloud placeholder) can block a read forever, and a
                // join() would then stall the whole scan. With a timeout the scan finishes
                // and the stuck files are reported as failed reads.
                let (done_tx, done_rx) = std::sync::mpsc::channel();
                for part in parts {
                    let covers_dir = covers_dir.clone();
                    let data_dir = data_dir.clone();
                    let done_tx = done_tx.clone();
                    std::thread::spawn(move || {
                        let mut cache: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
                        let opts = UnlockOptions::default();
                        let out: Vec<(usize, Result<NewTrack, String>)> = part
                            .into_iter()
                            .map(|(i, p)| (i, read_track(&p, &covers_dir, &data_dir, &opts, &mut cache)))
                            .collect();
                        let _ = done_tx.send(out);
                    });
                }
                drop(done_tx);

                let mut done: Vec<(usize, Result<NewTrack, String>)> = Vec::new();
                let mut finished: std::collections::HashSet<usize> = std::collections::HashSet::new();
                let mut timed_out = false;
                for _ in 0..part_count {
                    match done_rx.recv_timeout(std::time::Duration::from_secs(90)) {
                        Ok(v) => {
                            for (i, _) in &v {
                                finished.insert(*i);
                            }
                            done.extend(v);
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            timed_out = true;
                            break;
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                if timed_out {
                    // Harvest whatever other workers already finished, then report the rest.
                    while let Ok(v) = done_rx.try_recv() {
                        for (i, _) in &v {
                            finished.insert(*i);
                        }
                        done.extend(v);
                    }
                    for &i in &todo {
                        if !finished.contains(&i) {
                            failed.push((
                                i,
                                "读取超时（90 秒）：文件可能损坏，或位于响应缓慢的存储上（如尚未下载的 iCloud 文件）".into(),
                            ));
                        }
                    }
                }
                for (i, res) in done {
                    match res {
                        Ok(nt) => {
                            read_map.insert(i, nt);
                        }
                        Err(e) => failed.push((i, e)),
                    }
                }
            }
            for (i, e) in &failed {
                let name = chunk[*i]
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                unlock_notes.push(format!("{name}（{e}）"));
            }

            // 3) Write to the index in file order so row ids and album ordering stay deterministic.
            for (i, job) in plan.iter().enumerate() {
                total.processed += 1;
                total.current = chunk[i].to_string_lossy().to_string();
                match job {
                    Job::Skip => {}
                    Job::Update => {
                        if let Some(nt) = read_map.remove(&i) {
                            db.upsert_track(&nt, scan_ts)?;
                            total.updated += 1;
                        } else {
                            // Keep the previously indexed row visible if decoding now fails.
                            let path_str = chunk[i].to_string_lossy().to_string();
                            db.touch_track(&path_str, scan_ts)?;
                            total.unlock_failed += 1;
                        }
                    }
                    Job::Insert => {
                        if let Some(nt) = read_map.remove(&i) {
                            db.upsert_track(&nt, scan_ts)?;
                            total.added += 1;
                        } else {
                            total.unlock_failed += 1;
                        }
                    }
                }
            }
            total.elapsed_ms = started.elapsed().as_millis() as u64;
            progress(total.clone());
        }
        tx.commit()?;

        // Anything under this root that we did not see this run is flagged as missing (never deleted).
        let missing = db.mark_missing_under(root, scan_ts)?;
        total.missing += missing;
        db.set_root_scanned(root, crate::db::now_ms())?;
    }

    total.phase = "done".into();
    total.current.clear();
    let unlock_summary = if total.unlock_failed > 0 {
        let shown: Vec<String> = unlock_notes.iter().take(3).cloned().collect();
        let more = if unlock_notes.len() > 3 {
            format!(" 等 {} 个", unlock_notes.len())
        } else {
            String::new()
        };
        Some(format!(
            "{} 个加密文件无法解码，已跳过：{}{}",
            total.unlock_failed,
            shown.join("；"),
            more
        ))
    } else {
        None
    };
    let mut messages: Vec<String> = Vec::new();
    if total.total_found == 0 {
        if empty_notes.is_empty() {
            messages.push("所选文件夹中没有找到音频文件。".into());
        } else {
            messages.push(empty_notes.join(" "));
        }
    }
    if let Some(summary) = unlock_summary {
        messages.push(summary);
    }
    total.message = if messages.is_empty() { None } else { Some(messages.join(" ")) };
    total.elapsed_ms = started.elapsed().as_millis() as u64;
    progress(total.clone());
    Ok(total)
}

/// Imports specific audio files into the library index. Used when the system asks Amber to open
/// files (Explorer "Open with", command-line arguments, file association double-click) so they
/// are playable immediately without waiting for a full library scan. Returns the track ids in
/// the order given; missing or unsupported files are skipped.
pub fn import_files(db: &Db, files: &[PathBuf]) -> Result<Vec<i64>> {
    Ok(import_files_detailed(db, files, &UnlockOptions::default())?
        .into_iter()
        .filter_map(|it| it.track_id)
        .collect())
}

#[derive(Debug, Default)]
pub struct ImportReport {
    pub ids: Vec<i64>,
    /// One readable line per file that could not be imported (e.g. an undecodable container).
    pub errors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ImportItem {
    pub path: String,
    pub track_id: Option<i64>,
    pub error: Option<String>,
}

/// Same as `import_files`, but also returns the reasons files were skipped so the UI can show
/// them (for example an undecodable QQ Music `musicex` container or a missing QQ Music login).
pub fn import_files_report(db: &Db, files: &[PathBuf]) -> Result<ImportReport> {
    let items = import_files_detailed(db, files, &UnlockOptions::default())?;
    let mut report = ImportReport { ids: Vec::new(), errors: Vec::new() };
    for it in items {
        match (it.track_id, it.error) {
            (Some(id), _) => report.ids.push(id),
            (None, Some(e)) => report.errors.push(e),
            (None, None) => {}
        }
    }
    Ok(report)
}

/// Imports specific files and returns one result per input path (success → track id, failure →
/// readable reason). `unlock_opts` lets the unlock page supply a manual QQ Music eKey.
pub fn import_files_detailed(db: &Db, files: &[PathBuf], unlock_opts: &UnlockOptions) -> Result<Vec<ImportItem>> {
    let scan_ts = crate::db::now_ms();
    let mut items = Vec::with_capacity(files.len());
    let mut cache: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
    for file in files {
        let name = file.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
        let path_str = file.to_string_lossy().to_string();
        if !file.is_file() {
            items.push(ImportItem { path: path_str, track_id: None, error: Some(format!("{name}：文件不存在")) });
            continue;
        }
        if !(is_playable_format(file) || unlock::is_encrypted_path(file)) {
            items.push(ImportItem { path: path_str, track_id: None, error: Some(format!("{name}：不支持的音频格式")) });
            continue;
        }
        // Keep an existing index row when only the letter case differs (Windows paths).
        if let Some(id) = db.track_id_by_path(&path_str)? {
            db.touch_track(&path_str, scan_ts)?;
            items.push(ImportItem { path: path_str, track_id: Some(id), error: None });
            continue;
        }
        let nt = match read_track(file, &db.covers_dir, &db.data_dir, unlock_opts, &mut cache) {
            Ok(nt) => nt,
            Err(e) => {
                eprintln!("[amber] 跳过无法解码的加密文件 {}：{}", file.display(), e);
                items.push(ImportItem { path: path_str, track_id: None, error: Some(format!("{name}：{e}")) });
                continue;
            }
        };
        let id = db.upsert_track(&nt, scan_ts)?;
        items.push(ImportItem { path: path_str, track_id: Some(id), error: None });
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playable_extensions_match_checker() {
        for ext in PLAYABLE_EXTENSIONS {
            assert!(is_playable_format(Path::new(&format!("a.{ext}"))), "{ext}");
            assert!(is_playable_format(Path::new(&format!("a.{}", ext.to_uppercase()))), "{ext}");
            assert!(is_audio_file(Path::new(&format!("a.{ext}"))), "{ext}");
        }
        assert!(!is_playable_format(Path::new("a.ape")));
        assert!(is_audio_file(Path::new("a.ape")));
        assert!(is_audio_file(Path::new("a.ncm")));
        assert!(is_audio_file(Path::new("a.KGMA")));
    }

    /// End-to-end scan / play / export check against the local encrypted samples folder
    /// (`<workspace>/samples`, intentionally not committed).
    #[test]
    #[ignore = "需要本地 samples/ 加密样本"]
    fn scans_encrypted_samples_and_plays_from_cache() {
        use crate::models::TrackQuery;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        if !root.is_dir() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("amber-scan-enc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = Db::open(&dir.join("data")).unwrap();
        let res = scan_library(
            &db,
            &[root.to_string_lossy().to_string()],
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        // Key sources that live on this machine decide whether KGG / musicex can be decoded.
        let kgg_ok = crate::unlock::kugou_db::default_db_path().is_some();
        let qq = crate::unlock::qqmusic::status();
        let qq_ok = qq.process_running && qq.account_found;
        let musicex_like = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|e| {
                // musicex 容器尾部以 "musicex\0" 结尾，必须依赖 QQ 音乐 eKey 才能解码。
                use std::io::{Read, Seek, SeekFrom};
                let p = e.path();
                let Ok(mut f) = std::fs::File::open(&p) else { return false };
                let len = f.metadata().map(|m| m.len()).unwrap_or(0);
                if len < 16 || f.seek(SeekFrom::End(-8)).is_err() {
                    return false;
                }
                let mut tail = [0u8; 8];
                f.read_exact(&mut tail).is_ok() && &tail == b"musicex\0"
            })
            .count();
        let expected_failed = usize::from(!kgg_ok) + if qq_ok { 0 } else { musicex_like };
        assert_eq!(res.unlock_failed, expected_failed, "message={:?}", res.message);
        if expected_failed > 0 {
            let msg = res.message.clone().unwrap_or_default();
            assert!(msg.contains("无法解码"), "message={msg}");
        }

        let tracks = db.list_tracks(&TrackQuery::default()).unwrap();
        let ncm = tracks
            .iter()
            .find(|t| t.path.to_ascii_lowercase().ends_with(".ncm"))
            .expect("ncm track indexed");
        assert_eq!(ncm.src_kind, "ncm");
        assert_eq!(ncm.format, "mp3");
        assert_eq!(ncm.title, "罗刹海市");
        assert_eq!(ncm.artist, "刀郎");
        assert!(ncm.cover_key.is_some());
        assert!(ncm.duration_ms > 30_000);
        assert!(ncm.play_path.ends_with(".mp3"), "play_path={}", ncm.play_path);
        assert!(Path::new(&ncm.play_path).is_file());

        let kgma = tracks
            .iter()
            .find(|t| t.path.to_ascii_lowercase().ends_with(".kgma"))
            .expect("kgma track indexed");
        assert_eq!(kgma.src_kind, "kgm");
        assert_eq!(kgma.format, "flac");
        let kwm = tracks
            .iter()
            .find(|t| t.path.to_ascii_lowercase().ends_with(".kwm"))
            .expect("kwm track indexed");
        assert_eq!(kwm.src_kind, "kwm");
        assert_eq!(kwm.format, "flac");

        // musicex (.mflac / .mgg): auto eKey from a running QQ Music client, or a clear error.
        if qq_ok {
            let qmc2: Vec<_> = tracks.iter().filter(|t| t.src_kind == "qmc2").collect();
            assert!(!qmc2.is_empty(), "musicex tracks indexed");
            for m in qmc2 {
                assert!(m.format == "flac" || m.format == "ogg", "format={} path={}", m.format, m.path);
                assert!(m.duration_ms > 30_000, "duration={} path={}", m.duration_ms, m.path);
                assert!(m.play_path.ends_with(&format!(".{}", m.format)), "play_path={}", m.play_path);
                assert!(Path::new(&m.play_path).is_file());
            }
        }
        if kgg_ok {
            let kgg = tracks
                .iter()
                .find(|t| t.path.to_ascii_lowercase().ends_with(".kgg"))
                .expect("kgg track indexed");
            assert_eq!(kgg.src_kind, "kgg");
            assert_eq!(kgg.format, "flac");
        }

        // Playing resolves to the decoded cache; clearing the cache rebuilds it lazily.
        let p = db.playables_for_ids(&[ncm.id]).unwrap();
        assert_eq!(p[0].path, ncm.play_path);
        crate::unlock::clear_cache(&db.data_dir).unwrap();
        assert_eq!(crate::unlock::cache_info(&db.data_dir).files, 0);
        db.clear_play_paths().unwrap();
        let p2 = db.playables_for_ids(&[ncm.id]).unwrap();
        assert!(Path::new(&p2[0].path).is_file());
        assert!(p2[0].path.ends_with(".mp3"));

        // Original export copies the decoded plaintext with the audio extension.
        let out = dir.join("out");
        let req = crate::audio_export::AudioExportRequest {
            track_ids: Some(vec![ncm.id]),
            target_dir: out.to_string_lossy().to_string(),
            mode: "original".into(),
            template: "playlist".into(),
            ..Default::default()
        };
        let plan = crate::audio_export::plan_audio_export(&db, &req).unwrap();
        assert_eq!(plan.entries.len(), 1);
        let e = &plan.entries[0];
        assert_eq!(e.src_kind, "ncm");
        assert!(e.orig_path.to_ascii_lowercase().ends_with(".ncm"));
        assert!(e.source_path.ends_with(".mp3"));
        assert_eq!(e.out_format, "mp3");
        assert!(e.out_ext == "mp3");
        assert!(!e.skip, "skip_reason={:?}", e.skip_reason);
        let outcomes = crate::audio_export::execute_entries(
            &plan,
            &req,
            &db.covers_dir,
            &[0],
            &|_| {},
            &AtomicBool::new(false),
        );
        assert_eq!(outcomes[0].status, "ok", "error={:?}", outcomes[0].error);
        assert_eq!(
            std::fs::metadata(&e.abs_path).unwrap().len(),
            std::fs::metadata(&e.source_path).unwrap().len()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
