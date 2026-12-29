//! Real-time audio visualisation tap: a lock-free ring of mono samples plus stereo RMS / peak
//! meters. The audio thread only writes (no locks, no allocation); the UI polls `frame()` at
//! display rate, which runs a 2048-point FFT and maps the spectrum to logarithmic bands.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use serde::{Deserialize, Serialize};

pub const RING_LEN: usize = 8192; // must be a power of two
const RING_MASK: usize = RING_LEN - 1;
pub const FFT_SIZE: usize = 2048;
pub const BAND_COUNT: usize = 64;
pub const WAVE_POINTS: usize = 256;
const WAVE_SPAN: usize = 1024;
const METER_BLOCK: u32 = 1024;

/// One frame of analysis data for the visualiser UI.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VisFrame {
    /// True while a track is feeding samples (not stopped / paused).
    pub active: bool,
    pub sample_rate: u32,
    /// `BAND_COUNT` values in 0..1 (30 Hz – 16 kHz, log spaced, dB mapped).
    pub bands: Vec<f32>,
    /// `WAVE_POINTS` oscilloscope samples in −1..1 (last ~23 ms at 44.1 kHz).
    pub wave: Vec<f32>,
    /// Stereo RMS level in dBFS (`[left, right]`).
    pub rms: [f32; 2],
    /// Stereo peak level in dBFS (`[left, right]`).
    pub peak: [f32; 2],
}

struct VisInner {
    ring: [AtomicU32; RING_LEN],
    write: AtomicUsize,
    rate: AtomicU32,
    active: AtomicBool,
    rms_l: AtomicU32,
    rms_r: AtomicU32,
    peak_l: AtomicU32,
    peak_r: AtomicU32,
}

/// Cloneable handle shared between the audio source wrapper and the Tauri command layer.
#[derive(Clone)]
pub struct VisHandle {
    inner: Arc<VisInner>,
}

impl Default for VisHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl VisHandle {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(VisInner {
                ring: std::array::from_fn(|_| AtomicU32::new(0)),
                write: AtomicUsize::new(0),
                rate: AtomicU32::new(0),
                active: AtomicBool::new(false),
                rms_l: AtomicU32::new(0),
                rms_r: AtomicU32::new(0),
                peak_l: AtomicU32::new(0),
                peak_r: AtomicU32::new(0),
            }),
        }
    }

    pub fn reset(&self, sample_rate: u32) {
        self.inner.write.store(0, Ordering::Release);
        self.inner.rate.store(sample_rate, Ordering::Relaxed);
        self.inner.active.store(true, Ordering::Relaxed);
        for a in [&self.inner.rms_l, &self.inner.rms_r, &self.inner.peak_l, &self.inner.peak_r] {
            a.store(0, Ordering::Relaxed);
        }
    }

    pub fn set_active(&self, active: bool) {
        self.inner.active.store(active, Ordering::Relaxed);
    }

    /// Called by the audio thread for every stereo frame (mono is mirrored to both channels).
    #[inline]
    pub fn push_stereo(&self, l: f32, r: f32) {
        let idx = self.inner.write.load(Ordering::Relaxed) & RING_MASK;
        self.inner.ring[idx].store(((l + r) * 0.5).to_bits(), Ordering::Relaxed);
        self.inner.write.store(idx.wrapping_add(1), Ordering::Release);
    }

    /// Publishes one block's stereo RMS and peak levels (linear amplitude).
    #[inline]
    pub fn publish_meters(&self, rms_l: f32, rms_r: f32, peak_l: f32, peak_r: f32) {
        self.inner.rms_l.store(rms_l.to_bits(), Ordering::Relaxed);
        self.inner.rms_r.store(rms_r.to_bits(), Ordering::Relaxed);
        self.inner.peak_l.store(peak_l.to_bits(), Ordering::Relaxed);
        self.inner.peak_r.store(peak_r.to_bits(), Ordering::Relaxed);
    }

    /// Computes a fresh analysis frame from the latest samples.
    pub fn frame(&self) -> VisFrame {
        let rate = self.inner.rate.load(Ordering::Relaxed);
        let write = self.inner.write.load(Ordering::Acquire);
        let sample_at = |back: usize| -> f32 {
            let idx = write.wrapping_sub(back) & RING_MASK;
            f32::from_bits(self.inner.ring[idx].load(Ordering::Relaxed))
        };

        let to_db = |bits: &AtomicU32| -> f32 {
            let v = f32::from_bits(bits.load(Ordering::Relaxed)).max(1e-6);
            20.0 * v.log10()
        };
        let mut frame = VisFrame {
            active: self.inner.active.load(Ordering::Relaxed) && rate > 0,
            sample_rate: rate,
            bands: vec![0.0; BAND_COUNT],
            wave: vec![0.0; WAVE_POINTS],
            rms: [to_db(&self.inner.rms_l), to_db(&self.inner.rms_r)],
            peak: [to_db(&self.inner.peak_l), to_db(&self.inner.peak_r)],
        };
        if rate == 0 {
            return frame;
        }

        // --- oscilloscope: WAVE_SPAN samples ending near "now", decimated to WAVE_POINTS.
        // The capture is aligned to a rising zero-crossing (like a hardware scope's trigger) so a
        // steady note holds still instead of jumping to a new phase on every polled frame.
        let step = WAVE_SPAN / WAVE_POINTS;
        let mut trig = WAVE_SPAN - 1;
        let search_end = (WAVE_SPAN * 2).min(RING_LEN - WAVE_SPAN);
        for b in (WAVE_SPAN - 1)..search_end {
            if sample_at(b) < 0.0 && sample_at(b - 1) >= 0.0 {
                trig = b;
                break;
            }
        }
        for (i, out) in frame.wave.iter_mut().enumerate() {
            *out = sample_at(trig - i * step);
        }

        // --- spectrum: Hann-windowed FFT of the latest FFT_SIZE samples
        let mut re = [0.0f32; FFT_SIZE];
        let mut im = [0.0f32; FFT_SIZE];
        for i in 0..FFT_SIZE {
            let s = sample_at(FFT_SIZE - 1 - i);
            let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT_SIZE as f32).cos();
            re[i] = s * w;
        }
        fft(&mut re, &mut im);
        // Single-sided amplitude of a full-scale sine at its bin ≈ `mag`, with Hann coherent gain 0.5.
        let bin_amp = |k: usize| -> f32 {
            let mag = (re[k] * re[k] + im[k] * im[k]).sqrt();
            mag * 4.0 / FFT_SIZE as f32
        };

        let nyquist = rate as f32 * 0.5;
        let f_lo = 30.0f32;
        let f_hi = nyquist.min(16000.0);
        let bin_hz = rate as f32 / FFT_SIZE as f32;
        let mut lo_bin = 1usize;
        for b in 0..BAND_COUNT {
            let f0 = f_lo * (f_hi / f_lo).powf(b as f32 / BAND_COUNT as f32);
            let f1 = f_lo * (f_hi / f_lo).powf((b + 1) as f32 / BAND_COUNT as f32);
            let k0 = ((f0 / bin_hz).floor() as usize).max(lo_bin).min(FFT_SIZE / 2 - 1);
            let k1 = ((f1 / bin_hz).ceil() as usize).max(k0 + 1).min(FFT_SIZE / 2);
            let mut peak = 0.0f32;
            for k in k0..k1 {
                peak = peak.max(bin_amp(k));
            }
            // Keep a small floor so very low bands still show something on silence-free passages.
            let db = 20.0 * peak.max(1e-5).log10();
            // −72 dB .. 0 dB mapped to 0..1
            frame.bands[b] = ((db + 72.0) / 72.0).clamp(0.0, 1.0);
            lo_bin = k1;
        }
        frame
    }
}

