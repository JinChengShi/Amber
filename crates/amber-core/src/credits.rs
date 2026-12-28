//! Splitting multi-artist credits into individual artists.
//!
//! Music tags frequently store collaboration credits as one string — "A-Lin、叶蒨文",
//! "周杰伦/费玉清", "陈奕迅 feat. 王菲", "张远; 韦礼安". Grouping the library by the raw
//! string would create one artist card per combination, so credits are split before artists are
//! counted or listed.
//!
//! Connectors and band names that merely *contain* a separator are kept intact: "Simon &
//! Garfunkel", "伍佰 & China Blue" (never split on `&`), "AC/DC" and "Earth, Wind & Fire"
//! (explicit keep-list). A plain comma is only treated as a separator when the credit contains
//! CJK characters, so "Tyler, The Creator" stays one artist while "周杰伦, 费玉清" splits.

/// Credits that must stay as a single artist even though they contain a separator.
const KEEP_TOGETHER: &[&str] = &[
    "AC/DC",
    "Earth, Wind & Fire",
    "Crosby, Stills, Nash & Young",
    "Tyler, The Creator",
    "Simon & Garfunkel",
    "Hall & Oates",
    "Guns N' Roses",
    "Florence + the Machine",
    "Above & Beyond",
];

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF)
}

/// Collapses runs of whitespace, trims, and drops stray separator punctuation at the ends.
fn clean_name(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    let trimmed = out.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '.' | '。' | ',' | '，' | '、' | ';' | '；' | '/' | '／' | '|' | '｜')
    });
    trimmed.to_string()
}

/// Key used to merge spellings that only differ in case: "A-Lin" and "a-lin" are one artist.
pub fn artist_key(name: &str) -> String {
    clean_name(name).to_lowercase()
}

/// If the whitespace at `ws` starts a collaboration connector ("feat.", "ft.", "featuring",
/// "with", "x", "vs"), returns the index of the first character after the connector and its
/// surrounding whitespace. `x` only counts when lowercase ("Tizzy T x …") so names like "Malcolm
/// X" survive.
fn connector_end(chars: &[char], ws: usize) -> Option<usize> {
    let mut j = ws;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    let mut k = j;
    while k < chars.len() && chars[k].is_ascii_alphabetic() {
        k += 1;
    }
    if k == j {
        return None;
    }
    let word: String = chars[j..k].iter().collect::<String>().to_ascii_lowercase();
    let known = matches!(word.as_str(), "feat" | "ft" | "featuring" | "with" | "vs" | "versus");
    let lower_x = word == "x" && chars[j..k].iter().all(|&c| c == 'x');
    if !known && !lower_x {
        return None;
    }
    let mut p = k;
    if p < chars.len() && chars[p] == '.' {
        p += 1;
        // A dot terminates the connector directly ("feat.王菲" or "ft. 王菲").
        return if p < chars.len() && !chars[p].is_whitespace() { Some(p) } else { after_ws(chars, p) };
    }
    after_ws(chars, p)
}

fn after_ws(chars: &[char], from: usize) -> Option<usize> {
    let mut q = from;
    while q < chars.len() && chars[q].is_whitespace() {
        q += 1;
    }
    if q > from && q < chars.len() {
        Some(q)
    } else {
        None
    }
}

/// Handles "feat." / "ft." glued straight onto the previous artist with no space before it,
/// e.g. "陈奕迅feat.王菲". Only applies when the connector is not part of an ASCII word.
fn inline_feat_end(chars: &[char], start: usize) -> Option<usize> {
    if start == 0 || chars[start - 1].is_ascii_alphanumeric() {
        return None;
    }
    let mut k = start;
    while k < chars.len() && chars[k].is_ascii_alphabetic() {
        k += 1;
    }
    let word: String = chars[start..k].iter().collect::<String>().to_ascii_lowercase();
    if !matches!(word.as_str(), "feat" | "ft" | "featuring") {
        return None;
    }
    if k < chars.len() && chars[k] == '.' {
        let p = k + 1;
        if p < chars.len() && !chars[p].is_whitespace() {
            return Some(p);
        }
        return after_ws(chars, p).or_else(|| (p < chars.len()).then_some(p));
    }
    None
}

/// Splits a raw artist credit into individual artist names, in order, without duplicates.
/// Returns an empty vector for blank input; returns the cleaned credit unchanged when nothing
/// splits.
pub fn split_artists(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if KEEP_TOGETHER.iter().any(|k| k.eq_ignore_ascii_case(trimmed)) {
        let one = clean_name(trimmed);
        return if one.is_empty() { Vec::new() } else { vec![one] };
    }
    let has_cjk = trimmed.chars().any(is_cjk);
    let chars: Vec<char> = trimmed.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let hard = matches!(c, '、' | '，' | ';' | '；' | '/' | '／' | '×' | '|' | '｜')
            || (c == ',' && has_cjk);
        if hard {
            if let Some(part) = push_clean(&mut cur) {
                parts.push(part);
            }
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            if let Some(next) = connector_end(&chars, i) {
                if let Some(part) = push_clean(&mut cur) {
                    parts.push(part);
                }
                i = next;
                continue;
            }
        } else if !cur.is_empty() && c.is_ascii_alphabetic() {
            if let Some(next) = inline_feat_end(&chars, i) {
                if let Some(part) = push_clean(&mut cur) {
                    parts.push(part);
                }
                i = next;
                continue;
            }
        }
        cur.push(c);
        i += 1;
    }
    if let Some(part) = push_clean(&mut cur) {
        parts.push(part);
    }

    // Deduplicate (case-insensitive) while preserving order.
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        let key = p.to_lowercase();
        if !key.is_empty() && !out.iter().any(|e| e.to_lowercase() == key) {
            out.push(p);
        }
    }
    if out.is_empty() {
        let one = clean_name(trimmed);
        if !one.is_empty() {
            out.push(one);
        }
    }
    out
}

