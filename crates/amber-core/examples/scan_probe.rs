// Ad-hoc benchmark: time a full scan of a real folder into a throwaway database.
// Usage: cargo run -p amber-core --example scan_probe -- "E:\音乐" target/scan-probe-data

use amber_core::db::Db;
use amber_core::scanner;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() {
    let root = std::env::args().nth(1).expect("root folder");
    let data = std::env::args().nth(2).unwrap_or_else(|| "target/scan-probe-data".into());
    let keep = std::env::args().any(|a| a == "keep");
    if !keep {
        let _ = std::fs::remove_dir_all(&data);
    }
    let db = Db::open(std::path::Path::new(&data)).expect("open db");
    db.add_scan_root(&root).expect("add root");
    let cancel = AtomicBool::new(false);
    let t0 = Instant::now();
    let last = std::cell::Cell::new(std::time::Instant::now());
    let res = scanner::scan_library(
        &db,
        &[root.clone()],
        &|p| {
            if last.get().elapsed().as_millis() >= 1000 {
                last.set(std::time::Instant::now());
                eprintln!("progress {} / {} (+{} ~{} skip{})", p.processed, p.total_found, p.added, p.updated, p.skipped);
            }
        },
        &cancel,
    );
    match res {
        Ok(p) => {
            eprintln!(
                "done in {:.2}s: found={} added={} updated={} skipped={} missing={} msg={:?}",
                t0.elapsed().as_secs_f64(),
                p.total_found,
                p.added,
                p.updated,
                p.skipped,
                p.missing,
                p.message
            );
            let stats = db.library_stats().unwrap();
            eprintln!("stats: {:?}", stats);
        }
        Err(e) => eprintln!("scan failed: {e}"),
    }
}