/// In-place iterative radix-2 FFT (length must be a power of two).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert_eq!(n, im.len());
    debug_assert!(n.is_power_of_two());
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        let (wlen_r, wlen_i) = (ang.cos(), ang.sin());
        let half = len / 2;
        let mut i = 0usize;
        while i < n {
            let (mut wr, mut wi) = (1.0f32, 0.0f32);
            for k in 0..half {
                let a = i + k;
                let b = a + half;
                let v_r = re[b] * wr - im[b] * wi;
                let v_i = re[b] * wi + im[b] * wr;
                let u_r = re[a];
                let u_i = im[a];
                re[a] = u_r + v_r;
                im[a] = u_i + v_i;
                re[b] = u_r - v_r;
                im[b] = u_i - v_i;
                let next_r = wr * wlen_r - wi * wlen_i;
                wi = wr * wlen_i + wi * wlen_r;
                wr = next_r;
            }
            i += len;
        }
        len <<= 1;
    }
}

/// Wraps a stereo f32 source and feeds the visualiser on every frame. Transparent to the audio.
pub struct VisSource<S> {
    inner: S,
    vis: VisHandle,
    parity: u8,
    left: f32,
    acc_l: f64,
    acc_r: f64,
    peak_l: f32,
    peak_r: f32,
    acc_n: u32,
}

impl<S> VisSource<S>
where
    S: Source<Item = f32>,
{
    pub fn new(inner: S, vis: VisHandle) -> Self {
        vis.reset(inner.sample_rate().get());
        Self {
            inner,
            vis,
            parity: 0,
            left: 0.0,
            acc_l: 0.0,
            acc_r: 0.0,
            peak_l: 0.0,
            peak_r: 0.0,
            acc_n: 0,
        }
    }
}

