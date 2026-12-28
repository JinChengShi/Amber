//! End-to-end core test against the generated sample library
//! (`scripts/samples/library`, produced by `scripts/make_samples.py`).
//! Skips silently when the sample library has not been generated.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use amber_core::covers;
use amber_core::db::{self, Db};
use amber_core::models::TrackQuery;
use amber_core::scanner;
use amber_core::Amber;
use std::sync::Mutex;

fn samples_dir() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("scripts").join("samples").join("library");
    if p.join("林深 - 琥珀时光").is_dir() {
        Some(p)
    } else {
        None
    }
}

fn tmp_dir(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "amber-it-{}-{}-{}",
        name,
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn sample_library_scans_groups_and_resolves_lyrics() {
    let Some(lib) = samples_dir() else {
        eprintln!("sample library not generated; skipping");
        return;
    };
    let tmp = tmp_dir("sample");
    let db = Db::open(&tmp.join("data")).unwrap();
    let root = lib.to_string_lossy().to_string();
    db.add_scan_root(&root).unwrap();

    let cancel = AtomicBool::new(false);
    let progress = |_p: amber_core::models::ScanProgress| {};
    let res = scanner::scan_library(&db, &[root.clone()], &progress, &cancel).unwrap();
    assert_eq!(res.phase, "done");
    assert_eq!(res.added, 7, "7 audio files expected, readme.txt must be ignored");

    let all = db.list_tracks(&TrackQuery::default()).unwrap();
    assert_eq!(all.len(), 7);

    // --- Tags, formats and duration ---
    let dusk = all.iter().find(|t| t.title == "暮色").expect("暮色 tagged");
    assert_eq!(dusk.artist, "林深");
    assert_eq!(dusk.album, "琥珀时光");
    assert_eq!(dusk.album_artist, "林深");
    assert_eq!(dusk.track_no, 1);
    assert_eq!(dusk.year, 2023);
    assert_eq!(dusk.genre, "流行");
    assert_eq!(dusk.format, "mp3");
    assert_eq!(dusk.sample_rate, 44100);

    let wind = all.iter().find(|t| t.title == "晚风").expect("晚风 flac");
    assert_eq!(wind.format, "flac");
    assert_eq!(wind.track_no, 3);
    assert!(wind.bit_depth >= 16, "flac bit depth reported: {}", wind.bit_depth);

    // --- Untagged file falls back to 未知* ---
    let untagged = all.iter().find(|t| t.filename == "untagged-demo.mp3").expect("untagged");
    assert_eq!(untagged.title, "untagged-demo");
    assert_eq!(untagged.album, db::UNKNOWN_ALBUM);
    assert_eq!(untagged.artist, db::UNKNOWN_ARTIST);

    // --- Grouping ---
    let albums = db.list_albums().unwrap();
    let amber_album = albums.iter().find(|a| a.album == "琥珀时光").expect("album 琥珀时光");
    assert_eq!(amber_album.track_count, 3);
    assert_eq!(amber_album.album_artist, "林深");
    let night = albums.iter().find(|a| a.album == "Night Ferry").expect("album Night Ferry");
    assert_eq!(night.track_count, 2);
    assert!(amber_album.cover_key.is_some(), "sidecar cover.jpg should yield a cover key");
    assert!(night.cover_key.is_some(), "embedded cover should yield a cover key");

    let artists = db.list_artists().unwrap();
    let lin = artists.iter().find(|a| a.name == "林深").expect("artist 林深");
    assert_eq!(lin.track_count, 3);
    assert_eq!(lin.album_count, 1);
    assert!(lin.cover_key.is_some());
    assert!(artists.iter().any(|a| a.name == "Chen Yu"));
    assert!(artists.iter().any(|a| a.name == db::UNKNOWN_ARTIST));

    // --- Cover cache round trip ---
    let key = amber_album.cover_key.clone().unwrap();
    let data_url = covers::cover_data_url(&db.covers_dir, &key).expect("cached cover readable");
    assert!(data_url.starts_with("data:image/jpeg;base64,"), "unexpected data url: {}", &data_url[..40.min(data_url.len())]);

    // --- Search ---
    let sr = db.search("琥珀", 20).unwrap();
    assert!(sr.tracks.iter().any(|t| t.title == "琥珀"));
    let sr2 = db.search("chen", 20).unwrap();
    assert!(sr2.tracks.iter().any(|t| t.album == "Night Ferry"));

    // --- Re-scan skips unchanged files ---
    let res2 = scanner::scan_library(&db, &[root], &progress, &cancel).unwrap();
    assert_eq!(res2.added, 0);
    assert_eq!(res2.skipped, 7);
    let stats = db.library_stats().unwrap();
    assert_eq!(stats.track_count, 7);

    // --- Local .lrc sidecar wins without any network (consumes db) ---
    let mountain = all.iter().find(|t| t.title == "山与海").expect("山与海");
    let doc = Amber::resolve_lyrics(&Mutex::new(db), mountain.id, false, false).unwrap();
    assert_eq!(doc.source, "lrc");
    assert!(doc.lines.len() >= 5, "expected 5 timed lines, got {}", doc.lines.len());
    assert_eq!(doc.lines[0].text, "风吹过山岗");
    assert!(doc.lines[0].time_ms >= 400 && doc.lines[0].time_ms <= 600);
    // [00:10.00][00:16.50] repeated timestamp expands into two lines
    assert_eq!(doc.lines.iter().filter(|l| l.text == "我们是两粒沙").count(), 2);

    let _ = std::fs::remove_dir_all(&tmp);
}
