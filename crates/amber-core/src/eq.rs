//! 10-band graphic equalizer (real-time playback DSP).
//!
//! A cascade of ten peaking biquads (31 Hz – 16 kHz, one octave apart) inserted between the
//! sound-effect stage and the output mixer via a `rodio::Source` adapter. The chain always renders
//! stereo f32; the live configuration lives in an `EqHandle` (lock-free atomics) so moving a
//! slider takes effect on the next audio frame without restarting the current track, and
//! bypassing is a smooth dry/wet crossfade instead of a hard cut.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use serde::{Deserialize, Serialize};

pub const BAND_COUNT: usize = 10;
/// Center frequencies in Hz (one octave apart, 31 Hz – 16 kHz), matching the UI labels.
pub const BAND_FREQS: [f32; BAND_COUNT] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const GAIN_MIN_DB: f32 = -12.0;
pub const GAIN_MAX_DB: f32 = 12.0;

/// Filter quality: ~1.4 gives a roughly one-octave-wide bell, so neighbouring bands sum smoothly.
const Q: f64 = 1.4;
/// How often the processor picks up parameter changes, in stereo frames (~1.5 ms at 44.1 kHz).
const UPDATE_EVERY_FRAMES: u32 = 64;
/// Gain approach speed in dB per update (≈ 9 ms per dB) — smooth, no zipper noise.
const GAIN_STEP_DB: f32 = 0.5;
/// Dry/wet crossfade step per update (≈ 6 ms for a full bypass toggle).
const MIX_STEP: f32 = 0.25;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EqConfig {
    pub enabled: bool,
    /// Preset id ("flat", a builtin id, or a custom preset id).
    pub preset: String,
    /// Band gains in dB from low to high frequency (always `BAND_COUNT` entries after sanitizing).
    pub gains: Vec<f32>,
}

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: "flat".into(),
            gains: vec![0.0; BAND_COUNT],
        }
    }
}

impl EqConfig {
    /// Repairs a config read from disk or sent by the UI: fixes the band count, clamps each gain
    /// to ±12 dB and rounds to 0.1 dB.
    pub fn sanitized(mut self) -> Self {
        if self.gains.len() != BAND_COUNT {
            self.gains.resize(BAND_COUNT, 0.0);
        }
        for g in &mut self.gains {
            if !g.is_finite() {
                *g = 0.0;
            }
            *g = ((g.clamp(GAIN_MIN_DB, GAIN_MAX_DB)) * 10.0).round() / 10.0;
        }
        if self.preset.trim().is_empty() {
            self.preset = "flat".into();
        }
        self
    }

    pub fn is_flat(&self) -> bool {
        self.gains.iter().all(|g| g.abs() < 0.05)
    }
}

/// A selectable equalizer preset shown in the picker.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqPreset {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub gains: Vec<f32>,
}

fn preset(id: &str, name: &str, desc: &str, gains: [f32; BAND_COUNT]) -> EqPreset {
    EqPreset {
        id: id.into(),
        name: name.into(),
        desc: desc.into(),
        gains: gains.to_vec(),
    }
}

