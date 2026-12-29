//! QQ Music QMC decoders.
//!
//! * QMC v1 (`.qmc0/.qmc2/.qmc3/.qmcflac/.qmcogg/.tkm/.bkc*`): a fixed 256-byte key stream
//!   addressed by `(offset % 0x7FFF)` squared.
//! * QMC v2 (`.mflac/.mgg/...`): an eKey embedded in a QTag/V1 footer (or supplied by the user),
//!   base64-decoded, optionally double-encrypted with Tencent TEA (`QQMusic EncV2,Key:`), then
//!   turned into a key whose length selects a map cipher (<= 300 bytes) or a segmented RC4
//!   variant (> 300 bytes).
//! * musicex (QQ Music >= 19.57 / 22.x) stores no key in the file; its eKey is fetched from the
//!   local QQ Music login (`qqmusic.rs`) or supplied manually.
//! * STag headers (newer QMC2 variant) carry their eKey in the header; STag tails are reported
//!   with an explicit reason.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use base64::Engine;

use super::{sniff_audio_ext, Kind, StreamCipher};

const STATIC_BOX: [u8; 256] = [
    0x77, 0x48, 0x32, 0x73, 0xDE, 0xF2, 0xC0, 0xC8, 0x95, 0xEC, 0x30, 0xB2, 0x51, 0xC3, 0xE1, 0xA0,
    0x9E, 0xE6, 0x9D, 0xCF, 0xFA, 0x7F, 0x14, 0xD1, 0xCE, 0xB8, 0xDC, 0xC3, 0x4A, 0x67, 0x93, 0xD6,
    0x28, 0xC2, 0x91, 0x70, 0xCA, 0x8D, 0xA2, 0xA4, 0xF0, 0x08, 0x61, 0x90, 0x7E, 0x6F, 0xA2, 0xE0,
    0xEB, 0xAE, 0x3E, 0xB6, 0x67, 0xC7, 0x92, 0xF4, 0x91, 0xB5, 0xF6, 0x6C, 0x5E, 0x84, 0x40, 0xF7,
    0xF3, 0x1B, 0x02, 0x7F, 0xD5, 0xAB, 0x41, 0x89, 0x28, 0xF4, 0x25, 0xCC, 0x52, 0x11, 0xAD, 0x43,
    0x68, 0xA6, 0x41, 0x8B, 0x84, 0xB5, 0xFF, 0x2C, 0x92, 0x4A, 0x26, 0xD8, 0x47, 0x6A, 0x7C, 0x95,
    0x61, 0xCC, 0xE6, 0xCB, 0xBB, 0x3F, 0x47, 0x58, 0x89, 0x75, 0xC3, 0x75, 0xA1, 0xD9, 0xAF, 0xCC,
    0x08, 0x73, 0x17, 0xDC, 0xAA, 0x9A, 0xA2, 0x16, 0x41, 0xD8, 0xA2, 0x06, 0xC6, 0x8B, 0xFC, 0x66,
    0x34, 0x9F, 0xCF, 0x18, 0x23, 0xA0, 0x0A, 0x74, 0xE7, 0x2B, 0x27, 0x70, 0x92, 0xE9, 0xAF, 0x37,
    0xE6, 0x8C, 0xA7, 0xBC, 0x62, 0x65, 0x9C, 0xC2, 0x08, 0xC9, 0x88, 0xB3, 0xF3, 0x43, 0xAC, 0x74,
    0x2C, 0x0F, 0xD4, 0xAF, 0xA1, 0xC3, 0x01, 0x64, 0x95, 0x4E, 0x48, 0x9F, 0xF4, 0x35, 0x78, 0x95,
    0x7A, 0x39, 0xD6, 0x6A, 0xA0, 0x6D, 0x40, 0xE8, 0x4F, 0xA8, 0xEF, 0x11, 0x1D, 0xF3, 0x1B, 0x3F,
    0x3F, 0x07, 0xDD, 0x6F, 0x5B, 0x19, 0x30, 0x19, 0xFB, 0xEF, 0x0E, 0x37, 0xF0, 0x0E, 0xCD, 0x16,
    0x49, 0xFE, 0x53, 0x47, 0x13, 0x1A, 0xBD, 0xA4, 0xF1, 0x40, 0x19, 0x60, 0x0E, 0xED, 0x68, 0x09,
    0x06, 0x5F, 0x4D, 0xCF, 0x3D, 0x1A, 0xFE, 0x20, 0x77, 0xE4, 0xD9, 0xDA, 0xF9, 0xA4, 0x2B, 0x76,
    0x1C, 0x71, 0xDB, 0x00, 0xBC, 0xFD, 0x0C, 0x6C, 0xA5, 0x47, 0xF7, 0xF6, 0x00, 0x79, 0x4A, 0x11,
];

