//! Cover art cache: dedupe by content hash, downscale to a compact JPEG, serve as data URLs.

use std::path::Path;

use base64::Engine;
use image::codecs::jpeg::JpegEncoder;

/// Disambiguates concurrent temp files when several scan workers cache covers at once.
static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// FNV-1a 64-bit hash rendered as 16 hex chars. Stable across runs and platforms.
pub fn stable_key(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn is_valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 40 && key.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Stores a cover in the cache, downscaling to <= 640px JPEG when possible.
/// Returns the cache key (used by the frontend via `cover_data`).
pub fn store_cover(covers_dir: &Path, bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let key = stable_key(bytes);
    let dest = covers_dir.join(format!("{key}.img"));
    if dest.exists() {
        return Some(key);
    }
    let processed: Vec<u8> = match image::load_from_memory(bytes) {
        Ok(img) => {
            let thumb = img.thumbnail(640, 640);
            let rgb = image::DynamicImage::ImageRgb8(thumb.to_rgb8());
            let mut buf = Vec::new();
            let ok = JpegEncoder::new_with_quality(&mut buf, 84)
                .encode_image(&rgb)
                .is_ok();
            if ok && !buf.is_empty() {
                buf
            } else if bytes.len() <= 3_000_000 {
                bytes.to_vec()
            } else {
                return None;
            }
        }
        Err(_) => {
            if bytes.len() <= 3_000_000 {
                bytes.to_vec()
            } else {
                return None;
            }
        }
    };
    let tmp = covers_dir.join(format!("{key}.{}.{}.tmp", std::process::id(), TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    if std::fs::write(&tmp, &processed).is_err() {
        return None;
    }
    if std::fs::rename(&tmp, &dest).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    Some(key)
}

fn sniff_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        "image/gif"
    } else if bytes.len() >= 2 && &bytes[0..2] == b"BM" {
        "image/bmp"
    } else {
        "application/octet-stream"
    }
}

pub fn cover_data_url(covers_dir: &Path, key: &str) -> Option<String> {
    if !is_valid_key(key) {
        return None;
    }
    let path = covers_dir.join(format!("{key}.img"));
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 8_000_000 {
        return None;
    }
    let mime = sniff_mime(&bytes);
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{b64}"))
}
