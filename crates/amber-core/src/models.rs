//! Serializable data models shared by the core engine and the Tauri command layer.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    pub path: String,
    pub filename: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_no: i32,
    pub disc_no: i32,
    pub year: i32,
    pub genre: String,
    pub duration_ms: i64,
    pub format: String,
    pub sample_rate: i32,
    pub bit_depth: i32,
    pub bitrate: i32,
    pub channels: i32,
    pub file_size: i64,
    pub mtime: i64,
    pub cover_key: Option<String>,
    pub has_lyrics: bool,
    pub lyrics_source: String,
    pub missing: bool,
    pub liked: bool,
    #[serde(default)]
    pub play_count: i64,
    /// Plaintext cache path for encrypted containers (empty for ordinary files).
    #[serde(default)]
    pub play_path: String,
    /// Source container code for encrypted tracks ("ncm", "kgm", "qmc2", ...), empty otherwise.
    #[serde(default)]
    pub src_kind: String,
}

/// Lightweight, queue-friendly view of a track used by the audio engine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlayableTrack {
    pub id: i64,
    pub path: String,
    pub filename: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub duration_ms: i64,
    pub cover_key: Option<String>,
    pub format: String,
    pub sample_rate: i32,
    pub bit_depth: i32,
    pub bitrate: i32,
    pub channels: i32,
}

