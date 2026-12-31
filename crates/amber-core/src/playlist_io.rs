//! Playlist list export / import (M3U8, M3U, CSV, JSON, TXT) with cross-machine path
//! resolution, preview, duplicate detection, placeholders ("待定位") and relinking.
//!
//! Only the playlist list itself is exported/imported here; audio files are never copied,
//! moved or modified. All operations are local and perform zero network requests.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::{now_ms, Db};
use crate::models::{PendingItem, Track};

const SIGN_PREFIX: &str = "playlist_import_sig:";

// ---------------------------------------------------------------------------- public API types

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub playlist_id: Option<i64>,
    pub track_ids: Option<Vec<i64>>,
    pub name: Option<String>,
    /// m3u8 | m3u | csv | json | txt
    pub format: String,
    /// Audio root used as the base for relative paths. Empty / None = common folder of the tracks.
    pub base_dir: Option<String>,
    /// Write absolute paths instead of relative ones (M3U8 / M3U).
    #[serde(default)]
    pub absolute_paths: bool,
    /// Target file. When None the content is only returned (for the clipboard).
    pub target_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: Option<String>,
    pub file_name: String,
    pub format: String,
    pub name: String,
    pub base_dir: String,
    pub entry_count: usize,
    pub missing_count: usize,
    /// Present when no target file was requested (clipboard copy).
    pub content: Option<String>,
    pub bytes_written: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportAllRequest {
    /// m3u8 | m3u | csv | json | txt (empty defaults to m3u8)
    pub format: String,
    /// Audio root used as the base for relative paths. Empty / None = common folder per playlist.
    pub base_dir: Option<String>,
    /// Write absolute paths instead of relative ones (M3U8 / M3U).
    #[serde(default)]
    pub absolute_paths: bool,
    /// Folder that receives one file per playlist.
    pub target_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportAllResult {
    pub dir: String,
    pub format: String,
    pub exported: Vec<ExportResult>,
    /// Playlists without any tracks / placeholders (nothing to export).
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportSample {
    pub title: String,
    pub artist: String,
    pub matched: bool,
    pub missing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportFilePreview {
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub name: String,
    pub total: usize,
    pub matched: usize,
    pub pending: usize,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    pub already_imported: bool,
    pub imported_at: i64,
    pub imported_playlist_name: String,
    pub signature: String,
    /// Existing playlist with the same name (for copy / merge / replace choice).
    pub same_name_playlist_id: Option<i64>,
    pub same_name_playlist_name: Option<String>,
    pub sample: Vec<ImportSample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequestItem {
    pub path: String,
    /// Optional playlist name override (used when creating a copy).
    pub name: Option<String>,
    /// copy (default) | merge | replace
    pub mode: Option<String>,
    /// Target playlist for merge / replace (defaults to same-name playlist).
    pub playlist_id: Option<i64>,
    /// Import even when the same file content was imported before.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    pub items: Vec<ImportRequestItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub path: String,
    pub ok: bool,
    pub skipped: bool,
    pub playlist_id: Option<i64>,
    pub playlist_name: String,
    pub mode: String,
    pub added_tracks: usize,
    pub added_pending: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelinkCandidate {
    pub track_id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub path: String,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelinkEntry {
    pub pending_id: i64,
    pub title: String,
    pub artist: String,
    pub rel_path: String,
    /// matched | ambiguous | not_found
    pub status: String,
    pub track_id: Option<i64>,
    pub candidate: Option<RelinkCandidate>,
    pub candidates: Vec<RelinkCandidate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelinkPreview {
    pub entries: Vec<RelinkEntry>,
    pub matched: usize,
    pub ambiguous: usize,
    pub not_found: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelinkAssignment {
    pub pending_id: i64,
    pub track_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelinkApplyResult {
    pub resolved: usize,
    pub failed: usize,
}

// ---------------------------------------------------------------------------- path helpers

fn normalize_input_path(p: &str) -> String {
    let s = p.trim().trim_matches('"').replace('\\', "/");
    // Strip Windows verbatim prefixes: \\?\E:\Music -> E:/Music, \\?\UNC\srv\share -> //srv/share
    if let Some(rest) = s.strip_prefix("//?/UNC/").or_else(|| s.strip_prefix("//?/unc/")) {
        return format!("//{rest}");
    }
    if let Some(rest) = s.strip_prefix("//?/") {
        return rest.to_string();
    }
    s
}

fn key_path(p: &str) -> String {
    let s = normalize_input_path(p).to_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut prev_slash = false;
    for c in s.chars() {
        if c == '/' {
            if !prev_slash && !out.is_empty() {
                out.push('/');
            }
            prev_slash = true;
        } else {
            out.push(c);
            prev_slash = false;
        }
    }
    out.trim_end_matches('/').to_string()
}

/// Splits a normalized path into its root/prefix and segments.
/// `C:/Music/a.mp3` -> ("c:", ["Music","a.mp3"]); `/home/u/a.mp3` -> ("/", ["home","u","a.mp3"]);
/// `//server/share/a.mp3` -> ("//server/share", ["a.mp3"]); relative -> ("", [...]).
fn split_root(p: &str) -> (String, Vec<String>) {
    let norm = normalize_input_path(p);
    if norm.is_empty() {
        return (String::new(), Vec::new());
    }
    if let Some(rest) = norm.strip_prefix("//") {
        let mut it = rest.split('/').filter(|s| !s.is_empty());
        let server = it.next().unwrap_or("");
        let share = it.next().unwrap_or("");
        let root = format!("//{server}/{share}");
        let segs = it.filter(|s| !s.is_empty() && *s != ".").map(String::from).collect();
        return (root, segs);
    }
    if norm.starts_with('/') {
        let segs = norm
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .map(String::from)
            .collect();
        return ("/".into(), segs);
    }
    let bytes = norm.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let root = norm[..2].to_lowercase();
        let segs = norm[2..]
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .map(String::from)
            .collect();
        return (root, segs);
    }
    let segs = norm
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .map(String::from)
        .collect();
    (String::new(), segs)
}

fn is_absolute_path(p: &str) -> bool {
    let (root, _) = split_root(p);
    !root.is_empty()
}

fn join_paths(base: &str, rel: &str) -> String {
    let b = normalize_input_path(base);
    let r = normalize_input_path(rel);
    if r.starts_with('/') || (r.len() >= 2 && r.as_bytes()[1] == b':') || r.starts_with("//") {
        return r;
    }
    if b.is_empty() {
        return r;
    }
    format!("{}/{}", b.trim_end_matches('/'), r.trim_start_matches('/'))
}

/// Relative path from `base` to `target`, always using `/`. Falls back to the absolute target
/// path when the two live on different drives / roots.
fn relative_to(base: &str, target: &str) -> (String, bool) {
    let t = normalize_input_path(target);
    if base.trim().is_empty() {
        return (t, false);
    }
    let (b_root, b_segs) = split_root(base);
    let (t_root, t_segs) = split_root(&t);
    if b_root.to_lowercase() != t_root.to_lowercase() {
        return (t, false);
    }
    let mut common = 0usize;
    while common < b_segs.len()
        && common < t_segs.len()
        && b_segs[common].eq_ignore_ascii_case(&t_segs[common])
    {
        common += 1;
    }
    if common < b_segs.len() {
        let mut out: Vec<String> = Vec::new();
        for _ in common..b_segs.len() {
            out.push("..".into());
        }
        for s in &t_segs[common..] {
            out.push(s.clone());
        }
        return (out.join("/"), true);
    }
    let rel = t_segs[common..].join("/");
    if rel.is_empty() {
        (t, false)
    } else {
        (rel, true)
    }
}

fn common_base(paths: &[String]) -> String {
    let mut dirs: Vec<(String, Vec<String>)> = Vec::new();
    for p in paths {
        let norm = normalize_input_path(p);
        let (root, segs) = split_root(&norm);
        if segs.is_empty() {
            continue;
        }
        // Drop the file name segment.
        dirs.push((root, segs[..segs.len() - 1].to_vec()));
    }
    let Some((first_root, first_segs)) = dirs.first().cloned() else {
        return String::new();
    };
    let root_l = first_root.to_lowercase();
    if dirs.iter().any(|(r, _)| r.to_lowercase() != root_l) {
        return String::new();
    }
    let mut common = first_segs.len();
    for (_, segs) in dirs.iter().skip(1) {
        let mut k = 0usize;
        while k < common && k < segs.len() && first_segs[k].eq_ignore_ascii_case(&segs[k]) {
            k += 1;
        }
        common = k;
    }
    let prefix = &first_segs[..common];
    if first_root.is_empty() {
        return prefix.join("/");
    }
    if prefix.is_empty() {
        return match first_root.as_str() {
            "/" => "/".into(),
            r if r.starts_with("//") => format!("{r}/"),
            r => format!("{r}/"),
        };
    }
    format!("{}/{}", first_root.trim_end_matches('/'), prefix.join("/"))
}

pub fn sanitize_file_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
            out.push('_');
        } else {
            out.push(c);
        }
    }
    let trimmed = out.trim().trim_end_matches('.').trim();
    let mut s: String = trimmed.chars().take(80).collect();
    if s.is_empty() {
        s = "歌单".into();
    }
    // Reserved Windows device names.
    let upper = s.to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    if reserved.contains(&upper.as_str()) {
        s.push('_');
    }
    s
}

fn extension_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

fn file_stem_name(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .and_then(|e| e.to_str())
        .map(String::from)
        .unwrap_or_else(|| "导入的歌单".into())
}

fn format_extension(format: &str) -> &'static str {
    match format {
        "m3u" => "m3u",
        "csv" => "csv",
        "json" => "json",
        "txt" => "txt",
        _ => "m3u8",
    }
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

// ---------------------------------------------------------------------------- export

struct ExportRow {
    title: String,
    artist: String,
    album: String,
    duration_ms: i64,
    format: String,
    sample_rate: i32,
    bit_depth: i32,
    rel_path: String,
    abs_path: String,
    file_size: i64,
    missing: bool,
    /// True when the row came from a placeholder (no reliable absolute path).
    placeholder: bool,
}

fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn txt_line(idx: usize, r: &ExportRow) -> String {
    let who = match (r.artist.as_str(), r.title.as_str()) {
        ("", t) => t.to_string(),
        (a, "") => a.to_string(),
        (a, t) => format!("{a} - {t}"),
    };
    let dur = {
        let total = (r.duration_ms / 1000).max(0);
        format!("{:02}:{:02}", total / 60, total % 60)
    };
    let album = if r.album.is_empty() { String::new() } else { format!(" · {}", r.album) };
    let flag = if r.missing { " [缺失]" } else { "" };
    format!("{:02}. {}{} — {}{}", idx + 1, who, dur, album, flag)
}

fn pending_marker_json(r: &ExportRow) -> String {
    json!({
        "title": r.title,
        "artist": r.artist,
        "album": r.album,
        "durationMs": r.duration_ms,
        "format": r.format,
        "relativePath": r.rel_path,
        "absolutePath": r.abs_path,
    })
    .to_string()
}

fn build_export_content(
    format: &str,
    name: &str,
    base_dir: &str,
    absolute_paths: bool,
    rows: &[ExportRow],
) -> String {
    match format {
        "txt" => {
            let total_ms: i64 = rows.iter().map(|r| r.duration_ms.max(0)).sum();
            let total_min = total_ms / 60000;
            let mut out = format!(
                "《{}》 — 共 {} 首 · 约 {} 分钟\n此文件仅供人阅读，不能导入；请使用 M3U8 / JSON / CSV 分享或备份。\n\n",
                name,
                rows.len(),
                total_min
            );
            for (i, r) in rows.iter().enumerate() {
                out.push_str(&txt_line(i, r));
                out.push('\n');
            }
            if rows.iter().any(|r| r.missing) {
                out.push_str(&format!(
                    "\n缺失标记：{} 首（未在曲库或磁盘上找到）\n",
                    rows.iter().filter(|r| r.missing).count()
                ));
            }
            out
        }
        "json" => {
            let entries: Vec<Value> = rows
                .iter()
                .map(|r| {
                    json!({
                        "relative_path": r.rel_path,
                        "absolute_path": r.abs_path,
                        "title": r.title,
                        "artist": r.artist,
                        "album": r.album,
                        "duration_ms": r.duration_ms,
                        "file_size": r.file_size,
                        "format": r.format,
                        "missing": r.missing,
                    })
                })
                .collect();
            let doc = json!({
                "amber_playlist_version": 1,
                "name": name,
                "exported_at": chrono::Utc::now().to_rfc3339(),
                "base": base_dir,
                "entries": entries,
            });
            serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".into()) + "\n"
        }
        "csv" => {
            let mut out = String::new();
            out.push_str("序号,曲名,艺人,专辑,时长(秒),格式,采样率,位深,相对路径\r\n");
            for (i, r) in rows.iter().enumerate() {
                let fields = [
                    (i + 1).to_string(),
                    r.title.clone(),
                    r.artist.clone(),
                    r.album.clone(),
                    ((r.duration_ms.max(0) + 500) / 1000).to_string(),
                    r.format.clone(),
                    r.sample_rate.to_string(),
                    r.bit_depth.to_string(),
                    r.rel_path.clone(),
                ];
                let line = fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(",");
                out.push_str(&line);
                out.push_str("\r\n");
            }
            out
        }
        _ => {
            // m3u8 / m3u
            let ext = if format == "m3u" { "M3U" } else { "M3U8" };
            let mut out = String::new();
            out.push_str("#EXTM3U\n");
            out.push_str(&format!("#PLAYLIST:{}\n", name.replace(['\r', '\n'], " ")));
            out.push_str(&format!(
                "# 琥珀 Amber 歌单列表（{}）· 仅包含列表，不包含音频文件。相对路径基准：{}\n",
                ext,
                if base_dir.is_empty() { "（无）" } else { base_dir }
            ));
            let missing_total = rows.iter().filter(|r| r.missing).count();
            if missing_total > 0 {
                out.push_str(&format!("# 缺失曲目 {} 首，以 #AMBER-PENDING 注释标记\n", missing_total));
            }
            for r in rows {
                if r.missing {
                    out.push_str("#AMBER-PENDING:");
                    out.push_str(&pending_marker_json(r));
                    out.push('\n');
                    let who = match (r.artist.as_str(), r.title.as_str()) {
                        ("", t) => t.to_string(),
                        (a, t) => format!("{a} - {t}"),
                    };
                    out.push_str(&format!("# 缺失: {}\n", who.replace(['\r', '\n'], " ")));
                    continue;
                }
                let who = match (r.artist.as_str(), r.title.as_str()) {
                    ("", t) => t.to_string(),
                    (a, "") => a.to_string(),
                    (a, t) => format!("{a} - {t}"),
                };
                let secs = (r.duration_ms.max(0) + 500) / 1000;
                out.push_str(&format!("#EXTINF:{}, {}\n", secs, who.replace(['\r', '\n'], " ")));
                let p = if absolute_paths { r.abs_path.clone() } else { r.rel_path.clone() };
                out.push_str(&p.replace('\\', "/"));
                out.push('\n');
            }
            out
        }
    }
}

pub fn export_playlist(db: &Db, req: &ExportRequest) -> Result<ExportResult> {
    let format = {
        let f = req.format.trim().trim_start_matches('.').to_lowercase();
        match f.as_str() {
            "m3u8" | "m3u" | "csv" | "json" | "txt" => f,
            _ => return Err(anyhow!("不支持的导出格式：{}", req.format)),
        }
    };

    // Collect tracks + placeholders, preserving order.
    let mut tracks: Vec<Track> = Vec::new();
    let mut pendings: Vec<PendingItem> = Vec::new();
    let mut name = req.name.clone().unwrap_or_default();
    if let Some(pid) = req.playlist_id {
        let detail = db.playlist_detail(pid)?.ok_or_else(|| anyhow!("歌单不存在"))?;
        if name.trim().is_empty() {
            name = detail.playlist.name.clone();
        }
        tracks = detail.tracks;
        pendings = detail.pending;
    } else if let Some(ids) = &req.track_ids {
        for id in ids {
            if let Some(t) = db.track_by_id(*id)? {
                tracks.push(t);
            }
        }
    } else {
        return Err(anyhow!("没有指定要导出的歌单或曲目"));
    }
    name = name.trim().to_string();
    if name.is_empty() {
        name = "歌单".into();
    }

    let mut warnings: Vec<String> = Vec::new();
    let track_paths: Vec<String> = tracks.iter().map(|t| t.path.clone()).collect();
    let base_dir = match req.base_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => normalize_input_path(b).trim_end_matches('/').to_string(),
        None => common_base(&track_paths),
    };

    let mut rows: Vec<ExportRow> = Vec::new();
    let mut abs_fallbacks = 0usize;
    for t in &tracks {
        let (rel, ok) = relative_to(&base_dir, &t.path);
        if !ok && !t.missing {
            abs_fallbacks += 1;
        }
        rows.push(ExportRow {
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            duration_ms: t.duration_ms,
            format: t.format.clone(),
            sample_rate: t.sample_rate,
            bit_depth: t.bit_depth,
            rel_path: rel.trim_start_matches("./").to_string(),
            abs_path: normalize_input_path(&t.path),
            file_size: t.file_size,
            missing: t.missing,
            placeholder: false,
        });
    }
    for p in &pendings {
        let abs = normalize_input_path(&p.abs_path);
        let rel = if !p.rel_path.trim().is_empty() {
            normalize_input_path(&p.rel_path)
        } else if !abs.is_empty() {
            relative_to(&base_dir, &abs).0
        } else {
            String::new()
        };
        rows.push(ExportRow {
            title: p.title.clone(),
            artist: p.artist.clone(),
            album: p.album.clone(),
            duration_ms: p.duration_ms,
            format: p.format.clone(),
            sample_rate: 0,
            bit_depth: 0,
            rel_path: rel,
            abs_path: abs,
            file_size: p.file_size,
            missing: true,
            placeholder: true,
        });
    }
    if abs_fallbacks > 0 {
        warnings.push(format!(
            "有 {} 首曲目不在所选基准目录（{}）下，已写入绝对路径；换机器后可能需要重新定位。",
            abs_fallbacks,
            if base_dir.is_empty() { "未设置" } else { &base_dir }
        ));
    }
    if rows.iter().any(|r| r.placeholder) {
        warnings.push(format!(
            "列表中有 {} 首待定位曲目，已作为缺失标记写入。",
            rows.iter().filter(|r| r.placeholder).count()
        ));
    }

    let content = build_export_content(&format, &name, &base_dir, req.absolute_paths, &rows);
    let missing_count = rows.iter().filter(|r| r.missing).count();
    let file_name = format!("{}.{}", sanitize_file_name(&name), format_extension(&format));

    let mut bytes_written = 0u64;
    let mut written_path: Option<String> = None;
    if let Some(target) = req.target_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let target_path = PathBuf::from(target);
        if let Some(parent) = target_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| anyhow!("无法创建目标文件夹：{e}"))?;
            }
        }
        // Add a BOM where Windows tools expect it.
        let mut bytes: Vec<u8> = Vec::with_capacity(content.len() + 3);
        if matches!(format.as_str(), "m3u" | "csv" | "txt") {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        bytes.extend_from_slice(content.as_bytes());
        let tmp = target_path.with_file_name(format!(
            "{}.part-{}",
            target_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("playlist"),
            std::process::id()
        ));
        std::fs::write(&tmp, &bytes).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            anyhow!("写入导出文件失败：{e}")
        })?;
        if target_path.exists() {
            std::fs::remove_file(&target_path).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                anyhow!("无法覆盖目标文件：{e}")
            })?;
        }
        std::fs::rename(&tmp, &target_path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            anyhow!("保存导出文件失败：{e}")
        })?;
        bytes_written = bytes.len() as u64;
        written_path = Some(target_path.to_string_lossy().to_string());
    }

    Ok(ExportResult {
        path: written_path,
        file_name,
        format,
        name,
        base_dir,
        entry_count: rows.len(),
        missing_count,
        content: if req.target_path.as_deref().map(str::trim).unwrap_or("").is_empty() {
            Some(content)
        } else {
            None
        },
        bytes_written,
        warnings,
    })
}

