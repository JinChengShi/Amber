//! Helpers for the "encrypted music unlock / export" page: collects candidate files,
//! inspects them without decrypting, exports decoded plaintext (or MP3 transcodes) and
//! imports them into the library index.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use super::qmc;
use super::{cache_key, detect_kind, ensure_cached, is_encrypted_path, peek_cached, Kind, UnlockOptions};

/// Safety limit when adding a folder on the unlock page.
pub const MAX_FILES: usize = 3000;

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Best-effort container code for UI display ("ncm", "kgm", "kgma"…, "qmc2", "plain").
pub fn kind_code(path: &Path) -> String {
    let ext = ext_of(path);
    match detect_kind(path) {
        Some(Kind::Qmc1) if qmc::is_v2_only_ext(&ext) => "qmc2".into(),
        Some(Kind::Kgm) if ext == "kgma" => "kgma".into(),
        Some(k) => k.code().into(),
        None => "plain".into(),
    }
}

pub fn kind_label(path: &Path) -> String {
    let ext = ext_of(path);
    match detect_kind(path) {
        Some(Kind::Ncm) => "网易云 NCM".into(),
        Some(Kind::Kgm) => {
            if ext == "kgma" {
                "酷狗 KGMA".into()
            } else {
                "酷狗 KGM".into()
            }
        }
        Some(Kind::Vpr) => "酷狗 VPR".into(),
        Some(Kind::Kgg) => "酷狗 KGG".into(),
        Some(Kind::Kwm) => "酷我 KWM".into(),
        Some(Kind::Qmc1) | Some(Kind::Qmc2) => "QQ 音乐 QMC".into(),
        None => {
            if ext.is_empty() {
                "音频".into()
            } else {
                ext.to_ascii_uppercase()
            }
        }
    }
}

fn is_supported(path: &Path) -> bool {
    crate::scanner::is_audio_file(path)
}

fn push_unique(out: &mut Vec<String>, seen: &mut HashSet<String>, path: &Path) {
    if out.len() >= MAX_FILES {
        return;
    }
    let s = path.to_string_lossy().to_string();
    let key = s.to_lowercase();
    if seen.insert(key) {
        out.push(s);
    }
}

