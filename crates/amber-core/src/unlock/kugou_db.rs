//! Reads the local Kugou PC key database (`KGMusicV3.db`).
//!
//! The database is a SQLite file whose pages are AES-128-CBC encrypted with a per-page key/IV
//! derived from the page number and a fixed master key. KGG files only carry an `audio_hash`, so
//! the matching `EncryptionKey` (eKey) has to be looked up here. Everything happens in memory on
//! the user's machine; the decrypted database is never written to disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};

use md5::{Digest, Md5};
use rusqlite::Connection;

use super::crypto::aes128_cbc_decrypt_in_place;

const PAGE: usize = 0x400;
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";
const MASTER_KEY: [u8; 16] = [
    0x1D, 0x61, 0x31, 0x45, 0xB2, 0x47, 0xBF, 0x7F, 0x3D, 0x18, 0x96, 0x72, 0x14, 0x4F, 0xE4, 0xBF,
];
const MASTER_TRAILER: &[u8; 4] = b"sAlT";

/// User-chosen database path (picked in the unlock page and persisted in app settings). This is
/// what makes KGG decoding usable on systems without `%APPDATA%`, e.g. macOS.
static USER_DB_PATH: OnceLock<RwLock<Option<PathBuf>>> = OnceLock::new();

fn user_db_path() -> Option<PathBuf> {
    USER_DB_PATH
        .get_or_init(|| RwLock::new(None))
        .read()
        .ok()
        .and_then(|g| g.clone())
}

/// Sets (or clears) the user-chosen Kugou database path. Non-existent files are ignored.
pub fn set_user_db_path(path: Option<PathBuf>) {
    let clean = path.filter(|p| p.is_file());
    let lock = USER_DB_PATH.get_or_init(|| RwLock::new(None));
    if let Ok(mut g) = lock.write() {
        *g = clean;
    }
}

/// Effective location of the Kugou PC database.
///
/// Order: `AMBER_KUGOU_DB` env var → path chosen in the UI → Windows default
/// (`%APPDATA%\KuGou8\KGMusicV3.db`). Only existing files are returned.
pub fn default_db_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AMBER_KUGOU_DB") {
        let p = p.trim().trim_matches('"');
        if !p.is_empty() {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return Some(pb);
            }
        }
    }
    if let Some(p) = user_db_path() {
        return Some(p);
    }
    let appdata = std::env::var("APPDATA").ok()?;
    let p = PathBuf::from(appdata).join("KuGou8").join("KGMusicV3.db");
    p.is_file().then_some(p)
}

fn derive_iv_seed(seed: u32) -> u32 {
    let left = seed.wrapping_mul(0x9EF4);
    let right = (seed / 0xce26).wrapping_mul(0x7FFFFF07);
    let value = left.wrapping_sub(right);
    if value & 0x8000_0000 == 0 {
        value
    } else {
        value.wrapping_add(0x7FFF_FF07)
    }
}

fn derive_page_iv(page: u32) -> [u8; 16] {
    let mut p = page.wrapping_add(1);
    let mut iv = [0u8; 16];
    for i in (0..16).step_by(4) {
        p = derive_iv_seed(p);
        iv[i..i + 4].copy_from_slice(&p.to_le_bytes());
    }
    let digest = Md5::digest(iv);
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest);
    out
}

/// Quick validation for a user-picked database file, using the same rules as `decrypt_database`
/// (plain SQLite, or whole 1 KiB pages with a valid first page).
pub fn check_database_file(path: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("无法读取数据库文件：{e}"))?;
    if !meta.is_file() {
        return Err("所选路径不是文件".into());
    }
    let len = meta.len() as usize;
    if len == 0 {
        return Err("数据库文件为空".into());
    }
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("无法打开数据库文件：{e}"))?;
    let mut head = vec![0u8; len.min(PAGE)];
    f.read_exact(&mut head).map_err(|e| format!("读取数据库文件失败：{e}"))?;
    if head.len() >= 16 && &head[..16] == SQLITE_HEADER {
        return Ok(());
    }
    if len % PAGE != 0 || head.len() < PAGE || !validate_first_page_header(&head) {
        return Err("不是有效的酷狗数据库；请选择酷狗安装目录 KuGou8 下的 KGMusicV3.db".into());
    }
    Ok(())
}