// ---------------------------------------------------------------------------- export all playlists

/// Exports 已喜欢 (liked tracks) plus every user playlist as one list file per playlist into
/// `target_dir`. Empty playlists are skipped and reported in `skipped`; duplicate names get a
/// ` (2)`, ` (3)`… suffix so nothing is overwritten.
pub fn export_all_playlists(db: &Db, req: &ExportAllRequest) -> Result<ExportAllResult> {
    let format = {
        let f = req.format.trim().trim_start_matches('.').to_lowercase();
        if f.is_empty() {
            "m3u8".to_string()
        } else {
            match f.as_str() {
                "m3u8" | "m3u" | "csv" | "json" | "txt" => f,
                _ => return Err(anyhow!("不支持的导出格式：{}", req.format)),
            }
        }
    };
    let dir_raw = req.target_dir.trim();
    if dir_raw.is_empty() {
        return Err(anyhow!("没有选择导出文件夹"));
    }
    let dir = PathBuf::from(normalize_input_path(dir_raw));
    std::fs::create_dir_all(&dir).map_err(|e| anyhow!("无法创建导出文件夹：{e}"))?;
    if !dir.is_dir() {
        return Err(anyhow!("导出位置不是文件夹"));
    }

    struct Job {
        name: String,
        playlist_id: Option<i64>,
        track_ids: Option<Vec<i64>>,
    }

    let mut jobs: Vec<Job> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    let liked = db.list_liked()?;
    if liked.is_empty() {
        skipped.push("已喜欢".into());
    } else {
        jobs.push(Job {
            name: "已喜欢".into(),
            playlist_id: None,
            track_ids: Some(liked.iter().map(|t| t.id).collect()),
        });
    }
    for p in db.list_playlists()? {
        if p.track_count == 0 && p.pending_count == 0 {
            skipped.push(p.name.clone());
        } else {
            jobs.push(Job {
                name: p.name.clone(),
                playlist_id: Some(p.id),
                track_ids: None,
            });
        }
    }

    let ext = format_extension(&format);
    let mut used: HashSet<String> = HashSet::new();
    let mut exported: Vec<ExportResult> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    for job in jobs {
        // Pick a unique file name (by base stem) before calling export_playlist so the name inside
        // the file and the file name stay in sync.
        let stem = sanitize_file_name(&job.name);
        let mut display = job.name.clone();
        let mut n = 2usize;
        let mut file_name = format!("{stem}.{ext}");
        while used.contains(&file_name.to_lowercase()) {
            display = format!("{} ({n})", job.name);
            file_name = format!("{}.{ext}", sanitize_file_name(&display));
            n += 1;
        }
        used.insert(file_name.to_lowercase());
        let target = dir.join(&file_name).to_string_lossy().to_string();
        let res = export_playlist(
            db,
            &ExportRequest {
                playlist_id: job.playlist_id,
                track_ids: job.track_ids,
                name: Some(display),
                format: format.clone(),
                base_dir: req.base_dir.clone(),
                absolute_paths: req.absolute_paths,
                target_path: Some(target),
            },
        )?;
        for w in &res.warnings {
            warnings.push(format!("《{}》{}", res.name, w));
        }
        exported.push(res);
    }

    Ok(ExportAllResult {
        dir: dir.to_string_lossy().to_string(),
        format,
        exported,
        skipped,
        warnings,
    })
}

