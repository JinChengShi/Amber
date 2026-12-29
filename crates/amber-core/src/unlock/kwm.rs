//! Kuwo `.kwm` container: fixed 0x400-byte header (two magic variants), an 8-byte file key at
//! 0x18 that is rendered as a decimal string and expanded into a 32-byte rolling XOR mask.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::StreamCipher;

const MAGIC_TME: &[u8; 16] = b"yeelion-kuwo-tme";
const MAGIC_OLD: &[u8; 16] = b"yeelion-kuwo\0\0\0\0";
const PREDEFINED_KEY: &[u8; 32] = b"MoOtOiTvINGwd2E6n0E1i7L5t2IoOoNk";

pub const AUDIO_OFFSET: u64 = 0x400;

pub fn has_magic(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else { return false };
    let mut buf = [0u8; 16];
    if f.read_exact(&mut buf).is_err() {
        return false;
    }
    &buf == MAGIC_TME || &buf == MAGIC_OLD
}

fn pad_or_truncate(raw: &str, len: usize) -> Vec<u8> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() {
        return vec![0u8; len];
    }
    if bytes.len() >= len {
        return bytes[..len].to_vec();
    }
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        out.push(bytes[i % bytes.len()]);
    }
    out
}

pub fn mask_from_key(key: &[u8; 8]) -> [u8; 32] {
    let key_int = u64::from_le_bytes(*key);
    let key_str = key_int.to_string();
    let trimmed = pad_or_truncate(&key_str, 32);
    let mut mask = [0u8; 32];
    for i in 0..32 {
        mask[i] = PREDEFINED_KEY[i] ^ trimmed[i];
    }
    mask
}

pub struct KwmCipher {
    mask: [u8; 32],
}

impl KwmCipher {
    pub fn new(key: &[u8; 8]) -> Self {
        Self { mask: mask_from_key(key) }
    }
}

impl StreamCipher for KwmCipher {
    fn decrypt(&mut self, buf: &mut [u8], offset: u64) {
        for (i, b) in buf.iter_mut().enumerate() {
            let idx = ((offset.wrapping_add(i as u64)) & 0x1f) as usize;
            *b ^= self.mask[idx];
        }
    }
}

/// Reads the 0x400 header and prepares the cipher. The caller streams audio from `AUDIO_OFFSET`.
pub fn open(path: &Path) -> Result<KwmCipher, String> {
    let mut f = File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
    let mut header = [0u8; 0x400];
    f.read_exact(&mut header).map_err(|e| format!("KWM 文件头不完整：{e}"))?;
    if &header[0..16] != MAGIC_TME && &header[0..16] != MAGIC_OLD {
        return Err("不是有效的 KWM 文件（魔数不匹配）".into());
    }
    let mut key = [0u8; 8];
    key.copy_from_slice(&header[0x18..0x20]);
    // Keep the file size check useful for very short files.
    let len = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    if len <= AUDIO_OFFSET {
        return Err("KWM 音频数据缺失".into());
    }
    Ok(KwmCipher::new(&key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_matches_reference_for_simple_key() {
        // Reference: key bytes 0x77 0xaf 0x2a 0x11 0 0 0 0 -> 288010103 padded to 32 chars.
        let key = [0x77u8, 0xaf, 0x2a, 0x11, 0, 0, 0, 0];
        let mask = mask_from_key(&key);
        assert_eq!(mask.len(), 32);
        // "288010103" repeated to 32 chars; mask[0] = predefined[0] ^ '2'.
        assert_eq!(mask[0], PREDEFINED_KEY[0] ^ b'2');
        assert_eq!(mask[9], PREDEFINED_KEY[9] ^ b'2');
        assert_eq!(mask[10], PREDEFINED_KEY[10] ^ b'8');
    }
}
