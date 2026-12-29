//! Writes tags and cover art into decoded plaintext files.
//!
//! `lofty` handles MP3 (ID3v2) and OGG (Vorbis Comments), including embedded pictures.
//! FLAC is written here directly so we can also keep KuGou's custom Vorbis fields
//! (`EXTEND`, `KGHASH`, `TRACK`, `QUALITY`) that lofty has no mapping for.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::ItemKey;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Desired tag edits for a decoded file.
#[derive(Debug, Clone, Default)]
pub struct TagWrite {
    /// Standard fields (TITLE / ARTIST / ALBUM) that are only added when missing.
    pub fill: Vec<(String, String)>,
    /// Custom fields written as-is (FLAC Vorbis Comments only), replacing existing values.
    pub raw: Vec<(String, String)>,
    /// Front cover JPEG/PNG bytes; skipped when the file already has a picture.
    pub cover: Option<Vec<u8>>,
}

/// Sniffs common image formats; returns MIME type and whether it is a supported cover.
pub fn sniff_image(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        let (w, h) = jpeg_dimensions(bytes).unwrap_or((0, 0));
        return Some(("image/jpeg", w, h));
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        if bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
            let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            return Some(("image/png", w, h));
        }
        return Some(("image/png", 0, 0));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", 0, 0));
    }
    if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        return Some(("image/gif", 0, 0));
    }
    None
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 9 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = bytes[i + 1];
        // Standalone markers without a length field.
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            i += 2;
            continue;
        }
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if len < 2 {
            break;
        }
        // SOF0..SOF3, SOF5..SOF7, SOF9..SOF11, SOF13..SOF15
        if (0xC0..=0xCF).contains(&marker)
            && marker != 0xC4
            && marker != 0xC8
            && marker != 0xCC
        {
            if i + 9 <= bytes.len() {
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                return Some((w, h));
            }
            break;
        }
        i += 2 + len;
    }
    None
}

fn normalized_key(k: &str) -> String {
    k.trim().to_ascii_uppercase()
}

fn mime_to_lofty(mime: &str) -> MimeType {
    match mime {
        "image/jpeg" => MimeType::Jpeg,
        "image/png" => MimeType::Png,
        "image/gif" => MimeType::Gif,
        "image/bmp" => MimeType::Bmp,
        "image/tiff" => MimeType::Tiff,
        _ => MimeType::Unknown(mime.to_string()),
    }
}

fn item_key_for(name: &str) -> Option<ItemKey> {
    match name {
        "TITLE" => Some(ItemKey::TrackTitle),
        "ARTIST" => Some(ItemKey::TrackArtist),
        "ALBUM" => Some(ItemKey::AlbumTitle),
        "ALBUMARTIST" | "ALBUM ARTIST" => Some(ItemKey::AlbumArtist),
        "GENRE" => Some(ItemKey::Genre),
        "TRACKNUMBER" | "TRACK" => Some(ItemKey::TrackNumber),
        "DISCNUMBER" | "DISC" => Some(ItemKey::DiscNumber),
        "COMMENT" | "DESCRIPTION" => Some(ItemKey::Comment),
        _ => None,
    }
}

fn build_picture(cover: &[u8]) -> Option<(Picture, &'static str)> {
    let (mime, _, _) = sniff_image(cover)?;
    let pic = Picture::unchecked(cover.to_vec())
        .pic_type(PictureType::CoverFront)
        .mime_type(mime_to_lofty(mime))
        .description("Cover (front)")
        .build();
    Some((pic, mime))
}

/// Embeds cover art and tags into a decoded file. Returns `true` if the file was changed.
/// Unsupported container types are left untouched (`Ok(false)`).
pub fn embed(path: &Path, ext: &str, write: &TagWrite) -> Result<bool, String> {
    let ext = ext.to_ascii_lowercase();
    match ext.as_str() {
        "flac" => embed_flac(path, write),
        "mp3" | "ogg" | "oga" | "opus" | "m4a" | "m4b" => embed_lofty(path, &ext, write),
        _ => Ok(false),
    }
}