// ---------------------------------------------------------------------------- parsing

#[derive(Debug, Clone, Default)]
struct ParsedEntry {
    path_hint: String,
    abs_hint: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: i64,
    format: String,
    missing_flag: bool,
}

#[derive(Debug, Clone, Default)]
struct ParsedPlaylist {
    format: String,
    name: String,
    base: Option<String>,
    entries: Vec<ParsedEntry>,
    warnings: Vec<String>,
}

fn decode_bytes(bytes: &[u8]) -> String {
    let text = crate::lyrics::decode_text(bytes);
    text.trim_start_matches('\u{feff}').to_string()
}

fn parse_duration_ms(s: &str) -> i64 {
    let t = s.trim();
    if let Ok(secs) = t.parse::<f64>() {
        (secs * 1000.0).round().max(0.0) as i64
    } else if let Ok(ms) = t.parse::<i64>() {
        ms.max(0)
    } else {
        0
    }
}

fn split_display(display: &str) -> (String, String) {
    let d = display.trim();
    if let Some((a, b)) = d.split_once(" - ") {
        (b.trim().to_string(), a.trim().to_string()) // (title, artist)
    } else {
        (d.to_string(), String::new())
    }
}

fn parse_m3u(text: &str, format: &str, file_stem: &str) -> ParsedPlaylist {
    let mut pl = ParsedPlaylist {
        format: format.to_string(),
        name: file_stem.to_string(),
        base: None,
        entries: Vec::new(),
        warnings: Vec::new(),
    };
    let mut extinf: Option<(i64, String, String)> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (dur, display) = match rest.split_once(',') {
                Some((a, b)) => (a.trim(), b.trim()),
                None => (rest.trim(), ""),
            };
            let (title, artist) = split_display(display);
            let dur_ms = parse_duration_ms(dur);
            extinf = Some((dur_ms, title, artist));
            continue;
        }
        if let Some(rest) = line.strip_prefix("#PLAYLIST:") {
            let n = rest.trim();
            if !n.is_empty() {
                pl.name = n.to_string();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#AMBER-PENDING:") {
            if let Ok(v) = serde_json::from_str::<Value>(rest) {
                let get_s = |keys: &[&str]| -> String {
                    for k in keys {
                        if let Some(s) = v.get(*k).and_then(|x| x.as_str()) {
                            return s.to_string();
                        }
                    }
                    String::new()
                };
                let get_i = |keys: &[&str]| -> i64 {
                    for k in keys {
                        if let Some(n) = v.get(*k).and_then(|x| x.as_i64()) {
                            return n;
                        }
                    }
                    0
                };
                pl.entries.push(ParsedEntry {
                    path_hint: get_s(&["relativePath", "relative_path"]),
                    abs_hint: get_s(&["absolutePath", "absolute_path"]),
                    title: get_s(&["title"]),
                    artist: get_s(&["artist"]),
                    album: get_s(&["album"]),
                    duration_ms: get_i(&["durationMs", "duration_ms"]),
                    format: get_s(&["format"]),
                    missing_flag: true,
                });
            }
            extinf = None;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (duration_ms, title, artist) = extinf.take().unwrap_or_default();
        let path = line.trim().trim_matches('"').to_string();
        if path.is_empty() {
            continue;
        }
        pl.entries.push(ParsedEntry {
            path_hint: path,
            abs_hint: String::new(),
            title,
            artist,
            album: String::new(),
            duration_ms,
            format: String::new(),
            missing_flag: false,
        });
    }
    pl
}

