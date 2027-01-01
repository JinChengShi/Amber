//! Kugou encrypted audio.
//!
//! * `.kgm` / `.kgma` / `.vpr` with header crypto version 3: the 0x400-byte header carries a
//!   16-byte file key; two MD5-derived boxes plus a folded byte offset form the stream cipher.
//! * `.kgg` with header crypto version 5: the audio is QMC-encrypted (Map or RC4 depending on key
//!   length); its eKey is looked up in the local Kugou PC database by the file's `audio_hash`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::crypto::kugou_md5;
use super::{kugou_db, qmc, StreamCipher, UnlockOptions};
use super::Kind;

pub const KGM_MAGIC: [u8; 16] = [
    0x7C, 0xD5, 0x32, 0xEB, 0x86, 0x02, 0x7F, 0x4B, 0xA8, 0xAF, 0xA6, 0x8E, 0x0F, 0xFF, 0x99, 0x14,
];
pub const VPR_MAGIC: [u8; 16] = [
    0x05, 0x28, 0xBC, 0x96, 0xE9, 0xE4, 0x5A, 0x43, 0x91, 0xAA, 0xBD, 0xD0, 0x7A, 0xF5, 0x36, 0x31,
];
const SLOT_1_KEY: [u8; 4] = [0x6C, 0x2C, 0x2F, 0x27];

pub struct KgmPlan {
    pub cipher: Box<dyn StreamCipher>,
    pub audio_offset: u64,
    pub kind: Kind,
    /// Library metadata for KGG files, used to restore KuGou's extra FLAC tags after decoding.
    pub tags: Option<kugou_db::KugouTrackMeta>,
}

pub fn has_magic(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else { return false };
    let mut buf = [0u8; 16];
    if f.read_exact(&mut buf).is_err() {
        return false;
    }
    buf == KGM_MAGIC || buf == VPR_MAGIC
}

pub struct KgmV3Cipher {
    slot_box: [u8; 16],
    file_box: [u8; 17],
}

impl KgmV3Cipher {
    pub fn new(crypto_key: &[u8; 16]) -> Self {
        let slot_box = kugou_md5(&SLOT_1_KEY);
        let mut file_box = [0u8; 17];
        file_box[..16].copy_from_slice(&kugou_md5(crypto_key));
        file_box[16] = 0x6b;
        Self { slot_box, file_box }
    }
}

impl StreamCipher for KgmV3Cipher {
    fn decrypt(&mut self, buf: &mut [u8], offset: u64) {
        for (i, b) in buf.iter_mut().enumerate() {
            let pos = offset.wrapping_add(i as u64);
            let mut v = *b ^ self.file_box[(pos % 17) as usize];
            v ^= v.wrapping_shl(4);
            v ^= self.slot_box[(pos % 16) as usize];
            let p = pos as u32;
            v ^= (p & 0xff) as u8 ^ ((p >> 8) & 0xff) as u8 ^ ((p >> 16) & 0xff) as u8 ^ ((p >> 24) & 0xff) as u8;
            *b = v;
        }
    }
}

