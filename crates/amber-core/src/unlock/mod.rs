//! Decodes locally downloaded encrypted audio (NetEase NCM, QQ Music QMC v1/v2, Kugou
//! KGM/KGMA/VPR/KGG, Kuwo KWM) into a plaintext cache under the app data directory.
//!
//! Design goals:
//! * 100% local: source files are opened read-only, nothing is uploaded, the decrypted database
//!   used for KGG keys is never written to disk.
//! * Streaming: files are decrypted chunk by chunk into a temporary file and atomically renamed,
//!   so large lossless tracks never have to be held in memory and cancelled/failed jobs leave no
//!   half-written cache entries behind.
//! * Honest failure: formats that need a key that is not present on this machine (new QQ Music
//!   `musicex` / `STag` containers, missing Kugou database entries) return a readable reason
//!   instead of producing a broken audio file.

pub mod artwork;
pub mod crypto;
pub mod kgm;
pub mod kugou_db;
pub mod kwm;
pub mod ncm;
pub mod qmc;
pub mod qqmusic;
pub mod tags;
pub mod tool;

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Streaming cipher applied to plaintext-offset-addressed audio bytes.
pub trait StreamCipher {
    fn decrypt(&mut self, buf: &mut [u8], offset: u64);
}

/// Where an encrypted track came from. `code` is persisted in `tracks.src_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ncm,
    Kgm,
    Vpr,
    Kwm,
    Kgg,
    Qmc1,
    Qmc2,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Ncm => "ncm",
            Kind::Kgm => "kgm",
            Kind::Vpr => "vpr",
            Kind::Kwm => "kwm",
            Kind::Kgg => "kgg",
            Kind::Qmc1 => "qmc1",
            Kind::Qmc2 => "qmc2",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Ncm => "NCM",
            Kind::Kgm => "KGM",
            Kind::Vpr => "VPR",
            Kind::Kwm => "KWM",
            Kind::Kgg => "KGG",
            Kind::Qmc1 | Kind::Qmc2 => "QMC",
        }
    }
}

/// Extensions that are treated as encrypted containers. Kept in one place so scanner, file
/// associations and the UI can share the same list.
pub const ENCRYPTED_EXTENSIONS: &[&str] = &[
    "ncm", "kgm", "kgma", "vpr", "kwm", "kgg", "qmc0", "qmc2", "qmc3", "qmc4", "qmc6", "qmc8",
    "qmcra", "qmcflac", "qmcogg", "qflac", "tkm", "bkc", "bkcmp3", "bkcm4a", "bkcflac", "bkcwav",
    "bkcape", "bkcogg", "bkcwma", "mmp4", "mflac", "mflac0", "mflac1", "mflac2", "mflac4",
    "mflaca", "mflach", "mflacl", "mflacm", "mgg", "mgg0", "mgg1", "mgg2", "mgg4", "mgga", "mggl",
    "666c6163", "6d7033", "6f6767", "6d3461", "776176",
];

pub fn is_encrypted_ext(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    ENCRYPTED_EXTENSIONS.contains(&lower.as_str())
}

