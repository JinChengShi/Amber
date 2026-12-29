//! Tag / cover enrichment for freshly decoded encrypted audio.
//!
//! * NCM already carries the cover frame and tags in its container.
//! * KGG only embeds TITLE / ALBUM / ARTIST in the FLAC stream; the rest of KuGou's tags
//!   (`EXTEND`, `KGHASH`, `TRACK`, `QUALITY`) and the album cover come from the local KuGou
//!   database / cover cache / public metadata endpoints.
//! * QQ Music `mgg` / `mflac` and KuWo `kwm` files carry no artwork; covers are looked up by the
//!   QQ Music media id (musicex footer) or by a strict title + artist search.
//!
//! Everything is best-effort: when offline (or a lookup fails) the decode still succeeds, just
//! without the extra tags / cover. Source files stay read-only.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{Map, Value};

use super::kugou_db::KugouTrackMeta;
use super::tags::{self, TagWrite};
use super::Kind;

#[derive(Debug, Clone, Default)]
pub struct EnrichHints {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Cover bytes already available from the container (NCM).
    pub cover: Option<Vec<u8>>,
    /// QQ Music media mid from a musicex footer.
    pub qq_mid: Option<String>,
    /// KuGou library metadata from the local database (KGG only).
    pub kugou: Option<KugouTrackMeta>,
}

#[derive(Default)]
struct ExistingTags {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    track: Option<String>,
    disc: Option<String>,
    has_picture: bool,
}

fn clean_opt(v: Option<&str>) -> Option<String> {
    v.map(|s| s.trim().trim_matches(char::from(0)).trim().to_string()).filter(|s| !s.is_empty())
}

/// Parses a positive track/disc number (`3`, `03`, `3/12`) and drops zeros.
fn parse_positive(v: Option<&str>) -> Option<String> {
    let raw = v?.trim();
    let head = raw.split('/').next()?.trim();
    let n: u32 = head.parse().ok()?;
    if n > 0 {
        Some(n.to_string())
    } else {
        None
    }
}

fn read_existing(path: &Path, ext: &str) -> ExistingTags {
    use lofty::file::TaggedFileExt;
    use lofty::prelude::Accessor;
    use lofty::tag::ItemKey;
    let mut out = ExistingTags::default();
    if let Ok(tagged) = lofty::read_from_path(path) {
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            out.title = clean_opt(tag.title().as_deref());
            out.artist = clean_opt(tag.artist().as_deref());
            out.album = clean_opt(tag.album().as_deref());
            out.track = parse_positive(tag.get_string(ItemKey::TrackNumber));
            out.disc = parse_positive(tag.get_string(ItemKey::DiscNumber));
            out.has_picture = tag.pictures().iter().any(|p| !p.data().is_empty());
        }
    }
    if ext.eq_ignore_ascii_case("flac") {
        let comments = tags::read_flac_comments(path);
        let get = |names: &[&str]| -> Option<String> {
            comments.iter().find_map(|(k, v)| {
                let ku = k.trim().to_ascii_uppercase();
                if names.iter().any(|n| *n == ku) && !v.trim().is_empty() {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
        };
        if let Some(v) = get(&["TITLE"]) {
            out.title = Some(v);
        }
        if let Some(v) = get(&["ARTIST"]) {
            out.artist = Some(v);
        }
        if let Some(v) = get(&["ALBUM"]) {
            out.album = Some(v);
        }
        let track = get(&["TRACKNUMBER"]).or_else(|| get(&["TRACK"]));
        out.track = parse_positive(track.as_deref());
        let disc = get(&["DISCNUMBER"]).or_else(|| get(&["DISC"]));
        out.disc = parse_positive(disc.as_deref());
        if !out.has_picture {
            // Some minimal FLAC readers do not populate pictures from the comment mapping.
            use std::io::{Read, Seek, SeekFrom};
            if let Ok(mut f) = std::fs::File::open(path) {
                let mut magic = [0u8; 4];
                if f.read_exact(&mut magic).is_ok() && &magic == b"fLaC" {
                    loop {
                        let mut hdr = [0u8; 4];
                        if f.read_exact(&mut hdr).is_err() {
                            break;
                        }
                        let last = hdr[0] & 0x80 != 0;
                        let ty = hdr[0] & 0x7f;
                        let len = u32::from_be_bytes([0, hdr[1], hdr[2], hdr[3]]) as u64;
                        if ty == 6 && len >= 4 {
                            out.has_picture = true;
                            break;
                        }
                        if last || f.seek(SeekFrom::Current(len as i64)).is_err() {
                            break;
                        }
                    }
                }
            }
        }
    }
    out
}

fn client() -> Option<&'static reqwest::blocking::Client> {
    static CLIENT: OnceLock<Option<reqwest::blocking::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(8))
                .connect_timeout(Duration::from_secs(3))
                .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Safari/537.36")
                .build()
                .ok()
        })
        .as_ref()
}

