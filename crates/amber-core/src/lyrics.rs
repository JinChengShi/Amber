//! Lyrics: local sources (embedded / .lrc / .krc) and multi-source online lookup.
//!
//! Online sources are tried in order: Kugou → NetEase Cloud Music → LRCLIB.
//! Only track metadata (title / artist / album / duration) is sent — never files, accounts or IDs.

use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use base64::Engine;
use flate2::read::ZlibDecoder;
use lofty::prelude::*;
use lofty::tag::ItemKey;
use serde_json::Value;

use crate::models::{LyricLine, LyricsDoc};

pub const USER_AGENT: &str = "Amber/0.1.0 (local music player; lyrics lookup)";
const REQ_TIMEOUT: Duration = Duration::from_secs(4);
const LRCLIB_TIMEOUT: Duration = Duration::from_secs(6);
/// Hard upper bound for one online lookup across all sources, so the UI never waits
/// indefinitely even if a source stalls (per-request timeouts already cap each call).
const ONLINE_BUDGET: Duration = Duration::from_secs(8);

// ---------------------------------------------------------------------------- parsing

fn split_fraction(s: &str) -> Option<(i64, i64)> {
    let mut it = s.splitn(2, ['.', ',']);
    let sec = it.next()?.trim();
    if sec.is_empty() {
        return None;
    }
    let sec: i64 = sec.parse().ok()?;
    let frac = match it.next() {
        Some(f) if !f.is_empty() => {
            let digits: String = f.chars().take(3).collect();
            let digits = format!("{digits:0<3}");
            digits.parse::<i64>().unwrap_or(0)
        }
        _ => 0,
    };
    Some((sec * 1000 + frac, 0))
}

fn parse_timestamp(inner: &str) -> Option<i64> {
    let parts: Vec<&str> = inner.split(':').collect();
    match parts.len() {
        2 => {
            let m: i64 = parts[0].trim().parse().ok()?;
            let (ms, _) = split_fraction(parts[1])?;
            Some(m * 60_000 + ms)
        }
        3 => {
            let h: i64 = parts[0].trim().parse().ok()?;
            let m: i64 = parts[1].trim().parse().ok()?;
            let (ms, _) = split_fraction(parts[2])?;
            Some(h * 3_600_000 + m * 60_000 + ms)
        }
        _ => None,
    }
}

fn plain_lines(text: &str) -> Vec<LyricLine> {
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| LyricLine {
            time_ms: 0,
            text: l.to_string(),
            translation: None,
        })
        .collect()
}

/// Parses LRC text. Lines sharing the same timestamp are merged as original + translation.
pub fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let text = text.trim_start_matches('\u{feff}');
    let mut offset_ms = 0i64;
    let mut raw_entries: Vec<(i64, String)> = Vec::new();
    let mut had_timestamp = false;

    for line in text.lines() {
        let mut rest = line.trim();
        if rest.is_empty() {
            continue;
        }
        let mut stamps: Vec<i64> = Vec::new();
        let mut is_meta = false;
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let inner = &stripped[..end];
            if let Some(ts) = parse_timestamp(inner) {
                stamps.push(ts);
                rest = stripped[end + 1..].trim_start();
            } else if let Some(v) = inner.strip_prefix("offset:") {
                if let Ok(n) = v.trim().parse::<i64>() {
                    offset_ms = n;
                }
                rest = stripped[end + 1..].trim_start();
            } else if inner.contains(':') {
                // Metadata tag like [ti:...], [ar:...], [by:...] — drop the whole line.
                is_meta = true;
                break;
            } else {
                break;
            }
        }
        if is_meta {
            continue;
        }
        if stamps.is_empty() {
            continue;
        }
        had_timestamp = true;
        let content = rest.trim().to_string();
        for ts in stamps {
            raw_entries.push((ts, content.clone()));
        }
    }

    if !had_timestamp {
        return plain_lines(text);
    }

    raw_entries.sort_by_key(|(t, _)| *t - offset_ms);
    let mut out: Vec<LyricLine> = Vec::new();
    for (ts, content) in raw_entries {
        let time_ms = (ts - offset_ms).max(0);
        if content.is_empty() {
            continue;
        }
        if let Some(last) = out.last_mut() {
            if last.time_ms == time_ms && last.text != content && last.translation.is_none() {
                last.translation = Some(content);
                continue;
            }
            if last.time_ms == time_ms && last.text == content {
                continue;
            }
        }
        out.push(LyricLine {
            time_ms,
            text: content,
            translation: None,
        });
    }
    if out.is_empty() {
        plain_lines(text)
    } else {
        out
    }
}