const TEA_DELTA: u32 = 0x9E37_79B9;
const RC4_SEGMENT_SIZE: usize = 5120;
const RC4_FIRST_SEGMENT_SIZE: usize = 128;

/// Extensions that can carry QMC encryption (including the hex-named Weiyun variants).
pub const QMC_EXTENSIONS: &[&str] = &[
    "qmc0", "qmc2", "qmc3", "qmc4", "qmc6", "qmc8", "qmcra", "qmcflac", "qmcogg", "qflac", "tkm",
    "bkc", "bkcmp3", "bkcm4a", "bkcflac", "bkcwav", "bkcape", "bkcogg", "bkcwma", "mmp4", "mflac",
    "mflac0", "mflac1", "mflac2", "mflac4", "mflaca", "mflach", "mflacl", "mflacm", "mgg", "mgg0",
    "mgg1", "mgg2", "mgg4", "mgga", "mggl", "666c6163", "6d7033", "6f6767", "6d3461", "776176",
];

/// Extensions that are always QMC v2 (no valid QMC v1 static interpretation).
const QMC_V2_ONLY_EXTENSIONS: &[&str] = &["mflac", "mflac0", "mflac1", "mflac2", "mflac4", "mflaca", "mflach", "mflacl", "mflacm", "mgg", "mgg0", "mgg1", "mgg2", "mgg4", "mgga", "mggl", "mmp4"];

pub fn is_qmc_ext(ext: &str) -> bool {
    QMC_EXTENSIONS.contains(&ext)
}

/// Extensions that only ever appear with QMC v2 (no QMC v1 static interpretation).
pub fn is_v2_only_ext(ext: &str) -> bool {
    QMC_V2_ONLY_EXTENSIONS.contains(&ext)
}

// ---------------------------------------------------------------------------- ciphers

pub struct MapCipher {
    key: Vec<u8>,
}

impl MapCipher {
    pub fn new(key: Vec<u8>) -> Result<Self, String> {
        if key.is_empty() {
            return Err("QMC 密钥为空".into());
        }
        Ok(Self { key })
    }

    fn get_mask(&self, offset: u64) -> u8 {
        let mut off = offset;
        if off > 0x7FFF {
            off %= 0x7FFF;
        }
        let size = self.key.len() as u64;
        let idx = ((off.wrapping_mul(off).wrapping_add(71214)) % size) as usize;
        let v = self.key[idx];
        let bits = (idx & 7) as u32;
        let rotate = (bits + 4) % 8;
        let left = v.wrapping_shl(rotate);
        let right = v.wrapping_shr(rotate);
        left | right
    }

    fn decrypt(&mut self, buf: &mut [u8], offset: u64) {
        for (i, b) in buf.iter_mut().enumerate() {
            *b ^= self.get_mask(offset.wrapping_add(i as u64));
        }
    }
}

pub struct Rc4Cipher {
    key: Vec<u8>,
    base_box: Vec<u8>,
    hash: u32,
}

impl Rc4Cipher {
    pub fn new(key: Vec<u8>) -> Result<Self, String> {
        let n = key.len();
        if n == 0 {
            return Err("QMC 密钥为空".into());
        }
        let mut base_box: Vec<u8> = (0..n).map(|i| (i & 0xff) as u8).collect();
        // For keys longer than 256 bytes (KGG / API keys can be 512 bytes) the S-box index is
        // modulo n but values are still bytes; mirror the reference implementation's byte cast.
        let mut j: usize = 0;
        for i in 0..n {
            j = (j + base_box[i] as usize + key[i % n] as usize) % n;
            base_box.swap(i, j);
        }
        let mut hash: u32 = 1;
        for &v in &key {
            if v == 0 {
                continue;
            }
            let next = hash.wrapping_mul(v as u32);
            if next == 0 || next <= hash {
                break;
            }
            hash = next;
        }
        Ok(Self { key, base_box, hash })
    }