fn get_json(url: &str, referer: &str) -> Option<Value> {
    let resp = client()?
        .get(url)
        .header("Referer", referer)
        .send()
        .ok()?
        .error_for_status()
        .ok()?;
    resp.json::<Value>().ok()
}

fn download_image(url: &str, referer: &str) -> Option<Vec<u8>> {
    let c = client()?;
    let mut candidates = vec![url.to_string()];
    if let Some(rest) = url.strip_prefix("https://") {
        candidates.push(format!("http://{rest}"));
    } else if let Some(rest) = url.strip_prefix("http://") {
        candidates.push(format!("https://{rest}"));
    }
    for u in candidates {
        let Ok(resp) = c.get(&u).header("Referer", referer).send() else { continue };
        if !resp.status().is_success() {
            continue;
        }
        if let Some(len) = resp.content_length() {
            if len > 12 * 1024 * 1024 {
                continue;
            }
        }
        let Ok(bytes) = resp.bytes() else { continue };
        if bytes.len() >= 256 && tags::sniff_image(&bytes).is_some() {
            return Some(bytes.to_vec());
        }
    }
    None
}

fn encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

fn norm(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .filter(|c| c.is_alphanumeric())
        .collect()
}

// ---------------------------------------------------------------------------- QQ Music covers

const QQ_REFERER: &str = "https://y.qq.com/";

fn qq_cover_from_album(album_mid: &str) -> Option<Vec<u8>> {
    let mid = album_mid.trim();
    if mid.is_empty() || !mid.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let url = format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{mid}.jpg");
    download_image(&url, QQ_REFERER)
}

#[derive(Debug, Clone, Default)]
struct QqMatch {
    album_mid: String,
    track: Option<String>,
    disc: Option<String>,
}

fn qq_num(v: Option<&Value>) -> Option<String> {
    let n = v.and_then(|x| x.as_i64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())))?;
    if n > 0 {
        Some(n.to_string())
    } else {
        None
    }
}

fn qq_meta_by_mid(song_mid: &str) -> Option<QqMatch> {
    let mid = song_mid.trim();
    if mid.is_empty() || !mid.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let url = format!(
        "https://c.y.qq.com/v8/fcg-bin/fcg_play_single_song.fcg?songmid={mid}&format=json&platform=yqq.json"
    );
    let v = get_json(&url, QQ_REFERER)?;
    let s = v.get("data")?.as_array()?.first()?;
    let album_mid = s.get("album")?.get("mid")?.as_str()?.trim().to_string();
    if album_mid.is_empty() {
        return None;
    }
    Some(QqMatch {
        album_mid,
        track: qq_num(s.get("index_album")),
        disc: qq_num(s.get("index_cd")),
    })
}