pub fn open(path: &Path, opts: &UnlockOptions) -> Result<KgmPlan, String> {
    let mut f = File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
    let file_len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut head = [0u8; 0x40];
    f.read_exact(&mut head).map_err(|e| format!("酷狗加密文件头不完整：{e}"))?;
    let is_kgm = head[..16] == KGM_MAGIC;
    let is_vpr = head[..16] == VPR_MAGIC;
    if !is_kgm && !is_vpr {
        return Err("不是有效的酷狗加密文件（魔数不匹配）".into());
    }
    let audio_offset = u32::from_le_bytes([head[0x10], head[0x11], head[0x12], head[0x13]]) as u64;
    let version = u32::from_le_bytes([head[0x14], head[0x15], head[0x16], head[0x17]]);
    let slot = u32::from_le_bytes([head[0x18], head[0x19], head[0x1a], head[0x1b]]);

    match version {
        3 => {
            if slot != 1 {
                return Err(format!("不支持的酷狗 KGM 密钥槽：{slot}"));
            }
            if audio_offset < 0x40 || audio_offset >= file_len {
                return Err("酷狗加密文件音频偏移无效".into());
            }
            let mut key = [0u8; 16];
            key.copy_from_slice(&head[0x2c..0x3c]);
            let kind = if is_vpr { Kind::Vpr } else { Kind::Kgm };
            Ok(KgmPlan { cipher: Box::new(KgmV3Cipher::new(&key)), audio_offset, kind, tags: None })
        }
        5 => {
            // v5 (KGG): 8 reserved bytes after the crypto key, then u32 hash length + ASCII hash.
            f.seek(SeekFrom::Start(0x44)).map_err(|e| e.to_string())?;
            let mut len_buf = [0u8; 4];
            f.read_exact(&mut len_buf).map_err(|e| format!("KGG 文件头不完整：{e}"))?;
            let hash_len = u32::from_le_bytes(len_buf) as usize;
            if hash_len == 0 || hash_len > 128 || 0x48 + hash_len as u64 > file_len {
                return Err("KGG audio_hash 长度无效".into());
            }
            let mut hash_buf = vec![0u8; hash_len];
            f.read_exact(&mut hash_buf).map_err(|e| format!("KGG audio_hash 读取失败：{e}"))?;
            let hash = String::from_utf8_lossy(&hash_buf);
            let hash = hash.trim_matches(char::from(0)).trim().to_string();
            if hash.is_empty() {
                return Err("KGG 文件缺少 audio_hash".into());
            }
            let db_path = opts
                .kugou_db
                .clone()
                .or_else(kugou_db::default_db_path)
                .ok_or_else(|| {
                    if cfg!(windows) {
                        "未找到酷狗密钥数据库（%APPDATA%\\KuGou8\\KGMusicV3.db），无法解码 KGG；请确认本机酷狗已下载或缓存过该歌曲，或在「加密音乐解锁」页点击「选择 KGMusicV3.db…」指定数据库文件".to_string()
                    } else {
                        "未找到酷狗密钥数据库，无法解码 KGG；请到「加密音乐解锁」页点击「选择 KGMusicV3.db…」指定酷狗客户端的数据库文件（或设置环境变量 AMBER_KUGOU_DB 后重启琥珀）。KGM / KGMA / VPR 不需要数据库".to_string()
                    }
                })?;
            let entry = kugou_db::lookup_kgg(&db_path, &hash)?.ok_or_else(|| {
                format!("酷狗密钥数据库中找不到该歌曲的密钥（audio_hash={hash}）；请用本机酷狗下载或播放一次后再试")
            })?;
            let cipher = qmc::cipher_from_ekey(&entry.ekey)?;
            if audio_offset < 0x40 || audio_offset >= file_len {
                return Err("KGG 音频偏移无效".into());
            }
            Ok(KgmPlan { cipher: Box::new(cipher), audio_offset, kind: Kind::Kgg, tags: Some(entry.meta) })
        }
        other => Err(format!("不支持的酷狗加密版本 v{other}（当前支持 v3 与 KGG v5）")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_cipher_matches_reference_prefix() {
        // KGM v3 crypto slot 1, crypto key 5d398aad...; decrypting the first 4 ciphertext bytes
        // of a real .kgma sample yields the FLAC magic. Values were verified against the
        // reference Go implementation.
        let key: [u8; 16] = [
            0x5d, 0x39, 0x8a, 0xad, 0x36, 0xf5, 0xb2, 0x3d, 0x7f, 0xe4, 0x32, 0x86, 0x12, 0x90, 0x45, 0x0c,
        ];
        let ciphertext: [u8; 4] = [0xa0, 0xd2, 0x1a, 0x55];
        let mut buf = ciphertext;
        KgmV3Cipher::new(&key).decrypt(&mut buf, 0);
        assert_eq!(&buf, b"fLaC");
    }
}