    fn segment_skip(&self, id: u64) -> usize {
        let n = self.key.len();
        let seed = self.key[(id as usize) % n] as u64;
        if seed == 0 {
            return 0;
        }
        let idx = ((self.hash as f64) / (((id + 1).saturating_mul(seed)) as f64) * 100.0) as u64;
        (idx % n as u64) as usize
    }

    fn decrypt_first(&self, buf: &mut [u8], offset: u64) {
        for (i, b) in buf.iter_mut().enumerate() {
            let id = offset.wrapping_add(i as u64);
            let skip = self.segment_skip(id);
            *b ^= self.key[skip];
        }
    }

    fn decrypt_segment(&self, buf: &mut [u8], segment_id: u64, in_segment: usize) {
        let n = self.key.len();
        let mut box_ = self.base_box.clone();
        let skip_len = in_segment + self.segment_skip(segment_id);
        let mut j: usize = 0;
        let mut k: usize = 0;
        let total = skip_len + buf.len();
        for step in 0..total {
            j = (j + 1) % n;
            k = (box_[j] as usize + k) % n;
            box_.swap(j, k);
            if step >= skip_len {
                let idx = (box_[j] as usize + box_[k] as usize) % n;
                buf[step - skip_len] ^= box_[idx];
            }
        }
    }

    fn decrypt(&mut self, buf: &mut [u8], offset: u64) {
        let mut pos = 0usize;
        let len = buf.len();
        if pos < len && offset < RC4_FIRST_SEGMENT_SIZE as u64 {
            let take = (len - pos).min(RC4_FIRST_SEGMENT_SIZE - offset as usize);
            self.decrypt_first(&mut buf[pos..pos + take], offset);
            pos += take;
        }
        while pos < len {
            let o = offset + pos as u64;
            let seg = o / RC4_SEGMENT_SIZE as u64;
            let in_seg = (o % RC4_SEGMENT_SIZE as u64) as usize;
            let take = (len - pos).min(RC4_SEGMENT_SIZE - in_seg);
            self.decrypt_segment(&mut buf[pos..pos + take], seg, in_seg);
            pos += take;
        }
    }
}

pub enum QmcCipher {
    Static,
    Map(MapCipher),
    Rc4(Rc4Cipher),
}

impl StreamCipher for QmcCipher {
    fn decrypt(&mut self, buf: &mut [u8], offset: u64) {
        match self {
            QmcCipher::Static => {
                for (i, b) in buf.iter_mut().enumerate() {
                    let mut off = offset.wrapping_add(i as u64);
                    if off > 0x7FFF {
                        off %= 0x7FFF;
                    }
                    let idx = ((off.wrapping_mul(off).wrapping_add(27)) & 0xff) as usize;
                    *b ^= STATIC_BOX[idx];
                }
            }
            QmcCipher::Map(c) => c.decrypt(buf, offset),
            QmcCipher::Rc4(c) => c.decrypt(buf, offset),
        }
    }
}

pub fn cipher_from_key(key: Vec<u8>) -> Result<QmcCipher, String> {
    if key.len() > 300 {
        Ok(QmcCipher::Rc4(Rc4Cipher::new(key)?))
    } else if !key.is_empty() {
        Ok(QmcCipher::Map(MapCipher::new(key)?))
    } else {
        Ok(QmcCipher::Static)
    }
}

// ---------------------------------------------------------------------------- eKey derivation

fn simple_make_key(salt: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| {
            let v = (salt as f64 + i as f64 * 0.1).tan().abs() * 100.0;
            v as u8
        })
        .collect()
}