fn merge_translation(lines: &mut [LyricLine], translation: &[LyricLine]) {
    if translation.is_empty() {
        return;
    }
    for line in lines.iter_mut() {
        if line.translation.is_some() {
            continue;
        }
        if let Some(t) = translation
            .iter()
            .find(|t| (t.time_ms - line.time_ms).abs() <= 80 && !t.text.is_empty())
        {
            line.translation = Some(t.text.clone());
        }
    }
}

fn is_synced(text: &str) -> bool {
    text.contains('[') && text.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with('[') && l.find(']').map(|e| parse_timestamp(&l[1..e]).is_some()).unwrap_or(false)
    })
}

fn lines_to_text(lines: &[LyricLine]) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&l.text);
        out.push('\n');
    }
    out
}

// ---------------------------------------------------------------------------- KRC (Kugou)

const KRC_KEY: [u8; 16] = [
    0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e, 0x69,
];

fn xor_decrypt(data: &[u8]) -> Vec<u8> {
    data.iter()
        .enumerate()
        .map(|(i, b)| b ^ KRC_KEY[i % KRC_KEY.len()])
        .collect()
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut dec = ZlibDecoder::new(data);
    std::io::Read::read_to_end(&mut dec, &mut out).ok()?;
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn parse_krc_text(text: &str) -> Vec<LyricLine> {
    let mut out: Vec<LyricLine> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if !line.starts_with('[') {
            continue;
        }
        let Some(close) = line.find(']') else { continue };
        let head = &line[1..close];
        let mut parts = head.split(',');
        let (Some(a), Some(b)) = (parts.next(), parts.next()) else { continue };
        let (Ok(start), Ok(_dur)) = (a.trim().parse::<i64>(), b.trim().parse::<i64>()) else {
            continue;
        };
        // Remove <offset,duration,0> word tags.
        let mut content = String::new();
        let mut depth = 0usize;
        for ch in line[close + 1..].chars() {
            match ch {
                '<' => depth += 1,
                '>' => depth = depth.saturating_sub(1),
                _ if depth == 0 => content.push(ch),
                _ => {}
            }
        }
        let content = content.trim().to_string();
        if content.is_empty() {
            continue;
        }
        if let Some(last) = out.last_mut() {
            if last.time_ms == start && last.text != content && last.translation.is_none() {
                last.translation = Some(content);
                continue;
            }
            if last.time_ms == start && last.text == content {
                continue;
            }
        }
        out.push(LyricLine {
            time_ms: start.max(0),
            text: content,
            translation: None,
        });
    }
    out.sort_by_key(|l| l.time_ms);
    out
}

/// Decodes a KRC binary payload (starts with "krc1"). Tolerant to header variants.
pub fn decode_krc(data: &[u8]) -> Result<Vec<LyricLine>> {
    let mut candidates: Vec<Vec<u8>> = Vec::new();
    let offsets: &[usize] = if data.starts_with(b"krc1") { &[4, 8, 0] } else { &[0, 4] };
    for off in offsets {
        if *off <= data.len() {
            candidates.push(data[*off..].to_vec());
        }
    }
    for payload in &candidates {
        // XOR then zlib
        let dec = xor_decrypt(payload);
        if let Some(text) = inflate(&dec) {
            if let Ok(s) = String::from_utf8(text) {
                let lines = parse_krc_text(&s);
                if !lines.is_empty() {
                    return Ok(lines);
                }
            }
        }
        // Some variants store plain (unencrypted) zlib payloads.
        if let Some(text) = inflate(payload) {
            if let Ok(s) = String::from_utf8(text) {
                let lines = parse_krc_text(&s);
                if !lines.is_empty() {
                    return Ok(lines);
                }
            }
        }
    }
    Err(anyhow!("无法解析 KRC 歌词数据"))
}

