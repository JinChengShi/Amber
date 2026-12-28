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

/// Extensions indexed by the scanner. Playback support depends on the decoder backend.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "wave", "ogg", "oga", "opus", "m4a", "mp4", "aac", "aiff", "aif", "ape",
    "wv", "dsf", "dff", "mka", "wma",
];

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let e = e.to_ascii_lowercase();
            AUDIO_EXTENSIONS.contains(&e.as_str())
        })
        .unwrap_or(false)
}

/// Whether Amber can currently decode this extension for playback (v0.1 backend: rodio/symphonia).
pub fn is_playable_format(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "mp3" | "flac" | "wav" | "wave" | "ogg" | "oga" | "m4a" | "mp4" | "aac" | "aiff" | "aif"
    )
}

fn is_hidden_dir(name: &str) -> bool {
    name.starts_with('.') || name == "$RECYCLE.BIN" || name == "System Volume Information"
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

fn read_track(path: &Path, covers_dir: &Path, sidecar_cache: &mut HashMap<PathBuf, Option<PathBuf>>) -> NewTrack {
    let path_str = path.to_string_lossy().to_string();
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let meta = std::fs::metadata(path).ok();
    let file_size = meta.as_ref().map(|m| m.len() as i64).unwrap_or(0);
    let mtime = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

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

    if let Ok(tagged) = lofty::read_from_path(path) {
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
            if clean(tag.get_string(ItemKey::Lyrics)).is_some() {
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

    // Sidecar cover from the same folder when there is no embedded art.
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

    NewTrack {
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
        format: ext,
        sample_rate,
        bit_depth,
        bitrate,
        channels,
        file_size,
        mtime,
        cover_key,
        has_embedded_lyrics,
    }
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
        current: String::new(),
        elapsed_ms: 0,
        message: None,
    };

    let mut sidecar_cache: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();

    for root in roots {
        let root_path = Path::new(root);
        total.root = root.clone();
        if !root_path.exists() {
            total.message = Some(format!("文件夹不存在：{root}"));
            total.phase = "error".into();
            total.elapsed_ms = started.elapsed().as_millis() as u64;
            progress(total.clone());
            // Still fall through: other roots may be valid.
            continue;
        }
        // Collect candidate audio files first so the UI can show a meaningful total.
        let mut files: Vec<PathBuf> = Vec::new();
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
            if entry.file_type().is_file() && is_audio_file(entry.path()) {
                files.push(entry.path().to_path_buf());
            }
        }
        // Stable order: by path, so album/track ordering stays predictable in progress output.
        files.sort_by(|a, b| a.to_string_lossy().to_lowercase().cmp(&b.to_string_lossy().to_lowercase()));
        total.total_found += files.len();

        let mut batch_count = 0usize;
        let tx = db.conn.unchecked_transaction()?;
        for file in &files {
            if cancel.load(Ordering::Relaxed) {
                drop(tx);
                total.phase = "cancelled".into();
                total.message = Some("扫描已取消，未完成的部分将在下次扫描补齐".into());
                total.elapsed_ms = started.elapsed().as_millis() as u64;
                progress(total.clone());
                return Ok(total);
            }
            let path_str = file.to_string_lossy().to_string();
            total.processed += 1;
            total.current = path_str.clone();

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
                }
                Some(_) => {
                    let nt = read_track(file, &db.covers_dir, &mut sidecar_cache);
                    db.upsert_track(&nt, scan_ts)?;
                    total.updated += 1;
                }
                None => {
                    let nt = read_track(file, &db.covers_dir, &mut sidecar_cache);
                    db.upsert_track(&nt, scan_ts)?;
                    total.added += 1;
                }
            }
            total.elapsed_ms = started.elapsed().as_millis() as u64;
            batch_count += 1;
            if batch_count >= 8 || total.processed == total.total_found {
                batch_count = 0;
                progress(total.clone());
            }
        }
        tx.commit()?;

        // Anything under this root that we did not see this run is flagged as missing (never deleted).
        let missing = db.mark_missing_under(root, scan_ts)?;
        total.missing += missing;
        db.set_root_scanned(root, crate::db::now_ms())?;
    }

    total.phase = "done".into();
    total.current.clear();
    total.elapsed_ms = started.elapsed().as_millis() as u64;
    progress(total.clone());
    Ok(total)
}
