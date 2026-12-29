//! Reads the local Kugou PC key database (`KGMusicV3.db`).
//!
//! The database is a SQLite file whose pages are AES-128-CBC encrypted with a per-page key/IV
//! derived from the page number and a fixed master key. KGG files only carry an `audio_hash`, so
//! the matching `EncryptionKey` (eKey) has to be looked up here. Everything happens in memory on
//! the user's machine; the decrypted database is never written to disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use md5::{Digest, Md5};
use rusqlite::Connection;

use super::crypto::aes128_cbc_decrypt_in_place;

const PAGE: usize = 0x400;
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";
const MASTER_KEY: [u8; 16] = [
    0x1D, 0x61, 0x31, 0x45, 0xB2, 0x47, 0xBF, 0x7F, 0x3D, 0x18, 0x96, 0x72, 0x14, 0x4F, 0xE4, 0xBF,
];
const MASTER_TRAILER: &[u8; 4] = b"sAlT";

/// Default location of the Kugou PC database on Windows (`%APPDATA%\KuGou8\KGMusicV3.db`).
pub fn default_db_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AMBER_KUGOU_DB") {
        let p = p.trim().trim_matches('"');
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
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

fn extract_key_mapping(buf: &[u8]) -> Result<HashMap<String, String>, String> {
    let mut conn = Connection::open_in_memory().map_err(|e| format!("无法创建内存数据库：{e}"))?;
    conn.deserialize_read_exact("main", &mut &buf[..], buf.len(), true)
        .map_err(|e| format!("无法加载酷狗数据库：{e}"))?;
    let mut stmt = conn
        .prepare("SELECT EncryptionKeyId, EncryptionKey FROM ShareFileItems WHERE EncryptionKey IS NOT NULL AND EncryptionKey != ''")
        .map_err(|e| format!("无法查询酷狗密钥表：{e}"))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| format!("无法读取酷狗密钥表：{e}"))?;
    let mut map = HashMap::new();
    for row in rows.flatten() {
        map.insert(row.0, row.1);
    }
    Ok(map)
}

type CacheMap = HashMap<PathBuf, (u64, HashMap<String, String>)>;

static CACHE: OnceLock<Mutex<CacheMap>> = OnceLock::new();

fn mtime_ms(path: &Path) -> u64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn load_mapping(path: &Path) -> Result<HashMap<String, String>, String> {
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
    let map = extract_key_mapping(&buf)?;
    guard.insert(path.to_path_buf(), (mtime, map.clone()));
    Ok(map)
}

/// Looks up the eKey for a KGG `audio_hash` in the given Kugou database.
pub fn lookup_ekey(db_path: &Path, audio_hash: &str) -> Result<Option<String>, String> {
    if !db_path.is_file() {
        return Err(format!("未找到酷狗密钥数据库：{}", db_path.display()));
    }
    let map = load_mapping(db_path)?;
    Ok(map.get(audio_hash).cloned().filter(|s| !s.is_empty()))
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
    fn plain_sqlite_passes_through() {
        let mut buf = vec![0u8; PAGE];
        buf[..16].copy_from_slice(SQLITE_HEADER);
        assert!(decrypt_database(&mut buf).is_ok());
    }
}