fn tea_decrypt_block(block: &[u8; 8], key: &[u8; 16]) -> [u8; 8] {
    let k = [
        u32::from_be_bytes([key[0], key[1], key[2], key[3]]),
        u32::from_be_bytes([key[4], key[5], key[6], key[7]]),
        u32::from_be_bytes([key[8], key[9], key[10], key[11]]),
        u32::from_be_bytes([key[12], key[13], key[14], key[15]]),
    ];
    let mut v0 = u32::from_be_bytes([block[0], block[1], block[2], block[3]]);
    let mut v1 = u32::from_be_bytes([block[4], block[5], block[6], block[7]]);
    let mut sum = TEA_DELTA.wrapping_mul(16);
    for _ in 0..16 {
        let t1 = (v0.wrapping_shl(4).wrapping_add(k[2]))
            ^ (v0.wrapping_add(sum))
            ^ (v0.wrapping_shr(5).wrapping_add(k[3]));
        v1 = v1.wrapping_sub(t1);
        let t0 = (v1.wrapping_shl(4).wrapping_add(k[0]))
            ^ (v1.wrapping_add(sum))
            ^ (v1.wrapping_shr(5).wrapping_add(k[1]));
        v0 = v0.wrapping_sub(t0);
        sum = sum.wrapping_sub(TEA_DELTA);
    }
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&v0.to_be_bytes());
    out[4..8].copy_from_slice(&v1.to_be_bytes());
    out
}

/// Port of Tencent's TEA mode used by QQ Music keys (CBC-like chaining with a per-block XOR and
/// a 1-byte pad prefix followed by 2 salt bytes and 7 zero check bytes).
pub fn decrypt_tencent_tea(data: &[u8], key: &[u8; 16]) -> Result<Vec<u8>, String> {
    if data.len() % 8 != 0 {
        return Err("加密密钥长度不是 8 的整数倍".into());
    }
    if data.len() < 16 {
        return Err("加密密钥数据过短".into());
    }
    let mut first = [0u8; 8];
    first.copy_from_slice(&data[0..8]);
    let mut dest = tea_decrypt_block(&first, key);
    let pad_len = (dest[0] & 7) as usize;
    let out_len = data
        .len()
        .checked_sub(1 + pad_len + 2 + 7)
        .ok_or_else(|| "加密密钥填充无效".to_string())?;

    let mut out = Vec::with_capacity(out_len);
    let mut iv_prev = [0u8; 8];
    let mut iv_cur = [0u8; 8];
    iv_cur.copy_from_slice(&data[0..8]);
    let mut pos = 8usize;
    let mut dest_idx = 1 + pad_len;

    let crypt_block = |dest: &mut [u8; 8], iv_prev: &mut [u8; 8], iv_cur: &mut [u8; 8], pos: &mut usize| -> Result<(), String> {
        if *pos + 8 > data.len() {
            return Err("加密密钥数据不完整".into());
        }
        *iv_prev = *iv_cur;
        iv_cur.copy_from_slice(&data[*pos..*pos + 8]);
        for i in 0..8 {
            dest[i] ^= data[*pos + i];
        }
        let mut block = [0u8; 8];
        block.copy_from_slice(dest);
        *dest = tea_decrypt_block(&block, key);
        *pos += 8;
        Ok(())
    };

    // Skip the 2 salt bytes.
    let mut i = 1;
    while i <= 2 {
        if dest_idx < 8 {
            dest_idx += 1;
            i += 1;
        } else if dest_idx == 8 {
            crypt_block(&mut dest, &mut iv_prev, &mut iv_cur, &mut pos)?;
            dest_idx = 0;
        }
    }
    while out.len() < out_len {
        if dest_idx < 8 {
            out.push(dest[dest_idx] ^ iv_prev[dest_idx]);
            dest_idx += 1;
        } else {
            crypt_block(&mut dest, &mut iv_prev, &mut iv_cur, &mut pos)?;
            dest_idx = 0;
        }
    }
    Ok(out)
}

fn derive_key_v1(raw: &[u8]) -> Result<Vec<u8>, String> {
    if raw.len() < 16 {
        return Err("eKey 解码后长度不足".into());
    }
    let simple = simple_make_key(106, 8);
    let mut tea_key = [0u8; 16];
    for i in 0..8 {
        tea_key[i * 2] = simple[i];
        tea_key[i * 2 + 1] = raw[i];
    }
    let decrypted = decrypt_tencent_tea(&raw[8..], &tea_key)?;
    let mut key = Vec::with_capacity(8 + decrypted.len());
    key.extend_from_slice(&raw[..8]);
    key.extend_from_slice(&decrypted);
    Ok(key)
}

