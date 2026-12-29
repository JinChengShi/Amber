//! Audio file export: bit-perfect copy (`.part` + atomic rename, optional SHA-256 verify)
//! and transcoded export (MP3 / AAC / FLAC / Opus / WAV through ffmpeg), with output path
//! templates, sidecar files (`.lrc`, `cover.jpg`, `playlist.m3u8`, `export-report.txt`),
//! conflict policies, disk space preflight, progress / cancel / retry and presets.
//!
//! Source files are only ever read: never renamed, rewritten or tagged. All operations are
//! local and perform zero network requests.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use image::imageops::FilterType;
use image::codecs::jpeg::JpegEncoder;
use lofty::file::TaggedFileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sysinfo::Disks;

use crate::covers;
use crate::credits;
use crate::db::{now_ms, Db};
use crate::lyrics;
use crate::models::{LyricsDoc, Track};

// ---------------------------------------------------------------------------- constants & defaults

pub const TEMPLATE_PLAYLIST: &str = "{playlist}/{index:02}-{title}.{ext}";
pub const TEMPLATE_ARTIST_ALBUM: &str = "{artist}/{album}/{disc:02}-{track:02} {title}.{ext}";
pub const TEMPLATE_FLAT: &str = "{title}.{ext}";

const PRESET_KEY: &str = "export_presets_v1";
const FAT32_MAX: u64 = 4 * 1024 * 1024 * 1024 - 65_536;
const FULL_PATH_LIMIT: usize = 240;
const SEGMENT_LIMIT: usize = 120;

static PART_SEQ: AtomicU64 = AtomicU64::new(0);

fn d_true() -> bool {
    true
}
fn d_mode() -> String {
    "original".into()
}
fn d_template() -> String {
    "playlist".into()
}
fn d_conflict() -> String {
    "rename".into()
}
fn d_tc_format() -> String {
    "mp3".into()
}
fn d_bitrate() -> u32 {
    320
}
fn d_flac_level() -> u8 {
    5
}
fn d_sample_rate() -> String {
    "keep".into()
}
fn d_bit_depth() -> u16 {
    16
}
fn d_cover_max() -> u32 {
    1000
}

// ---------------------------------------------------------------------------- public types

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSidecars {
    #[serde(default = "d_true")]
    pub lrc: bool,
    #[serde(default = "d_true")]
    pub cover: bool,
    #[serde(default = "d_true")]
    pub playlist: bool,
    #[serde(default)]
    pub report: bool,
    #[serde(default = "d_cover_max")]
    pub cover_max_px: u32,
}

impl Default for ExportSidecars {
    fn default() -> Self {
        Self {
            lrc: true,
            cover: true,
            playlist: true,
            report: false,
            cover_max_px: 1000,
        }
    }
}

fn d_volume_percent() -> u32 {
    100
}
fn d_normalize_target() -> u32 {
    90
}
fn d_channels() -> String {
    "keep".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscodeOptions {
    /// mp3 | aac | flac | opus | wav
    #[serde(default = "d_tc_format")]
    pub format: String,
    /// Target bitrate for lossy formats (kbps).
    #[serde(default = "d_bitrate")]
    pub bitrate_kbps: u32,
    #[serde(default)]
    pub mp3_vbr: bool,
    #[serde(default = "d_flac_level")]
    pub flac_level: u8,
    /// "keep" | numeric sample rate in Hz (e.g. "44100", "48000", "96000")
    #[serde(default = "d_sample_rate")]
    pub sample_rate: String,
    /// 16 | 24 (WAV / FLAC)
    #[serde(default = "d_bit_depth")]
    pub bit_depth: u16,
    /// "keep" | "1" (mono) | "2" (stereo)
    #[serde(default = "d_channels")]
    pub channels: String,
    /// Output volume multiplier in percent (100 = unchanged).
    #[serde(default = "d_volume_percent")]
    pub volume_percent: u32,
    /// Normalize loudness to a common target (EBU R128 via ffmpeg loudnorm).
    #[serde(default)]
    pub normalize: bool,
    /// Target loudness on a 0-100 scale (90 ≈ -14 LUFS).
    #[serde(default = "d_normalize_target")]
    pub normalize_target: u32,
    /// 0 = auto (min(cpu - 1, 4))
    #[serde(default)]
    pub concurrency: usize,
}

impl Default for TranscodeOptions {
    fn default() -> Self {
        Self {
            format: "mp3".into(),
            bitrate_kbps: 320,
            mp3_vbr: false,
            flac_level: 5,
            sample_rate: "keep".into(),
            bit_depth: 16,
            channels: "keep".into(),
            volume_percent: 100,
            normalize: false,
            normalize_target: 90,
            concurrency: 0,
        }
    }
}

/// Metadata fields the user optionally overrides for a single exported track (transcode only).
/// Empty/whitespace fields keep the original tag value.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackMetaOverride {
    pub track_id: i64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub year: Option<String>,
    #[serde(default)]
    pub genre: Option<String>,
}

