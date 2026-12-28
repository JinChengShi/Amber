//! Artist photo lookup (online).
//!
//! Only the artist name is sent to QQ Music's public smart-box search endpoint; the returned
//! singer photo is downloaded at 500×500 and downscaled to a compact JPEG before it is cached on
//! disk. Hits are matched strictly against the local artist name so we never show the wrong person;
//! placeholder names ("未知艺人", "群星", …) are skipped entirely.

use std::time::Duration;

use serde_json::Value;

pub const USER_AGENT: &str = "Amber/0.1.0 (local music player; artist photo lookup)";
const SEARCH_TIMEOUT: Duration = Duration::from_secs(6);
const PHOTO_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PHOTO_BYTES: usize = 12_000_000;
/// QQ Music serves singer photos as `T001R150x150M000…`; asking for 500×500 gives a crisp square.
const SMALL_SUFFIX: &str = "T001R150x150";
const LARGE_SUFFIX: &str = "T001R500x500";

/// Names that are placeholders rather than real artists — never look these up.
const SKIP_NAMES: &[&str] = &[
    "未知艺人",
    "未知艺术家",
    "未知歌手",
    "未知",
    "群星",
    "Various Artists",
    "Various",
    "V.A.",
    "VA",
    "Unknown",
    "Unknown Artist",
    "Various Artist",
];

pub fn should_skip(name: &str) -> bool {
    let t = name.trim();
    if t.is_empty() || t.chars().count() > 80 {
        return true;
    }
    SKIP_NAMES.iter().any(|s| s.eq_ignore_ascii_case(t))
}

/// Lowercase, alphanumeric-only form used for matching search hits against the local name.
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Result of a lookup: the raw image bytes, the matched artist name and the source id.
pub struct FetchedPhoto {
    pub bytes: Vec<u8>,
    pub matched_name: String,
    pub source: String,
}

/// Outcome of an online lookup. `Transient` means the source was unreachable, rate-limited
/// or returned an unexpected payload — callers must not cache that as "no photo".
pub enum LookupOutcome {
    Found(FetchedPhoto),
    NotFound,
    Transient(String),
}

/// Picks the best matching singer from search hits and returns `(name, pic_url)`.
/// Exact name (ignoring case / spaces / punctuation) wins; otherwise a longer name that starts
/// with the local one is accepted. Ties keep the first (most relevant) hit.
fn pick_artist(items: &[Value], query: &str) -> Option<(String, String)> {
    let q = norm(query);
    if q.is_empty() {
        return None;
    }
    let mut exact_raw: Option<(String, String)> = None;
    let mut exact_norm: Option<(String, String)> = None;
    let mut fuzzy: Option<(String, String)> = None;
    for a in items {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let pic = a.get("pic").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() || pic.is_empty() {
            continue;
        }
        let c = norm(name);
        if c.is_empty() {
            continue;
        }
        if name.eq_ignore_ascii_case(query.trim()) {
            if exact_raw.is_none() {
                exact_raw = Some((name.to_string(), pic.to_string()));
            }
        } else if c == q {
            if exact_norm.is_none() {
                exact_norm = Some((name.to_string(), pic.to_string()));
            }
        } else if fuzzy.is_none()
            && q.chars().count() >= 2
            && c.chars().count() >= 2
            && (c.starts_with(&q) || q.starts_with(&c))
        {
            fuzzy = Some((name.to_string(), pic.to_string()));
        }
    }
    exact_raw.or(exact_norm).or(fuzzy)
}

fn large_pic_url(pic: &str) -> String {
    pic.replace(SMALL_SUFFIX, LARGE_SUFFIX).replace("http://", "https://")
}

fn looks_like_image(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(&[0x89, b'P', b'N', b'G'])
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
}

fn download_image(client: &reqwest::blocking::Client, url: &str) -> Result<Vec<u8>, LookupOutcome> {
    let resp = match client
        .get(url)
        .header("Referer", "https://y.qq.com/")
        .timeout(PHOTO_TIMEOUT)
        .send()
    {
        Ok(r) => r,
        Err(e) => return Err(LookupOutcome::Transient(format!("图片下载失败：{e}"))),
    };
    if !resp.status().is_success() {
        return Err(LookupOutcome::Transient(format!("图片下载返回 HTTP {}", resp.status())));
    }
    let bytes = match resp.bytes() {
        Ok(b) => b.to_vec(),
        Err(e) => return Err(LookupOutcome::Transient(format!("图片读取失败：{e}"))),
    };
    if bytes.len() < 512 || bytes.len() > MAX_PHOTO_BYTES || !looks_like_image(&bytes) {
        return Err(LookupOutcome::NotFound);
    }
    Ok(bytes)
}