impl From<&Track> for PlayableTrack {
    fn from(t: &Track) -> Self {
        Self {
            id: t.id,
            path: t.path.clone(),
            filename: t.filename.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            album_artist: t.album_artist.clone(),
            duration_ms: t.duration_ms,
            cover_key: t.cover_key.clone(),
            format: t.format.clone(),
            sample_rate: t.sample_rate,
            bit_depth: t.bit_depth,
            bitrate: t.bitrate,
            channels: t.channels,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AlbumSummary {
    pub album: String,
    pub album_artist: String,
    pub year: i32,
    pub track_count: i64,
    pub duration_ms: i64,
    pub cover_key: Option<String>,
    pub first_track_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistSummary {
    pub name: String,
    pub album_count: i64,
    pub track_count: i64,
    pub cover_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistSummary {
    pub id: i64,
    pub name: String,
    pub track_count: i64,
    pub duration_ms: i64,
    pub cover_key: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// Number of imported entries that are still waiting to be located ("待定位").
    #[serde(default)]
    pub pending_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistDetail {
    pub playlist: PlaylistSummary,
    pub tracks: Vec<Track>,
    /// Imported placeholders whose audio file has not been matched to the library yet.
    #[serde(default)]
    pub pending: Vec<PendingItem>,
}

/// A playlist entry that came from an exported list but could not be matched to a library track.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PendingItem {
    pub id: i64,
    pub playlist_id: i64,
    pub position: i64,
    pub rel_path: String,
    pub abs_path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: i64,
    pub file_size: i64,
    pub format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStats {
    pub track_count: i64,
    pub album_count: i64,
    pub artist_count: i64,
    pub total_duration_ms: i64,
    pub total_size: i64,
    pub missing_count: i64,
    pub with_cover: i64,
    pub lossless_count: i64,
    pub total_play_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanRoot {
    pub path: String,
    pub enabled: bool,
    pub track_count: i64,
    pub added_at: i64,
    pub last_scan_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    /// scanning | done | error | cancelled
    pub phase: String,
    pub root: String,
    pub processed: usize,
    pub total_found: usize,
    pub added: usize,
    pub updated: usize,
    pub skipped: usize,
    pub missing: usize,
    /// Encrypted files that could not be decoded (unsupported variant, missing key, ...).
    #[serde(default)]
    pub unlock_failed: usize,
    pub current: String,
    pub elapsed_ms: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrackQuery {
    pub search: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub artist: Option<String>,
    pub genre: Option<String>,
    /// title | artist | album | added | duration | year | plays | path
    pub sort: Option<String>,
    #[serde(default)]
    pub descending: bool,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub artists: Vec<ArtistSummary>,
    pub total_tracks: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

/// Compact playback session persisted between launches so the app can pick up where it left off.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackSession {
    /// Track ids in queue order.
    #[serde(default)]
    pub queue: Vec<i64>,
    /// Index of the loaded track inside `queue`.
    #[serde(default)]
    pub index: usize,
    /// Saved position of the loaded track, in milliseconds.
    #[serde(default)]
    pub position_ms: i64,
    #[serde(default)]
    pub repeat: RepeatMode,
    #[serde(default)]
    pub shuffle: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputPrefs {
    /// Prefer WASAPI Exclusive (bit-perfect) output on Windows; falls back to shared when refused.
    pub exclusive: bool,
    /// Re-open the output stream at each track's native sample rate when the device supports it.
    pub follow_rate: bool,
}

impl Default for OutputPrefs {
    fn default() -> Self {
        Self { exclusive: false, follow_rate: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OutputSpec {
    pub backend: String,
    pub device: String,
    /// Sample rate the audio stream is actually running at.
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_format: String,
    /// "shared" (WASAPI/CoreAudio system mixer) or "exclusive" (bit-perfect, WASAPI Exclusive).
    pub mode: String,
    /// Native sample rate of the track currently feeding the output (0 when idle).
    #[serde(default)]
    pub source_sample_rate: u32,
    /// True when the engine resamples the track to the output rate (source rate ≠ output rate).
    #[serde(default)]
    pub resampled: bool,
    /// True only when audio passes through the exclusive path untouched: exclusive mode, same
    /// sample rate, and a PCM container wide enough for the track's bit depth.
    #[serde(default)]
    pub bit_perfect: bool,
    /// Whether "采样率跟随" (follow the track's sample rate) is enabled.
    #[serde(default)]
    pub follow_rate: bool,
    /// Why the preferred output mode could not be used (e.g. exclusive device busy → shared).
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    /// stopped | playing | paused | error
    pub status: String,
    pub current: Option<PlayableTrack>,
    pub index: usize,
    pub queue_len: usize,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub volume: f32,
    pub repeat: RepeatMode,
    pub shuffle: bool,
    pub output: Option<OutputSpec>,
    /// Active playback sound effect id ("off" when bypassed).
    #[serde(default)]
    pub effect: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    pub items: Vec<PlayableTrack>,
    pub index: usize,
    /// Playback order of queue indices. When shuffle is off this is 0..n.
    pub order: Vec<usize>,
    pub shuffle: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time_ms: i64,
    pub text: String,
    #[serde(default)]
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LyricsDoc {
    pub track_id: i64,
    /// embedded | lrc | krc | cache | kugou | netease | qq | lrclib | manual | none
    pub source: String,
    /// "synced" | "plain" | "none"
    pub kind: String,
    pub lines: Vec<LyricLine>,
    pub fetched_at: i64,
    pub message: Option<String>,
    /// True when the online lookup was attempted (for UI transparency).
    #[serde(default)]
    pub online_attempted: bool,
}

impl LyricsDoc {
    pub fn none(track_id: i64) -> Self {
        Self {
            track_id,
            source: "none".into(),
            kind: "none".into(),
            lines: Vec::new(),
            fetched_at: 0,
            message: None,
            online_attempted: false,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// Artist photo resolution result. `key` is a cover-cache key (`<key>.img`) or None when the
/// artist has no cached photo. `online_attempted` is true when an online lookup ran this time.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ArtistImage {
    pub artist: String,
    pub key: Option<String>,
    pub source: String,
    #[serde(default)]
    pub online_attempted: bool,
    /// True when the online source was unreachable / rate-limited — the UI may retry later
    /// without a negative cache entry getting in the way.
    #[serde(default)]
    pub retryable: bool,
    #[serde(default)]
    pub message: Option<String>,
}