fn derive_page_key(page: u32) -> [u8; 16] {
    let mut mk = [0u8; 24];
    mk[..16].copy_from_slice(&MASTER_KEY);
    mk[0x10..0x14].copy_from_slice(&page.to_le_bytes());
    mk[0x14..0x18].copy_from_slice(MASTER_TRAILER);
    let digest = Md5::digest(mk);
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest);
    out
}

fn validate_first_page_header(header: &[u8]) -> bool {
    let o10 = u32::from_le_bytes([header[0x10], header[0x11], header[0x12], header[0x13]]);
    let o14 = u32::from_le_bytes([header[0x14], header[0x15], header[0x16], header[0x17]]);
    let v6 = ((o10 & 0xff) << 8) | ((o10 & 0xff00) << 16);
    o14 == 0x2020_4000 && v6.wrapping_sub(0x200) <= 0xFE00 && ((v6.wrapping_sub(1)) & v6) == 0
}

/// Decrypts all pages of the Kugou database in place. A plain SQLite file is accepted as-is.
pub fn decrypt_database(buf: &mut [u8]) -> Result<(), String> {
    if buf.len() >= 16 && &buf[..16] == SQLITE_HEADER {
        return Ok(());
    }
    if buf.is_empty() || buf.len() % PAGE != 0 {
        return Err("酷狗数据库大小无效".into());
    }
    {
        let p1 = &mut buf[..PAGE];
        if !validate_first_page_header(p1) {
            return Err("酷狗数据库第 1 页校验失败（版本可能已更新）".into());
        }
        let mut expected = [0u8; 8];
        expected.copy_from_slice(&p1[0x10..0x18]);
        let moved: [u8; 8] = p1[0x08..0x10].try_into().unwrap();
        p1[0x10..0x18].copy_from_slice(&moved);
        let key = derive_page_key(1);
        let iv = derive_page_iv(1);
        aes128_cbc_decrypt_in_place(&mut p1[0x10..], &key, &iv)?;
        if p1[0x10..0x18] != expected {
            return Err("酷狗数据库第 1 页解密失败".into());
        }
        p1[..16].copy_from_slice(SQLITE_HEADER);
    }

    let total_pages = buf.len() / PAGE;
    if total_pages > 1 {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .clamp(1, 8);
        let pages_per_chunk = (total_pages - 1).div_ceil(workers).max(1);
        let rest = &mut buf[PAGE..];
        let results: Vec<Result<(), String>> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for (ci, chunk) in rest.chunks_mut(pages_per_chunk * PAGE).enumerate() {
                let start_page = 2 + ci * pages_per_chunk;
                handles.push(scope.spawn(move || -> Result<(), String> {
                    for (pi, page) in chunk.chunks_mut(PAGE).enumerate() {
                        let page_no = (start_page + pi) as u32;
                        let key = derive_page_key(page_no);
                        let iv = derive_page_iv(page_no);
                        aes128_cbc_decrypt_in_place(page, &key, &iv)?;
                    }
                    Ok(())
                }));
            }
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("酷狗数据库解密线程异常".into()))).collect()
        });
        for r in results {
            r?;
        }
    }
    Ok(())
}

/// Library metadata for a KGG track, collected from the local Kugou database.
///
/// KGG audio decrypts to a FLAC stream that only carries TITLE / ALBUM / ARTIST; the extra
/// KuGou tags (`EXTEND`, `KGHASH`, `TRACK`, `QUALITY`) are only present in the client's own
/// database, so we read them here to write the same tags into the decoded file.
#[derive(Debug, Clone, Default)]
pub struct KugouTrackMeta {
    pub mix_song_id: Option<i64>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_id: Option<i64>,
    pub artist_id: Option<i64>,
    pub track: Option<i64>,
    pub file_hash: Option<String>,
    pub quality: Option<String>,
    /// Hash/id of the encrypted resource (KGG `EncryptionKeyId`); used for `EXTEND.ehash`.
    pub encrypted_hash: Option<String>,
    /// Album cover URL template (`http://imge.kugou.com/stdmusic/{size}/...jpg`).
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct KugouKggEntry {
    pub ekey: String,
    pub meta: KugouTrackMeta,
}

fn clean_opt(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim_matches(char::from(0)).trim().to_string()).filter(|s| !s.is_empty())
}