// ---------------------------------------------------------------------------- lofty (MP3 / OGG / M4A)

fn embed_lofty(path: &Path, ext: &str, write: &TagWrite) -> Result<bool, String> {
    let mut tagged = lofty::read_from_path(path).map_err(|e| format!("无法读取音频标签：{e}"))?;
    if tagged.primary_tag_mut().is_none() {
        let tag_type = tagged.primary_tag_type();
        tagged.insert_tag(lofty::tag::Tag::new(tag_type));
    }
    let tag = tagged.primary_tag_mut().ok_or_else(|| "无法创建音频标签".to_string())?;
    let mut changed = false;

    for (name, value) in &write.fill {
        if value.trim().is_empty() {
            continue;
        }
        if let Some(key) = item_key_for(&normalized_key(name)) {
            if tag.get_string(key).map(str::trim).unwrap_or("").is_empty() && tag.insert_text(key, value.clone()) {
                changed = true;
            }
        }
    }

    // Raw custom keys (KuGou EXTEND/KGHASH/...) only have a home in FLAC Vorbis Comments.
    // For ID3v2/OGG we still write the known standard ones via the mapping above.
    if ext != "flac" {
        for (name, value) in &write.raw {
            if value.trim().is_empty() {
                continue;
            }
            if let Some(key) = item_key_for(&normalized_key(name)) {
                if tag.get_string(key).map(str::trim).unwrap_or("") != value.as_str() && tag.insert_text(key, value.clone()) {
                    changed = true;
                }
            }
        }
    }

    if tag.pictures().is_empty() {
        if let Some(cover) = write.cover.as_deref().filter(|c| !c.is_empty()) {
            if let Some((pic, _)) = build_picture(cover) {
                tag.push_picture(pic);
                changed = true;
            }
        }
    }

    if !changed {
        return Ok(false);
    }
    tagged
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("写入音频标签失败：{e}"))?;
    Ok(true)
}

// ---------------------------------------------------------------------------- FLAC

struct FlacBlocks {
    blocks: Vec<(u8, Vec<u8>)>,
    audio_offset: u64,
}

fn read_flac(path: &Path) -> Result<FlacBlocks, String> {
    let mut f = File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).map_err(|e| format!("FLAC 头部不完整：{e}"))?;
    if &magic != b"fLaC" {
        return Err("不是 FLAC 文件".into());
    }
    let mut blocks = Vec::new();
    loop {
        let mut hdr = [0u8; 4];
        f.read_exact(&mut hdr).map_err(|e| format!("FLAC 元数据块不完整：{e}"))?;
        let last = hdr[0] & 0x80 != 0;
        let ty = hdr[0] & 0x7f;
        let len = u32::from_be_bytes([0, hdr[1], hdr[2], hdr[3]]) as usize;
        if len > 64 * 1024 * 1024 {
            return Err("FLAC 元数据块过大".into());
        }
        let mut data = vec![0u8; len];
        f.read_exact(&mut data).map_err(|e| format!("FLAC 元数据块不完整：{e}"))?;
        blocks.push((ty, data));
        if last {
            break;
        }
    }
    let audio_offset = f.stream_position().map_err(|e| e.to_string())?;
    Ok(FlacBlocks { blocks, audio_offset })
}

struct VorbisComments {
    vendor: Vec<u8>,
    comments: Vec<String>,
}

fn parse_vorbis_comments(data: &[u8]) -> Option<VorbisComments> {
    let mut p = 0usize;
    let vlen = u32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?) as usize;
    p += 4;
    let vendor = data.get(p..p + vlen)?.to_vec();
    p += vlen;
    let count = u32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?) as usize;
    p += 4;
    if count > 100_000 {
        return None;
    }
    let mut comments = Vec::with_capacity(count);
    for _ in 0..count {
        let len = u32::from_le_bytes(data.get(p..p + 4)?.try_into().ok()?) as usize;
        p += 4;
        let raw = data.get(p..p + len)?;
        p += len;
        comments.push(String::from_utf8_lossy(raw).to_string());
    }
    Some(VorbisComments { vendor, comments })
}