pub fn decode_krc_base64(b64: &str) -> Result<Vec<LyricLine>> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .context("KRC base64 解码失败")?;
    decode_krc(&bytes)
}

// ---------------------------------------------------------------------------- local sources

pub fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).to_string();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let (s, _, _) = encoding_rs::UTF_16LE.decode(bytes); // BOM-aware in encoding_rs
        let text = s.to_string();
        if !text.contains('\u{fffd}') {
            return text;
        }
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    let (s, _, _) = encoding_rs::GB18030.decode(bytes);
    s.to_string()
}

/// Looks for a sidecar `.lrc` or `.krc` next to the audio file (case-insensitive on all platforms).
pub fn find_local_lyric_file(audio_path: &Path) -> Option<std::path::PathBuf> {
    let dir = audio_path.parent()?;
    let stem = audio_path.file_stem()?.to_str()?.to_lowercase();
    let entries = std::fs::read_dir(dir).ok()?;
    let mut lrc: Option<std::path::PathBuf> = None;
    let mut krc: Option<std::path::PathBuf> = None;
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let Some(st) = p.file_stem().and_then(|s| s.to_str()) else { continue };
        if st.to_lowercase() != stem {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "lrc" => lrc = Some(p),
            "krc" => krc = Some(p),
            _ => {}
        }
    }
    lrc.or(krc)
}