/// Builtin presets, in display order. First entry is always the flat/off curve.
pub fn builtin_presets() -> Vec<EqPreset> {
    vec![
        preset("flat", "平直", "所有频段归零，不改动声音", [0.0; BAND_COUNT]),
        preset(
            "pop",
            "流行",
            "中频略收，人声与节奏更突出",
            [1.5, 2.5, 1.5, 0.0, -1.0, -1.0, 0.0, 1.5, 2.5, 2.5],
        ),
        preset(
            "rock",
            "摇滚",
            "高低两端抬升，鼓点与吉他更有冲击力",
            [3.5, 2.5, 1.0, 0.0, -1.5, -0.5, 1.5, 3.0, 4.0, 4.0],
        ),
        preset(
            "jazz",
            "爵士",
            "低频温厚、高频通透，保留中频细节",
            [3.0, 2.0, 1.0, 1.5, -1.0, -1.0, 0.0, 1.5, 2.5, 3.0],
        ),
        preset(
            "classical",
            "古典",
            "两端舒展、中频平顺，适合小编制与交响",
            [3.0, 2.5, 1.0, 0.0, -1.0, -1.0, 0.0, 1.5, 3.0, 3.5],
        ),
        preset(
            "bass",
            "低音增强",
            "强化下潜与鼓点，其余频段保持原样",
            [6.0, 4.5, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ),
        preset(
            "vocal",
            "人声",
            "突出中频人声，收敛低频轰鸣与齿音",
            [-2.5, -2.0, -0.5, 2.0, 4.0, 4.0, 2.5, 0.5, -1.0, -1.5],
        ),
        preset(
            "electronic",
            "电子",
            "下潜有力、高频明亮，适合电子与舞曲",
            [4.0, 3.0, 1.0, 0.0, -2.0, 0.5, 1.5, 3.0, 4.0, 4.5],
        ),
    ]
}

// ---------------------------------------------------------------------------- live handle

struct EqInner {
    enabled: AtomicBool,
    /// Band gains in centi-dB (hundredths of a dB) so they fit in atomics.
    gains_cdb: [AtomicI32; BAND_COUNT],
    rev: AtomicU64,
}

/// Lock-free shareable equalizer state: written by the UI/command thread, read by the audio thread.
#[derive(Clone)]
pub struct EqHandle {
    inner: Arc<EqInner>,
}

impl EqHandle {
    pub fn new(cfg: &EqConfig) -> Self {
        let cfg = cfg.clone().sanitized();
        let inner = EqInner {
            enabled: AtomicBool::new(cfg.enabled),
            gains_cdb: std::array::from_fn(|i| AtomicI32::new((cfg.gains[i] * 100.0).round() as i32)),
            rev: AtomicU64::new(1),
        };
        Self { inner: Arc::new(inner) }
    }

    /// Applies a new configuration; safe to call from any thread while audio is playing.
    pub fn update(&self, cfg: &EqConfig) {
        let cfg = cfg.clone().sanitized();
        self.inner.enabled.store(cfg.enabled, Ordering::Relaxed);
        for (slot, g) in self.inner.gains_cdb.iter().zip(cfg.gains.iter()) {
            slot.store((g * 100.0).round() as i32, Ordering::Relaxed);
        }
        self.inner.rev.fetch_add(1, Ordering::Release);
    }

    pub fn config_snapshot(&self) -> EqConfig {
        EqConfig {
            enabled: self.inner.enabled.load(Ordering::Relaxed),
            preset: String::new(),
            gains: gains_from(&self.inner),
        }
    }

    fn revision(&self) -> u64 {
        self.inner.rev.load(Ordering::Acquire)
    }

    fn enabled(&self) -> bool {
        self.inner.enabled.load(Ordering::Relaxed)
    }

    fn gains(&self) -> [f32; BAND_COUNT] {
        std::array::from_fn(|i| self.inner.gains_cdb[i].load(Ordering::Relaxed) as f32 / 100.0)
    }
}

fn gains_from(inner: &EqInner) -> Vec<f32> {
    inner
        .gains_cdb
        .iter()
        .map(|a| a.load(Ordering::Relaxed) as f32 / 100.0)
        .collect()
}

// ---------------------------------------------------------------------------- biquad

/// Direct-form-II transposed peaking EQ band (RBJ cookbook).
#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn bypass() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }

    fn peaking(sr: f64, f0: f64, gain_db: f64) -> Self {
        if gain_db.abs() < 0.01 || sr <= 0.0 {
            return Self::bypass();
        }
        // Keep the center frequency safely below Nyquist on low sample-rate material.
        let freq = f0.min(sr * 0.45);
        let a = 10f64.powf(gain_db as f64 / 40.0);
        let w0 = 2.0 * PI * freq / sr;
        let alpha = w0.sin() / (2.0 * Q);
        let cos = w0.cos();
        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos;
        let a2 = 1.0 - alpha / a;
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0, z1: 0.0, z2: 0.0 }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

// ---------------------------------------------------------------------------- processor

struct EqProcessor {
    sr: f64,
    bands: [[Biquad; BAND_COUNT]; 2],
    cur: [f32; BAND_COUNT],
    target: [f32; BAND_COUNT],
    mix: f32,
    want: bool,
    last_rev: u64,
    countdown: u32,
}

impl EqProcessor {
    fn new(sr: f64, eq: &EqHandle) -> Self {
        let mut p = Self {
            sr,
            bands: [[Biquad::bypass(); BAND_COUNT]; 2],
            cur: [0.0; BAND_COUNT],
            target: [0.0; BAND_COUNT],
            mix: 0.0,
            want: false,
            last_rev: 0,
            countdown: 0,
        };
        p.pull(eq);
        p.cur = p.target;
        p.mix = if p.want { 1.0 } else { 0.0 };
        p.rebuild();
        p
    }

    fn pull(&mut self, eq: &EqHandle) {
        let rev = eq.revision();
        if rev == self.last_rev {
            return;
        }
        self.last_rev = rev;
        self.want = eq.enabled();
        let g = eq.gains();
        self.target.copy_from_slice(&g);
    }

    fn rebuild(&mut self) {
        for i in 0..BAND_COUNT {
            let gain = self.cur[i] as f64;
            for ch in 0..2 {
                let old = self.bands[ch][i];
                let mut next = Biquad::peaking(self.sr, BAND_FREQS[i] as f64, gain);
                // Preserve the filter memory across coefficient updates to avoid clicks.
                next.z1 = old.z1;
                next.z2 = old.z2;
                self.bands[ch][i] = next;
            }
        }
    }

    /// Periodic parameter ramp: move band gains toward their targets and crossfade dry/wet.
    fn tick(&mut self, eq: &EqHandle) {
        self.pull(eq);
        let mut changed = false;
        for i in 0..BAND_COUNT {
            let t = self.target[i];
            let d = t - self.cur[i];
            if d.abs() > 1e-4 {
                let step = d.clamp(-GAIN_STEP_DB, GAIN_STEP_DB);
                self.cur[i] += step;
                if (t - self.cur[i]).abs() < 0.005 {
                    self.cur[i] = t;
                }
                changed = true;
            }
        }
        if changed {
            self.rebuild();
        }
        let mix_target = if self.want { 1.0 } else { 0.0 };
        let dm = mix_target - self.mix;
        if dm.abs() > 1e-4 {
            self.mix = (self.mix + dm.clamp(-MIX_STEP, MIX_STEP)).clamp(0.0, 1.0);
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let wet_possible = self.mix > 0.0 || self.want;
        if !wet_possible {
            return (l, r);
        }
        let mut wl = l as f64;
        let mut wr = r as f64;
        for i in 0..BAND_COUNT {
            wl = self.bands[0][i].process(wl);
            wr = self.bands[1][i].process(wr);
        }
        if self.mix >= 1.0 {
            return (wl as f32, wr as f32);
        }
        let m = self.mix as f64;
        let dry = 1.0 - m;
        ((l as f64 * dry + wl * m) as f32, (r as f64 * dry + wr * m) as f32)
    }

    fn reset(&mut self) {
        for ch in 0..2 {
            for b in &mut self.bands[ch] {
                b.reset();
            }
        }
    }
}

/// `rodio::Source` adapter applying the equalizer to a stereo f32 stream.
pub struct EqSource<S> {
    inner: S,
    inner_channels: usize,
    proc: EqProcessor,
    eq: EqHandle,
    pending_r: Option<f32>,
    out_channels: ChannelCount,
    out_rate: SampleRate,
}

impl<S> EqSource<S>
where
    S: Source<Item = f32>,
{
    pub fn new(inner: S, eq: EqHandle) -> Self {
        let sr = inner.sample_rate();
        let channels = inner.channels().get() as usize;
        let proc = EqProcessor::new(sr.get() as f64, &eq);
        Self {
            inner,
            inner_channels: channels.max(1),
            proc,
            eq,
            pending_r: None,
            out_channels: ChannelCount::new(2).expect("stereo channel count"),
            out_rate: sr,
        }
    }
}

impl<S> Iterator for EqSource<S>
where
    S: Source<Item = f32>,
{
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if let Some(v) = self.pending_r.take() {
            return Some(v);
        }
        let first = self.inner.next()?;
        let second = if self.inner_channels >= 2 {
            self.inner.next()?
        } else {
            first
        };
        for _ in 2..self.inner_channels {
            if self.inner.next().is_none() {
                break;
            }
        }
        if self.proc.countdown == 0 {
            self.proc.tick(&self.eq);
            self.proc.countdown = UPDATE_EVERY_FRAMES - 1;
        } else {
            self.proc.countdown -= 1;
        }
        let (l, r) = self.proc.process(first, second);
        self.pending_r = Some(r);
        Some(l)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, None)
    }
}