fn pick_qq_match(list: &[Value], title: &str, artist: Option<&str>, album: Option<&str>) -> Option<QqMatch> {
    let want_title = norm(title);
    if want_title.is_empty() {
        return None;
    }
    let want_artist = artist.map(norm).filter(|s| !s.is_empty());
    let want_album = album.map(norm).filter(|s| !s.is_empty());
    let mut best: Option<(i32, QqMatch)> = None;
    for item in list {
        let ititle = norm(item.get("title").and_then(|v| v.as_str()).unwrap_or(""));
        if ititle.is_empty() {
            continue;
        }
        let title_score = if ititle == want_title {
            2
        } else if ititle.contains(&want_title) || want_title.contains(&ititle) {
            1
        } else {
            continue;
        };
        let artists: Vec<String> = item
            .get("singer")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("name").and_then(|v| v.as_str()))
                    .map(norm)
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let artist_score = match want_artist.as_deref() {
            None => 1,
            Some(wa) => {
                if artists.iter().any(|a| a == wa) {
                    2
                } else if artists.iter().any(|a| a.contains(wa) || wa.contains(a.as_str())) {
                    1
                } else {
                    0
                }
            }
        };
        if want_artist.is_some() && artist_score == 0 {
            continue;
        }
        let album_mid = item
            .get("album")
            .and_then(|a| a.get("mid"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if album_mid.is_empty() {
            continue;
        }
        let album_match = want_album
            .as_deref()
            .map(|wa| {
                let got = norm(item.get("album").and_then(|a| a.get("name")).and_then(|v| v.as_str()).unwrap_or(""));
                got == wa
            })
            .unwrap_or(false);
        let score = title_score * 100 + artist_score * 40 + if album_match { 20 } else { 0 };
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((
                score,
                QqMatch {
                    album_mid: album_mid.to_string(),
                    track: qq_num(item.get("index_album")),
                    disc: qq_num(item.get("index_cd")),
                },
            ));
        }
    }
    best.map(|(_, m)| m)
}

fn qq_search_match(title: &str, artist: &str, album: Option<&str>) -> Option<QqMatch> {
    let q = format!("{} {}", title.trim(), artist.trim());
    let url = format!(
        "https://c.y.qq.com/soso/fcgi-bin/client_search_cp?w={}&format=json&p=1&n=8&cr=1&new_json=1",
        encode_query(q.trim())
    );
    let v = get_json(&url, QQ_REFERER)?;
    let list = v.get("data")?.get("song")?.get("list")?.as_array()?;
    pick_qq_match(list, title, Some(artist), album)
}

// ---------------------------------------------------------------------------- KuGou covers

fn kugou_local_cover(meta: &KugouTrackMeta) -> Option<Vec<u8>> {
    let album_id = meta.album_id?;
    let appdata = std::env::var("APPDATA").ok()?;
    let root = PathBuf::from(appdata).join("KuGou8").join("ImagesCache").join("AlbumImg");
    let mut dirs = vec![root.join(album_id.to_string())];
    if let Some(album) = meta.album.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        dirs.push(root.join(format!("{album}_{album_id}")));
    }
    let mut best: Option<(u64, PathBuf)> = None;
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&dir).max_depth(4).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            let ext = entry.path().extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
                continue;
            }
            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if best.as_ref().map(|(l, _)| len > *l).unwrap_or(true) {
                best = Some((len, entry.path().to_path_buf()));
            }
        }
        if best.is_some() {
            break;
        }
    }
    let (_, path) = best?;
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() >= 256 && tags::sniff_image(&bytes).is_some() {
        Some(bytes)
    } else {
        None
    }
}

fn kugou_cover(meta: &KugouTrackMeta) -> Option<Vec<u8>> {
    // 1) Cover URL cached in the KuGou database.
    if let Some(url) = meta.cover_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let url = url.replace("{size}", "480");
        if let Some(bytes) = download_image(&url, "https://www.kugou.com/") {
            return Some(bytes);
        }
    }
    // 2) Public song info endpoint (works with either the plaintext hash or the encrypted hash).
    for hash in [meta.file_hash.as_deref(), meta.encrypted_hash.as_deref()].into_iter().flatten() {
        let hash = hash.trim();
        if hash.is_empty() {
            continue;
        }
        let url = format!("https://m.kugou.com/app/i/getSongInfo.php?cmd=playInfo&hash={hash}");
        let Some(v) = get_json(&url, "https://www.kugou.com/") else { continue };
        let candidate = v
            .get("album_img")
            .or_else(|| v.get("union_cover"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                v.get("data")
                    .and_then(|d| d.get("album_img").or_else(|| d.get("union_cover")))
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
            });
        if let Some(url) = candidate {
            let url = url.replace("{size}", "480");
            if let Some(bytes) = download_image(&url, "https://www.kugou.com/") {
                return Some(bytes);
            }
        }
    }
    // 3) KuGou's own album cover cache on disk.
    kugou_local_cover(meta)
}

