//! QQ Music helpers for `musicex` containers.
//!
//! Newer QQ Music downloads (Windows 22.x / macOS 19.57+) store the audio encrypted with QMC2
//! but keep only a small footer (song id, media mid, resource file name) — no eKey. The eKey is
//! issued per resource by QQ Music's `music.vkey.GetEVkey` endpoint to the logged-in client.
//!
//! To unlock those files locally (without uploading the audio anywhere) we:
//! 1. read the UIN from `%APPDATA%\Tencent\QQMusic\QQMusicServiceConfig.ini`,
//! 2. read the short-lived `authst` token that the running QQ Music client keeps in its own
//!    process memory (or in its local cookie files when present),
//! 3. call `GetEVkey` once per resource to obtain its eKey, and
//! 4. derive the QMC2 stream key from that eKey (see `qmc.rs`).
//!
//! The token and eKey are only kept in memory / the local cache file; they are never logged,
//! never sent anywhere except QQ Music's own API, and never written to the library database.
//!
//! Precedence: `AMBER_QQ_EKEY` env var → local eKey cache → automatic lookup.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::qmc::MusicExMeta;

const API_URL: &str = "https://u.y.qq.com/cgi-bin/musicu.fcg";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Safari/537.36";
const CACHE_FILE: &str = "unlock_ekeys.json";
/// Fallback validity when the API omits `expiration` (the usual value is ~22 hours).
const DEFAULT_TTL_SECS: i64 = 20 * 3600;
const MAX_TOKEN_LEN: usize = 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QqMusicStatus {
    pub supported: bool,
    pub config_found: bool,
    pub process_running: bool,
    /// A non-zero UIN was found in the local QQ Music client config.
    pub account_found: bool,
    /// QQ Music's local cookie files contain a token (often false on Windows 22.x, where the
    /// token lives in process memory only).
    pub cookie_token: bool,
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn qqmusic_dir() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("AMBER_QQMUSIC_DIR") {
        if !v.trim().is_empty() {
            return Some(PathBuf::from(v.trim()));
        }
    }
    let appdata = std::env::var("APPDATA").ok()?;
    Some(PathBuf::from(appdata).join("Tencent").join("QQMusic"))
}

fn config_ini_path() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("AMBER_QQMUSIC_INI") {
        if !v.trim().is_empty() {
            return Some(PathBuf::from(v.trim()));
        }
    }
    Some(qqmusic_dir()?.join("QQMusicServiceConfig.ini"))
}

