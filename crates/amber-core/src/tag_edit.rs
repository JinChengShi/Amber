//! Batch tag editor ("MusicTag"-style): read and write embedded metadata for audio files.
//!
//! Only plain (non-encrypted) audio files are editable; library index rows are refreshed after
//! a successful write so albums / artists / search reflect the new tags immediately.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use base64::Engine;
use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::items::Timestamp;
use lofty::tag::{ItemKey, Tag, TagType};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::db::Db;
use crate::scanner::AUDIO_EXTENSIONS;

/// Editable tag fields. Numeric fields stay as strings so the UI can show an empty input when
/// a tag is missing and apply partial batch edits cleanly.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TagFields {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub album_artist: String,
    #[serde(default)]
    pub composer: String,
    #[serde(default)]
    pub lyricist: String,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub track_no: String,
    #[serde(default)]
    pub disc_no: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub lyrics: String,
}

impl TagFields {
    pub fn trimmed(&self) -> TagFields {
        TagFields {
            title: self.title.trim().to_string(),
            artist: self.artist.trim().to_string(),
            album: self.album.trim().to_string(),
            album_artist: self.album_artist.trim().to_string(),
            composer: self.composer.trim().to_string(),
            lyricist: self.lyricist.trim().to_string(),
            year: self.year.trim().to_string(),
            track_no: self.track_no.trim().to_string(),
            disc_no: self.disc_no.trim().to_string(),
            genre: self.genre.trim().to_string(),
            comment: self.comment.trim().to_string(),
            lyrics: self.lyrics.trim().to_string(),
        }
    }
}

