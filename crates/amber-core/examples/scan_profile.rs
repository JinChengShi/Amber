// Ad-hoc profile: where does scan time go (tag parse vs cover decode/resize/encode)?
// Usage: cargo run -p amber-core --example scan_profile -- "E:\音乐" 200

use std::time::Instant;


fn main() {
    let root = std::env::args().nth(1).expect("root folder");
    let limit: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(200);
    let mut files = Vec::new();
    for e in walkdir::WalkDir::new(&root).into_iter().flatten() {
        if e.file_type().is_file() && amber_core::scanner::is_audio_file(e.path()) {
            files.push(e.path().to_path_buf());
            if files.len() >= limit {
                break;
            }
        }
    }
    let mut t_lofty = 0u128;
        let mut t_dec = 0u128;
    let mut t_resize = 0u128;
    let mut t_enc = 0u128;
    let mut bytes_total = 0usize;
    let mut n_pic = 0usize;
    for f in &files {
        let t = Instant::now();
        let tagged = lofty::read_from_path(f).ok();
        t_lofty += t.elapsed().as_micros();

        let pic_bytes: Option<Vec<u8>> = tagged.as_ref().and_then(|tf| {
            use lofty::file::TaggedFileExt;
            use lofty::picture::PictureType;
            use lofty::tag::Accessor;
            let _ = tf.primary_tag().map(|t| t.title());
            let tag = tf.primary_tag().or_else(|| tf.first_tag())?;
            let pics = tag.pictures();
            let pick = pics
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| pics.first())?;
            Some(pick.data().to_vec())
        });
        let Some(pb) = pic_bytes else { continue };
        n_pic += 1;
        bytes_total += pb.len();
        let t = Instant::now();
        let loaded = image::load_from_memory(&pb);
        t_dec += t.elapsed().as_micros();
        if let Ok(img) = loaded {
            let t = Instant::now();
            let thumb = img.thumbnail(640, 640);
            let rgb = thumb.to_rgb8();
            t_resize += t.elapsed().as_micros();
            let t = Instant::now();
                        let dynimg = image::DynamicImage::ImageRgb8(rgb);
            let mut buf = Vec::new();
            let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 84).encode_image(&dynimg);
            t_enc += t.elapsed().as_micros();
        }
    }
    let n = files.len().max(1) as f64;
    println!("files={} with_cover={} avg_cover_kb={:.0}", files.len(), n_pic, bytes_total as f64 / n_pic.max(1) as f64 / 1024.0);
    println!("per file: lofty={:.1}ms decode={:.1}ms resize={:.1}ms encode={:.1}ms", t_lofty as f64 / 1000.0 / n, t_dec as f64 / 1000.0 / n, t_resize as f64 / 1000.0 / n, t_enc as f64 / 1000.0 / n);
    println!("cores={:?}", std::thread::available_parallelism());
}