fn push_clean(cur: &mut String) -> Option<String> {
    let part = clean_name(cur);
    cur.clear();
    if part.is_empty() {
        None
    } else {
        Some(part)
    }
}

/// True when the raw credit contains `artist` as one of its split artists (case-insensitive).
pub fn credit_has_artist(raw: &str, artist: &str) -> bool {
    let needle = artist.trim();
    if needle.is_empty() {
        return false;
    }
    split_artists(raw).iter().any(|a| a.eq_ignore_ascii_case(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(raw: &str) -> Vec<String> {
        split_artists(raw)
    }

    #[test]
    fn splits_ideographic_comma_credits() {
        assert_eq!(split("A-Lin、叶蒨文"), vec!["A-Lin", "叶蒨文"]);
        assert_eq!(split("刀郎、奚晓天"), vec!["刀郎", "奚晓天"]);
        assert_eq!(
            split("张信哲、万芳、莫文蔚、杨乃文、张杰、张韶涵、杨宗纬、于文文、韦礼安、檀健次").len(),
            10
        );
        assert_eq!(split("416女团、边靖婷、小淅儿、叶聪明、可爱晨").len(), 5);
    }

    #[test]
    fn splits_slash_semicolon_and_cross_mark() {
        assert_eq!(split("周杰伦/费玉清"), vec!["周杰伦", "费玉清"]);
        assert_eq!(
            split("KnowKnow/MC HotDog 热狗/Feezy/沙一汀EL"),
            vec!["KnowKnow", "MC HotDog 热狗", "Feezy", "沙一汀EL"]
        );
        assert_eq!(split("张远; 韦礼安"), vec!["张远", "韦礼安"]);
        assert_eq!(split("G.E.M. 邓紫棋 × 王嘉尔"), vec!["G.E.M. 邓紫棋", "王嘉尔"]);
    }

    #[test]
    fn splits_feat_and_with_connectors() {
        assert_eq!(split("陈奕迅 feat. 王菲"), vec!["陈奕迅", "王菲"]);
        assert_eq!(split("Adele ft. Someone"), vec!["Adele", "Someone"]);
        assert_eq!(split("周杰伦 FEAT 费玉清"), vec!["周杰伦", "费玉清"]);
        assert_eq!(split("陈奕迅feat.王菲"), vec!["陈奕迅", "王菲"]);
        assert_eq!(split("Tizzy T x 万妮达"), vec!["Tizzy T", "万妮达"]);
    }

    #[test]
    fn keeps_band_names_intact() {
        assert_eq!(split("伍佰 & China Blue"), vec!["伍佰 & China Blue"]);
        assert_eq!(split("Simon & Garfunkel"), vec!["Simon & Garfunkel"]);
        assert_eq!(split("AC/DC"), vec!["AC/DC"]);
        assert_eq!(split("Earth, Wind & Fire"), vec!["Earth, Wind & Fire"]);
        assert_eq!(split("Tyler, The Creator"), vec!["Tyler, The Creator"]);
        assert_eq!(split("刀郎"), vec!["刀郎"]);
        assert_eq!(split("A-Lin"), vec!["A-Lin"]);
    }

    #[test]
    fn comma_splits_only_with_cjk() {
        assert_eq!(split("周杰伦, 费玉清"), vec!["周杰伦", "费玉清"]);
        assert_eq!(split("Lana Del Rey, The Weeknd"), vec!["Lana Del Rey, The Weeknd"]);
    }

    #[test]
    fn trims_deduplicates_and_handles_blank() {
        assert!(split("   ").is_empty());
        assert_eq!(split("A-Lin、A-Lin"), vec!["A-Lin"]);
        assert_eq!(split("  张远 ;  韦礼安  "), vec!["张远", "韦礼安"]);
        assert_eq!(split("陈奕迅 feat."), vec!["陈奕迅 feat"]);
    }

    #[test]
    fn matches_credit_members_case_insensitively() {
        assert!(credit_has_artist("A-Lin、叶蒨文", "a-lin"));
        assert!(credit_has_artist("A-Lin、叶蒨文", "叶蒨文"));
        assert!(!credit_has_artist("A-Lin、叶蒨文", "A-Lin、叶蒨文"));
        assert!(!credit_has_artist("刀郎", "周杰伦"));
        assert_eq!(artist_key("  A-Lin  "), "a-lin");
    }
}