/// Cover art change requested for a file. `action` is `set` (use `file`) or `remove`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCoverEdit {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagFileInfo {
    pub path: String,
    pub filename: String,
    pub dir: String,
    /// Uppercase container format, e.g. MP3 / FLAC.
    pub format: String,
    /// Tag container currently present (ID3v2 / Vorbis Comment / ...), or "—" when untagged.
    pub tag_format: String,
    pub duration_ms: i64,
    pub has_cover: bool,
    pub fields: TagFields,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagReadResult {
    pub path: String,
    pub ok: bool,
    pub error: Option<String>,
    pub info: Option<TagFileInfo>,
    /// True when the library index already has a row for this path.
    #[serde(default)]
    pub in_library: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagWriteItem {
    pub path: String,
    pub fields: TagFields,
    #[serde(default)]
    pub cover: Option<TagCoverEdit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagWriteResult {
    pub path: String,
    pub ok: bool,
    pub error: Option<String>,
    pub info: Option<TagFileInfo>,
    /// True when the library row was refreshed with the new tags.
    #[serde(default)]
    pub library_updated: bool,
}

fn clean_str(s: &str) -> String {
    s.trim().trim_matches('\0').trim().to_string()
}

fn format_label(ext: &str) -> String {
    match ext {
        "wave" => "WAV".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

fn tag_type_label(t: TagType) -> &'static str {
    match t {
        TagType::Id3v1 => "ID3v1",
        TagType::Id3v2 => "ID3v2",
        TagType::Ape => "APE",
        TagType::VorbisComments => "Vorbis Comment",
        TagType::Mp4Ilst => "MP4 ilst",
        TagType::RiffInfo => "RIFF INFO",
        TagType::AiffText => "AIFF Text",
        TagType::DffText => "DFF Text",
        TagType::Lyrics3 => "Lyrics3",
        TagType::Lyrics3v2 => "Lyrics3v2",
        _ => "其他标签",
    }
}

fn is_editable_extension(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    AUDIO_EXTENSIONS.contains(&ext.as_str())
}

fn ensure_editable(path: &Path) -> Result<String, String> {
    if crate::unlock::is_encrypted_path(path) {
        return Err("加密音频不支持直接写入标签，请先解锁导出为普通音频".into());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!("不支持编辑此格式的标签：{}", if ext.is_empty() { "(无扩展名)" } else { &ext }));
    }
    if !path.is_file() {
        return Err("文件不存在或无法访问".into());
    }
    Ok(ext)
}

/// Expands files and folders into a de-duplicated, sorted list of editable audio files.
pub fn collect_audio_files(inputs: &[String]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    let push = |p: PathBuf, out: &mut Vec<String>, seen: &mut HashSet<String>| {
        if !is_editable_extension(&p) || crate::unlock::is_encrypted_path(&p) {
            return;
        }
        let s = p.to_string_lossy().to_string();
        if seen.insert(s.clone()) {
            out.push(s);
        }
    };
    for raw in inputs {
        let p = PathBuf::from(raw.trim().trim_matches('"'));
        if p.is_dir() {
            for entry in WalkDir::new(&p).follow_links(false).into_iter().flatten() {
                if entry.file_type().is_file() {
                    push(entry.path().to_path_buf(), &mut out, &mut seen);
                }
            }
        } else if p.is_file() {
            push(p, &mut out, &mut seen);
        }
    }
    out
}

fn fields_from_tag(tag: &Tag) -> TagFields {
    let s = |v: Option<&str>| clean_str(v.unwrap_or(""));
    let year = tag
        .date()
        .map(|d| d.year.to_string())
        .or_else(|| {
            tag.get_string(ItemKey::Year).and_then(|v| {
                let t = v.trim();
                if t.len() >= 4 && t[..4].chars().all(|c| c.is_ascii_digit()) {
                    Some(t[..4].to_string())
                } else {
                    None
                }
            })
        })
        .map(|v| clean_str(&v))
        .unwrap_or_default();
    TagFields {
        title: clean_str(&tag.title().unwrap_or_default()),
        artist: clean_str(&tag.artist().unwrap_or_default()),
        album: clean_str(&tag.album().unwrap_or_default()),
        album_artist: s(tag.get_string(ItemKey::AlbumArtist)),
        composer: s(tag.get_string(ItemKey::Composer)),
        lyricist: s(tag.get_string(ItemKey::Lyricist)),
        year,
        track_no: tag.track().map(|n| n.to_string()).unwrap_or_default(),
        disc_no: tag.disk().map(|n| n.to_string()).unwrap_or_default(),
        genre: clean_str(&tag.genre().unwrap_or_default()),
        comment: clean_str(&tag.comment().unwrap_or_default()),
        lyrics: lyrics_from_tag(tag),
    }
}

/// Reads all editable tags and basic properties for one audio file.
pub fn read_file(path: &Path) -> Result<TagFileInfo, String> {
    let ext = ensure_editable(path)?;
    let tagged = lofty::read_from_path(path).map_err(|e| format!("无法解析音频标签：{e}"))?;
    let props = tagged.properties();
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let fields = tag.map(fields_from_tag).unwrap_or_default();
    let has_cover = tag.map(|t| !t.pictures().is_empty()).unwrap_or(false);
    let tag_format = tag
        .map(|t| tag_type_label(t.tag_type()).to_string())
        .unwrap_or_else(|| "—".into());
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let dir = path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(TagFileInfo {
        path: path.to_string_lossy().to_string(),
        filename,
        dir,
        format: format_label(&ext),
        tag_format,
        duration_ms: props.duration().as_millis() as i64,
        has_cover,
        fields,
    })
}

fn parse_u32_field(label: &str, raw: &str) -> Result<Option<u32>, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(None);
    }
    // Accept "3", "03", "3/12" — the total part is ignored (kept by the tag if needed).
    let head = t.split('/').next().unwrap_or("").trim();
    let n: u32 = head
        .parse()
        .map_err(|_| format!("{label}应为数字，例如 1 或 3/12"))?;
    if n == 0 {
        Ok(None)
    } else {
        Ok(Some(n))
    }
}

fn parse_year(raw: &str) -> Result<Option<u16>, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let head: String = t.chars().take(4).collect();
    if head.len() != 4 || !head.chars().all(|c| c.is_ascii_digit()) {
        return Err("年份应为 4 位数字，例如 2024".into());
    }
    let year: u16 = head.parse().map_err(|_| "年份应为 4 位数字，例如 2024".to_string())?;
    if year == 0 {
        Ok(None)
    } else {
        Ok(Some(year))
    }
}

/// Reads embedded lyrics from either the generic `Lyrics` key (Vorbis / MP4 / APE) or the
/// ID3v2 `USLT` frame mapped as `UnsyncLyrics`.
fn lyrics_from_tag(tag: &Tag) -> String {
    for key in [ItemKey::Lyrics, ItemKey::UnsyncLyrics] {
        if let Some(v) = tag.get_string(key) {
            let c = clean_str(v);
            if !c.is_empty() {
                return c;
            }
        }
    }
    String::new()
}