impl TrackMetaOverride {
    fn clean(v: &Option<String>) -> Option<&str> {
        v.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
    pub fn is_empty(&self) -> bool {
        Self::clean(&self.title).is_none()
            && Self::clean(&self.artist).is_none()
            && Self::clean(&self.album).is_none()
            && Self::clean(&self.year).is_none()
            && Self::clean(&self.genre).is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioExportRequest {
    #[serde(default)]
    pub playlist_id: Option<i64>,
    #[serde(default)]
    pub track_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub target_dir: String,
    /// "original" | "transcode"
    #[serde(default = "d_mode")]
    pub mode: String,
    /// "playlist" | "artist_album" | "flat" | "custom"
    #[serde(default = "d_template")]
    pub template: String,
    #[serde(default)]
    pub custom_template: Option<String>,
    #[serde(default)]
    pub transcode: TranscodeOptions,
    /// Optional per-track metadata overrides (transcode mode only).
    #[serde(default)]
    pub metadata_overrides: Vec<TrackMetaOverride>,
    #[serde(default)]
    pub sidecars: ExportSidecars,
    /// "rename" | "skip" | "overwrite"
    #[serde(default = "d_conflict")]
    pub conflict: String,
    #[serde(default = "d_true")]
    pub verify: bool,
    #[serde(default)]
    pub skip_oversize_fat32: bool,
    /// Overwriting existing files must be explicitly confirmed by the caller.
    #[serde(default)]
    pub allow_overwrite: bool,
    #[serde(default)]
    pub ffmpeg_path: Option<String>,
}

impl Default for AudioExportRequest {
    fn default() -> Self {
        Self {
            playlist_id: None,
            track_ids: None,
            name: None,
            target_dir: String::new(),
            mode: d_mode(),
            template: d_template(),
            custom_template: None,
            transcode: TranscodeOptions::default(),
            metadata_overrides: Vec::new(),
            sidecars: ExportSidecars::default(),
            conflict: d_conflict(),
            verify: true,
            skip_oversize_fat32: false,
            allow_overwrite: false,
            ffmpeg_path: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub builtin: bool,
    pub mode: String,
    pub template: String,
    #[serde(default)]
    pub custom_template: String,
    pub transcode: TranscodeOptions,
    pub sidecars: ExportSidecars,
    pub conflict: String,
    pub verify: bool,
    #[serde(default)]
    pub skip_oversize_fat32: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegInfo {
    pub found: bool,
    pub path: Option<String>,
    pub version: String,
    pub encoders: Vec<String>,
    /// True when the probed binary is the bundled copy extracted by the application.
    pub bundled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub removable: bool,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioExportEntry {
    pub index: usize,
    pub track_id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: i32,
    pub genre: String,
    pub track_no: i32,
    pub disc_no: i32,
    /// Plaintext path actually read for export (for encrypted tracks this is the decoded cache).
    pub source_path: String,
    /// Original library path (an encrypted container when `src_kind` is non-empty).
    #[serde(default)]
    pub orig_path: String,
    /// Encrypted container code ("ncm", "kgm", "qmc2", ...), empty for ordinary files.
    #[serde(default)]
    pub src_kind: String,
    pub rel_path: String,
    pub abs_path: String,
    pub out_format: String,
    pub out_ext: String,
    pub duration_ms: i64,
    pub source_size: i64,
    pub est_bytes: u64,
    pub skip: bool,
    pub skip_reason: Option<String>,
    pub note: Option<String>,
    pub cover_key: Option<String>,
    pub has_lyrics: bool,
    #[serde(default)]
    pub sample_rate: u32,
    #[serde(default)]
    pub channels: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioExportPlan {
    pub name: String,
    pub target_dir: String,
    pub mode: String,
    pub template_desc: String,
    pub entries: Vec<AudioExportEntry>,
    pub total: usize,
    pub exportable: usize,
    pub skipped: usize,
    pub missing: usize,
    pub conflict_count: usize,
    pub total_bytes: u64,
    pub total_duration_ms: i64,
    pub free_bytes: Option<u64>,
    pub target_fs: String,
    pub target_removable: bool,
    pub enough_space: bool,
    pub target_writable: bool,
    pub requires_overwrite_confirm: bool,
    pub warnings: Vec<String>,
    pub ffmpeg: Option<FfmpegInfo>,
    /// Pending (待定位) playlist entries that have no audio file and are not exported.
    pub pending_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioExportPreview {
    pub name: String,
    pub target_dir: String,
    pub mode: String,
    pub template_desc: String,
    pub total: usize,
    pub exportable: usize,
    pub skipped: usize,
    pub missing: usize,
    pub conflict_count: usize,
    pub total_bytes: u64,
    pub total_duration_ms: i64,
    pub free_bytes: Option<u64>,
    pub target_fs: String,
    pub target_removable: bool,
    pub enough_space: bool,
    pub target_writable: bool,
    pub requires_overwrite_confirm: bool,
    pub warnings: Vec<String>,
    pub ffmpeg: Option<FfmpegInfo>,
    pub pending_count: usize,
    pub samples: Vec<AudioExportEntry>,
}

impl AudioExportPlan {
    pub fn preview(&self) -> AudioExportPreview {
        AudioExportPreview {
            name: self.name.clone(),
            target_dir: self.target_dir.clone(),
            mode: self.mode.clone(),
            template_desc: self.template_desc.clone(),
            total: self.total,
            exportable: self.exportable,
            skipped: self.skipped,
            missing: self.missing,
            conflict_count: self.conflict_count,
            total_bytes: self.total_bytes,
            total_duration_ms: self.total_duration_ms,
            free_bytes: self.free_bytes,
            target_fs: self.target_fs.clone(),
            target_removable: self.target_removable,
            enough_space: self.enough_space,
            target_writable: self.target_writable,
            requires_overwrite_confirm: self.requires_overwrite_confirm,
            warnings: self.warnings.clone(),
            ffmpeg: self.ffmpeg.clone(),
            pending_count: self.pending_count,
            samples: self.entries.iter().take(8).cloned().collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ItemOutcome {
    pub index: usize,
    pub track_id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_path: String,
    pub rel_path: String,
    pub abs_path: String,
    /// ok | skipped | failed | cancelled
    pub status: String,
    pub bytes: u64,
    pub verified: Option<bool>,
    /// Error message for failed items, reason for skipped items.
    pub error: Option<String>,
}

impl ItemOutcome {
    fn from_entry(entry: &AudioExportEntry, status: &str, bytes: u64, verified: Option<bool>, error: Option<String>) -> Self {
        Self {
            index: entry.index,
            track_id: entry.track_id,
            title: entry.title.clone(),
            artist: entry.artist.clone(),
            album: entry.album.clone(),
            source_path: entry.source_path.clone(),
            rel_path: entry.rel_path.clone(),
            abs_path: entry.abs_path.clone(),
            status: status.to_string(),
            bytes,
            verified,
            error,
        }
    }

    pub fn skipped(entry: &AudioExportEntry, reason: &str) -> Self {
        Self::from_entry(entry, "skipped", 0, None, Some(reason.to_string()))
    }

    pub fn cancelled(entry: &AudioExportEntry) -> Self {
        Self::from_entry(entry, "cancelled", 0, None, Some("已取消，未处理".into()))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    /// copying | transcoding | verifying | sidecars | done
    pub phase: String,
    pub index: usize,
    pub total: usize,
    pub done: usize,
    pub current_file: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current_bytes: u64,
    pub current_total: u64,
    pub speed_bps: u64,
    pub eta_secs: u64,
    pub ok: usize,
    pub failed: usize,
    pub skipped: usize,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SidecarsResult {
    pub lrc_written: usize,
    pub lrc_missing: usize,
    pub covers_written: usize,
    pub playlist_path: Option<String>,
    pub report_path: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioExportReport {
    pub job_id: String,
    pub success: bool,
    pub name: String,
    pub target_dir: String,
    pub mode: String,
    pub transcode_summary: String,
    pub total: usize,
    pub finished: usize,
    pub ok_count: usize,
    pub skipped: usize,
    pub failed: usize,
    pub unfinished: usize,
    pub cancelled: bool,
    pub bytes: u64,
    pub elapsed_ms: u64,
    pub verify_enabled: bool,
    pub verified_ok: usize,
    pub verified_failed: usize,
    pub sidecars: SidecarsResult,
    pub outcomes: Vec<ItemOutcome>,
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------- presets

pub fn preset_builtins() -> Vec<ExportPreset> {
    let base_tc = TranscodeOptions::default();
    vec![
        ExportPreset {
            id: "portable".into(),
            name: "便携播放器".into(),
            builtin: true,
            mode: "original".into(),
            template: "playlist".into(),
            custom_template: String::new(),
            transcode: base_tc.clone(),
            sidecars: ExportSidecars { lrc: true, cover: true, playlist: true, report: false, cover_max_px: 1000 },
            conflict: "rename".into(),
            verify: false,
            skip_oversize_fat32: false,
        },
        ExportPreset {
            id: "car".into(),
            name: "车载 U 盘".into(),
            builtin: true,
            mode: "transcode".into(),
            template: "custom".into(),
            custom_template: "{track:02} {title}".into(),
            transcode: TranscodeOptions { format: "mp3".into(), bitrate_kbps: 320, mp3_vbr: false, ..base_tc.clone() },
            sidecars: ExportSidecars { lrc: false, cover: true, playlist: true, report: false, cover_max_px: 1000 },
            conflict: "rename".into(),
            verify: false,
            skip_oversize_fat32: true,
        },
        ExportPreset {
            id: "lossless".into(),
            name: "无损文件夹".into(),
            builtin: true,
            mode: "original".into(),
            template: "artist_album".into(),
            custom_template: String::new(),
            transcode: base_tc,
            sidecars: ExportSidecars { lrc: true, cover: true, playlist: true, report: true, cover_max_px: 1000 },
            conflict: "rename".into(),
            verify: true,
            skip_oversize_fat32: false,
        },
    ]
}

pub fn load_custom_presets(db: &Db) -> Vec<ExportPreset> {
    db.get_setting(PRESET_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<ExportPreset>>(&s).ok())
        .unwrap_or_default()
}

fn store_custom_presets(db: &Db, list: &[ExportPreset]) -> Result<()> {
    db.set_setting(PRESET_KEY, &serde_json::to_string(list)?)?;
    Ok(())
}

pub fn all_presets(db: &Db) -> Vec<ExportPreset> {
    let mut v = preset_builtins();
    for p in load_custom_presets(db) {
        if let Some(slot) = v.iter_mut().find(|x| x.id == p.id) {
            *slot = p;
        } else {
            v.push(p);
        }
    }
    v
}

/// Inserts or updates a user preset. Builtin ids are never overwritten: saving an edited
/// builtin creates a user copy with a fresh id.
pub fn save_preset(db: &Db, preset: &ExportPreset) -> Result<Vec<ExportPreset>> {
    let mut p = preset.clone();
    p.builtin = false;
    if p.name.trim().is_empty() {
        p.name = "自定义预设".into();
    }
    let mut list = load_custom_presets(db);
    let builtin_ids = ["portable", "car", "lossless"];
    if p.id.trim().is_empty() || builtin_ids.contains(&p.id.as_str()) {
        let mut n = 0u32;
        let mut id = format!("user-{}", now_ms());
        while list.iter().any(|x| x.id == id) {
            n += 1;
            id = format!("user-{}-{n}", now_ms());
        }
        p.id = id;
    }
    if let Some(slot) = list.iter_mut().find(|x| x.id == p.id) {
        *slot = p;
    } else {
        list.push(p);
    }
    store_custom_presets(db, &list)?;
    Ok(all_presets(db))
}

pub fn delete_preset(db: &Db, id: &str) -> Result<Vec<ExportPreset>> {
    let mut list = load_custom_presets(db);
    list.retain(|p| p.id != id);
    store_custom_presets(db, &list)?;
    Ok(all_presets(db))
}

// ---------------------------------------------------------------------------- disks & ffmpeg

fn norm_cmp(p: &str) -> String {
    p.replace('\\', "/").to_lowercase()
}

pub fn list_disks() -> Vec<DiskInfo> {
    let disks = match Disks::new_with_refreshed_list() {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    let mut out: Vec<DiskInfo> = Vec::new();
    for d in &disks {
        if d.total_space() == 0 {
            continue;
        }
        out.push(DiskInfo {
            name: d.name().to_string_lossy().to_string(),
            mount: d.mount_point().to_string_lossy().to_string(),
            file_system: d.file_system().to_string_lossy().to_string(),
            total_bytes: d.total_space(),
            available_bytes: d.available_space(),
            removable: d.is_removable(),
            kind: format!("{:?}", d.kind()),
        });
    }
    out.sort_by(|a, b| a.mount.to_lowercase().cmp(&b.mount.to_lowercase()));
    out
}

fn find_disk_for_path(target_abs: &str) -> Option<DiskInfo> {
    let disks = list_disks();
    let mut probe = PathBuf::from(target_abs);
    while !probe.exists() {
        match probe.parent() {
            Some(p) if p != probe => probe = p.to_path_buf(),
            _ => break,
        }
    }
    let probe_s = norm_cmp(&probe.to_string_lossy());
    let mut best: Option<DiskInfo> = None;
    let mut best_len = 0usize;
    for d in disks {
        let mount = norm_cmp(&d.mount);
        let trimmed = mount.trim_end_matches('/');
        let matched = if trimmed.is_empty() {
            probe_s.starts_with('/')
        } else {
            probe_s == trimmed || probe_s.starts_with(&format!("{trimmed}/"))
        };
        if matched && mount.len() >= best_len {
            best_len = mount.len();
            best = Some(d);
        }
    }
    best
}

pub fn suggest_export_dir() -> String {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(h) = home {
        let music = h.join("Music");
        let base = if music.is_dir() {
            music
        } else if h.join("Desktop").is_dir() {
            h.join("Desktop")
        } else {
            h
        };
        return base.join("Amber导出").to_string_lossy().to_string();
    }
    std::env::temp_dir().join("Amber导出").to_string_lossy().to_string()
}

fn ffmpeg_cache() -> &'static Mutex<HashMap<String, (Instant, FfmpegInfo)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, FfmpegInfo)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn quiet_command(program: &str) -> Command {
    let mut c = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn which_ffmpeg() -> Option<String> {
    let program = if cfg!(target_os = "windows") { "where" } else { "which" };
    let out = quiet_command(program).arg("ffmpeg").output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|s| s.to_string())
}

static BUNDLED_FFMPEG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Registers the path where the shell extracted its embedded ffmpeg. Call once at startup,
/// before the first probe. The bundled copy is tried after user-configured locations and
/// before `PATH`.
pub fn set_bundled_ffmpeg_path(path: PathBuf) {
    let _ = BUNDLED_FFMPEG_PATH.set(path);
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Extracts an embedded ffmpeg payload to `<data_dir>/bin/ffmpeg[.exe]` and returns its path.
///
/// The write is skipped when `ffmpeg.stamp` already matches the payload digest. Files are
/// written under a temporary name and moved into place, so an interrupted extraction never
/// leaves a truncated binary behind. Returns `None` when the payload is empty or cannot be
/// materialised (the caller then falls back to external candidates).
pub fn ensure_bundled_ffmpeg(data_dir: &Path, bytes: &[u8]) -> Option<PathBuf> {
    if bytes.is_empty() {
        return None;
    }
    let dir = data_dir.join("bin");
    fs::create_dir_all(&dir).ok()?;
    let exe_name = if cfg!(target_os = "windows") { "ffmpeg.exe" } else { "ffmpeg" };
    let target = dir.join(exe_name);
    let stamp = dir.join("ffmpeg.stamp");
    let digest = sha256_bytes(bytes);
    if target.is_file() && fs::read_to_string(&stamp).map(|s| s.trim() == digest).unwrap_or(false) {
        return Some(target);
    }
    let tmp = dir.join(format!("ffmpeg.{}.tmp", std::process::id()));
    if fs::write(&tmp, bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return if target.is_file() { Some(target) } else { None };
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755));
    }
    if fs::rename(&tmp, &target).is_err() {
        let _ = fs::remove_file(&tmp);
        // A running copy can lock the destination on Windows; the previous extraction is
        // still a valid ffmpeg, so keep using it instead of failing.
        return if target.is_file() { Some(target) } else { None };
    }
    let _ = fs::write(&stamp, &digest);
    Some(target)
}

fn ffmpeg_candidates(custom: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mut push = |s: String| {
        if !s.is_empty() && !v.contains(&s) {
            v.push(s);
        }
    };
    let custom = custom.trim().trim_matches('"').trim();
    if !custom.is_empty() {
        push(custom.to_string());
    }
    if let Ok(envp) = std::env::var("AMBER_FFMPEG") {
        let t = envp.trim().trim_matches('"').trim();
        if !t.is_empty() {
            push(t.to_string());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for rel in ["ffmpeg", "ffmpeg/bin/ffmpeg", "bin/ffmpeg"] {
                let p = dir.join(format!("{rel}{}", std::env::consts::EXE_SUFFIX));
                if p.is_file() {
                    push(p.to_string_lossy().to_string());
                }
            }
        }
    }
    if let Some(p) = BUNDLED_FFMPEG_PATH.get() {
        if p.is_file() {
            push(p.to_string_lossy().to_string());
        }
    }
    push("ffmpeg".to_string());
    v
}

fn parse_encoders(stdout: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        let (Some(flags), Some(name)) = (parts.next(), parts.next()) else { continue };
        if flags.len() == 6
            && flags.chars().all(|c| "VASFXBD.".contains(c))
            && name.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
        {
            out.push(name.to_string());
        }
    }
    out
}

fn ffmpeg_probe_uncached(custom: &str) -> FfmpegInfo {
    for cand in ffmpeg_candidates(custom) {
        let mut c = quiet_command(&cand);
        c.arg("-version");
        let out = match c.output() {
            Ok(o) if o.status.success() => o,
            _ => continue,
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        let version = stdout.lines().next().unwrap_or("ffmpeg").trim().to_string();
        let path = if cand == "ffmpeg" {
            which_ffmpeg().unwrap_or_else(|| "ffmpeg".into())
        } else {
            cand.clone()
        };
        let mut enc = quiet_command(&cand);
        enc.args(["-hide_banner", "-encoders"]);
        let encoders = enc
            .output()
            .map(|o| parse_encoders(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or_default();
        let bundled = BUNDLED_FFMPEG_PATH
            .get()
            .and_then(|p| p.to_str())
            .map(|s| s == cand)
            .unwrap_or(false);
        return FfmpegInfo { found: true, path: Some(path), version, encoders, bundled };
    }
    FfmpegInfo { found: false, path: None, version: String::new(), encoders: Vec::new(), bundled: false }
}

pub fn ffmpeg_probe(custom: Option<&str>) -> FfmpegInfo {
    let key = custom.unwrap_or("").trim().trim_matches('"').trim().to_string();
    if let Ok(cache) = ffmpeg_cache().lock() {
        if let Some((at, info)) = cache.get(&key) {
            if at.elapsed() < Duration::from_secs(10) {
                return info.clone();
            }
        }
    }
    let info = ffmpeg_probe_uncached(&key);
    if let Ok(mut cache) = ffmpeg_cache().lock() {
        cache.insert(key, (Instant::now(), info.clone()));
    }
    info
}

pub fn encoder_available(info: &FfmpegInfo, fmt: &str) -> bool {
    if !info.found {
        return false;
    }
    let has = |name: &str| info.encoders.iter().any(|e| e == name);
    match fmt {
        "mp3" => has("libmp3lame"),
        "aac" => has("aac"),
        "flac" => has("flac"),
        "opus" => has("libopus") || has("opus"),
        "wav" => has("pcm_s16le"),
        _ => false,
    }
}

pub fn format_label(fmt: &str) -> &'static str {
    match fmt {
        "mp3" => "MP3",
        "aac" => "AAC（M4A）",
        "flac" => "FLAC",
        "opus" => "Opus",
        "wav" => "WAV",
        _ => "音频",
    }
}

// ---------------------------------------------------------------------------- path & template helpers

fn transcode_format(raw: &str) -> Result<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "mp3" => Ok("mp3"),
        "aac" | "m4a" | "aac-lc" => Ok("aac"),
        "flac" => Ok("flac"),
        "opus" => Ok("opus"),
        "wav" | "pcm" => Ok("wav"),
        other => Err(anyhow!("不支持的转码格式：{other}")),
    }
}

fn out_ext_for(fmt: &str) -> &'static str {
    match fmt {
        "mp3" => "mp3",
        "aac" => "m4a",
        "flac" => "flac",
        "opus" => "opus",
        "wav" => "wav",
        _ => "bin",
    }
}

fn source_ext(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "audio".into())
}

fn resolve_template(template: &str, custom: Option<&str>) -> Result<String> {
    match template.trim() {
        "playlist" => Ok(TEMPLATE_PLAYLIST.to_string()),
        "artist_album" => Ok(TEMPLATE_ARTIST_ALBUM.to_string()),
        "flat" => Ok(TEMPLATE_FLAT.to_string()),
        "custom" => {
            let c = custom.unwrap_or("").trim();
            if c.is_empty() {
                return Err(anyhow!("请填写自定义命名模板"));
            }
            Ok(c.to_string())
        }
        other if other.contains('{') => Ok(other.to_string()),
        other => Err(anyhow!("未知的输出结构：{other}")),
    }
}

/// Resolves the user-entered target directory to an absolute, normalized string.
pub fn resolve_target_dir(input: &str) -> Result<String> {
    let raw = input.trim().trim_matches('"').trim();
    if raw.is_empty() {
        return Err(anyhow!("请选择导出目标文件夹"));
    }
    let p = PathBuf::from(raw);
    let abs = std::path::absolute(&p).unwrap_or(p);
    let s = abs.to_string_lossy().to_string();
    let s = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    };
    let trimmed = s.trim_end_matches(['\\', '/']);
    let out = if trimmed.is_empty() || trimmed.ends_with(':') { s } else { trimmed.to_string() };
    Ok(out)
}

fn abs_path_of(target_dir: &str, rel: &str) -> PathBuf {
    let mut p = PathBuf::from(target_dir);
    for seg in rel.split('/').filter(|s| !s.is_empty()) {
        p.push(seg);
    }
    p
}

fn abs_exists(target_dir: &str, rel: &str) -> bool {
    abs_path_of(target_dir, rel).exists()
}

const RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn replace_illegal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let bad = matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || (ch as u32) < 0x20 || ch == '\u{7f}';
        out.push(if bad { '_' } else { ch });
    }
    out
}

fn trim_seg(s: &str) -> String {
    let mut out = s.trim_matches(|c| c == ' ' || c == '.' || c == '\u{3000}').to_string();
    if out.is_empty() {
        out = "_".into();
    }
    let first = out.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    if RESERVED_NAMES.contains(&first.as_str()) {
        out = format!("_{out}");
    }
    out
}

fn sanitize_var(raw: &str) -> String {
    replace_illegal(raw).trim().to_string()
}

fn sanitize_segment(raw: &str) -> String {
    let cleaned = replace_illegal(raw);
    if cleaned.trim().is_empty() {
        return String::new();
    }
    trim_seg(&cleaned)
}

fn limit_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max).collect::<String>().trim_end_matches([' ', '.']).to_string()
}

fn split_ext(file: &str) -> (&str, &str) {
    match file.rfind('.') {
        Some(i) if i > 0 => (&file[..i], &file[i + 1..]),
        _ => (file, ""),
    }
}

fn pad_value(v: &str, fmt: &str) -> String {
    if v.is_empty() || !v.chars().all(|c| c.is_ascii_digit()) {
        return v.to_string();
    }
    let zero = fmt.starts_with('0');
    let width: usize = fmt.trim_start_matches('0').parse().unwrap_or_else(|_| fmt.parse().unwrap_or(0));
    if width == 0 || v.len() >= width {
        return v.to_string();
    }
    if zero {
        format!("{:0>width$}", v, width = width)
    } else {
        format!("{:>width$}", v, width = width)
    }
}

fn first_artist(raw: &str, fallback: &str) -> String {
    credits::split_artists(raw)
        .into_iter()
        .find(|s| !s.trim().is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

struct TemplateVars<'a> {
    playlist: &'a str,
    track: &'a Track,
    index: usize,
    ext: &'a str,
}

impl TemplateVars<'_> {
    fn value(&self, name: &str) -> String {
        let t = self.track;
        match name {
            "playlist" => self.playlist.to_string(),
            "artist" => first_artist(&t.artist, "未知艺人"),
            "album_artist" => {
                let raw = if t.album_artist.trim().is_empty() { t.artist.as_str() } else { t.album_artist.as_str() };
                first_artist(raw, "未知艺人")
            }
            "album" => {
                if t.album.trim().is_empty() {
                    "未知专辑".into()
                } else {
                    t.album.trim().to_string()
                }
            }
            "disc" => t.disc_no.max(1).to_string(),
            "track" => {
                if t.track_no > 0 {
                    t.track_no.to_string()
                } else {
                    self.index.to_string()
                }
            }
            "title" => {
                let title = t.title.trim();
                if !title.is_empty() {
                    title.to_string()
                } else {
                    Path::new(&t.path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("未命名")
                        .to_string()
                }
            }
            "year" => {
                if t.year > 0 {
                    t.year.to_string()
                } else {
                    String::new()
                }
            }
            "genre" => t.genre.trim().to_string(),
            "ext" | "format" => self.ext.to_string(),
            "index" => self.index.to_string(),
            _ => String::new(),
        }
    }
}

fn render_template(tpl: &str, vars: &TemplateVars) -> String {
    let mut out = String::new();
    let mut rest = tpl;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find('}') {
            let token = &after[..close];
            let (name, fmt) = match token.split_once(':') {
                Some((n, f)) => (n.trim(), Some(f.trim())),
                None => (token.trim(), None),
            };
            let raw = sanitize_var(&vars.value(name));
            let v = match fmt {
                Some(f) => pad_value(&raw, f),
                None => raw,
            };
            out.push_str(&v);
            rest = &after[close + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);

    let normalized = out.replace('\\', "/");
    let mut segs: Vec<String> = Vec::new();
    for raw_seg in normalized.split('/') {
        let seg = sanitize_segment(raw_seg);
        if seg.is_empty() || seg == "." {
            continue;
        }
        segs.push(limit_chars(&seg, SEGMENT_LIMIT));
    }
    if segs.is_empty() {
        segs.push("未命名".to_string());
    }
    let mut rel = segs.join("/");
    let ext = sanitize_var(vars.ext);
    if !ext.is_empty() && !tpl.contains("{ext}") {
        let last = rel.rsplit('/').next().unwrap_or("").to_lowercase();
        if !last.ends_with(&format!(".{}", ext.to_lowercase())) {
            rel.push('.');
            rel.push_str(&ext);
        }
    }
    rel
}

/// Keeps the full target path under `limit` characters (reserving room for ` (n)` suffixes).
fn clamp_rel(target_dir: &str, rel: &str, limit: usize) -> String {
    let budget = limit.saturating_sub(target_dir.chars().count() + 1 + 8);
    let mut segs: Vec<Vec<char>> = rel.split('/').map(|s| s.chars().collect()).collect();
    let total = |segs: &[Vec<char>]| segs.iter().map(|s| s.len()).sum::<usize>() + segs.len().saturating_sub(1);
    let mut guard = 0;
    while total(&segs) > budget && guard < 10_000 {
        guard += 1;
        // Prefer shrinking the longest non-empty segment; never erase an extension.
        let mut best_idx = None;
        let mut best_len = 0usize;
        for (i, s) in segs.iter().enumerate() {
            if s.len() > best_len {
                best_len = s.len();
                best_idx = Some(i);
            }
        }
        let Some(i) = best_idx else { break };
        if segs[i].len() <= 1 {
            break;
        }
        // Remove one char before the extension for the final segment, otherwise from the end.
        let is_last = i == segs.len() - 1;
        let ext_len = if is_last {
            let s: String = segs[i].iter().collect();
            let (_, ext) = split_ext(&s);
            if ext.is_empty() || ext.len() >= s.len() { 0 } else { ext.len() + 1 }
        } else {
            0
        };
        let cut_pos = segs[i].len().saturating_sub(ext_len).saturating_sub(1);
        if cut_pos == 0 {
            // Cannot shrink further without destroying stem; drop a middle folder if possible.
            if segs.len() > 1 && i != segs.len() - 1 {
                segs.remove(i);
                continue;
            }
            break;
        }
        segs[i].remove(cut_pos);
    }
    let joined: Vec<String> = segs
        .iter()
        .map(|s| {
            let st: String = s.iter().collect();
            st.trim_end_matches([' ', '.']).to_string()
        })
        .filter(|s| !s.is_empty())
        .collect();
    if joined.is_empty() {
        "未命名".into()
    } else {
        joined.join("/")
    }
}

fn add_suffix(rel: &str, n: usize) -> String {
    let (dir, file) = match rel.rfind('/') {
        Some(i) => (&rel[..=i], &rel[i + 1..]),
        None => ("", rel),
    };
    let (stem, ext) = split_ext(file);
    if ext.is_empty() {
        format!("{dir}{stem} ({n})")
    } else {
        format!("{dir}{stem} ({n}).{ext}")
    }
}

fn unique_rel(target_dir: &str, rel: &str, reserved: &HashSet<String>, limit: usize) -> String {
    for n in 1..100_000usize {
        let cand = clamp_rel(target_dir, &add_suffix(rel, n), limit);
        if !reserved.contains(&cand.to_lowercase()) && !abs_exists(target_dir, &cand) {
            return cand;
        }
    }
    clamp_rel(target_dir, &add_suffix(rel, 99_999), limit)
}

fn test_writable(dir: &Path) -> Result<(), String> {
    let probe = dir.join(format!(".amber-write-test-{}-{}", std::process::id(), PART_SEQ.fetch_add(1, Ordering::Relaxed)));
    match File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Creates the target directory when needed and verifies it is writable.
pub fn ensure_target_dir(dir: &str) -> Result<()> {
    let path = Path::new(dir);
    fs::create_dir_all(path).map_err(|e| anyhow!("无法创建目标文件夹（{}）：{e}", path.display()))?;
    test_writable(path).map_err(|e| anyhow!("目标文件夹不可写（{}）：{e}", path.display()))
}

fn fmt_bytes(n: u64) -> String {
    if n == 0 {
        return "0 B".into();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0usize;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v >= 100.0 {
        format!("{v:.0} {}", units[i])
    } else if v >= 10.0 {
        format!("{v:.1} {}", units[i])
    } else {
        format!("{v:.2} {}", units[i])
    }
}

// ---------------------------------------------------------------------------- planning

fn load_tracks(db: &Db, req: &AudioExportRequest) -> Result<(String, Vec<Track>, usize)> {
    let mut name = req.name.clone().unwrap_or_default().trim().to_string();
    let mut pending = 0usize;
    let tracks: Vec<Track> = if let Some(pid) = req.playlist_id {
        let detail = db.playlist_detail(pid)?.ok_or_else(|| anyhow!("歌单不存在"))?;
        if name.is_empty() {
            name = detail.playlist.name.clone();
        }
        pending = detail.pending.len();
        detail.tracks
    } else if let Some(ids) = &req.track_ids {
        let mut v = Vec::new();
        for id in ids {
            if let Some(t) = db.track_by_id(*id)? {
                v.push(t);
            }
        }
        v
    } else {
        return Err(anyhow!("没有指定要导出的歌单或曲目"));
    };
    if name.is_empty() {
        name = "所选歌曲".into();
    }
    Ok((name, tracks, pending))
}

fn effective_bitrate(fmt: &str, tc: &TranscodeOptions) -> u32 {
    if tc.bitrate_kbps > 0 {
        return tc.bitrate_kbps;
    }
    match fmt {
        "mp3" => 320,
        "aac" => 256,
        "opus" => 128,
        _ => 0,
    }
}

fn estimate_bytes(t: &Track, src_size: u64, dur_ms: i64, mode: &str, out_fmt: &str, tc: &TranscodeOptions) -> u64 {
    if mode != "transcode" {
        return src_size;
    }
    let dur = if dur_ms > 0 { dur_ms as f64 / 1000.0 } else { 180.0 };
    let ch = match tc.channels.trim() {
        "1" => 1.0,
        "2" => 2.0,
        _ => {
            if t.channels > 0 {
                t.channels as f64
            } else {
                2.0
            }
        }
    };
    let sr = match tc.sample_rate.trim().parse::<u32>() {
        Ok(v) if v > 0 => v as f64,
        _ => {
            if t.sample_rate > 0 {
                t.sample_rate as f64
            } else {
                44100.0
            }
        }
    };
    match out_fmt {
        "mp3" | "aac" | "opus" => {
            let br = effective_bitrate(out_fmt, tc) as f64;
            (br * 1000.0 / 8.0 * dur * 1.02) as u64
        }
        "flac" => {
            let bits = if tc.bit_depth >= 24 { 24.0 } else { 16.0 };
            (sr * bits / 8.0 * ch * dur * 0.62) as u64
        }
        "wav" => {
            let bits = if tc.bit_depth >= 24 { 24.0 } else { 16.0 };
            44 + (sr * bits / 8.0 * ch * dur) as u64
        }
        _ => 0,
    }
}

fn transcode_summary(req: &AudioExportRequest, plan: &AudioExportPlan) -> String {
    if plan.mode != "transcode" {
        return "原样导出（字节级拷贝，不解码不转码）".into();
    }
    let tc = &req.transcode;
    let fmt = match tc.format.trim().to_ascii_lowercase().as_str() {
        "aac" | "m4a" => "aac",
        "flac" => "flac",
        "opus" => "opus",
        "wav" => "wav",
        _ => "mp3",
    };
    let mut parts: Vec<String> = Vec::new();
    match fmt {
        "mp3" => {
            if tc.mp3_vbr {
                parts.push(format!("MP3 可变码率（VBR q={}）", vbr_q(tc)));
            } else {
                parts.push(format!("MP3 {} kbps CBR", effective_bitrate("mp3", tc)));
            }
        }
        "aac" => parts.push(format!("AAC {} kbps", effective_bitrate("aac", tc))),
        "opus" => parts.push(format!("Opus {} kbps", effective_bitrate("opus", tc))),
        "flac" => parts.push(format!("FLAC 压缩级别 {}", tc.flac_level.min(8))),
        "wav" => parts.push("WAV PCM".into()),
        _ => {}
    }
    if matches!(fmt, "wav" | "flac") {
        parts.push(format!("{} bit", if tc.bit_depth >= 24 { 24 } else { 16 }));
    }
    match tc.channels.trim() {
        "1" => parts.push("单声道".into()),
        "2" => parts.push("立体声".into()),
        _ => {}
    }
    match tc.sample_rate.trim().parse::<u32>() {
        Ok(v) if v > 0 => parts.push(format_sample_rate(v)),
        _ => parts.push("保持原采样率".into()),
    }
    let vol = tc.volume_percent.clamp(1, 400);
    if vol != 100 {
        parts.push(format!("音量 {}%", vol));
    }
    if tc.normalize {
        parts.push(format!(
            "统一响度（目标 {}，约 {:.1} LUFS）",
            tc.normalize_target.clamp(50, 100),
            loudnorm_target_lufs(tc.normalize_target)
        ));
    }
    format!("转码为 {}", parts.join(" · "))
}

fn format_sample_rate(hz: u32) -> String {
    if hz % 1000 == 0 {
        format!("{} kHz", hz / 1000)
    } else {
        format!("{:.1} kHz", hz as f64 / 1000.0)
    }
}

/// Maps the 0-100 "target volume" scale to EBU R128 integrated loudness (LUFS).
/// 90 (default) → -14 LUFS, 100 → -12 LUFS, 50 → -22 LUFS.
fn loudnorm_target_lufs(target: u32) -> f64 {
    let t = target.clamp(50, 100) as f64;
    -32.0 + 0.2 * t
}

fn vbr_q(tc: &TranscodeOptions) -> u32 {
    match tc.bitrate_kbps {
        0 | 320 => 0,
        256 => 1,
        192 => 2,
        160 => 3,
        128 => 4,
        96 => 6,
        _ => 2,
    }
}

pub fn plan_audio_export(db: &Db, req: &AudioExportRequest) -> Result<AudioExportPlan> {
    let mode = match req.mode.trim().to_ascii_lowercase().as_str() {
        "original" => "original",
        "transcode" => "transcode",
        other => return Err(anyhow!("不支持的导出方式：{other}")),
    };
    let conflict = match req.conflict.trim().to_ascii_lowercase().as_str() {
        "rename" => "rename",
        "skip" => "skip",
        "overwrite" => "overwrite",
        other => return Err(anyhow!("同名冲突策略无效：{other}")),
    };
    let template = resolve_template(&req.template, req.custom_template.as_deref())?;
    let target_dir = resolve_target_dir(&req.target_dir)?;
    let (name, tracks, pending_count) = load_tracks(db, req)?;

    let out_format = if mode == "transcode" {
        transcode_format(&req.transcode.format)?.to_string()
    } else {
        String::new()
    };

    let ffmpeg = if mode == "transcode" {
        Some(ffmpeg_probe(req.ffmpeg_path.as_deref()))
    } else {
        None
    };

    let disk = find_disk_for_path(&target_dir);
    let free_bytes = disk.as_ref().map(|d| d.available_bytes);
    let target_fs = disk.as_ref().map(|d| d.file_system.clone()).unwrap_or_default();
    let target_removable = disk.as_ref().map(|d| d.removable).unwrap_or(false);
    let is_fat32 = {
        let f = target_fs.to_lowercase();
        f.contains("fat32") || f == "vfat"
    };

    let target_path = PathBuf::from(&target_dir);
    let target_writable = if target_path.exists() {
        test_writable(&target_path).is_ok()
    } else {
        let mut anc = target_path.parent();
        let mut ok = false;
        while let Some(p) = anc {
            if p.exists() {
                ok = test_writable(p).is_ok();
                break;
            }
            anc = p.parent();
        }
        ok
    };

    let mut entries: Vec<AudioExportEntry> = Vec::with_capacity(tracks.len());
    let mut reserved: HashSet<String> = HashSet::new();
    let mut conflict_count = 0usize;
    let mut missing_count = 0usize;
    let mut skipped_count = 0usize;
    let mut decode_failed_count = 0usize;
    let mut decode_failed_notes: Vec<String> = Vec::new();
    let mut exportable = 0usize;
    let mut total_bytes = 0u64;
    let mut total_duration_ms = 0i64;
    let mut fat32_oversize = 0usize;
    let mut target_inside_source = false;

    let meta_map: HashMap<i64, &TrackMetaOverride> = req
        .metadata_overrides
        .iter()
        .filter(|m| !m.is_empty())
        .map(|m| (m.track_id, m))
        .collect();

    for (i, t_orig) in tracks.iter().enumerate() {
        // Metadata overrides only apply to transcode exports (original mode is a byte-exact copy).
        let t_override: Option<Track> = if mode == "transcode" {
            meta_map.get(&t_orig.id).map(|ov| {
                let mut c = t_orig.clone();
                if let Some(v) = TrackMetaOverride::clean(&ov.title) {
                    c.title = v.to_string();
                }
                if let Some(v) = TrackMetaOverride::clean(&ov.artist) {
                    c.artist = v.to_string();
                }
                if let Some(v) = TrackMetaOverride::clean(&ov.album) {
                    c.album = v.to_string();
                }
                if let Some(v) = TrackMetaOverride::clean(&ov.genre) {
                    c.genre = v.to_string();
                }
                if let Some(v) = TrackMetaOverride::clean(&ov.year) {
                    let digits: String = v.chars().take_while(|c| c.is_ascii_digit()).collect();
                    if let Ok(y) = digits.parse::<i32>() {
                        if y > 0 {
                            c.year = y;
                        }
                    }
                }
                c
            })
        } else {
            None
        };
        let t = t_override.as_ref().unwrap_or(t_orig);
        let orig_path = PathBuf::from(&t.path);
        let orig_meta = fs::metadata(&orig_path).ok().filter(|m| m.is_file());
        // Encrypted tracks are exported from their decoded plaintext copy.
        let mut src_path = orig_path.clone();
        let mut decode_error: Option<String> = None;
        if !t.src_kind.is_empty() {
            match db.resolve_play_path(t.id, &t.path, &t.play_path, &t.src_kind) {
                Ok(p) => src_path = PathBuf::from(p),
                Err(e) => decode_error = Some(e.to_string()),
            }
        }
        let src_ext_text = source_ext(&src_path.to_string_lossy());
        let ext = if mode == "transcode" {
            out_ext_for(&out_format).to_string()
        } else {
            src_ext_text.clone()
        };
        let vars = TemplateVars { playlist: &name, track: t, index: i + 1, ext: &ext };
        let rel_raw = render_template(&template, &vars);
        let mut rel = clamp_rel(&target_dir, &rel_raw, FULL_PATH_LIMIT);

        let meta = fs::metadata(&src_path).ok().filter(|m| m.is_file());
        let missing = t.missing || orig_meta.is_none() || (decode_error.is_none() && meta.is_none());
        let source_size = meta.as_ref().map(|m| m.len() as i64).unwrap_or(t.file_size);
        let duration_ms = t.duration_ms.max(0);
        let est_bytes = estimate_bytes(t, source_size.max(0) as u64, duration_ms, mode, &out_format, &req.transcode);

        if missing {
            missing_count += 1;
        }
        if let Some(parent) = orig_path.parent() {
            let tgt = norm_cmp(&target_dir);
            let par = norm_cmp(&parent.to_string_lossy());
            let trimmed = par.trim_end_matches('/');
            if !trimmed.is_empty() && (tgt == trimmed || tgt.starts_with(&format!("{trimmed}/"))) {
                target_inside_source = true;
            }
        }

        let mut skip = false;
        let mut skip_reason: Option<String> = None;
        let mut note: Option<String> = None;

        if let Some(err) = &decode_error {
            skip = true;
            skip_reason = Some(format!("加密文件解码失败：{err}"));
            decode_failed_count += 1;
            decode_failed_notes.push(format!("《{}》：{}", t.title, err));
        } else if missing {
            skip = true;
            skip_reason = Some("源文件缺失或无法读取".into());
        } else if is_fat32 && est_bytes > FAT32_MAX {
            fat32_oversize += 1;
            if req.skip_oversize_fat32 {
                skip = true;
                skip_reason = Some("超过 FAT32 单文件 4 GB 限制，已跳过".into());
            }
        }

        if !skip {
            let mut had_conflict = false;
            let key = rel.to_lowercase();
            let disk_hit = abs_exists(&target_dir, &rel);
            let res_hit = reserved.contains(&key);
            if disk_hit || res_hit {
                had_conflict = true;
                conflict_count += 1;
            }
            if had_conflict {
                match conflict {
                    "rename" => {
                        let intra = res_hit;
                        rel = unique_rel(&target_dir, &rel, &reserved, FULL_PATH_LIMIT);
                        note = Some(if intra {
                            "与本批导出重名，自动重命名".into()
                        } else {
                            "同名文件已存在，自动重命名".into()
                        });
                    }
                    "skip" => {
                        skip = true;
                        skip_reason = Some(if res_hit {
                            "与本批导出曲目重名，已跳过".into()
                        } else {
                            "目标已存在同名文件，已跳过".into()
                        });
                    }
                    "overwrite" => {
                        if res_hit {
                            rel = unique_rel(&target_dir, &rel, &reserved, FULL_PATH_LIMIT);
                            note = Some("与本批导出重名，自动重命名".into());
                        } else {
                            note = Some("将覆盖同名文件".into());
                        }
                    }
                    _ => {}
                }
            }
            if !skip {
                // A rename/overwrite-unique result must be unique in the batch.
                if reserved.contains(&rel.to_lowercase()) {
                    rel = unique_rel(&target_dir, &rel, &reserved, FULL_PATH_LIMIT);
                }
                reserved.insert(rel.to_lowercase());
            }
        }

        if skip {
            skipped_count += 1;
        } else {
            exportable += 1;
            total_bytes = total_bytes.saturating_add(est_bytes);
            total_duration_ms += duration_ms;
        }

        entries.push(AudioExportEntry {
            index: i,
            track_id: t.id,
            title: if t.title.trim().is_empty() { "未命名".into() } else { t.title.clone() },
            artist: t.artist.clone(),
            album: t.album.clone(),
            album_artist: if t.album_artist.trim().is_empty() { first_artist(&t.artist, "") } else { t.album_artist.clone() },
            year: t.year,
            genre: t.genre.clone(),
            track_no: t.track_no,
            disc_no: t.disc_no,
            source_path: src_path.to_string_lossy().to_string(),
            orig_path: t.path.clone(),
            src_kind: t.src_kind.clone(),
            abs_path: abs_path_of(&target_dir, &rel).to_string_lossy().to_string(),
            rel_path: rel,
            out_format: if mode == "transcode" { out_format.clone() } else { src_ext_text },
            out_ext: ext,
            duration_ms,
            source_size,
            est_bytes,
            skip,
            skip_reason,
            note,
            cover_key: t.cover_key.clone(),
            has_lyrics: t.has_lyrics,
            sample_rate: t.sample_rate.max(0) as u32,
            channels: t.channels.max(0) as u16,
        });
    }

    let enough_space = match free_bytes {
        Some(f) => total_bytes <= f,
        None => true,
    };
    let requires_overwrite_confirm = conflict == "overwrite" && conflict_count > 0 && !req.allow_overwrite;

    let mut warnings: Vec<String> = Vec::new();
    if pending_count > 0 {
        warnings.push(format!("有 {pending_count} 首待定位曲目没有对应音频文件，不会随音频导出。"));
    }
    if missing_count > 0 {
        warnings.push(format!("有 {missing_count} 首源文件缺失或无法读取，将跳过。"));
    }
    if decode_failed_count > 0 {
        let shown: Vec<String> = decode_failed_notes.iter().take(2).cloned().collect();
        let more = if decode_failed_count > 2 { " 等" } else { "" };
        warnings.push(format!(
            "有 {decode_failed_count} 首加密文件无法解码，将跳过：{}{more}",
            shown.join("；")
        ));
    }
    if target_inside_source {
        warnings.push("目标文件夹位于源音乐文件夹内部。不会修改源文件，但建议导出到其他目录。".into());
    }
    if !target_writable {
        warnings.push(format!("目标文件夹不可写，请检查权限或换一个文件夹：{target_dir}"));
    }
    if conflict_count > 0 {
        match conflict {
            "rename" => warnings.push(format!("有 {conflict_count} 个同名文件，将自动重命名（追加序号）。")),
            "skip" => warnings.push(format!("有 {conflict_count} 个同名文件，将按设置跳过。")),
            "overwrite" => {
                if req.allow_overwrite {
                    warnings.push(format!("有 {conflict_count} 个同名文件将被覆盖（原文件会被替换，不可恢复）。"));
                } else {
                    warnings.push(format!("有 {conflict_count} 个同名文件将被覆盖，覆盖前需要确认。"));
                }
            }
            _ => {}
        }
    }
    if !enough_space {
        let free = free_bytes.unwrap_or(0);
        warnings.push(format!(
            "目标磁盘剩余空间不足：预计需要 {}，可用 {}（缺少 {}）。",
            fmt_bytes(total_bytes),
            fmt_bytes(free),
            fmt_bytes(total_bytes.saturating_sub(free))
        ));
    }
    if is_fat32 && fat32_oversize > 0 {
        if req.skip_oversize_fat32 {
            warnings.push(format!("目标为 FAT32，{fat32_oversize} 首输出文件超过 4 GB，已按设置跳过。"));
        } else {
            warnings.push(format!(
                "目标为 FAT32，有 {fat32_oversize} 首输出文件可能超过 4 GB 单文件上限；建议勾选跳过或改用 NTFS/exFAT。"
            ));
        }
    }
    if mode == "transcode" {
        if let Some(info) = &ffmpeg {
            if !info.found {
                warnings.push("未检测到 ffmpeg，无法转码导出。请安装 ffmpeg 并加入 PATH，或在转码设置中指定 ffmpeg 路径。".into());
            } else if !encoder_available(info, &out_format) {
                warnings.push(format!(
                    "当前 ffmpeg 缺少 {} 编码器，无法转码为 {}。",
                    if out_format == "opus" { "libopus" } else if out_format == "wav" { "pcm_s16le" } else { &out_format },
                    format_label(&out_format)
                ));
            }
        }
    }

    let total = entries.len();
    Ok(AudioExportPlan {
        name,
        target_dir,
        mode: mode.to_string(),
        template_desc: template,
        entries,
        total,
        exportable,
        skipped: skipped_count,
        missing: missing_count,
        conflict_count,
        total_bytes,
        total_duration_ms,
        free_bytes,
        target_fs,
        target_removable,
        enough_space,
        target_writable,
        requires_overwrite_confirm,
        warnings,
        ffmpeg,
        pending_count,
    })
}

/// Blocks starting a job when preconditions fail (missing ffmpeg, insufficient space, overwrite not confirmed…).
pub fn validate_for_start(plan: &AudioExportPlan, req: &AudioExportRequest) -> Result<()> {
    if plan.total == 0 {
        return Err(anyhow!("没有可以导出的曲目"));
    }
    if plan.exportable == 0 {
        return Err(anyhow!("所选曲目都无法导出（源文件缺失或已被跳过）"));
    }
    if !plan.target_writable {
        return Err(anyhow!("目标文件夹不可写，请检查权限或换一个文件夹：{}", plan.target_dir));
    }
    if !plan.enough_space {
        let free = plan.free_bytes.unwrap_or(0);
        return Err(anyhow!(
            "目标磁盘剩余空间不足：预计需要 {}，可用 {}（缺少 {}）",
            fmt_bytes(plan.total_bytes),
            fmt_bytes(free),
            fmt_bytes(plan.total_bytes.saturating_sub(free))
        ));
    }
    if plan.mode == "transcode" {
        let fmt = transcode_format(&req.transcode.format)?;
        let info = plan.ffmpeg.as_ref().ok_or_else(|| anyhow!("未检测到 ffmpeg，无法转码导出"))?;
        if !info.found {
            return Err(anyhow!("未检测到 ffmpeg，无法转码导出。请安装 ffmpeg 并加入 PATH，或在转码设置中指定 ffmpeg 路径。"));
        }
        if !encoder_available(info, fmt) {
            return Err(anyhow!(
                "当前 ffmpeg 缺少 {} 编码器，无法转码为 {}。",
                if fmt == "opus" { "libopus" } else if fmt == "wav" { "pcm_s16le" } else { fmt },
                format_label(fmt)
            ));
        }
    }
    if req.conflict.trim().eq_ignore_ascii_case("overwrite") && plan.conflict_count > 0 && !req.allow_overwrite {
        return Err(anyhow!("有 {} 个同名文件将被覆盖，请先勾选确认覆盖。", plan.conflict_count));
    }
    Ok(())
}

// ---------------------------------------------------------------------------- execution

struct ProgressState {
    start: Instant,
    total: usize,
    bytes_total: u64,
    done: AtomicUsize,
    ok: AtomicUsize,
    failed: AtomicUsize,
    skipped: AtomicUsize,
    bytes_done: AtomicU64,
    last_emit: Mutex<Instant>,
}

impl ProgressState {
    fn new(total: usize, bytes_total: u64) -> Self {
        Self {
            start: Instant::now(),
            total,
            bytes_total,
            done: AtomicUsize::new(0),
            ok: AtomicUsize::new(0),
            failed: AtomicUsize::new(0),
            skipped: AtomicUsize::new(0),
            bytes_done: AtomicU64::new(0),
            last_emit: Mutex::new(Instant::now() - Duration::from_secs(1)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit(
        &self,
        cb: &(dyn Fn(ExportProgress) + Send + Sync),
        phase: &str,
        index: usize,
        file: &str,
        current_bytes: u64,
        current_total: u64,
        force: bool,
        cancelled: bool,
    ) {
        let now = Instant::now();
        {
            let mut last = match self.last_emit.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if !force && now.duration_since(*last) < Duration::from_millis(80) {
                return;
            }
            *last = now;
        }
        let elapsed = now.duration_since(self.start).as_secs_f64().max(0.05);
        let bytes_done = self.bytes_done.load(Ordering::Relaxed);
        let speed = (bytes_done as f64 / elapsed) as u64;
        let remaining = self.bytes_total.saturating_sub(bytes_done);
        let eta = if speed > 0 { remaining / speed } else { 0 };
        cb(ExportProgress {
            phase: phase.to_string(),
            index,
            total: self.total,
            done: self.done.load(Ordering::Relaxed),
            current_file: file.to_string(),
            bytes_done,
            bytes_total: self.bytes_total,
            current_bytes,
            current_total,
            speed_bps: speed,
            eta_secs: eta,
            ok: self.ok.load(Ordering::Relaxed),
            failed: self.failed.load(Ordering::Relaxed),
            skipped: self.skipped.load(Ordering::Relaxed),
            cancelled,
        });
    }
}

struct RunCtx<'a> {
    plan: &'a AudioExportPlan,
    req: &'a AudioExportRequest,
    covers_dir: &'a Path,
    prog: &'a ProgressState,
    cb: &'a (dyn Fn(ExportProgress) + Send + Sync),
    cancel: &'a AtomicBool,
}

impl RunCtx<'_> {
    fn emit(&self, phase: &str, index: usize, file: &str, cur_bytes: u64, cur_total: u64, force: bool) {
        self.prog.emit(self.cb, phase, index, file, cur_bytes, cur_total, force, self.cancel.load(Ordering::SeqCst));
    }
}

fn part_path(dst: &Path) -> PathBuf {
    let name = dst.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let tmp_name = format!("{name}.part-{}-{}", std::process::id(), PART_SEQ.fetch_add(1, Ordering::Relaxed));
    match dst.parent() {
        Some(p) => p.join(tmp_name),
        None => PathBuf::from(tmp_name),
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut f = File::open(path).map_err(|e| anyhow!("{e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 512 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| anyhow!("{e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn transcode_concurrency(req: &AudioExportRequest) -> usize {
    let c = req.transcode.concurrency;
    if c > 0 {
        return c.min(16);
    }
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    cores.saturating_sub(1).clamp(1, 4)
}

fn copy_one(ctx: &RunCtx, entry: &AudioExportEntry, emit: &dyn Fn(u64, bool, &str)) -> Result<(u64, Option<bool>)> {
    let src = Path::new(&entry.source_path);
    let dst = Path::new(&entry.abs_path);
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| anyhow!("无法创建目标文件夹：{e}"))?;
    }
    let src_meta = fs::metadata(src).map_err(|e| anyhow!("无法读取源文件：{e}"))?;
    if !src_meta.is_file() {
        return Err(anyhow!("源文件不是普通文件"));
    }
    let size = src_meta.len();
    let tmp = part_path(dst);

    let copy_res = (|| -> Result<()> {
        let mut fsrc = File::open(src).map_err(|e| anyhow!("无法打开源文件：{e}"))?;
        let mut fout = File::create(&tmp).map_err(|e| anyhow!("无法创建临时文件：{e}"))?;
        let mut buf = vec![0u8; 512 * 1024];
        let mut copied = 0u64;
        loop {
            let n = fsrc.read(&mut buf).map_err(|e| anyhow!("读取源文件失败：{e}"))?;
            if n == 0 {
                break;
            }
            fout.write_all(&buf[..n]).map_err(|e| anyhow!("写入失败（磁盘已满或设备被拔出？）：{e}"))?;
            copied += n as u64;
            emit(copied, false, "copying");
        }
        fout.flush().map_err(|e| anyhow!("写入失败：{e}"))?;
        drop(fout);
        if copied != size {
            return Err(anyhow!("写入大小不一致（{copied} / {size}）"));
        }
        Ok(())
    })();
    if let Err(e) = copy_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    if let Ok(mt) = src_meta.modified() {
        if let Ok(f) = OpenOptions::new().write(true).open(&tmp) {
            let _ = f.set_modified(mt);
        }
    }

    let mut verified = None;
    if ctx.req.verify {
        emit(0, true, "verifying");
        let a = match sha256_file(src) {
            Ok(v) => v,
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(anyhow!("计算源文件校验值失败：{e}"));
            }
        };
        let b = match sha256_file(&tmp) {
            Ok(v) => v,
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(anyhow!("计算导出文件校验值失败：{e}"));
            }
        };
        if a != b {
            let _ = fs::remove_file(&tmp);
            return Err(anyhow!("校验失败：导出文件与源文件的 SHA-256 不一致"));
        }
        verified = Some(true);
    }

    if dst.exists() {
        if ctx.req.conflict == "overwrite" && ctx.req.allow_overwrite {
            fs::remove_file(dst).map_err(|e| {
                let _ = fs::remove_file(&tmp);
                anyhow!("无法覆盖目标文件：{e}")
            })?;
        } else {
            let _ = fs::remove_file(&tmp);
            return Err(anyhow!("目标文件已存在，未覆盖"));
        }
    }
    fs::rename(&tmp, dst).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        anyhow!("保存导出文件失败：{e}")
    })?;
    emit(size, true, "copying");
    Ok((size, verified))
}

fn transcode_one(ctx: &RunCtx, entry: &AudioExportEntry, emit: &dyn Fn(u64, bool, &str)) -> Result<(u64, Option<bool>)> {
    let ffmpeg_path = ctx
        .plan
        .ffmpeg
        .as_ref()
        .filter(|i| i.found)
        .and_then(|i| i.path.clone())
        .ok_or_else(|| anyhow!("未找到 ffmpeg"))?;
    let fmt = entry.out_format.as_str();
    let muxer = match fmt {
        "mp3" => "mp3",
        "aac" => "ipod",
        "flac" => "flac",
        "opus" => "opus",
        "wav" => "wav",
        other => return Err(anyhow!("不支持的输出格式：{other}")),
    };

    let src = Path::new(&entry.source_path);
    let dst = Path::new(&entry.abs_path);
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| anyhow!("无法创建目标文件夹：{e}"))?;
    }
    if !src.is_file() {
        return Err(anyhow!("源文件缺失或无法读取"));
    }
    let tmp = part_path(dst);

    let embed_cover = fmt != "opus" && fmt != "wav";
    let mut cover_tmp: Option<PathBuf> = None;
    if embed_cover {
        if let Some(bytes) = load_cover_bytes(src, entry.cover_key.as_deref(), ctx.covers_dir, ctx.req.sidecars.cover_max_px) {
            let p = std::env::temp_dir().join(format!(
                "amber-cover-{}-{}.jpg",
                std::process::id(),
                PART_SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            if fs::write(&p, &bytes).is_ok() {
                cover_tmp = Some(p);
            }
        }
    }

    let tc = &ctx.req.transcode;
    let mut cmd = quiet_command(&ffmpeg_path);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1", "-nostats"]);
    cmd.arg("-i").arg(src);
    if let Some(cov) = &cover_tmp {
        cmd.arg("-i").arg(cov);
    }
    cmd.arg("-map").arg("0:a:0");
    if cover_tmp.is_some() {
        cmd.args(["-map", "1:v:0", "-c:v", "copy", "-disposition:v:0", "attached_pic"]);
    }
    cmd.args(["-map_metadata", "0", "-map_chapters", "-1"]);
    cmd.arg("-metadata").arg(format!("title={}", entry.title));
    cmd.arg("-metadata").arg(format!("artist={}", entry.artist));
    if !entry.album.trim().is_empty() {
        cmd.arg("-metadata").arg(format!("album={}", entry.album));
    }
    if !entry.album_artist.trim().is_empty() {
        cmd.arg("-metadata").arg(format!("album_artist={}", entry.album_artist));
    }
    if entry.track_no > 0 {
        cmd.arg("-metadata").arg(format!("track={}", entry.track_no));
    }
    if entry.disc_no > 0 {
        cmd.arg("-metadata").arg(format!("disc={}", entry.disc_no));
    }
    if entry.year > 0 {
        cmd.arg("-metadata").arg(format!("date={}", entry.year));
    }
    if !entry.genre.trim().is_empty() {
        cmd.arg("-metadata").arg(format!("genre={}", entry.genre));
    }
    if cover_tmp.is_some() && (fmt == "mp3" || fmt == "aac") {
        cmd.args(["-metadata:s:v:0", "title=Album cover", "-metadata:s:v:0", "comment=Cover (front)"]);
    }

    match fmt {
        "mp3" => {
            cmd.args(["-c:a", "libmp3lame"]);
            if tc.mp3_vbr {
                cmd.args(["-q:a", &vbr_q(tc).to_string()]);
            } else {
                cmd.args(["-b:a", &format!("{}k", effective_bitrate("mp3", tc))]);
            }
            cmd.args(["-id3v2_version", "3"]);
        }
        "aac" => {
            cmd.args(["-c:a", "aac", "-b:a", &format!("{}k", effective_bitrate("aac", tc))]);
            cmd.args(["-movflags", "+faststart"]);
        }
        "flac" => {
            cmd.args(["-c:a", "flac", "-compression_level", &tc.flac_level.min(8).to_string()]);
            cmd.args(["-sample_fmt", if tc.bit_depth >= 24 { "s32" } else { "s16" }]);
        }
        "opus" => {
            cmd.args(["-c:a", "libopus", "-b:a", &format!("{}k", effective_bitrate("opus", tc))]);
        }
        "wav" => {
            cmd.args(["-c:a", if tc.bit_depth >= 24 { "pcm_s24le" } else { "pcm_s16le" }]);
        }
        _ => {}
    }
    // Audio filters: volume multiplier first, then loudness normalization so the
    // normalized target is not shifted by the gain change.
    let mut filters: Vec<String> = Vec::new();
    let vol = tc.volume_percent.clamp(1, 400);
    if vol != 100 {
        filters.push(format!("volume={:.4}", vol as f64 / 100.0));
    }
    if tc.normalize {
        filters.push(format!(
            "loudnorm=I={:.1}:TP=-1.5:LRA=11",
            loudnorm_target_lufs(tc.normalize_target)
        ));
    }
    if !filters.is_empty() {
        cmd.args(["-af", &filters.join(",")]);
    }
    match tc.channels.trim() {
        "1" => {
            cmd.args(["-ac", "1"]);
        }
        "2" => {
            cmd.args(["-ac", "2"]);
        }
        _ => {}
    }
    // loudnorm resamples internally to 192 kHz, so "keep" must pin the source rate
    // explicitly when normalization is enabled.
    let keep_rate = if entry.sample_rate > 0 { entry.sample_rate } else { 44100 };
    let target_sr = tc.sample_rate.trim().parse::<u32>().ok().filter(|v| *v > 0);
    let target_sr = match target_sr {
        Some(v) => Some(v),
        None if tc.normalize => Some(keep_rate),
        None => None,
    };
    if let Some(sr) = target_sr {
        cmd.args(["-ar", &sr.to_string()]);
    }
    cmd.args(["-f", muxer]).arg(&tmp);

    let spawn_res = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match spawn_res {
        Ok(c) => c,
        Err(e) => {
            if let Some(cov) = &cover_tmp {
                let _ = fs::remove_file(cov);
            }
            return Err(anyhow!("无法启动 ffmpeg（{ffmpeg_path}）：{e}"));
        }
    };
    let stderr_handle = child.stderr.take().map(|err| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let mut r = BufReader::new(err);
            let _ = r.read_to_string(&mut s);
            s
        })
    });

    let dur_s = entry.duration_ms.max(0) as f64 / 1000.0;
    let est = entry.est_bytes.max(1);
    if let Some(stdout) = child.stdout.take() {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let l = line.trim();
                    if let Some(v) = l.strip_prefix("out_time_us=") {
                        if let Ok(us) = v.parse::<i64>() {
                            let secs = us.max(0) as f64 / 1_000_000.0;
                            let ratio = if dur_s > 0.0 { (secs / dur_s).clamp(0.0, 1.0) } else { 0.0 };
                            emit((est as f64 * ratio) as u64, false, "transcoding");
                        }
                    }
                }
                Err(_) => break,
            }
        }
    }
    let status = child.wait();
    let stderr_text = stderr_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    if let Some(cov) = &cover_tmp {
        let _ = fs::remove_file(cov);
    }
    match status {
        Ok(s) if s.success() => {}
        Ok(_) => {
            let _ = fs::remove_file(&tmp);
            let msg = stderr_text
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string())
                .unwrap_or_else(|| "ffmpeg 转码失败".into());
            return Err(anyhow!("转码失败：{msg}"));
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(anyhow!("等待 ffmpeg 结束失败：{e}"));
        }
    }
    let out_meta = match fs::metadata(&tmp) {
        Ok(m) => m,
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(anyhow!("转码输出文件不存在：{e}"));
        }
    };
    if out_meta.len() == 0 {
        let _ = fs::remove_file(&tmp);
        return Err(anyhow!("转码输出为空文件"));
    }
    if dst.exists() {
        if ctx.req.conflict == "overwrite" && ctx.req.allow_overwrite {
            fs::remove_file(dst).map_err(|e| {
                let _ = fs::remove_file(&tmp);
                anyhow!("无法覆盖目标文件：{e}")
            })?;
        } else {
            let _ = fs::remove_file(&tmp);
            return Err(anyhow!("目标文件已存在，未覆盖"));
        }
    }
    fs::rename(&tmp, dst).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        anyhow!("保存转码文件失败：{e}")
    })?;
    emit(out_meta.len(), true, "transcoding");
    Ok((out_meta.len(), None))
}

fn process_entry(ctx: &RunCtx, idx: usize, entry: &AudioExportEntry) -> ItemOutcome {
    let total = entry.est_bytes.max(1);
    let phase = if ctx.plan.mode == "transcode" { "transcoding" } else { "copying" };
    let emit = |cur: u64, force: bool, ph: &str| ctx.emit(ph, idx, &entry.rel_path, cur.min(total), total, force);
    emit(0, true, phase);
    let res = if ctx.plan.mode == "transcode" {
        transcode_one(ctx, entry, &emit)
    } else {
        copy_one(ctx, entry, &emit)
    };
    match res {
        Ok((bytes, verified)) => {
            emit(total, true, phase);
            ItemOutcome::from_entry(entry, "ok", bytes, verified, None)
        }
        Err(e) => {
            emit(0, true, phase);
            ItemOutcome::from_entry(entry, "failed", 0, None, Some(format!("{e:#}")))
        }
    }
}

/// Executes the planned items at `indices`. Never touches entries outside `indices`.
/// Items not reached because of cancellation are returned with status `cancelled`.
pub fn execute_entries(
    plan: &AudioExportPlan,
    req: &AudioExportRequest,
    covers_dir: &Path,
    indices: &[usize],
    cb: &(dyn Fn(ExportProgress) + Send + Sync),
    cancel: &AtomicBool,
) -> Vec<ItemOutcome> {
    let live: Vec<usize> = indices
        .iter()
        .copied()
        .filter(|&i| plan.entries.get(i).map(|e| !e.skip).unwrap_or(false))
        .collect();
    let bytes_total: u64 = live.iter().map(|&i| plan.entries[i].est_bytes).sum();
    let prog = ProgressState::new(live.len(), bytes_total);
    let ctx = RunCtx { plan, req, covers_dir, prog: &prog, cb, cancel };
    let transcode = plan.mode == "transcode";
    let mut slots: Vec<Option<ItemOutcome>> = vec![None; live.len()];

    let record = |outcome: &ItemOutcome| {
        prog.done.fetch_add(1, Ordering::SeqCst);
        match outcome.status.as_str() {
            "ok" => {
                prog.ok.fetch_add(1, Ordering::SeqCst);
                prog.bytes_done.fetch_add(outcome.bytes, Ordering::SeqCst);
            }
            "skipped" => {
                prog.skipped.fetch_add(1, Ordering::SeqCst);
            }
            _ => {
                prog.failed.fetch_add(1, Ordering::SeqCst);
            }
        }
    };

    if !transcode {
        for (pos, &idx) in live.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            let entry = &plan.entries[idx];
            let outcome = process_entry(&ctx, idx, entry);
            record(&outcome);
            prog.emit(cb, "copying", idx + 1, &entry.rel_path, 0, 0, true, cancel.load(Ordering::SeqCst));
            slots[pos] = Some(outcome);
        }
    } else {
        let workers = transcode_concurrency(req).min(live.len().max(1));
        let next = AtomicUsize::new(0);
        let slots_m: Mutex<Vec<Option<ItemOutcome>>> = Mutex::new(vec![None; live.len()]);
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| loop {
                    if cancel.load(Ordering::SeqCst) {
                        break;
                    }
                    let pos = next.fetch_add(1, Ordering::SeqCst);
                    if pos >= live.len() {
                        break;
                    }
                    let idx = live[pos];
                    let entry = &plan.entries[idx];
                    let outcome = process_entry(&ctx, idx, entry);
                    record(&outcome);
                    prog.emit(cb, "transcoding", idx + 1, &entry.rel_path, 0, 0, true, cancel.load(Ordering::SeqCst));
                    if let Ok(mut guard) = slots_m.lock() {
                        guard[pos] = Some(outcome);
                    }
                });
            }
        });
        if let Ok(guard) = slots_m.into_inner() {
            slots = guard;
        }
    }

    let cancelled = cancel.load(Ordering::SeqCst);
    let mut out: Vec<ItemOutcome> = Vec::with_capacity(live.len());
    for (pos, &idx) in live.iter().enumerate() {
        let entry = &plan.entries[idx];
        match slots[pos].take() {
            Some(o) => {
                if cancelled && o.status == "failed" && o.error.as_deref() == Some("已取消，未处理") {
                    out.push(o);
                } else {
                    out.push(o);
                }
            }
            None => out.push(ItemOutcome::cancelled(entry)),
        }
    }
    let phase = if transcode { "transcoding" } else { "copying" };
    prog.emit(cb, phase, 0, "", 0, 0, true, cancelled);
    out
}