/// Expands files and folders (recursively) into a list of supported audio / encrypted files.
pub fn collect_paths(inputs: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for input in inputs {
        let raw = input.trim().trim_matches('"');
        if raw.is_empty() {
            continue;
        }
        let p = PathBuf::from(raw);
        if p.is_file() {
            if is_supported(&p) {
                push_unique(&mut out, &mut seen, &p);
            }
            continue;
        }
        if !p.is_dir() {
            continue;
        }
        let walker = WalkDir::new(&p).follow_links(false).into_iter().filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                let name = e.file_name().to_string_lossy();
                !(name.starts_with('.') || name == "$RECYCLE.BIN" || name == "System Volume Information")
            } else {
                true
            }
        });
        for entry in walker.filter_map(|e| e.ok()) {
            if entry.file_type().is_file() && is_supported(entry.path()) {
                push_unique(&mut out, &mut seen, entry.path());
                if out.len() >= MAX_FILES {
                    return out;
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockCandidate {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub kind: String,
    pub kind_label: String,
    pub ext: String,
    pub is_encrypted: bool,
    pub plain_audio: bool,
    pub cached: bool,
    pub cached_ext: Option<String>,
}

fn inspect_one(path: &Path, data_dir: &Path) -> UnlockCandidate {
    let encrypted = is_encrypted_path(path);
    let cached = peek_cached(data_dir, path);
    UnlockCandidate {
        path: path.to_string_lossy().to_string(),
        name: path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string(),
        size: fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        kind: kind_code(path),
        kind_label: kind_label(path),
        ext: ext_of(path),
        is_encrypted: encrypted,
        plain_audio: !encrypted,
        cached: cached.is_some(),
        cached_ext: cached.map(|(_, e)| e),
    }
}

/// Collects + inspects paths for the unlock page.
pub fn collect_candidates(inputs: &[String], data_dir: &Path) -> Vec<UnlockCandidate> {
    collect_paths(inputs).iter().map(|p| inspect_one(Path::new(p), data_dir)).collect()
}

/// Inspects already-collected file paths (no directory expansion).
pub fn inspect_files(paths: &[String], data_dir: &Path) -> Vec<UnlockCandidate> {
    paths.iter().map(|p| inspect_one(Path::new(p), data_dir)).collect()
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockExportRequest {
    pub path: String,
    pub dest_dir: String,
    /// "original" (plaintext in its real container), "mp3", "flac" or "wav".
    pub format: String,
    /// Optional manual QQ Music eKey for `musicex` / `STag` containers.
    pub ekey: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockExportResult {
    pub path: String,
    pub ok: bool,
    pub output: Option<String>,
    pub ext: Option<String>,
    pub kind: Option<String>,
    pub bytes: Option<u64>,
    pub error: Option<String>,
}

fn fail(path: &Path, msg: String) -> UnlockExportResult {
    UnlockExportResult {
        path: path.to_string_lossy().to_string(),
        ok: false,
        output: None,
        ext: None,
        kind: None,
        bytes: None,
        error: Some(msg),
    }
}

fn unique_dest(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 1..10_000 {
        let p = dir.join(format!("{stem} ({n}).{ext}"));
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{stem}.{}.{ext}", std::process::id()))
}

fn copy_atomic(src: &Path, dest: &Path) -> Result<u64, String> {
    let parent = dest.parent().ok_or_else(|| "输出路径无效".to_string())?;
    let tmp = parent.join(format!(
        ".{}.{}.part",
        dest.file_name().and_then(|s| s.to_str()).unwrap_or("out"),
        std::process::id()
    ));
    if let Err(e) = fs::copy(src, &tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("写入失败：{e}"));
    }
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("保存文件失败：{e}"));
    }
    let len = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    if len == 0 {
        let _ = fs::remove_file(dest);
        return Err("输出为空文件".into());
    }
    Ok(len)
}

fn wav_codec(src: &Path) -> &'static str {
    use lofty::prelude::*;
    let depth = lofty::read_from_path(src)
        .ok()
        .and_then(|t| t.properties().bit_depth())
        .unwrap_or(16);
    if depth > 16 {
        "pcm_s24le"
    } else {
        "pcm_s16le"
    }
}

fn run_ffmpeg(ffmpeg: &str, src: &Path, tmp: &Path, target: &str, with_cover: bool) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"])
        .arg(src)
        .arg("-map")
        .arg("0:a:0");
    if with_cover {
        cmd.args(["-map", "0:v?", "-c:v", "copy"]);
    }
    // Copy container-level metadata and merge stream-level tags (e.g. Ogg Vorbis comments)
    // into the output's global tags so titles survive OGG -> FLAC / MP3 conversions.
    cmd.args(["-map_metadata", "0", "-map_metadata", "0:s:0"]);
    match target {
        "mp3" => {
            cmd.args(["-c:a", "libmp3lame", "-b:a", "320k", "-id3v2_version", "3", "-f", "mp3"]);
        }
        "flac" => {
            cmd.args(["-c:a", "flac", "-compression_level", "8", "-f", "flac"]);
        }
        "wav" => {
            cmd.args(["-c:a", wav_codec(src), "-f", "wav"]);
        }
        other => return Err(format!("不支持的输出格式：{other}")),
    }
    cmd.arg(tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().map_err(|e| format!("无法启动 ffmpeg：{e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg 转码失败").trim().to_string();
    Err(line)
}

fn transcode(src: &Path, dest: &Path, target: &str) -> Result<u64, String> {
    let info = crate::audio_export::ffmpeg_probe(None);
    let ffmpeg = info.path.filter(|_| info.found).ok_or_else(|| "未找到可用的 ffmpeg 转码引擎".to_string())?;
    let parent = dest.parent().ok_or_else(|| "输出路径无效".to_string())?;
    let tmp = parent.join(format!(
        ".{}.{}.part",
        dest.file_name().and_then(|s| s.to_str()).unwrap_or("out"),
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp);
    let mut res = if target == "wav" {
        // The WAV muxer cannot carry a video/cover stream.
        run_ffmpeg(&ffmpeg, src, &tmp, target, false)
    } else {
        let first = run_ffmpeg(&ffmpeg, src, &tmp, target, true);
        if first.is_err() {
            // Some containers carry cover art formats the target cannot hold; retry audio-only.
            let _ = fs::remove_file(&tmp);
            run_ffmpeg(&ffmpeg, src, &tmp, target, false)
        } else {
            first
        }
    };
    if let Err(e) = &res {
        let _ = fs::remove_file(&tmp);
        res = Err(format!("转码为 {} 失败：{e}", target.to_ascii_uppercase()));
    }
    if let Err(e) = res {
        return Err(e);
    }
    if target == "flac" {
        // ffmpeg copies attached covers as picture type 0 (Other); normalize to Front Cover
        // and mirror legacy TRACK/DISC comments to TRACKNUMBER/DISCNUMBER.
        let _ = crate::unlock::tags::normalize(&tmp, "flac");
    }
    let len = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    if len < 512 {
        let _ = fs::remove_file(&tmp);
        return Err("转码失败：输出文件为空".into());
    }
    if let Err(e) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("保存文件失败：{e}"));
    }
    Ok(len)
}

/// Unlocks one encrypted file (or converts one plain audio file) into `dest_dir`.
/// "original" writes the decoded plaintext with its real extension; "mp3" transcodes (or
/// copies an existing MP3). Existing files are never overwritten — a numeric suffix is added.
pub fn export_one(data_dir: &Path, req: &UnlockExportRequest) -> UnlockExportResult {
    let src = Path::new(&req.path);
    if !src.is_file() {
        return fail(src, "文件不存在".into());
    }
    let encrypted = is_encrypted_path(src);
    if !encrypted && !is_supported(src) {
        return fail(src, "不是受支持的音频文件".into());
    }
    let dest_dir_raw = req.dest_dir.trim().trim_matches('"');
    let dest_dir = if dest_dir_raw.is_empty() {
        src.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
    } else {
        PathBuf::from(dest_dir_raw)
    };
    if let Err(e) = fs::create_dir_all(&dest_dir) {
        return fail(src, format!("无法创建输出目录：{e}"));
    }

    let (plain_path, plain_ext, kind) = if encrypted {
        let ekey = req.ekey.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_string());
        let opts = UnlockOptions { ekey, ..Default::default() };
        match ensure_cached(data_dir, src, &opts) {
            Ok(a) => (a.path, a.ext, kind_code(src)),
            Err(e) => return fail(src, e),
        }
    } else {
        (src.to_path_buf(), ext_of(src), "plain".to_string())
    };

    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("audio");
    let fmt = req.format.trim().to_ascii_lowercase();
    let target = match fmt.as_str() {
        "mp3" => "mp3",
        "flac" => "flac",
        "wav" => "wav",
        _ => "original",
    };
    let out_ext = if target == "original" { plain_ext.clone() } else { target.to_string() };
    let dest = unique_dest(&dest_dir, stem, &out_ext);

    let res = if target != "original" && plain_ext != target {
        transcode(&plain_path, &dest, target)
    } else {
        copy_atomic(&plain_path, &dest)
    };
    match res {
        Ok(bytes) => UnlockExportResult {
            path: req.path.clone(),
            ok: true,
            output: Some(dest.to_string_lossy().to_string()),
            ext: Some(out_ext),
            kind: Some(kind),
            bytes: Some(bytes),
            error: None,
        },
        Err(e) => {
            let _ = fs::remove_file(&dest);
            fail(src, e)
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockImportItem {
    pub path: String,
    pub ok: bool,
    pub track_id: Option<i64>,
    pub error: Option<String>,
}

/// Imports the given files into the library index (decoding into the cache as needed).
pub fn import_paths(db: &crate::db::Db, paths: &[String], ekey: Option<&str>) -> Result<Vec<UnlockImportItem>, String> {
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let opts = UnlockOptions {
        ekey: ekey.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_string()),
        ..Default::default()
    };
    let items = crate::scanner::import_files_detailed(db, &files, &opts).map_err(|e| e.to_string())?;
    Ok(items
        .into_iter()
        .map(|it| UnlockImportItem {
            path: it.path,
            ok: it.track_id.is_some(),
            track_id: it.track_id,
            error: it.error,
        })
        .collect())
}

/// Convenience for tests and callers that want the cache key of a candidate.
pub fn candidate_cache_key(path: &Path) -> Option<String> {
    detect_kind(path).map(|k| cache_key(path, k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_supported_files_and_dedups_case_insensitively() {
        let dir = std::env::temp_dir().join(format!("amber-tool-collect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.ncm"), b"x").unwrap();
        fs::write(dir.join("b.txt"), b"x").unwrap();
        fs::write(dir.join("sub").join("c.mp3"), b"x").unwrap();
        let files = collect_paths(&[dir.to_string_lossy().to_string()]);
        assert_eq!(files.len(), 2, "{files:?}");
        assert!(files.iter().any(|f| f.ends_with("a.ncm")));
        assert!(files.iter().any(|f| f.ends_with("c.mp3")));
        let both = collect_paths(&[
            dir.to_string_lossy().to_string(),
            dir.join("a.ncm").to_string_lossy().to_string(),
        ]);
        assert_eq!(both.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_dest_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("amber-tool-uniq-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = unique_dest(&dir, "song", "flac");
        assert_eq!(a.file_name().unwrap(), "song.flac");
        fs::write(&a, b"1").unwrap();
        let b = unique_dest(&dir, "song", "flac");
        assert_eq!(b.file_name().unwrap(), "song (1).flac");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_plain_audio_copies_with_new_name() {
        let dir = std::env::temp_dir().join(format!("amber-tool-export-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("out")).unwrap();
        let src = dir.join("tone.mp3");
        fs::write(&src, b"ID3\x04\0\0\0\0\0\0fake-mp3-payload").unwrap();
        let data = dir.join("data");
        let r = export_one(
            &data,
            &UnlockExportRequest {
                path: src.to_string_lossy().to_string(),
                dest_dir: dir.join("out").to_string_lossy().to_string(),
                format: "original".into(),
                ekey: None,
            },
        );
        assert!(r.ok, "error={:?}", r.error);
        assert_eq!(r.ext.as_deref(), Some("mp3"));
        let out = PathBuf::from(r.output.unwrap());
        assert_eq!(out, dir.join("out").join("tone.mp3"));
        assert_eq!(fs::metadata(&out).unwrap().len(), fs::metadata(&src).unwrap().len());
        // Exporting again picks a new name instead of overwriting.
        let r2 = export_one(
            &data,
            &UnlockExportRequest {
                path: src.to_string_lossy().to_string(),
                dest_dir: dir.join("out").to_string_lossy().to_string(),
                format: "original".into(),
                ekey: None,
            },
        );
        assert!(r2.ok);
        assert_eq!(PathBuf::from(r2.output.unwrap()).file_name().unwrap(), "tone (1).mp3");
        let _ = fs::remove_dir_all(&dir);
    }
}
