//! Manual probe for the online lyrics pipeline. Usage:
//!   cargo run -p amber-core --example lyrics_probe -- "标题" "艺人" "专辑" 时长毫秒
//! With no arguments it runs two sample queries.

use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let queries: Vec<(String, String, String, i64)> = if args.len() >= 3 {
        vec![(
            args[0].clone(),
            args[1].clone(),
            args[2].clone(),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0),
        )]
    } else {
        vec![
            ("琥珀".into(), "林深".into(), "琥珀时光".into(), 31033),
            ("山与海".into(), "苏禾".into(), "山与海".into(), 22047),
            ("Night Ferry".into(), "Chen Yu".into(), "Night Ferry".into(), 28000),
        ]
    };
    for (title, artist, album, dur) in queries {
        let t0 = Instant::now();
        let r = amber_core::lyrics::fetch_online_lyrics(&title, &artist, &album, dur);
        let ms = t0.elapsed().as_millis();
        match r {
            Some(doc) => println!(
                "[{title}] -> source={} kind={} lines={} in {} ms",
                doc.source,
                doc.kind,
                doc.lines.len(),
                ms
            ),
            None => println!("[{title}] -> none in {ms} ms"),
        }
        let t1 = Instant::now();
        let probe = amber_core::lyrics::probe_online_sources(&title, &artist, dur);
        println!("    per-source probe in {} ms: {:?}", t1.elapsed().as_millis(), probe);
    }
}
