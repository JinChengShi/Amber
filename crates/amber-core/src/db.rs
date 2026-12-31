//! SQLite storage for the library index, playlists, history, settings and lyrics cache.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};

use crate::credits;
use crate::models::*;

pub const UNKNOWN_ALBUM: &str = "未知专辑";
pub const UNKNOWN_ARTIST: &str = "未知艺人";
/// Shown as the album artist when no single performer holds a strict majority of its tracks
/// (compilations / live shows where each track credits its own performer).
pub const MULTI_ARTIST: &str = "多位艺人";
pub const UNKNOWN_GENRE: &str = "未知流派";

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Debug, Clone)]
pub struct NewTrack {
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
    pub has_embedded_lyrics: bool,
    pub play_path: String,
    pub src_kind: String,
}

pub struct Db {
    pub conn: Connection,
    pub data_dir: PathBuf,
    pub covers_dir: PathBuf,
}

const TRACK_COLS: &str = "t.id, t.path, t.filename, t.title, t.artist, t.album, t.album_artist, \
 t.track_no, t.disc_no, t.year, t.genre, t.duration_ms, t.format, t.sample_rate, t.bit_depth, \
 t.bitrate, t.channels, t.file_size, t.mtime, t.cover_key, t.has_lyrics, t.lyrics_source, t.missing, \
 CASE WHEN f.track_id IS NULL THEN 0 ELSE 1 END AS liked, COALESCE(s.play_count, 0) AS play_count, \
 t.play_path, t.src_kind";

const TRACK_FROM: &str = "FROM tracks t \
 LEFT JOIN favorites f ON f.track_id = t.id \
 LEFT JOIN track_stats s ON s.track_id = t.id";