// ---------------------------------------------------------------------------- enrichment

fn build_kugou_raw(meta: &KugouTrackMeta) -> Vec<(String, String)> {
    let mut raw = Vec::new();
    let mut map = Map::new();
    if let Some(v) = meta.album_id {
        map.insert("ALBUMID".into(), Value::String(v.to_string()));
    }
    if let Some(v) = meta.artist_id {
        map.insert("AUTHORID".into(), Value::String(v.to_string()));
    }
    if let Some(v) = meta.mix_song_id {
        map.insert("MIXSONGID".into(), Value::String(v.to_string()));
    }
    if let Some(v) = meta.encrypted_hash.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        map.insert("ehash".into(), Value::String(v.to_ascii_lowercase()));
    }
    if let Some(v) = meta.file_hash.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        map.insert("fhash".into(), Value::String(v.to_ascii_lowercase()));
    }
    if !map.is_empty() {
        raw.push(("EXTEND".into(), Value::Object(map).to_string()));
    }
    if let Some(v) = meta.file_hash.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        raw.push(("KGHASH".into(), v.to_ascii_uppercase()));
    }
    if let Some(v) = meta.track.filter(|n| *n > 0) {
        raw.push(("TRACK".into(), v.to_string()));
    }
    if let Some(v) = meta.quality.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        raw.push(("QUALITY".into(), v.to_string()));
    }
    raw
}