pub fn read_local_lyrics(audio_path: &Path, track_id: i64) -> Option<LyricsDoc> {
    // 1. Embedded lyrics in tags.
    if let Ok(tagged) = lofty::read_from_path(audio_path) {
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(raw) = tag.get_string(ItemKey::Lyrics) {
                let raw = raw.trim();
                if !raw.is_empty() {
                    let lines = parse_lrc(raw);
                    if !lines.is_empty() {
                        let kind = if is_synced(raw) { "synced" } else if lines.iter().any(|l| l.time_ms > 0) { "synced" } else { "plain" };
                        return Some(LyricsDoc {
                            track_id,
                            source: "embedded".into(),
                            kind: kind.into(),
                            lines,
                            fetched_at: crate::db::now_ms(),
                            message: None,
                            online_attempted: false,
                        });
                    }
                }
            }
        }
    }
    // 2. Sidecar .lrc / .krc.
    let file = find_local_lyric_file(audio_path)?;
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "krc" {
        if let Ok(bytes) = std::fs::read(&file) {
            let lines = if bytes.starts_with(b"krc1") {
                decode_krc(&bytes).ok()
            } else {
                let text = decode_text(&bytes);
                // Could be base64 KRC or plain text LRC.
                decode_krc_base64(&text).ok().or_else(|| {
                    let parsed = parse_lrc(&text);
                    if parsed.is_empty() { None } else { Some(parsed) }
                })
            };
            if let Some(lines) = lines {
                if !lines.is_empty() {
                    return Some(LyricsDoc {
                        track_id,
                        source: "krc".into(),
                        kind: "synced".into(),
                        lines,
                        fetched_at: crate::db::now_ms(),
                        message: None,
                        online_attempted: false,
                    });
                }
            }
        }
    } else if ext == "lrc" {
        if let Ok(bytes) = std::fs::read(&file) {
            let text = decode_text(&bytes);
            let synced = is_synced(&text);
            let lines = parse_lrc(&text);
            if !lines.is_empty() {
                return Some(LyricsDoc {
                    track_id,
                    source: "lrc".into(),
                    kind: if synced { "synced".into() } else { "plain".into() },
                    lines,
                    fetched_at: crate::db::now_ms(),
                    message: None,
                    online_attempted: false,
                });
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------- online lookup

fn client() -> Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(REQ_TIMEOUT)
        .build()
        .context("初始化网络客户端失败")
}

fn doc_from_text(track_id: i64, source: &str, text: &str) -> Option<LyricsDoc> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let synced = is_synced(text);
    let lines = if synced {
        parse_lrc(text)
    } else {
        plain_lines(text)
    };
    if lines.is_empty() {
        return None;
    }
    Some(LyricsDoc {
        track_id,
        source: source.into(),
        kind: if synced { "synced".into() } else { "plain".into() },
        lines,
        fetched_at: crate::db::now_ms(),
        message: None,
        online_attempted: true,
    })
}

/// Picks the candidate whose duration is closest to the local track. Returns None if all are far off.
fn best_candidate_index(durations_ms: &[i64], target_ms: i64) -> Option<usize> {
    if durations_ms.is_empty() {
        return None;
    }
    let best = durations_ms
        .iter()
        .enumerate()
        .min_by_key(|(_, d)| (*d - target_ms).abs())
        .map(|(i, _)| i)?;
    if target_ms > 0 {
        let diff = (durations_ms[best] - target_ms).abs();
        if diff > 8_000 {
            return None;
        }
    }
    Some(best)
}

// ---- Kugou (unofficial, removable adapter)

fn fetch_kugou(client: &reqwest::blocking::Client, title: &str, artist: &str, duration_ms: i64) -> Option<LyricsDoc> {
    let keyword = format!("{artist} {title}").trim().to_string();
    let search: Value = client
        .get("https://mobilecdn.kugou.com/api/v3/search/song")
        .query(&[("format", "json"), ("keyword", &keyword), ("page", "1"), ("pagesize", "6"), ("showtype", "1")])
        .send()
        .ok()?
        .json()
        .ok()?;
    let infos = search.get("data")?.get("info")?.as_array()?;
    if infos.is_empty() {
        return None;
    }
    let mut durations: Vec<i64> = Vec::new();
    for info in infos {
        let d = info.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) * 1000.0;
        durations.push(d as i64);
    }
    let idx = best_candidate_index(&durations, duration_ms).unwrap_or(0);
    let info = infos.get(idx)?;
    let hash = info.get("hash").and_then(|v| v.as_str())?;
    let dur_s = if durations[idx] > 0 { durations[idx] / 1000 } else { duration_ms / 1000 };

    let lyr_search: Value = client
        .get("https://lyrics.kugou.com/search")
        .query(&[
            ("ver", "1".to_string()),
            ("man", "yes".to_string()),
            ("client", "pc".to_string()),
            ("keyword", keyword.clone()),
            ("duration", dur_s.to_string()),
            ("hash", hash.to_string()),
        ])
        .send()
        .ok()?
        .json()
        .ok()?;
    let cands = lyr_search.get("candidates")?.as_array()?;
    let cand = cands.first()?;
    let id = cand.get("id")?.as_str()?;
    let accesskey = cand.get("accesskey")?.as_str()?;

    for fmt in ["krc", "lrc"] {
        let resp = client
            .get("https://lyrics.kugou.com/download")
            .query(&[
                ("ver", "1"),
                ("client", "pc"),
                ("id", id),
                ("accesskey", accesskey),
                ("fmt", fmt),
                ("charset", "utf8"),
            ])
            .send()
            .ok();
        let Some(resp) = resp else { continue };
        let Ok(json) = resp.json::<Value>() else { continue };
        let Some(content) = json.get("content").and_then(|v| v.as_str()) else { continue };
        if content.is_empty() {
            continue;
        }
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(content.trim()) else { continue };
        if bytes.starts_with(b"krc1") || fmt == "krc" {
            let lines = decode_krc(&bytes).or_else(|_| decode_krc_base64(content));
            if let Ok(lines) = lines {
                if !lines.is_empty() {
                    return Some(LyricsDoc {
                        track_id: 0,
                        source: "kugou".into(),
                        kind: "synced".into(),
                        lines,
                        fetched_at: crate::db::now_ms(),
                        message: None,
                        online_attempted: true,
                    });
                }
            }
        }
        let text = decode_text(&bytes);
        if let Some(mut doc) = doc_from_text(0, "kugou", &text) {
            doc.online_attempted = true;
            return Some(doc);
        }
    }
    None
}

// ---- NetEase Cloud Music (unofficial, removable adapter)