// ---------------------------------------------------------------------------- cover & lyrics helpers

fn embedded_cover(path: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok()?;
    let mut best: Option<Vec<u8>> = None;
    let mut consider = |data: &[u8]| {
        if !data.is_empty() && best.as_ref().map(|b| data.len() > b.len()).unwrap_or(true) {
            best = Some(data.to_vec());
        }
    };
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        for pic in tag.pictures() {
            consider(pic.data());
        }
    }
    best
}

fn encode_cover_jpeg(raw: &[u8], max_px: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory(raw).ok()?;
    let limit = if max_px > 0 { max_px } else { 1000 };
    let img = if img.width() > limit || img.height() > limit {
        img.resize(limit, limit, FilterType::Lanczos3)
    } else {
        img
    };
    let rgb = image::DynamicImage::ImageRgb8(img.to_rgb8());
    let mut buf = Vec::new();
    JpegEncoder::new_with_quality(&mut buf, 88).encode_image(&rgb).ok()?;
    if buf.is_empty() {
        None
    } else {
        Some(buf)
    }
}

fn load_cover_bytes(source: &Path, cover_key: Option<&str>, covers_dir: &Path, max_px: u32) -> Option<Vec<u8>> {
    let raw = embedded_cover(source).or_else(|| {
        let key = cover_key.filter(|k| covers::is_valid_key(k))?;
        fs::read(covers_dir.join(format!("{key}.img"))).ok()
    })?;
    encode_cover_jpeg(&raw, max_px)
}

