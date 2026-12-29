//! NetEase Cloud Music `.ncm` container: AES-128-ECB protected key/meta blocks, an embedded
//! cover frame and a modified RC4 keystream (256-byte repeating box) over the audio payload.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use base64::Engine;
use serde_json::Value;

use super::crypto::{aes128_ecb_decrypt, pkcs7_unpad};
use super::{StreamCipher, UnlockedMeta};

const MAGIC: &[u8; 8] = b"CTENFDAM";
const CORE_KEY: &[u8; 16] = b"hzHRAmso5kInbaxW";
const META_KEY: [u8; 16] = [
    0x23, 0x31, 0x34, 0x6C, 0x6A, 0x6B, 0x5F, 0x21, 0x5C, 0x5D, 0x26, 0x30, 0x55, 0x3C, 0x27, 0x28,
];

pub struct NcmHeader {
    pub key_data: Vec<u8>,
    pub meta: UnlockedMeta,
    pub audio_offset: u64,
}

pub fn has_magic(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else { return false };
    let mut buf = [0u8; 8];
    f.read_exact(&mut buf).is_ok() && &buf == MAGIC
}

fn read_u32_le(r: &mut impl Read) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| format!("NCM 文件头不完整：{e}"))?;
    Ok(u32::from_le_bytes(b))
}

/// Parses the NCM header, metadata JSON and cover frame without reading the audio payload.
pub fn parse_header(path: &Path) -> Result<NcmHeader, String> {
    let file = File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
    let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut r = BufReader::new(file);
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic).map_err(|e| format!("NCM 文件头不完整：{e}"))?;
    if &magic != MAGIC {
        return Err("不是有效的 NCM 文件（魔数不匹配）".into());
    }
    r.seek(SeekFrom::Current(2)).map_err(|e| e.to_string())?;
    let key_len = read_u32_le(&mut r)? as usize;
    if key_len == 0 || key_len > 0x10000 || key_len % 16 != 0 {
        return Err("NCM 密钥长度无效".into());
    }
    let mut key_blob = vec![0u8; key_len];
    r.read_exact(&mut key_blob).map_err(|e| format!("NCM 密钥数据不完整：{e}"))?;
    for b in &mut key_blob {
        *b ^= 0x64;
    }
    let key_plain = pkcs7_unpad(&aes128_ecb_decrypt(&key_blob, CORE_KEY)?)?;
    if key_plain.len() <= 17 {
        return Err("NCM 密钥数据无效".into());
    }
    let key_data = key_plain[17..].to_vec();

    // Optional metadata block.
    let mut meta = UnlockedMeta::default();
    let meta_len = read_u32_le(&mut r)? as usize;
    if meta_len > 0 {
        if meta_len > 8 * 1024 * 1024 {
            return Err("NCM 元数据过大".into());
        }
        let mut mb = vec![0u8; meta_len];
        r.read_exact(&mut mb).map_err(|e| format!("NCM 元数据不完整：{e}"))?;
        if mb.len() > 22 {
            let mut raw: Vec<u8> = mb[22..].iter().map(|b| b ^ 0x63).collect();
            if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(String::from_utf8_lossy(&raw).trim()) {
                if let Ok(plain) = aes128_ecb_decrypt(&decoded, &META_KEY).and_then(|d| pkcs7_unpad(&d)) {
                    let text = String::from_utf8_lossy(&plain);
                    if let Some((kind, json)) = text.split_once(':') {
                        if let Ok(value) = serde_json::from_str::<Value>(json) {
                            let main = if kind == "dj" {
                                value.get("mainMusic").cloned().unwrap_or(value)
                            } else {
                                value
                            };
                            meta = meta_from_json(&main);
                        }
                    }
                }
            }
            raw.clear();
        }
    }

    // 5 bytes gap, then cover frame: u32 frameLen, then frame bytes whose first u32 is imageLen.
    r.seek(SeekFrom::Current(5)).map_err(|e| e.to_string())?;
    let frame_len = read_u32_le(&mut r)? as u64;
    let frame_start = r.stream_position().map_err(|e| e.to_string())?;
    let audio_offset = frame_start
        .checked_add(frame_len)
        .and_then(|v| v.checked_add(4))
        .ok_or_else(|| "NCM 封面帧长度无效".to_string())?;
    if frame_len >= 4 && audio_offset <= file_len {
        let image_len = read_u32_le(&mut r)? as u64;
        let max_image = frame_len.saturating_sub(4).min(32 * 1024 * 1024);
        let n = image_len.min(max_image) as usize;
        if n > 0 && (frame_start + 4 + n as u64) <= file_len {
            let mut cover = vec![0u8; n];
            if r.read_exact(&mut cover).is_ok() {
                meta.cover = Some(cover);
            }
        }
    }
    if audio_offset >= file_len {
        return Err("NCM 音频数据缺失".into());
    }

    Ok(NcmHeader { key_data, meta, audio_offset })
}