/// Parses `Uin=...` out of QQMusicServiceConfig.ini content.
pub fn parse_uin_from_ini(text: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        for prefix in ["Uin=", "uin=", "UIN="] {
            if let Some(rest) = t.strip_prefix(prefix) {
                let v = rest.trim().trim_matches('"');
                if !v.is_empty() && v != "0" && v.chars().all(|c| c.is_ascii_digit()) {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

fn read_uin() -> Result<String, String> {
    let path = config_ini_path().ok_or_else(|| "未找到当前用户的 AppData 目录".to_string())?;
    let text = fs::read_to_string(&path).map_err(|_| {
        "未找到 QQ 音乐客户端配置（请先安装并登录 QQ 音乐桌面版）".to_string()
    })?;
    parse_uin_from_ini(&text).ok_or_else(|| "QQ 音乐客户端尚未登录（配置中没有账号）".to_string())
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_')
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Extracts the first `"authst" : "..."` token from a byte buffer (either plain ASCII or UTF-16LE).
/// Shared by cookie-file parsing and process-memory scanning.
pub fn extract_authst_from_bytes(data: &[u8]) -> Option<String> {
    if let Some(v) = extract_ascii(data) {
        return Some(v);
    }
    extract_utf16(data)
}

fn extract_ascii(data: &[u8]) -> Option<String> {
    let marker = b"\"authst\"";
    let mut from = 0usize;
    while let Some(rel) = find_bytes(&data[from..], marker) {
        let at = from + rel;
        from = at + marker.len();
        let mut j = from;
        let skip_ws = |j: &mut usize| {
            while *j < data.len() && matches!(data[*j], b' ' | b'\t' | b'\r' | b'\n') {
                *j += 1;
            }
        };
        skip_ws(&mut j);
        if j >= data.len() || data[j] != b':' {
            continue;
        }
        j += 1;
        skip_ws(&mut j);
        if j >= data.len() || data[j] != b'"' {
            continue;
        }
        j += 1;
        let start = j;
        while j < data.len() && is_token_byte(data[j]) {
            j += 1;
        }
        if j < data.len() && data[j] == b'"' && j - start >= 40 && j - start <= MAX_TOKEN_LEN {
            return Some(String::from_utf8_lossy(&data[start..j]).to_string());
        }
    }
    None
}

fn extract_utf16(data: &[u8]) -> Option<String> {
    // "\"authst\"" in UTF-16LE
    let marker: Vec<u8> = "\"authst\"".bytes().flat_map(|b| [b, 0]).collect();
    let mut from = 0usize;
    while let Some(rel) = find_bytes(&data[from..], &marker) {
        let at = from + rel;
        from = at + marker.len();
        let mut j = from;
        let is_ws = |j: usize| j + 1 < data.len() && data[j + 1] == 0 && matches!(data[j], b' ' | b'\t' | b'\r' | b'\n');
        let skip_ws = |j: &mut usize| while is_ws(*j) { *j += 2; };
        skip_ws(&mut j);
        if j + 1 >= data.len() || data[j] != b':' || data[j + 1] != 0 {
            continue;
        }
        j += 2;
        skip_ws(&mut j);
        if j + 1 >= data.len() || data[j] != b'"' || data[j + 1] != 0 {
            continue;
        }
        j += 2;
        let start = j;
        let mut out = String::new();
        while j + 1 < data.len() && data[j + 1] == 0 && is_token_byte(data[j]) {
            out.push(data[j] as char);
            j += 2;
        }
        if j + 1 < data.len() && data[j] == b'"' && data[j + 1] == 0 && out.len() >= 40 && out.len() <= MAX_TOKEN_LEN {
            return Some(out);
        }
        let _ = start;
    }
    None
}

#[derive(Clone)]
struct Credentials {
    uin: String,
    authst: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the token.
        f.debug_struct("Credentials").field("uin", &"<redacted>").field("authst", &"<redacted>").finish()
    }
}

fn cookie_authst() -> Option<String> {
    let dir = qqmusic_dir()?;
    for name in ["SetCookie.dat", "_SetCookie.dat"] {
        if let Ok(bytes) = fs::read(dir.join(name)) {
            if let Some(t) = extract_authst_from_bytes(&bytes) {
                return Some(t);
            }
        }
    }
    None
}

/// Collects `authst` candidates from QQ Music's own process memory (Windows only).
#[cfg(windows)]
fn process_authst() -> Option<String> {
    use win::*;
    let pids = find_qqmusic_pids();
    if pids.is_empty() {
        return None;
    }
    for (pid, _name) in pids {
        if let Some(t) = scan_process(pid) {
            return Some(t);
        }
    }
    None
}

#[cfg(not(windows))]
fn process_authst() -> Option<String> {
    None
}

#[cfg(windows)]
fn qqmusic_running() -> bool {
    win::find_qqmusic_pids().iter().any(|(_, n)| n.eq_ignore_ascii_case("QQMusic.exe"))
}

#[cfg(not(windows))]
fn qqmusic_running() -> bool {
    false
}

fn credentials() -> Result<Credentials, String> {
    let uin = read_uin()?;
    let authst = cookie_authst()
        .or_else(process_authst)
        .ok_or_else(|| {
            if cfg!(windows) {
                "未能读取 QQ 音乐登录态。请先启动并登录 QQ 音乐桌面版（Windows 上需要客户端保持运行，且与琥珀使用同一权限级别启动），然后重试".to_string()
            } else {
                "自动读取 QQ 音乐登录态仅支持 Windows；请手动填写 eKey".to_string()
            }
        })?;
    Ok(Credentials { uin, authst })
}

/// Parses a `GetEVkey` JSON response. Returns `(ekey, expiration_seconds)`.
pub fn parse_ekey_response(v: &serde_json::Value) -> Result<(String, i64), String> {
    if let Some(code) = v.get("code").and_then(|c| c.as_i64()) {
        if code != 0 {
            return Err(format!("QQ 音乐接口返回错误（code={code}）"));
        }
    }
    let req1 = v.get("req_1").ok_or_else(|| "QQ 音乐接口响应缺少 req_1".to_string())?;
    let req_code = req1.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
    if req_code != 0 {
        return Err(format!("QQ 音乐接口拒绝了请求（code={req_code}）"));
    }
    let data = req1.get("data").ok_or_else(|| "QQ 音乐接口响应缺少 data".to_string())?;
    let info = data
        .get("midurlinfo")
        .and_then(|m| m.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "QQ 音乐接口响应中没有该文件的 eKey".to_string())?;
    let result = info.get("result").and_then(|r| r.as_i64()).unwrap_or(-1);
    if result != 0 {
        return Err(match result {
            104003 => "该歌曲需要 QQ 音乐 VIP 或当前地区不可用（104003）".to_string(),
            104005 => "QQ 音乐登录可能已过期，或该歌曲需要 VIP（104005）；请重新登录客户端后重试".to_string(),
            101404 => "QQ 音乐接口拒绝了请求（101404），请确认客户端已登录且该歌曲仍可播放".to_string(),
            other => format!("QQ 音乐未返回 eKey（result={other}，可能需要 VIP 或登录已过期）"),
        });
    }
    let ekey = info.get("ekey").and_then(|e| e.as_str()).unwrap_or("").trim().to_string();
    if ekey.is_empty() {
        return Err("QQ 音乐未返回 eKey（可能需要 VIP 或登录已过期）".to_string());
    }
    let expiration = data
        .get("expiration")
        .and_then(|e| e.as_i64())
        .filter(|e| *e > 0 && *e <= 7 * 24 * 3600)
        .unwrap_or(DEFAULT_TTL_SECS);
    Ok((ekey, expiration))
}

/// Calls QQ Music's `GetEVkey` API for a `musicex` resource. Requires a running, logged-in
/// QQ Music client on this machine.
fn fetch_ekey(meta: &MusicExMeta) -> Result<(String, i64), String> {
    if meta.media_file.trim().is_empty() || meta.media_mid.trim().is_empty() {
        return Err("musicex 尾包缺少媒体信息".to_string());
    }
    let creds = credentials()?;
    let body = serde_json::json!({
        "comm": {
            "authst": creds.authst,
            "ct": "19",
            "cv": "1859",
            "uin": creds.uin,
            "tmeLoginType": "3",
        },
        "req_1": {
            "module": "music.vkey.GetEVkey",
            "method": "CgiGetEVkey",
            "param": {
                "filename": [meta.media_file],
                "guid": "10000",
                "songmid": [meta.media_mid],
                "songtype": [1],
                "uin": creds.uin,
                "loginflag": 1,
                "platform": "27",
                "ctx": 1,
            }
        }
    });
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("无法初始化网络请求：{e}"))?;
    let resp = client
        .post(API_URL)
        .header("User-Agent", UA)
        .header("Referer", "https://y.qq.com/")
        .json(&body)
        .send()
        .map_err(|e| format!("无法连接 QQ 音乐服务：{}", e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("QQ 音乐服务返回 HTTP {}", status.as_u16()));
    }
    let json: serde_json::Value = resp.json().map_err(|_| "QQ 音乐服务响应无法解析".to_string())?;
    parse_ekey_response(&json)
}

// ---------------------------------------------------------------------------- eKey cache

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct EkeyCacheFile {
    #[serde(default)]
    keys: std::collections::HashMap<String, EkeyEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EkeyEntry {
    ekey: String,
    #[serde(default)]
    expires_at: i64,
}

fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join(CACHE_FILE)
}

fn read_cached_ekey(data_dir: &Path, media_file: &str) -> Option<String> {
    let raw = fs::read_to_string(cache_path(data_dir)).ok()?;
    let cache: EkeyCacheFile = serde_json::from_str(&raw).ok()?;
    let e = cache.keys.get(media_file)?;
    if e.expires_at > now_secs() && !e.ekey.is_empty() {
        Some(e.ekey.clone())
    } else {
        None
    }
}

fn write_cached_ekey(data_dir: &Path, media_file: &str, ekey: &str, ttl_secs: i64) {
    let _ = fs::create_dir_all(data_dir);
    let mut cache: EkeyCacheFile = fs::read_to_string(cache_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let now = now_secs();
    cache.keys.retain(|_, v| v.expires_at > now);
    if cache.keys.len() >= 300 {
        // Drop the entry expiring soonest to keep the file small.
        if let Some(k) = cache.keys.iter().min_by_key(|(_, v)| v.expires_at).map(|(k, _)| k.clone()) {
            cache.keys.remove(&k);
        }
    }
    cache.keys.insert(
        media_file.to_string(),
        EkeyEntry { ekey: ekey.to_string(), expires_at: now + ttl_secs },
    );
    if let Ok(json) = serde_json::to_string(&cache) {
        let tmp = data_dir.join(format!(".{CACHE_FILE}.{}.tmp", std::process::id()));
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, cache_path(data_dir));
        }
    }
}

/// Resolves the eKey for a `musicex` resource.
///
/// Order: `AMBER_QQ_EKEY` env var → cached key in `data_dir` → automatic lookup through the
/// local QQ Music client. Only the last step needs the client to be running and logged in.
pub fn musicex_ekey(data_dir: Option<&Path>, meta: &MusicExMeta) -> Result<String, String> {
    if let Ok(v) = std::env::var("AMBER_QQ_EKEY") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return Ok(v);
        }
    }
    if let Some(dir) = data_dir {
        if let Some(k) = read_cached_ekey(dir, &meta.media_file) {
            return Ok(k);
        }
    }
    let (ekey, ttl) = fetch_ekey(meta)?;
    if let Some(dir) = data_dir {
        write_cached_ekey(dir, &meta.media_file, &ekey, ttl);
    }
    Ok(ekey)
}