fn derive_key_v2(raw: &[u8]) -> Result<Vec<u8>, String> {
    const KEY1: [u8; 16] = [
        0x33, 0x38, 0x36, 0x5A, 0x4A, 0x59, 0x21, 0x40, 0x23, 0x2A, 0x24, 0x25, 0x5E, 0x26, 0x29, 0x28,
    ];
    const KEY2: [u8; 16] = [
        0x2A, 0x2A, 0x23, 0x21, 0x28, 0x23, 0x24, 0x25, 0x26, 0x5E, 0x61, 0x31, 0x63, 0x5A, 0x2C, 0x54,
    ];
    let step1 = decrypt_tencent_tea(raw, &KEY1)?;
    let step2 = decrypt_tencent_tea(&step1, &KEY2)?;
    let text: String = step2.iter().map(|&b| b as char).collect();
    base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|e| format!("eKey v2 base64 解码失败：{e}"))
}

/// Derives the binary QMC key from a base64 eKey string (handles `QQMusic EncV2,Key:`).
pub fn derive_key(ekey: &str) -> Result<Vec<u8>, String> {
    let compact: String = ekey.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return Err("eKey 为空".into());
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .map_err(|e| format!("eKey base64 解码失败：{e}"))?;
    const V2_PREFIX: &[u8] = b"QQMusic EncV2,Key:";
    if raw.starts_with(V2_PREFIX) {
        let inner = derive_key_v2(&raw[V2_PREFIX.len()..])?;
        return derive_key_v1(&inner);
    }
    derive_key_v1(&raw)
}

pub fn cipher_from_ekey(ekey: &str) -> Result<QmcCipher, String> {
    cipher_from_key(derive_key(ekey)?)
}

// ---------------------------------------------------------------------------- footer detection

pub struct QmcPlan {
    pub cipher: QmcCipher,
    pub audio_offset: u64,
    pub audio_len: u64,
    pub kind: Kind,
    /// Footer metadata when the container is a QQ Music `musicex` file (used for cover lookup).
    pub musicex: Option<MusicExMeta>,
}

fn read_tail(path: &Path, size: u64, n: u64) -> Result<Vec<u8>, String> {
    let mut f = File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
    let n = n.min(size);
    f.seek(SeekFrom::Start(size - n)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; n as usize];
    f.read_exact(&mut buf).map_err(|e| format!("读取文件尾部失败：{e}"))?;
    Ok(buf)
}

fn read_at(path: &Path, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    let mut f = File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
    f.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; len];
    f.read_exact(&mut buf).map_err(|e| format!("读取文件失败：{e}"))?;
    Ok(buf)
}

fn validates(path: &Path, cipher: &mut QmcCipher) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut buf = [0u8; 64];
    let n = f.read(&mut buf).ok()?;
    if n < 8 {
        return None;
    }
    cipher.decrypt(&mut buf[..n], 0);
    sniff_audio_ext(&buf[..n]).map(|s| s.to_string())
}

/// Metadata stored in the footer of a QQ Music `musicex` container.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MusicExMeta {
    /// Total footer size in bytes (`0xC0` for version 1), including the 16-byte trailer.
    pub tag_size: u64,
    pub song_id: u32,
    /// Media mid used by `GetEVkey` (the song-id field in the footer, not the file id).
    pub media_mid: String,
    /// Resource file name such as `F0M000479rJ12aC4xp.mflac`.
    pub media_file: String,
}

fn utf16_low_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks_exact(2) {
        let c = chunk[0];
        if c == 0 {
            break;
        }
        out.push(c as char);
    }
    out
}