/// Writes embedded lyrics using the key the tag format supports; ID3v2 only accepts `UnsyncLyrics`
/// (USLT), while Vorbis comments / MP4 / APE use `Lyrics`.
fn set_lyrics(tag: &mut Tag, value: &str) {
    let v = value.trim();
    tag.remove_key(ItemKey::Lyrics);
    tag.remove_key(ItemKey::UnsyncLyrics);
    if v.is_empty() {
        return;
    }
    if tag.tag_type() == TagType::Id3v2 {
        tag.insert_text(ItemKey::UnsyncLyrics, v.to_string());
    } else if !tag.insert_text(ItemKey::Lyrics, v.to_string()) {
        tag.insert_text(ItemKey::UnsyncLyrics, v.to_string());
    }
}

fn set_text(tag: &mut Tag, key: ItemKey, value: &str) {
    let v = value.trim();
    if v.is_empty() {
        tag.remove_key(key);
    } else {
        tag.insert_text(key, v.to_string());
    }
}

fn remove_all_pictures(tag: &mut Tag) {
    let types: HashSet<PictureType> = tag.pictures().iter().map(|p| p.pic_type()).collect();
    for t in types {
        tag.remove_picture_type(t);
    }
}

fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.len() >= 6 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

fn apply_cover(tag: &mut Tag, edit: &TagCoverEdit) -> Result<(), String> {
    match edit.action.as_str() {
        "" | "keep" => Ok(()),
        "remove" => {
            remove_all_pictures(tag);
            Ok(())
        }
        "set" => {
            let file = edit
                .file
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "没有选择封面图片".to_string())?;
            let bytes = std::fs::read(file).map_err(|e| format!("无法读取封面图片：{e}"))?;
            if bytes.is_empty() || bytes.len() > 12_000_000 {
                return Err("封面图片为空或超过 12MB".into());
            }
            let mime = sniff_image_mime(&bytes)
                .ok_or_else(|| "封面图片需为 JPG / PNG / WebP / GIF / BMP".to_string())?;
            let picture = Picture::unchecked(bytes)
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::from_str(mime))
                .description("Cover")
                .build();
            // Replace any existing art so viewers always see the newly chosen front cover.
            remove_all_pictures(tag);
            tag.push_picture(picture);
            Ok(())
        }
        other => Err(format!("未知的封面操作：{other}")),
    }
}

/// Writes the given tag fields (and optional cover change) into the file, then re-reads it.
pub fn write_file(path: &Path, fields: &TagFields, cover: Option<&TagCoverEdit>) -> Result<TagFileInfo, String> {
    let ext = ensure_editable(path)?;
    let fields = fields.trimmed();

    // Validate numeric fields before touching the file so a typo never leaves a half-written tag.
    let year = parse_year(&fields.year)?;
    let track_no = parse_u32_field("音轨号", &fields.track_no)?;
    let disc_no = parse_u32_field("碟号", &fields.disc_no)?;

    let mut tagged = lofty::read_from_path(path).map_err(|e| format!("无法解析音频标签：{e}"))?;
    let primary_type = tagged.primary_tag_type();
    if tagged.primary_tag_mut().is_none() {
        tagged.insert_tag(Tag::new(primary_type));
    }
    let tag = tagged
        .primary_tag_mut()
        .ok_or_else(|| "无法在该文件上创建标签".to_string())?;

    set_text(tag, ItemKey::TrackTitle, &fields.title);
    set_text(tag, ItemKey::TrackArtist, &fields.artist);
    set_text(tag, ItemKey::AlbumTitle, &fields.album);
    set_text(tag, ItemKey::AlbumArtist, &fields.album_artist);
    set_text(tag, ItemKey::Composer, &fields.composer);
    set_text(tag, ItemKey::Lyricist, &fields.lyricist);
    set_text(tag, ItemKey::Genre, &fields.genre);
    set_text(tag, ItemKey::Comment, &fields.comment);
    set_lyrics(tag, &fields.lyrics);

    match year {
        Some(y) => tag.set_date(Timestamp {
            year: y,
            month: None,
            day: None,
            hour: None,
            minute: None,
            second: None,
        }),
        None => {
            tag.remove_date();
            tag.remove_key(ItemKey::Year);
        }
    }
    match track_no {
        Some(n) => tag.set_track(n),
        None => tag.remove_track(),
    }
    match disc_no {
        Some(n) => tag.set_disk(n),
        None => tag.remove_disk(),
    }
    if let Some(c) = cover {
        apply_cover(tag, c)?;
    }

    tagged
        .save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("写入标签失败：{e}"))?;
    let _ = ext;
    read_file(path)
}