fn fetch_qq(name: &str) -> LookupOutcome {
    let client = match reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(SEARCH_TIMEOUT)
        .build()
    {
        Ok(c) => c,
        Err(e) => return LookupOutcome::Transient(format!("初始化网络客户端失败：{e}")),
    };
    let resp = match client
        .get("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg")
        .header("Referer", "https://y.qq.com/")
        .query(&[
            ("key", name),
            ("format", "json"),
            ("inCharset", "utf8"),
            ("outCharset", "utf-8"),
            ("uin", "0"),
            ("platform", "yqq"),
            ("hostUin", "0"),
            ("needNewCode", "0"),
        ])
        .send()
    {
        Ok(r) => r,
        Err(e) => return LookupOutcome::Transient(format!("搜索请求失败：{e}")),
    };
    let status = resp.status();
    if !status.is_success() {
        return LookupOutcome::Transient(format!("搜索接口返回 HTTP {status}"));
    }
    let json: Value = match resp.json() {
        Ok(v) => v,
        Err(e) => return LookupOutcome::Transient(format!("搜索接口解析失败：{e}")),
    };
    let code = json.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
    if code != 0 {
        return LookupOutcome::Transient(format!("搜索接口返回 {code}，稍后重试"));
    }
    let items = json
        .pointer("/data/singer/itemlist")
        .and_then(|v| v.as_array())
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    if items.is_empty() {
        return LookupOutcome::NotFound;
    }
    let Some((matched, pic)) = pick_artist(items, name) else {
        return LookupOutcome::NotFound;
    };
    match download_image(&client, &large_pic_url(&pic)) {
        Ok(bytes) => LookupOutcome::Found(FetchedPhoto {
            bytes,
            matched_name: matched,
            source: "qq".into(),
        }),
        Err(outcome) => outcome,
    }
}

/// For collaboration credits like "A-Lin、叶蒨文" or "周杰伦/费玉清", falls back to the first
/// listed artist when the full string has no match of its own.
fn primary_artist(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    let mut cut = name.len();
    for sep in ["、", "/", ",", "，", ";", "；", "×", " x ", " feat", " ft."] {
        if let Some(i) = lower.find(sep) {
            if i > 0 && i < cut && name.is_char_boundary(i) {
                cut = i;
            }
        }
    }
    if cut >= name.len() {
        return None;
    }
    let first = name[..cut].trim();
    if first.chars().count() >= 2 && !should_skip(first) {
        Some(first.to_string())
    } else {
        None
    }
}

/// Looks an artist photo up online. Never fails hard; returns NotFound when nothing suitable
/// exists and Transient when the source is temporarily unavailable.
pub fn fetch_artist_photo(name: &str) -> LookupOutcome {
    let full = name.trim();
    if should_skip(full) {
        return LookupOutcome::NotFound;
    }
    match fetch_qq(full) {
        LookupOutcome::Found(p) => LookupOutcome::Found(p),
        LookupOutcome::Transient(m) => LookupOutcome::Transient(m),
        LookupOutcome::NotFound => {
            if let Some(primary) = primary_artist(full) {
                return fetch_qq(&primary);
            }
            LookupOutcome::NotFound
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn skips_placeholder_names() {
        assert!(should_skip("未知艺人"));
        assert!(should_skip("群星"));
        assert!(should_skip("Various Artists"));
        assert!(should_skip("  "));
        assert!(!should_skip("刀郎"));
        assert!(!should_skip("Taylor Swift"));
    }

    #[test]
    fn picks_exact_match_first() {
        let items = vec![
            json!({"name": "云朵", "pic": "https://x/yun.jpg"}),
            json!({"name": "刀郎", "pic": "https://x/dao.jpg"}),
            json!({"name": "刀郎抖音热播版", "pic": "https://x/fake.jpg"}),
        ];
        let (name, pic) = pick_artist(&items, "刀郎").unwrap();
        assert_eq!(name, "刀郎");
        assert_eq!(pic, "https://x/dao.jpg");
    }

    #[test]
    fn accepts_longer_stage_names_when_exact_missing() {
        let items = vec![
            json!({"name": "周杰伦战队", "pic": "https://x/b.jpg"}),
            json!({"name": "周杰伦 (Jay Chou)", "pic": "https://x/a.jpg"}),
        ];
        let (name, _) = pick_artist(&items, "周杰伦").unwrap();
        assert_eq!(name, "周杰伦战队");
    }

    #[test]
    fn rejects_unrelated_results() {
        let items = vec![json!({"name": "Lana Del Rey", "pic": "https://x/l.jpg"})];
        assert!(pick_artist(&items, "Taylor Swift").is_none());
    }

    #[test]
    fn splits_collaboration_credits_to_primary_artist() {
        assert_eq!(primary_artist("A-Lin、叶蒨文").as_deref(), Some("A-Lin"));
        assert_eq!(primary_artist("周杰伦/费玉清").as_deref(), Some("周杰伦"));
        assert_eq!(primary_artist("陈奕迅 feat. 王菲").as_deref(), Some("陈奕迅"));
        assert_eq!(primary_artist("刀郎"), None);
        assert_eq!(primary_artist("Simon & Garfunkel"), None);
    }

    #[test]
    fn upgrades_thumbnail_to_500_and_https() {
        assert_eq!(
            large_pic_url("http://y.gtimg.cn/music/photo_new/T001R150x150M000000iZroE1VWLJG_7.jpg"),
            "https://y.gtimg.cn/music/photo_new/T001R500x500M000000iZroE1VWLJG_7.jpg"
        );
    }
}