pub fn read_flac_comments(path: &Path) -> Vec<(String, String)> {
    let Ok(flac) = read_flac(path) else { return Vec::new() };
    let Some(vc) = flac
        .blocks
        .iter()
        .find(|(ty, _)| *ty == 4)
        .and_then(|(_, data)| parse_vorbis_comments(data))
    else {
        return Vec::new();
    };
    vc.comments
        .iter()
        .filter_map(|c| c.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect()
}

/// Fixes non-standard metadata in files written by ffmpeg or recover from older versions.
/// For FLAC this normalizes the first picture to Front Cover and adds `TRACKNUMBER` /
/// `DISCNUMBER` aliases for legacy `TRACK` / `DISC` comments.
pub fn normalize(path: &Path, ext: &str) -> Result<bool, String> {
    if ext.eq_ignore_ascii_case("flac") {
        embed_flac(path, &TagWrite::default())
    } else {
        Ok(false)
    }
}

fn serialize_vorbis_comments(vc: &VorbisComments) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(vc.vendor.len() as u32).to_le_bytes());
    out.extend_from_slice(&vc.vendor);
    out.extend_from_slice(&(vc.comments.len() as u32).to_le_bytes());
    for c in &vc.comments {
        out.extend_from_slice(&(c.len() as u32).to_le_bytes());
        out.extend_from_slice(c.as_bytes());
    }
    out
}

fn comment_key(entry: &str) -> &str {
    entry.split_once('=').map(|(k, _)| k).unwrap_or(entry)
}

fn comment_value(entry: &str) -> &str {
    entry.split_once('=').map(|(_, v)| v).unwrap_or("")
}

/// Adds a standard (`TRACKNUMBER` / `DISCNUMBER`) alias for KuGou's legacy `TRACK` / `DISC`
/// comment so Windows Explorer and other players show the track number.
fn mirror_numeric_comment(vc: &mut VorbisComments, legacy: &str, standard: &str) {
    let standard_ok = vc.comments.iter().any(|c| {
        normalized_key(comment_key(c)) == standard && !comment_value(c).trim().is_empty()
    });
    if standard_ok {
        return;
    }
    let value = vc.comments.iter().find_map(|c| {
        if normalized_key(comment_key(c)) != legacy {
            return None;
        }
        let raw = comment_value(c).trim();
        let head = raw.split('/').next()?.trim();
        let n: u32 = head.parse().ok()?;
        if n > 0 {
            Some(n.to_string())
        } else {
            None
        }
    });
    if let Some(v) = value {
        vc.comments
            .retain(|c| normalized_key(comment_key(c)) != standard || !comment_value(c).trim().is_empty());
        vc.comments.push(format!("{standard}={v}"));
    }
}

fn flac_picture_block(cover: &[u8]) -> Option<Vec<u8>> {
    let (mime, width, height) = sniff_image(cover)?;
    let mut out = Vec::with_capacity(cover.len() + 64);
    out.extend_from_slice(&3u32.to_be_bytes()); // PictureType::CoverFront
    out.extend_from_slice(&(mime.len() as u32).to_be_bytes());
    out.extend_from_slice(mime.as_bytes());
    // Empty description, matching ffmpeg / Mutagen output; every player accepts it.
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&24u32.to_be_bytes()); // color depth (informational)
    out.extend_from_slice(&0u32.to_be_bytes()); // indexed colors
    out.extend_from_slice(&(cover.len() as u32).to_be_bytes());
    out.extend_from_slice(cover);
    Some(out)
}