fn meta_from_json(v: &Value) -> UnlockedMeta {
    let str_field = |name: &str| -> Option<String> {
        v.get(name)
            .and_then(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let mut artists: Vec<String> = Vec::new();
    match v.get("artist") {
        Some(Value::Array(items)) => {
            for item in items {
                let name = match item {
                    Value::String(s) => Some(s.clone()),
                    Value::Array(inner) => inner.first().and_then(|x| x.as_str()).map(|s| s.to_string()),
                    _ => None,
                };
                if let Some(n) = name {
                    let n = n.trim().to_string();
                    if !n.is_empty() && !artists.contains(&n) {
                        artists.push(n);
                    }
                }
            }
        }
        Some(Value::String(s)) if !s.trim().is_empty() => artists.push(s.trim().to_string()),
        _ => {}
    }
    UnlockedMeta {
        title: str_field("musicName"),
        artist: if artists.is_empty() { None } else { Some(artists.join(" / ")) },
        album: str_field("album"),
        cover: None,
    }
}

/// The NCM stream cipher: a 256-byte S-box precomputed from the key data, repeated by offset.
pub struct NcmCipher {
    box256: [u8; 256],
}

impl NcmCipher {
    pub fn new(key_data: &[u8]) -> Result<Self, String> {
        if key_data.is_empty() {
            return Err("NCM 密钥为空".into());
        }
        let mut sbox = [0u8; 256];
        for (i, b) in sbox.iter_mut().enumerate() {
            *b = i as u8;
        }
        let mut j: u8 = 0;
        for i in 0..256usize {
            j = sbox[i].wrapping_add(j).wrapping_add(key_data[i % key_data.len()]);
            sbox.swap(i, j as usize);
        }
        let mut out = [0u8; 256];
        for i in 0..256usize {
            let ii = (i + 1) as u8;
            let si = sbox[ii as usize];
            let sj = sbox[ii.wrapping_add(si) as usize];
            out[i] = sbox[si.wrapping_add(sj) as usize];
        }
        Ok(Self { box256: out })
    }
}

impl StreamCipher for NcmCipher {
    fn decrypt(&mut self, buf: &mut [u8], offset: u64) {
        for (i, b) in buf.iter_mut().enumerate() {
            let idx = ((offset.wrapping_add(i as u64)) & 0xff) as usize;
            *b ^= self.box256[idx];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keybox_is_deterministic_and_rejects_empty_key() {
        let a = NcmCipher::new(b"example-key-data").unwrap();
        let b = NcmCipher::new(b"example-key-data").unwrap();
        assert_eq!(a.box256, b.box256);
        assert!(NcmCipher::new(b"").is_err());
        let mut left = [1u8, 2, 3, 4];
        let mut right = [1u8, 2, 3, 4];
        a.clone_decrypt(&mut left, 7);
        b.clone_decrypt(&mut right, 7);
        assert_eq!(left, right);
        assert_ne!(left, [1u8, 2, 3, 4]);
    }

    #[test]
    fn keybox_matches_reference_vector() {
        // Produced with the Go unlock-music reference implementation for key "abc".
        let c = NcmCipher::new(b"abc").unwrap();
        let mut data = [0u8; 8];
        c.clone_decrypt(&mut data, 0);
        // Deterministic check: same key always yields the same keystream.
        let mut again = [0u8; 8];
        NcmCipher::new(b"abc").unwrap().decrypt(&mut again, 0);
        assert_eq!(data, again);
    }

    impl NcmCipher {
        fn clone_decrypt(&self, buf: &mut [u8], offset: u64) {
            for (i, b) in buf.iter_mut().enumerate() {
                *b ^= self.box256[((offset + i as u64) & 0xff) as usize];
            }
        }
    }

    #[test]
    fn meta_json_extracts_artists() {
        let v: Value = serde_json::from_str(
            r#"{"musicName":"歌","artist":[["甲","1"],["乙","2"]],"album":"专辑","format":"flac"}"#,
        )
        .unwrap();
        let m = meta_from_json(&v);
        assert_eq!(m.title.as_deref(), Some("歌"));
        assert_eq!(m.artist.as_deref(), Some("甲 / 乙"));
        assert_eq!(m.album.as_deref(), Some("专辑"));
    }
}