fn parse_json_playlist(text: &str, file_stem: &str) -> Result<ParsedPlaylist> {
    let v: Value = serde_json::from_str(text).map_err(|e| anyhow!("JSON 解析失败：{e}"))?;
    let obj = v.as_object().ok_or_else(|| anyhow!("JSON 歌单格式不正确（顶层应为对象）"))?;
    let version = obj
        .get("amber_playlist_version")
        .or_else(|| obj.get("amberPlaylistVersion"))
        .or_else(|| obj.get("version"))
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    if version != 1 {
        return Err(anyhow!(
            "不支持的歌单 JSON 版本：{}（当前仅支持 amber_playlist_version = 1）",
            version
        ));
    }
    let name = obj
        .get("name")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(file_stem)
        .to_string();
    let base = obj
        .get("base")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let entries_v = obj
        .get("entries")
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("JSON 歌单缺少 entries 列表"))?;
    let mut entries = Vec::new();
    for item in entries_v {
        let get_s = |keys: &[&str]| -> String {
            for k in keys {
                if let Some(s) = item.get(*k).and_then(|x| x.as_str()) {
                    if !s.is_empty() {
                        return s.to_string();
                    }
                }
            }
            String::new()
        };
        let get_i = |keys: &[&str]| -> i64 {
            for k in keys {
                if let Some(n) = item.get(*k).and_then(|x| x.as_i64()) {
                    return n;
                }
                if let Some(n) = item.get(*k).and_then(|x| x.as_f64()) {
                    return n as i64;
                }
            }
            0
        };
        let abs = get_s(&["absolute_path", "absolutePath"]);
        let rel = get_s(&["relative_path", "relativePath", "path"]);
        let title = get_s(&["title"]);
        let artist = get_s(&["artist"]);
        if rel.is_empty() && abs.is_empty() && title.is_empty() && artist.is_empty() {
            continue;
        }
        entries.push(ParsedEntry {
            path_hint: if !rel.is_empty() { rel } else { abs.clone() },
            abs_hint: abs,
            title,
            artist,
            album: get_s(&["album"]),
            duration_ms: get_i(&["duration_ms", "durationMs", "duration"]),
            format: get_s(&["format"]),
            missing_flag: item.get("missing").and_then(|x| x.as_bool()).unwrap_or(false),
        });
    }
    Ok(ParsedPlaylist {
        format: "json".into(),
        name,
        base,
        entries,
        warnings: Vec::new(),
    })
}

fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => in_quotes = true,
            ',' => {
                row.push(field.trim().to_string());
                field.clear();
            }
            '\r' => {}
            '\n' => {
                row.push(field.trim().to_string());
                field.clear();
                if row.iter().any(|x| !x.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field.trim().to_string());
        if row.iter().any(|x| !x.is_empty()) {
            rows.push(row);
        }
    }
    rows
}

fn parse_csv_playlist(text: &str, file_stem: &str) -> Result<ParsedPlaylist> {
    let rows = parse_csv_rows(text);
    if rows.is_empty() {
        return Err(anyhow!("CSV 文件是空的"));
    }
    let header = &rows[0];
    let find_col = |names: &[&str]| -> Option<usize> {
        header.iter().position(|h| {
            let hl = h.trim().to_lowercase();
            names.iter().any(|n| hl == *n)
        })
    };
    let path_col = find_col(&["相对路径", "relative_path", "relativepath", "path", "路径"]);
    let title_col = find_col(&["曲名", "title", "歌名"]);
    let artist_col = find_col(&["艺人", "artist"]);
    let album_col = find_col(&["专辑", "album"]);
    let dur_col = find_col(&["时长(秒)", "时长（秒）", "duration", "duration_sec", "duration_seconds", "duration_ms"]);
    let format_col = find_col(&["格式", "format"]);

    let (data_rows, idx_path, idx_title, idx_artist, idx_album, idx_dur, idx_format) = if let Some(pc) = path_col {
        (
            &rows[1..],
            pc,
            title_col,
            artist_col,
            album_col,
            dur_col,
            format_col,
        )
    } else {
        // Positional fallback for header-less or non-standard headers matching the PRD layout.
        let looks_like_prd = rows.iter().any(|r| r.len() >= 9)
            && (header.first().map(|s| s.contains("序号")).unwrap_or(false)
                || header.iter().any(|s| s.contains("曲名")));
        if looks_like_prd {
            let start = if header.iter().any(|s| s.contains("曲名") || s.contains("相对路径")) { 1 } else { 0 };
            (&rows[start..], 8, Some(1), Some(2), Some(3), Some(4), Some(5))
        } else {
            return Err(anyhow!("CSV 缺少“相对路径”列，无法导入"));
        }
    };
    let dur_is_ms = dur_col
        .and_then(|c| header.get(c))
        .map(|h| h.to_lowercase().contains("_ms"))
        .unwrap_or(false);
    let mut entries = Vec::new();
    for row in data_rows {
        let cell = |i: Option<usize>| -> String {
            i.and_then(|i| row.get(i)).map(|s| s.trim().to_string()).unwrap_or_default()
        };
        let path = row.get(idx_path).map(|s| s.trim().to_string()).unwrap_or_default();
        let title = cell(idx_title);
        let artist = cell(idx_artist);
        if path.is_empty() && title.is_empty() && artist.is_empty() {
            continue;
        }
        let dur_raw = cell(idx_dur);
        let duration_ms = if dur_raw.is_empty() {
            0
        } else if dur_is_ms {
            parse_duration_ms(&dur_raw)
        } else {
            parse_duration_ms(&dur_raw) // seconds by default
        };
        entries.push(ParsedEntry {
            path_hint: path,
            abs_hint: String::new(),
            title,
            artist,
            album: cell(idx_album),
            duration_ms,
            format: cell(idx_format),
            missing_flag: false,
        });
    }
    Ok(ParsedPlaylist {
        format: "csv".into(),
        name: file_stem.to_string(),
        base: None,
        entries,
        warnings: Vec::new(),
    })
}

fn read_parsed_playlist(path: &str) -> Result<ParsedPlaylist> {
    let p = Path::new(path);
    if !p.is_file() {
        return Err(anyhow!("文件不存在或无法读取"));
    }
    let bytes = std::fs::read(p).map_err(|e| anyhow!("读取文件失败：{e}"))?;
    if bytes.is_empty() {
        return Err(anyhow!("文件是空的"));
    }
    let text = decode_bytes(&bytes);
    let ext = extension_of(path);
    let stem = file_stem_name(path);
    match ext.as_str() {
        "m3u8" => Ok(parse_m3u(&text, "m3u8", &stem)),
        "m3u" => Ok(parse_m3u(&text, "m3u", &stem)),
        "json" => parse_json_playlist(&text, &stem),
        "csv" => parse_csv_playlist(&text, &stem),
        "txt" => Err(anyhow!(
            "TXT 是仅供人阅读的清单，不能导入；请使用 M3U8、JSON 或 CSV"
        )),
        _ => {
            let t = text.trim_start();
            if t.starts_with('{') {
                parse_json_playlist(&text, &stem)
            } else if t.to_uppercase().contains("#EXTM3U") || text.contains("#EXTINF") {
                Ok(parse_m3u(&text, "m3u", &stem))
            } else if text.lines().next().map(|l| l.contains(',')).unwrap_or(false) {
                parse_csv_playlist(&text, &stem)
            } else {
                Err(anyhow!("无法识别的歌单文件格式，支持 M3U8 / M3U / JSON / CSV"))
            }
        }
    }
}

// ---------------------------------------------------------------------------- matching

struct LibTrack {
    id: i64,
    title_l: String,
    artist_l: String,
    duration_ms: i64,
    file_name_l: String,
    stem_l: String,
}

struct LibIndex {
    tracks: Vec<LibTrack>,
    by_path: HashMap<String, Vec<usize>>,
    by_suffix: HashMap<String, Vec<usize>>,
    by_filename: HashMap<String, Vec<usize>>,
    by_stem: HashMap<String, Vec<usize>>,
    by_title: HashMap<String, Vec<usize>>,
}

fn norm_text(s: &str) -> String {
    let mut out = String::new();
    let mut last_space = false;
    for c in s.trim().to_lowercase().chars() {
        if c.is_whitespace() || c == '\u{3000}' {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(c);
            last_space = false;
        }
    }
    out.trim().to_string()
}