/// Rank for the canonical FLAC metadata layout.
///
/// Windows Media Player (Media Foundation) and several hardware players only pick up artwork
/// when the `PICTURE` block sits near the front of the header; keeping it after `VORBIS_COMMENT`
/// and especially after an 8 KiB `PADDING` block makes the cover invisible there.
fn canonical_block_rank(ty: u8) -> u8 {
    match ty {
        0 => 0, // STREAMINFO (always first)
        3 => 1, // SEEKTABLE
        6 => 2, // PICTURE (cover early, like ffmpeg does)
        4 => 3, // VORBIS_COMMENT
        1 => 9, // PADDING last
        _ => 5, // APPLICATION / CUESHEET / …
    }
}

/// Reorders metadata blocks into the canonical layout. Returns `true` when order changed.
fn canonicalize_blocks(blocks: &mut Vec<(u8, Vec<u8>)>) -> bool {
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by_key(|&i| (canonical_block_rank(blocks[i].0), i));
    if order.iter().enumerate().all(|(pos, &i)| pos == i) {
        return false;
    }
    let old = std::mem::take(blocks);
    let mut slots: Vec<Option<(u8, Vec<u8>)>> = old.into_iter().map(Some).collect();
    for i in order {
        if let Some(block) = slots[i].take() {
            blocks.push(block);
        }
    }
    true
}

