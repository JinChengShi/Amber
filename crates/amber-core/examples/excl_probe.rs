//! Manual probe for the WASAPI exclusive backend and the visualisation tap.
//! Run: cargo run -p amber-core --example excl_probe

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use amber_core::exclusive::ExclusiveOut;
use amber_core::vis::{VisFrame, VisHandle, VisSource};
use rodio::buffer::SamplesBuffer;

fn sine_buffer(rate: u32, freq: f32, secs: f32, amp: f32) -> SamplesBuffer {
    let n = (rate as f32 * secs) as usize;
    let mut data = Vec::with_capacity(n * 2);
    for i in 0..n {
        let s = amp * (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin();
        data.push(s);
        data.push(s);
    }
    SamplesBuffer::new(std::num::NonZero::new(2).unwrap(), std::num::NonZero::new(rate).unwrap(), data)
}

fn peak_band(f: &VisFrame) -> (usize, f32) {
    f.bands
        .iter()
        .enumerate()
        .fold((0, 0.0), |acc, (i, &v)| if v > acc.1 { (i, v) } else { acc })
}

fn main() {
    // ---- visualisation tap sanity check (no device needed)
    let vis = VisHandle::new();
    let src = VisSource::new(sine_buffer(48000, 1000.0, 0.4, 0.5), vis.clone());
    let mut peak = 0.0f32;
    let mut count = 0usize;
    for s in src {
        peak = peak.max(s.abs());
        count += 1;
    }
    let frame = vis.frame();
    let (band, level) = peak_band(&frame);
    println!(
        "vis: {count} samples, src peak {peak:.3}, frame rms {:?}, peak {:?}, top band {band} ({level:.2}), active {}",
        frame.rms, frame.peak, frame.active
    );

    // ---- exclusive output probe
    for (rate, bits) in [(44100u32, 16u32), (48000, 24), (96000, 24), (192000, 24)] {
        match ExclusiveOut::open(rate, 2, bits) {
            Ok(out) => {
                println!("exclusive open {rate} Hz / prefer {bits}-bit: OK, format {}", out.format_label);
                let done = Arc::new(AtomicBool::new(false));
                let done2 = done.clone();
                let vis2 = VisHandle::new();
                let source = VisSource::new(sine_buffer(rate, 440.0, 0.5, 0.25), vis2.clone());
                out.set_volume(0.5);
                out.play_source(Box::new(source), Box::new(move || done2.store(true, Ordering::SeqCst)));
                let t0 = Instant::now();
                let mut seen_pos = 0i64;
                while !done.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(2) {
                    std::thread::sleep(Duration::from_millis(50));
                    seen_pos = out.position_ms();
                }
                std::thread::sleep(Duration::from_millis(80));
                let f = vis2.frame();
                let (b, l) = peak_band(&f);
                println!(
                    "  played {seen_pos} ms, done={}, elapsed={:?}, rms {:?}, peak band {b} ({l:.2})",
                    done.load(Ordering::SeqCst),
                    t0.elapsed(),
                    f.rms
                );
                // 2 s playback: sample the reported position over wall-clock time.
                let done5 = Arc::new(AtomicBool::new(false));
                let done6 = done5.clone();
                out.play_source(
                    Box::new(sine_buffer(rate, 440.0, 2.0, 0.25)),
                    Box::new(move || done6.store(true, Ordering::SeqCst)),
                );
                let t1 = Instant::now();
                for _ in 0..10 {
                    std::thread::sleep(Duration::from_millis(200));
                    println!("  t={} ms -> pos={} ms (done={})", t1.elapsed().as_millis(), out.position_ms(), done5.load(Ordering::SeqCst));
                }
                // pause / seek semantics
                out.seek(600);
                std::thread::sleep(Duration::from_millis(250));
                println!("  after seek(600)+250ms -> pos={} ms", out.position_ms());
                out.set_paused(true);
                let p0 = out.position_ms();
                std::thread::sleep(Duration::from_millis(400));
                let p1 = out.position_ms();
                println!("  paused 400ms: pos {p0} -> {p1} ms (stays put={})", (p1 - p0).abs() <= 60);
                out.set_paused(false);
                std::thread::sleep(Duration::from_millis(400));
                println!("  resumed +400ms -> pos={} ms (advancing={})", out.position_ms(), out.position_ms() > p1 + 200);
            }
            Err(e) => println!("exclusive open {rate} Hz / {bits}-bit: FAILED — {e}"),
        }
    }
}