/// Adds missing tags and embedded cover art to a decoded plaintext file.
/// Returns `Ok(true)` when the file was modified.
pub fn enrich(path: &Path, ext: &str, _kind: Kind, hints: &EnrichHints) -> Result<bool, String> {
    let ext_l = ext.to_ascii_lowercase();
    if !matches!(ext_l.as_str(), "flac" | "mp3" | "ogg" | "oga" | "opus" | "m4a" | "m4b") {
        return Ok(false);
    }
    let existing = read_existing(path, &ext_l);
    let title = existing.title.clone().or_else(|| clean_opt(hints.title.as_deref()));
    let artist = existing.artist.clone().or_else(|| clean_opt(hints.artist.as_deref()));
    let album = existing.album.clone().or_else(|| clean_opt(hints.album.as_deref()));

    let mut track = existing.track.clone();
    let mut disc = existing.disc.clone();
    if track.is_none() {
        if let Some(k) = hints.kugou.as_ref() {
            track = k.track.filter(|n| *n > 0).map(|n| n.to_string());
        }
    }

    let mut cover: Option<Vec<u8>> = None;
    let mut qq_match: Option<QqMatch> = None;
    let mut qq_searched = false;

    if !existing.has_picture {
        if let Some(c) = hints.cover.as_deref().filter(|c| c.len() >= 256 && tags::sniff_image(c).is_some()) {
            cover = Some(c.to_vec());
        }
        if cover.is_none() {
            if let Some(k) = hints.kugou.as_ref() {
                cover = kugou_cover(k);
            }
        }
        if cover.is_none() {
            if let Some(mid) = hints.qq_mid.as_deref() {
                qq_match = qq_meta_by_mid(mid);
                if let Some(m) = qq_match.as_ref() {
                    cover = qq_cover_from_album(&m.album_mid);
                }
            }
        }
        if cover.is_none() && qq_match.is_none() {
            if let (Some(t), Some(a)) = (title.as_deref(), artist.as_deref()) {
                qq_match = qq_search_match(t, a, album.as_deref());
                qq_searched = true;
                if let Some(m) = qq_match.as_ref() {
                    cover = qq_cover_from_album(&m.album_mid);
                }
            }
        }
    }

    // Track / disc numbers: KuGou keeps them in the library database or legacy comments;
    // QQ Music exposes `index_album` / `index_cd` for songs and search results.
    if track.is_none() && qq_match.is_none() {
        if let Some(mid) = hints.qq_mid.as_deref() {
            qq_match = qq_meta_by_mid(mid);
        }
    }
    if track.is_none() && qq_match.is_none() && !qq_searched {
        if let (Some(t), Some(a)) = (title.as_deref(), artist.as_deref()) {
            qq_match = qq_search_match(t, a, album.as_deref());
        }
    }
    if let Some(m) = qq_match.as_ref() {
        if track.is_none() {
            track = m.track.clone();
        }
        if disc.is_none() {
            disc = m.disc.clone();
        }
    }

    let mut fill = Vec::new();
    if existing.title.is_none() {
        if let Some(v) = title.as_deref() {
            fill.push(("TITLE".to_string(), v.to_string()));
        }
    }
    if existing.artist.is_none() {
        if let Some(v) = artist.as_deref() {
            fill.push(("ARTIST".to_string(), v.to_string()));
        }
    }
    if existing.album.is_none() {
        if let Some(v) = album.as_deref() {
            fill.push(("ALBUM".to_string(), v.to_string()));
        }
    }
    if let Some(v) = track.as_deref() {
        fill.push(("TRACKNUMBER".to_string(), v.to_string()));
    }
    if let Some(v) = disc.as_deref() {
        fill.push(("DISCNUMBER".to_string(), v.to_string()));
    }

    let raw = if let Some(meta) = hints.kugou.as_ref() {
        build_kugou_raw(meta)
    } else {
        Vec::new()
    };

    if fill.is_empty() && raw.is_empty() && cover.is_none() && ext_l != "flac" {
        return Ok(false);
    }
    tags::embed(path, &ext_l, &TagWrite { fill, raw, cover })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_matching_qq_search_result() {
        let list: Vec<Value> = serde_json::from_str(
            r#"[
              {"title":"花妖","singer":[{"name":"林·枫"}],"album":{"name":"芳华","mid":"AAA"},"index_album":1,"index_cd":0},
              {"title":"花妖","singer":[{"name":"刀郎"}],"album":{"name":"山歌寥哉","mid":"BBB"},"index_album":3,"index_cd":1},
              {"title":"花妖（伴奏）","singer":[{"name":"刀郎"}],"album":{"name":"山歌寥哉","mid":"CCC"},"index_album":5,"index_cd":0}
            ]"#,
        )
        .unwrap();
        let m = pick_qq_match(&list, "花妖", Some("刀郎"), Some("山歌寥哉")).unwrap();
        assert_eq!(m.album_mid, "BBB");
        assert_eq!(m.track.as_deref(), Some("3"));
        assert_eq!(m.disc.as_deref(), Some("1"));
        // Another artist with the same title must not be picked.
        assert!(pick_qq_match(&list[..1], "花妖", Some("刀郎"), None).is_none());
        // "Live" suffix still matches by containment.
        let live = pick_qq_match(&list, "花妖 (Live)", Some("刀郎"), None).unwrap();
        assert_eq!(live.album_mid, "BBB");
    }

    #[test]
    fn query_encoding_is_utf8_percent_encoded() {
        assert_eq!(encode_query("刀郎 花妖"), "%E5%88%80%E9%83%8E%20%E8%8A%B1%E5%A6%96");
    }

    #[test]
    fn builds_kugou_extended_tags() {
        let meta = KugouTrackMeta {
            mix_song_id: Some(66330704),
            album_id: Some(2744531),
            artist_id: Some(2627),
            track: Some(3),
            file_hash: Some("14fe1b50a367b5ad21b394d2e5a2aab1".into()),
            encrypted_hash: Some("1520022676921b808e4848b0a2606a7e".into()),
            quality: Some("flac".into()),
            ..Default::default()
        };
        let raw = build_kugou_raw(&meta);
        let get = |k: &str| raw.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(
            get("EXTEND"),
            Some(r#"{"ALBUMID":"2744531","AUTHORID":"2627","MIXSONGID":"66330704","ehash":"1520022676921b808e4848b0a2606a7e","fhash":"14fe1b50a367b5ad21b394d2e5a2aab1"}"#)
        );
        assert_eq!(get("KGHASH"), Some("14FE1B50A367B5AD21B394D2E5A2AAB1"));
        assert_eq!(get("TRACK"), Some("3"));
        assert_eq!(get("QUALITY"), Some("flac"));
    }
}