/// Parses the `musicex` V1 footer (`cex\0` trailer). Returns an error for other trailers.
pub fn parse_musicex(path: &Path, size: u64) -> Result<MusicExMeta, String> {
    if size < 16 {
        return Err("文件过短".into());
    }
    let tail = read_tail(path, size, 16)?;
    if &tail[8..16] != b"musicex\0" {
        return Err("musicex 尾包魔数不匹配".into());
    }
    let tag_size = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]) as u64;
    let version = u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]);
    if version != 1 {
        return Err(format!("不支持的 musicex 版本 {version}"));
    }
    if tag_size < 0xC0 || tag_size > size {
        return Err("musicex 尾包大小无效".into());
    }
    let tag = read_at(path, size - tag_size, tag_size as usize)?;
    if tag.len() < 0xB0 {
        return Err("musicex 尾包不完整".into());
    }
    let song_id = u32::from_le_bytes([tag[0], tag[1], tag[2], tag[3]]);
    let media_mid = utf16_low_bytes(&tag[0x0c..0x0c + 60]);
    let media_file = utf16_low_bytes(&tag[0x48..0x48 + 100]);
    Ok(MusicExMeta { tag_size, song_id, media_mid, media_file })
}

fn split_ekey(meta: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(meta);
    let mut parts = text.split(',');
    let ekey = parts.next()?.trim().to_string();
    if ekey.is_empty() {
        None
    } else {
        Some(ekey)
    }
}