/// Metadata carried by a container (currently NCM's JSON block + cover frame).
#[derive(Debug, Clone, Default)]
pub struct UnlockedMeta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Default)]
pub struct UnlockOptions {
    /// Overrides the Kugou PC database location used for KGG key lookup.
    pub kugou_db: Option<PathBuf>,
    /// Optional user-supplied QMC eKey for musicex/STag containers.
    pub ekey: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UnlockedAudio {
    pub path: PathBuf,
    pub ext: String,
    pub kind: Kind,
    pub meta: UnlockedMeta,
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Sniffs the container of decrypted audio bytes. Returns a lowercase extension like "flac".
pub fn sniff_audio_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 4 {
        return None;
    }
    if bytes.starts_with(b"fLaC") {
        return Some("flac");
    }
    if bytes.starts_with(b"OggS") {
        return Some("ogg");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some("wav");
    }
    if bytes.starts_with(b"ID3") {
        return Some("mp3");
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return Some("m4a");
    }
    if bytes.starts_with(b"MAC ") {
        return Some("ape");
    }
    if bytes.starts_with(b"wvpk") {
        return Some("wv");
    }
    if bytes.starts_with(b"DSD ") {
        return Some("dsf");
    }
    if bytes.starts_with(b"FORM") {
        return Some("aiff");
    }
    if bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0 {
        // ADTS AAC has layer bits 00; MPEG audio layers use 01/10/11.
        if (bytes[1] & 0x06) == 0 {
            return Some("aac");
        }
        return Some("mp3");
    }
    None
}

/// Detects the container by file magic, falling back to the extension for QMC files (which have
/// no fixed magic). Returns a *hint*: QMC v1 vs v2 is decided by the footer during decoding.
pub fn detect_kind(path: &Path) -> Option<Kind> {
    let mut f = File::open(path).ok()?;
    let mut head = [0u8; 0x18];
    let n = f.read(&mut head).ok()?;
    let h = &head[..n];
    if h.starts_with(b"CTENFDAM") {
        return Some(Kind::Ncm);
    }
    if h.len() >= 16 && (&h[0..16] == b"yeelion-kuwo-tme" || &h[0..16] == b"yeelion-kuwo\0\0\0\0") {
        return Some(Kind::Kwm);
    }
    if h.len() >= 0x18 && (&h[0..16] == kgm::KGM_MAGIC || &h[0..16] == kgm::VPR_MAGIC) {
        let version = u32::from_le_bytes([h[0x14], h[0x15], h[0x16], h[0x17]]);
        let is_vpr = &h[0..16] == kgm::VPR_MAGIC;
        return Some(if version == 5 {
            Kind::Kgg
        } else if is_vpr {
            Kind::Vpr
        } else {
            Kind::Kgm
        });
    }
    let ext = ext_of(path);
    if qmc::is_qmc_ext(&ext) {
        return Some(Kind::Qmc1);
    }
    None
}

/// True when the file should go through the unlock pipeline (by magic or by extension).
pub fn is_encrypted_path(path: &Path) -> bool {
    if detect_kind(path).is_some() {
        return true;
    }
    is_encrypted_ext(&ext_of(path))
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

const DECODED_EXTS: &[&str] = &["flac", "mp3", "ogg", "m4a", "wav", "aac", "ape", "wv", "dsf", "aiff"];

/// Stable cache key from source path, size, mtime and container kind.
pub fn cache_key(src: &Path, kind: Kind) -> String {
    let meta = fs::metadata(src).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let seed = format!("{}|{}|{}|{}|v5", src.to_string_lossy().to_lowercase(), size, mtime, kind.code());
    format!("{:016x}", fnv1a64(seed.as_bytes()))
}

fn find_cached(decoded_dir: &Path, key: &str) -> Option<(PathBuf, String)> {
    for ext in DECODED_EXTS {
        let p = decoded_dir.join(format!("{key}.{ext}"));
        if let Ok(m) = fs::metadata(&p) {
            if m.is_file() && m.len() > 128 {
                return Some((p, (*ext).to_string()));
            }
        }
    }
    None
}

fn decrypt_stream(
    src: &Path,
    audio_offset: u64,
    audio_len: Option<u64>,
    cipher: &mut dyn StreamCipher,
    tmp: &Path,
    label: &str,
) -> Result<String, String> {
    let mut reader = BufReader::with_capacity(1 << 20, File::open(src).map_err(|e| format!("无法打开文件：{e}"))?);
    reader.seek(SeekFrom::Start(audio_offset)).map_err(|e| format!("无法定位音频数据：{e}"))?;
    let mut writer = BufWriter::with_capacity(1 << 20, File::create(tmp).map_err(|e| format!("无法创建缓存文件：{e}"))?);
    let mut buf = vec![0u8; 256 * 1024];
    let mut remaining = audio_len.unwrap_or(u64::MAX);
    let mut offset = 0u64;
    let mut ext: Option<String> = None;
    loop {
        if remaining == 0 {
            break;
        }
        let want = (buf.len() as u64).min(remaining) as usize;
        let n = reader.read(&mut buf[..want]).map_err(|e| format!("读取源文件失败：{e}"))?;
        if n == 0 {
            break;
        }
        cipher.decrypt(&mut buf[..n], offset);
        if ext.is_none() {
            match sniff_audio_ext(&buf[..n.min(64)]) {
                Some(e) => ext = Some(e.to_string()),
                None => return Err(format!("{label} 解密后不是可识别的音频格式（密钥不匹配或文件损坏）")),
            }
        }
        writer.write_all(&buf[..n]).map_err(|e| format!("写入解码缓存失败：{e}"))?;
        offset += n as u64;
        remaining = remaining.saturating_sub(n as u64);
    }
    writer.flush().map_err(|e| format!("写入解码缓存失败：{e}"))?;
    drop(writer);
    if offset == 0 {
        return Err(format!("{label} 文件没有音频数据"));
    }
    Ok(ext.unwrap())
}

fn decrypt_new(
    src: &Path,
    tmp: &Path,
    opts: &UnlockOptions,
    data_dir: &Path,
) -> Result<(String, Kind, UnlockedMeta, artwork::EnrichHints), String> {
    let hint = detect_kind(src).ok_or_else(|| "不是受支持的加密音频格式".to_string())?;
    let ext = ext_of(src);
    match hint {
        Kind::Ncm => {
            let header = ncm::parse_header(src)?;
            let mut cipher = ncm::NcmCipher::new(&header.key_data)?;
            let format = decrypt_stream(src, header.audio_offset, None, &mut cipher, tmp, "NCM")?;
            let hints = artwork::EnrichHints {
                title: header.meta.title.clone(),
                artist: header.meta.artist.clone(),
                album: header.meta.album.clone(),
                cover: header.meta.cover.clone(),
                ..Default::default()
            };
            Ok((format, Kind::Ncm, header.meta, hints))
        }
        Kind::Kgm | Kind::Vpr | Kind::Kgg => {
            let plan = kgm::open(src, opts)?;
            let mut cipher = plan.cipher;
            let format = decrypt_stream(src, plan.audio_offset, None, cipher.as_mut(), tmp, plan.kind.label())?;
            let hints = match plan.tags {
                Some(tags) => artwork::EnrichHints {
                    title: tags.title.clone(),
                    artist: tags.artist.clone(),
                    album: tags.album.clone(),
                    kugou: Some(tags),
                    ..Default::default()
                },
                None => artwork::EnrichHints::default(),
            };
            Ok((format, plan.kind, UnlockedMeta::default(), hints))
        }
        Kind::Kwm => {
            let mut cipher = kwm::open(src)?;
            let format = decrypt_stream(src, kwm::AUDIO_OFFSET, None, &mut cipher, tmp, "KWM")?;
            Ok((format, Kind::Kwm, UnlockedMeta::default(), artwork::EnrichHints::default()))
        }
        Kind::Qmc1 | Kind::Qmc2 => {
            let plan = qmc::plan(src, &ext, opts.ekey.as_deref(), Some(data_dir))?;
            let mut cipher = plan.cipher;
            let format = decrypt_stream(src, plan.audio_offset, Some(plan.audio_len), &mut cipher, tmp, "QMC")?;
            let hints = artwork::EnrichHints {
                qq_mid: plan.musicex.as_ref().map(|m| m.media_mid.clone()).filter(|m| !m.is_empty()),
                ..Default::default()
            };
            Ok((format, plan.kind, UnlockedMeta::default(), hints))
        }
    }
}

/// Returns the cache file for an encrypted source if it has already been decoded.
pub fn peek_cached(data_dir: &Path, src: &Path) -> Option<(PathBuf, String)> {
    let hint = detect_kind(src)?;
    let key = cache_key(src, hint);
    find_cached(&decoded_dir(data_dir), &key)
}

/// `detect_kind` only tells QMC v1/v2 apart by content magic; for extensions that are always
/// QMC v2 (musicex `.mflac` / `.mgg` …) report the more precise kind everywhere, including when
/// the plaintext came from the cache (so `src_kind` stays stable across cache hits).
fn effective_kind(src: &Path, hint: Kind) -> Kind {
    if hint == Kind::Qmc1 && qmc::is_v2_only_ext(&ext_of(src)) {
        Kind::Qmc2
    } else {
        hint
    }
}

/// Returns the plaintext cache file for an encrypted source, decrypting on first use.
/// The cache lives under `<data_dir>/decoded/<key>.<ext>`.
pub fn ensure_cached(data_dir: &Path, src: &Path, opts: &UnlockOptions) -> Result<UnlockedAudio, String> {
    let hint = detect_kind(src).ok_or_else(|| "不是受支持的加密音频格式".to_string())?;
    let key = cache_key(src, hint);
    let decoded_dir = data_dir.join("decoded");
    fs::create_dir_all(&decoded_dir).map_err(|e| format!("无法创建解码缓存目录：{e}"))?;

    if let Some((path, ext)) = find_cached(&decoded_dir, &key) {
        let meta = if hint == Kind::Ncm {
            ncm::parse_header(src).map(|h| h.meta).unwrap_or_default()
        } else {
            UnlockedMeta::default()
        };
        return Ok(UnlockedAudio { path, ext, kind: effective_kind(src, hint), meta });
    }

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = decoded_dir.join(format!(".{key}.{}.{}.part", std::process::id(), seq));
    match decrypt_new(src, &tmp, opts, data_dir) {
        Ok((ext, kind, meta, hints)) => {
            // Tag writers (lofty) detect the format from the file extension, so give the
            // temporary file its real extension before enriching it.
            let staged = decoded_dir.join(format!(".{key}.{}.{}.{ext}", std::process::id(), seq));
            if let Err(e) = fs::rename(&tmp, &staged) {
                let _ = fs::remove_file(&tmp);
                return Err(format!("保存解码缓存失败：{e}"));
            }
            // Best-effort: add cover art / extra tags to the plaintext before caching it.
            if let Err(e) = artwork::enrich(&staged, &ext, kind, &hints) {
                let _ = e;
            }
            let dst = decoded_dir.join(format!("{key}.{ext}"));
            if let Err(e) = fs::rename(&staged, &dst) {
                // Another worker may have finished the same file first; reuse its result.
                if dst.is_file() {
                    let _ = fs::remove_file(&staged);
                } else {
                    let _ = fs::remove_file(&staged);
                    return Err(format!("保存解码缓存失败：{e}"));
                }
            }
            Ok(UnlockedAudio { path: dst, ext, kind, meta })
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockCacheInfo {
    pub files: u64,
    pub bytes: u64,
    pub dir: String,
    /// Whether a local Kugou PC database was found (needed to decode KGG).
    #[serde(default)]
    pub kugou_db: bool,
}

fn decoded_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("decoded")
}

pub fn cache_info(data_dir: &Path) -> UnlockCacheInfo {
    let dir = decoded_dir(data_dir);
    let mut files = 0u64;
    let mut bytes = 0u64;
    if let Ok(rd) = fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name.ends_with(".part") {
                continue;
            }
            if let Ok(m) = entry.metadata() {
                if m.is_file() {
                    files += 1;
                    bytes += m.len();
                }
            }
        }
    }
    UnlockCacheInfo {
        files,
        bytes,
        dir: dir.to_string_lossy().to_string(),
        kugou_db: kugou_db::default_db_path().is_some(),
    }
}

/// Removes all cached plaintext files (including leftover temp parts). Returns the removed count.
pub fn clear_cache(data_dir: &Path) -> Result<u64, String> {
    let dir = decoded_dir(data_dir);
    let Ok(rd) = fs::read_dir(&dir) else { return Ok(0) };
    let mut removed = 0u64;
    let mut first_err: Option<String> = None;
    for entry in rd.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_file() => match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(format!("无法删除 {}：{e}", path.display()));
                    }
                }
            },
            _ => {}
        }
    }
    match first_err {
        Some(e) if removed == 0 => Err(e),
        _ => Ok(removed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_common_containers() {
        assert_eq!(sniff_audio_ext(b"fLaC\0\0\0\0"), Some("flac"));
        assert_eq!(sniff_audio_ext(b"OggS\0\0\0\0"), Some("ogg"));
        assert_eq!(sniff_audio_ext(b"ID3\x04\0\0\0\0"), Some("mp3"));
        assert_eq!(sniff_audio_ext(b"\xff\xfb\x90\x00"), Some("mp3"));
        assert_eq!(sniff_audio_ext(b"\xff\xf1\x50\x80"), Some("aac"));
        assert_eq!(sniff_audio_ext(b"RIFF\0\0\0\0WAVEfmt "), Some("wav"));
        assert_eq!(sniff_audio_ext(b"\0\0\0\0ftypM4A "), Some("m4a"));
        assert_eq!(sniff_audio_ext(b"junkjunkjunk"), None);
    }

    #[test]
    fn encrypted_extension_list_is_case_insensitive() {
        assert!(is_encrypted_ext("NCM"));
        assert!(is_encrypted_ext("mflac"));
        assert!(is_encrypted_ext("kgma"));
        assert!(!is_encrypted_ext("flac"));
    }

    #[test]
    fn cache_round_trip_with_fake_source() {
        let dir = std::env::temp_dir().join(format!("amber-unlock-test-{}-{}", std::process::id(), TMP_SEQ.fetch_add(1, Ordering::Relaxed)));
        let data = dir.join("data");
        let src = dir.join("song.ncm");
        fs::create_dir_all(&dir).unwrap();
        // Minimal fake NCM: valid magic + enough header to fail cleanly.
        let mut fake = b"CTENFDAM".to_vec();
        fake.extend_from_slice(&[0u8; 64]);
        fs::write(&src, &fake).unwrap();
        assert!(detect_kind(&src) == Some(Kind::Ncm));
        let err = ensure_cached(&data, &src, &UnlockOptions::default()).unwrap_err();
        assert!(!err.is_empty());
        // No temp files may remain after a failed decrypt.
        let entries: Vec<_> = fs::read_dir(data.join("decoded")).map(|rd| rd.flatten().collect()).unwrap_or_default();
        assert!(entries.is_empty(), "failed decrypt left files: {entries:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Decrypts the real samples in `<workspace>/samples` when they are present. Ignored by
    /// default because the directory is intentionally not committed. `musicex` samples are
    /// decrypted automatically when this machine has a running, logged-in QQ Music client
    /// (or `AMBER_QQ_EKEY` is set).
    #[test]
    #[ignore = "需要本地 samples/ 加密样本"]
    fn decrypts_workspace_samples_if_present() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
        if !root.is_dir() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("amber-unlock-samples-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let data = tmp.join("data");
        let opts = UnlockOptions::default();
        for entry in fs::read_dir(&root).unwrap().flatten() {
            let p = entry.path();
            let ext = ext_of(&p);
            if !is_encrypted_ext(&ext) {
                continue;
            }
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let res = ensure_cached(&data, &p, &opts);
            match ext.as_str() {
                "ncm" => {
                    let a = res.unwrap_or_else(|e| panic!("{name}: {e}"));
                    assert_eq!(a.kind, Kind::Ncm);
                    assert_eq!(a.ext, "mp3");
                    assert!(a.meta.title.is_some());
                    assert!(a.meta.cover.is_some());
                    assert!(fs::metadata(&a.path).unwrap().len() > 1_000_000);
                }
                "kgma" | "kwm" => {
                    let a = res.unwrap_or_else(|e| panic!("{name}: {e}"));
                    assert_eq!(a.ext, "flac", "{name}");
                }
                "kgg" => {
                    if kugou_db::default_db_path().is_some() {
                        let a = res.unwrap_or_else(|e| panic!("{name}: {e}"));
                        assert_eq!(a.kind, Kind::Kgg);
                        assert_eq!(a.ext, "flac");
                    }
                }
                "mflac" | "mgg" => {
                    // musicex has no embedded key. With a running, logged-in QQ Music client on
                    // this machine the eKey is fetched automatically; otherwise the error must
                    // explain the musicex container and how to supply an eKey.
                    match res {
                        Ok(a) => {
                            assert_eq!(a.kind, Kind::Qmc2, "{name}");
                            // `.mflac` 解出 FLAC，`.mgg` 通常是 OGG，按真实流内容嗅探。
                            assert!(a.ext == "flac" || a.ext == "ogg", "{name}: ext={}", a.ext);
                            assert!(a.path.is_file());
                            assert!(fs::metadata(&a.path).unwrap().len() > 1_000_000);
                            assert!(a.meta.title.is_none());
                            // 命中缓存时仍须报告 QMC v2，保证 src_kind 稳定。
                            let again = ensure_cached(&data, &p, &opts).unwrap_or_else(|e| panic!("{name} cache: {e}"));
                            assert_eq!(again.kind, Kind::Qmc2, "{name} cache");
                            assert_eq!(again.path, a.path);
                        }
                        Err(err) => {
                            assert!(
                                err.contains("musicex") && err.contains("eKey"),
                                "{name}: {err}"
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}