fn embed_flac(path: &Path, write: &TagWrite) -> Result<bool, String> {
    let mut flac = read_flac(path)?;
    let mut changed = false;

    let mut comment_idx: Option<usize> = None;
    let mut has_picture = false;
    for (i, (ty, data)) in flac.blocks.iter().enumerate() {
        if *ty == 4 {
            comment_idx = Some(i);
        } else if *ty == 6 && !data.is_empty() {
            has_picture = true;
        }
    }

    // Build the desired comment list.
    let mut desired = write.fill.clone();
    desired.extend(write.raw.iter().cloned());
    let has_desired = desired.iter().any(|(_, v)| !v.trim().is_empty());
    let existing_vc = comment_idx.and_then(|i| parse_vorbis_comments(&flac.blocks[i].1));
    if has_desired || existing_vc.is_some() {
        let mut vc = match existing_vc {
            Some(vc) => vc,
            None => VorbisComments { vendor: b"Amber".to_vec(), comments: Vec::new() },
        };
        let before = vc.comments.clone();
        for (name, value) in &desired {
            if value.trim().is_empty() {
                continue;
            }
            let key = normalized_key(name);
            let is_fill = write.fill.iter().any(|(k, _)| normalized_key(k) == key);
            let existing = vc
                .comments
                .iter()
                .find(|c| normalized_key(comment_key(c)) == key)
                .cloned();
            let entry = format!("{key}={value}");
            if is_fill {
                if let Some(old) = existing {
                    let old_val = old.split_once('=').map(|(_, v)| v).unwrap_or("").trim().is_empty();
                    if old_val {
                        vc.comments.retain(|c| normalized_key(comment_key(c)) != key);
                        vc.comments.push(entry);
                    }
                } else {
                    vc.comments.push(entry);
                }
            } else {
                if let Some(old) = existing.as_deref() {
                    if comment_value(old).trim() == value.trim() {
                        continue;
                    }
                }
                vc.comments.retain(|c| normalized_key(comment_key(c)) != key);
                vc.comments.push(entry);
            }
        }
        mirror_numeric_comment(&mut vc, "TRACK", "TRACKNUMBER");
        mirror_numeric_comment(&mut vc, "DISC", "DISCNUMBER");
        if vc.comments != before || comment_idx.is_none() {
            let data = serialize_vorbis_comments(&vc);
            match comment_idx {
                Some(i) => flac.blocks[i].1 = data,
                None => {
                    flac.blocks.push((4, data));
                }
            }
            changed = true;
        }
    }

    if !has_picture {
        if let Some(cover) = write.cover.as_deref().filter(|c| !c.is_empty()) {
            if let Some(block) = flac_picture_block(cover) {
                flac.blocks.push((6, block));
                changed = true;
            }
        }
    }

    // Windows / portable players expect the first picture to be "Front Cover" (type 3);
    // ffmpeg copies MP3/OGG covers as "Other" (type 0), so normalize it here.
    let mut first_picture = true;
    for (ty, data) in flac.blocks.iter_mut() {
        if *ty == 6 && data.len() >= 4 && first_picture {
            first_picture = false;
            if u32::from_be_bytes([data[0], data[1], data[2], data[3]]) != 3 {
                data[0..4].copy_from_slice(&3u32.to_be_bytes());
                changed = true;
            }
        }
    }

    // Keep the canonical block order so every player finds the cover near the header start.
    if canonicalize_blocks(&mut flac.blocks) {
        changed = true;
    }

    if !changed {
        return Ok(false);
    }

    // Write a fresh file: metadata blocks followed by the untouched audio frames.
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(format!(
        ".amber-tags-{}-{}.tmp",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let write_result = (|| -> Result<(), String> {
        let mut src = File::open(path).map_err(|e| format!("无法打开文件：{e}"))?;
        src.seek(SeekFrom::Start(flac.audio_offset)).map_err(|e| e.to_string())?;
        let mut out = BufWriter::new(File::create(&tmp).map_err(|e| format!("无法创建临时文件：{e}"))?);
        out.write_all(b"fLaC").map_err(|e| e.to_string())?;
        let total = flac.blocks.len();
        for (i, (ty, data)) in flac.blocks.iter().enumerate() {
            let last = i + 1 == total;
            let len = data.len();
            if len > 0xFF_FFFF {
                return Err("FLAC 元数据块过大".into());
            }
            let hdr = [
                (if last { 0x80 } else { 0 }) | (ty & 0x7f),
                ((len >> 16) & 0xff) as u8,
                ((len >> 8) & 0xff) as u8,
                (len & 0xff) as u8,
            ];
            out.write_all(&hdr).map_err(|e| e.to_string())?;
            out.write_all(data).map_err(|e| e.to_string())?;
        }
        let mut reader = BufReader::with_capacity(1 << 20, src);
        std::io::copy(&mut reader, &mut out).map_err(|e| format!("写入 FLAC 音频数据失败：{e}"))?;
        out.flush().map_err(|e| e.to_string())?;
        Ok(())
    })();

    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    let tmp_path = PathBuf::from(&tmp);
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("保存 FLAC 标签失败：{e}"));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_flac(path: &Path) {
        // fLaC + STREAMINFO placeholder (34 bytes) + tiny fake frame payload.
        let mut out = Vec::new();
        out.extend_from_slice(b"fLaC");
        out.extend_from_slice(&[0x80, 0x00, 0x00, 0x22]);
        out.extend_from_slice(&[0u8; 34]);
        out.extend_from_slice(b"fLaCdummy-audio-frames");
        fs::write(path, out).unwrap();
    }

    #[test]
    fn flac_adds_raw_tags_and_cover_once() {
        let dir = std::env::temp_dir().join(format!("amber-tags-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("test.flac");
        minimal_flac(&p);
        let jpeg = [0xFFu8, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0xFF, 0xD9];
        let write = TagWrite {
            fill: vec![("TITLE".into(), "歌".into())],
            raw: vec![
                ("EXTEND".into(), "{\"MIXSONGID\":\"1\"}".into()),
                ("KGHASH".into(), "ABCD".into()),
                ("TRACK".into(), "3".into()),
                ("QUALITY".into(), "flac".into()),
            ],
            cover: Some(jpeg.to_vec()),
        };
        assert!(embed(&p, "flac", &write).unwrap());
        // Second call must be a no-op (no duplicate comments / pictures).
        assert!(!embed(&p, "flac", &write).unwrap());

        let parsed = read_flac(&p).unwrap();
        let comments = parse_vorbis_comments(&parsed.blocks.iter().find(|(t, _)| *t == 4).unwrap().1).unwrap();
        let keys: Vec<String> = comments.comments.iter().map(|c| comment_key(c).to_string()).collect();
        for k in ["TITLE", "EXTEND", "KGHASH", "TRACK", "QUALITY"] {
            assert_eq!(keys.iter().filter(|x| x.as_str() == k).count(), 1, "key {k}: {keys:?}");
        }
        // KuGou's legacy TRACK comment is mirrored to the standard TRACKNUMBER field.
        let tracknumber = comments.comments.iter().find(|c| comment_key(c) == "TRACKNUMBER");
        assert_eq!(tracknumber.map(|c| comment_value(c)), Some("3"));
        let picture = parsed.blocks.iter().find(|(t, _)| *t == 6).unwrap();
        assert_eq!(u32::from_be_bytes(picture.1[0..4].try_into().unwrap()), 3);
        assert_eq!(parsed.blocks.iter().filter(|(t, _)| *t == 6).count(), 1);
        // Canonical layout: STREAMINFO, PICTURE, VORBIS_COMMENT — cover is right after the header.
        let types: Vec<u8> = parsed.blocks.iter().map(|(t, _)| *t).collect();
        assert_eq!(types, vec![0, 6, 4]);
        // Audio payload is preserved after the metadata blocks.
        let mut f = File::open(&p).unwrap();
        f.seek(SeekFrom::Start(parsed.audio_offset)).unwrap();
        let mut tail = Vec::new();
        f.read_to_end(&mut tail).unwrap();
        assert_eq!(&tail, b"fLaCdummy-audio-frames");
        let _ = fs::remove_dir_all(&dir);
    }

    fn push_block(out: &mut Vec<u8>, last: bool, ty: u8, data: &[u8]) {
        let len = data.len();
        out.push((if last { 0x80 } else { 0 }) | ty);
        out.extend_from_slice(&[(len >> 16) as u8, (len >> 8) as u8, len as u8]);
        out.extend_from_slice(data);
    }

    #[test]
    fn flac_moves_trailing_cover_before_comment_and_padding() {
        let dir = std::env::temp_dir().join(format!("amber-tags-order-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("order.flac");
        let jpeg = [0xFFu8, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, 0xFF, 0xD9];
        let vc = serialize_vorbis_comments(&VorbisComments {
            vendor: b"Amber".to_vec(),
            comments: vec!["TITLE=歌".into(), "TRACK=3".into()],
        });
        let pic = flac_picture_block(&jpeg).unwrap();
        let mut out = Vec::new();
        out.extend_from_slice(b"fLaC");
        push_block(&mut out, false, 0, &[0u8; 34]);
        push_block(&mut out, false, 4, &vc);
        push_block(&mut out, false, 1, &vec![0u8; 8192]);
        push_block(&mut out, true, 6, &pic);
        out.extend_from_slice(b"fLaCdummy-audio-frames");
        fs::write(&p, out).unwrap();

        // Old layout: PICTURE after VORBIS_COMMENT + PADDING -> must be rewritten in canonical order.
        assert!(normalize(&p, "flac").unwrap());
        // Second pass must be a no-op.
        assert!(!normalize(&p, "flac").unwrap());
        let parsed = read_flac(&p).unwrap();
        let types: Vec<u8> = parsed.blocks.iter().map(|(t, _)| *t).collect();
        assert_eq!(types, vec![0, 6, 4, 1]);
        // Legacy TRACK is still mirrored to TRACKNUMBER.
        let comments = parse_vorbis_comments(&parsed.blocks[2].1).unwrap();
        assert!(comments.comments.iter().any(|c| c == "TRACKNUMBER=3"));
        let _ = fs::remove_dir_all(&dir);
    }
}