fn sanitize_stem(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut out = String::new();
    for c in lower.chars() {
        if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

impl LibIndex {
    fn build(tracks: &[Track]) -> Self {
        let mut idx = LibIndex {
            tracks: Vec::with_capacity(tracks.len()),
            by_path: HashMap::new(),
            by_suffix: HashMap::new(),
            by_filename: HashMap::new(),
            by_stem: HashMap::new(),
            by_title: HashMap::new(),
        };
        for t in tracks {
            let kp = key_path(&t.path);
            let segs: Vec<&str> = kp.split('/').filter(|s| !s.is_empty()).collect();
            let file_name_l = segs.last().copied().unwrap_or("").to_string();
            let stem_l = file_name_l
                .rsplit_once('.')
                .map(|(s, _)| s.to_string())
                .unwrap_or_else(|| file_name_l.clone());
            let title_l = norm_text(&t.title);
            let pos = idx.tracks.len();
            idx.tracks.push(LibTrack {
                id: t.id,
                title_l: title_l.clone(),
                artist_l: norm_text(&t.artist),
                duration_ms: t.duration_ms,
                file_name_l: file_name_l.clone(),
                stem_l: stem_l.clone(),
            });
            idx.by_path.entry(kp.clone()).or_default().push(pos);
            let max_len = segs.len().min(4);
            for l in 2..=max_len {
                let suffix = segs[segs.len() - l..].join("/");
                idx.by_suffix.entry(suffix).or_default().push(pos);
            }
            idx.by_filename.entry(file_name_l).or_default().push(pos);
            if !stem_l.is_empty() {
                idx.by_stem.entry(stem_l).or_default().push(pos);
            }
            if !title_l.is_empty() {
                idx.by_title.entry(title_l).or_default().push(pos);
            }
        }
        idx
    }

    fn filename_lower(entry: &ParsedEntry) -> String {
        let src = if !entry.abs_hint.is_empty() {
            &entry.abs_hint
        } else {
            &entry.path_hint
        };
        let norm = normalize_input_path(src);
        let segs: Vec<&str> = norm.split('/').filter(|s| !s.is_empty()).collect();
        segs.last().map(|s| s.to_lowercase()).unwrap_or_default()
    }

    fn suffix_candidates(&self, raw_path: &str) -> Vec<usize> {
        let norm = key_path(raw_path);
        let segs: Vec<&str> = norm.split('/').filter(|s| !s.is_empty()).collect();
        if segs.len() < 2 {
            return Vec::new();
        }
        let max_len = segs.len().min(4);
        for l in (2..=max_len).rev() {
            let suffix = segs[segs.len() - l..].join("/");
            if let Some(list) = self.by_suffix.get(&suffix) {
                if !list.is_empty() {
                    return list.clone();
                }
            }
        }
        Vec::new()
    }

    fn metadata_matches(&self, entry: &ParsedEntry) -> Vec<usize> {
        let title_l = norm_text(&entry.title);
        if title_l.is_empty() {
            return Vec::new();
        }
        let Some(list) = self.by_title.get(&title_l) else {
            return Vec::new();
        };
        let artist_l = norm_text(&entry.artist);
        let dur = entry.duration_ms;
        list.iter()
            .copied()
            .filter(|&i| self.meta_compatible(i, &artist_l, dur))
            .collect()
    }

    fn meta_compatible(&self, i: usize, artist_l: &str, dur: i64) -> bool {
        let t = &self.tracks[i];
        let art_ok = artist_l.is_empty()
            || (!t.artist_l.is_empty()
                && (t.artist_l.contains(artist_l) || artist_l.contains(&t.artist_l)));
        let dur_ok = dur <= 0 || t.duration_ms <= 0 || (t.duration_ms - dur).abs() <= 2000;
        art_ok && dur_ok
    }

    fn metadata_among(&self, cands: &[usize], entry: &ParsedEntry) -> Vec<usize> {
        let title_l = norm_text(&entry.title);
        if title_l.is_empty() {
            return Vec::new();
        }
        let artist_l = norm_text(&entry.artist);
        let dur = entry.duration_ms;
        cands
            .iter()
            .copied()
            .filter(|&i| self.tracks[i].title_l == title_l && self.meta_compatible(i, &artist_l, dur))
            .collect()
    }

    fn filename_among(&self, cands: &[usize], entry: &ParsedEntry) -> Vec<usize> {
        let fl = Self::filename_lower(entry);
        if fl.is_empty() {
            return Vec::new();
        }
        let stem = fl.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_else(|| fl.clone());
        let stem_s = sanitize_stem(&stem);
        let by_name: Vec<usize> = cands.iter().copied().filter(|&i| self.tracks[i].file_name_l == fl).collect();
        if !by_name.is_empty() {
            return by_name;
        }
        if !stem_s.is_empty() {
            return cands.iter().copied().filter(|&i| self.tracks[i].stem_l == stem_s).collect();
        }
        Vec::new()
    }

    fn resolve(&self, entry: &ParsedEntry, list_dir: &str, json_base: Option<&str>, root_override: Option<&str>) -> Vec<usize> {
        // Stage 1: exact path (relative to list / JSON base, or new root when relinking; absolute otherwise).
        let mut exact_keys: Vec<String> = Vec::new();
        let hint = entry.path_hint.trim();
        let abs_hint = entry.abs_hint.trim();
        if let Some(root) = root_override {
            if !hint.is_empty() {
                let p = if is_absolute_path(hint) { hint.to_string() } else { join_paths(root, hint) };
                exact_keys.push(key_path(&p));
            }
            if !abs_hint.is_empty() {
                exact_keys.push(key_path(abs_hint));
            }
        } else {
            let base = if let Some(b) = json_base {
                let b2 = normalize_input_path(b);
                if is_absolute_path(&b2) {
                    b2
                } else {
                    join_paths(list_dir, &b2)
                }
            } else {
                list_dir.to_string()
            };
            if !hint.is_empty() {
                let p = if is_absolute_path(hint) { hint.to_string() } else { join_paths(&base, hint) };
                exact_keys.push(key_path(&p));
            }
            if !abs_hint.is_empty() {
                exact_keys.push(key_path(abs_hint));
            }
        }
        let mut cands: Vec<usize> = Vec::new();
        for k in &exact_keys {
            if let Some(list) = self.by_path.get(k) {
                for &i in list {
                    if !cands.contains(&i) {
                        cands.push(i);
                    }
                }
            }
        }
        if cands.len() == 1 {
            return cands;
        }

        // Stage 2: suffix match (last N segments, ignoring separators and case).
        let mut dstage = if !cands.is_empty() { cands.clone() } else { Vec::new() };
        if cands.is_empty() {
            if !hint.is_empty() {
                dstage = self.suffix_candidates(hint);
            }
            if dstage.is_empty() && !abs_hint.is_empty() {
                dstage = self.suffix_candidates(abs_hint);
            }
        }
        // Stage 3: metadata (title + artist + duration ±2s).
        if dstage.is_empty() {
            dstage = self.metadata_matches(entry);
        }
        // Stage 4: file name (tolerating sanitized illegal characters).
        if dstage.is_empty() {
            let fl = Self::filename_lower(entry);
            let stem = fl.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_else(|| fl.clone());
            let stem_s = sanitize_stem(&stem);
            if !fl.is_empty() {
                dstage = self.by_filename.get(&fl).cloned().unwrap_or_default();
            }
            if dstage.is_empty() && !stem_s.is_empty() {
                dstage = self.by_stem.get(&stem_s).cloned().unwrap_or_default();
            }
        }
        if dstage.len() <= 1 {
            return dstage;
        }

        // Disambiguate with metadata, then with the exact file name.
        let meta = self.metadata_among(&dstage, entry);
        if meta.len() == 1 {
            return meta;
        }
        if meta.len() > 1 {
            return meta;
        }
        let fname = self.filename_among(&dstage, entry);
        if !fname.is_empty() {
            return fname;
        }
        dstage
    }
}

/// Resolves parsed entries to library track ids (or placeholders) using the four-stage order.
struct ResolvedImport {
    track_ids: Vec<i64>,
    pending: Vec<PendingItem>,
}

fn resolve_parsed(
    _db: &Db,
    idx: &LibIndex,
    parsed: &ParsedPlaylist,
    list_path: &str,
    base_position: i64,
) -> ResolvedImport {
    let list_dir = Path::new(list_path)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut track_ids: Vec<i64> = Vec::new();
    let mut pending: Vec<PendingItem> = Vec::new();
    let mut seen_tracks: HashSet<i64> = HashSet::new();
    for (i, entry) in parsed.entries.iter().enumerate() {
        let cands = idx.resolve(entry, &list_dir, parsed.base.as_deref(), None);
        let picked = if cands.len() == 1 {
            Some(idx.tracks[cands[0]].id)
        } else if cands.is_empty() {
            None
        } else {
            // Ambiguous: prefer the entry's metadata if it singles one out.
            let meta = idx.metadata_among(&cands, entry);
            if meta.len() == 1 {
                Some(idx.tracks[meta[0]].id)
            } else {
                None
            }
        };
        if let Some(tid) = picked {
            if seen_tracks.insert(tid) {
                track_ids.push(tid);
            }
        } else {
            let mut p = PendingItem {
                id: 0,
                playlist_id: 0,
                position: base_position + i as i64,
                rel_path: if is_absolute_path(&entry.path_hint) { String::new() } else { normalize_input_path(&entry.path_hint) },
                abs_path: if !entry.abs_hint.is_empty() {
                    normalize_input_path(&entry.abs_hint)
                } else if is_absolute_path(&entry.path_hint) {
                    normalize_input_path(&entry.path_hint)
                } else {
                    String::new()
                },
                title: entry.title.clone(),
                artist: entry.artist.clone(),
                album: entry.album.clone(),
                duration_ms: entry.duration_ms,
                file_size: 0,
                format: entry.format.clone(),
            };
            if p.title.is_empty() && p.artist.is_empty() {
                // Fall back to the file name so the placeholder is still recognizable.
                let segs: Vec<&str> = p.rel_path.split('/').filter(|s| !s.is_empty()).collect();
                if let Some(f) = segs.last() {
                    p.title = f.to_string();
                }
            }
            pending.push(p);
        }
    }
    ResolvedImport {
        track_ids,
        pending,
    }
}

fn read_signature(db: &Db, sig: &str) -> Option<(i64, String, i64)> {
    let raw = db.get_setting(&format!("{SIGN_PREFIX}{sig}")).ok().flatten()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    let pid = v.get("playlistId").and_then(|x| x.as_i64()).unwrap_or(0);
    let name = v.get("playlistName").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let at = v.get("importedAt").and_then(|x| x.as_i64()).unwrap_or(0);
    Some((pid, name, at))
}

fn write_signature(db: &Db, sig: &str, playlist_id: i64, playlist_name: &str, file_name: &str) {
    let v = json!({
        "playlistId": playlist_id,
        "playlistName": playlist_name,
        "fileName": file_name,
        "importedAt": now_ms(),
    });
    let _ = db.set_setting(&format!("{SIGN_PREFIX}{sig}"), &v.to_string());
}

fn file_signature(path: &str) -> Result<(Vec<u8>, String)> {
    let bytes = std::fs::read(path).map_err(|e| anyhow!("读取文件失败：{e}"))?;
    let sig = fnv1a_hex(&bytes);
    Ok((bytes, sig))
}

// ---------------------------------------------------------------------------- preview / import

pub fn preview_import(db: &Db, paths: &[String]) -> Vec<ImportFilePreview> {
    let tracks = db.all_tracks_for_match().unwrap_or_default();
    let idx = LibIndex::build(&tracks);
    let playlists = db.list_playlists().unwrap_or_default();
    paths
        .iter()
        .map(|path| {
            let file_name = Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(path)
                .to_string();
            let mut preview = ImportFilePreview {
                path: path.clone(),
                file_name,
                ..Default::default()
            };
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(e) => {
                    preview.error = Some(format!("无法读取文件：{e}"));
                    return preview;
                }
            };
            if bytes.is_empty() {
                preview.error = Some("文件是空的".into());
                return preview;
            }
            preview.signature = fnv1a_hex(&bytes);
            let parsed = match read_parsed_playlist(path) {
                Ok(p) => p,
                Err(e) => {
                    preview.error = Some(e.to_string());
                    return preview;
                }
            };
            preview.format = parsed.format.clone();
            let stem = file_stem_name(path);
            let name = if parsed.name.trim().is_empty() { stem } else { parsed.name.trim().to_string() };
            preview.name = name.clone();
            preview.total = parsed.entries.len();
            preview.warnings = parsed.warnings.clone();
            if parsed.entries.is_empty() {
                preview.warnings.push("列表中没有任何曲目".into());
            }
            let list_dir = Path::new(path)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let mut matched = 0usize;
            for (i, entry) in parsed.entries.iter().enumerate() {
                let cands = idx.resolve(entry, &list_dir, parsed.base.as_deref(), None);
                let picked = if cands.len() == 1 {
                    Some(idx.tracks[cands[0]].id)
                } else if cands.len() > 1 {
                    let meta = idx.metadata_among(&cands, entry);
                    if meta.len() == 1 { Some(idx.tracks[meta[0]].id) } else { None }
                } else {
                    None
                };
                let ok = picked.is_some();
                if ok {
                    matched += 1;
                }
                if i < 8 {
                    let title = if entry.title.is_empty() {
                        Path::new(&entry.path_hint)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("（未知曲目）")
                            .to_string()
                    } else {
                        entry.title.clone()
                    };
                    preview.sample.push(ImportSample {
                        title,
                        artist: entry.artist.clone(),
                        matched: ok,
                        missing: entry.missing_flag || !ok,
                    });
                }
            }
            preview.matched = matched;
            preview.pending = parsed.entries.len() - matched;
            if preview.pending > 0 {
                preview.warnings.push(format!(
                    "有 {} 首没有在曲库中找到，将保留为“待定位”，可稍后重新定位文件夹",
                    preview.pending
                ));
            }
            if let Some((pid, pname, at)) = read_signature(db, &preview.signature) {
                preview.already_imported = true;
                preview.imported_at = at;
                preview.imported_playlist_name = if pname.is_empty() {
                    playlists
                        .iter()
                        .find(|p| p.id == pid)
                        .map(|p| p.name.clone())
                        .unwrap_or_default()
                } else {
                    pname
                };
            }
            if let Some(existing) = playlists.iter().find(|p| p.name == name) {
                preview.same_name_playlist_id = Some(existing.id);
                preview.same_name_playlist_name = Some(existing.name.clone());
            }
            preview
        })
        .collect()
}

fn unique_playlist_name(db: &Db, wanted: &str) -> String {
    let base = wanted.trim();
    let base = if base.is_empty() { "导入的歌单" } else { base };
    let existing: HashSet<String> = db
        .list_playlists()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.name)
        .collect();
    if !existing.contains(base) {
        return base.to_string();
    }
    for n in 2..10_000 {
        let cand = format!("{base} ({n})");
        if !existing.contains(&cand) {
            return cand;
        }
    }
    format!("{base} ({})", now_ms())
}

