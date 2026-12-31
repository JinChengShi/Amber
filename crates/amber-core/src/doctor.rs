//! Library doctor (曲库医生): five-category health check, repair previews, journaled
//! write-back and rollback.
//!
//! Safety model (see docs/prd.md §5.8 / §6.2):
//! - the health check never modifies audio files (it only caches content hashes in the DB);
//! - repairs are built as a preview first (before → after), and only the checked items are
//!   written when the user confirms;
//! - every write records a snapshot in `doctor_items` so a whole batch can be rolled back;
//! - existing non-empty tags are never overwritten; audio files are never deleted;
//! - lyrics are written as a sidecar `.lrc` only when no `.lrc` exists yet.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Result};
use base64::Engine;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::db::{now_ms, Db, UNKNOWN_ALBUM, UNKNOWN_ARTIST};
use crate::lyrics;
use crate::models::{LyricsDoc, Track};
use crate::tag_edit::{self, TagCoverEdit, TagFields};

/// Maximum detail rows returned per issue list.
pub const MAX_DETAIL_ITEMS: i64 = 300;
/// Maximum duplicate groups returned in the report.
pub const MAX_DUP_GROUPS: usize = 100;
/// Maximum tracks evaluated in one preview request.
pub const MAX_PLAN_ITEMS: usize = 30;
/// Number of journaled batches kept for rollback.
pub const BATCHES_KEEP: usize = 20;