fn merge_meta(dst: &mut KugouTrackMeta, src: &KugouTrackMeta, prefer_hash: bool) {
    if dst.title.is_none() {
        dst.title = src.title.clone();
    }
    if dst.artist.is_none() {
        dst.artist = src.artist.clone();
    }
    if dst.album.is_none() {
        dst.album = src.album.clone();
    }
    if dst.album_id.is_none() {
        dst.album_id = src.album_id;
    }
    if dst.artist_id.is_none() {
        dst.artist_id = src.artist_id;
    }
    if dst.track.filter(|n| *n > 0).is_none() {
        dst.track = src.track.filter(|n| *n > 0);
    }
    if prefer_hash && src.file_hash.is_some() {
        dst.file_hash = src.file_hash.clone();
    } else if dst.file_hash.is_none() {
        dst.file_hash = src.file_hash.clone();
    }
    if dst.quality.is_none() {
        dst.quality = src.quality.clone();
    }
    if dst.cover_url.is_none() {
        dst.cover_url = src.cover_url.clone();
    }
}

fn read_local_library(conn: &Connection, table: &str) -> HashMap<i64, KugouTrackMeta> {
    let mut out: HashMap<i64, KugouTrackMeta> = HashMap::new();
    let sql = format!(
        "SELECT MixSongID, SongName, Singer, SingerID, AlbumID, TrackOrder, MusicFileAlbum, \
                MusicFileHash, OriginHash, QualityName FROM \"{table}\" WHERE MixSongID IS NOT NULL"
    );
    let Ok(mut stmt) = conn.prepare(&sql) else { return out };
    let Ok(rows) = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<i64>>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?,
        ))
    }) else {
        return out;
    };
    for (id, title, artist, artist_id, album_id, track, album, file_hash, origin_hash, quality) in rows.flatten() {
        let Some(id) = id else { continue };
        out.insert(
            id,
            KugouTrackMeta {
                mix_song_id: Some(id),
                title: clean_opt(title),
                artist: clean_opt(artist),
                album: clean_opt(album),
                album_id,
                artist_id,
                track: track.filter(|n| *n > 0),
                file_hash: clean_opt(file_hash).or_else(|| clean_opt(origin_hash)),
                quality: clean_opt(quality),
                encrypted_hash: None,
                cover_url: None,
            },
        );
    }
    out
}

fn extract_kgg_entries(buf: &[u8]) -> Result<HashMap<String, KugouKggEntry>, String> {
    let mut conn = Connection::open_in_memory().map_err(|e| format!("无法创建内存数据库：{e}"))?;
    conn.deserialize_read_exact("main", &mut &buf[..], buf.len(), true)
        .map_err(|e| format!("无法加载酷狗数据库：{e}"))?;

    // 1) Encrypted entries in ShareFileItems: EncryptionKeyId (= KGG audio_hash) -> eKey + row data.
    let mut entries: HashMap<String, KugouKggEntry> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT EncryptionKeyId, EncryptionKey, MixSongId, Quality, OriginalHash \
                 FROM ShareFileItems WHERE EncryptionKey IS NOT NULL AND EncryptionKey != ''",
            )
            .map_err(|e| format!("无法查询酷狗密钥表：{e}"))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|e| format!("无法读取酷狗密钥表：{e}"))?;
        for (key_id, ekey, mix_id, quality, original_hash) in rows.flatten() {
            let (Some(key_id), Some(ekey)) = (clean_opt(key_id), clean_opt(ekey)) else { continue };
            let key = key_id.to_ascii_lowercase();
            let meta = KugouTrackMeta {
                mix_song_id: mix_id,
                file_hash: clean_opt(original_hash),
                quality: clean_opt(quality),
                encrypted_hash: Some(key.clone()),
                cover_url: None,
                ..Default::default()
            };
            entries.insert(key, KugouKggEntry { ekey, meta });
        }
    }

    // 2) Local music library rows (full metadata incl. TrackOrder, AlbumID, SingerID, file hash).
    let mut local = read_local_library(&conn, "LocalFile");
    // Play queue rows can carry TrackOrder for songs that are no longer in LocalFile.
    for (id, meta) in read_local_library(&conn, "PlayQueueAssistItem_0") {
        let entry = local.entry(id).or_default();
        merge_meta(entry, &meta, false);
    }

    // 3) Online metadata cache as a fallback for songs that are not in the local library.
    let mut online: HashMap<i64, KugouTrackMeta> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT MixSongID, SongName, AuthorName, AlbumName, AlbumID, Hash, AlbumCover \
         FROM CompletionSongInfos WHERE MixSongID IS NOT NULL",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, Option<i64>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        }) {
            for (id, title, artist, album, album_id, hash, cover) in rows.flatten() {
                let Some(id) = id else { continue };
                online.insert(
                    id,
                    KugouTrackMeta {
                        mix_song_id: Some(id),
                        title: clean_opt(title),
                        artist: clean_opt(artist),
                        album: clean_opt(album),
                        album_id,
                        artist_id: None,
                        track: None,
                        file_hash: clean_opt(hash),
                        quality: None,
                        encrypted_hash: None,
                        cover_url: clean_opt(cover),
                    },
                );
            }
        }
    }

    for entry in entries.values_mut() {
        let Some(id) = entry.meta.mix_song_id else { continue };
        if let Some(l) = local.get(&id) {
            merge_meta(&mut entry.meta, l, true);
        }
        if let Some(o) = online.get(&id) {
            merge_meta(&mut entry.meta, o, false);
        }
    }
    Ok(entries)
}