/// Lightweight status for the UI: never reads or returns tokens.
pub fn status() -> QqMusicStatus {
    let ini = config_ini_path().filter(|p| p.is_file());
    let account_found = ini
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| parse_uin_from_ini(&t))
        .is_some();
    let cookie_token = cookie_authst().is_some();
    QqMusicStatus {
        supported: cfg!(windows),
        config_found: ini.is_some(),
        process_running: qqmusic_running(),
        account_found,
        cookie_token,
    }
}

// ---------------------------------------------------------------------------- Windows APIs

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    const PROCESS_VM_READ: u32 = 0x0010;
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_PRIVATE: u32 = 0x0002_0000;
    const MEM_IMAGE: u32 = 0x0100_0000;
    const PAGE_GUARD: u32 = 0x100;
    const PAGE_NOACCESS: u32 = 0x01;
    const PAGE_READABLE: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;
    const CHUNK: usize = 1024 * 1024;
    const OVERLAP: usize = 512;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: *const c_void,
        allocation_base: *const c_void,
        allocation_protect: u32,
        /// Windows 10 1803+ adds PartitionId between AllocationProtect and RegionSize.
        partition_id: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        region_type: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn VirtualQueryEx(
            process: Handle,
            address: *const c_void,
            buffer: *mut MemoryBasicInformation,
            length: usize,
        ) -> usize;
        fn ReadProcessMemory(
            process: Handle,
            base: *const c_void,
            buffer: *mut c_void,
            size: usize,
            read: *mut usize,
        ) -> i32;
    }

    fn handle_ok(h: Handle) -> bool {
        !h.is_null() && h as isize != -1
    }

    /// Lists PIDs of QQ Music client processes, with `QQMusic.exe` first.
    pub fn find_qqmusic_pids() -> Vec<(u32, String)> {
        let mut primary = Vec::new();
        let mut secondary = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if !handle_ok(snap) {
                return primary;
            }
            let mut entry = ProcessEntry32W {
                dw_size: std::mem::size_of::<ProcessEntry32W>() as u32,
                cnt_usage: 0,
                th32_process_id: 0,
                th32_default_heap_id: 0,
                th32_module_id: 0,
                cnt_threads: 0,
                th32_parent_process_id: 0,
                pc_pri_class_base: 0,
                dw_flags: 0,
                sz_exe_file: [0; 260],
            };
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let end = entry.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(260);
                    let name = String::from_utf16_lossy(&entry.sz_exe_file[..end]);
                    if name.eq_ignore_ascii_case("QQMusic.exe") {
                        primary.push((entry.th32_process_id, name));
                    } else if name.eq_ignore_ascii_case("qmbrowser.exe") {
                        secondary.push((entry.th32_process_id, name));
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        primary.extend(secondary);
        primary
    }

    pub fn scan_process(pid: u32) -> Option<String> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
            if !handle_ok(h) {
                return None;
            }
            let found = scan_handle(h);
            CloseHandle(h);
            found
        }
    }

    unsafe fn scan_handle(h: Handle) -> Option<String> {
        let mut addr: usize = 0;
        for _ in 0..2_000_000 {
            let mut mbi: MemoryBasicInformation = std::mem::zeroed();
            let got = VirtualQueryEx(
                h,
                addr as *const c_void,
                &mut mbi,
                std::mem::size_of::<MemoryBasicInformation>(),
            );
            if got == 0 {
                break;
            }
            let region_size = mbi.region_size;
            if region_size == 0 {
                break;
            }
            let readable = mbi.state == MEM_COMMIT
                && (mbi.protect & PAGE_GUARD) == 0
                && (mbi.protect & PAGE_NOACCESS) == 0
                && (mbi.protect & PAGE_READABLE) != 0
                && (mbi.region_type == MEM_PRIVATE || mbi.region_type == MEM_IMAGE)
                && region_size < (1usize << 32);
            if readable {
                let mut buf = vec![0u8; CHUNK];
                let mut off = 0usize;
                while off < region_size {
                    let want = CHUNK.min(region_size - off);
                    let mut read = 0usize;
                    let base = (mbi.base_address as usize + off) as *const c_void;
                    let ok = ReadProcessMemory(h, base, buf.as_mut_ptr() as *mut c_void, want, &mut read);
                    if ok != 0 && read > 0 {
                        if let Some(t) = super::extract_authst_from_bytes(&buf[..read]) {
                            return Some(t);
                        }
                    }
                    if off + want >= region_size {
                        break;
                    }
                    // Overlap so a token straddling two chunks is still found.
                    off += want.saturating_sub(OVERLAP).max(1);
                }
            }
            let next = addr.wrapping_add(region_size);
            if next <= addr {
                break;
            }
            addr = next;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_uin_from_ini() {
        assert_eq!(parse_uin_from_ini("[Account]\nUin=123456\n").as_deref(), Some("123456"));
        assert_eq!(parse_uin_from_ini("uin = 55").as_deref(), None);
        assert_eq!(parse_uin_from_ini("Uin=0\n").as_deref(), None);
    }

    #[test]
    fn extracts_authst_ascii_and_utf16() {
        let token = "A".repeat(64);
        let mut ascii = b"xxx \"authst\" : \"".to_vec();
        ascii.extend_from_slice(token.as_bytes());
        ascii.extend_from_slice(b"\" yyy");
        assert_eq!(extract_authst_from_bytes(&ascii).as_deref(), Some(token.as_str()));

        let mut compact = b"\"authst\":\"".to_vec();
        compact.extend_from_slice(token.as_bytes());
        compact.push(b'"');
        assert_eq!(extract_authst_from_bytes(&compact).as_deref(), Some(token.as_str()));

        let u16_text: Vec<u8> = format!("\"authst\" : \"{token}\"")
            .bytes()
            .flat_map(|b| [b, 0])
            .collect();
        assert_eq!(extract_authst_from_bytes(&u16_text).as_deref(), Some(token.as_str()));

        // Too short / unrelated data is ignored.
        assert_eq!(extract_authst_from_bytes(b"\"authst\":\"short\""), None);
        assert_eq!(extract_authst_from_bytes(b"nothing here"), None);
    }

    #[test]
    fn parses_api_success_and_errors() {
        let ok = serde_json::json!({
            "code": 0,
            "req_1": { "code": 0, "data": {
                "expiration": 80400,
                "midurlinfo": [{ "result": 0, "ekey": "RUxLRVk=" }]
            }}
        });
        let (ek, ttl) = parse_ekey_response(&ok).unwrap();
        assert_eq!(ek, "RUxLRVk=");
        assert_eq!(ttl, 80400);

        let vip = serde_json::json!({
            "code": 0,
            "req_1": { "code": 0, "data": { "midurlinfo": [{ "result": 104005, "ekey": "" }] } }
        });
        let err = parse_ekey_response(&vip).unwrap_err();
        assert!(err.contains("104005") && err.contains("VIP"), "{err}");

        let empty = serde_json::json!({
            "code": 0,
            "req_1": { "code": 0, "data": { "midurlinfo": [{ "result": 0, "ekey": "" }] } }
        });
        assert!(parse_ekey_response(&empty).is_err());
    }

    #[test]
    fn ekey_cache_round_trip() {
        let dir = std::env::temp_dir().join(format!("amber-ekey-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(read_cached_ekey(&dir, "F0M000ABC.mflac").is_none());
        write_cached_ekey(&dir, "F0M000ABC.mflac", "RUxLRVk=", 3600);
        assert_eq!(read_cached_ekey(&dir, "F0M000ABC.mflac").as_deref(), Some("RUxLRVk="));
        // Expired entries are ignored.
        write_cached_ekey(&dir, "F0M000ABC.mflac", "OLD", -10);
        assert_eq!(read_cached_ekey(&dir, "F0M000ABC.mflac").as_deref(), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