// ---------------------------------------------------------------------------- report types

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DoctorSummary {
    pub missing_cover: i64,
    pub missing_lyrics: i64,
    pub missing_metadata: i64,
    pub missing_files: i64,
    pub duplicate_groups: i64,
    pub duplicate_files: i64,
    pub naming_issues: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IssueTrack {
    pub id: i64,
    pub path: String,
    pub filename: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub format: String,
    pub bitrate: i32,
    pub duration_ms: i64,
    pub file_size: i64,
}

impl From<&Track> for IssueTrack {
    fn from(t: &Track) -> Self {
        Self {
            id: t.id,
            path: t.path.clone(),
            filename: t.filename.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            format: t.format.clone(),
            bitrate: t.bitrate,
            duration_ms: t.duration_ms,
            file_size: t.file_size,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub hash: String,
    pub file_size: i64,
    pub tracks: Vec<IssueTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NamingIssue {
    pub track: IssueTrack,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub summary: DoctorSummary,
    pub missing_cover: Vec<IssueTrack>,
    pub missing_lyrics: Vec<IssueTrack>,
    pub missing_metadata: Vec<IssueTrack>,
    pub missing_files: Vec<IssueTrack>,
    pub duplicates: Vec<DuplicateGroup>,
    pub naming: Vec<NamingIssue>,
    /// True when at least one detail list was cut off at `MAX_DETAIL_ITEMS`.
    pub truncated: bool,
    /// Number of files hashed during this check (0 when cached hashes were reused).
    pub hashed: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ReportOptions {
    /// Read file contents to hash duplicate-size candidates (off = reuse cached hashes only).
    pub hash_duplicates: bool,
    /// Collect per-issue detail lists (off = counts only).
    pub detail: bool,
}

const ORDER_DEFAULT: &str = "t.artist COLLATE NOCASE, t.album COLLATE NOCASE, t.disc_no, t.track_no, t.title COLLATE NOCASE, t.id";

fn cond_missing_cover() -> String {
    "t.missing = 0 AND t.cover_key IS NULL".to_string()
}

fn cond_missing_lyrics() -> String {
    "t.missing = 0 AND t.has_lyrics = 0".to_string()
}

fn cond_missing_metadata() -> String {
    format!(
        "t.missing = 0 AND (t.artist = '{UNKNOWN_ARTIST}' OR t.album = '{UNKNOWN_ALBUM}' OR t.title = '')"
    )
}

fn count_where(db: &Db, cond: &str) -> Result<i64> {
    let sql = format!("SELECT COUNT(*) FROM tracks t WHERE {cond}");
    let n: i64 = db.conn.query_row(&sql, [], |r| r.get(0))?;
    Ok(n)
}

// ---------------------------------------------------------------------------- naming check

fn is_meaningless_stem(stem: &str) -> bool {
    let t = stem.trim();
    if t.is_empty() {
        return true;
    }
    let lower = t.to_ascii_lowercase();
    let sep = |c: char| matches!(c, ' ' | '-' | '_' | '.' | '(' | ')' | '[' | ']' | '【' | '】' | '#' | '~');
    if t.chars().all(|c| c.is_ascii_digit() || sep(c)) {
        return true;
    }
    for prefix in ["track", "audio", "untitled", "unknown", "未命名", "新建", "未知", "录音"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if rest.chars().all(|c| c.is_ascii_digit() || sep(c)) {
                return true;
            }
        }
    }
    false
}

/// Returns human-readable naming problems for an audio file name (without touching the disk).
pub fn naming_reasons(filename: &str) -> Vec<String> {
    let mut out = Vec::new();
    if filename.is_empty() {
        out.push("文件名为空".to_string());
        return out;
    }
    let leading_trailing = filename.starts_with(' ')
        || filename.ends_with(' ')
        || filename.ends_with('.')
        || filename.starts_with('\t');
    if leading_trailing {
        out.push("首尾有空格或点".to_string());
    }
    if filename
        .chars()
        .any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control())
    {
        out.push("包含非法字符".to_string());
    }
    let stem = match filename.rfind('.') {
        Some(i) if i > 0 => &filename[..i],
        _ => filename,
    };
    if is_meaningless_stem(stem) {
        out.push("文件名无意义".to_string());
    }
    out
}

// ---------------------------------------------------------------------------- duplicates

struct DupRow {
    id: i64,
    path: String,
    filename: String,
    title: String,
    artist: String,
    album: String,
    format: String,
    bitrate: i32,
    duration_ms: i64,
    file_size: i64,
    mtime: i64,
    content_hash: String,
}

fn file_sha256(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 128 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn file_matches_cache(row: &DupRow) -> bool {
    let Ok(meta) = std::fs::metadata(&row.path) else { return false };
    let size_ok = meta.len() as i64 == row.file_size;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    size_ok && mtime == row.mtime
}

/// Detects duplicate files by content hash. Files are only hashed when another live track has
/// the same byte size (cheap filter), and hashes are cached in `tracks.content_hash`.
/// Returns `(groups, group_count, extra_files, hashed_now)`.
fn detect_duplicates(db: &Db, hash_uncached: bool) -> Result<(Vec<DuplicateGroup>, i64, i64, i64)> {
    let mut stmt = db.conn.prepare(
        "SELECT id, path, filename, title, artist, album, format, bitrate, duration_ms, \
         file_size, mtime, content_hash FROM tracks WHERE missing = 0 ORDER BY file_size DESC",
    )?;
    let rows: Vec<DupRow> = stmt
        .query_map([], |r| {
            Ok(DupRow {
                id: r.get(0)?,
                path: r.get(1)?,
                filename: r.get(2)?,
                title: r.get(3)?,
                artist: r.get(4)?,
                album: r.get(5)?,
                format: r.get(6)?,
                bitrate: r.get(7)?,
                duration_ms: r.get(8)?,
                file_size: r.get(9)?,
                mtime: r.get(10)?,
                content_hash: r.get(11)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    // Group by size; only groups with 2+ files can be duplicates.
    let mut by_size: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        if row.file_size > 0 {
            by_size.entry(row.file_size).or_default().push(i);
        }
    }

    let mut hashed_now = 0i64;
    let mut groups: HashMap<String, Vec<IssueTrack>> = HashMap::new();
    let mut copies = rows;
    for idxs in by_size.values() {
        if idxs.len() < 2 {
            continue;
        }
        for &i in idxs {
            let row = &copies[i];
            let mut hash = row.content_hash.clone();
            let need = if hash_uncached {
                hash.is_empty() || !file_matches_cache(row)
            } else {
                hash.is_empty()
            };
            if need && hash_uncached {
                if let Some(h) = file_sha256(Path::new(&row.path)) {
                    hashed_now += 1;
                    let _ = db.set_track_content_hash(&row.path, &h);
                    hash = h;
                }
            }
            if hash.is_empty() {
                continue;
            }
            groups
                .entry(hash)
                .or_default()
                .push(IssueTrack {
                    id: row.id,
                    path: row.path.clone(),
                    filename: row.filename.clone(),
                    title: row.title.clone(),
                    artist: row.artist.clone(),
                    album: row.album.clone(),
                    format: row.format.clone(),
                    bitrate: row.bitrate,
                    duration_ms: row.duration_ms,
                    file_size: row.file_size,
                });
        }
    }
    // Release borrow of `copies` (rows are moved into groups already).
    let _ = &mut copies;

    let mut out: Vec<DuplicateGroup> = groups
        .into_iter()
        .filter(|(_, tracks)| tracks.len() > 1)
        .map(|(hash, mut tracks)| {
            tracks.sort_by(|a, b| a.path.cmp(&b.path));
            let file_size = tracks.first().map(|t| t.file_size).unwrap_or(0);
            DuplicateGroup { hash, file_size, tracks }
        })
        .collect();
    out.sort_by(|a, b| {
        b.tracks
            .len()
            .cmp(&a.tracks.len())
            .then_with(|| b.file_size.cmp(&a.file_size))
    });
    let group_count = out.len() as i64;
    let extra: i64 = out.iter().map(|g| g.tracks.len() as i64 - 1).sum();
    out.truncate(MAX_DUP_GROUPS);
    Ok((out, group_count, extra, hashed_now))
}

// ---------------------------------------------------------------------------- report

fn list_naming_issues(db: &Db, limit: i64) -> Result<(Vec<NamingIssue>, i64)> {
    let sql = format!(
        "SELECT {cols} {from} WHERE t.missing = 0 ORDER BY {ORDER_DEFAULT}",
        cols = "t.id, t.path, t.filename, t.title, t.artist, t.album, t.format, t.bitrate, t.duration_ms, t.file_size",
        from = "FROM tracks t",
    );
    let mut stmt = db.conn.prepare(&sql)?;
    let rows: Vec<(IssueTrack,)> = stmt
        .query_map([], |r| {
            Ok((IssueTrack {
                id: r.get(0)?,
                path: r.get(1)?,
                filename: r.get(2)?,
                title: r.get(3)?,
                artist: r.get(4)?,
                album: r.get(5)?,
                format: r.get(6)?,
                bitrate: r.get(7)?,
                duration_ms: r.get(8)?,
                file_size: r.get(9)?,
            },))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut total = 0i64;
    let mut out = Vec::new();
    for (track,) in rows {
        let reasons = naming_reasons(&track.filename);
        if reasons.is_empty() {
            continue;
        }
        total += 1;
        if out.len() < limit as usize {
            out.push(NamingIssue { track, reasons });
        }
    }
    Ok((out, total))
}

fn count_quick_naming(db: &Db) -> Result<i64> {
    let mut stmt = db.conn.prepare("SELECT filename FROM tracks WHERE missing = 0")?;
    let names = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(names.iter().filter(|n| !naming_reasons(n).is_empty()).count() as i64)
}

/// Fast summary (no file IO): SQL counts + naming scan + duplicate counts from cached hashes.
pub fn quick_summary(db: &Db) -> Result<DoctorSummary> {
    let missing_cover = count_where(db, &cond_missing_cover())?;
    let missing_lyrics = count_where(db, &cond_missing_lyrics())?;
    let missing_metadata = count_where(db, &cond_missing_metadata())?;
    let missing_files = count_where(db, "t.missing = 1")?;
    let naming_issues = count_quick_naming(db)?;
    let (_groups, group_count, extra, _hashed) = detect_duplicates(db, false)?;
    Ok(DoctorSummary {
        missing_cover,
        missing_lyrics,
        missing_metadata,
        missing_files,
        duplicate_groups: group_count,
        duplicate_files: extra,
        naming_issues,
    })
}

/// Full health check (five categories + missing files), with optional detail lists.
pub fn report(db: &Db, opts: &ReportOptions) -> Result<DoctorReport> {
    let missing_cover = count_where(db, &cond_missing_cover())?;
    let missing_lyrics = count_where(db, &cond_missing_lyrics())?;
    let missing_metadata = count_where(db, &cond_missing_metadata())?;
    let missing_files = count_where(db, "t.missing = 1")?;

    let (dup_groups, dup_group_count, dup_extra, hashed) = detect_duplicates(db, opts.hash_duplicates)?;

    let mut out = DoctorReport {
        summary: DoctorSummary {
            missing_cover,
            missing_lyrics,
            missing_metadata,
            missing_files,
            duplicate_groups: dup_group_count,
            duplicate_files: dup_extra,
            naming_issues: 0,
        },
        duplicates: dup_groups,
        hashed,
        ..Default::default()
    };
    if !opts.detail {
        out.summary.naming_issues = count_quick_naming(db)?;
        return Ok(out);
    }

    let mut truncated = false;
    out.missing_cover = db
        .tracks_where(&cond_missing_cover(), ORDER_DEFAULT, MAX_DETAIL_ITEMS, 0)?
        .iter()
        .map(IssueTrack::from)
        .collect();
    if missing_cover > MAX_DETAIL_ITEMS {
        truncated = true;
    }
    out.missing_lyrics = db
        .tracks_where(&cond_missing_lyrics(), ORDER_DEFAULT, MAX_DETAIL_ITEMS, 0)?
        .iter()
        .map(IssueTrack::from)
        .collect();
    if missing_lyrics > MAX_DETAIL_ITEMS {
        truncated = true;
    }
    out.missing_metadata = db
        .tracks_where(&cond_missing_metadata(), ORDER_DEFAULT, MAX_DETAIL_ITEMS, 0)?
        .iter()
        .map(IssueTrack::from)
        .collect();
    if missing_metadata > MAX_DETAIL_ITEMS {
        truncated = true;
    }
    out.missing_files = db
        .tracks_where("t.missing = 1", ORDER_DEFAULT, MAX_DETAIL_ITEMS, 0)?
        .iter()
        .map(IssueTrack::from)
        .collect();
    if missing_files > MAX_DETAIL_ITEMS {
        truncated = true;
    }
    let (naming, naming_total) = list_naming_issues(db, MAX_DETAIL_ITEMS as i64)?;
    out.naming = naming;
    out.summary.naming_issues = naming_total;
    if naming_total > MAX_DETAIL_ITEMS {
        truncated = true;
    }
    if dup_group_count as usize > MAX_DUP_GROUPS {
        truncated = true;
    }
    out.truncated = truncated;
    Ok(out)
}

// ---------------------------------------------------------------------------- filename guessing

fn strip_track_prefix(s: &str) -> &str {
    let t = s.trim();
    if t.is_empty() {
        return t;
    }
    let mut cut = 0usize;
    let mut chars = t.char_indices().peekable();
    match chars.peek().map(|(_, c)| *c) {
        Some('[') | Some('(') => {
            let close = if t.starts_with('[') { ']' } else { ')' };
            if let Some(pos) = t.find(close) {
                let inner = &t[1..pos];
                if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
                    cut = pos + 1;
                }
            }
        }
        Some(c) if c.is_ascii_digit() => {
            let mut n = 0usize;
            for (i, ch) in t.char_indices() {
                if ch.is_ascii_digit() && n < 3 {
                    n += 1;
                    cut = i + ch.len_utf8();
                } else {
                    break;
                }
            }
            // Only treat as a track number when followed by a separator.
            let rest = t[cut..].chars().next();
            if !matches!(rest, Some('.' | '-' | '_' | ' ' | '、' | '．' | ')' | ']')) {
                cut = 0;
            }
        }
        _ => {}
    }
    if cut == 0 {
        return t;
    }
    let rest = t[cut..].trim_start_matches(|c: char| matches!(c, '.' | '-' | '_' | ' ' | '、' | '．' | ')' | ']'));
    let rest = rest.trim();
    if rest.is_empty() {
        t
    } else {
        rest
    }
}

/// Best-effort `(title, artist)` guess from a file name. Used only when tags are missing.
pub fn guess_from_filename(filename: &str) -> (String, String) {
    let stem = match filename.rsplit_once('.') {
        Some((a, _)) if !a.is_empty() => a,
        _ => filename,
    };
    let s = strip_track_prefix(stem.trim());
    if let Some((a, b)) = s.split_once(" - ") {
        let a = a.trim();
        let b = b.trim();
        if !a.is_empty() && !b.is_empty() {
            return (b.to_string(), a.to_string());
        }
    }
    let parts: Vec<&str> = s
        .split(['-', '–', '—'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() >= 3 {
        return (
            parts[parts.len() - 1].to_string(),
            parts[parts.len() - 2].to_string(),
        );
    }
    if parts.len() == 2 {
        return (parts[1].to_string(), parts[0].to_string());
    }
    (s.trim().to_string(), String::new())
}

fn file_stem(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((a, _)) if !a.is_empty() => a.trim().to_string(),
        _ => filename.trim().to_string(),
    }
}

/// True when the library title is just a placeholder derived from the file name (untagged file).
pub fn title_is_placeholder(track: &Track) -> bool {
    let t = track.title.trim();
    if t.is_empty() {
        return true;
    }
    let stem = file_stem(&track.filename);
    let artist_unknown = track.artist == UNKNOWN_ARTIST || track.artist.trim().is_empty();
    t.eq_ignore_ascii_case(&stem) && (artist_unknown || track.album == UNKNOWN_ALBUM || t == track.filename)
}

/// What we know about a track before a repair, used both for lookup queries and local guesses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackGuess {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub title_placeholder: bool,
    pub artist_unknown: bool,
    pub album_unknown: bool,
}

pub fn guess_track(track: &Track) -> TrackGuess {
    let (ft, fa) = guess_from_filename(&track.filename);
    let title_placeholder = title_is_placeholder(track);
    let artist_unknown = track.artist == UNKNOWN_ARTIST || track.artist.trim().is_empty();
    let album_unknown = track.album == UNKNOWN_ALBUM || track.album.trim().is_empty();
    let title = if title_placeholder {
        if ft.trim().is_empty() { file_stem(&track.filename) } else { ft }
    } else {
        track.title.trim().to_string()
    };
    let artist = if artist_unknown { fa } else { track.artist.trim().to_string() };
    let album = if album_unknown { String::new() } else { track.album.trim().to_string() };
    TrackGuess {
        title,
        artist,
        album,
        title_placeholder,
        artist_unknown,
        album_unknown,
    }
}

// ---------------------------------------------------------------------------- repair plan

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRequest {
    /// Subset of `metadata` / `cover` / `lyrics`; `None` means all three.
    #[serde(default)]
    pub kinds: Option<Vec<String>>,
    /// Allow iTunes lookup for missing tags / cover art.
    #[serde(default = "default_true")]
    pub online_metadata: bool,
    /// Allow the four online lyrics sources for missing lyrics.
    #[serde(default = "default_true")]
    pub online_lyrics: bool,
    /// Max tracks to evaluate in this batch.
    #[serde(default)]
    pub limit: Option<usize>,
    /// Number of already evaluated candidates to skip (paging for "next batch").
    #[serde(default)]
    pub offset: usize,
}

impl Default for PlanRequest {
    fn default() -> Self {
        Self {
            kinds: None,
            online_metadata: true,
            online_lyrics: true,
            limit: None,
            offset: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DoctorChange {
    /// title | artist | album | cover | lyrics
    pub kind: String,
    pub label: String,
    pub before: String,
    pub after: String,
    /// Small preview (cover data URL or first lyric lines).
    #[serde(default)]
    pub preview: Option<String>,
    #[serde(default)]
    pub lines: i64,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorPlanItem {
    pub track_id: i64,
    pub path: String,
    pub filename: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub changes: Vec<DoctorChange>,
    pub source: String,
    pub match_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorSkipped {
    pub track_id: i64,
    pub title: String,
    pub artist: String,
    pub filename: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorPlan {
    pub id: String,
    pub created_at: i64,
    pub items: Vec<DoctorPlanItem>,
    pub skipped: Vec<DoctorSkipped>,
    /// Total candidate tracks matching the requested kinds.
    pub candidate_total: i64,
    /// Candidates not evaluated yet (use as `offset` for the next preview).
    pub next_offset: usize,
    pub truncated: i64,
    pub online_metadata: bool,
    pub online_lyrics: bool,
}

/// Internal payload for a planned repair (never sent to the UI as-is).
#[derive(Debug, Clone, Default)]
pub struct RepairPayload {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover_bytes: Option<Vec<u8>>,
    pub cover_mime: Option<String>,
    pub lyrics: Option<LyricsDoc>,
    /// Set when the lyrics should be written as a sidecar `.lrc` (online result).
    pub lyrics_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PendingRepair {
    pub plan: DoctorPlan,
    pub payloads: HashMap<i64, RepairPayload>,
}

#[derive(Debug, Clone, Default)]
pub struct MetaHit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover: Option<Vec<u8>>,
    pub source: String,
    pub note: String,
}

/// Sources used to enrich missing metadata / covers / lyrics. Tests inject a fake source.
pub trait RepairSource {
    fn lookup(&self, guess: &TrackGuess, duration_ms: i64, want_cover: bool) -> Option<MetaHit>;
    fn lyrics(&self, title: &str, artist: &str, album: &str, duration_ms: i64) -> Option<LyricsDoc>;
}

static PLAN_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn norm_text(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn char_overlap(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut ca: Vec<char> = a.chars().collect();
    ca.sort_unstable();
    ca.dedup();
    let mut cb: Vec<char> = b.chars().collect();
    cb.sort_unstable();
    cb.dedup();
    let common = ca.iter().filter(|c| cb.binary_search(c).is_ok()).count();
    common as f64 / ca.len().max(cb.len()) as f64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItunesItem {
    pub track_name: String,
    pub artist_name: String,
    pub collection_name: String,
    pub artwork_url: String,
    pub track_time_ms: i64,
}

/// Parses an iTunes Search API response into candidate songs.
pub fn parse_itunes_results(json: &serde_json::Value) -> Vec<ItunesItem> {
    let mut out = Vec::new();
    let Some(arr) = json.get("results").and_then(|v| v.as_array()) else { return out };
    for v in arr {
        let track_name = v.get("trackName").and_then(|s| s.as_str()).unwrap_or("").trim().to_string();
        if track_name.is_empty() {
            continue;
        }
        out.push(ItunesItem {
            track_name,
            artist_name: v.get("artistName").and_then(|s| s.as_str()).unwrap_or("").trim().to_string(),
            collection_name: v.get("collectionName").and_then(|s| s.as_str()).unwrap_or("").trim().to_string(),
            artwork_url: v.get("artworkUrl100").and_then(|s| s.as_str()).unwrap_or("").trim().to_string(),
            track_time_ms: v.get("trackTimeMillis").and_then(|n| n.as_i64()).unwrap_or(0),
        });
    }
    out
}

/// Picks the best matching iTunes candidate by title / artist similarity and duration.
pub fn pick_itunes_match(
    query_title: &str,
    query_artist: &str,
    duration_ms: i64,
    items: &[ItunesItem],
) -> Option<(ItunesItem, String)> {
    let nq = norm_text(query_title);
    if nq.is_empty() {
        return None;
    }
    let nqa = norm_text(query_artist);
    let mut best: Option<(i32, ItunesItem, String)> = None;
    for it in items {
        let nt = norm_text(&it.track_name);
        if nt.is_empty() {
            continue;
        }
        let title_score = if nt == nq {
            60
        } else if nt.contains(&nq) || nq.contains(&nt) {
            42
        } else {
            continue;
        };
        let artist_score = if nqa.is_empty() {
            0
        } else {
            let r = char_overlap(&nqa, &norm_text(&it.artist_name));
            if r >= 0.6 {
                (25.0 * r) as i32
            } else if r >= 0.4 {
                8
            } else {
                continue;
            }
        };
        let dur_score = if duration_ms > 0 && it.track_time_ms > 0 {
            let diff = (duration_ms - it.track_time_ms).abs();
            if diff <= 3000 {
                15
            } else if diff <= 8000 {
                6
            } else if diff <= 20000 {
                -5
            } else {
                -20
            }
        } else {
            0
        };
        let score = title_score + artist_score + dur_score;
        if score < 54 {
            continue;
        }
        let note = if it.collection_name.is_empty() {
            format!("iTunes 匹配「{} / {}」", it.track_name, it.artist_name)
        } else {
            format!("iTunes 匹配「{} / {} · {}」", it.track_name, it.artist_name, it.collection_name)
        };
        if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
            best = Some((score, it.clone(), note));
        }
    }
    best.map(|(_, it, note)| (it, note))
}

fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn image_data_url(bytes: &[u8]) -> String {
    let mime = sniff_image(bytes).unwrap_or("image/jpeg");
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{mime};base64,{b64}")
}

/// Formats timed lyric lines as LRC text (translations are written on a second line with the
/// same timestamp, which `lyrics::parse_lrc` merges back together).
pub fn doc_to_lrc(doc: &LyricsDoc) -> String {
    let mut out = String::new();
    for l in &doc.lines {
        if l.time_ms > 0 {
            let ts = fmt_timestamp(l.time_ms);
            out.push_str(&format!("[{ts}]{}\n", l.text));
            if let Some(tr) = &l.translation {
                if !tr.trim().is_empty() {
                    out.push_str(&format!("[{ts}]{tr}\n"));
                }
            }
        } else {
            out.push_str(l.text.trim());
            out.push('\n');
        }
    }
    out
}

fn fmt_timestamp(ms: i64) -> String {
    let ms = ms.max(0);
    format!("{:02}:{:02}.{:02}", ms / 60_000, (ms % 60_000) / 1000, (ms % 1000) / 10)
}

fn lyrics_preview(doc: &LyricsDoc) -> String {
    doc.lines
        .iter()
        .map(|l| l.text.trim())
        .filter(|t| !t.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join(" / ")
}

fn lyrics_source_label(source: &str) -> &'static str {
    match source {
        "qq" => "QQ 音乐",
        "kugou" => "酷狗音乐",
        "netease" => "网易云音乐",
        "lrclib" => "LRCLIB",
        "embedded" => "内嵌歌词",
        "lrc" => ".lrc 文件",
        "krc" => ".krc 文件",
        "manual" => "手动歌词",
        _ => "在线歌词",
    }
}

/// Builds a repair preview for missing metadata / cover / lyrics without touching any file.
pub fn build_plan(db: &Db, req: &PlanRequest, source: &dyn RepairSource, now: i64) -> Result<PendingRepair> {
    let kinds = req.kinds.clone().unwrap_or_else(|| vec!["metadata".into(), "cover".into(), "lyrics".into()]);
    let want_meta = kinds.iter().any(|k| k == "metadata");
    let want_cover = kinds.iter().any(|k| k == "cover");
    let want_lyrics = kinds.iter().any(|k| k == "lyrics");

    let mut conds: Vec<String> = Vec::new();
    if want_meta {
        conds.push(cond_missing_metadata());
    }
    if want_cover {
        conds.push(cond_missing_cover());
    }
    if want_lyrics {
        conds.push(cond_missing_lyrics());
    }
    if conds.is_empty() {
        return Err(anyhow!("没有选择要修复的项目"));
    }
    let union = conds.join(" OR ");
    let full_cond = format!("t.missing = 0 AND ({union})");
    let candidate_total = count_where(db, &full_cond)?;

    let limit = req.limit.unwrap_or(MAX_PLAN_ITEMS).clamp(1, MAX_PLAN_ITEMS) as i64;
    // Prioritise tracks missing metadata, then missing cover, then missing lyrics.
    let meta_rank = if want_meta { format!("({})", cond_missing_metadata()) } else { "0".to_string() };
    let cover_rank = if want_cover { format!("({})", cond_missing_cover()) } else { "0".to_string() };
    let order = format!(
        "CASE WHEN {meta_rank} THEN 0 WHEN {cover_rank} THEN 1 ELSE 2 END, {ORDER_DEFAULT}"
    );
    let offset = req.offset as i64;
    let tracks = db.tracks_where(&full_cond, &order, limit, offset)?;

    let id = format!(
        "plan-{now}-{}",
        PLAN_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let mut payloads = HashMap::new();

    for track in &tracks {
        let guess = guess_track(track);
        let need_meta = want_meta && (guess.title_placeholder || guess.artist_unknown || guess.album_unknown);
        let need_cover = want_cover && track.cover_key.is_none();
        let need_lyrics = want_lyrics && !track.has_lyrics;
        if !need_meta && !need_cover && !need_lyrics {
            continue;
        }

        let mut changes: Vec<DoctorChange> = Vec::new();
        let mut payload = RepairPayload::default();
        let mut sources: Vec<String> = Vec::new();
        let mut notes: Vec<String> = Vec::new();

        // ---- metadata + cover (iTunes when online, filename guess otherwise)
        let mut hit: Option<MetaHit> = None;
        if req.online_metadata && (need_meta || need_cover) && !guess.title.trim().is_empty() {
            hit = source.lookup(&guess, track.duration_ms, need_cover);
        }
        if let Some(h) = &hit {
            if !h.note.is_empty() {
                notes.push(h.note.clone());
            }
        }

        if need_meta {
            // Title: only replace a placeholder (untagged file stem), never a real tag.
            if guess.title_placeholder {
                let cand = hit
                    .as_ref()
                    .and_then(|h| h.title.clone())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| guess.title.clone());
                let cand = cand.trim().to_string();
                if !cand.is_empty() && !cand.eq_ignore_ascii_case(&track.title) && !is_meaningless_stem(&cand) {
                    // Prefer online source for the source label; filename guess is local.
                    changes.push(DoctorChange {
                        kind: "title".into(),
                        label: "标题".into(),
                        before: track.title.clone(),
                        after: cand.clone(),
                        preview: None,
                        lines: 0,
                        note: if hit.as_ref().and_then(|h| h.title.clone()).is_some() {
                            "在线匹配".into()
                        } else {
                            "由文件名推断".into()
                        },
                    });
                    payload.title = Some(cand);
                    sources.push(if hit.as_ref().and_then(|h| h.title.clone()).is_some() {
                        "iTunes".into()
                    } else {
                        "文件名".into()
                    });
                }
            }
            if guess.artist_unknown {
                let cand = hit
                    .as_ref()
                    .and_then(|h| h.artist.clone())
                    .filter(|s| !s.trim().is_empty() && s.trim() != UNKNOWN_ARTIST)
                    .unwrap_or_else(|| guess.artist.clone());
                let cand = cand.trim().to_string();
                if !cand.is_empty() {
                    changes.push(DoctorChange {
                        kind: "artist".into(),
                        label: "艺人".into(),
                        before: track.artist.clone(),
                        after: cand.clone(),
                        preview: None,
                        lines: 0,
                        note: if hit.as_ref().and_then(|h| h.artist.clone()).is_some() {
                            "在线匹配".into()
                        } else {
                            "由文件名推断".into()
                        },
                    });
                    payload.artist = Some(cand);
                    if hit.as_ref().and_then(|h| h.artist.clone()).is_none() {
                        sources.push("文件名".into());
                    } else {
                        sources.push("iTunes".into());
                    }
                }
            }
            if guess.album_unknown {
                let cand = hit
                    .as_ref()
                    .and_then(|h| h.album.clone())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && s != UNKNOWN_ALBUM);
                if let Some(cand) = cand {
                    changes.push(DoctorChange {
                        kind: "album".into(),
                        label: "专辑".into(),
                        before: track.album.clone(),
                        after: cand.clone(),
                        preview: None,
                        lines: 0,
                        note: "在线匹配".into(),
                    });
                    payload.album = Some(cand);
                    sources.push("iTunes".into());
                }
            }
        }

        if need_cover {
            if let Some(bytes) = hit.as_ref().and_then(|h| h.cover.clone()) {
                let mime = sniff_image(&bytes).map(|s| s.to_string());
                if mime.is_some() {
                    changes.push(DoctorChange {
                        kind: "cover".into(),
                        label: "封面".into(),
                        before: "无封面".into(),
                        after: "写入内嵌封面".into(),
                        preview: Some(image_data_url(&bytes)),
                        lines: 0,
                        note: "在线匹配".into(),
                    });
                    payload.cover_mime = mime;
                    payload.cover_bytes = Some(bytes);
                    sources.push("iTunes".into());
                }
            }
        }

        // ---- lyrics: local sources first, then online when allowed
        if need_lyrics {
            let local = lyrics::read_local_lyrics(Path::new(&track.path), track.id);
            if let Some(doc) = local {
                if !doc.lines.is_empty() {
                    let n = doc.lines.len() as i64;
                    changes.push(DoctorChange {
                        kind: "lyrics".into(),
                        label: "歌词".into(),
                        before: "无歌词".into(),
                        after: format!("{}（{n} 行）", lyrics_source_label(&doc.source)),
                        preview: Some(lyrics_preview(&doc)),
                        lines: n,
                        note: "本地已有歌词，仅更新曲库索引".into(),
                    });
                    sources.push("本地歌词".into());
                    payload.lyrics = Some(doc);
                }
            } else if req.online_lyrics && !guess.title.trim().is_empty() && !is_meaningless_stem(&guess.title) {
                let artist = if guess.artist_unknown { "" } else { guess.artist.as_str() };
                if let Some(mut doc) = source.lyrics(&guess.title, artist, &guess.album, track.duration_ms) {
                    if !doc.lines.is_empty() {
                        doc.track_id = track.id;
                        let n = doc.lines.len() as i64;
                        let label = lyrics_source_label(&doc.source);
                        let text = doc_to_lrc(&doc);
                        changes.push(DoctorChange {
                            kind: "lyrics".into(),
                            label: "歌词".into(),
                            before: "无歌词".into(),
                            after: format!("写入 .lrc · {label}（{n} 行）"),
                            preview: Some(lyrics_preview(&doc)),
                            lines: n,
                            note: format!("在线歌词 · {label}"),
                        });
                        sources.push("在线歌词".into());
                        payload.lyrics_text = Some(text);
                        payload.lyrics = Some(doc);
                    }
                }
            }
        }

        if changes.is_empty() {
            let reason = if want_lyrics && !want_meta && !want_cover
                || need_lyrics
            {
                if req.online_lyrics || req.online_metadata {
                    "未找到匹配的修复内容".to_string()
                } else {
                    "离线模式下未找到可用信息".to_string()
                }
            } else {
                "未找到匹配的修复内容".to_string()
            };
            skipped.push(DoctorSkipped {
                track_id: track.id,
                title: track.title.clone(),
                artist: track.artist.clone(),
                filename: track.filename.clone(),
                reason,
            });
            continue;
        }
        sources.sort();
        sources.dedup();
        items.push(DoctorPlanItem {
            track_id: track.id,
            path: track.path.clone(),
            filename: track.filename.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            changes,
            source: sources.join(" + "),
            match_note: notes.join("；"),
        });
        payloads.insert(track.id, payload);
    }

    let processed = tracks.len();
    let next_offset = (req.offset + processed).min(candidate_total.max(0) as usize);
    let truncated = (candidate_total - next_offset as i64).max(0);
    Ok(PendingRepair {
        plan: DoctorPlan {
            id,
            created_at: now,
            items,
            skipped,
            candidate_total,
            next_offset,
            truncated,
            online_metadata: req.online_metadata,
            online_lyrics: req.online_lyrics,
        },
        payloads,
    })
}

// ---------------------------------------------------------------------------- apply

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ApplyItemResult {
    pub track_id: i64,
    pub path: String,
    pub title: String,
    pub changes: Vec<String>,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub batch_id: i64,
    /// Journal rows written (a track with tags + lyrics counts as 2).
    pub applied: i64,
    /// Failed parts.
    pub failed: i64,
    /// Tracks fully applied.
    pub fixed_tracks: i64,
    pub items: Vec<ApplyItemResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct TagBefore {
    fields: TagFields,
    had_cover: bool,
    /// File name inside `doctor_undo/<batch>/` holding the original cover bytes.
    cover_backup: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct LyricsBefore {
    lrc_created: Option<String>,
    prev_has_lyrics: bool,
    prev_lyrics_source: String,
}

fn undo_dir(db: &Db, batch_id: i64) -> PathBuf {
    db.data_dir.join("doctor_undo").join(batch_id.to_string())
}

fn insert_item(
    db: &Db,
    batch_id: i64,
    track_id: i64,
    path: &str,
    kind: &str,
    title: &str,
    before_json: &str,
    after_json: &str,
    now: i64,
) -> Result<i64> {
    db.conn.execute(
        "INSERT INTO doctor_items (batch_id, track_id, path, kind, title, before_json, after_json, reverted, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
        params![batch_id, track_id, path, kind, title, before_json, after_json, now],
    )?;
    Ok(db.conn.last_insert_rowid())
}

fn lrc_target(path: &Path) -> PathBuf {
    let mut p = path.to_path_buf();
    p.set_extension("lrc");
    p
}

/// Applies the selected items of a preview: writes tags / cover / lyrics, records a rollback
/// journal and refreshes the library index. Never deletes audio files.
pub fn apply_plan(db: &Db, pending: &PendingRepair, selected: &[i64], now: i64) -> Result<ApplyResult> {
    let chosen: std::collections::HashSet<i64> = selected.iter().copied().collect();
    let items: Vec<&DoctorPlanItem> = pending
        .plan
        .items
        .iter()
        .filter(|it| chosen.is_empty() || chosen.contains(&it.track_id))
        .collect();
    if items.is_empty() {
        return Err(anyhow!("没有选中要修复的项目"));
    }
    db.conn.execute(
        "INSERT INTO doctor_batches (created_at, applied_count, failed_count, reverted_at) VALUES (?1, 0, 0, 0)",
        params![now],
    )?;
    let batch_id = db.conn.last_insert_rowid();
    let udir = undo_dir(db, batch_id);
    let _ = std::fs::create_dir_all(&udir);

    let mut result = ApplyResult { batch_id, ..Default::default() };
    for item in items {
        let Some(payload) = pending.payloads.get(&item.track_id) else { continue };
        let Some(track) = db.track_by_id(item.track_id)? else {
            result.failed += 1;
            result.items.push(ApplyItemResult {
                track_id: item.track_id,
                path: item.path.clone(),
                title: item.title.clone(),
                changes: vec![],
                ok: false,
                error: Some("曲库中已找不到这首歌".into()),
            });
            continue;
        };
        let path = PathBuf::from(&track.path);
        if !path.exists() {
            result.failed += 1;
            result.items.push(ApplyItemResult {
                track_id: track.id,
                path: track.path.clone(),
                title: track.title.clone(),
                changes: vec![],
                ok: false,
                error: Some("文件不存在或已被移动".into()),
            });
            continue;
        }

        let mut applied_changes: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut parts_ok = 0i64;

        // ---- tags + cover
        let needs_tags = payload.title.is_some() || payload.artist.is_some() || payload.album.is_some();
        let needs_cover = payload.cover_bytes.as_ref().map(|b| !b.is_empty()).unwrap_or(false);
        if needs_tags || needs_cover {
            match apply_tag_part(db, batch_id, &udir, &track, &path, item, payload, now) {
                Ok(changes) => {
                    if !changes.is_empty() {
                        parts_ok += 1;
                        applied_changes.extend(changes);
                    }
                }
                Err(e) => errors.push(e),
            }
        }

        // ---- lyrics
        if let Some(doc) = &payload.lyrics {
            match apply_lyrics_part(db, batch_id, &track, &path, item, doc, payload.lyrics_text.as_deref(), now) {
                Ok(changes) => {
                    if !changes.is_empty() {
                        parts_ok += 1;
                        applied_changes.extend(changes);
                    }
                }
                Err(e) => errors.push(e),
            }
        }

        if errors.is_empty() {
            result.items.push(ApplyItemResult {
                track_id: track.id,
                path: track.path.clone(),
                title: track.title.clone(),
                changes: applied_changes,
                ok: parts_ok > 0,
                error: if parts_ok > 0 { None } else { Some("没有可写入的改动".into()) },
            });
            if parts_ok > 0 {
                result.fixed_tracks += 1;
            } else {
                result.failed += 1;
            }
        } else {
            result.failed += errors.len() as i64;
            let ok = parts_ok > 0;
            if ok {
                result.fixed_tracks += 1;
            }
            result.items.push(ApplyItemResult {
                track_id: track.id,
                path: track.path.clone(),
                title: track.title.clone(),
                changes: applied_changes,
                ok,
                error: Some(errors.join("；")),
            });
        }
    }

    result.applied = db.conn.query_row(
        "SELECT COUNT(*) FROM doctor_items WHERE batch_id = ?1",
        params![batch_id],
        |r| r.get(0),
    )?;
    db.conn.execute(
        "UPDATE doctor_batches SET applied_count = ?2, failed_count = ?3 WHERE id = ?1",
        params![batch_id, result.applied, result.failed],
    )?;
    prune_batches(db, BATCHES_KEEP)?;
    if result.applied == 0 {
        let _ = std::fs::remove_dir_all(&udir);
    }
    Ok(result)
}

fn apply_tag_part(
    db: &Db,
    batch_id: i64,
    udir: &Path,
    track: &Track,
    path: &Path,
    item: &DoctorPlanItem,
    payload: &RepairPayload,
    now: i64,
) -> Result<Vec<String>, String> {
    let info = tag_edit::read_file(path).map_err(|e| format!("读取标签失败：{e}"))?;
    let mut fields = info.fields.clone();
    let mut changes: Vec<String> = Vec::new();

    if let Some(t) = &payload.title {
        if fields.title.trim().is_empty() || title_is_placeholder(track) {
            fields.title = t.clone();
            changes.push(format!("标题 → {t}"));
        }
    }
    if let Some(a) = &payload.artist {
        if fields.artist.trim().is_empty() || fields.artist == UNKNOWN_ARTIST {
            fields.artist = a.clone();
            changes.push(format!("艺人 → {a}"));
        }
    }
    if let Some(al) = &payload.album {
        if fields.album.trim().is_empty() || fields.album == UNKNOWN_ALBUM {
            fields.album = al.clone();
            changes.push(format!("专辑 → {al}"));
        }
    }

    let mut cover_edit: Option<TagCoverEdit> = None;
    let mut tmp_cover: Option<PathBuf> = None;
    let mut cover_backup: Option<String> = None;
    if let Some(bytes) = payload.cover_bytes.as_ref().filter(|b| !b.is_empty()) {
        let ext = match payload.cover_mime.as_deref().and_then(sniff_image_ext) {
            Some(e) => e,
            None => "jpg",
        };
        let tmp = udir.join(format!("cover-set-{}.{ext}", track.id));
        std::fs::write(&tmp, bytes).map_err(|e| format!("无法写入临时封面：{e}"))?;
        tmp_cover = Some(tmp.clone());
        cover_edit = Some(TagCoverEdit {
            action: "set".into(),
            file: Some(tmp.to_string_lossy().to_string()),
        });
        if info.has_cover {
            if let Some((orig, _mime)) = tag_edit::embedded_cover_bytes(path) {
                let name = format!("cover-orig-{}.img", track.id);
                std::fs::write(udir.join(&name), &orig)
                    .map_err(|e| format!("无法备份原封面：{e}"))?;
                cover_backup = Some(name);
            } else {
                return Err("原封面无法备份，已跳过封面替换".into());
            }
        }
        changes.push("封面 → 已写入内嵌封面".to_string());
    }

    if changes.is_empty() {
        if let Some(t) = &tmp_cover {
            let _ = std::fs::remove_file(t);
        }
        return Ok(vec![]);
    }

    let before = TagBefore {
        fields: info.fields.clone(),
        had_cover: info.has_cover,
        cover_backup: cover_backup.clone(),
    };
    let guard = std::fs::read(path).ok();
    let written = tag_edit::write_file(path, &fields, cover_edit.as_ref());
    if let Some(t) = &tmp_cover {
        let _ = std::fs::remove_file(t);
    }
    if let Err(e) = written {
        if let (Some(bytes), Ok(meta)) = (guard.as_ref(), std::fs::metadata(path)) {
            if meta.len() <= 300 * 1024 * 1024 {
                let _ = std::fs::write(path, bytes);
            }
        }
        // Remove a cover backup that was created for a write that never landed.
        if let Some(name) = &cover_backup {
            let _ = std::fs::remove_file(udir.join(name));
        }
        return Err(format!("写入标签失败：{e}"));
    }
    let before_json = serde_json::to_string(&before).map_err(|e| e.to_string())?;
    let after_json = serde_json::to_string(&changes).map_err(|e| e.to_string())?;
    insert_item(db, batch_id, track.id, &track.path, "tags", &track.title, &before_json, &after_json, now)
        .map_err(|e| format!("写入修复记录失败：{e}"))?;
    if let Err(e) = tag_edit::sync_library_track(db, path) {
        // The file itself was written; report a soft warning through the change list.
        return Ok({
            changes.push(format!("曲库索引刷新失败：{e}"));
            changes
        });
    }
    let _ = item;
    Ok(changes)
}

fn sniff_image_ext(mime: &str) -> Option<&'static str> {
    match mime {
        "image/jpeg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

fn apply_lyrics_part(
    db: &Db,
    batch_id: i64,
    track: &Track,
    path: &Path,
    item: &DoctorPlanItem,
    doc: &LyricsDoc,
    lyrics_text: Option<&str>,
    now: i64,
) -> Result<Vec<String>, String> {
    let mut before = LyricsBefore {
        lrc_created: None,
        prev_has_lyrics: track.has_lyrics,
        prev_lyrics_source: track.lyrics_source.clone(),
    };
    let mut changes: Vec<String> = Vec::new();
    if let Some(text) = lyrics_text {
        if text.trim().is_empty() {
            return Err("歌词内容为空".into());
        }
        let target = lrc_target(path);
        if !target.exists() {
            std::fs::write(&target, text.as_bytes()).map_err(|e| format!("写入 .lrc 失败：{e}"))?;
            before.lrc_created = Some(target.to_string_lossy().to_string());
            changes.push(format!(
                "歌词 → 写入 {}（{} 行）",
                target
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("同目录 .lrc"),
                doc.lines.len()
            ));
        } else {
            // A .lrc appeared between preview and apply: only refresh the index.
            changes.push("歌词 → 已有 .lrc 文件，刷新曲库索引".into());
        }
    } else {
        changes.push(format!("歌词 → 使用{}（{} 行）", lyrics_source_label(&doc.source), doc.lines.len()));
    }
    let source = if before.lrc_created.is_some() {
        "lrc".to_string()
    } else if !doc.source.is_empty() && doc.source != "none" {
        doc.source.clone()
    } else {
        "lrc".to_string()
    };
    db.set_track_lyrics_source(track.id, true, &source)
        .map_err(|e| format!("更新曲库索引失败：{e}"))?;
    let before_json = serde_json::to_string(&before).map_err(|e| e.to_string())?;
    let after_json = serde_json::to_string(&changes).map_err(|e| e.to_string())?;
    insert_item(db, batch_id, track.id, &track.path, "lyrics", &track.title, &before_json, &after_json, now)
        .map_err(|e| format!("写入修复记录失败：{e}"))?;
    let _ = item;
    Ok(changes)
}

// ---------------------------------------------------------------------------- batches / rollback

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorBatchInfo {
    pub id: i64,
    pub created_at: i64,
    pub applied_count: i64,
    pub failed_count: i64,
    pub reverted_at: i64,
    /// Journal rows not yet reverted (0 when fully rolled back).
    pub pending_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackFailure {
    pub path: String,
    pub title: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RollbackResult {
    pub batch_id: i64,
    pub restored: i64,
    pub failed: Vec<RollbackFailure>,
    /// True when no item is left un-reverted.
    pub reverted: bool,
}

/// Keeps only the newest `keep` batches (and removes their undo snapshots).
pub fn prune_batches(db: &Db, keep: usize) -> Result<usize> {
    let mut stmt = db.conn.prepare(
        "SELECT id FROM doctor_batches ORDER BY id DESC LIMIT -1 OFFSET ?1",
    )?;
    let ids: Vec<i64> = stmt
        .query_map(params![keep as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    let mut removed = 0usize;
    for id in ids {
        db.conn.execute("DELETE FROM doctor_items WHERE batch_id = ?1", params![id])?;
        db.conn.execute("DELETE FROM doctor_batches WHERE id = ?1", params![id])?;
        let _ = std::fs::remove_dir_all(db.data_dir.join("doctor_undo").join(id.to_string()));
        removed += 1;
    }
    Ok(removed)
}

pub fn list_batches(db: &Db) -> Result<Vec<DoctorBatchInfo>> {
    let mut stmt = db.conn.prepare(
        "SELECT b.id, b.created_at, b.applied_count, b.failed_count, b.reverted_at, \
         (SELECT COUNT(*) FROM doctor_items i WHERE i.batch_id = b.id AND i.reverted = 0) \
         FROM doctor_batches b ORDER BY b.id DESC LIMIT 20",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(DoctorBatchInfo {
                id: r.get(0)?,
                created_at: r.get(1)?,
                applied_count: r.get(2)?,
                failed_count: r.get(3)?,
                reverted_at: r.get(4)?,
                pending_count: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

struct JournalRow {
    id: i64,
    track_id: i64,
    path: String,
    kind: String,
    title: String,
    before_json: String,
    reverted: bool,
}

/// Rolls back every non-reverted journal row of a batch: restores tag fields and the original
/// cover, removes `.lrc` files created by the batch, and restores the lyrics index flags.
pub fn rollback_batch(db: &Db, batch_id: i64, now: i64) -> Result<RollbackResult> {
    let reverted_at: i64 = db
        .conn
        .query_row(
            "SELECT reverted_at FROM doctor_batches WHERE id = ?1",
            params![batch_id],
            |r| r.get(0),
        )
        .map_err(|_| anyhow!("找不到该修复批次"))?;
    if reverted_at != 0 {
        return Err(anyhow!("该批次已经回滚过了"));
    }
    let udir = undo_dir(db, batch_id);
    let mut stmt = db.conn.prepare(
        "SELECT id, track_id, path, kind, title, before_json, reverted FROM doctor_items WHERE batch_id = ?1 ORDER BY id DESC",
    )?;
    let rows: Vec<JournalRow> = stmt
        .query_map(params![batch_id], |r| {
            Ok(JournalRow {
                id: r.get(0)?,
                track_id: r.get(1)?,
                path: r.get(2)?,
                kind: r.get(3)?,
                title: r.get(4)?,
                before_json: r.get(5)?,
                reverted: r.get::<_, i64>(6)? != 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);

    let mut res = RollbackResult { batch_id, ..Default::default() };
    let mut attempted = 0i64;
    for row in rows.iter().filter(|r| !r.reverted) {
        attempted += 1;
        let path = PathBuf::from(&row.path);
        let outcome: Result<(), String> = match row.kind.as_str() {
            "tags" => rollback_tags(db, &udir, &path, &row.before_json),
            "lyrics" => rollback_lyrics(db, row, &row.before_json),
            other => Err(format!("未知的记录类型：{other}")),
        };
        match outcome {
            Ok(()) => {
                db.conn.execute("UPDATE doctor_items SET reverted = 1 WHERE id = ?1", params![row.id])?;
                res.restored += 1;
            }
            Err(e) => res.failed.push(RollbackFailure {
                path: row.path.clone(),
                title: row.title.clone(),
                error: e,
            }),
        }
    }
    let pending: i64 = db.conn.query_row(
        "SELECT COUNT(*) FROM doctor_items WHERE batch_id = ?1 AND reverted = 0",
        params![batch_id],
        |r| r.get(0),
    )?;
    res.reverted = pending == 0;
    if pending == 0 {
        db.conn.execute(
            "UPDATE doctor_batches SET reverted_at = ?2 WHERE id = ?1",
            params![batch_id, now],
        )?;
        let _ = std::fs::remove_dir_all(&udir);
    }
    let _ = attempted;
    Ok(res)
}

fn rollback_tags(db: &Db, udir: &Path, path: &Path, before_json: &str) -> Result<(), String> {
    let before: TagBefore = serde_json::from_str(before_json).map_err(|e| format!("快照解析失败：{e}"))?;
    if !path.exists() {
        return Err("文件不存在或已被移动".into());
    }
    let cover_edit = if before.had_cover {
        let name = before
            .cover_backup
            .as_ref()
            .ok_or_else(|| "缺少原封面备份，无法恢复封面".to_string())?;
        let backup = udir.join(name);
        if !backup.exists() {
            return Err("原封面备份文件已丢失，无法恢复封面".into());
        }
        Some(TagCoverEdit {
            action: "set".into(),
            file: Some(backup.to_string_lossy().to_string()),
        })
    } else {
        Some(TagCoverEdit {
            action: "remove".into(),
            file: None,
        })
    };
    let guard = std::fs::read(path).ok();
    let written = tag_edit::write_file(path, &before.fields, cover_edit.as_ref());
    if let Err(e) = written {
        if let Some(bytes) = guard.as_ref() {
            if bytes.len() <= 300 * 1024 * 1024 {
                let _ = std::fs::write(path, bytes);
            }
        }
        return Err(format!("恢复标签失败：{e}"));
    }
    let _ = tag_edit::sync_library_track(db, path);
    Ok(())
}

fn rollback_lyrics(db: &Db, row: &JournalRow, before_json: &str) -> Result<(), String> {
    let before: LyricsBefore = serde_json::from_str(before_json).map_err(|e| format!("快照解析失败：{e}"))?;
    if let Some(lrc) = &before.lrc_created {
        let p = PathBuf::from(lrc);
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| format!("无法移除本次创建的歌词文件：{e}"))?;
        }
    }
    db.delete_lyrics_cache_one(row.track_id)
        .map_err(|e| format!("清理歌词缓存失败：{e}"))?;
    db.set_track_lyrics_source(row.track_id, before.prev_has_lyrics, &before.prev_lyrics_source)
        .map_err(|e| format!("恢复曲库索引失败：{e}"))?;
    Ok(())
}

// ---------------------------------------------------------------------------- online source (iTunes + lyrics)

pub struct OnlineSource {
    client: reqwest::blocking::Client,
}

impl Default for OnlineSource {
    fn default() -> Self {
        Self::new()
    }
}

impl OnlineSource {
    pub fn new() -> Self {
        let client = reqwest::blocking::Client::builder()
            .user_agent(concat!("Amber/", env!("CARGO_PKG_VERSION"), " (library doctor; metadata lookup)"))
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new());
        Self { client }
    }

    fn search(&self, term: &str) -> Option<Vec<ItunesItem>> {
        let resp = self
            .client
            .get("https://itunes.apple.com/search")
            .query(&[
                ("term", term),
                ("media", "music"),
                ("entity", "song"),
                ("country", "tw"),
                ("limit", "10"),
            ])
            .send()
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let json: serde_json::Value = resp.json().ok()?;
        Some(parse_itunes_results(&json))
    }

    fn fetch_cover(&self, raw_url: &str) -> Option<Vec<u8>> {
        let url = if raw_url.contains("100x100bb") {
            raw_url.replace("100x100bb", "600x600bb")
        } else {
            raw_url.to_string()
        };
        let resp = self.client.get(&url).send().ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().ok()?;
        if bytes.is_empty() || bytes.len() > 5_000_000 || sniff_image(&bytes).is_none() {
            return None;
        }
        Some(bytes.to_vec())
    }
}

fn non_empty_opt(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

impl RepairSource for OnlineSource {
    fn lookup(&self, guess: &TrackGuess, duration_ms: i64, want_cover: bool) -> Option<MetaHit> {
        let title = guess.title.trim();
        if title.is_empty() {
            return None;
        }
        let mut term = title.to_string();
        if !guess.artist.trim().is_empty() {
            term.push(' ');
            term.push_str(guess.artist.trim());
        }
        let items = self.search(&term)?;
        let (it, note) = pick_itunes_match(title, &guess.artist, duration_ms, &items)?;
        let cover = if want_cover && !it.artwork_url.is_empty() {
            self.fetch_cover(&it.artwork_url)
        } else {
            None
        };
        Some(MetaHit {
            title: non_empty_opt(&it.track_name),
            artist: non_empty_opt(&it.artist_name),
            album: non_empty_opt(&it.collection_name),
            cover,
            source: "iTunes".into(),
            note,
        })
    }

    fn lyrics(&self, title: &str, artist: &str, album: &str, duration_ms: i64) -> Option<LyricsDoc> {
        lyrics::fetch_online_lyrics(title, artist, album, duration_ms)
    }
}

/// Convenience for the Tauri layer: `quick_summary` timestamp helper re-export.
pub fn now_millis() -> i64 {
    now_ms()
}

// ---------------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LyricLine;
    use std::sync::atomic::AtomicBool;

    fn tmp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "amber-doctor-{}-{}-{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_wav(path: &Path, seconds: f32) {
        let rate: u32 = 8000;
        let samples = (rate as f32 * seconds) as u32;
        let data: Vec<u8> = (0..samples * 2).map(|i| ((i % 251) as u8) / 2).collect();
        let data_len = data.len() as u32;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data_len).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 2).to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data_len.to_le_bytes());
        b.extend_from_slice(&data);
        std::fs::write(path, b).unwrap();
    }

    fn jpeg_stub() -> Vec<u8> {
        vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01]
    }

    struct FakeSource {
        hit: Option<MetaHit>,
        lyrics: Option<LyricsDoc>,
    }

    impl RepairSource for FakeSource {
        fn lookup(&self, _guess: &TrackGuess, _duration_ms: i64, _want_cover: bool) -> Option<MetaHit> {
            self.hit.clone()
        }
        fn lyrics(&self, _title: &str, _artist: &str, _album: &str, _duration_ms: i64) -> Option<LyricsDoc> {
            self.lyrics.clone()
        }
    }

    #[test]
    fn naming_rules_flag_real_problems() {
        assert!(naming_reasons("01-周杰伦-稻香.mp3").is_empty());
        assert!(naming_reasons("稻香.flac").is_empty());
        assert!(naming_reasons("01.mp3").contains(&"文件名无意义".to_string()));
        assert!(naming_reasons(" track01 .mp3").contains(&"首尾有空格或点".to_string()));
        assert!(naming_reasons("Track 02.wav").contains(&"文件名无意义".to_string()));
        assert!(naming_reasons("未命名.mp3").contains(&"文件名无意义".to_string()));
        let bad = naming_reasons("a<b>c.mp3");
        assert!(bad.contains(&"包含非法字符".to_string()), "{bad:?}");
        assert!(naming_reasons("  song.flac").contains(&"首尾有空格或点".to_string()));
        assert!(naming_reasons("song..").contains(&"首尾有空格或点".to_string()));
    }

    #[test]
    fn filename_guesses_title_and_artist() {
        assert_eq!(guess_from_filename("01.周杰伦 - 稻香.mp3"), ("稻香".into(), "周杰伦".into()));
        assert_eq!(guess_from_filename("01-周杰伦-稻香.mp3"), ("稻香".into(), "周杰伦".into()));
        assert_eq!(guess_from_filename("周杰伦-晴天.flac"), ("晴天".into(), "周杰伦".into()));
        assert_eq!(guess_from_filename("[03] 七里香.m4a"), ("七里香".into(), "".into()));
        assert_eq!(guess_from_filename("稻香.mp3"), ("稻香".into(), "".into()));
        assert_eq!(guess_from_filename("01.mp3"), ("01".into(), "".into()));
    }

    #[test]
    fn itunes_parsing_and_matching() {
        let json: serde_json::Value = serde_json::json!({
            "resultCount": 2,
            "results": [
                {"trackName":"稻香","artistName":"周杰倫","collectionName":"魔杰座","artworkUrl100":"https://x/100x100bb.jpg","trackTimeMillis":223000},
                {"trackName":"稻香 (Live)","artistName":"其他歌手","collectionName":"Live","artworkUrl100":"","trackTimeMillis":200000}
            ]
        });
        let items = parse_itunes_results(&json);
        assert_eq!(items.len(), 2);
        let (best, note) = pick_itunes_match("稻香", "周杰伦", 224000, &items).unwrap();
        assert_eq!(best.track_name, "稻香");
        assert_eq!(best.collection_name, "魔杰座");
        assert!(note.contains("周杰倫"), "{note}");
        // A completely different title must not match.
        assert!(pick_itunes_match("晴天", "周杰伦", 269000, &items).is_none());
    }

    #[test]
    fn doc_to_lrc_keeps_timestamps_and_translations() {
        let doc = LyricsDoc {
            lines: vec![
                LyricLine { time_ms: 4500, text: "故事的小黄花".into(), translation: Some("The little yellow flower".into()) },
                LyricLine { time_ms: 8120, text: "从出生那年就飘着".into(), translation: None },
            ],
            ..Default::default()
        };
        let text = doc_to_lrc(&doc);
        assert_eq!(text, "[00:04.50]故事的小黄花\n[00:04.50]The little yellow flower\n[00:08.12]从出生那年就飘着\n");
        let parsed = lyrics::parse_lrc(&text);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].translation.as_deref(), Some("The little yellow flower"));
    }

    #[test]
    fn report_counts_duplicates_and_details() {
        let dir = tmp_dir("report");
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        write_wav(&music.join("01-周杰伦-稻香.wav"), 0.2);
        let dup_src = music.join("good song.wav");
        write_wav(&dup_src, 0.2);
        std::fs::copy(&dup_src, music.join("copy of song.wav")).unwrap();
        // Meaningless short name ("02") — flagged as a naming issue.
        write_wav(&music.join("02.wav"), 0.2);
        let db = Db::open(&dir.join("data")).unwrap();
        let root = music.to_string_lossy().to_string();
        db.add_scan_root(&root).unwrap();
        let res = crate::scanner::scan_library(&db, &[root.clone()], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(res.added, 4, "all four wav files indexed");

        let rep = report(&db, &ReportOptions { hash_duplicates: true, detail: true }).unwrap();
        // All four files were written with identical 0.2s content → one duplicate group of 4.
        assert_eq!(rep.summary.duplicate_groups, 1);
        assert_eq!(rep.summary.duplicate_files, 3);
        assert_eq!(rep.duplicates.len(), 1);
        assert_eq!(rep.duplicates[0].tracks.len(), 4);
        assert!(rep.hashed >= 2, "duplicate-size candidates were hashed: {}", rep.hashed);
        assert!(rep.summary.missing_cover >= 4);
        assert_eq!(rep.summary.missing_lyrics, 4);
        assert_eq!(rep.summary.missing_metadata, 4);
        assert!(rep.missing_cover.len() >= 4);
        assert_eq!(rep.summary.naming_issues, 1);
        assert!(rep.naming.iter().any(|n| n.track.filename == "02.wav"));

        // The quick summary must agree on the SQL counts and on cached hashes.
        let q = quick_summary(&db).unwrap();
        assert_eq!(q.missing_cover, rep.summary.missing_cover);
        assert_eq!(q.missing_lyrics, rep.summary.missing_lyrics);
        assert_eq!(q.missing_metadata, rep.summary.missing_metadata);
        assert_eq!(q.duplicate_groups, rep.summary.duplicate_groups);
        assert_eq!(q.naming_issues, rep.summary.naming_issues);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_apply_and_rollback_roundtrip() {
        let dir = tmp_dir("roundtrip");
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        let wav = music.join("01-周杰伦-稻香.wav");
        write_wav(&wav, 0.2);
        let other = music.join("02-周杰伦-晴天.wav");
        write_wav(&other, 0.25);

        let db = Db::open(&dir.join("data")).unwrap();
        let root = music.to_string_lossy().to_string();
        db.add_scan_root(&root).unwrap();
        crate::scanner::scan_library(&db, &[root.clone()], &|_| {}, &AtomicBool::new(false)).unwrap();
        let tracks = db.tracks_where("t.missing = 0", ORDER_DEFAULT, 10, 0).unwrap();
        assert_eq!(tracks.len(), 2);
        let target = tracks.iter().find(|t| t.filename.contains("稻香")).unwrap().clone();
        assert!(title_is_placeholder(&target));
        assert_eq!(target.artist, UNKNOWN_ARTIST);
        assert_eq!(target.album, UNKNOWN_ALBUM);

        let lyrics_doc = LyricsDoc {
            track_id: target.id,
            source: "qq".into(),
            kind: "synced".into(),
            lines: vec![
                LyricLine { time_ms: 1000, text: "第一句".into(), translation: None },
                LyricLine { time_ms: 2000, text: "第二句".into(), translation: None },
            ],
            fetched_at: 0,
            message: None,
            online_attempted: true,
        };
        let fake = FakeSource {
            hit: Some(MetaHit {
                title: Some("稻香".into()),
                artist: Some("周杰伦".into()),
                album: Some("魔杰座".into()),
                cover: Some(jpeg_stub()),
                source: "iTunes".into(),
                note: "iTunes 匹配「稻香 / 周杰伦 · 魔杰座」".into(),
            }),
            lyrics: Some(lyrics_doc),
        };
        let req = PlanRequest { kinds: None, online_metadata: true, online_lyrics: true, limit: None, offset: 0 };
        let pending = build_plan(&db, &req, &fake, now_ms()).unwrap();
        assert_eq!(pending.plan.items.len(), 2, "both tracks planned via fake source");
        let item = pending.plan.items.iter().find(|i| i.track_id == target.id).unwrap();
        let kinds: Vec<&str> = item.changes.iter().map(|c| c.kind.as_str()).collect();
        assert_eq!(kinds, vec!["title", "artist", "album", "cover", "lyrics"]);
        assert!(item.changes.iter().any(|c| c.kind == "cover" && c.preview.as_deref().unwrap_or("").starts_with("data:image/jpeg")));
        assert_eq!(pending.plan.truncated, 0);
        assert_eq!(pending.plan.next_offset, 2);

        // Apply only the target track.
        let res = apply_plan(&db, &pending, &[target.id], now_ms()).unwrap();
        assert_eq!(res.fixed_tracks, 1);
        assert_eq!(res.failed, 0);
        assert_eq!(res.applied, 2, "tags row + lyrics row");
        assert!(res.items.iter().all(|i| i.ok));

        let after = db.track_by_id(target.id).unwrap().unwrap();
        assert_eq!(after.title, "稻香");
        assert_eq!(after.artist, "周杰伦");
        assert_eq!(after.album, "魔杰座");
        assert!(after.has_lyrics);
        assert!(after.cover_key.is_some());
        let info = tag_edit::read_file(&wav).unwrap();
        assert_eq!(info.fields.title, "稻香");
        assert_eq!(info.fields.artist, "周杰伦");
        assert_eq!(info.fields.album, "魔杰座");
        assert!(info.has_cover);
        let lrc = music.join("01-周杰伦-稻香.lrc");
        assert!(lrc.exists());
        let lrc_text = std::fs::read_to_string(&lrc).unwrap();
        assert!(lrc_text.contains("[00:01.00]第一句"));

        // A second apply must not overwrite the now-correct tags (the plan is already consumed
        // in the app; verify directly that a re-plan finds nothing left for this track).
        let pending2 = build_plan(&db, &req, &fake, now_ms()).unwrap();
        assert!(pending2.plan.items.iter().all(|i| i.track_id != target.id));

        // Batches are listed newest first.
        let batches = list_batches(&db).unwrap();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].applied_count, 2);
        assert_eq!(batches[0].pending_count, 2);

        // Rollback restores tags, removes the new cover and deletes the created .lrc.
        let rb = rollback_batch(&db, res.batch_id, now_ms()).unwrap();
        assert!(rb.reverted);
        assert_eq!(rb.restored, 2);
        assert!(rb.failed.is_empty(), "{:?}", rb.failed);
        assert!(!lrc.exists());
        let info2 = tag_edit::read_file(&wav).unwrap();
        assert!(!info2.has_cover);
        assert_eq!(info2.fields.title, "");
        assert_eq!(info2.fields.artist, "");
        let restored = db.track_by_id(target.id).unwrap().unwrap();
        assert_eq!(restored.title, "01-周杰伦-稻香");
        assert_eq!(restored.artist, UNKNOWN_ARTIST);
        assert_eq!(restored.album, UNKNOWN_ALBUM);
        assert!(!restored.has_lyrics);
        assert!(restored.cover_key.is_none());
        assert!(rollback_batch(&db, res.batch_id, now_ms()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_paging_and_offline_skip() {
        let dir = tmp_dir("paging");
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        for i in 1..=4 {
            write_wav(&music.join(format!("{i:02} - 未知 - 歌{i}.wav")), 0.05 + i as f32 * 0.01);
        }
        let db = Db::open(&dir.join("data")).unwrap();
        let root = music.to_string_lossy().to_string();
        db.add_scan_root(&root).unwrap();
        crate::scanner::scan_library(&db, &[root.clone()], &|_| {}, &AtomicBool::new(false)).unwrap();

        let fake = FakeSource { hit: None, lyrics: None };
        let req = PlanRequest { kinds: None, online_metadata: false, online_lyrics: false, limit: Some(2), offset: 0 };
        let p1 = build_plan(&db, &req, &fake, now_ms()).unwrap();
        assert_eq!(p1.plan.candidate_total, 4);
        assert_eq!(p1.plan.next_offset, 2);
        assert_eq!(p1.plan.truncated, 2);
        // Offline guesses still fill title/artist from the file name.
        assert_eq!(p1.plan.items.len(), 2);
        for it in &p1.plan.items {
            assert!(it.changes.iter().any(|c| c.kind == "title"));
            assert!(it.changes.iter().any(|c| c.kind == "artist"));
        }
        let req2 = PlanRequest { offset: p1.plan.next_offset, ..req };
        let p2 = build_plan(&db, &req2, &fake, now_ms()).unwrap();
        assert_eq!(p2.plan.items.len(), 2);
        assert_eq!(p2.plan.next_offset, 4);
        assert_eq!(p2.plan.truncated, 0);
        assert!(p2.plan.id != p1.plan.id);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_restores_previous_cover() {
        let dir = tmp_dir("cover");
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        let wav = music.join("song.wav");
        write_wav(&wav, 0.2);
        // Give the file an original cover so the doctor replaces (and later restores) it.
        let orig = dir.join("orig.jpg");
        std::fs::write(&orig, jpeg_stub()).unwrap();
        let fields = TagFields { title: "原歌名".into(), ..Default::default() };
        tag_edit::write_file(
            &wav,
            &fields,
            Some(&TagCoverEdit { action: "set".into(), file: Some(orig.to_string_lossy().to_string()) }),
        )
        .unwrap();
        let db = Db::open(&dir.join("data")).unwrap();
        let root = music.to_string_lossy().to_string();
        db.add_scan_root(&root).unwrap();
        crate::scanner::scan_library(&db, &[root.clone()], &|_| {}, &AtomicBool::new(false)).unwrap();
        let track = db.tracks_where("t.missing = 0", ORDER_DEFAULT, 1, 0).unwrap().remove(0);
        assert!(track.cover_key.is_some());
        // Clear the cover in the index only to simulate a missing-cover candidate while the
        // file still carries an embedded cover (plan then replaces, apply backs it up).
        db.clear_track_cover(&track.path).unwrap();
        let new_cover = vec![0xFF, 0xD8, 0xFF, 0xE0, 9, 9, 9, 9];
        let fake = FakeSource {
            hit: Some(MetaHit { cover: Some(new_cover.clone()), ..Default::default() }),
            lyrics: None,
        };
        let req = PlanRequest { kinds: Some(vec!["cover".into()]), ..Default::default() };
        let pending = build_plan(&db, &req, &fake, now_ms()).unwrap();
        assert_eq!(pending.plan.items.len(), 1);
        let res = apply_plan(&db, &pending, &[track.id], now_ms()).unwrap();
        assert_eq!(res.fixed_tracks, 1, "{:?}", res.items);
        let after = tag_edit::embedded_cover_bytes(&wav).unwrap().0;
        assert_eq!(after, new_cover);
        let rb = rollback_batch(&db, res.batch_id, now_ms()).unwrap();
        assert!(rb.reverted, "{:?}", rb.failed);
        let restored = tag_edit::embedded_cover_bytes(&wav).unwrap().0;
        assert_eq!(restored, jpeg_stub());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_pruning_keeps_recent_and_cleans_undo() {
        let dir = tmp_dir("prune");
        let db = Db::open(&dir.join("data")).unwrap();
        for i in 0..25 {
            db.conn
                .execute("INSERT INTO doctor_batches (created_at) VALUES (?1)", params![i as i64])
                .unwrap();
            let id = db.conn.last_insert_rowid();
            let ud = undo_dir(&db, id);
            std::fs::create_dir_all(&ud).unwrap();
            std::fs::write(ud.join("x.img"), b"x").unwrap();
        }
        assert_eq!(list_batches(&db).unwrap().len(), 20);
        let removed = prune_batches(&db, BATCHES_KEEP).unwrap();
        assert_eq!(removed, 5);
        let batches = list_batches(&db).unwrap();
        assert_eq!(batches.len(), 20);
        assert_eq!(batches.first().unwrap().id, 25);
        assert!(!undo_dir(&db, 1).exists());
        assert!(undo_dir(&db, 25).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