impl<S> Iterator for VisSource<S>
where
    S: Source<Item = f32>,
{
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let v = self.inner.next()?;
        if self.parity == 0 {
            self.left = v;
            self.parity = 1;
        } else {
            let (l, r) = (self.left, v);
            self.vis.push_stereo(l, r);
            self.acc_l += l as f64 * l as f64;
            self.acc_r += r as f64 * r as f64;
            self.peak_l = self.peak_l.max(l.abs());
            self.peak_r = self.peak_r.max(r.abs());
            self.acc_n += 1;
            if self.acc_n >= METER_BLOCK {
                let n = self.acc_n as f64;
                self.vis.publish_meters(
                    (self.acc_l / n).sqrt() as f32,
                    (self.acc_r / n).sqrt() as f32,
                    self.peak_l,
                    self.peak_r,
                );
                self.acc_l = 0.0;
                self.acc_r = 0.0;
                self.peak_l = 0.0;
                self.peak_r = 0.0;
                self.acc_n = 0;
            }
            self.parity = 0;
        }
        Some(v)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for VisSource<S>
where
    S: Source<Item = f32>,
{
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }
    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_finds_tone_bin() {
        let n = 1024;
        let mut re = vec![0.0f32; n];
        let mut im = vec![0.0f32; n];
        // 64 cycles across 1024 samples => bin 64
        for i in 0..n {
            re[i] = (std::f32::consts::TAU * 64.0 * i as f32 / n as f32).cos();
        }
        fft(&mut re, &mut im);
        let mag = |k: usize| (re[k] * re[k] + im[k] * im[k]).sqrt();
        let peak_bin = (0..n / 2)
            .max_by(|&a, &b| mag(a).partial_cmp(&mag(b)).unwrap())
            .unwrap();
        assert_eq!(peak_bin, 64);
        assert!((mag(64) - n as f32 / 2.0).abs() < 1.0);
    }

    #[test]
    fn frame_maps_sine_to_expected_band_and_meters() {
        let vis = VisHandle::new();
        vis.reset(48000);
        let n = 48000usize;
        let samples: Vec<f32> = (0..n)
            .map(|i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / 48000.0).sin())
            .collect();
        let block = METER_BLOCK as usize;
        for (i, &s) in samples.iter().enumerate() {
            vis.push_stereo(s, s * 0.5);
            if (i + 1) % block == 0 {
                let slice = &samples[i + 1 - block..=i];
                let rms_l = (slice.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / block as f64).sqrt();
                let pk = slice.iter().fold(0f32, |a, &v| a.max(v.abs()));
                vis.publish_meters(rms_l as f32, (rms_l * 0.5) as f32, pk, pk * 0.5);
            }
        }
        let f = vis.frame();
        assert!(f.active);
        assert_eq!(f.sample_rate, 48000);
        assert_eq!(f.bands.len(), BAND_COUNT);
        assert_eq!(f.wave.len(), WAVE_POINTS);
        // 1 kHz sits in the middle of the log range: expect the strongest band there.
        let peak_band = f
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap()
            .0;
        let expected = (BAND_COUNT as f32 * (1000.0f32 / 30.0).ln() / (16000.0f32 / 30.0).ln()) as usize;
        assert!((peak_band as i32 - expected as i32).abs() <= 2, "band {peak_band} vs {expected}");
        assert!(f.bands[peak_band] > 0.7, "peak band {}", f.bands[peak_band]);
        // RMS of a 0.5-amplitude sine is 0.3536 => -9.03 dBFS; peak -6.02 dBFS.
        assert!((f.rms[0] - 20.0 * 0.3536f32.log10()).abs() < 0.6, "rms {:?}", f.rms);
        assert!((f.peak[0] - (-6.02)).abs() < 0.3, "peak {:?}", f.peak);
        assert!(f.rms[1] < f.rms[0]);
    }

    #[test]
    fn oscilloscope_triggers_on_rising_zero_crossing() {
        let vis = VisHandle::new();
        vis.reset(48000);
        // 1 kHz sine: period 48 samples, so a rising crossing is always found within the search
        // window and the captured trace must start right at it (negative sample, then rising).
        for i in 0..6000usize {
            let s = 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / 48000.0).sin();
            vis.push_stereo(s, s);
        }
        let f = vis.frame();
        assert!(f.wave[0] <= 0.0, "wave starts at {}", f.wave[0]);
        assert!(f.wave[0] > -0.2, "trigger sits on the crossing, got {}", f.wave[0]);
        // `step` is 4 samples = 30° of phase, so the next displayed point is clearly positive.
        assert!(f.wave[1] > 0.1, "wave should rise after the trigger, got {}", f.wave[1]);
        // Calling frame() again without new audio returns the same stable trace.
        let g = vis.frame();
        assert_eq!(f.wave, g.wave);
    }

    #[test]
    fn silent_frame_reports_floor() {
        let vis = VisHandle::new();
        vis.reset(44100);
        let f = vis.frame();
        assert!(f.active);
        assert!(f.bands.iter().all(|&b| b <= 0.02));
        assert!(f.rms[0] <= -100.0);
    }

    #[test]
    fn inactive_before_any_source() {
        let vis = VisHandle::new();
        let f = vis.frame();
        assert!(!f.active);
        assert_eq!(f.bands.len(), BAND_COUNT);
    }
}