/// Returns a data URL for an image file (used for cover previews / picking a new cover).
pub fn image_data_url(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("无法读取图片：{e}"))?;
    if bytes.len() > 12_000_000 {
        return Err("图片超过 12MB".into());
    }
    let mime = sniff_image_mime(&bytes).ok_or_else(|| "仅支持 JPG / PNG / WebP / GIF / BMP 图片".to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{mime};base64,{b64}"))
}

/// Returns the first embedded cover art of a file as a data URL.
pub fn embedded_cover_data_url(path: &Path) -> Option<String> {
    if crate::unlock::is_encrypted_path(path) {
        return None;
    }
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let pic = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first())?;
    let data = pic.data();
    if data.is_empty() || data.len() > 12_000_000 {
        return None;
    }
    let mime = pic
        .mime_type()
        .map(|m| m.as_str().to_string())
        .or_else(|| sniff_image_mime(data).map(|s| s.to_string()))
        .unwrap_or_else(|| "image/jpeg".to_string());
    let b64 = base64::engine::general_purpose::STANDARD.encode(data);
    Some(format!("data:{mime};base64,{b64}"))
}

/// Returns the raw bytes (and MIME) of the first embedded cover picture, used by the library
/// doctor to snapshot the original cover before replacing it.
pub fn embedded_cover_bytes(path: &Path) -> Option<(Vec<u8>, String)> {
    if crate::unlock::is_encrypted_path(path) {
        return None;
    }
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let pic = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first())?;
    let data = pic.data();
    if data.is_empty() || data.len() > 12_000_000 {
        return None;
    }
    let mime = pic
        .mime_type()
        .map(|m| m.as_str().to_string())
        .or_else(|| sniff_image_mime(data).map(|s| s.to_string()))
        .unwrap_or_else(|| "image/jpeg".to_string());
    Some((data.to_vec(), mime))
}