pub fn import_files(db: &Db, req: &ImportRequest) -> Vec<ImportOutcome> {
    let tracks = db.all_tracks_for_match().unwrap_or_default();
    let idx = LibIndex::build(&tracks);
    let mut outcomes = Vec::new();
    for item in &req.items {
        let path = item.path.trim().to_string();
        let mut outcome = ImportOutcome {
            path: path.clone(),
            mode: item.mode.clone().unwrap_or_else(|| "copy".into()),
            ..Default::default()
        };
        let (_bytes, sig) = match file_signature(&path) {
            Ok(v) => v,
            Err(e) => {
                outcome.message = e.to_string();
                outcomes.push(outcome);
                continue;
            }
        };
        match read_parsed_playlist(&path) {
            Ok(parsed) => {
                let existing_sig = read_signature(db, &sig);
                if existing_sig.is_some() && !item.force {
                    outcome.ok = true;
                    outcome.skipped = true;
                    let (_, pname, _) = existing_sig.unwrap();
                    outcome.message = if pname.is_empty() {
                        "这个文件之前已经导入过".into()
                    } else {
                        format!("这个文件之前已经导入过（《{}》）", pname)
                    };
                    outcomes.push(outcome);
                    continue;
                }
                let playlists = db.list_playlists().unwrap_or_default();
                let parsed_name = {
                    let n = parsed.name.trim();
                    if n.is_empty() { file_stem_name(&path) } else { n.to_string() }
                };
                let wanted_name = item
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or(parsed_name);
                let mode = outcome.mode.clone();
                let base_pos = 0i64;
                let resolved = resolve_parsed(db, &idx, &parsed, &path, base_pos);
                let result: Result<(i64, String, usize, usize)> = match mode.as_str() {
                    "merge" | "replace" => {
                        let target = if let Some(pid) = item.playlist_id {
                            playlists.iter().find(|p| p.id == pid).map(|p| (p.id, p.name.clone()))
                        } else {
                            playlists.iter().find(|p| p.name == wanted_name).map(|p| (p.id, p.name.clone()))
                        };
                        if let Some((pid, pname)) = target {
                            let base = {
                                // Append pending after existing content for merges.
                                if mode == "merge" {
                                    let detail = db.playlist_detail(pid).ok().flatten();
                                    detail
                                        .map(|d| (d.tracks.len() + d.pending.len()) as i64)
                                        .unwrap_or(0)
                                } else {
                                    0
                                }
                            };
                            let re_resolved = resolve_parsed(db, &idx, &parsed, &path, base);
                            if mode == "merge" {
                                match db.merge_playlist_contents(pid, &re_resolved.track_ids, &re_resolved.pending) {
                                    Ok((a, p)) => Ok((pid, pname, a, p)),
                                    Err(e) => Err(e),
                                }
                            } else {
                                match db.replace_playlist_contents(pid, &re_resolved.track_ids, &re_resolved.pending) {
                                    Ok((a, p)) => Ok((pid, pname, a, p)),
                                    Err(e) => Err(e),
                                }
                            }
                        } else {
                            Err(anyhow!("找不到要{}的同名歌单，请改用“导入为副本”", if mode == "merge" { "合并" } else { "替换" }))
                        }
                    }
                    "copy" | "" => {
                        let name = unique_playlist_name(db, &wanted_name);
                        match db.create_playlist_with_contents(&name, &resolved.track_ids, &resolved.pending) {
                            Ok(pid) => Ok((pid, name, resolved.track_ids.len(), resolved.pending.len())),
                            Err(e) => Err(e),
                        }
                    }
                    other => Err(anyhow!("未知的导入方式：{other}")),
                };
                match result {
                    Ok((pid, pname, added, pending_n)) => {
                        write_signature(db, &sig, pid, &pname, &outcome_file_name(&path));
                        outcome.ok = true;
                        outcome.playlist_id = Some(pid);
                        outcome.playlist_name = pname.clone();
                        outcome.added_tracks = added;
                        outcome.added_pending = pending_n;
                        outcome.message = if mode == "merge" {
                            format!("已合并进《{}》：新增 {} 首", pname, added)
                        } else if mode == "replace" {
                            format!("已替换《{}》：{} 首", pname, added)
                        } else if pending_n > 0 {
                            format!("已导入为《{}》：{} 首（{} 首待定位）", pname, added, pending_n)
                        } else {
                            format!("已导入为《{}》：{} 首", pname, added)
                        };
                    }
                    Err(e) => {
                        outcome.message = e.to_string();
                    }
                }
            }
            Err(e) => {
                outcome.message = e.to_string();
            }
        }
        outcomes.push(outcome);
    }
    outcomes
}

fn outcome_file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string()
}

// ---------------------------------------------------------------------------- relink

fn pending_to_entry(p: &PendingItem) -> ParsedEntry {
    let (path_hint, abs_hint) = if !p.rel_path.trim().is_empty() {
        (p.rel_path.clone(), p.abs_path.clone())
    } else {
        (p.abs_path.clone(), p.abs_path.clone())
    };
    ParsedEntry {
        path_hint,
        abs_hint,
        title: p.title.clone(),
        artist: p.artist.clone(),
        album: p.album.clone(),
        duration_ms: p.duration_ms,
        format: p.format.clone(),
        missing_flag: true,
    }
}

fn candidate_from_track(t: &Track) -> RelinkCandidate {
    RelinkCandidate {
        track_id: t.id,
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        path: t.path.clone(),
        duration_ms: t.duration_ms,
    }
}