/// Determines the QMC variant, extracts the eKey (when present) and prepares the cipher.
/// `ekey_override` allows a user-supplied key for musicex/STag files; `data_dir` lets the
/// musicex path cache/read automatically fetched QQ Music eKeys.
pub fn plan(path: &Path, ext: &str, ekey_override: Option<&str>, data_dir: Option<&Path>) -> Result<QmcPlan, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("无法读取文件信息：{e}"))?.len();
    if size < 32 {
        return Err("文件过短，不是有效的 QMC 音频".into());
    }
    let tail4 = read_tail(path, size, 4)?;

    // STag header: "STag" + 0x10 bytes + u32le keyLen@0x14 + eKey + audio.
    if size >= 0x18 {
        let head = read_at(path, 0, 0x18)?;
        if &head[0..4] == b"STag" {
            let key_len = u32::from_le_bytes([head[0x14], head[0x15], head[0x16], head[0x17]]) as u64;
            if key_len >= 8 && key_len <= 4096 && 0x18 + key_len < size {
                let raw = read_at(path, 0x18, key_len as usize)?;
                let end = raw.iter().rposition(|&b| b != 0).map(|i| i + 1).unwrap_or(0);
                if let Ok(text) = std::str::from_utf8(&raw[..end]) {
                    if let Ok(mut cipher) = cipher_from_ekey(text.trim()) {
                        if validate_at(path, 0x18 + key_len, &mut cipher).is_some() {
                            return Ok(QmcPlan {
                                cipher,
                                audio_offset: 0x18 + key_len,
                                audio_len: size - 0x18 - key_len,
                                kind: Kind::Qmc2,
                                musicex: None,
                            });
                        }
                    }
                }
            }
        }
    }

    // musicex footer needs to be parsed up front to know the audio length.
    let musicex = if &tail4 == b"cex\0" { parse_musicex(path, size).ok() } else { None };
    let musicex_audio_len = musicex.as_ref().map(|t| size - t.tag_size).unwrap_or(size);

    if let Some(ek) = ekey_override.map(str::trim).filter(|s| !s.is_empty()) {
        let mut cipher = cipher_from_ekey(ek).map_err(|e| format!("提供的手动 eKey 无法解析：{e}"))?;
        if validates(path, &mut cipher).is_some() {
            return Ok(QmcPlan {
                cipher,
                audio_offset: 0,
                audio_len: musicex_audio_len,
                kind: Kind::Qmc2,
                musicex: musicex.clone(),
            });
        }
        return Err("提供的手动 eKey 无法解密此文件（密钥不匹配）".into());
    }

    // QTag: ... ekey,songid,extra + u32be metaLen + "QTag"
    if &tail4 == b"QTag" {
        if size < 16 {
            return Err("QTag 尾包不完整".into());
        }
        let len_buf = read_tail(path, size - 8, 4)?;
        let meta_len = u32::from_be_bytes([len_buf[0], len_buf[1], len_buf[2], len_buf[3]]) as u64;
        if meta_len == 0 || meta_len > 2 * 1024 * 1024 || meta_len + 8 > size {
            return Err("QTag 尾包长度无效".into());
        }
        let meta = read_at(path, size - 8 - meta_len, meta_len as usize)?;
        let ekey = split_ekey(&meta).ok_or_else(|| "QTag 尾包中没有 eKey".to_string())?;
        let mut cipher = cipher_from_ekey(&ekey).map_err(|e| format!("QTag eKey 解析失败：{e}"))?;
        validate_audio_or_err(path, &mut cipher, "QTag")?;
        return Ok(QmcPlan {
            cipher,
            audio_offset: 0,
            audio_len: size - 8 - meta_len,
            kind: Kind::Qmc2,
            musicex: None,
        });
    }

    if &tail4 == b"STag" {
        return Err("该文件使用 STag 尾包且不含内嵌 eKey，无法离线解码（需旧版客户端重新下载或提供 eKey）".into());
    }

    if &tail4 == b"cex\0" {
        let meta = musicex.ok_or_else(|| "musicex 尾包解析失败".to_string())?;
        let display = if meta.media_file.is_empty() {
            String::new()
        } else {
            format!("（{}）", meta.media_file)
        };
        let ekey = super::qqmusic::musicex_ekey(data_dir, &meta).map_err(|e| {
            format!(
                "该文件是新版 QQ 音乐加密（musicex 尾包{display}，文件内不含 eKey）。自动获取 eKey 失败：{e}。可在「加密音乐解锁」页手动填写 eKey 后重试"
            )
        })?;
        let mut cipher = cipher_from_ekey(&ekey).map_err(|e| format!("QQ 音乐返回的 eKey 无法解析：{e}"))?;
        if validates(path, &mut cipher).is_none() {
            return Err("自动获取的 QQ 音乐 eKey 无法解密此文件（密钥不匹配，或文件内容已变化）".into());
        }
        return Ok(QmcPlan {
            cipher,
            audio_offset: 0,
            audio_len: musicex_audio_len,
            kind: Kind::Qmc2,
            musicex: Some(meta),
        });
    }

    // V1 / legacy raw-key footer: u32le keyLen followed by key bytes at EOF.
    let raw_key_len = u32::from_le_bytes([tail4[0], tail4[1], tail4[2], tail4[3]]) as u64;
    if raw_key_len > 0 && raw_key_len <= 0xFFFF && raw_key_len + 4 < size {
        let key_bytes = read_at(path, size - 4 - raw_key_len, raw_key_len as usize)?;
        let end = key_bytes.iter().rposition(|&b| b != 0).map(|i| i + 1).unwrap_or(0);
        let key_trimmed = &key_bytes[..end];
        if let Ok(text) = std::str::from_utf8(key_trimmed) {
            if let Ok(mut cipher) = cipher_from_ekey(text.trim()) {
                if validates(path, &mut cipher).is_some() {
                    return Ok(QmcPlan {
                        cipher,
                        audio_offset: 0,
                        audio_len: size - 4 - raw_key_len,
                        kind: Kind::Qmc2,
                        musicex: None,
                    });
                }
            }
        }
    }

    if QMC_V2_ONLY_EXTENSIONS.contains(&ext) {
        return Err("未找到内嵌 eKey（可能已被剥离或是新版 musicex/STag），无法解密".into());
    }

    // QMC v1 static keystream.
    let mut cipher = QmcCipher::Static;
    if validates(path, &mut cipher).is_some() {
        return Ok(QmcPlan { cipher, audio_offset: 0, audio_len: size, kind: Kind::Qmc1, musicex: None });
    }
    Err("QMC 解密失败：无法识别加密版本或密钥不匹配".into())
}

fn validate_at(path: &Path, offset: u64, cipher: &mut QmcCipher) -> Option<String> {
    let mut f = File::open(path).ok()?;
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = [0u8; 64];
    let n = f.read(&mut buf).ok()?;
    if n < 8 {
        return None;
    }
    cipher.decrypt(&mut buf[..n], 0);
    sniff_audio_ext(&buf[..n]).map(|s| s.to_string())
}