fn fetch_netease(client: &reqwest::blocking::Client, title: &str, artist: &str, duration_ms: i64) -> Option<LyricsDoc> {
    let keyword = format!("{artist} {title}").trim().to_string();
    let search: Value = client
        .get("https://music.163.com/api/search/get/web")
        .header("Referer", "https://music.163.com/")
        .header("Cookie", "appver=2.0.2")
        .query(&[("s", keyword.as_str()), ("type", "1"), ("offset", "0"), ("total", "true"), ("limit", "6")])
        .send()
        .ok()?
        .json()
        .ok()?;
    let songs = search.get("result")?.get("songs")?.as_array()?;
    if songs.is_empty() {
        return None;
    }
    let durations: Vec<i64> = songs
        .iter()
        .map(|s| s.get("duration").and_then(|v| v.as_i64()).unwrap_or(0))
        .collect();
    let idx = best_candidate_index(&durations, duration_ms).unwrap_or(0);
    let id = songs.get(idx)?.get("id")?.as_i64()?;

    let lyric: Value = client
        .get("https://music.163.com/api/song/lyric")
        .header("Referer", "https://music.163.com/")
        .header("Cookie", "appver=2.0.2")
        .query(&[("id", id.to_string()), ("lv", "-1".into()), ("kv", "-1".into()), ("tv", "-1".into())])
        .send()
        .ok()?
        .json()
        .ok()?;
    let lrc = lyric.get("lrc")?.get("lyric")?.as_str()?;
    let mut doc = doc_from_text(0, "netease", lrc)?;
    if let Some(tlyric) = lyric.get("tlyric").and_then(|t| t.get("lyric")).and_then(|v| v.as_str()) {
        if !tlyric.trim().is_empty() {
            let trans = parse_lrc(tlyric);
            merge_translation(&mut doc.lines, &trans);
        }
    }
    Some(doc)
}

// ---- LRCLIB (public API)

fn fetch_lrclib(client: &reqwest::blocking::Client, title: &str, artist: &str, album: &str, duration_ms: i64) -> Option<LyricsDoc> {
    let mut params: Vec<(&str, String)> = vec![
        ("track_name", title.to_string()),
        ("artist_name", artist.to_string()),
        ("duration", (duration_ms / 1000).to_string()),
    ];
    if !album.is_empty() && album != crate::db::UNKNOWN_ALBUM {
        params.push(("album_name", album.to_string()));
    }
    if let Ok(resp) = client
        .get("https://lrclib.net/api/get")
        .timeout(LRCLIB_TIMEOUT)
        .header("Accept", "application/json")
        .query(&params)
        .send()
    {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<Value>() {
                if let Some(doc) = lrclib_doc(&json, title, duration_ms) {
                    return Some(doc);
                }
            }
        }
    }
    // Search fallback (also handles near-duplicate versions).
    let resp = client
        .get("https://lrclib.net/api/search")
        .timeout(LRCLIB_TIMEOUT)
        .header("Accept", "application/json")
        .query(&[("track_name", title), ("artist_name", artist)])
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let arr = resp.json::<Value>().ok()?;
    let items = arr.as_array()?;
    let mut best: Option<(i64, &Value)> = None;
    for item in items {
        let dur = (item.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) * 1000.0) as i64;
        let has_text = item.get("syncedLyrics").and_then(|v| v.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false)
            || item.get("plainLyrics").and_then(|v| v.as_str()).map(|s| !s.trim().is_empty()).unwrap_or(false);
        if !has_text {
            continue;
        }
        let diff = if duration_ms > 0 && dur > 0 { (dur - duration_ms).abs() } else { 0 };
        if diff > 5_000 {
            continue;
        }
        if best.map(|(d, _)| diff < d).unwrap_or(true) {
            best = Some((diff, item));
        }
    }
    let (_, item) = best?;
    lrclib_doc(item, title, duration_ms)
}

fn lrclib_doc(item: &Value, _title: &str, _duration_ms: i64) -> Option<LyricsDoc> {
    let synced = item.get("syncedLyrics").and_then(|v| v.as_str()).unwrap_or("").trim();
    let plain = item.get("plainLyrics").and_then(|v| v.as_str()).unwrap_or("").trim();
    if !synced.is_empty() {
        return doc_from_text(0, "lrclib", synced);
    }
    if !plain.is_empty() {
        return doc_from_text(0, "lrclib", plain);
    }
    None
}