/// Re-reads one file after a tag write and refreshes its library row (if it is indexed).
/// Returns `true` when a row was updated.
pub fn sync_library_track(db: &Db, path: &Path) -> Result<bool, String> {
    crate::scanner::refresh_track(db, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "amber-tag-{}-{}-{}",
            name,
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// Minimal 16-bit mono PCM WAV (silence).
    fn write_wav(path: &Path, seconds: f32) {
        let rate: u32 = 8000;
        let samples = (rate as f32 * seconds) as u32;
        let data_len = samples * 2;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data_len).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 2).to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data_len.to_le_bytes());
        b.extend_from_slice(&vec![0u8; data_len as usize]);
        std::fs::write(path, b).unwrap();
    }

    fn jpeg_stub() -> Vec<u8> {
        // Minimal JPEG-like byte blob (only the SOI marker is needed for MIME sniffing).
        vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01]
    }

    #[test]
    fn parse_numeric_helpers() {
        assert_eq!(parse_year("2024").unwrap(), Some(2024));
        assert_eq!(parse_year("2024-05-01").unwrap(), Some(2024));
        assert_eq!(parse_year("").unwrap(), None);
        assert!(parse_year("abcd").is_err());
        assert_eq!(parse_u32_field("音轨号", "03").unwrap(), Some(3));
        assert_eq!(parse_u32_field("音轨号", "3/12").unwrap(), Some(3));
        assert_eq!(parse_u32_field("音轨号", "").unwrap(), None);
        assert_eq!(parse_u32_field("音轨号", "0").unwrap(), None);
        assert!(parse_u32_field("音轨号", "x").is_err());
    }

    #[test]
    fn collect_expands_folders_and_skips_encrypted() {
        let dir = tmp_dir("collect");
        let sub = dir.join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("a.mp3"), b"x").unwrap();
        std::fs::write(sub.join("b.FLAC"), b"x").unwrap();
        std::fs::write(sub.join("c.ncm"), b"x").unwrap();
        std::fs::write(sub.join("notes.txt"), b"x").unwrap();
        let got = collect_audio_files(&[dir.to_string_lossy().to_string(), sub.join("b.FLAC").to_string_lossy().to_string()]);
        assert_eq!(got.len(), 2, "dedupe + skip encrypted/txt: {got:?}");
        assert!(got.iter().any(|p| p.ends_with("a.mp3")));
        assert!(got.iter().any(|p| p.ends_with("b.FLAC")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_refreshes_library_row() {
        use std::sync::atomic::AtomicBool;
        let dir = tmp_dir("library");
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        let wav = music.join("song.wav");
        write_wav(&wav, 0.2);
        let db = Db::open(&dir.join("data")).unwrap();
        let root = music.to_string_lossy().to_string();
        db.add_scan_root(&root).unwrap();
        let res = crate::scanner::scan_library(&db, &[root.clone()], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(res.added, 1);
        let before = db.list_tracks(&crate::models::TrackQuery::default()).unwrap();
        assert_eq!(before.len(), 1);

        let mut fields = read_file(&wav).unwrap().fields;
        fields.title = "新标题".into();
        fields.artist = "新艺人".into();
        fields.album = "新专辑".into();
        fields.album_artist = "新专辑艺人".into();
        fields.year = "2024".into();
        fields.genre = "Rock".into();
        write_file(&wav, &fields, None).unwrap();

        assert!(sync_library_track(&db, &wav).unwrap());
        let after = db.track_by_id(before[0].id).unwrap().unwrap();
        assert_eq!(after.title, "新标题");
        assert_eq!(after.artist, "新艺人");
        assert_eq!(after.album, "新专辑");
        assert_eq!(after.album_artist, "新专辑艺人");
        assert_eq!(after.year, 2024);
        assert_eq!(after.genre, "Rock");

        // A file that is not in the library is reported as not synced.
        let other = dir.join("other.wav");
        write_wav(&other, 0.1);
        assert!(!sync_library_track(&db, &other).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_and_read_tags_roundtrip() {
        let dir = tmp_dir("roundtrip");
        let wav = dir.join("song.wav");
        write_wav(&wav, 0.2);
        let cover = dir.join("cover.jpg");
        std::fs::write(&cover, jpeg_stub()).unwrap();

        let fields = TagFields {
            title: " 夜曲 ".into(),
            artist: "周杰伦".into(),
            album: "十一月的萧邦".into(),
            album_artist: "Jay".into(),
            composer: "作曲人".into(),
            lyricist: "作词人".into(),
            year: "2005".into(),
            track_no: "03".into(),
            disc_no: "1".into(),
            genre: "Pop".into(),
            comment: "备注".into(),
            lyrics: "[00:00.00]歌词".into(),
        };
        let info = write_file(
            &wav,
            &fields,
            Some(&TagCoverEdit {
                action: "set".into(),
                file: Some(cover.to_string_lossy().to_string()),
            }),
        )
        .unwrap();
        assert_eq!(info.fields.title, "夜曲");
        assert_eq!(info.fields.artist, "周杰伦");
        assert_eq!(info.fields.year, "2005");
        assert_eq!(info.fields.track_no, "3");
        assert_eq!(info.fields.disc_no, "1");
        assert_eq!(info.fields.lyrics, "[00:00.00]歌词");
        assert_eq!(info.fields.comment, "备注");
        assert!(info.has_cover);

        let reread = read_file(&wav).unwrap();
        assert_eq!(reread.fields, info.fields);

        // Removing the cover and clearing fields works too.
        let mut cleared = info.fields.clone();
        cleared.comment = String::new();
        cleared.year = String::new();
        let info2 = write_file(
            &wav,
            &cleared,
            Some(&TagCoverEdit {
                action: "remove".into(),
                file: None,
            }),
        )
        .unwrap();
        assert_eq!(info2.fields.comment, "");
        assert_eq!(info2.fields.year, "");
        assert!(!info2.has_cover);
        assert!(embedded_cover_data_url(&wav).is_none());

        // A bad numeric value must fail before writing.
        let mut bad = info2.fields.clone();
        bad.year = "20xx".into();
        assert!(write_file(&wav, &bad, None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