fn validate_audio_or_err(path: &Path, cipher: &mut QmcCipher, label: &str) -> Result<(), String> {
    if validates(path, cipher).is_some() {
        Ok(())
    } else {
        Err(format!("{label} eKey 解密后不是可识别的音频（密钥不匹配或文件损坏）"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_make_key_reference() {
        assert_eq!(simple_make_key(106, 8), vec![0x69, 0x56, 0x46, 0x38, 0x2b, 0x20, 0x15, 0x0b]);
    }

    #[test]
    fn static_cipher_round_trip_and_sniff() {
        let mut header = b"fLaC".to_vec();
        header.extend_from_slice(&[0u8; 60]);
        let mut cipher = QmcCipher::Static;
        let mut encrypted = header.clone();
        cipher.decrypt(&mut encrypted, 0);
        let mut decrypted = encrypted.clone();
        cipher.decrypt(&mut decrypted, 0);
        assert_eq!(decrypted, header);
    }

    #[test]
    fn map_cipher_round_trip_across_modulo() {
        let key: Vec<u8> = (0..64u32).map(|i| (i * 7 + 3) as u8).collect();
        let plain: Vec<u8> = (0..40000u32).map(|i| (i % 251) as u8).collect();
        let mut a = MapCipher::new(key.clone()).unwrap();
        let mut b = MapCipher::new(key).unwrap();
        let mut buf = plain.clone();
        a.decrypt(&mut buf, 0);
        assert_ne!(buf, plain);
        b.decrypt(&mut buf, 0);
        assert_eq!(buf, plain);
    }

    #[test]
    fn rc4_cipher_round_trip_long_key_and_segments() {
        let key: Vec<u8> = (0..512u32).map(|i| ((i * 13 + 5) % 255 + 1) as u8).collect();
        let plain: Vec<u8> = (0..14000u32).map(|i| (i % 253) as u8).collect();
        let mut enc = Rc4Cipher::new(key.clone()).unwrap();
        let mut enc_buf = plain.clone();
        enc.decrypt(&mut enc_buf, 0);
        assert_ne!(enc_buf, plain);
        // Decrypt in odd-sized chunks to exercise partial first/segment ranges.
        let mut dec = Rc4Cipher::new(key).unwrap();
        let mut out = enc_buf.clone();
        let mut pos = 0usize;
        let mut offset = 0u64;
        while pos < out.len() {
            let n = (out.len() - pos).min(137);
            let mut chunk = out[pos..pos + n].to_vec();
            dec.decrypt(&mut chunk, offset);
            out[pos..pos + n].copy_from_slice(&chunk);
            pos += n;
            offset += n as u64;
        }
        assert_eq!(out, plain);
    }

    #[test]
    fn rc4_cipher_handles_more_than_one_segment_and_modulo_7fff() {
        let key: Vec<u8> = (0..320u32).map(|i| ((i * 31 + 17) % 255 + 1) as u8).collect();
        let plain: Vec<u8> = (0..100000u32).map(|i| (i % 239) as u8).collect();
        let mut enc = Rc4Cipher::new(key.clone()).unwrap();
        let mut buf = plain.clone();
        enc.decrypt(&mut buf, 0);
        let mut dec = Rc4Cipher::new(key).unwrap();
        let mut out = buf.clone();
        dec.decrypt(&mut out, 0);
        assert_eq!(out, plain);
        // Map cipher periodic boundary just after 0x7FFF must decrypt too.
        let key2: Vec<u8> = (0..16u32).map(|i| (i * 9 + 1) as u8).collect();
        let mut a = MapCipher::new(key2.clone()).unwrap();
        let mut b = MapCipher::new(key2).unwrap();
        let len = 0x8000 + 1234;
        let mut data: Vec<u8> = (0..len as u32).map(|i| (i % 241) as u8).collect();
        let plain2 = data.clone();
        a.decrypt(&mut data, 0);
        b.decrypt(&mut data, 0);
        assert_eq!(data, plain2);
    }

    #[test]
    fn zero_key_does_not_panic() {
        let c = MapCipher::new(vec![0u8; 8]).unwrap();
        assert_eq!(c.get_mask(0), 0);
    }
}
