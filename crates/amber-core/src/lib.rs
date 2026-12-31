//! Amber core engine: library index, audio playback, lyrics and covers.
//!
//! The core is UI-agnostic. The Tauri shell translates these APIs into commands/events, and a future
//! CLI or remote-control service can reuse the same engine.

pub mod artists;
pub mod audio_export;
pub mod covers;
pub mod credits;
pub mod db;
pub mod doctor;
pub mod effects;
pub mod eq;
pub mod exclusive;
pub mod license;
pub mod lyrics;
pub mod models;
pub mod player;
pub mod playlist_io;
pub mod scanner;
pub mod tag_edit;
pub mod unlock;
pub mod vis;

use std::path::Path;
use std::sync::Mutex;

use anyhow::Result;

pub use db::Db;
pub use models::*;
pub use player::{AudioEngine, EngineEvent, EventCallback};

/// Top-level facade owned by the app shell.
pub struct Amber {
    pub db: Mutex<Db>,
    pub engine: AudioEngine,
    /// Live 10-band equalizer shared with the audio thread.
    pub eq: eq::EqHandle,
    /// Real-time visualisation tap shared with the audio thread.
    pub vis: vis::VisHandle,
}

impl Amber {
    pub fn open(data_dir: &Path, events: EventCallback) -> Result<Self> {
        let db = Db::open(data_dir)?;
        let volume = db
            .get_setting("volume")
            .ok()
            .flatten()
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(0.8)
            .clamp(0.0, 1.0);
        let effect = db
            .get_setting("sound_effect")
            .ok()
            .flatten()
            .and_then(|v| effects::SoundEffect::from_id(&v))
            .unwrap_or(effects::SoundEffect::Off);
        let eq_config = db
            .get_setting("eq_config")
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str::<eq::EqConfig>(&v).ok())
            .unwrap_or_default()
            .sanitized();
        let eq_handle = eq::EqHandle::new(&eq_config);
        let vis_handle = vis::VisHandle::new();
        let output_prefs = OutputPrefs {
            exclusive: db.get_setting("output_mode").ok().flatten().as_deref() == Some("exclusive"),
            follow_rate: db.get_setting("rate_follow").ok().flatten().as_deref() != Some("0"),
        };
        let engine = AudioEngine::new(volume, effect, eq_handle.clone(), vis_handle.clone(), output_prefs, events);
        Ok(Self {
            db: Mutex::new(db),
            engine,
            eq: eq_handle,
            vis: vis_handle,
        })
    }

    /// Resolves lyrics: local sources → cache → (if enabled) online multi-source lookup.
    /// Holding the DB lock across network calls is avoided on purpose.
    pub fn resolve_lyrics(self_guard: &Mutex<Db>, track_id: i64, allow_online: bool, force_refresh: bool) -> Result<LyricsDoc> {
        let (track, online_enabled, play_path) = {
            let db = self_guard.lock().unwrap();
            let track = db.track_by_id(track_id)?;
            let enabled = db.get_setting("online_lyrics_enabled").ok().flatten().as_deref() == Some("1");
            let play = match &track {
                Some(t) if !t.src_kind.is_empty() => db
                    .resolve_play_path(t.id, &t.path, &t.play_path, &t.src_kind)
                    .ok()
                    .map(std::path::PathBuf::from),
                _ => None,
            };
            (track, enabled, play)
        };
        let Some(track) = track else {
            return Ok(LyricsDoc::none(track_id));
        };

        if !force_refresh {
            // 1. Local: embedded tags or sidecar .lrc / .krc.
            if let Some(doc) = lyrics::read_local_lyrics_with(Path::new(&track.path), play_path.as_deref(), track_id) {
                let db = self_guard.lock().unwrap();
                let _ = db.set_track_lyrics_source(track_id, true, &doc.source);
                return Ok(doc);
            }
            // 2. Cache from previous lookups.
            if let Some((source, payload, fetched_at)) = self_guard.lock().unwrap().get_lyrics_cache(track_id)? {
                if let Ok(mut doc) = serde_json::from_str::<LyricsDoc>(&payload) {
                    doc.track_id = track_id;
                    doc.source = source;
                    doc.fetched_at = fetched_at;
                    doc.online_attempted = false;
                    if !doc.lines.is_empty() {
                        return Ok(doc);
                    }
                }
            }
        }

        // 3. Online (only when the user has explicitly enabled it and the caller allows it).
        if allow_online && online_enabled {
            let fetched = lyrics::fetch_online_lyrics(&track.title, &track.artist, &track.album, track.duration_ms);
            if let Some(mut doc) = fetched {
                if !doc.lines.is_empty() {
                    doc.track_id = track_id;
                    doc.online_attempted = true;
                    if let Ok(payload) = serde_json::to_string(&doc) {
                        let db = self_guard.lock().unwrap();
                        let _ = db.save_lyrics_cache(track_id, &doc.source, &payload, doc.fetched_at);
                        let _ = db.set_track_lyrics_source(track_id, true, &doc.source);
                    }
                    return Ok(doc);
                }
            }
            let mut doc = LyricsDoc::none(track_id);
            doc.online_attempted = true;
            doc.message = Some("没有找到匹配的歌词，可手动导入 .lrc 或粘贴歌词".into());
            return Ok(doc);
        }

        let mut doc = LyricsDoc::none(track_id);
        doc.message = Some(if allow_online && !online_enabled {
            "本地没有歌词；在线查找未开启（可在设置中开启）".into()
        } else {
            "本地没有歌词".into()
        });
        Ok(doc)
    }

    /// Resolves an artist photo: cached mapping → (if enabled) online lookup via QQ Music.
    /// Placeholder names such as "未知艺人" / "群星" are skipped. Failed lookups are cached
    /// negatively for 30 days so we do not re-query the network on every page visit.
    /// The DB lock is never held across network calls.
    pub fn resolve_artist_image(self_guard: &Mutex<Db>, artist: &str, allow_online: bool, force_refresh: bool) -> Result<ArtistImage> {
        const NEGATIVE_TTL_MS: i64 = 30 * 24 * 3600 * 1000;
        let name = artist.trim();
        let empty = |online: bool, message: Option<String>| ArtistImage {
            artist: name.to_string(),
            key: None,
            source: String::new(),
            online_attempted: online,
            retryable: false,
            message,
        };
        if artists::should_skip(name) {
            return Ok(empty(false, None));
        }

        let online_enabled = {
            let db = self_guard.lock().unwrap();
            if let Some((key, source, fetched_at)) = db.get_artist_image(name)? {
                if !key.is_empty() && covers::is_valid_key(&key) && db.covers_dir.join(format!("{key}.img")).exists() {
                    return Ok(ArtistImage {
                        artist: name.to_string(),
                        key: Some(key),
                        source,
                        online_attempted: false,
                        retryable: false,
                        message: None,
                    });
                }
                // Negative cache hit (or stale key whose file vanished): only re-query when forced or expired.
                if key.is_empty() && !force_refresh && db::now_ms() - fetched_at < NEGATIVE_TTL_MS {
                    return Ok(empty(false, Some("没有找到匹配的歌手照片".into())));
                }
            }
            db.get_setting("online_artist_images").ok().flatten().as_deref() != Some("0")
        };

        if !allow_online || !online_enabled {
            return Ok(empty(false, None));
        }

        let fetched = artists::fetch_artist_photo(name);
        let db = self_guard.lock().unwrap();
        match fetched {
            artists::LookupOutcome::Found(photo) => {
                if let Some(key) = covers::store_cover(&db.covers_dir, &photo.bytes) {
                    let _ = db.set_artist_image(name, &key, &photo.source);
                    Ok(ArtistImage {
                        artist: name.to_string(),
                        key: Some(key),
                        source: photo.source,
                        online_attempted: true,
                        retryable: false,
                        message: None,
                    })
                } else {
                    let _ = db.set_artist_image(name, "", "");
                    Ok(empty(true, Some("歌手照片无法缓存".into())))
                }
            }
            artists::LookupOutcome::Transient(msg) => {
                // Rate limited / network hiccup: do NOT negative-cache so it can retry later.
                Ok(ArtistImage {
                    artist: name.to_string(),
                    key: None,
                    source: String::new(),
                    online_attempted: true,
                    retryable: true,
                    message: Some(msg),
                })
            }
            artists::LookupOutcome::NotFound => {
                let _ = db.set_artist_image(name, "", "");
                Ok(empty(true, Some("没有找到匹配的歌手照片".into())))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    fn tmp_dir(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "amber-test-{}-{}-{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// Minimal 16-bit mono PCM WAV (0.1s @ 8kHz silence) for indexing tests.
    fn write_wav(path: &Path, seconds: f32) {
        let rate: u32 = 8000;
        let samples = (rate as f32 * seconds) as u32;
        let data_len = samples * 2;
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
        b.extend_from_slice(&vec![0u8; data_len as usize]);
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn empty_library_stats_and_doctor_are_zero() {
        let dir = tmp_dir("empty");
        let db = Db::open(&dir.join("data")).unwrap();
        let stats = db.library_stats().unwrap();
        assert_eq!(stats.track_count, 0);
        assert_eq!(stats.album_count, 0);
        assert_eq!(stats.artist_count, 0);
        assert_eq!(stats.with_cover, 0);
        assert_eq!(stats.lossless_count, 0);
        assert_eq!(stats.total_duration_ms, 0);
        assert_eq!(stats.total_play_count, 0);
        let doc = db.doctor_summary().unwrap();
        assert_eq!(doc.len(), 7);
        for key in ["missing_cover", "missing_lyrics", "missing_metadata", "missing_files", "duplicate_groups", "duplicate_files", "naming_issues"] {
            assert!(doc.iter().any(|(k, _)| k == key), "missing doctor key {key}: {:?}", doc);
        }
        assert!(doc.iter().all(|(_, n)| *n == 0), "empty library should have zero issues: {:?}", doc);
        assert!(db.list_albums().unwrap().is_empty());
        assert!(db.list_artists().unwrap().is_empty());
        assert!(db.search("x", 10).unwrap().tracks.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_indexes_and_marks_missing() {
        let dir = tmp_dir("scan");
        let music = dir.join("music");
        std::fs::create_dir_all(music.join("Album")).unwrap();
        write_wav(&music.join("Album").join("01 - First Song.wav"), 0.5);
        write_wav(&music.join("Album").join("02 - Second Song.wav"), 0.25);

        let db = Db::open(&dir.join("data")).unwrap();
        let root = music.to_string_lossy().to_string();
        db.add_scan_root(&root).unwrap();
        let cancel = AtomicBool::new(false);
        let progress = |_p: ScanProgress| {};
        let res = scanner::scan_library(&db, &[root.clone()], &progress, &cancel).unwrap();
        assert_eq!(res.phase, "done");
        assert_eq!(res.added, 2);
        let all = db.list_tracks(&TrackQuery::default()).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|t| t.title == "01 - First Song"));
        assert!(all.iter().all(|t| t.album == db::UNKNOWN_ALBUM));

        // Second scan with no changes should skip both files.
        let res2 = scanner::scan_library(&db, &[root.clone()], &progress, &cancel).unwrap();
        assert_eq!(res2.skipped, 2);
        assert_eq!(res2.added, 0);

        // Delete one file -> flagged missing, never removed from index or disk (the other file stays).
        std::fs::remove_file(music.join("Album").join("02 - Second Song.wav")).unwrap();
        let res3 = scanner::scan_library(&db, &[root.clone()], &progress, &cancel).unwrap();
        assert_eq!(res3.missing, 1);
        assert_eq!(db.library_stats().unwrap().track_count, 1);
        assert_eq!(db.library_stats().unwrap().missing_count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_empty_folder_explains_why() {
        let dir = tmp_dir("empty");
        let folder = dir.join("music");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("downloadmusic.py"), b"print('hi')").unwrap();
        std::fs::write(folder.join("{down_name}"), b"ID3\x04\x00\x00\x00\x00\x00\x00\x00\x00").unwrap();

        let db = Db::open(&dir.join("data")).unwrap();
        let root = folder.to_string_lossy().to_string();
        let cancel = AtomicBool::new(false);
        let progress = |_p: ScanProgress| {};
        let res = scanner::scan_library(&db, &[root.clone()], &progress, &cancel).unwrap();
        assert_eq!(res.phase, "done");
        assert_eq!(res.total_found, 0);
        assert_eq!(res.added, 0);
        let msg = res.message.unwrap_or_default();
        assert!(msg.contains("没有找到受支持的音频文件"), "msg={msg}");
        assert!(msg.contains("没有扩展名的音频文件"), "msg={msg}");

        // An undecodable encrypted file is reported instead of silently skipped.
        let folder2 = dir.join("music2");
        std::fs::create_dir_all(&folder2).unwrap();
        std::fs::write(folder2.join("a.kgm"), b"encrypted").unwrap();
        std::fs::write(folder2.join("b.txt"), b"hello").unwrap();
        let res2 = scanner::scan_library(
            &db,
            &[folder2.to_string_lossy().to_string()],
            &progress,
            &cancel,
        )
        .unwrap();
        assert_eq!(res2.total_found, 1);
        assert_eq!(res2.added, 0);
        assert_eq!(res2.unlock_failed, 1);
        let msg2 = res2.message.unwrap_or_default();
        assert!(msg2.contains("无法解码"), "msg2={msg2}");
        assert!(msg2.contains("a.kgm"), "msg2={msg2}");

        // A folder with only unsupported files explains how many files were ignored.
        let folder3 = dir.join("music3");
        std::fs::create_dir_all(&folder3).unwrap();
        std::fs::write(folder3.join("b.txt"), b"hello").unwrap();
        let res3 = scanner::scan_library(
            &db,
            &[folder3.to_string_lossy().to_string()],
            &progress,
            &cancel,
        )
        .unwrap();
        assert_eq!(res3.total_found, 0);
        let msg3 = res3.message.unwrap_or_default();
        assert!(msg3.contains("1 个其他文件"), "msg3={msg3}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn splits_collaboration_credits_when_grouping_artists() {
        let dir = tmp_dir("artists-split");
        let db = Db::open(&dir.join("data")).unwrap();
        let mk = |p: &str, title: &str, artist: &str, album: &str| db::NewTrack {
            path: p.into(),
            filename: p.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: artist.into(),
            track_no: 0,
            disc_no: 0,
            year: 2024,
            genre: "流行".into(),
            duration_ms: 1000,
            format: "flac".into(),
            sample_rate: 44100,
            bit_depth: 16,
            bitrate: 900,
            channels: 2,
            file_size: 1,
            mtime: 1,
            cover_key: None,
            has_embedded_lyrics: false,
            play_path: String::new(),
            src_kind: String::new(),
        };
        db.upsert_track(&mk("a.flac", "A", "A-Lin、叶蒨文", "Album X"), 1).unwrap();
        db.upsert_track(&mk("b.flac", "B", "A-Lin", "Album Y"), 1).unwrap();
        db.upsert_track(&mk("c.flac", "C", "周杰伦/费玉清", "Album Z"), 1).unwrap();
        db.upsert_track(&mk("d.flac", "D", "陈奕迅 feat. 王菲", "Album W"), 1).unwrap();
        db.upsert_track(&mk("e.flac", "E", "Simon & Garfunkel", "Album S"), 1).unwrap();

        let artists = db.list_artists().unwrap();
        let names: Vec<&str> = artists.iter().map(|a| a.name.as_str()).collect();
        for expected in ["A-Lin", "叶蒨文", "周杰伦", "费玉清", "陈奕迅", "王菲", "Simon & Garfunkel"] {
            assert!(names.contains(&expected), "missing artist {expected} in {names:?}");
        }
        assert!(!names.iter().any(|n| n.contains('、') || n.contains('/') || n.contains("feat.")), "raw credits leaked: {names:?}");
        let a_lin = artists.iter().find(|a| a.name == "A-Lin").unwrap();
        assert_eq!(a_lin.track_count, 2);
        assert_eq!(a_lin.album_count, 2);
        let ye = artists.iter().find(|a| a.name == "叶蒨文").unwrap();
        assert_eq!(ye.track_count, 1);
        assert_eq!(ye.album_count, 1);
        // Stats count individual artists, not raw credit strings.
        assert_eq!(db.library_stats().unwrap().artist_count, 7);

        // Artist detail: a split member finds the collaboration track plus their solo tracks.
        let ye_tracks = db
            .list_tracks(&TrackQuery { artist: Some("叶蒨文".into()), ..Default::default() })
            .unwrap();
        assert_eq!(ye_tracks.len(), 1);
        assert_eq!(ye_tracks[0].title, "A");
        assert_eq!(
            db.count_tracks(&TrackQuery { artist: Some("叶蒨文".into()), ..Default::default() }).unwrap(),
            1
        );
        let alin_tracks = db
            .list_tracks(&TrackQuery { artist: Some("A-Lin".into()), ..Default::default() })
            .unwrap();
        assert_eq!(alin_tracks.len(), 2);
        // The raw combined credit is no longer an artist of its own.
        let combined = db
            .list_tracks(&TrackQuery { artist: Some("A-Lin、叶蒨文".into()), ..Default::default() })
            .unwrap();
        assert!(combined.is_empty());

        // Search by a member name returns the individual artist with aggregated counts.
        let res = db.search("叶蒨文", 10).unwrap();
        assert!(res.artists.iter().any(|a| a.name == "叶蒨文"));
        assert!(!res.artists.iter().any(|a| a.name.contains('、')));
        let res2 = db.search("a-lin", 10).unwrap();
        let a2 = res2.artists.iter().find(|a| a.name == "A-Lin").unwrap();
        assert_eq!(a2.track_count, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn groups_album_tracks_by_album_title() {
        let dir = tmp_dir("album-merge");
        let db = Db::open(&dir.join("data")).unwrap();
        let mk = |p: &str, title: &str, artist: &str, album: &str| db::NewTrack {
            path: p.into(),
            filename: p.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: artist.into(),
            track_no: 0,
            disc_no: 0,
            year: 2024,
            genre: "流行".into(),
            duration_ms: 1000,
            format: "flac".into(),
            sample_rate: 44100,
            bit_depth: 16,
            bitrate: 900,
            channels: 2,
            file_size: 1,
            mtime: 1,
            cover_key: None,
            has_embedded_lyrics: false,
            play_path: String::new(),
            src_kind: String::new(),
        };
        // Compilation track tags credit each performer separately; no strict majority.
        db.upsert_track(&mk("a.flac", "A", "2018中国好声音", "2018中国好声音 第11期"), 1).unwrap();
        db.upsert_track(&mk("b.flac", "B", "张神儿", "2018中国好声音 第11期"), 1).unwrap();
        // Two of three tracks share one album artist -> that performer is shown.
        db.upsert_track(&mk("c.flac", "C", "动力火车", "20 新歌duet精选"), 1).unwrap();
        db.upsert_track(&mk("d.flac", "D", "动力火车", "20 新歌duet精选"), 1).unwrap();
        db.upsert_track(&mk("e.flac", "E", "阎奕格、动力火车", "20 新歌duet精选"), 1).unwrap();

        let albums = db.list_albums().unwrap();
        assert_eq!(albums.len(), 2);
        let show = albums.iter().find(|a| a.album == "2018中国好声音 第11期").unwrap();
        assert_eq!(show.track_count, 2);
        assert_eq!(show.album_artist, db::MULTI_ARTIST);
        let duet = albums.iter().find(|a| a.album == "20 新歌duet精选").unwrap();
        assert_eq!(duet.track_count, 3);
        assert_eq!(duet.album_artist, "动力火车");

        let tracks = db
            .list_tracks(&TrackQuery {
                album: Some("2018中国好声音 第11期".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(db.library_stats().unwrap().album_count, 2);
        let artists = db.list_artists().unwrap();
        let zhang = artists.iter().find(|a| a.name == "张神儿").unwrap();
        assert_eq!(zhang.track_count, 1);
        assert_eq!(zhang.album_count, 1);
        let found = db.search("第11期", 10).unwrap();
        let hit = found.albums.iter().find(|a| a.album == "2018中国好声音 第11期").unwrap();
        assert_eq!(hit.track_count, 2);
        assert_eq!(hit.album_artist, db::MULTI_ARTIST);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn playlists_and_favorites() {
        let dir = tmp_dir("pl");
        let db = Db::open(&dir.join("data")).unwrap();
        let nt = |p: &str, title: &str| db::NewTrack {
            path: p.into(),
            filename: p.into(),
            title: title.into(),
            artist: "艺人".into(),
            album: "专辑".into(),
            album_artist: "艺人".into(),
            track_no: 0,
            disc_no: 0,
            year: 2024,
            genre: "流行".into(),
            duration_ms: 1000,
            format: "flac".into(),
            sample_rate: 44100,
            bit_depth: 16,
            bitrate: 900,
            channels: 2,
            file_size: 1,
            mtime: 1,
            cover_key: None,
            has_embedded_lyrics: false,
            play_path: String::new(),
            src_kind: String::new(),
        };
        let a = db.upsert_track(&nt("a.flac", "A"), 1).unwrap();
        let b = db.upsert_track(&nt("b.flac", "B"), 1).unwrap();
        let c = db.upsert_track(&nt("c.flac", "C"), 1).unwrap();
        let pid = db.create_playlist("夜间").unwrap();
        assert_eq!(db.add_to_playlist(pid, &[a, b, c]).unwrap(), 3);
        // Duplicates are skipped.
        assert_eq!(db.add_to_playlist(pid, &[a]).unwrap(), 0);
        db.reorder_playlist(pid, &[c, a, b]).unwrap();
        let detail = db.playlist_detail(pid).unwrap().unwrap();
        let titles: Vec<_> = detail.tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["C", "A", "B"]);
        db.remove_from_playlist(pid, a).unwrap();
        let detail = db.playlist_detail(pid).unwrap().unwrap();
        assert_eq!(detail.tracks.len(), 2);
        // 批量移除：一次事务移除多首，不存在 / 不在歌单里的 id 不计入返回数量。
        assert_eq!(db.remove_tracks_from_playlist(pid, &[b, c, 999_999]).unwrap(), 2);
        assert_eq!(db.remove_tracks_from_playlist(pid, &[b]).unwrap(), 0);
        assert_eq!(db.playlist_detail(pid).unwrap().unwrap().tracks.len(), 0);

        assert!(db.toggle_favorite(a).unwrap());
        assert_eq!(db.list_liked().unwrap().len(), 1);
        assert!(!db.toggle_favorite(a).unwrap());
        assert_eq!(db.list_liked().unwrap().len(), 0);

        db.record_play_start(b).unwrap();
        db.record_play_start(b).unwrap();
        db.record_play_start(c).unwrap();
        let recent = db.list_recent(10).unwrap();
        assert_eq!(recent.len(), 2);
        let top = db.list_top(10).unwrap();
        assert_eq!(top[0].title, "B");
        assert_eq!(top[0].play_count, 2);

        let albums = db.list_albums().unwrap();
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].track_count, 3);
        let found = db.search("b", 20).unwrap();
        assert!(found.tracks.iter().any(|t| t.title == "B"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_lrc_is_read_and_preferred() {
        let dir = tmp_dir("lrc");
        let wav = dir.join("Song.wav");
        write_wav(&wav, 0.1);
        std::fs::write(dir.join("Song.lrc"), "[00:01.00]第一句\n[00:02.00]Second line\n").unwrap();
        let doc = lyrics::read_local_lyrics(&wav, 7).unwrap();
        assert_eq!(doc.source, "lrc");
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].time_ms, 1000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_lyrics_uses_cache_and_online_flag() {
        let dir = tmp_dir("resolve");
        let data = dir.join("data");
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        write_wav(&music.join("NoLyrics.wav"), 0.1);
        let events: EventCallback = Arc::new(|_e| {});
        let amber = Amber::open(&data, events).unwrap();
        let id = {
            let db = amber.db.lock().unwrap();
            db.add_scan_root(&music.to_string_lossy()).unwrap();
            let cancel = AtomicBool::new(false);
            scanner::scan_library(&db, &[music.to_string_lossy().to_string()], &|_| {}, &cancel).unwrap();
            db.list_tracks(&TrackQuery::default()).unwrap()[0].id
        };
        // Online disabled by default: no local lyrics -> none, no network attempted.
        let doc = Amber::resolve_lyrics(&amber.db, id, true, false).unwrap();
        assert_eq!(doc.kind, "none");
        assert!(!doc.online_attempted);

        // Pre-seed cache -> returned from cache.
        {
            let db = amber.db.lock().unwrap();
            let cached = LyricsDoc {
                track_id: id,
                source: "kugou".into(),
                kind: "synced".into(),
                lines: vec![LyricLine { time_ms: 500, text: "缓存歌词".into(), translation: None }],
                fetched_at: 123,
                message: None,
                online_attempted: true,
            };
            db.save_lyrics_cache(id, "kugou", &serde_json::to_string(&cached).unwrap(), 123).unwrap();
        }
        let doc = Amber::resolve_lyrics(&amber.db, id, true, false).unwrap();
        assert_eq!(doc.source, "kugou");
        assert_eq!(doc.lines[0].text, "缓存歌词");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn engine_handle_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<AudioEngine>();
    }

    #[test]
    fn artist_image_cache_and_placeholders() {
        let dir = tmp_dir("artist-img");
        let data = dir.join("data");
        let events: EventCallback = Arc::new(|_e| {});
        let amber = Amber::open(&data, events).unwrap();

        // Placeholder names are skipped without touching the cache.
        let skipped = Amber::resolve_artist_image(&amber.db, "未知艺人", true, false).unwrap();
        assert!(skipped.key.is_none());
        assert!(!skipped.online_attempted);

        // Online flag off: nothing fetched, nothing negative-cached.
        let none = Amber::resolve_artist_image(&amber.db, "某些歌手", false, false).unwrap();
        assert!(none.key.is_none());
        assert!(!none.online_attempted);
        assert!(amber.db.lock().unwrap().get_artist_image("某些歌手").unwrap().is_none());

        // Setting off: even with allow_online, no network call and no cache entry.
        amber.db.lock().unwrap().set_setting("online_artist_images", "0").unwrap();
        let off = Amber::resolve_artist_image(&amber.db, "某些歌手", true, false).unwrap();
        assert!(off.key.is_none());
        assert!(!off.online_attempted);
        assert!(amber.db.lock().unwrap().get_artist_image("某些歌手").unwrap().is_none());

        // A cached mapping is returned even with online disabled.
        let key = {
            let db = amber.db.lock().unwrap();
            let key = covers::store_cover(&db.covers_dir, b"not-a-real-image").unwrap();
            db.set_artist_image("缓存歌手", &key, "local").unwrap();
            key
        };
        let cached = Amber::resolve_artist_image(&amber.db, "缓存歌手", false, false).unwrap();
        assert_eq!(cached.key.as_deref(), Some(key.as_str()));
        assert!(!cached.online_attempted);
        let map = amber.db.lock().unwrap().all_artist_images().unwrap();
        assert_eq!(map.get("缓存歌手").map(String::as_str), Some(key.as_str()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