fn lrc_text_from_doc(doc: &LyricsDoc) -> String {
    let synced = doc.lines.iter().any(|l| l.time_ms > 0);
    let mut out = String::new();
    for l in &doc.lines {
        let text = l.text.trim();
        if synced {
            if text.is_empty() && l.translation.as_deref().map(str::trim).unwrap_or("").is_empty() {
                continue;
            }
            let ms = l.time_ms.max(0);
            let m = ms / 60_000;
            let s = (ms % 60_000) / 1000;
            let cs = (ms % 1000) / 10;
            if !text.is_empty() {
                out.push_str(&format!("[{m:02}:{s:02}.{cs:02}]{text}\n"));
            }
            if let Some(tr) = l.translation.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                out.push_str(&format!("[{m:02}:{s:02}.{cs:02}]{tr}\n"));
            }
        } else {
            if !text.is_empty() {
                out.push_str(text);
                out.push('\n');
            }
        }
    }
    out
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let tmp = part_path(path);
    fs::write(&tmp, bytes)?;
    if path.exists() {
        if let Err(e) = fs::remove_file(path) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

// ---------------------------------------------------------------------------- sidecars

/// Writes sidecar files for items whose outcome is `ok`. Safe to call repeatedly (retry):
/// existing lyric/cover files are left untouched unless the conflict policy is overwrite.
pub fn finalize_sidecars(
    covers_dir: &Path,
    plan: &AudioExportPlan,
    req: &AudioExportRequest,
    outcomes: &[ItemOutcome],
    lyrics_cache: &HashMap<i64, String>,
) -> SidecarsResult {
    let mut res = SidecarsResult::default();
    let target = Path::new(&plan.target_dir);
    let ok_entries: Vec<&AudioExportEntry> = outcomes
        .iter()
        .filter(|o| o.status == "ok")
        .filter_map(|o| plan.entries.get(o.index))
        .collect();

    // 1) Lyrics
    if req.sidecars.lrc {
        for e in &ok_entries {
            let orig = if e.orig_path.is_empty() { e.source_path.as_str() } else { e.orig_path.as_str() };
            let doc = lyrics::read_local_lyrics_with(Path::new(orig), Some(Path::new(&e.source_path)), e.track_id).or_else(|| {
                lyrics_cache
                    .get(&e.track_id)
                    .and_then(|p| serde_json::from_str::<LyricsDoc>(p).ok())
                    .filter(|d| !d.lines.is_empty())
            });
            let Some(doc) = doc else {
                res.lrc_missing += 1;
                continue;
            };
            let text = lrc_text_from_doc(&doc);
            if text.trim().is_empty() {
                res.lrc_missing += 1;
                continue;
            }
            let dst = Path::new(&e.abs_path);
            let stem = dst.file_stem().and_then(|s| s.to_str()).unwrap_or("lyrics");
            let out = dst.with_file_name(format!("{stem}.lrc"));
            if out.exists() && req.conflict != "overwrite" {
                continue;
            }
            match write_atomic(&out, text.as_bytes()) {
                Ok(()) => res.lrc_written += 1,
                Err(err) => res.warnings.push(format!("歌词文件写入失败（{}）：{err}", out.display())),
            }
        }
        if res.lrc_missing > 0 {
            res.warnings.push(format!(
                "有 {} 首未找到歌词，未生成 .lrc（可确认设置中已开启“在线查找歌词”，或在歌曲歌词页手动导入后再导出）",
                res.lrc_missing
            ));
        }
    }

    // 2) Covers (album-level: one cover.jpg per single-album folder)
    if req.sidecars.cover {
        let mut folders: HashMap<PathBuf, Vec<&AudioExportEntry>> = HashMap::new();
        for e in &ok_entries {
            if let Some(parent) = Path::new(&e.abs_path).parent() {
                folders.entry(parent.to_path_buf()).or_default().push(e);
            }
        }
        let mut cover_cache: HashMap<String, Option<Vec<u8>>> = HashMap::new();
        let mut folder_keys: Vec<PathBuf> = folders.keys().cloned().collect();
        folder_keys.sort();
        for folder in folder_keys {
            let entries = &folders[&folder];
            let mut albums: Vec<(String, &AudioExportEntry)> = Vec::new();
            for e in entries {
                let has_cover = e.cover_key.as_deref().map(|k| !k.is_empty()).unwrap_or(false);
                if !has_cover {
                    continue;
                }
                let album = if e.album.trim().is_empty() {
                    "未知专辑".to_string()
                } else {
                    e.album.trim().to_string()
                };
                if !albums.iter().any(|(a, _)| a.eq_ignore_ascii_case(&album)) {
                    albums.push((album, e));
                }
            }
            if albums.is_empty() {
                continue;
            }
            let distinct: HashSet<String> = entries
                .iter()
                .map(|e| {
                    let a = e.album.trim();
                    if a.is_empty() {
                        "未知专辑".to_string()
                    } else {
                        a.to_lowercase()
                    }
                })
                .collect();
            let single_album = distinct.len() <= 1;
            for (album, e) in albums {
                let key = e.cover_key.clone().unwrap_or_default();
                let bytes = cover_cache.entry(key.clone()).or_insert_with(|| {
                    load_cover_bytes(Path::new(&e.source_path), Some(&key), covers_dir, req.sidecars.cover_max_px)
                });
                let Some(bytes) = bytes else { continue };
                let name = if single_album {
                    "cover.jpg".to_string()
                } else {
                    format!("cover-{}.jpg", trim_seg(&sanitize_var(&album)))
                };
                let out = folder.join(name);
                if out.exists() && req.conflict != "overwrite" {
                    continue;
                }
                match write_atomic(&out, bytes) {
                    Ok(()) => res.covers_written += 1,
                    Err(err) => res.warnings.push(format!("封面写入失败（{}）：{err}", out.display())),
                }
            }
        }
    }

    // 3) playlist.m3u8 (paths relative to the file itself, i.e. the target root)
    if req.sidecars.playlist && !ok_entries.is_empty() {
        let mut text = String::new();
        text.push_str("#EXTM3U\n");
        text.push_str(&format!("#PLAYLIST:{}\n", plan.name.replace(['\r', '\n'], " ")));
        text.push_str("# 琥珀 Amber 音频导出歌单（相对路径相对于本文件所在目录）\n");
        for e in &ok_entries {
            let secs = (e.duration_ms.max(0) + 500) / 1000;
            let who = match (e.artist.trim(), e.title.trim()) {
                ("", t) => t.to_string(),
                (a, t) => format!("{a} - {t}"),
            };
            text.push_str(&format!("#EXTINF:{}, {}\n", secs, who.replace(['\r', '\n'], " ")));
            text.push_str(&e.rel_path.replace('\\', "/"));
            text.push('\n');
        }
        let path = target.join("playlist.m3u8");
        match write_atomic(&path, text.as_bytes()) {
            Ok(()) => res.playlist_path = Some(path.to_string_lossy().to_string()),
            Err(err) => res.warnings.push(format!("playlist.m3u8 写入失败：{err}")),
        }
    }

    // 4) export-report.txt
    if req.sidecars.report {
        let path = target.join("export-report.txt");
        let text = report_text(plan, req, outcomes, &res);
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(text.as_bytes());
        match write_atomic(&path, &bytes) {
            Ok(()) => res.report_path = Some(path.to_string_lossy().to_string()),
            Err(err) => res.warnings.push(format!("导出报告写入失败：{err}")),
        }
    }

    res
}

fn report_text(plan: &AudioExportPlan, req: &AudioExportRequest, outcomes: &[ItemOutcome], sidecars: &SidecarsResult) -> String {
    let mut ok = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut unfinished = 0usize;
    let mut bytes = 0u64;
    let mut verified_ok = 0usize;
    let mut verified_failed = 0usize;
    for o in outcomes {
        match o.status.as_str() {
            "ok" => {
                ok += 1;
                bytes += o.bytes;
                if o.verified == Some(true) {
                    verified_ok += 1;
                }
            }
            "skipped" => skipped += 1,
            "failed" => {
                failed += 1;
                if o.verified == Some(false) {
                    verified_failed += 1;
                }
            }
            _ => unfinished += 1,
        }
    }
    let mut out = String::new();
    out.push_str("琥珀 Amber 音频导出报告\n");
    out.push_str("========================================\n");
    out.push_str(&format!("导出时间：{}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
    out.push_str(&format!("内容：《{}》（{} 首）\n", plan.name, plan.total));
    out.push_str(&format!("方式：{}\n", transcode_summary(req, plan)));
    out.push_str(&format!("输出结构：{}\n", plan.template_desc));
    out.push_str(&format!("目标文件夹：{}\n", plan.target_dir));
    out.push_str(&format!("附带文件：歌词{} · 封面{} · 歌单文件{} · 报告{}\n",
        if req.sidecars.lrc { "开" } else { "关" },
        if req.sidecars.cover { "开" } else { "关" },
        if req.sidecars.playlist { "开" } else { "关" },
        if req.sidecars.report { "开" } else { "关" },
    ));
    out.push_str(&format!("同名冲突策略：{}\n", match req.conflict.as_str() {
        "skip" => "跳过已存在",
        "overwrite" => "覆盖已存在",
        _ => "自动重命名",
    }));
    out.push('\n');
    out.push_str("—— 结果 ——\n");
    out.push_str(&format!("成功：{} 首（{}）\n", ok, fmt_bytes(bytes)));
    out.push_str(&format!("跳过：{} 首\n", skipped));
    out.push_str(&format!("失败：{} 首\n", failed));
    if unfinished > 0 {
        out.push_str(&format!("未完成（已取消）：{} 首\n", unfinished));
    }
    if plan.mode == "original" {
        if req.verify {
            out.push_str(&format!("SHA-256 校验：通过 {} 首，失败 {} 首\n", verified_ok, verified_failed));
        } else {
            out.push_str("SHA-256 校验：未开启（仅校验写入大小）\n");
        }
    }
    out.push_str(&format!(
        "附带文件写入：歌词 {} 个 · 封面 {} 个{}{}\n",
        sidecars.lrc_written,
        sidecars.covers_written,
        if sidecars.playlist_path.is_some() { " · playlist.m3u8" } else { "" },
        if sidecars.report_path.is_some() || req.sidecars.report { " · export-report.txt" } else { "" },
    ));
    if !plan.warnings.is_empty() || !sidecars.warnings.is_empty() {
        out.push_str("\n—— 提示与警告 ——\n");
        for w in plan.warnings.iter().chain(sidecars.warnings.iter()) {
            out.push_str(&format!("· {w}\n"));
        }
    }
    if skipped > 0 {
        out.push_str("\n—— 跳过项 ——\n");
        for o in outcomes.iter().filter(|o| o.status == "skipped") {
            out.push_str(&format!(
                "· {} - {} → {}（{}）\n",
                o.artist,
                o.title,
                o.rel_path,
                o.error.as_deref().unwrap_or("已跳过")
            ));
        }
    }
    if failed > 0 {
        out.push_str("\n—— 失败项 ——\n");
        for o in outcomes.iter().filter(|o| o.status == "failed") {
            out.push_str(&format!(
                "· {} - {} → {}：{}\n",
                o.artist,
                o.title,
                o.rel_path,
                o.error.as_deref().unwrap_or("未知错误")
            ));
        }
    }
    if unfinished > 0 {
        out.push_str("\n—— 未完成项（可重试）——\n");
        for o in outcomes.iter().filter(|o| o.status == "cancelled") {
            out.push_str(&format!("· {} - {} → {}\n", o.artist, o.title, o.rel_path));
        }
    }
    out
}

pub fn build_report(
    job_id: &str,
    plan: &AudioExportPlan,
    req: &AudioExportRequest,
    outcomes: &[ItemOutcome],
    sidecars: &SidecarsResult,
    elapsed_ms: u64,
) -> AudioExportReport {
    let mut sorted: Vec<ItemOutcome> = outcomes.to_vec();
    sorted.sort_by_key(|o| o.index);
    let mut ok_count = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut unfinished = 0usize;
    let mut bytes = 0u64;
    let mut verified_ok = 0usize;
    let mut verified_failed = 0usize;
    for o in &sorted {
        match o.status.as_str() {
            "ok" => {
                ok_count += 1;
                bytes += o.bytes;
                if o.verified == Some(true) {
                    verified_ok += 1;
                }
            }
            "skipped" => skipped += 1,
            "failed" => {
                failed += 1;
                if o.verified == Some(false) {
                    verified_failed += 1;
                }
            }
            _ => unfinished += 1,
        }
    }
    let cancelled = unfinished > 0;
    let mut warnings = plan.warnings.clone();
    for w in &sidecars.warnings {
        if !warnings.contains(w) {
            warnings.push(w.clone());
        }
    }
    AudioExportReport {
        job_id: job_id.to_string(),
        success: failed == 0 && !cancelled,
        name: plan.name.clone(),
        target_dir: plan.target_dir.clone(),
        mode: plan.mode.clone(),
        transcode_summary: transcode_summary(req, plan),
        total: plan.total,
        finished: ok_count + skipped + failed,
        ok_count,
        skipped,
        failed,
        unfinished,
        cancelled,
        bytes,
        elapsed_ms,
        verify_enabled: plan.mode == "original" && req.verify,
        verified_ok,
        verified_failed,
        sidecars: sidecars.clone(),
        outcomes: sorted,
        warnings,
    }
}

// ---------------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewTrack;

    fn tmp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "amber-audio-export-{}-{}-{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_fake(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn add_track(db: &Db, base: &Path, rel: &str, title: &str, artist: &str, album: &str, dur_ms: i64) -> i64 {
        let full = base.join(rel);
        write_fake(&full, format!("fake-audio-{title}").as_bytes());
        let nt = NewTrack {
            path: full.to_string_lossy().to_string(),
            filename: full.file_name().unwrap().to_string_lossy().to_string(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: artist.into(),
            track_no: 3,
            disc_no: 1,
            year: 2020,
            genre: "Pop".into(),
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
    fn templates_sanitize_and_variables() {
        let db_dir = tmp_dir("tpl-db");
        let db = Db::open(&db_dir).unwrap();
        let music = tmp_dir("tpl-music");
        let id = add_track(
            &db,
            &music,
            "src/file.flac",
            "Hello: World? <Live>",
            "A-Lin、叶蒨文",
            "Album/One",
            200_000,
        );
        let req = AudioExportRequest {
            playlist_id: None,
            track_ids: Some(vec![id]),
            name: Some("我的/歌单".into()),
            target_dir: music.join("out").to_string_lossy().to_string(),
            template: "custom".into(),
            custom_template: Some("{artist}/{album}/{index:02} - {title}.{ext}".into()),
            ..Default::default()
        };
        let plan = plan_audio_export(&db, &req).unwrap();
        let rel = &plan.entries[0].rel_path;
        assert!(rel.starts_with("A-Lin/Album_One/"), "path: {rel}");
        assert!(rel.ends_with("01 - Hello_ World_ _Live_.flac"), "path: {rel}");
        assert!(!rel.contains(':') && !rel.contains('?'));

        // {ext} omitted → extension appended automatically
        let req2 = AudioExportRequest {
            custom_template: Some("{title}".into()),
            ..req
        };
        let plan2 = plan_audio_export(&db, &req2).unwrap();
        assert!(plan2.entries[0].rel_path.ends_with("Hello_ World_ _Live_.flac"));

        // Reserved Windows device name gets prefixed and long titles are truncated.
        let db2 = Db::open(&tmp_dir("tpl-db2")).unwrap();
        let m2 = tmp_dir("tpl-music2");
        let long_title = "很长的标题".repeat(60);
        let id2 = add_track(&db2, &m2, "src/x.mp3", &long_title, "CON", "NUL", 1000);
        let req3 = AudioExportRequest {
            track_ids: Some(vec![id2]),
            target_dir: m2.join("out").to_string_lossy().to_string(),
            template: "artist_album".into(),
            ..Default::default()
        };
        let p3 = plan_audio_export(&db2, &req3).unwrap();
        let rel3 = &p3.entries[0].rel_path;
        let segs: Vec<&str> = rel3.split('/').collect();
        assert_eq!(segs[0], "_CON");
        assert_eq!(segs[1], "_NUL");
        assert!(segs[2].chars().count() <= 120, "segment too long: {}", segs[2].chars().count());
        assert!(Path::new(&p3.entries[0].abs_path).to_string_lossy().chars().count() <= 250);
    }

    #[test]
    fn conflict_policies_and_missing() {
        let dir = tmp_dir("conflict");
        let db = Db::open(&dir.join("data")).unwrap();
        let music = dir.join("music");
        let a = add_track(&db, &music, "a/one.flac", "One", "Art", "Alb", 100_000);
        let b = add_track(&db, &music, "a/two.flac", "Two", "Art", "Alb", 100_000);
        let target = dir.join("out");
        fs::create_dir_all(&target).unwrap();
        write_fake(&target.join("One.flac"), b"existing");

        // rename policy
        let req = AudioExportRequest {
            track_ids: Some(vec![a, b]),
            target_dir: target.to_string_lossy().to_string(),
            template: "flat".into(),
            conflict: "rename".into(),
            ..Default::default()
        };
        let plan = plan_audio_export(&db, &req).unwrap();
        assert_eq!(plan.exportable, 2);
        assert_eq!(plan.conflict_count, 1);
        assert_eq!(plan.entries[0].rel_path, "One (1).flac");
        assert!(plan.entries[0].note.as_deref().unwrap().contains("自动重命名"));
        assert_eq!(plan.entries[1].rel_path, "Two.flac");

        // skip policy
        let req_skip = AudioExportRequest { conflict: "skip".into(), ..req.clone() };
        let plan = plan_audio_export(&db, &req_skip).unwrap();
        assert_eq!(plan.exportable, 1);
        assert!(plan.entries[0].skip);
        assert_eq!(plan.exportable + plan.skipped, plan.total);

        // overwrite policy requires confirmation
        let req_ow = AudioExportRequest { conflict: "overwrite".into(), ..req.clone() };
        let plan_ow = plan_audio_export(&db, &req_ow).unwrap();
        assert!(plan_ow.requires_overwrite_confirm);
        assert!(validate_for_start(&plan_ow, &req_ow).is_err());
        let mut req_ow_ok = req_ow.clone();
        req_ow_ok.allow_overwrite = true;
        assert!(validate_for_start(&plan_ow, &req_ow_ok).is_ok());

        // missing source files are skipped
        let missing_id = add_track(&db, &music, "a/gone.flac", "Gone", "Art", "Alb", 100_000);
        fs::remove_file(music.join("a/gone.flac")).unwrap();
        let req_missing = AudioExportRequest { track_ids: Some(vec![a, missing_id]), ..req.clone() };
        let p = plan_audio_export(&db, &req_missing).unwrap();
        assert_eq!(p.missing, 1);
        assert!(p.entries.iter().any(|e| e.skip && e.skip_reason.as_deref().unwrap().contains("源文件缺失")));
    }

    #[test]
    fn original_export_copies_verifies_and_writes_sidecars() {
        let dir = tmp_dir("original");
        let db = Db::open(&dir.join("data")).unwrap();
        let music = dir.join("music");
        let src_bytes = b"0123456789abcdef".repeat(1000);
        let p1 = music.join("周杰伦/范特西/01 爱在西元前.flac");
        write_fake(&p1, &src_bytes);
        // Sidecar lyrics next to source
        write_fake(&music.join("周杰伦/范特西/01 爱在西元前.lrc"), b"[00:01.00]hello\n[00:02.00]world\n");
        let add = |rel: &str, title: &str, album: &str| {
            let full = music.join(rel);
            let nt = NewTrack {
                path: full.to_string_lossy().to_string(),
                filename: full.file_name().unwrap().to_string_lossy().to_string(),
                title: title.into(),
                artist: "周杰伦".into(),
                album: album.into(),
                album_artist: "周杰伦".into(),
                track_no: 1,
                disc_no: 1,
                year: 2001,
                genre: "Pop".into(),
                duration_ms: 234_000,
                format: "flac".into(),
                sample_rate: 44100,
                bit_depth: 16,
                bitrate: 0,
                channels: 2,
                file_size: src_bytes.len() as i64,
                mtime: 0,
                cover_key: None,
                has_embedded_lyrics: false,
                play_path: String::new(),
                src_kind: String::new(),
            };
            db.upsert_track(&nt, 1).unwrap()
        };
        let id1 = add("周杰伦/范特西/01 爱在西元前.flac", "爱在西元前", "范特西");
        let p2 = music.join("A-Lin/天生歌姬/02 忘记.flac");
        write_fake(&p2, b"second-file");
        let id2 = add("A-Lin/天生歌姬/02 忘记.flac", "忘记", "天生歌姬");
        let pid = db.create_playlist("测试导出").unwrap();
        db.add_to_playlist(pid, &[id1, id2]).unwrap();

        let target = dir.join("out");
        let req = AudioExportRequest {
            playlist_id: Some(pid),
            target_dir: target.to_string_lossy().to_string(),
            mode: "original".into(),
            template: "playlist".into(),
            sidecars: ExportSidecars { lrc: true, cover: false, playlist: true, report: true, cover_max_px: 1000 },
            conflict: "rename".into(),
            verify: true,
            ..Default::default()
        };
        let plan = plan_audio_export(&db, &req).unwrap();
        assert_eq!(plan.exportable, 2);
        validate_for_start(&plan, &req).unwrap();
        let idx: Vec<usize> = plan.entries.iter().filter(|e| !e.skip).map(|e| e.index).collect();
        let outcomes = execute_entries(&plan, &req, &db.covers_dir, &idx, &|_| {}, &AtomicBool::new(false));
        assert_eq!(outcomes.len(), 2);
        assert!(outcomes.iter().all(|o| o.status == "ok"), "{outcomes:?}");
        assert_eq!(outcomes[0].verified, Some(true));
        let copied = target.join("测试导出/01-爱在西元前.flac");
        assert_eq!(fs::read(&copied).unwrap(), src_bytes);
        let copied2 = target.join("测试导出/02-忘记.flac");
        assert_eq!(fs::read(&copied2).unwrap(), b"second-file");
        // Source untouched
        assert_eq!(fs::read(&p1).unwrap(), src_bytes);

        let sidecars = finalize_sidecars(&db.covers_dir, &plan, &req, &outcomes, &HashMap::new());
        assert_eq!(sidecars.lrc_written, 1, "{sidecars:?}");
        assert!(target.join("测试导出/01-爱在西元前.lrc").exists());
        assert!(target.join("playlist.m3u8").exists());
        assert!(target.join("export-report.txt").exists());
        let m3u8 = fs::read_to_string(target.join("playlist.m3u8")).unwrap();
        assert!(m3u8.contains("#PLAYLIST:测试导出"));
        assert!(m3u8.contains("测试导出/01-爱在西元前.flac"));
        let report = fs::read_to_string(target.join("export-report.txt")).unwrap();
        assert!(report.contains("成功：2 首"));
        assert!(report.contains("SHA-256 校验：通过 2 首"));

        // Exporting again with rename policy renames instead of overwriting.
        let plan2 = plan_audio_export(&db, &req).unwrap();
        assert_eq!(plan2.entries[0].rel_path, "测试导出/01-爱在西元前 (1).flac");
        let outcomes2 = execute_entries(&plan2, &req, &db.covers_dir, &[0], &|_| {}, &AtomicBool::new(false));
        assert_eq!(outcomes2[0].status, "ok");
        assert!(target.join("测试导出/01-爱在西元前 (1).flac").exists());
        assert_eq!(fs::read(&copied).unwrap(), src_bytes);

        // Skip policy marks existing files skipped.
        let req_skip = AudioExportRequest { conflict: "skip".into(), ..req.clone() };
        let plan3 = plan_audio_export(&db, &req_skip).unwrap();
        assert!(plan3.entries[0].skip && plan3.entries[1].skip);
        assert!(plan3.entries[0].skip_reason.as_deref().unwrap().contains("同名"));

        // Overwrite policy replaces existing files only when allowed.
        let mut req_ow = AudioExportRequest { conflict: "overwrite".into(), allow_overwrite: true, ..req.clone() };
        req_ow.sidecars.report = false;
        let plan4 = plan_audio_export(&db, &req_ow).unwrap();
        assert!(plan4.exportable >= 2);
        assert!(validate_for_start(&plan4, &req_ow).is_ok());
        let outcomes4 = execute_entries(&plan4, &req_ow, &db.covers_dir, &[0], &|_| {}, &AtomicBool::new(false));
        assert_eq!(outcomes4[0].status, "ok");
        assert!(fs::read(&copied).unwrap() == src_bytes);
    }

    #[test]
    fn cancel_leaves_unfinished_items() {
        let dir = tmp_dir("cancel");
        let db = Db::open(&dir.join("data")).unwrap();
        let music = dir.join("music");
        let ids: Vec<i64> = (0..3)
            .map(|i| add_track(&db, &music, &format!("s/{i}.flac"), &format!("Song {i}"), "Art", "Alb", 1000))
            .collect();
        let target = dir.join("out");
        let req = AudioExportRequest {
            track_ids: Some(ids),
            target_dir: target.to_string_lossy().to_string(),
            template: "flat".into(),
            verify: false,
            ..Default::default()
        };
        let plan = plan_audio_export(&db, &req).unwrap();
        let outcomes = execute_entries(&plan, &req, &db.covers_dir, &[0, 1, 2], &|_| {}, &AtomicBool::new(true));
        assert!(outcomes.iter().all(|o| o.status == "cancelled"), "{outcomes:?}");
        // Nothing became a finished file, and no .part remains.
        if target.exists() {
            let leftovers: Vec<_> = fs::read_dir(&target).unwrap().flatten().collect();
            assert!(leftovers.is_empty(), "unexpected files: {leftovers:?}");
        }
        let sidecars = finalize_sidecars(&db.covers_dir, &plan, &req, &outcomes, &HashMap::new());
        assert!(sidecars.playlist_path.is_none());
    }

    #[test]
    fn presets_roundtrip() {
        let dir = tmp_dir("preset");
        let db = Db::open(&dir.join("data")).unwrap();
        let builtins = preset_builtins();
        assert_eq!(builtins.len(), 3);
        assert_eq!(all_presets(&db).len(), 3);
        let mut p = ExportPreset {
            id: String::new(),
            name: "我的车载".into(),
            builtin: false,
            mode: "transcode".into(),
            template: "custom".into(),
            custom_template: "{artist} - {title}".into(),
            transcode: TranscodeOptions { format: "aac".into(), bitrate_kbps: 192, ..Default::default() },
            sidecars: ExportSidecars::default(),
            conflict: "skip".into(),
            verify: false,
            skip_oversize_fat32: true,
        };
        let list = save_preset(&db, &p).unwrap();
        assert_eq!(list.len(), 4);
        let saved = list.iter().find(|x| x.name == "我的车载").unwrap();
        assert!(!saved.id.is_empty());
        p.id = saved.id.clone();
        p.name = "我的车载 2".into();
        let list2 = save_preset(&db, &p).unwrap();
        assert_eq!(list2.len(), 4);
        assert!(list2.iter().any(|x| x.name == "我的车载 2"));
        // Saving an edited builtin creates a new user preset instead of overwriting it.
        let mut bp = builtins[0].clone();
        bp.verify = true;
        let list3 = save_preset(&db, &bp).unwrap();
        assert_eq!(list3.len(), 5);
        assert!(list3.iter().find(|x| x.id == "portable").unwrap().builtin);
        let list4 = delete_preset(&db, &saved.id).unwrap();
        assert_eq!(list4.len(), 4);
    }

    #[test]
    fn transcode_to_mp3_with_ffmpeg() {
        let info = ffmpeg_probe(None);
        if !info.found || !encoder_available(&info, "mp3") {
            eprintln!("ffmpeg/libmp3lame unavailable, skipping transcode test");
            return;
        }
        let dir = tmp_dir("transcode");
        let db = Db::open(&dir.join("data")).unwrap();
        let music = dir.join("music");
        fs::create_dir_all(&music).unwrap();
        let wav = music.join("tone.wav");
        let status = quiet_command(&info.path.clone().unwrap())
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-ar", "44100", "-ac", "2"])
            .arg(&wav)
            .status()
            .unwrap();
        assert!(status.success());
        let nt = NewTrack {
            path: wav.to_string_lossy().to_string(),
            filename: "tone.wav".into(),
            title: "Tone".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            album_artist: "Artist".into(),
            track_no: 1,
            disc_no: 1,
            year: 2024,
            genre: "Test".into(),
            duration_ms: 2000,
            format: "wav".into(),
            sample_rate: 44100,
            bit_depth: 16,
            bitrate: 1411,
            channels: 2,
            file_size: fs::metadata(&wav).unwrap().len() as i64,
            mtime: 0,
            cover_key: None,
            has_embedded_lyrics: false,
            play_path: String::new(),
            src_kind: String::new(),
        };
        let id = db.upsert_track(&nt, 1).unwrap();
        let target = dir.join("out");
        let req = AudioExportRequest {
            track_ids: Some(vec![id]),
            target_dir: target.to_string_lossy().to_string(),
            mode: "transcode".into(),
            template: "playlist".into(),
            transcode: TranscodeOptions { format: "mp3".into(), bitrate_kbps: 128, mp3_vbr: false, sample_rate: "keep".into(), concurrency: 1, ..Default::default() },
            sidecars: ExportSidecars { lrc: false, cover: false, playlist: true, report: false, cover_max_px: 1000 },
            conflict: "rename".into(),
            verify: false,
            ..Default::default()
        };
        let plan = plan_audio_export(&db, &req).unwrap();
        validate_for_start(&plan, &req).unwrap();
        assert_eq!(plan.entries[0].rel_path, "所选歌曲/01-Tone.mp3");
        let outcomes = execute_entries(&plan, &req, &db.covers_dir, &[0], &|_| {}, &AtomicBool::new(false));
        assert_eq!(outcomes[0].status, "ok", "{outcomes:?}");
        let out = target.join("所选歌曲/01-Tone.mp3");
        assert!(out.exists());
        let data = fs::read(&out).unwrap();
        assert!(data.len() > 2000);
        assert!(data.starts_with(b"ID3") || (data[0] == 0xFF && (data[1] & 0xE0) == 0xE0));
        let sidecars = finalize_sidecars(&db.covers_dir, &plan, &req, &outcomes, &HashMap::new());
        assert!(sidecars.playlist_path.is_some());
    }

    #[test]
    fn bundled_ffmpeg_extracts_once_and_refreshes_on_change() {
        let dir = std::env::temp_dir().join(format!(
            "amber-bundled-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let first = b"fake ffmpeg payload v1";
        let p1 = ensure_bundled_ffmpeg(&dir, first).expect("extract");
        assert!(p1.is_file());
        assert_eq!(fs::read(&p1).unwrap(), first);
        let modified = fs::metadata(&p1).unwrap().modified().unwrap();

        // Same payload: stamp matches, nothing is rewritten.
        let p2 = ensure_bundled_ffmpeg(&dir, first).expect("reuse");
        assert_eq!(p1, p2);
        assert_eq!(fs::metadata(&p2).unwrap().modified().unwrap(), modified);

        // New payload: replaced, stamp updated, no temporary files left behind.
        let second = b"fake ffmpeg payload v2 longer";
        let p3 = ensure_bundled_ffmpeg(&dir, second).expect("update");
        assert_eq!(fs::read(&p3).unwrap(), second);
        let leftovers: Vec<_> = fs::read_dir(dir.join("bin"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        assert_eq!(fs::read_to_string(dir.join("bin/ffmpeg.stamp")).unwrap(), sha256_bytes(second));

        assert!(ensure_bundled_ffmpeg(&dir, b"").is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