pub fn relink_preview(db: &Db, playlist_id: i64, root_dir: &str) -> Result<RelinkPreview> {
    let root = normalize_input_path(root_dir);
    if root.trim().is_empty() {
        return Err(anyhow!("请选择用于重新定位的文件夹"));
    }
    if !Path::new(&root).is_dir() {
        return Err(anyhow!("不是有效的文件夹：{}", root));
    }
    let pending = db.playlist_pending(playlist_id)?;
    let tracks = db.all_tracks_for_match()?;
    let idx = LibIndex::build(&tracks);
    let by_id: HashMap<i64, &Track> = tracks.iter().map(|t| (t.id, t)).collect();
    let mut out = RelinkPreview::default();
    for p in &pending {
        let entry = pending_to_entry(p);
        // For relink the new root replaces the original list directory / JSON base.
        let cands = idx.resolve(&entry, &root, None, Some(&root));
        let mut rel = RelinkEntry {
            pending_id: p.id,
            title: if p.title.is_empty() {
                Path::new(&p.rel_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("（未知曲目）")
                    .to_string()
            } else {
                p.title.clone()
            },
            artist: p.artist.clone(),
            rel_path: p.rel_path.clone(),
            ..Default::default()
        };
        if cands.len() == 1 {
            let tid = idx.tracks[cands[0]].id;
            if let Some(t) = by_id.get(&tid) {
                rel.status = "matched".into();
                rel.track_id = Some(tid);
                rel.candidate = Some(candidate_from_track(t));
            }
        } else if cands.len() > 1 {
            rel.status = "ambiguous".into();
            for &i in cands.iter().take(12) {
                let tid = idx.tracks[i].id;
                if let Some(t) = by_id.get(&tid) {
                    rel.candidates.push(candidate_from_track(t));
                }
            }
        } else {
            rel.status = "not_found".into();
        }
        match rel.status.as_str() {
            "matched" => out.matched += 1,
            "ambiguous" => out.ambiguous += 1,
            _ => out.not_found += 1,
        }
        out.entries.push(rel);
    }
    Ok(out)
}

pub fn relink_apply(db: &Db, playlist_id: i64, assignments: &[RelinkAssignment]) -> Result<RelinkApplyResult> {
    let allowed: HashSet<i64> = db.playlist_pending(playlist_id)?.into_iter().map(|p| p.id).collect();
    let mut resolved = 0usize;
    let mut failed = 0usize;
    for a in assignments {
        if !allowed.contains(&a.pending_id) {
            failed += 1;
            continue;
        }
        match db.resolve_pending_item(a.pending_id, a.track_id) {
            Ok(true) => resolved += 1,
            _ => failed += 1,
        }
    }
    Ok(RelinkApplyResult { resolved, failed })
}

// ---------------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewTrack;

    fn tmp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "amber-io-{}-{}-{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_fake_audio(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, b"not-a-real-audio-file").unwrap();
    }

    fn add_track(db: &Db, base: &Path, rel: &str, title: &str, artist: &str, album: &str, dur_ms: i64) -> i64 {
        let full = base.join(rel);
        write_fake_audio(&full);
        let path = full.to_string_lossy().to_string();
        let filename = full.file_name().unwrap().to_string_lossy().to_string();
        let nt = NewTrack {
            path,
            filename,
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: artist.into(),
            track_no: 0,
            disc_no: 0,
            year: 0,
            genre: String::new(),
            duration_ms: dur_ms,
            format: "flac".into(),
            sample_rate: 44100,
            bit_depth: 16,
            bitrate: 0,
            channels: 2,
            file_size: 20,
            mtime: 0,
            cover_key: None,
            has_embedded_lyrics: false,
            play_path: String::new(),
            src_kind: String::new(),
        };
        db.upsert_track(&nt, 1).unwrap()
    }

    #[test]
    fn export_import_roundtrip_m3u8_json_csv() {
        let dir = tmp_dir("roundtrip");
        let music = dir.join("music");
        let db = Db::open(&dir.join("data")).unwrap();
        let ids = vec![
            add_track(&db, &music, "周杰伦/范特西/01 爱在西元前.flac", "爱在西元前", "周杰伦", "范特西", 234_000),
            add_track(&db, &music, "A-Lin/天生歌姬/02 给我一个理由忘记.flac", "给我一个理由忘记", "A-Lin", "天生歌姬", 300_000),
            add_track(&db, &music, "Divers/Album, Vol. 1/03 Hello (Live).mp3", "Hello (Live)", "Divers", "Album, Vol. 1", 210_000),
        ];
        let pid = db.create_playlist("我的测试歌单").unwrap();
        assert_eq!(db.add_to_playlist(pid, &ids).unwrap(), 3);

        for fmt in ["m3u8", "json", "csv"] {
            let out_path = dir.join(format!("out.{fmt}")).to_string_lossy().to_string();
            let res = export_playlist(
                &db,
                &ExportRequest {
                    playlist_id: Some(pid),
                    format: fmt.into(),
                    base_dir: Some(music.to_string_lossy().to_string()),
                    target_path: Some(out_path.clone()),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(res.entry_count, 3, "{fmt}");
            assert_eq!(res.missing_count, 0, "{fmt}");
            assert!(Path::new(&out_path).exists(), "{fmt}");
            let parsed = read_parsed_playlist(&out_path).unwrap();
            assert_eq!(parsed.entries.len(), 3, "{fmt}");
            assert!(!parsed.entries[0].path_hint.contains(':'), "{fmt} 应写相对路径");

            // Import into a fresh database with the same audio folder at a different drive-less root:
            // simulate another machine by putting the list file elsewhere and copying audio to new root.
            let dir2 = tmp_dir(&format!("roundtrip-{fmt}"));
            let music2 = dir2.join("newroot");
            copy_tree(&music, &music2);
            let db2 = Db::open(&dir2.join("data")).unwrap();
            // Add tracks in a different order to ensure list order drives import order.
            let all = db2.all_tracks_for_match();
            assert!(all.is_ok());
            let _ = add_track(&db2, &music2, "Divers/Album, Vol. 1/03 Hello (Live).mp3", "Hello (Live)", "Divers", "Album, Vol. 1", 210_000);
            add_track(&db2, &music2, "A-Lin/天生歌姬/02 给我一个理由忘记.flac", "给我一个理由忘记", "A-Lin", "天生歌姬", 300_000);
            add_track(&db2, &music2, "周杰伦/范特西/01 爱在西元前.flac", "爱在西元前", "周杰伦", "范特西", 234_000);
            let list2 = dir2.join(format!("moved.{fmt}"));
            std::fs::copy(&out_path, &list2).unwrap();
            let outcomes = import_files(
                &db2,
                &ImportRequest {
                    items: vec![ImportRequestItem {
                        path: list2.to_string_lossy().to_string(),
                        ..Default::default()
                    }],
                },
            );
            assert!(outcomes[0].ok, "{fmt}: {}", outcomes[0].message);
            assert_eq!(outcomes[0].added_tracks, 3, "{fmt}");
            let new_pid = outcomes[0].playlist_id.unwrap();
            let detail = db2.playlist_detail(new_pid).unwrap().unwrap();
            let titles: Vec<String> = detail.tracks.iter().map(|t| t.title.clone()).collect();
            assert_eq!(titles, vec!["爱在西元前", "给我一个理由忘记", "Hello (Live)"], "{fmt} 顺序应与导出前一致");

            // Duplicate detection: importing the same file again is skipped unless forced.
            let again = import_files(
                &db2,
                &ImportRequest {
                    items: vec![ImportRequestItem {
                        path: list2.to_string_lossy().to_string(),
                        ..Default::default()
                    }],
                },
            );
            assert!(again[0].skipped, "{fmt} 第二次导入应提示已导入过");
        }
    }

    fn copy_tree(src: &Path, dst: &Path) {
        for entry in walkdir::WalkDir::new(src) {
            let entry = entry.unwrap();
            let rel = entry.path().strip_prefix(src).unwrap();
            let target = dst.join(rel);
            if entry.file_type().is_dir() {
                std::fs::create_dir_all(&target).unwrap();
            } else {
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).unwrap();
                }
                std::fs::copy(entry.path(), &target).unwrap();
            }
        }
    }

    #[test]
    fn import_pending_and_relink() {
        let dir = tmp_dir("pending");
        let music = dir.join("music");
        let db = Db::open(&dir.join("data")).unwrap();
        add_track(&db, &music, "Artist/Album/01 One.flac", "One", "Artist", "Album", 200_000);
        add_track(&db, &music, "Artist/Album/02 Two.flac", "Two", "Artist", "Album", 210_000);

        let list_path = dir.join("list.m3u8");
        std::fs::write(
            &list_path,
            "#EXTM3U\n#PLAYLIST:迁移测试\n#EXTINF:200,Artist - One\nArtist/Album/01 One.flac\n#EXTINF:210,Artist - Two\nArtist/Album/02 Two.flac\n#EXTINF:230,Artist - Three\nArtist/Album/03 Three.flac\n",
        )
        .unwrap();
        let preview = preview_import(&db, &[list_path.to_string_lossy().to_string()]);
        assert_eq!(preview[0].total, 3);
        assert_eq!(preview[0].matched, 2);
        assert_eq!(preview[0].pending, 1);

        let outcomes = import_files(
            &db,
            &ImportRequest {
                items: vec![ImportRequestItem {
                    path: list_path.to_string_lossy().to_string(),
                    ..Default::default()
                }],
            },
        );
        assert!(outcomes[0].ok, "{}", outcomes[0].message);
        assert_eq!(outcomes[0].added_tracks, 2);
        assert_eq!(outcomes[0].added_pending, 1);
        let pid = outcomes[0].playlist_id.unwrap();
        let detail = db.playlist_detail(pid).unwrap().unwrap();
        assert_eq!(detail.playlist.pending_count, 1);
        assert_eq!(detail.pending.len(), 1);
        assert_eq!(detail.pending[0].title, "Three");

        // New location has the missing file under a different directory layout.
        let new_root = dir.join("newroot");
        write_fake_audio(&new_root.join("Artist/Album/03 Three.flac"));
        add_track(&db, &new_root, "Artist/Album/03 Three.flac", "Three", "Artist", "Album", 230_000);
        let rp = relink_preview(&db, pid, &new_root.to_string_lossy()).unwrap();
        assert_eq!(rp.matched, 1, "{:?}", rp.entries);
        let pending_id = detail.pending[0].id;
        let track_id = rp.entries[0].track_id.unwrap();
        let applied = relink_apply(&db, pid, &[RelinkAssignment { pending_id, track_id }]).unwrap();
        assert_eq!(applied.resolved, 1);
        let detail2 = db.playlist_detail(pid).unwrap().unwrap();
        assert_eq!(detail2.pending.len(), 0);
        assert_eq!(detail2.tracks.len(), 3);
        assert_eq!(detail2.tracks.last().unwrap().title, "Three");
    }

    #[test]
    fn import_metadata_and_filename_matching() {
        let dir = tmp_dir("fallback");
        let music = dir.join("music");
        let db = Db::open(&dir.join("data")).unwrap();
        add_track(&db, &music, "周杰伦/七里香/01 七里香.flac", "七里香", "周杰伦", "七里香", 299_000);
        add_track(&db, &music, "某歌手/某专辑/Only Title.flac", "Only Title", "某歌手", "某专辑", 180_000);

        // Absolute path on another drive, same title/artist/duration -> metadata match (stage 3).
        let list = dir.join("meta.m3u8");
        std::fs::write(
            &list,
            "#EXTM3U\n#EXTINF:299,周杰伦 - 七里香\nZ:/old/music/completely/different/name.flac\n#EXTINF:180,某歌手 - Only Title\nZ:/old/elsewhere/Only Title.flac\n",
        )
        .unwrap();
        let out = import_files(
            &db,
            &ImportRequest {
                items: vec![ImportRequestItem { path: list.to_string_lossy().to_string(), ..Default::default() }],
            },
        );
        assert!(out[0].ok, "{}", out[0].message);
        assert_eq!(out[0].added_tracks, 2, "{}", out[0].message);
        assert_eq!(out[0].added_pending, 0);

        // GBK encoded M3U with only file names (stage 4).
        let gbk_text = "#EXTM3U\r\n某目录\\Only Title.flac\r\n";
        let (encoded, _, _) = encoding_rs::GB18030.encode(gbk_text);
        let gbk_list = dir.join("gbk.m3u");
        std::fs::write(&gbk_list, &encoded[..]).unwrap();
        let out2 = import_files(
            &db,
            &ImportRequest {
                items: vec![ImportRequestItem { path: gbk_list.to_string_lossy().to_string(), ..Default::default() }],
            },
        );
        assert!(out2[0].ok, "{}", out2[0].message);
        assert_eq!(out2[0].added_tracks, 1, "{}", out2[0].message);
    }

    #[test]
    fn same_name_copy_merge_replace() {
        let dir = tmp_dir("modes");
        let music = dir.join("music");
        let db = Db::open(&dir.join("data")).unwrap();
        let a = add_track(&db, &music, "a.mp3", "A", "X", "Al", 100_000);
        let b = add_track(&db, &music, "b.mp3", "B", "X", "Al", 110_000);
        let list = dir.join("dup.m3u8");
        std::fs::write(&list, "#EXTM3U\n#PLAYLIST:重复名\na.mp3\nb.mp3\n").unwrap();
        // Make the list live in the music folder so relative paths resolve.
        let list2 = music.join("dup.m3u8");
        std::fs::copy(&list, &list2).unwrap();
        let lpath = list2.to_string_lossy().to_string();

        let o1 = import_files(&db, &ImportRequest { items: vec![ImportRequestItem { path: lpath.clone(), ..Default::default() }] });
        assert_eq!(o1[0].added_tracks, 2);
        let pid1 = o1[0].playlist_id.unwrap();
        let o2 = import_files(&db, &ImportRequest { items: vec![ImportRequestItem { path: lpath.clone(), force: true, ..Default::default() }] });
        assert!(o2[0].ok, "{}", o2[0].message);
        assert_eq!(o2[0].playlist_name, "重复名 (2)");
        let pid2 = o2[0].playlist_id.unwrap();
        assert_ne!(pid1, pid2);

        // Merge into first playlist: both tracks already there -> 0 added.
        let o3 = import_files(&db, &ImportRequest { items: vec![ImportRequestItem { path: lpath.clone(), mode: Some("merge".into()), playlist_id: Some(pid1), force: true, ..Default::default() }] });
        assert!(o3[0].ok, "{}", o3[0].message);
        assert_eq!(o3[0].added_tracks, 0);

        // Replace first playlist with a one-track list.
        let one = music.join("one.m3u8");
        std::fs::write(&one, "#EXTM3U\n#PLAYLIST:不存在的名字\nb.mp3\n").unwrap();
        let o4 = import_files(&db, &ImportRequest { items: vec![ImportRequestItem { path: one.to_string_lossy().to_string(), mode: Some("replace".into()), playlist_id: Some(pid1), ..Default::default() }] });
        assert!(o4[0].ok, "{}", o4[0].message);
        assert_eq!(o4[0].added_tracks, 1);
        let detail = db.playlist_detail(pid1).unwrap().unwrap();
        assert_eq!(detail.tracks.len(), 1);
        assert_eq!(detail.tracks[0].id, b);
        let _ = a;
    }

    #[test]
    fn txt_not_importable_and_absolute_export() {
        let dir = tmp_dir("txt");
        let music = dir.join("music");
        let db = Db::open(&dir.join("data")).unwrap();
        let id = add_track(&db, &music, "甲/乙/song.mp3", "歌", "人", "专", 65_000);
        let pid = db.create_playlist("单曲").unwrap();
        db.add_to_playlist(pid, &[id]).unwrap();
        let txt = export_playlist(&db, &ExportRequest { playlist_id: Some(pid), format: "txt".into(), ..Default::default() }).unwrap();
        let content = txt.content.unwrap();
        assert!(content.contains("不能导入"));
        let txt_path = dir.join("list.txt");
        std::fs::write(&txt_path, content).unwrap();
        let prev = preview_import(&db, &[txt_path.to_string_lossy().to_string()]);
        assert!(prev[0].error.as_deref().unwrap_or("").contains("TXT"));

        let abs = export_playlist(&db, &ExportRequest { playlist_id: Some(pid), format: "m3u8".into(), absolute_paths: true, ..Default::default() }).unwrap();
        let content = abs.content.unwrap();
        assert!(content.contains("song.mp3"));
        assert!(content.lines().any(|l| l.ends_with("/music/甲/乙/song.mp3")));
    }

    #[test]
    fn export_all_includes_liked_and_dedupes_names() {
        let dir = tmp_dir("export-all");
        let music = dir.join("music");
        let db = Db::open(&dir.join("data")).unwrap();
        let t1 = add_track(&db, &music, "a/one.flac", "One", "A", "Al", 100_000);
        let t2 = add_track(&db, &music, "a/two.flac", "Two", "A", "Al", 120_000);
        db.toggle_favorite(t1).unwrap();
        let p1 = db.create_playlist("已喜欢").unwrap();
        db.add_to_playlist(p1, &[t2]).unwrap();
        let p2 = db.create_playlist("夜跑").unwrap();
        db.add_to_playlist(p2, &[t1, t2]).unwrap();
        let _empty = db.create_playlist("空歌单").unwrap();

        let out = dir.join("out");
        let res = export_all_playlists(
            &db,
            &ExportAllRequest {
                format: "m3u8".into(),
                base_dir: Some(music.to_string_lossy().to_string()),
                absolute_paths: false,
                target_dir: out.to_string_lossy().to_string(),
            },
        )
        .unwrap();
        assert_eq!(res.exported.len(), 3, "liked + 2 non-empty playlists");
        let names: Vec<String> = res.exported.iter().map(|r| r.file_name.clone()).collect();
        assert!(names.contains(&"已喜欢.m3u8".to_string()), "{names:?}");
        assert!(names.contains(&"已喜欢 (2).m3u8".to_string()), "{names:?}");
        assert!(names.contains(&"夜跑.m3u8".to_string()), "{names:?}");
        assert_eq!(res.skipped, vec!["空歌单".to_string()]);
        for r in &res.exported {
            let path = r.path.clone().unwrap();
            assert!(Path::new(&path).exists(), "{path}");
            let parsed = read_parsed_playlist(&path).unwrap();
            assert_eq!(parsed.entries.len(), r.entry_count);
        }
        let liked_file = out.join("已喜欢.m3u8");
        let parsed = read_parsed_playlist(&liked_file.to_string_lossy()).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].title, "One");
    }
}