/// Fetches lyrics online in source order (Kugou → NetEase → LRCLIB). Never fails hard; returns None
/// when no source produced usable lyrics or the overall time budget (`ONLINE_BUDGET`) ran out.
pub fn fetch_online_lyrics(title: &str, artist: &str, album: &str, duration_ms: i64) -> Option<LyricsDoc> {
    let title = title.trim().to_string();
    let artist = artist.trim().to_string();
    let album = album.to_string();
    if title.is_empty() {
        return None;
    }
    // Every HTTP call is blocking and bounded by its own timeout; run the whole sequence on a
    // worker thread so the caller can stop waiting once the overall budget is exhausted.
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("amber-lyrics".into())
        .spawn(move || {
            let _ = tx.send(fetch_online_sequential(&title, &artist, &album, duration_ms));
        });
    rx.recv_timeout(ONLINE_BUDGET).ok().flatten()
}

fn fetch_online_sequential(title: &str, artist: &str, album: &str, duration_ms: i64) -> Option<LyricsDoc> {
    let artist = if artist.trim() == crate::db::UNKNOWN_ARTIST { "" } else { artist.trim() };
    let Ok(c) = client() else { return None };
    let sources: [(&str, fn(&reqwest::blocking::Client, &str, &str, i64) -> Option<LyricsDoc>); 2] = [
        ("kugou", fetch_kugou),
        ("netease", fetch_netease),
    ];
    for (_, f) in sources {
        if let Some(doc) = f(&c, title, artist, duration_ms) {
            if !doc.lines.is_empty() {
                return Some(doc);
            }
        }
    }
    fetch_lrclib(&c, title, artist, album, duration_ms)
}

/// Debug helper: returns which online source answered first, for the given track metadata.
pub fn probe_online_sources(title: &str, artist: &str, duration_ms: i64) -> Vec<(String, bool, usize)> {
    let mut out = Vec::new();
    let Ok(c) = client() else { return out };
    let r = fetch_kugou(&c, title, artist, duration_ms);
    out.push(("kugou".into(), r.is_some(), r.map(|d| d.lines.len()).unwrap_or(0)));
    let r = fetch_netease(&c, title, artist, duration_ms);
    out.push(("netease".into(), r.is_some(), r.map(|d| d.lines.len()).unwrap_or(0)));
    let r = fetch_lrclib(&c, title, artist, "", duration_ms);
    out.push(("lrclib".into(), r.is_some(), r.map(|d| d.lines.len()).unwrap_or(0)));
    out
}

#[allow(dead_code)]
pub fn serialize_doc_lines(doc: &LyricsDoc) -> String {
    lines_to_text(&doc.lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_basic_and_translation() {
        let text = "[ti:晴天]\n[ar:周杰伦]\n[offset:0]\n[00:04.50]故事的小黄花\n[00:04.50]The little yellow flower\n[00:08.12]从出生那年就飘着\n";
        let lines = parse_lrc(text);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 4500);
        assert_eq!(lines[0].text, "故事的小黄花");
        assert_eq!(lines[0].translation.as_deref(), Some("The little yellow flower"));
        assert_eq!(lines[1].time_ms, 8120);
    }

    #[test]
    fn lrc_multiple_timestamps_and_plain() {
        let lines = parse_lrc("[00:10.00][00:20.000]副歌\n[00:30]结尾");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[2].time_ms, 30000);

        let plain = parse_lrc("just some\nplain lyrics");
        assert_eq!(plain.len(), 2);
        assert_eq!(plain[0].time_ms, 0);
    }

    #[test]
    fn krc_roundtrip() {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;
        use std::io::Write;
        let body = "[ti:测试]\n[1000,3000]<0,300,0>你<300,300,0>好<600,400,0>世界\n[5000,2000]<0,500,0>第二<500,500,0>行\n";
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(body.as_bytes()).unwrap();
        let z = enc.finish().unwrap();
        let enc_bytes: Vec<u8> = z.iter().enumerate().map(|(i, b)| b ^ KRC_KEY[i % 16]).collect();
        let mut data = b"krc1".to_vec();
        data.extend_from_slice(&enc_bytes);
        let lines = decode_krc(&data).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "你好世界");
        assert_eq!(lines[0].time_ms, 1000);
        assert_eq!(lines[1].time_ms, 5000);
    }
}