type CacheMap = HashMap<PathBuf, (u64, HashMap<String, KugouKggEntry>)>;

static CACHE: OnceLock<Mutex<CacheMap>> = OnceLock::new();

fn mtime_ms(path: &Path) -> u64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn load_entries(path: &Path) -> Result<HashMap<String, KugouKggEntry>, String> {
    let mtime = mtime_ms(path);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().map_err(|_| "酷狗密钥缓存锁异常".to_string())?;
    if let Some((cached_mtime, map)) = guard.get(path) {
        if *cached_mtime == mtime {
            return Ok(map.clone());
        }
    }
    let mut buf = std::fs::read(path).map_err(|e| format!("无法读取酷狗数据库 {}：{e}", path.display()))?;
    decrypt_database(&mut buf)?;
    let map = extract_kgg_entries(&buf)?;
    guard.insert(path.to_path_buf(), (mtime, map.clone()));
    Ok(map)
}

/// Looks up a KGG entry (eKey + library metadata) by its `audio_hash`.
pub fn lookup_kgg(db_path: &Path, audio_hash: &str) -> Result<Option<KugouKggEntry>, String> {
    if !db_path.is_file() {
        return Err(format!("未找到酷狗密钥数据库：{}", db_path.display()));
    }
    let map = load_entries(db_path)?;
    Ok(map.get(&audio_hash.to_ascii_lowercase()).cloned())
}

/// Looks up the eKey for a KGG `audio_hash` in the given Kugou database.
pub fn lookup_ekey(db_path: &Path, audio_hash: &str) -> Result<Option<String>, String> {
    Ok(lookup_kgg(db_path, audio_hash)?.map(|e| e.ekey).filter(|s| !s.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_key_iv_reference_vectors() {
        let k = derive_page_key(0);
        assert_eq!(
            k,
            [0x19, 0x62, 0xc0, 0x5f, 0xa2, 0xeb, 0xbe, 0x24, 0x28, 0xff, 0x52, 0x2b, 0x9e, 0x03, 0xea, 0xd4]
        );
        let iv = derive_page_iv(0);
        assert_eq!(
            iv,
            [0x05, 0x5a, 0x67, 0x35, 0x93, 0x89, 0x2d, 0xdf, 0x3a, 0xb3, 0xb3, 0xc6, 0x21, 0xc3, 0x48, 0x02]
        );
    }

    #[test]
    fn check_database_file_rejects_wrong_files() {
        let dir = std::env::temp_dir().join(format!("amber-kugou-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("notes.db");
        std::fs::write(&bad, b"hello").unwrap();
        assert!(check_database_file(&bad).is_err());
        let plain = dir.join("plain.db");
        let mut buf = vec![0u8; 64];
        buf[..16].copy_from_slice(SQLITE_HEADER);
        std::fs::write(&plain, &buf).unwrap();
        assert!(check_database_file(&plain).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_chosen_path_is_used_and_rejects_missing_files() {
        let dir = std::env::temp_dir().join(format!("amber-kugou-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("KGMusicV3.db");
        std::fs::write(&db, b"x").unwrap();

        set_user_db_path(Some(dir.join("missing.db")));
        assert_eq!(user_db_path(), None, "missing files must be ignored");
        set_user_db_path(Some(db.clone()));
        assert_eq!(user_db_path().as_deref(), Some(db.as_path()));
        assert_eq!(default_db_path().as_deref(), Some(db.as_path()));
        set_user_db_path(None);
        assert_eq!(user_db_path(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_sqlite_passes_through() {
        let mut buf = vec![0u8; PAGE];
        buf[..16].copy_from_slice(SQLITE_HEADER);
        assert!(decrypt_database(&mut buf).is_ok());
    }
}