fn row_to_track(row: &Row) -> rusqlite::Result<Track> {
    Ok(Track {
        id: row.get(0)?,
        path: row.get(1)?,
        filename: row.get(2)?,
        title: row.get(3)?,
        artist: row.get(4)?,
        album: row.get(5)?,
        album_artist: row.get(6)?,
        track_no: row.get(7)?,
        disc_no: row.get(8)?,
        year: row.get(9)?,
        genre: row.get(10)?,
        duration_ms: row.get(11)?,
        format: row.get(12)?,
        sample_rate: row.get(13)?,
        bit_depth: row.get(14)?,
        bitrate: row.get(15)?,
        channels: row.get(16)?,
        file_size: row.get(17)?,
        mtime: row.get(18)?,
        cover_key: row.get(19)?,
        has_lyrics: row.get(20)?,
        lyrics_source: row.get(21)?,
        missing: row.get(22)?,
        liked: row.get::<_, i64>(23)? != 0,
        play_count: row.get(24)?,
        play_path: row.get(25)?,
        src_kind: row.get(26)?,
    })
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        match c {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

fn order_clause(sort: Option<&str>, desc: bool) -> &'static str {
    match sort.unwrap_or("title") {
        "artist" => {
            if desc {
                "t.artist COLLATE NOCASE DESC, t.album COLLATE NOCASE DESC, t.disc_no DESC, t.track_no DESC, t.id DESC"
            } else {
                "t.artist COLLATE NOCASE ASC, t.album COLLATE NOCASE ASC, t.disc_no ASC, t.track_no ASC, t.id ASC"
            }
        }
        "album" => {
            if desc {
                "t.album COLLATE NOCASE DESC, t.album_artist COLLATE NOCASE DESC, t.disc_no DESC, t.track_no DESC, t.id DESC"
            } else {
                "t.album COLLATE NOCASE ASC, t.album_artist COLLATE NOCASE ASC, t.disc_no ASC, t.track_no ASC, t.id ASC"
            }
        }
        "added" => {
            if desc {
                "t.added_at DESC, t.id DESC"
            } else {
                "t.added_at ASC, t.id ASC"
            }
        }
        "duration" => {
            if desc {
                "t.duration_ms DESC, t.id ASC"
            } else {
                "t.duration_ms ASC, t.id ASC"
            }
        }
        "year" => {
            if desc {
                "t.year DESC, t.album COLLATE NOCASE ASC, t.track_no ASC"
            } else {
                "t.year ASC, t.album COLLATE NOCASE ASC, t.track_no ASC"
            }
        }
        "plays" => {
            if desc {
                "play_count DESC, t.artist COLLATE NOCASE ASC"
            } else {
                "play_count ASC, t.artist COLLATE NOCASE ASC"
            }
        }
        "path" => {
            if desc {
                "t.path COLLATE NOCASE DESC"
            } else {
                "t.path COLLATE NOCASE ASC"
            }
        }
        "plays_last" => {
            if desc {
                "COALESCE(s.last_played_at, 0) DESC"
            } else {
                "COALESCE(s.last_played_at, 0) ASC"
            }
        }
        // default: title
        _ => {
            if desc {
                "t.title COLLATE NOCASE DESC, t.artist COLLATE NOCASE DESC, t.id DESC"
            } else {
                "t.title COLLATE NOCASE ASC, t.artist COLLATE NOCASE ASC, t.id ASC"
            }
        }
    }
}

impl Db {
    pub fn open(data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(data_dir)
            .with_context(|| format!("无法创建数据目录: {}", data_dir.display()))?;
        let covers_dir = data_dir.join("covers");
        std::fs::create_dir_all(&covers_dir)?;
        let conn = Connection::open(data_dir.join("amber.db"))
            .with_context(|| format!("无法打开数据库: {}", data_dir.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_millis(4000))?;
        let db = Self {
            conn,
            data_dir: data_dir.to_path_buf(),
            covers_dir,
        };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS scan_roots (
                path TEXT PRIMARY KEY,
                enabled INTEGER NOT NULL DEFAULT 1,
                added_at INTEGER NOT NULL,
                last_scan_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS tracks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                filename TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                artist TEXT NOT NULL DEFAULT '',
                album TEXT NOT NULL DEFAULT '',
                album_artist TEXT NOT NULL DEFAULT '',
                track_no INTEGER NOT NULL DEFAULT 0,
                disc_no INTEGER NOT NULL DEFAULT 0,
                year INTEGER NOT NULL DEFAULT 0,
                genre TEXT NOT NULL DEFAULT '',
                duration_ms INTEGER NOT NULL DEFAULT 0,
                format TEXT NOT NULL DEFAULT '',
                sample_rate INTEGER NOT NULL DEFAULT 0,
                bit_depth INTEGER NOT NULL DEFAULT 0,
                bitrate INTEGER NOT NULL DEFAULT 0,
                channels INTEGER NOT NULL DEFAULT 0,
                file_size INTEGER NOT NULL DEFAULT 0,
                mtime INTEGER NOT NULL DEFAULT 0,
                cover_key TEXT,
                has_lyrics INTEGER NOT NULL DEFAULT 0,
                lyrics_source TEXT NOT NULL DEFAULT '',
                play_path TEXT NOT NULL DEFAULT '',
                src_kind TEXT NOT NULL DEFAULT '',
                missing INTEGER NOT NULL DEFAULT 0,
                added_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                scanned_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album, album_artist);
            CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist);
            CREATE INDEX IF NOT EXISTS idx_tracks_title ON tracks(title);
            CREATE TABLE IF NOT EXISTS favorites (
                track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
                added_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS playlists (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                is_auto INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS playlist_items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
                position INTEGER NOT NULL,
                added_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_playlist_items ON playlist_items(playlist_id, position);
            -- 歌单内按曲目去重 / 批量移除 / 级联删除都按 (playlist_id, track_id) 查询；
            -- 缺这个索引时几千首的增删会退化成 O(n²) 全表扫描。
            CREATE INDEX IF NOT EXISTS idx_playlist_items_track ON playlist_items(playlist_id, track_id);
            CREATE TABLE IF NOT EXISTS playlist_pending (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                position INTEGER NOT NULL DEFAULT 0,
                rel_path TEXT NOT NULL DEFAULT '',
                abs_path TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                artist TEXT NOT NULL DEFAULT '',
                album TEXT NOT NULL DEFAULT '',
                duration_ms INTEGER NOT NULL DEFAULT 0,
                file_size INTEGER NOT NULL DEFAULT 0,
                format TEXT NOT NULL DEFAULT '',
                added_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_playlist_pending ON playlist_pending(playlist_id, position);
            CREATE TABLE IF NOT EXISTS play_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_id INTEGER,
                started_at INTEGER NOT NULL,
                ended_at INTEGER,
                played_ms INTEGER NOT NULL DEFAULT 0,
                source TEXT NOT NULL DEFAULT 'queue'
            );
            CREATE INDEX IF NOT EXISTS idx_history_started ON play_history(started_at);
            CREATE TABLE IF NOT EXISTS track_stats (
                track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
                play_count INTEGER NOT NULL DEFAULT 0,
                last_played_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS lyrics_cache (
                track_id INTEGER PRIMARY KEY,
                source TEXT NOT NULL,
                payload TEXT NOT NULL,
                fetched_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS artist_images (
                artist TEXT PRIMARY KEY,
                key TEXT NOT NULL DEFAULT '',
                source TEXT NOT NULL DEFAULT '',
                fetched_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS doctor_batches (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at INTEGER NOT NULL,
                applied_count INTEGER NOT NULL DEFAULT 0,
                failed_count INTEGER NOT NULL DEFAULT 0,
                reverted_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS doctor_items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                batch_id INTEGER NOT NULL REFERENCES doctor_batches(id) ON DELETE CASCADE,
                track_id INTEGER NOT NULL,
                path TEXT NOT NULL,
                kind TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                before_json TEXT NOT NULL DEFAULT '',
                after_json TEXT NOT NULL DEFAULT '',
                reverted INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_doctor_items_batch ON doctor_items(batch_id);
            "#,
        )?;
        // Incremental migrations for databases created by earlier versions.
        self.ensure_column("tracks", "play_path", "TEXT NOT NULL DEFAULT ''")?;
        self.ensure_column("tracks", "src_kind", "TEXT NOT NULL DEFAULT ''")?;
        // Cached SHA-256 of the source file content for the library doctor's duplicate check.
        self.ensure_column("tracks", "content_hash", "TEXT NOT NULL DEFAULT ''")?;
        Ok(())
    }

    fn ensure_column(&self, table: &str, column: &str, decl: &str) -> Result<()> {
        let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let mut rows = stmt.query([])?;
        let mut exists = false;
        while let Some(row) = rows.next()? {
            let name: String = row.get(1)?;
            if name == column {
                exists = true;
                break;
            }
        }
        drop(rows);
        drop(stmt);
        if !exists {
            self.conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"))?;
        }
        Ok(())
    }

    pub fn clear_library(&self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM playlist_items; DELETE FROM favorites; DELETE FROM play_history; \
             DELETE FROM track_stats; DELETE FROM lyrics_cache; DELETE FROM tracks; DELETE FROM scan_roots;",
        )?;
        Ok(())
    }

    // ------------------------------------------------------------------ scan roots

    pub fn add_scan_root(&self, path: &str) -> Result<()> {
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO scan_roots(path, enabled, added_at) VALUES (?1, 1, ?2) \
             ON CONFLICT(path) DO UPDATE SET enabled = 1",
            params![path, now],
        )?;
        Ok(())
    }

    pub fn remove_scan_root(&self, path: &str) -> Result<()> {
        // Remove index entries under that root; never touches files on disk.
        let root = Path::new(path);
        let mut stmt = self.conn.prepare("SELECT id, path FROM tracks")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let mut ids = Vec::new();
        for row in rows {
            let (id, p) = row?;
            if Path::new(&p).starts_with(root) {
                ids.push(id);
            }
        }
        drop(stmt);
        let tx = self.conn.unchecked_transaction()?;
        for id in ids {
            tx.execute("DELETE FROM tracks WHERE id = ?1", params![id])?;
        }
        tx.execute("DELETE FROM scan_roots WHERE path = ?1", params![path])?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_scan_roots(&self) -> Result<Vec<ScanRoot>> {
        let mut stmt = self.conn.prepare(
            "SELECT r.path, r.enabled, r.added_at, r.last_scan_at, \
             (SELECT COUNT(*) FROM tracks t WHERE t.missing = 0 AND t.path LIKE r.path || '%') \
             FROM scan_roots r ORDER BY r.added_at ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ScanRoot {
                path: r.get(0)?,
                enabled: r.get::<_, i64>(1)? != 0,
                added_at: r.get(2)?,
                last_scan_at: r.get(3)?,
                track_count: r.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            let mut root = row?;
            // LIKE is only an approximation for display; refine with a path-aware count.
            root.track_count = self.count_tracks_under(&root.path)?;
            out.push(root);
        }
        Ok(out)
    }

    pub fn count_tracks_under(&self, root: &str) -> Result<i64> {
        let rp = Path::new(root);
        let mut stmt = self.conn.prepare("SELECT path FROM tracks WHERE missing = 0")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut n = 0i64;
        for row in rows {
            if Path::new(&row?).starts_with(rp) {
                n += 1;
            }
        }
        Ok(n)
    }

    pub fn enabled_roots(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT path FROM scan_roots WHERE enabled = 1 ORDER BY added_at ASC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn set_root_scanned(&self, path: &str, ts: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE scan_roots SET last_scan_at = ?2 WHERE path = ?1",
            params![path, ts],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------------ tracks

    pub fn track_light(&self, path: &str) -> Result<Option<(i64, i64, i64, bool)>> {
        let r = self
            .conn
            .query_row(
                "SELECT id, file_size, mtime, missing FROM tracks WHERE path = ?1",
                params![path],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)? != 0,
                    ))
                },
            )
            .optional()?;
        Ok(r)
    }

    /// Finds a track id by path using case-insensitive comparison (Windows paths are
    /// case-insensitive, so an "Open with" path may differ in case from the scanned one).
    pub fn track_id_by_path(&self, path: &str) -> Result<Option<i64>> {
        let r = self
            .conn
            .query_row(
                "SELECT id FROM tracks WHERE path = ?1 COLLATE NOCASE ORDER BY id LIMIT 1",
                params![path],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        Ok(r)
    }

    /// Marks a track as seen in the current scan generation, forcing a re-index if it was missing.
    /// Clears the cached cover key for a track (used after tag editing removed embedded art).
    /// Lists tracks matching a SQL condition on `tracks t` (same joins and column set as
    /// `Track`), with a caller-supplied ORDER BY clause.
    pub fn tracks_where(&self, cond: &str, order: &str, limit: i64, offset: i64) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLS} {TRACK_FROM} WHERE {cond} ORDER BY {order} LIMIT ?1 OFFSET ?2"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit, offset], row_to_track)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Stores the cached content hash (SHA-256 hex) for a track path.
    pub fn set_track_content_hash(&self, path: &str, hash: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET content_hash = ?2 WHERE path = ?1",
            params![path, hash],
        )?;
        Ok(())
    }

    /// Removes a single track's cached lyrics so the next lookup starts fresh.
    pub fn delete_lyrics_cache_one(&self, track_id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM lyrics_cache WHERE track_id = ?1", params![track_id])?;
        Ok(())
    }

    pub fn clear_track_cover(&self, path: &str) -> Result<()> {
        self.conn.execute("UPDATE tracks SET cover_key = NULL WHERE path = ?1", params![path])?;
        Ok(())
    }

    pub fn touch_track(&self, path: &str, scanned_at: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET scanned_at = ?2, missing = 0 WHERE path = ?1",
            params![path, scanned_at],
        )?;
        Ok(())
    }

    pub fn upsert_track(&self, t: &NewTrack, scanned_at: i64) -> Result<i64> {
        let now = now_ms();
        let lyrics_source = if t.has_embedded_lyrics { "embedded" } else { "" };
        self.conn.execute(
            r#"INSERT INTO tracks (
                path, filename, title, artist, album, album_artist, track_no, disc_no, year, genre,
                duration_ms, format, sample_rate, bit_depth, bitrate, channels, file_size, mtime,
                cover_key, has_lyrics, lyrics_source, missing, added_at, updated_at, scanned_at,
                play_path, src_kind
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,0,?22,?22,?23,?24,?25)
            ON CONFLICT(path) DO UPDATE SET
                filename = excluded.filename,
                title = excluded.title,
                artist = excluded.artist,
                album = excluded.album,
                album_artist = excluded.album_artist,
                track_no = excluded.track_no,
                disc_no = excluded.disc_no,
                year = excluded.year,
                genre = excluded.genre,
                duration_ms = excluded.duration_ms,
                format = excluded.format,
                sample_rate = excluded.sample_rate,
                bit_depth = excluded.bit_depth,
                bitrate = excluded.bitrate,
                channels = excluded.channels,
                file_size = excluded.file_size,
                mtime = excluded.mtime,
                cover_key = COALESCE(excluded.cover_key, tracks.cover_key),
                has_lyrics = MAX(excluded.has_lyrics, tracks.has_lyrics),
                lyrics_source = CASE WHEN excluded.has_lyrics = 1 THEN 'embedded' ELSE tracks.lyrics_source END,
                missing = 0,
                updated_at = excluded.updated_at,
                scanned_at = excluded.scanned_at,
                play_path = excluded.play_path,
                src_kind = excluded.src_kind"#,
            params![
                t.path,
                t.filename,
                t.title,
                t.artist,
                t.album,
                t.album_artist,
                t.track_no,
                t.disc_no,
                t.year,
                t.genre,
                t.duration_ms,
                t.format,
                t.sample_rate,
                t.bit_depth,
                t.bitrate,
                t.channels,
                t.file_size,
                t.mtime,
                t.cover_key,
                t.has_embedded_lyrics as i64,
                lyrics_source,
                now,
                scanned_at,
                t.play_path,
                t.src_kind,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM tracks WHERE path = ?1",
            params![t.path],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    /// Marks tracks under `root` that were not seen in the current scan generation as missing.
    pub fn mark_missing_under(&self, root: &str, scanned_at: i64) -> Result<usize> {
        let rp = Path::new(root);
        let mut stmt = self.conn.prepare(
            "SELECT id, path FROM tracks WHERE missing = 0 AND scanned_at < ?1",
        )?;
        let rows = stmt.query_map(params![scanned_at], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut ids = Vec::new();
        for row in rows {
            let (id, p) = row?;
            if Path::new(&p).starts_with(rp) {
                ids.push(id);
            }
        }
        drop(stmt);
        for id in &ids {
            self.conn.execute(
                "UPDATE tracks SET missing = 1, updated_at = ?2 WHERE id = ?1",
                params![id, now_ms()],
            )?;
        }
        Ok(ids.len())
    }

    pub fn track_by_id(&self, id: i64) -> Result<Option<Track>> {
        let sql = format!("SELECT {TRACK_COLS} {TRACK_FROM} WHERE t.id = ?1");
        let t = self
            .conn
            .query_row(&sql, params![id], row_to_track)
            .optional()?;
        Ok(t)
    }

    pub fn list_tracks(&self, q: &TrackQuery) -> Result<Vec<Track>> {
        let mut sql = format!("SELECT {TRACK_COLS} {TRACK_FROM} WHERE 1=1");
        let mut args: Vec<Value> = Vec::new();
        if !q.include_missing() {
            sql.push_str(" AND t.missing = 0");
        }
        if let Some(s) = q.search.as_deref().filter(|s| !s.trim().is_empty()) {
            let like = format!("%{}%", escape_like(s.trim()));
            sql.push_str(
                " AND (t.title LIKE ? ESCAPE '\\' OR t.artist LIKE ? ESCAPE '\\' OR t.album LIKE ? ESCAPE '\\' OR t.filename LIKE ? ESCAPE '\\' OR t.album_artist LIKE ? ESCAPE '\\')",
            );
            for _ in 0..5 {
                args.push(Value::Text(like.clone()));
            }
        }
        if let Some(a) = q.album.as_deref() {
            sql.push_str(" AND t.album = ?");
            args.push(Value::Text(a.to_string()));
            if let Some(aa) = q.album_artist.as_deref() {
                sql.push_str(" AND t.album_artist = ?");
                args.push(Value::Text(aa.to_string()));
            }
        }
        let artist_filter = q.artist.as_deref().map(str::trim).filter(|a| !a.is_empty());
        if let Some(a) = artist_filter {
            // Candidate superset: the raw credit text still contains the name. Exact split-name
            // matching happens below so "叶蒨文" also finds "A-Lin、叶蒨文".
            sql.push_str(" AND t.artist LIKE ? ESCAPE '\\'");
            args.push(Value::Text(format!("%{}%", escape_like(a))));
        }
        if let Some(g) = q.genre.as_deref() {
            sql.push_str(" AND t.genre = ?");
            args.push(Value::Text(g.to_string()));
        }
        sql.push_str(" ORDER BY ");
        sql.push_str(order_clause(q.sort.as_deref(), q.descending));
        sql.push_str(" LIMIT ? OFFSET ?");
        // 未显式指定 limit 时不截断（SQLite 中 LIMIT -1 表示不限制），避免大曲库 / 大歌单被默认上限截断。
        args.push(Value::Integer(q.limit.filter(|n| *n >= 0).unwrap_or(-1)));
        args.push(Value::Integer(q.offset.unwrap_or(0).max(0)));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args.iter()), row_to_track)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        if let Some(a) = artist_filter {
            out.retain(|t| credits::credit_has_artist(&t.artist, a));
        }
        Ok(out)
    }

    pub fn count_tracks(&self, q: &TrackQuery) -> Result<i64> {
        let artist_filter = q.artist.as_deref().map(str::trim).filter(|a| !a.is_empty());
        let mut sql = if artist_filter.is_some() {
            String::from("SELECT t.artist FROM tracks t WHERE 1=1")
        } else {
            String::from("SELECT COUNT(*) FROM tracks t WHERE 1=1")
        };
        let mut args: Vec<Value> = Vec::new();
        if !q.include_missing() {
            sql.push_str(" AND t.missing = 0");
        }
        if let Some(s) = q.search.as_deref().filter(|s| !s.trim().is_empty()) {
            let like = format!("%{}%", escape_like(s.trim()));
            sql.push_str(
                " AND (t.title LIKE ? ESCAPE '\\' OR t.artist LIKE ? ESCAPE '\\' OR t.album LIKE ? ESCAPE '\\' OR t.filename LIKE ? ESCAPE '\\' OR t.album_artist LIKE ? ESCAPE '\\')",
            );
            for _ in 0..5 {
                args.push(Value::Text(like.clone()));
            }
        }
        if let Some(a) = q.album.as_deref() {
            sql.push_str(" AND t.album = ?");
            args.push(Value::Text(a.to_string()));
            if let Some(aa) = q.album_artist.as_deref() {
                sql.push_str(" AND t.album_artist = ?");
                args.push(Value::Text(aa.to_string()));
            }
        }
        if let Some(a) = artist_filter {
            sql.push_str(" AND t.artist LIKE ? ESCAPE '\\'");
            args.push(Value::Text(format!("%{}%", escape_like(a))));
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(args.iter()), |r| r.get::<_, String>(0))?;
            let mut n = 0i64;
            for r in rows {
                if credits::credit_has_artist(&r?, a) {
                    n += 1;
                }
            }
            return Ok(n);
        }
        let n: i64 = self
            .conn
            .query_row(&sql, params_from_iter(args.iter()), |r| r.get(0))?;
        Ok(n)
    }

    pub fn playables_for_ids(&self, ids: &[i64]) -> Result<Vec<PlayableTrack>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, path, filename, title, artist, album, album_artist, duration_ms, cover_key, \
             format, sample_rate, bit_depth, bitrate, channels, play_path, src_kind FROM tracks WHERE id = ?1",
        )?;
        let mut map: HashMap<i64, PlayableTrack> = HashMap::new();
        for id in ids {
            if map.contains_key(id) {
                continue;
            }
            let row = stmt
                .query_row(params![id], |r| {
                    Ok((
                        PlayableTrack {
                            id: r.get(0)?,
                            path: r.get(1)?,
                            filename: r.get(2)?,
                            title: r.get(3)?,
                            artist: r.get(4)?,
                            album: r.get(5)?,
                            album_artist: r.get(6)?,
                            duration_ms: r.get(7)?,
                            cover_key: r.get(8)?,
                            format: r.get(9)?,
                            sample_rate: r.get(10)?,
                            bit_depth: r.get(11)?,
                            bitrate: r.get(12)?,
                            channels: r.get(13)?,
                        },
                        r.get::<_, String>(14)?,
                        r.get::<_, String>(15)?,
                    ))
                })
                .optional()?;
            if let Some((mut p, stored_play, src_kind)) = row {
                p.path = self.resolve_play_path(p.id, &p.path, &stored_play, &src_kind)?;
                map.insert(*id, p);
            }
        }
        Ok(ids.iter().filter_map(|id| map.get(id).cloned()).collect())
    }

    /// Returns the plaintext path for a track. Encrypted tracks keep their source path in
    /// `path` and a cache path in `play_path`; if the cache was cleared, it is rebuilt lazily.
    pub fn resolve_play_path(&self, id: i64, original: &str, stored_play: &str, src_kind: &str) -> Result<String> {
        if src_kind.is_empty() {
            return Ok(original.to_string());
        }
        if !stored_play.is_empty() && Path::new(stored_play).is_file() {
            return Ok(stored_play.to_string());
        }
        let cached = crate::unlock::ensure_cached(&self.data_dir, Path::new(original), &crate::unlock::UnlockOptions::default())
            .map_err(|e| anyhow::anyhow!("解码加密音频失败（{src_kind}）：{e}"))?;
        let play = cached.path.to_string_lossy().to_string();
        let _ = self.conn.execute("UPDATE tracks SET play_path = ?1 WHERE id = ?2", params![play, id]);
        Ok(play)
    }

    /// Clears cached plaintext paths after the decoded cache directory has been removed.
    pub fn clear_play_paths(&self) -> Result<()> {
        self.conn.execute("UPDATE tracks SET play_path = '' WHERE play_path != '' OR src_kind != ''", [])?;
        Ok(())
    }

    // ------------------------------------------------------------------ albums / artists

    /// Albums are grouped by album title. Compilation / live-show tags usually store each
    /// performer in `album_artist` (or omit ALBUMARTIST, making the scanner fall back to the
    /// track artist), so grouping by `(album, album_artist)` would split one album into many
    /// one-track albums. The displayed album artist is the performer holding a strict majority
    /// of the tracks, otherwise `多位艺人`.
    pub fn list_albums(&self) -> Result<Vec<AlbumSummary>> {
        let mut stmt = self.conn.prepare(
            r#"SELECT t.album, t.album_artist, MAX(t.year), COUNT(*), SUM(t.duration_ms),
                      (SELECT t2.cover_key FROM tracks t2
                        WHERE t2.album = t.album AND t2.missing = 0 AND t2.cover_key IS NOT NULL
                        ORDER BY t2.disc_no, t2.track_no, t2.id LIMIT 1),
                      MIN(t.id)
               FROM tracks t WHERE t.missing = 0
               GROUP BY t.album, t.album_artist
               ORDER BY t.album COLLATE NOCASE, t.album_artist COLLATE NOCASE"#,
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0) as i32,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        struct Acc {
            year: i32,
            track_count: i64,
            duration_ms: i64,
            cover_key: Option<String>,
            first_track_id: i64,
            artists: HashMap<String, i64>,
        }
        let mut map: HashMap<String, Acc> = HashMap::new();
        for r in rows {
            let (album, album_artist, year, count, duration_ms, cover_key, first_track_id) = r?;
            let acc = map.entry(album).or_insert_with(|| Acc {
                year: 0,
                track_count: 0,
                duration_ms: 0,
                cover_key: None,
                first_track_id: 0,
                artists: HashMap::new(),
            });
            acc.year = acc.year.max(year);
            acc.track_count += count;
            acc.duration_ms += duration_ms;
            if acc.cover_key.is_none() {
                acc.cover_key = cover_key;
            }
            if acc.first_track_id == 0 || first_track_id < acc.first_track_id {
                acc.first_track_id = first_track_id;
            }
            *acc.artists.entry(album_artist).or_insert(0) += count;
        }
        let mut out: Vec<AlbumSummary> = map
            .into_iter()
            .map(|(album, acc)| {
                let dominant = acc
                    .artists
                    .iter()
                    .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)));
                let album_artist = match dominant {
                    Some((name, n)) if *n * 2 > acc.track_count => name.clone(),
                    _ => MULTI_ARTIST.to_string(),
                };
                AlbumSummary {
                    album,
                    album_artist,
                    year: acc.year,
                    track_count: acc.track_count,
                    duration_ms: acc.duration_ms,
                    cover_key: acc.cover_key,
                    first_track_id: acc.first_track_id,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            a.album_artist
                .to_lowercase()
                .cmp(&b.album_artist.to_lowercase())
                .then_with(|| a.album.to_lowercase().cmp(&b.album.to_lowercase()))
        });
        Ok(out)
    }

    /// One entry per individual artist after splitting collaboration credits
    /// ("A-Lin、叶蒨文" counts as both A-Lin and 叶蒨文). Albums are counted by album
    /// title, matching [`Self::list_albums`]; the cover comes from the newest track that has one.
    fn artist_rollup(&self) -> Result<HashMap<String, ArtistSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT t.artist, t.album, t.cover_key FROM tracks t \
             WHERE t.missing = 0 ORDER BY t.year DESC, t.id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        struct Acc {
            summary: ArtistSummary,
            albums: HashSet<String>,
        }
        let mut map: HashMap<String, Acc> = HashMap::new();
        for row in rows {
            let (raw_artist, album, cover_key) = row?;
            for name in credits::split_artists(&raw_artist) {
                let key = credits::artist_key(&name);
                if key.is_empty() {
                    continue;
                }
                let acc = map.entry(key).or_insert_with(|| Acc {
                    summary: ArtistSummary {
                        name: name.clone(),
                        album_count: 0,
                        track_count: 0,
                        cover_key: None,
                    },
                    albums: HashSet::new(),
                });
                acc.summary.track_count += 1;
                acc.albums.insert(album.clone());
                if acc.summary.cover_key.is_none() && cover_key.is_some() {
                    acc.summary.cover_key = cover_key.clone();
                }
            }
        }
        Ok(map
            .into_iter()
            .map(|(key, acc)| {
                let mut summary = acc.summary;
                summary.album_count = acc.albums.len() as i64;
                (key, summary)
            })
            .collect())
    }

    pub fn list_artists(&self) -> Result<Vec<ArtistSummary>> {
        let mut out: Vec<ArtistSummary> = self.artist_rollup()?.into_values().collect();
        out.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(out)
    }

    pub fn list_genres(&self) -> Result<Vec<(String, i64)>> {
        let mut stmt = self.conn.prepare(
            "SELECT genre, COUNT(*) FROM tracks WHERE missing = 0 GROUP BY genre ORDER BY genre COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn search(&self, q: &str, limit: i64) -> Result<SearchResults> {
        let query = TrackQuery {
            search: Some(q.to_string()),
            limit: Some(limit),
            ..Default::default()
        };
        let tracks = self.list_tracks(&query)?;
        let total_tracks = self.count_tracks(&query)?;
        let needle = q.trim().to_lowercase();
        // Reuse the canonical album grouping so search results and the album page agree.
        let mut albums: Vec<AlbumSummary> = self
            .list_albums()?
            .into_iter()
            .filter(|a| {
                a.album.to_lowercase().contains(&needle)
                    || a.album_artist.to_lowercase().contains(&needle)
            })
            .collect();
        albums.sort_by(|a, b| {
            a.album
                .to_lowercase()
                .cmp(&b.album.to_lowercase())
                .then_with(|| a.album.cmp(&b.album))
        });
        albums.truncate(12);
        // Artists are matched against the split credit names so searching "叶蒨文" also finds the
        // collaboration credit "A-Lin、叶蒨文", and counts reflect each artist's own tracks.
        let mut artists: Vec<ArtistSummary> = if needle.is_empty() {
            Vec::new()
        } else {
            let mut all: Vec<ArtistSummary> = self.artist_rollup()?.into_values().collect();
            all.retain(|a| a.name.to_lowercase().contains(&needle));
            all.sort_by(|a, b| {
                a.name
                    .to_lowercase()
                    .cmp(&b.name.to_lowercase())
                    .then_with(|| a.name.cmp(&b.name))
            });
            all.truncate(12);
            all
        };
        artists.shrink_to_fit();
        Ok(SearchResults {
            tracks,
            albums,
            artists,
            total_tracks,
        })
    }

    // ------------------------------------------------------------------ favorites / history

    pub fn toggle_favorite(&self, track_id: i64) -> Result<bool> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT track_id FROM favorites WHERE track_id = ?1",
                params![track_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            self.conn
                .execute("DELETE FROM favorites WHERE track_id = ?1", params![track_id])?;
            Ok(false)
        } else {
            self.conn.execute(
                "INSERT INTO favorites(track_id, added_at) VALUES (?1, ?2)",
                params![track_id, now_ms()],
            )?;
            Ok(true)
        }
    }

    pub fn list_liked(&self) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLS} {TRACK_FROM} WHERE t.missing = 0 AND f.track_id IS NOT NULL ORDER BY f.added_at DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_track)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn record_play_start(&self, track_id: i64) -> Result<()> {
        let now = now_ms();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO play_history(track_id, started_at, source) VALUES (?1, ?2, 'queue')",
            params![track_id, now],
        )?;
        tx.execute(
            "INSERT INTO track_stats(track_id, play_count, last_played_at) VALUES (?1, 1, ?2) \
             ON CONFLICT(track_id) DO UPDATE SET play_count = play_count + 1, last_played_at = excluded.last_played_at",
            params![track_id, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_recent(&self, limit: i64) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLS} {TRACK_FROM} WHERE t.missing = 0 AND s.last_played_at IS NOT NULL ORDER BY s.last_played_at DESC LIMIT ?1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit], row_to_track)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_top(&self, limit: i64) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLS} {TRACK_FROM} WHERE t.missing = 0 AND s.play_count > 0 ORDER BY s.play_count DESC, s.last_played_at DESC LIMIT ?1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit], row_to_track)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    // ------------------------------------------------------------------ playlists

    pub fn list_playlists(&self) -> Result<Vec<PlaylistSummary>> {
        let mut stmt = self.conn.prepare(
            r#"SELECT p.id, p.name, p.created_at, p.updated_at,
                      (SELECT COUNT(*) FROM playlist_items pi JOIN tracks t ON t.id = pi.track_id WHERE pi.playlist_id = p.id),
                      (SELECT COALESCE(SUM(t.duration_ms), 0) FROM playlist_items pi JOIN tracks t ON t.id = pi.track_id WHERE pi.playlist_id = p.id),
                      (SELECT t.cover_key FROM playlist_items pi JOIN tracks t ON t.id = pi.track_id
                        WHERE pi.playlist_id = p.id AND t.cover_key IS NOT NULL ORDER BY pi.position LIMIT 1),
                      (SELECT COUNT(*) FROM playlist_pending pp WHERE pp.playlist_id = p.id)
               FROM playlists p ORDER BY p.updated_at DESC, p.id DESC"#,
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(PlaylistSummary {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
                updated_at: r.get(3)?,
                track_count: r.get(4)?,
                duration_ms: r.get(5)?,
                cover_key: r.get(6)?,
                pending_count: r.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn playlist_summary(&self, id: i64) -> Result<Option<PlaylistSummary>> {
        Ok(self.list_playlists()?.into_iter().find(|p| p.id == id))
    }

    pub fn create_playlist(&self, name: &str) -> Result<i64> {
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO playlists(name, is_auto, created_at, updated_at) VALUES (?1, 0, ?2, ?2)",
            params![name, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE playlists SET name = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, name, now_ms()],
        )?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM playlists WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn playlist_tracks(&self, playlist_id: i64) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {TRACK_COLS} {TRACK_FROM} JOIN playlist_items pi ON pi.track_id = t.id \
             WHERE pi.playlist_id = ?1 ORDER BY pi.position ASC, pi.id ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![playlist_id], row_to_track)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn playlist_detail(&self, id: i64) -> Result<Option<PlaylistDetail>> {
        let Some(playlist) = self.playlist_summary(id)? else {
            return Ok(None);
        };
        let tracks = self.playlist_tracks(id)?;
        let pending = self.playlist_pending(id)?;
        Ok(Some(PlaylistDetail { playlist, tracks, pending }))
    }

    /// Placeholder entries ("待定位") of an imported playlist, ordered by import position.
    pub fn playlist_pending(&self, playlist_id: i64) -> Result<Vec<PendingItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, playlist_id, position, rel_path, abs_path, title, artist, album, \
                    duration_ms, file_size, format \
             FROM playlist_pending WHERE playlist_id = ?1 ORDER BY position ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![playlist_id], |r| {
            Ok(PendingItem {
                id: r.get(0)?,
                playlist_id: r.get(1)?,
                position: r.get(2)?,
                rel_path: r.get(3)?,
                abs_path: r.get(4)?,
                title: r.get(5)?,
                artist: r.get(6)?,
                album: r.get(7)?,
                duration_ms: r.get(8)?,
                file_size: r.get(9)?,
                format: r.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// All library tracks that still exist on disk, used for import/relink matching.
    pub fn all_tracks_for_match(&self) -> Result<Vec<Track>> {
        let sql = format!("SELECT {TRACK_COLS} {TRACK_FROM} WHERE t.missing = 0 ORDER BY t.id ASC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_track)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    fn insert_pending_rows(&self, playlist_id: i64, pending: &[PendingItem], now: i64) -> Result<usize> {
        let mut pos: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM ( \
                SELECT position FROM playlist_items WHERE playlist_id = ?1 \
                UNION ALL SELECT position FROM playlist_pending WHERE playlist_id = ?1)",
            params![playlist_id],
            |r| r.get(0),
        )?;
        let mut n = 0usize;
        for p in pending {
            let want = if p.position >= 0 { p.position } else { pos };
            self.conn.execute(
                "INSERT INTO playlist_pending(playlist_id, position, rel_path, abs_path, title, artist, album, duration_ms, file_size, format, added_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    playlist_id,
                    want,
                    p.rel_path,
                    p.abs_path,
                    p.title,
                    p.artist,
                    p.album,
                    p.duration_ms,
                    p.file_size,
                    p.format,
                    now
                ],
            )?;
            pos = want + 1;
            n += 1;
        }
        Ok(n)
    }

    fn insert_track_id_rows(&self, playlist_id: i64, track_ids: &[i64], now: i64) -> Result<usize> {
        let mut pos: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM ( \
                SELECT position FROM playlist_items WHERE playlist_id = ?1 \
                UNION ALL SELECT position FROM playlist_pending WHERE playlist_id = ?1)",
            params![playlist_id],
            |r| r.get(0),
        )?;
        let mut added = 0usize;
        for tid in track_ids {
            let exists: Option<i64> = self
                .conn
                .query_row(
                    "SELECT id FROM playlist_items WHERE playlist_id = ?1 AND track_id = ?2 LIMIT 1",
                    params![playlist_id, tid],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_some() {
                continue;
            }
            let valid: Option<i64> = self
                .conn
                .query_row("SELECT id FROM tracks WHERE id = ?1", params![tid], |r| r.get(0))
                .optional()?;
            if valid.is_none() {
                continue;
            }
            self.conn.execute(
                "INSERT INTO playlist_items(playlist_id, track_id, position, added_at) VALUES (?1, ?2, ?3, ?4)",
                params![playlist_id, tid, pos, now],
            )?;
            pos += 1;
            added += 1;
        }
        Ok(added)
    }

    fn touch_playlist(&self, playlist_id: i64, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
            params![playlist_id, now],
        )?;
        Ok(())
    }

    /// Creates a playlist and fills it with imported tracks and placeholders (order preserved).
    pub fn create_playlist_with_contents(
        &self,
        name: &str,
        track_ids: &[i64],
        pending: &[PendingItem],
    ) -> Result<i64> {
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO playlists(name, is_auto, created_at, updated_at) VALUES (?1, 0, ?2, ?2)",
            params![name, now],
        )?;
        let id = self.conn.last_insert_rowid();
        self.insert_track_id_rows(id, track_ids, now)?;
        // Pending positions keep the original import index when provided; new playlists have no gaps.
        self.insert_pending_rows(id, pending, now)?;
        Ok(id)
    }

    /// Appends imported tracks and placeholders to an existing playlist. Returns (tracks_added, pending_added).
    pub fn merge_playlist_contents(
        &self,
        playlist_id: i64,
        track_ids: &[i64],
        pending: &[PendingItem],
    ) -> Result<(usize, usize)> {
        let now = now_ms();
        let tracks = self.insert_track_id_rows(playlist_id, track_ids, now)?;
        let pend = self.insert_pending_rows(playlist_id, pending, now)?;
        self.touch_playlist(playlist_id, now)?;
        Ok((tracks, pend))
    }

    /// Replaces all entries of an existing playlist with imported content. Returns (tracks, pending).
    pub fn replace_playlist_contents(
        &self,
        playlist_id: i64,
        track_ids: &[i64],
        pending: &[PendingItem],
    ) -> Result<(usize, usize)> {
        let now = now_ms();
        self.conn
            .execute("DELETE FROM playlist_items WHERE playlist_id = ?1", params![playlist_id])?;
        self.conn
            .execute("DELETE FROM playlist_pending WHERE playlist_id = ?1", params![playlist_id])?;
        let tracks = self.insert_track_id_rows(playlist_id, track_ids, now)?;
        let pend = self.insert_pending_rows(playlist_id, pending, now)?;
        self.touch_playlist(playlist_id, now)?;
        Ok((tracks, pend))
    }

    /// Removes a pending placeholder; returns its playlist id when found.
    pub fn remove_pending_item(&self, pending_id: i64) -> Result<Option<i64>> {
        let pid: Option<i64> = self
            .conn
            .query_row(
                "SELECT playlist_id FROM playlist_pending WHERE id = ?1",
                params![pending_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(pid) = pid {
            self.conn
                .execute("DELETE FROM playlist_pending WHERE id = ?1", params![pending_id])?;
            self.touch_playlist(pid, now_ms())?;
        }
        Ok(pid)
    }

    /// Resolves a placeholder to a library track: removes the placeholder and inserts the track at
    /// the placeholder's position (unless the track is already in the playlist).
    pub fn resolve_pending_item(&self, pending_id: i64, track_id: i64) -> Result<bool> {
        let Some(p) = self
            .conn
            .query_row(
                "SELECT playlist_id, position FROM playlist_pending WHERE id = ?1",
                params![pending_id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?
        else {
            return Ok(false);
        };
        let (playlist_id, position) = p;
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM playlist_items WHERE playlist_id = ?1 AND track_id = ?2 LIMIT 1",
                params![playlist_id, track_id],
                |r| r.get(0),
            )
            .optional()?;
        let valid: Option<i64> = self
            .conn
            .query_row("SELECT id FROM tracks WHERE id = ?1", params![track_id], |r| r.get(0))
            .optional()?;
        if valid.is_none() {
            return Ok(false);
        }
        let now = now_ms();
        if exists.is_none() {
            self.conn.execute(
                "UPDATE playlist_items SET position = position + 1 WHERE playlist_id = ?1 AND position >= ?2",
                params![playlist_id, position],
            )?;
            self.conn.execute(
                "UPDATE playlist_pending SET position = position + 1 WHERE playlist_id = ?1 AND position > ?2",
                params![playlist_id, position],
            )?;
            self.conn.execute(
                "INSERT INTO playlist_items(playlist_id, track_id, position, added_at) VALUES (?1, ?2, ?3, ?4)",
                params![playlist_id, track_id, position, now],
            )?;
        }
        self.conn
            .execute("DELETE FROM playlist_pending WHERE id = ?1", params![pending_id])?;
        self.touch_playlist(playlist_id, now)?;
        Ok(true)
    }

    /// Appends tracks to a playlist, skipping ones already present. Returns how many were added.
    pub fn add_to_playlist(&self, playlist_id: i64, track_ids: &[i64]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let mut pos: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_items WHERE playlist_id = ?1",
            params![playlist_id],
            |r| r.get(0),
        )?;
        let now = now_ms();
        let mut added = 0usize;
        for tid in track_ids {
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT id FROM playlist_items WHERE playlist_id = ?1 AND track_id = ?2 LIMIT 1",
                    params![playlist_id, tid],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_some() {
                continue;
            }
            let valid: Option<i64> = tx
                .query_row("SELECT id FROM tracks WHERE id = ?1", params![tid], |r| r.get(0))
                .optional()?;
            if valid.is_none() {
                continue;
            }
            tx.execute(
                "INSERT INTO playlist_items(playlist_id, track_id, position, added_at) VALUES (?1, ?2, ?3, ?4)",
                params![playlist_id, tid, pos, now],
            )?;
            pos += 1;
            added += 1;
        }
        tx.execute(
            "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
            params![playlist_id, now],
        )?;
        tx.commit()?;
        Ok(added)
    }

    pub fn remove_from_playlist(&self, playlist_id: i64, track_id: i64) -> Result<usize> {
        let n = self.conn.execute(
            "DELETE FROM playlist_items WHERE playlist_id = ?1 AND track_id = ?2",
            params![playlist_id, track_id],
        )?;
        self.conn.execute(
            "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
            params![playlist_id, now_ms()],
        )?;
        Ok(n)
    }

    /// Removes many tracks from a playlist in a single transaction (one fsync, no per-track IPC).
    /// Returns how many rows were actually removed.
    pub fn remove_tracks_from_playlist(&self, playlist_id: i64, track_ids: &[i64]) -> Result<usize> {
        if track_ids.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut removed = 0usize;
        {
            let mut stmt = tx.prepare(
                "DELETE FROM playlist_items WHERE playlist_id = ?1 AND track_id = ?2",
            )?;
            for tid in track_ids {
                removed += stmt.execute(params![playlist_id, tid])?;
            }
        }
        if removed > 0 {
            tx.execute(
                "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
                params![playlist_id, now_ms()],
            )?;
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn reorder_playlist(&self, playlist_id: i64, ordered_track_ids: &[i64]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "SELECT id, track_id FROM playlist_items WHERE playlist_id = ?1 ORDER BY position ASC, id ASC",
            )?;
            let rows = stmt.query_map(params![playlist_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?;
            let mut existing = Vec::new();
            for r in rows {
                existing.push(r?);
            }
            // Build new order: follow ordered_track_ids for items that exist, then append leftovers.
            let mut used = vec![false; existing.len()];
            let mut new_order: Vec<i64> = Vec::new();
            for tid in ordered_track_ids {
                if let Some(pos) = existing
                    .iter()
                    .enumerate()
                    .position(|(i, (_, t))| t == tid && !used[i])
                {
                    used[pos] = true;
                    new_order.push(existing[pos].0);
                }
            }
            for (i, (item_id, _)) in existing.iter().enumerate() {
                if !used[i] {
                    new_order.push(*item_id);
                }
            }
            for (pos, item_id) in new_order.iter().enumerate() {
                tx.execute(
                    "UPDATE playlist_items SET position = ?2 WHERE id = ?1",
                    params![item_id, pos as i64],
                )?;
            }
        }
        tx.execute(
            "UPDATE playlists SET updated_at = ?2 WHERE id = ?1",
            params![playlist_id, now_ms()],
        )?;
        tx.commit()?;
        Ok(())
    }

    // ------------------------------------------------------------------ settings

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let v = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", params![key], |r| r.get(0))
            .optional()?;
        Ok(v)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn all_settings(&self) -> Result<HashMap<String, String>> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for r in rows {
            let (k, v) = r?;
            map.insert(k, v);
        }
        Ok(map)
    }

    // ------------------------------------------------------------------ lyrics cache

    pub fn save_lyrics_cache(&self, track_id: i64, source: &str, payload: &str, fetched_at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO lyrics_cache(track_id, source, payload, fetched_at) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(track_id) DO UPDATE SET source = excluded.source, payload = excluded.payload, fetched_at = excluded.fetched_at",
            params![track_id, source, payload, fetched_at],
        )?;
        Ok(())
    }

    pub fn get_lyrics_cache(&self, track_id: i64) -> Result<Option<(String, String, i64)>> {
        let r = self
            .conn
            .query_row(
                "SELECT source, payload, fetched_at FROM lyrics_cache WHERE track_id = ?1",
                params![track_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(r)
    }

    pub fn clear_lyrics_cache(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM lyrics_cache", [])?)
    }

    pub fn set_track_lyrics_source(&self, track_id: i64, has_lyrics: bool, source: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET has_lyrics = ?2, lyrics_source = ?3 WHERE id = ?1",
            params![track_id, has_lyrics as i64, source],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------------ artist images

    /// Returns `(key, source, fetched_at)`. An empty `key` is a negative cache entry
    /// (lookup attempted, no suitable photo found).
    pub fn get_artist_image(&self, artist: &str) -> Result<Option<(String, String, i64)>> {
        let r = self
            .conn
            .query_row(
                "SELECT key, source, fetched_at FROM artist_images WHERE artist = ?1",
                params![artist],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(r)
    }

    pub fn set_artist_image(&self, artist: &str, key: &str, source: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO artist_images(artist, key, source, fetched_at) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(artist) DO UPDATE SET key = excluded.key, source = excluded.source, fetched_at = excluded.fetched_at",
            params![artist, key, source, now_ms()],
        )?;
        Ok(())
    }

    /// All cached positive mappings `artist -> cover key` (negative entries are omitted).
    pub fn all_artist_images(&self) -> Result<HashMap<String, String>> {
        let mut stmt = self.conn.prepare("SELECT artist, key FROM artist_images WHERE key <> ''")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for r in rows {
            let (artist, key) = r?;
            map.insert(artist, key);
        }
        Ok(map)
    }

    // ------------------------------------------------------------------ stats

    pub fn library_stats(&self) -> Result<LibraryStats> {
        let (track_count, total_duration_ms, total_size, with_cover, lossless_count): (i64, i64, i64, i64, i64) = self
            .conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(duration_ms),0), COALESCE(SUM(file_size),0), \
                 COALESCE(SUM(CASE WHEN cover_key IS NOT NULL THEN 1 ELSE 0 END), 0), \
                 COALESCE(SUM(CASE WHEN format IN ('flac','wav','ape','wv','dsf','dff','aiff','alac') THEN 1 ELSE 0 END), 0) \
                 FROM tracks WHERE missing = 0",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
        let missing_count: i64 =
            self.conn.query_row("SELECT COUNT(*) FROM tracks WHERE missing = 1", [], |r| r.get(0))?;
        let album_count: i64 = self.conn.query_row(
            "SELECT COUNT(DISTINCT album) FROM tracks WHERE missing = 0",
            [],
            |r| r.get(0),
        )?;
        // Counts individual artists, not raw credit strings ("A-Lin、叶蒨文" is two artists).
        let artist_count = self.artist_rollup()?.len() as i64;
        let total_play_count: i64 = self
            .conn
            .query_row("SELECT COALESCE(SUM(play_count), 0) FROM track_stats", [], |r| r.get(0))
            .unwrap_or(0);
        Ok(LibraryStats {
            track_count,
            album_count,
            artist_count,
            total_duration_ms,
            total_size,
            missing_count,
            with_cover,
            lossless_count,
            total_play_count,
        })
    }

    /// Fast health summary for the library doctor (sidebar badge / boot). Full duplicate
    /// hashing lives in `doctor::report`; this only reuses cached hashes.
    pub fn doctor_summary(&self) -> Result<Vec<(String, i64)>> {
        let s = crate::doctor::quick_summary(self)?;
        Ok(vec![
            ("missing_cover".to_string(), s.missing_cover),
            ("missing_lyrics".to_string(), s.missing_lyrics),
            ("missing_metadata".to_string(), s.missing_metadata),
            ("missing_files".to_string(), s.missing_files),
            ("duplicate_groups".to_string(), s.duplicate_groups),
            ("duplicate_files".to_string(), s.duplicate_files),
            ("naming_issues".to_string(), s.naming_issues),
        ])
    }
}

impl TrackQuery {
    fn include_missing(&self) -> bool {
        false
    }
}