impl<S> Source for EqSource<S>
where
    S: Source<Item = f32>,
{
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.out_channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.out_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.pending_r = None;
        self.inner.try_seek(pos)?;
        self.proc.reset();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestSource {
        data: Vec<f32>,
        pos: usize,
        channels: u16,
        rate: u32,
        seekable: bool,
    }

    impl Iterator for TestSource {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            let v = self.data.get(self.pos).copied()?;
            self.pos += 1;
            Some(v)
        }
    }

    impl Source for TestSource {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> ChannelCount {
            ChannelCount::new(self.channels).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            SampleRate::new(self.rate).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
        fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
            if !self.seekable {
                return Err(SeekError::NotSupported {
                    underlying_source: "TestSource",
                });
            }
            self.pos = ((pos.as_secs_f64() * self.rate as f64) as usize * self.channels as usize)
                .min(self.data.len());
            Ok(())
        }
    }

    fn stereo_sine(freq: f64, seconds: f64, amp: f64) -> Vec<f32> {
        let n = (44100.0 * seconds) as usize;
        let mut v = Vec::with_capacity(n * 2);
        for i in 0..n {
            let s = (2.0 * PI * freq * i as f64 / 44100.0).sin() as f32 * amp as f32;
            v.push(s);
            v.push(s);
        }
        v
    }

    fn rms(v: &[f32]) -> f64 {
        (v.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / v.len() as f64).sqrt()
    }

    #[test]
    fn config_sanitizes_length_range_and_rounding() {
        let cfg = EqConfig {
            enabled: true,
            preset: "  ".into(),
            gains: vec![f32::NAN, 99.0, -99.0, 3.14159, 1.0],
        }
        .sanitized();
        assert_eq!(cfg.gains.len(), BAND_COUNT);
        assert_eq!(cfg.gains[0], 0.0);
        assert_eq!(cfg.gains[1], GAIN_MAX_DB);
        assert_eq!(cfg.gains[2], GAIN_MIN_DB);
        assert_eq!(cfg.gains[3], 3.1);
        assert_eq!(cfg.gains[4], 1.0);
        assert_eq!(cfg.gains[5], 0.0);
        assert_eq!(cfg.preset, "flat");
        assert!(EqConfig::default().is_flat());
    }

    #[test]
    fn builtin_presets_are_valid_and_flat_is_first() {
        let presets = builtin_presets();
        assert_eq!(presets[0].id, "flat");
        assert!(presets[0].gains.iter().all(|g| *g == 0.0));
        for p in &presets {
            assert_eq!(p.gains.len(), BAND_COUNT, "{}", p.id);
            assert!(p.gains.iter().all(|g| *g >= GAIN_MIN_DB && *g <= GAIN_MAX_DB), "{}", p.id);
        }
    }

    #[test]
    fn bypass_is_bit_exact() {
        let eq = EqHandle::new(&EqConfig::default());
        let input = stereo_sine(440.0, 0.05, 0.5);
        let mut src = EqSource::new(
            TestSource { data: input.clone(), pos: 0, channels: 2, rate: 44100, seekable: true },
            eq,
        );
        let out: Vec<f32> = src.by_ref().collect();
        assert_eq!(out.len(), input.len());
        assert_eq!(out, input);
    }

    #[test]
    fn mono_input_is_processed_to_stereo() {
        let eq = EqHandle::new(&EqConfig {
            enabled: true,
            preset: "custom".into(),
            gains: vec![0.0, 0.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 0.0],
        });
        let mono: Vec<f32> = (0..512).map(|i| ((i as f32) * 0.05).sin() * 0.2).collect();
        let mut src = EqSource::new(
            TestSource { data: mono.clone(), pos: 0, channels: 1, rate: 44100, seekable: true },
            eq,
        );
        assert_eq!(src.channels().get(), 2);
        let out: Vec<f32> = src.by_ref().collect();
        assert_eq!(out.len(), mono.len() * 2);
        assert!(out.chunks(2).all(|c| (c[0] - c[1]).abs() < 1e-6));
    }

    #[test]
    fn boost_lifts_the_center_band_and_moves_other_bands_less() {
        let eq = EqHandle::new(&EqConfig {
            enabled: true,
            preset: "custom".into(),
            gains: vec![0.0, 0.0, 0.0, 0.0, 0.0, 9.0, 0.0, 0.0, 0.0, 0.0],
        });
        let input = stereo_sine(1000.0, 0.5, 0.05);
        let mut src = EqSource::new(
            TestSource { data: input.clone(), pos: 0, channels: 2, rate: 44100, seekable: true },
            eq.clone(),
        );
        let out: Vec<f32> = src.by_ref().collect();
        // Skip the initial crossfade/ramp and compare steady-state energy.
        let tail_in = rms(&input[input.len() - 8000..]);
        let tail_out = rms(&out[out.len() - 8000..]);
        let gain_db = 20.0 * (tail_out / tail_in).log10();
        assert!(gain_db > 7.5 && gain_db < 10.5, "1 kHz boost measured {gain_db:.2} dB");

        // A 60 Hz tone sits two octaves below the boosted band and must change far less.
        let low = stereo_sine(60.0, 0.5, 0.05);
        let mut low_src = EqSource::new(
            TestSource { data: low.clone(), pos: 0, channels: 2, rate: 44100, seekable: true },
            eq,
        );
        let low_out: Vec<f32> = low_src.by_ref().collect();
        let low_db = 20.0 * (rms(&low_out[low_out.len() - 8000..]) / rms(&low[low.len() - 8000..])).log10();
        assert!(low_db.abs() < 3.0, "60 Hz should stay near unity, got {low_db:.2} dB");
    }

    #[test]
    fn source_tracks_atomic_changes_and_seek_resets_state() {
        let eq = EqHandle::new(&EqConfig::default());
        let input = stereo_sine(1000.0, 0.3, 0.05);
        let mut src = EqSource::new(
            TestSource { data: input.clone(), pos: 0, channels: 2, rate: 44100, seekable: true },
            eq.clone(),
        );
        let head: Vec<f32> = (&mut src).take(2000).collect();
        assert_eq!(head, input[..2000]);

        eq.update(&EqConfig {
            enabled: true,
            preset: "custom".into(),
            gains: vec![0.0, 0.0, 0.0, 0.0, 0.0, 9.0, 0.0, 0.0, 0.0, 0.0],
        });
        let tail: Vec<f32> = (&mut src).take(20000).collect();
        assert!(rms(&tail[tail.len() - 4000..]) > rms(&head) * 1.5, "boost should apply mid-stream");

        src.try_seek(Duration::from_millis(50)).expect("seekable");
        assert!(src.next().is_some());

        let mut mono_unseekable = EqSource::new(
            TestSource { data: vec![0.0; 8], pos: 0, channels: 2, rate: 44100, seekable: false },
            eq,
        );
        assert!(mono_unseekable.try_seek(Duration::from_millis(5)).is_err());
    }
}
