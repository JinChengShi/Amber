//! Real-time playback sound effects (DSP).
//!
//! Pure-Rust sample-by-sample processing inserted between the decoder and the output mixer via a
//! `rodio::Source` adapter. Every preset shares one signal chain:
//!
//! `vinyl pre-stage → biquad EQ → bass exciter → mid/side width → rotating pan → spatial
//! cross-feed taps → hall reverb → compressor → vinyl crackle/hiss → makeup gain → peak limiter`
//!
//! Presets only configure which stages are active and with what parameters. Switching presets is
//! lock-free (an atomic effect id read once per frame) and takes effect on the next audio frame,
//! so changing the effect mid-song never restarts playback.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use serde::Serialize;

const TWO_PI: f64 = 2.0 * PI;
const SQRT2: f64 = std::f64::consts::SQRT_2;

// ---------------------------------------------------------------------------- catalog

/// Selectable playback sound effects. `Off` keeps the untouched, bit-exact source signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum SoundEffect {
    #[default]
    Off = 0,
    ThreeDPlus,
    Viper,
    ThreeD,
    Surround,
    HifiLive,
    Concert,
    Classical,
    Vocal,
    Panorama,
    Rotate,
    Surround3d,
    Spatial,
    Bass,
    Vinyl,
    Virtual,
}

/// Serializable descriptor for the effect picker UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// Optional short badge shown on the card (e.g. "多声道"); empty when none.
    pub tag: &'static str,
}

impl SoundEffect {
    pub const ALL: [SoundEffect; 15] = [
        SoundEffect::ThreeDPlus,
        SoundEffect::Viper,
        SoundEffect::ThreeD,
        SoundEffect::Surround,
        SoundEffect::HifiLive,
        SoundEffect::Concert,
        SoundEffect::Classical,
        SoundEffect::Vocal,
        SoundEffect::Panorama,
        SoundEffect::Rotate,
        SoundEffect::Surround3d,
        SoundEffect::Spatial,
        SoundEffect::Bass,
        SoundEffect::Vinyl,
        SoundEffect::Virtual,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            SoundEffect::Off => "off",
            SoundEffect::ThreeDPlus => "3d_plus",
            SoundEffect::Viper => "viper",
            SoundEffect::ThreeD => "3d",
            SoundEffect::Surround => "surround",
            SoundEffect::HifiLive => "hifi_live",
            SoundEffect::Concert => "concert",
            SoundEffect::Classical => "classical",
            SoundEffect::Vocal => "vocal",
            SoundEffect::Panorama => "panorama",
            SoundEffect::Rotate => "rotate",
            SoundEffect::Surround3d => "surround3d",
            SoundEffect::Spatial => "spatial",
            SoundEffect::Bass => "bass",
            SoundEffect::Vinyl => "vinyl",
            SoundEffect::Virtual => "virtual",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            SoundEffect::Off => "原声",
            SoundEffect::ThreeDPlus => "3D丽音Plus",
            SoundEffect::Viper => "黑钻蝰蛇",
            SoundEffect::ThreeD => "3D丽音",
            SoundEffect::Surround => "环绕丽音",
            SoundEffect::HifiLive => "HiFi现场",
            SoundEffect::Concert => "演唱会",
            SoundEffect::Classical => "声乐古风",
            SoundEffect::Vocal => "纯净人声",
            SoundEffect::Panorama => "5.1全景",
            SoundEffect::Rotate => "3D旋转",
            SoundEffect::Surround3d => "3D环绕",
            SoundEffect::Spatial => "空间音效",
            SoundEffect::Bass => "超重低音",
            SoundEffect::Vinyl => "黑胶唱片",
            SoundEffect::Virtual => "虚拟环境",
        }
    }

    pub const fn desc(self) -> &'static str {
        match self {
            SoundEffect::Off => "关闭全部处理，保持原始音质",
            SoundEffect::ThreeDPlus => "环绕声场与人声提亮，旗舰级 3D 听感",
            SoundEffect::Viper => "重低音下潜与动态激励，力量感十足",
            SoundEffect::ThreeD => "环绕立体声与清晰人声",
            SoundEffect::Surround => "多声道环绕声场，四周包围感",
            SoundEffect::HifiLive => "现场调音，通透空气感与大动态",
            SoundEffect::Concert => "大型场馆混响，万人现场氛围",
            SoundEffect::Classical => "温润中频与厅堂余韵，东方古典",
            SoundEffect::Vocal => "突出人声、压暗伴奏，K 歌般清晰",
            SoundEffect::Panorama => "多声道全景环绕，前后左右包围",
            SoundEffect::Rotate => "声像绕耳旋转，动态环绕",
            SoundEffect::Surround3d => "强化三维环绕与空间残响",
            SoundEffect::Spatial => "空间音频渲染，声场开阔通透",
            SoundEffect::Bass => "下潜更深的超低频增强",
            SoundEffect::Vinyl => "模拟暖声、底噪与轻微爆豆声",
            SoundEffect::Virtual => "虚拟声学环境，空灵宽广",
        }
    }

    pub const fn tag(self) -> &'static str {
        match self {
            SoundEffect::Surround | SoundEffect::Panorama => "多声道",
            _ => "",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim() {
            "" | "off" => Some(SoundEffect::Off),
            "3d_plus" => Some(SoundEffect::ThreeDPlus),
            "viper" => Some(SoundEffect::Viper),
            "3d" => Some(SoundEffect::ThreeD),
            "surround" => Some(SoundEffect::Surround),
            "hifi_live" => Some(SoundEffect::HifiLive),
            "concert" => Some(SoundEffect::Concert),
            "classical" => Some(SoundEffect::Classical),
            "vocal" => Some(SoundEffect::Vocal),
            "panorama" => Some(SoundEffect::Panorama),
            "rotate" => Some(SoundEffect::Rotate),
            "surround3d" => Some(SoundEffect::Surround3d),
            "spatial" => Some(SoundEffect::Spatial),
            "bass" => Some(SoundEffect::Bass),
            "vinyl" => Some(SoundEffect::Vinyl),
            "virtual" => Some(SoundEffect::Virtual),
            _ => None,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => SoundEffect::ThreeDPlus,
            2 => SoundEffect::Viper,
            3 => SoundEffect::ThreeD,
            4 => SoundEffect::Surround,
            5 => SoundEffect::HifiLive,
            6 => SoundEffect::Concert,
            7 => SoundEffect::Classical,
            8 => SoundEffect::Vocal,
            9 => SoundEffect::Panorama,
            10 => SoundEffect::Rotate,
            11 => SoundEffect::Surround3d,
            12 => SoundEffect::Spatial,
            13 => SoundEffect::Bass,
            14 => SoundEffect::Vinyl,
            15 => SoundEffect::Virtual,
            _ => SoundEffect::Off,
        }
    }
}

/// All selectable effects (without `Off`) in display order.
pub fn catalog() -> Vec<EffectInfo> {
    SoundEffect::ALL
        .iter()
        .map(|fx| EffectInfo {
            id: fx.as_str(),
            name: fx.name(),
            desc: fx.desc(),
            tag: fx.tag(),
        })
        .collect()
}

// ---------------------------------------------------------------------------- primitives

/// RBJ biquad, direct form II transposed, f64 state for numerical stability.
#[derive(Clone, Copy, Default)]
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
    fn from_coeffs(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        let inv = 1.0 / a0;
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn low_pass(sr: f64, freq: f64, q: f64) -> Self {
        let w0 = TWO_PI * freq.min(sr * 0.45) / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let b0 = (1.0 - cos) * 0.5;
        let b1 = 1.0 - cos;
        let b2 = b0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos;
        let a2 = 1.0 - alpha;
        Self::from_coeffs(b0, b1, b2, a0, a1, a2)
    }

    fn high_pass(sr: f64, freq: f64, q: f64) -> Self {
        let w0 = TWO_PI * freq.min(sr * 0.45) / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let b0 = (1.0 + cos) * 0.5;
        let b1 = -(1.0 + cos);
        let b2 = b0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos;
        let a2 = 1.0 - alpha;
        Self::from_coeffs(b0, b1, b2, a0, a1, a2)
    }

    fn peaking(sr: f64, freq: f64, gain_db: f64, q: f64) -> Self {
        let w0 = TWO_PI * freq.min(sr * 0.45) / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let a = 10f64.powf(gain_db / 40.0);
        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos;
        let a2 = 1.0 - alpha / a;
        Self::from_coeffs(b0, b1, b2, a0, a1, a2)
    }

    fn low_shelf(sr: f64, freq: f64, gain_db: f64) -> Self {
        let w0 = TWO_PI * freq.min(sr * 0.45) / sr;
        let (sin, cos) = w0.sin_cos();
        let a = 10f64.powf(gain_db / 40.0);
        let slope = 0.9;
        let alpha = sin * 0.5 * ((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0).sqrt();
        let sqrt_a = a.sqrt();
        let two_sqrt_a_alpha = 2.0 * sqrt_a * alpha;
        let b0 = a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos);
        let a2 = (a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha;
        Self::from_coeffs(b0, b1, b2, a0, a1, a2)
    }

    fn high_shelf(sr: f64, freq: f64, gain_db: f64) -> Self {
        let w0 = TWO_PI * freq.min(sr * 0.45) / sr;
        let (sin, cos) = w0.sin_cos();
        let a = 10f64.powf(gain_db / 40.0);
        let slope = 0.9;
        let alpha = sin * 0.5 * ((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0).sqrt();
        let sqrt_a = a.sqrt();
        let two_sqrt_a_alpha = 2.0 * sqrt_a * alpha;
        let b0 = a * ((a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos);
        let a2 = (a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha;
        Self::from_coeffs(b0, b1, b2, a0, a1, a2)
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Power-of-two circular delay line with fractional read (`read(d)` = sample `d` frames ago).
struct Delay {
    buf: Vec<f64>,
    mask: usize,
    write: usize,
}

impl Delay {
    fn new(max_samples: usize) -> Self {
        let cap = max_samples.max(4).next_power_of_two();
        Self {
            buf: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
        }
    }

    #[inline]
    fn read(&self, delay: f64) -> f64 {
        let d = delay.clamp(1.0, (self.buf.len() - 2) as f64);
        let pos = self.write as f64 - d;
        let i = pos.floor();
        let frac = pos - i;
        let i = i as isize as usize;
        let a = self.buf[i & self.mask];
        let b = self.buf[(i.wrapping_add(1)) & self.mask];
        a + (b - a) * frac
    }

    #[inline]
    fn push(&mut self, x: f64) {
        self.buf[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }

    fn reset(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.write = 0;
    }
}

// ---------------------------------------------------------------------------- reverb (Freeverb-style)

const COMB_TUNINGS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNINGS: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;

struct Comb {
    dl: Delay,
    len: f64,
    feedback: f64,
    damp: f64,
    filter: f64,
}

impl Comb {
    fn new(max_samples: usize) -> Self {
        Self {
            dl: Delay::new(max_samples),
            len: 1.0,
            feedback: 0.0,
            damp: 0.0,
            filter: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let out = self.dl.read(self.len);
        self.filter = out * (1.0 - self.damp) + self.filter * self.damp;
        self.dl.push(x + self.filter * self.feedback);
        out
    }

    fn reset(&mut self) {
        self.dl.reset();
        self.filter = 0.0;
    }
}

struct Allpass {
    dl: Delay,
    len: f64,
    gain: f64,
}

impl Allpass {
    fn new(max_samples: usize) -> Self {
        Self {
            dl: Delay::new(max_samples),
            len: 1.0,
            gain: 0.5,
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let buf = self.dl.read(self.len);
        let out = -x + buf;
        self.dl.push(x + buf * self.gain);
        out
    }

    fn reset(&mut self) {
        self.dl.reset();
    }
}

struct Reverb {
    combs_l: [Comb; 8],
    combs_r: [Comb; 8],
    aps_l: [Allpass; 4],
    aps_r: [Allpass; 4],
    pre_l: Delay,
    pre_r: Delay,
    pre_len: f64,
    wet: f64,
    lp_l: f64,
    lp_r: f64,
    lp_coef: f64,
    norm: f64,
}

impl Reverb {
    fn new(sr: f64) -> Self {
        let scale = sr / 44100.0;
        let max_comb = ((COMB_TUNINGS[7] + STEREO_SPREAD) as f64 * scale).ceil() as usize + 8;
        let max_ap = ((ALLPASS_TUNINGS[0] + STEREO_SPREAD) as f64 * scale).ceil() as usize + 8;
        let max_pre = (0.1 * sr) as usize + 8;
        let make_combs = || {
            std::array::from_fn(|_: usize| Comb::new(max_comb))
        };
        let make_aps = || std::array::from_fn(|_: usize| Allpass::new(max_ap));
        Self {
            combs_l: make_combs(),
            combs_r: make_combs(),
            aps_l: make_aps(),
            aps_r: make_aps(),
            pre_l: Delay::new(max_pre),
            pre_r: Delay::new(max_pre),
            pre_len: 1.0,
            wet: 0.0,
            lp_l: 0.0,
            lp_r: 0.0,
            lp_coef: 1.0,
            norm: 0.3,
        }
    }

    fn configure(&mut self, sr: f64, room: f64, damp: f64, wet: f64, pre_delay_ms: f64, wet_lp_hz: f64) {
        let scale = sr / 44100.0;
        for i in 0..8 {
            self.combs_l[i].len = ((COMB_TUNINGS[i] as f64 * scale).round()).max(2.0);
            self.combs_l[i].feedback = room.clamp(0.0, 0.96);
            self.combs_l[i].damp = damp.clamp(0.0, 0.95);
            self.combs_r[i].len = (((COMB_TUNINGS[i] + STEREO_SPREAD) as f64 * scale).round()).max(2.0);
            self.combs_r[i].feedback = room.clamp(0.0, 0.96);
            self.combs_r[i].damp = damp.clamp(0.0, 0.95);
        }
        for i in 0..4 {
            self.aps_l[i].len = ((ALLPASS_TUNINGS[i] as f64 * scale).round()).max(2.0);
            self.aps_l[i].gain = 0.5;
            self.aps_r[i].len = (((ALLPASS_TUNINGS[i] + STEREO_SPREAD) as f64 * scale).round()).max(2.0);
            self.aps_r[i].gain = 0.5;
        }
        self.pre_len = ((pre_delay_ms * 0.001 * sr).round()).max(1.0);
        self.wet = wet;
        self.lp_coef = if wet_lp_hz > 0.0 {
            1.0 - (-TWO_PI * wet_lp_hz / sr).exp()
        } else {
            1.0
        };
        // Combs are normalised by (1 - feedback) so changing room size does not change wet level.
        self.norm = (1.0 - room) * 0.3;
    }

    #[inline]
    fn process(&mut self, l: f64, r: f64) -> (f64, f64) {
        self.pre_l.push(l);
        self.pre_r.push(r);
        let in_l = self.pre_l.read(self.pre_len);
        let in_r = self.pre_r.read(self.pre_len);

        let mut out_l = 0.0;
        for c in self.combs_l.iter_mut() {
            out_l += c.process(in_l);
        }
        out_l *= self.norm;
        for a in self.aps_l.iter_mut() {
            out_l = a.process(out_l);
        }
        self.lp_l += (out_l - self.lp_l) * self.lp_coef;

        let mut out_r = 0.0;
        for c in self.combs_r.iter_mut() {
            out_r += c.process(in_r);
        }
        out_r *= self.norm;
        for a in self.aps_r.iter_mut() {
            out_r = a.process(out_r);
        }
        self.lp_r += (out_r - self.lp_r) * self.lp_coef;

        (self.lp_l * self.wet, self.lp_r * self.wet)
    }

    fn reset(&mut self) {
        for c in self.combs_l.iter_mut() {
            c.reset();
        }
        for c in self.combs_r.iter_mut() {
            c.reset();
        }
        for a in self.aps_l.iter_mut() {
            a.reset();
        }
        for a in self.aps_r.iter_mut() {
            a.reset();
        }
        self.pre_l.reset();
        self.pre_r.reset();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }
}

// ---------------------------------------------------------------------------- processor

struct Processor {
    sr: f64,
    mode: SoundEffect,

    eq_l: [Biquad; 6],
    eq_r: [Biquad; 6],
    eq_n: usize,

    mid_gain: f64,
    side_gain: f64,

    bass_on: bool,
    bass_lp_l: Biquad,
    bass_lp_r: Biquad,
    bass_drive: f64,
    bass_mix: f64,

    sp_l: Delay,
    sp_r: Delay,
    taps: [(f64, f64, f64); 4],
    tap_n: usize,

    reverb: Reverb,
    reverb_on: bool,

    rot_on: bool,
    rot_l: Delay,
    rot_r: Delay,
    rot_phase: f64,
    rot_inc: f64,
    rot_pan: f64,
    rot_base: f64,
    rot_depth: f64,

    vinyl_on: bool,
    vinyl_drive: f64,
    wow_l: Delay,
    wow_r: Delay,
    wow_phase: f64,
    wow_inc: f64,
    wow_mod_depth: f64,
    wow_base_samples: f64,
    flutter_phase: f64,
    flutter_inc: f64,
    flutter_depth: f64,
    crackle_hp_l: Biquad,
    crackle_hp_r: Biquad,
    crackle_env_l: f64,
    crackle_env_r: f64,
    crackle_prob: f64,
    crackle_amp: f64,
    hiss_lp_l: Biquad,
    hiss_lp_r: Biquad,
    hiss_amp: f64,

    comp_on: bool,
    comp_thresh: f64,
    comp_ratio: f64,
    comp_makeup: f64,
    comp_env: f64,
    comp_att: f64,
    comp_rel: f64,

    makeup: f64,

    lim_gain: f64,
    lim_att: f64,
    lim_rel: f64,

    rng: u64,
}

impl Processor {
    fn new(sr: f64, mode: SoundEffect) -> Self {
        let sp_max = (0.09 * sr) as usize + 8;
        let rot_max = (0.01 * sr) as usize + 8;
        let wow_max = (0.015 * sr) as usize + 8;
        let mut p = Self {
            sr,
            mode: SoundEffect::Off,
            eq_l: [Biquad::default(); 6],
            eq_r: [Biquad::default(); 6],
            eq_n: 0,
            mid_gain: 1.0,
            side_gain: 1.0,
            bass_on: false,
            bass_lp_l: Biquad::default(),
            bass_lp_r: Biquad::default(),
            bass_drive: 0.0,
            bass_mix: 0.0,
            sp_l: Delay::new(sp_max),
            sp_r: Delay::new(sp_max),
            taps: [(1.0, 1.0, 0.0); 4],
            tap_n: 0,
            reverb: Reverb::new(sr),
            reverb_on: false,
            rot_on: false,
            rot_l: Delay::new(rot_max),
            rot_r: Delay::new(rot_max),
            rot_phase: 0.0,
            rot_inc: 0.0,
            rot_pan: 0.0,
            rot_base: 1.0,
            rot_depth: 0.0,
            vinyl_on: false,
            vinyl_drive: 1.0,
            wow_l: Delay::new(wow_max),
            wow_r: Delay::new(wow_max),
            wow_phase: 0.0,
            wow_inc: 0.0,
            wow_mod_depth: 0.0,
            wow_base_samples: 1.0,
            flutter_phase: 0.0,
            flutter_inc: 0.0,
            flutter_depth: 0.0,
            crackle_hp_l: Biquad::default(),
            crackle_hp_r: Biquad::default(),
            crackle_env_l: 0.0,
            crackle_env_r: 0.0,
            crackle_prob: 0.0,
            crackle_amp: 0.0,
            hiss_lp_l: Biquad::default(),
            hiss_lp_r: Biquad::default(),
            hiss_amp: 0.0,
            comp_on: false,
            comp_thresh: 1.0,
            comp_ratio: 1.0,
            comp_makeup: 1.0,
            comp_env: 0.0,
            comp_att: 1.0,
            comp_rel: 1.0,
            makeup: 1.0,
            lim_gain: 1.0,
            lim_att: time_coef(0.001, sr),
            lim_rel: time_coef(0.12, sr),
            rng: 0x9E3779B97F4A7C15,
        };
        p.set_mode(mode);
        p
    }

    fn reset_state(&mut self) {
        for b in self.eq_l.iter_mut() {
            *b = Biquad::default();
        }
        for b in self.eq_r.iter_mut() {
            *b = Biquad::default();
        }
        self.eq_n = 0;
        self.mid_gain = 1.0;
        self.side_gain = 1.0;
        self.bass_on = false;
        self.bass_lp_l = Biquad::default();
        self.bass_lp_r = Biquad::default();
        self.bass_drive = 0.0;
        self.bass_mix = 0.0;
        self.sp_l.reset();
        self.sp_r.reset();
        self.tap_n = 0;
        self.reverb_on = false;
        self.reverb.reset();
        self.rot_on = false;
        self.rot_l.reset();
        self.rot_r.reset();
        self.rot_phase = 0.0;
        self.rot_inc = 0.0;
        self.rot_pan = 0.0;
        self.rot_base = 1.0;
        self.rot_depth = 0.0;
        self.vinyl_on = false;
        self.vinyl_drive = 1.0;
        self.wow_l.reset();
        self.wow_r.reset();
        self.wow_phase = 0.0;
        self.wow_inc = 0.0;
        self.wow_mod_depth = 0.0;
        self.wow_base_samples = 1.0;
        self.flutter_phase = 0.0;
        self.flutter_inc = 0.0;
        self.flutter_depth = 0.0;
        self.crackle_hp_l = Biquad::default();
        self.crackle_hp_r = Biquad::default();
        self.crackle_env_l = 0.0;
        self.crackle_env_r = 0.0;
        self.crackle_prob = 0.0;
        self.crackle_amp = 0.0;
        self.hiss_lp_l = Biquad::default();
        self.hiss_lp_r = Biquad::default();
        self.hiss_amp = 0.0;
        self.comp_on = false;
        self.comp_thresh = 1.0;
        self.comp_ratio = 1.0;
        self.comp_makeup = 1.0;
        self.comp_env = 0.0;
        self.makeup = 1.0;
        self.lim_gain = 1.0;
    }

    fn set_mode(&mut self, mode: SoundEffect) {
        self.mode = mode;
        self.reset_state();
        if mode != SoundEffect::Off {
            self.configure(mode);
        }
    }

    /// Keeps the active preset but clears all running state (used after a seek).
    fn reset_for_seek(&mut self) {
        let mode = self.mode;
        self.set_mode(mode);
    }

    // ---- preset helpers

    fn add_band(&mut self, b: Biquad) {
        if self.eq_n < self.eq_l.len() {
            self.eq_l[self.eq_n] = b;
            self.eq_r[self.eq_n] = b;
            self.eq_n += 1;
        }
    }

    fn hp(&mut self, f: f64, q: f64) {
        let b = Biquad::high_pass(self.sr, f, q);
        self.add_band(b);
    }

    fn lp(&mut self, f: f64, q: f64) {
        let b = Biquad::low_pass(self.sr, f, q);
        self.add_band(b);
    }

    fn peak(&mut self, f: f64, gain_db: f64, q: f64) {
        let b = Biquad::peaking(self.sr, f, gain_db, q);
        self.add_band(b);
    }

    fn low_shelf(&mut self, f: f64, gain_db: f64) {
        let b = Biquad::low_shelf(self.sr, f, gain_db);
        self.add_band(b);
    }

    fn high_shelf(&mut self, f: f64, gain_db: f64) {
        let b = Biquad::high_shelf(self.sr, f, gain_db);
        self.add_band(b);
    }

    fn width(&mut self, w: f64) {
        self.mid_gain = 1.0;
        self.side_gain = w;
    }

    fn stereo_balance(&mut self, mid: f64, side: f64) {
        self.mid_gain = mid;
        self.side_gain = side;
    }

    fn enable_bass_exciter(&mut self, lp_hz: f64, drive: f64, mix: f64) {
        self.bass_lp_l = Biquad::low_pass(self.sr, lp_hz, 0.7);
        self.bass_lp_r = Biquad::low_pass(self.sr, lp_hz, 0.7);
        self.bass_drive = drive;
        self.bass_mix = mix;
        self.bass_on = true;
    }

    fn enable_reverb(&mut self, room: f64, damp: f64, wet: f64, pre_ms: f64, wet_lp_hz: f64) {
        self.reverb.configure(self.sr, room, damp, wet, pre_ms, wet_lp_hz);
        self.reverb_on = true;
    }

    fn set_taps(&mut self, taps: &[(f64, f64, f64)]) {
        self.tap_n = 0;
        for &(l_ms, r_ms, gain) in taps.iter().take(4) {
            self.taps[self.tap_n] = (
                (l_ms * 0.001 * self.sr).max(1.0),
                (r_ms * 0.001 * self.sr).max(1.0),
                gain,
            );
            self.tap_n += 1;
        }
    }

    fn enable_rotate(&mut self, rate_hz: f64, pan: f64, base_ms: f64, mod_ms: f64) {
        self.rot_on = true;
        self.rot_phase = 0.0;
        self.rot_inc = TWO_PI * rate_hz / self.sr;
        self.rot_pan = pan;
        self.rot_base = (base_ms * 0.001 * self.sr).max(1.0);
        self.rot_depth = (mod_ms * 0.001 * self.sr).max(0.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn enable_vinyl(
        &mut self,
        drive: f64,
        wow_base_ms: f64,
        wow_depth_ms: f64,
        wow_rate_hz: f64,
        flutter_depth_ms: f64,
        flutter_rate_hz: f64,
        crackle_rate: f64,
        crackle_amp: f64,
    ) {
        self.vinyl_on = true;
        self.vinyl_drive = drive;
        self.wow_phase = 0.0;
        self.wow_inc = TWO_PI * wow_rate_hz / self.sr;
        self.flutter_phase = 0.0;
        self.flutter_inc = TWO_PI * flutter_rate_hz / self.sr;
        self.wow_base_samples = (wow_base_ms * 0.001 * self.sr).max(2.0);
        self.wow_mod_depth = wow_depth_ms * 0.001 * self.sr;
        self.flutter_depth = flutter_depth_ms * 0.001 * self.sr;
        self.crackle_prob = crackle_rate / self.sr;
        self.crackle_amp = crackle_amp;
        self.crackle_hp_l = Biquad::high_pass(self.sr, 1400.0, 0.7);
        self.crackle_hp_r = Biquad::high_pass(self.sr, 1400.0, 0.7);
        self.crackle_env_l = 0.0;
        self.crackle_env_r = 0.0;
        self.hiss_lp_l = Biquad::low_pass(self.sr, 5200.0, 0.5);
        self.hiss_lp_r = Biquad::low_pass(self.sr, 5200.0, 0.5);
        self.hiss_amp = 0.004;
    }

    fn enable_comp(&mut self, thresh: f64, ratio: f64, makeup: f64) {
        self.comp_on = true;
        self.comp_thresh = thresh;
        self.comp_ratio = ratio;
        self.comp_makeup = makeup;
        self.comp_env = 0.0;
        self.comp_att = time_coef(0.008, self.sr);
        self.comp_rel = time_coef(0.14, self.sr);
    }

    #[inline]
    fn rand01(&mut self) -> f64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }

    // ---- presets

    fn configure(&mut self, mode: SoundEffect) {
        match mode {
            SoundEffect::Off => {}
            SoundEffect::ThreeDPlus => {
                self.hp(30.0, 0.7);
                self.low_shelf(110.0, 3.5);
                self.peak(320.0, -1.5, 1.0);
                self.peak(2800.0, 2.5, 1.0);
                self.high_shelf(9500.0, 3.0);
                self.width(1.5);
                self.enable_reverb(0.72, 0.35, 0.16, 12.0, 9000.0);
                self.set_taps(&[(0.35, 0.5, 0.16), (1.9, 2.6, 0.08)]);
                self.makeup = 0.9;
            }
            SoundEffect::Viper => {
                self.hp(25.0, 0.7);
                self.low_shelf(85.0, 7.0);
                self.peak(55.0, 3.0, 0.9);
                self.peak(420.0, -2.0, 1.2);
                self.peak(3200.0, 2.5, 1.0);
                self.high_shelf(10000.0, 1.5);
                self.enable_bass_exciter(95.0, 2.2, 0.45);
                self.width(1.15);
                self.enable_comp(0.72, 3.0, 1.12);
                self.makeup = 0.92;
            }
            SoundEffect::ThreeD => {
                self.hp(30.0, 0.7);
                self.low_shelf(110.0, 2.5);
                self.peak(3000.0, 2.0, 1.0);
                self.high_shelf(10000.0, 2.0);
                self.width(1.42);
                self.enable_reverb(0.70, 0.4, 0.10, 10.0, 9000.0);
                self.set_taps(&[(0.3, 0.45, 0.12)]);
                self.makeup = 0.93;
            }
            SoundEffect::Surround => {
                self.hp(30.0, 0.7);
                self.low_shelf(100.0, 2.0);
                self.peak(1800.0, 1.5, 0.9);
                self.high_shelf(8500.0, 2.0);
                self.width(1.3);
                self.set_taps(&[(0.45, 0.7, 0.30), (1.5, 2.1, 0.18), (3.2, 2.7, 0.12)]);
                self.enable_reverb(0.76, 0.35, 0.20, 18.0, 8000.0);
                self.makeup = 0.85;
            }
            SoundEffect::HifiLive => {
                self.hp(28.0, 0.7);
                self.low_shelf(100.0, 3.0);
                self.peak(190.0, -1.5, 0.8);
                self.peak(1200.0, 1.0, 1.0);
                self.peak(5500.0, 2.5, 0.9);
                self.high_shelf(12000.0, 3.5);
                self.width(1.25);
                self.enable_reverb(0.78, 0.28, 0.22, 16.0, 12000.0);
                self.set_taps(&[(0.25, 0.35, 0.10)]);
                self.enable_comp(0.78, 2.2, 1.08);
                self.makeup = 0.9;
            }
            SoundEffect::Concert => {
                self.hp(32.0, 0.7);
                self.low_shelf(90.0, 2.5);
                self.peak(500.0, 1.5, 0.8);
                self.peak(3500.0, 1.5, 0.9);
                self.high_shelf(9000.0, 0.5);
                self.width(1.3);
                self.enable_reverb(0.86, 0.45, 0.36, 28.0, 7000.0);
                self.set_taps(&[(0.9, 1.2, 0.12), (2.4, 3.0, 0.08)]);
                self.makeup = 0.82;
            }
            SoundEffect::Classical => {
                self.hp(38.0, 0.7);
                self.low_shelf(140.0, 1.5);
                self.peak(180.0, -1.0, 0.9);
                self.peak(750.0, 2.5, 0.9);
                self.peak(2600.0, 0.8, 1.0);
                self.high_shelf(7500.0, -1.5);
                self.width(1.12);
                self.enable_reverb(0.82, 0.55, 0.26, 24.0, 4500.0);
                self.makeup = 0.9;
            }
            SoundEffect::Vocal => {
                self.hp(70.0, 0.7);
                self.peak(260.0, -2.0, 1.0);
                self.peak(2800.0, 4.0, 1.1);
                self.peak(5200.0, 1.5, 1.2);
                self.high_shelf(10500.0, 1.5);
                self.stereo_balance(1.08, 0.5);
                self.enable_reverb(0.55, 0.5, 0.05, 6.0, 6000.0);
                self.enable_comp(0.62, 2.5, 1.12);
                self.makeup = 0.95;
            }
            SoundEffect::Panorama => {
                self.hp(28.0, 0.7);
                self.low_shelf(100.0, 2.5);
                self.peak(1600.0, 1.5, 0.9);
                self.high_shelf(9000.0, 2.0);
                self.width(1.35);
                self.set_taps(&[(0.6, 0.95, 0.32), (2.2, 2.9, 0.20), (4.2, 3.4, 0.12)]);
                self.enable_reverb(0.8, 0.4, 0.18, 20.0, 8500.0);
                self.makeup = 0.85;
            }
            SoundEffect::Rotate => {
                self.hp(28.0, 0.7);
                self.low_shelf(100.0, 1.5);
                self.peak(2500.0, 1.2, 1.0);
                self.high_shelf(9500.0, 1.5);
                self.width(1.15);
                self.enable_rotate(0.17, 0.75, 0.5, 0.8);
                self.enable_reverb(0.62, 0.4, 0.07, 8.0, 9000.0);
                self.makeup = 0.9;
            }
            SoundEffect::Surround3d => {
                self.hp(28.0, 0.7);
                self.low_shelf(110.0, 3.0);
                self.peak(4000.0, 2.0, 1.0);
                self.high_shelf(9500.0, 2.0);
                self.width(1.45);
                self.set_taps(&[(0.8, 1.1, 0.30), (1.7, 2.3, -0.16), (3.1, 2.6, 0.14)]);
                self.enable_reverb(0.78, 0.35, 0.17, 14.0, 9000.0);
                self.makeup = 0.85;
            }
            SoundEffect::Spatial => {
                self.hp(28.0, 0.7);
                self.low_shelf(100.0, 1.5);
                self.peak(3500.0, 1.0, 1.0);
                self.high_shelf(11000.0, 3.0);
                self.width(1.25);
                self.set_taps(&[(8.5, 11.5, 0.22), (17.0, 23.0, 0.14), (29.0, 26.0, 0.08)]);
                self.enable_reverb(0.8, 0.3, 0.20, 24.0, 10000.0);
                self.makeup = 0.86;
            }
            SoundEffect::Bass => {
                self.hp(20.0, 0.7);
                self.low_shelf(60.0, 8.5);
                self.peak(42.0, 4.0, 1.3);
                self.low_shelf(130.0, 2.5);
                self.peak(280.0, -1.5, 1.1);
                self.high_shelf(8000.0, -0.5);
                self.enable_bass_exciter(110.0, 2.8, 0.5);
                self.width(1.0);
                self.enable_comp(0.68, 4.0, 1.1);
                self.makeup = 0.9;
            }
            SoundEffect::Vinyl => {
                self.hp(45.0, 0.7);
                self.lp(9000.0, 0.7);
                self.low_shelf(150.0, 2.0);
                self.peak(900.0, -1.0, 0.8);
                self.high_shelf(7500.0, -2.0);
                self.width(0.9);
                self.enable_vinyl(1.5, 3.0, 0.35, 0.55, 0.03, 6.8, 7.0, 0.07);
                self.makeup = 0.95;
            }
            SoundEffect::Virtual => {
                self.hp(30.0, 0.7);
                self.low_shelf(110.0, 1.5);
                self.peak(600.0, 1.0, 0.9);
                self.peak(3500.0, 1.0, 1.0);
                self.high_shelf(11000.0, 2.5);
                self.width(1.35);
                self.set_taps(&[(0.5, 0.75, 0.2), (5.5, 7.5, 0.14), (13.0, 17.0, 0.1)]);
                self.enable_reverb(0.85, 0.25, 0.30, 36.0, 10000.0);
                self.makeup = 0.84;
            }
        }
    }

    // ---- per-frame processing

    #[inline]
    fn process(&mut self, l_in: f64, r_in: f64) -> (f64, f64) {
        if self.mode == SoundEffect::Off {
            return (l_in, r_in);
        }
        let mut l = l_in;
        let mut r = r_in;

        // 1) vinyl pre-stage: wow & flutter modulated delay followed by tape-like saturation.
        if self.vinyl_on {
            self.wow_l.push(l);
            self.wow_r.push(r);
            self.wow_phase += self.wow_inc;
            if self.wow_phase >= TWO_PI {
                self.wow_phase -= TWO_PI;
            }
            self.flutter_phase += self.flutter_inc;
            if self.flutter_phase >= TWO_PI {
                self.flutter_phase -= TWO_PI;
            }
            let wobble = self.wow_mod_depth * self.wow_phase.sin()
                + self.flutter_depth * self.flutter_phase.sin();
            let dl = self.wow_base_samples + wobble;
            let dr = self.wow_base_samples + wobble * 1.07;
            l = self.wow_l.read(dl);
            r = self.wow_r.read(dr);
            let drive = self.vinyl_drive;
            l = (l * drive).tanh() / drive;
            r = (r * drive).tanh() / drive;
        }

        // 2) EQ chain.
        let bands = self.eq_n;
        for i in 0..bands {
            l = self.eq_l[i].process(l);
            r = self.eq_r[i].process(r);
        }

        // 3) low-band exciter (adds harmonics to what the low-shelf already lifted).
        if self.bass_on {
            let low_l = self.bass_lp_l.process(l);
            let low_r = self.bass_lp_r.process(r);
            let drive = self.bass_drive;
            l += self.bass_mix * ((low_l * drive).tanh() - low_l);
            r += self.bass_mix * ((low_r * drive).tanh() - low_r);
        }

        // 4) mid/side width.
        if (self.side_gain - 1.0).abs() > f64::EPSILON || (self.mid_gain - 1.0).abs() > f64::EPSILON {
            let m = (l + r) * 0.5 * self.mid_gain;
            let s = (l - r) * 0.5 * self.side_gain;
            l = m + s;
            r = m - s;
        }

        // 5) rotating auto-pan with modulated cross delay.
        if self.rot_on {
            self.rot_phase += self.rot_inc;
            if self.rot_phase >= TWO_PI {
                self.rot_phase -= TWO_PI;
            }
            let pan = self.rot_phase.sin() * self.rot_pan;
            let angle = (pan + 1.0) * (PI * 0.25);
            let gl = angle.cos() * SQRT2;
            let gr = angle.sin() * SQRT2;
            self.rot_l.push(l);
            self.rot_r.push(r);
            let d_r = self.rot_base
                + self.rot_depth * (0.5 + 0.5 * (self.rot_phase * 0.5 + 0.7).sin());
            let d_l = self.rot_base
                + self.rot_depth * (0.5 + 0.5 * (self.rot_phase * 0.5 + 2.1).sin());
            let cross_from_r = self.rot_r.read(d_l);
            let cross_from_l = self.rot_l.read(d_r);
            l = l * gl + cross_from_r * 0.32;
            r = r * gr + cross_from_l * 0.32;
        }

        // 6) spatial cross-feed taps (each tap feeds the opposite channel with its own delay).
        if self.tap_n > 0 {
            self.sp_l.push(l);
            self.sp_r.push(r);
            let mut add_l = 0.0;
            let mut add_r = 0.0;
            for i in 0..self.tap_n {
                let (dl, dr, gain) = self.taps[i];
                add_l += gain * self.sp_r.read(dr);
                add_r += gain * self.sp_l.read(dl);
            }
            l += add_l;
            r += add_r;
        }

        // 7) reverb.
        if self.reverb_on {
            let (wl, wr) = self.reverb.process(l, r);
            l += wl;
            r += wr;
        }

        // 8) compressor.
        if self.comp_on {
            let peak = l.abs().max(r.abs());
            let coef = if peak > self.comp_env {
                self.comp_att
            } else {
                self.comp_rel
            };
            self.comp_env += (peak - self.comp_env) * coef;
            let reduction = if self.comp_env > self.comp_thresh {
                (self.comp_env / self.comp_thresh).powf(1.0 / self.comp_ratio - 1.0)
            } else {
                1.0
            };
            let gain = reduction * self.comp_makeup;
            l *= gain;
            r *= gain;
        }

        // 9) preset output trim.
        l *= self.makeup;
        r *= self.makeup;

        // 10) vinyl hiss and crackle (added after the EQ so the pops stay crisp).
        if self.vinyl_on {
            let n_l = self.rand01() * 2.0 - 1.0;
            let n_r = self.rand01() * 2.0 - 1.0;
            let hiss_l = self.hiss_lp_l.process(n_l) * self.hiss_amp;
            let hiss_r = self.hiss_lp_r.process(n_r) * self.hiss_amp;
            if self.rand01() < self.crackle_prob {
                let amp = (0.4 + 0.6 * self.rand01()) * self.crackle_amp;
                let sign = if self.rand01() < 0.5 { -1.0 } else { 1.0 };
                self.crackle_env_l = sign * amp;
                self.crackle_env_r = sign * amp * (0.55 + 0.45 * self.rand01());
            }
            if self.rand01() < self.crackle_prob {
                let amp = (0.3 + 0.5 * self.rand01()) * self.crackle_amp;
                let sign = if self.rand01() < 0.5 { -1.0 } else { 1.0 };
                self.crackle_env_r = sign * amp;
            }
            let crackle_l = self.crackle_hp_l.process(self.crackle_env_l);
            let crackle_r = self.crackle_hp_r.process(self.crackle_env_r);
            self.crackle_env_l *= 0.42;
            self.crackle_env_r *= 0.42;
            l += hiss_l + crackle_l;
            r += hiss_r + crackle_r;
        }

        // 11) peak limiter: transparent below 0.98, fast attack / slow release above it.
        let peak = l.abs().max(r.abs());
        let target = if peak > 0.98 { 0.98 / peak } else { 1.0 };
        let coef = if target < self.lim_gain {
            self.lim_att
        } else {
            self.lim_rel
        };
        self.lim_gain += (target - self.lim_gain) * coef;
        l = (l * self.lim_gain).clamp(-1.0, 1.0);
        r = (r * self.lim_gain).clamp(-1.0, 1.0);
        (l, r)
    }
}

/// One-pole smoothing coefficient for a given time constant (seconds) at `sr`.
fn time_coef(seconds: f64, sr: f64) -> f64 {
    1.0 - (-1.0 / (seconds.max(1e-5) * sr)).exp()
}

// ---------------------------------------------------------------------------- rodio source adapter

/// Wraps any f32 `rodio::Source` with the live effect chain, always outputting stereo f32.
/// The effect can be changed at any time through the shared atomic id.
pub struct EffectSource<S> {
    inner: S,
    inner_channels: usize,
    proc: Processor,
    pending_r: Option<f32>,
    fx: Arc<AtomicU8>,
    out_channels: ChannelCount,
    out_rate: SampleRate,
}

impl<S> EffectSource<S>
where
    S: Source<Item = f32>,
{
    pub fn new(inner: S, fx: Arc<AtomicU8>) -> Self {
        let sr = inner.sample_rate();
        let channels = inner.channels().get() as usize;
        let initial = SoundEffect::from_u8(fx.load(Ordering::Relaxed));
        Self {
            inner,
            inner_channels: channels.max(1),
            proc: Processor::new(sr.get() as f64, initial),
            pending_r: None,
            fx,
            out_channels: ChannelCount::new(2).expect("stereo channel count"),
            out_rate: sr,
        }
    }

    #[cfg(test)]
    fn active_effect(&self) -> SoundEffect {
        self.proc.mode
    }
}

impl<S> Iterator for EffectSource<S>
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
        // Down-mix anything wider than stereo by keeping the first two channels.
        for _ in 2..self.inner_channels {
            if self.inner.next().is_none() {
                break;
            }
        }
        let want = SoundEffect::from_u8(self.fx.load(Ordering::Relaxed));
        if want != self.proc.mode {
            self.proc.set_mode(want);
        }
        let (l, r) = self.proc.process(first as f64, second as f64);
        self.pending_r = Some(r as f32);
        Some(l as f32)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, None)
    }
}

impl<S> Source for EffectSource<S>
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
        self.proc.reset_for_seek();
        Ok(())
    }
}

// ---------------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZero;

    fn sr() -> f64 {
        44100.0
    }

    /// Runs a stereo signal through a processor and returns the stereo output.
    fn run(mode: SoundEffect, left: &[f64], right: &[f64]) -> Vec<(f64, f64)> {
        let mut p = Processor::new(sr(), mode);
        left.iter()
            .zip(right.iter())
            .map(|(&l, &r)| p.process(l, r))
            .collect()
    }

    fn rms(samples: impl Iterator<Item = f64>) -> f64 {
        let mut sum = 0.0;
        let mut n = 0usize;
        for s in samples {
            sum += s * s;
            n += 1;
        }
        if n == 0 {
            0.0
        } else {
            (sum / n as f64).sqrt()
        }
    }

    fn sine(freq: f64, seconds: f64, amp: f64) -> Vec<f64> {
        let n = (sr() * seconds) as usize;
        (0..n)
            .map(|i| amp * (TWO_PI * freq * i as f64 / sr()).sin())
            .collect()
    }

    #[test]
    fn catalog_and_ids_roundtrip() {
        let cat = catalog();
        assert_eq!(cat.len(), 15);
        for info in &cat {
            let fx = SoundEffect::from_id(info.id).expect("known id");
            assert_eq!(fx.as_str(), info.id);
            assert_eq!(fx.name(), info.name);
            assert!(!info.desc.is_empty());
        }
        for v in 0..=15u8 {
            assert_eq!(SoundEffect::from_u8(v).as_str().is_empty(), false);
        }
        assert_eq!(SoundEffect::from_u8(200), SoundEffect::Off);
        assert_eq!(SoundEffect::from_id("nope"), None);
        assert_eq!(SoundEffect::from_id(""), Some(SoundEffect::Off));
        // The 15 names from the reference picker must all be present.
        for name in [
            "3D丽音Plus", "黑钻蝰蛇", "3D丽音", "环绕丽音", "HiFi现场", "演唱会", "声乐古风",
            "纯净人声", "5.1全景", "3D旋转", "3D环绕", "空间音效", "超重低音", "黑胶唱片", "虚拟环境",
        ] {
            assert!(cat.iter().any(|c| c.name == name), "missing {name}");
        }
    }

    #[test]
    fn off_is_bit_exact_bypass() {
        let left: Vec<f64> = (0..2048).map(|i| ((i as f64) * 0.013).sin() * 0.7).collect();
        let right: Vec<f64> = (0..2048).map(|i| ((i as f64) * 0.017).cos() * 0.4).collect();
        let out = run(SoundEffect::Off, &left, &right);
        for i in 0..left.len() {
            assert_eq!(out[i].0, left[i]);
            assert_eq!(out[i].1, right[i]);
        }
    }

    #[test]
    fn every_preset_stays_finite_and_bounded() {
        // A loud mixed tone, like a hot master: every preset must stay finite and never clip.
        let n = (sr() * 2.0) as usize;
        let left: Vec<f64> = (0..n)
            .map(|i| {
                let t = i as f64 / sr();
                0.4 * (TWO_PI * 80.0 * t).sin()
                    + 0.22 * (TWO_PI * 440.0 * t).sin()
                    + 0.18 * (TWO_PI * 1800.0 * t).sin()
                    + 0.1 * (TWO_PI * 6500.0 * t).sin()
            })
            .collect();
        let right: Vec<f64> = (0..n)
            .map(|i| {
                let t = i as f64 / sr();
                0.36 * (TWO_PI * 110.0 * t).sin()
                    + 0.2 * (TWO_PI * 520.0 * t).sin()
                    + 0.18 * (TWO_PI * 1500.0 * t).sin()
                    + 0.1 * (TWO_PI * 7200.0 * t).sin()
            })
            .collect();
        let dry = rms(left.iter().copied().chain(right.iter().copied()));

        for fx in std::iter::once(SoundEffect::Off).chain(SoundEffect::ALL) {
            let out = run(fx, &left, &right);
            let mut peak = 0.0f64;
            for &(l, r) in &out {
                assert!(l.is_finite() && r.is_finite(), "{} produced non-finite output", fx.as_str());
                peak = peak.max(l.abs()).max(r.abs());
            }
            assert!(peak <= 1.000001, "{} peaked at {peak}", fx.as_str());
            // Skip the warm-up second, measure the steady second.
            let tail = &out[out.len() / 2..];
            let level = rms(tail.iter().flat_map(|&(l, r)| [l, r]));
            println!("{:>12} peak {:.3} rms {:.3} (dry {:.3})", fx.as_str(), peak, level, dry);
            assert!(level.is_finite() && level > 0.03, "{} is silent (rms {level})", fx.as_str());
            // Presets should stay in the same loudness ballpark as the raw signal (within ~±6 dB).
            assert!(
                level > dry * 0.45 && level < dry * 1.9,
                "{} loudness drifted: dry {dry:.3} vs wet {level:.3}",
                fx.as_str()
            );
        }
    }

    #[test]
    fn every_preset_works_at_other_sample_rates() {
        // Decoders may hand us 48 kHz / 96 kHz / 192 kHz audio; delay lines and filters are sized
        // from the actual rate, so every preset must stay finite and bounded there too.
        for rate in [48000.0f64, 96000.0, 192000.0] {
            let n = (rate * 0.3) as usize;
            let sig: Vec<f64> = (0..n)
                .map(|i| 0.5 * (TWO_PI * 440.0 * i as f64 / rate).sin() + 0.2 * (TWO_PI * 60.0 * i as f64 / rate).sin())
                .collect();
            for fx in SoundEffect::ALL {
                let mut p = Processor::new(rate, fx);
                let mut peak = 0.0f64;
                for &v in &sig {
                    let (l, r) = p.process(v, v * 0.9);
                    assert!(l.is_finite() && r.is_finite(), "{} non-finite at {rate} Hz", fx.as_str());
                    peak = peak.max(l.abs()).max(r.abs());
                }
                assert!(peak <= 1.000001, "{} peaked at {peak} at {rate} Hz", fx.as_str());
                assert!(peak > 0.02, "{} silent at {rate} Hz", fx.as_str());
            }
        }
    }

    #[test]
    fn bass_preset_boosts_lows_much_more_than_mids() {
        let low = sine(50.0, 1.5, 0.4);
        let high = sine(4000.0, 1.5, 0.4);
        let out_low = run(SoundEffect::Bass, &low, &low);
        let out_high = run(SoundEffect::Bass, &high, &high);
        let n = low.len();
        let in_low = rms(low[n / 2..].iter().copied());
        let in_high = rms(high[n / 2..].iter().copied());
        let gain_low = rms(out_low[n / 2..].iter().map(|&(l, _)| l)) / in_low;
        let gain_high = rms(out_high[n / 2..].iter().map(|&(l, _)| l)) / in_high;
        assert!(
            gain_low > gain_high * 2.0,
            "bass should lift 50Hz far more than 4kHz: low gain {gain_low:.2}, high gain {gain_high:.2}"
        );
    }

    #[test]
    fn vocal_preset_suppresses_side_signal() {
        // Pure side signal: L = +s, R = -s must be attenuated relative to the raw side signal.
        let s = sine(1200.0, 1.5, 0.3);
        let side_r: Vec<f64> = s.iter().map(|v| -v).collect();
        let out_side = run(SoundEffect::Vocal, &s, &side_r);
        let out_mid = run(SoundEffect::Vocal, &s, &s);
        let n = s.len();
        let side_level = rms(out_side[n / 2..].iter().map(|&(l, r)| (l - r) * 0.5));
        let mid_level = rms(out_mid[n / 2..].iter().map(|&(l, r)| (l + r) * 0.5));
        let in_side = rms(s[n / 2..].iter().copied());
        assert!(
            side_level < in_side * 0.75,
            "vocal preset should reduce the side signal: in {in_side:.3}, out {side_level:.3}"
        );
        assert!(mid_level > 0.05);
    }

    #[test]
    fn concert_leaves_an_audible_reverb_tail() {
        let n = (sr() * 1.2) as usize;
        let mut sig = vec![0.0; n];
        for (i, v) in sig.iter_mut().take((sr() * 0.2) as usize).enumerate() {
            *v = 0.4 * (TWO_PI * 600.0 * i as f64 / sr()).sin();
        }
        let out = run(SoundEffect::Concert, &sig, &sig);
        // Tail: 0.55s..1.0s should still carry decaying reverberation.
        let from = (sr() * 0.55) as usize;
        let to = (sr() * 1.0) as usize;
        let tail = rms(out[from..to].iter().flat_map(|&(l, r)| [l, r]));
        assert!(tail > 0.001, "expected reverb tail, got rms {tail}");
        // And it must decay compared with the early tail.
        let early = rms(out[(sr() * 0.25) as usize..(sr() * 0.4) as usize]
            .iter()
            .flat_map(|&(l, r)| [l, r]));
        assert!(early > tail, "reverb tail should decay: early {early:.4}, late {tail:.4}");
    }

    #[test]
    fn panorama_widens_a_mono_source() {
        let m = sine(700.0, 1.0, 0.35);
        let out = run(SoundEffect::Panorama, &m, &m);
        let n = m.len();
        let diff = rms(out[n / 2..].iter().map(|&(l, r)| l - r));
        let sum = rms(out[n / 2..].iter().map(|&(l, r)| l + r));
        assert!(diff > sum * 0.08, "spatial taps should create stereo width (diff {diff:.4}, sum {sum:.4})");
    }

    #[test]
    fn rotate_pans_over_time() {
        let m = sine(700.0, 4.0, 0.35);
        let out = run(SoundEffect::Rotate, &m, &m);
        // Measure L/R balance over the first quarter and the opposite quarter (0.17Hz → ~3s period).
        let seg = (sr() * 0.5) as usize;
        let a = &out[0..seg];
        let b = &out[(sr() * 1.5) as usize..(sr() * 2.0) as usize];
        let bal = |xs: &[(f64, f64)]| {
            let l = rms(xs.iter().map(|&(l, _)| l));
            let r = rms(xs.iter().map(|&(_, r)| r));
            (l - r) / (l + r).max(1e-9)
        };
        let (ba, bb) = (bal(a), bal(b));
        assert!((ba - bb).abs() > 0.1, "pan should move between segments: {ba:.3} vs {bb:.3}");
    }

    #[test]
    fn vinyl_adds_crackle_during_silence() {
        let zeros = vec![0.0; (sr() * 2.0) as usize];
        let out = run(SoundEffect::Vinyl, &zeros, &zeros);
        let level = rms(out.iter().flat_map(|&(l, r)| [l, r]));
        assert!(level > 1e-4, "vinyl preset should add surface noise, rms {level}");
        assert!(level < 0.05, "surface noise should stay subtle, rms {level}");
    }

    #[test]
    fn processor_switches_modes_and_resets_after_seek() {
        let mut p = Processor::new(sr(), SoundEffect::Concert);
        assert_eq!(p.mode, SoundEffect::Concert);
        let sig = sine(1000.0, 0.3, 0.4);
        for &v in &sig {
            let (l, r) = p.process(v, v);
            assert!(l.is_finite() && r.is_finite());
        }
        p.set_mode(SoundEffect::Bass);
        assert_eq!(p.mode, SoundEffect::Bass);
        assert_eq!(p.reverb_on, false);
        // Silence in → silence out right after switching (all tails/history cleared).
        let mut peak = 0.0f64;
        for _ in 0..64 {
            let (l, r) = p.process(0.0, 0.0);
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak < 1e-6, "state should be cleared on effect switch, peak {peak}");
        p.reset_for_seek();
        assert_eq!(p.mode, SoundEffect::Bass);
    }

    // ---- rodio source adapter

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
            let v = *self.data.get(self.pos)?;
            self.pos += 1;
            Some(v)
        }
    }

    impl Source for TestSource {
        fn current_span_len(&self) -> Option<usize> {
            Some(self.data.len().saturating_sub(self.pos))
        }
        fn channels(&self) -> ChannelCount {
            NonZero::new(self.channels).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            NonZero::new(self.rate).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            Some(Duration::from_secs_f64(
                self.data.len() as f64 / (self.rate as f64 * self.channels as f64),
            ))
        }
        fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
            if !self.seekable {
                return Err(SeekError::NotSupported { underlying_source: "TestSource" });
            }
            let frame = (pos.as_secs_f64() * self.rate as f64) as usize;
            self.pos = (frame * self.channels as usize).min(self.data.len());
            Ok(())
        }
    }

    fn source(data: Vec<f32>, channels: u16) -> TestSource {
        TestSource {
            data,
            pos: 0,
            channels,
            rate: 44100,
            seekable: true,
        }
    }

    #[test]
    fn effect_source_expands_mono_to_stereo_and_bypasses_when_off() {
        let fx = Arc::new(AtomicU8::new(0));
        let mono: Vec<f32> = (0..64).map(|i| (i as f32) * 0.001).collect();
        let mut src = EffectSource::new(source(mono.clone(), 1), fx);
        assert_eq!(src.channels().get(), 2);
        assert_eq!(src.sample_rate().get(), 44100);
        let out: Vec<f32> = src.by_ref().collect();
        assert_eq!(out.len(), mono.len() * 2);
        for (i, &v) in mono.iter().enumerate() {
            assert_eq!(out[i * 2], v);
            assert_eq!(out[i * 2 + 1], v);
        }
    }

    #[test]
    fn effect_source_reacts_to_atomic_switch_and_seek() {
        let fx = Arc::new(AtomicU8::new(0));
        let n = 4410usize; // 0.1s stereo
        let stereo: Vec<f32> = (0..n * 2).map(|i| ((i as f32) * 0.02).sin() * 0.3).collect();
        let mut src = EffectSource::new(source(stereo, 2), fx.clone());

        // Off: output equals input exactly.
        let first: Vec<f32> = (&mut src).take(200).collect();
        assert_eq!(first.len(), 200);
        assert_eq!(src.active_effect(), SoundEffect::Off);

        // Turn on Viper mid-stream; the next produced sample is already processed.
        fx.store(SoundEffect::Viper as u8, Ordering::Relaxed);
        let mut changed = false;
        for _ in 0..2000 {
            if src.next().is_none() {
                break;
            }
            if src.active_effect() == SoundEffect::Viper {
                changed = true;
                break;
            }
        }
        assert!(changed, "source should pick up the atomic effect change");

        // Seek works through the adapter and resets processor state back to the active preset.
        src.try_seek(Duration::from_millis(50)).expect("seek supported");
        assert_eq!(src.active_effect(), SoundEffect::Viper);
        assert!(src.next().is_some());

        // Unseekable inner source surfaces the error instead of silently ignoring it.
        fx.store(SoundEffect::Off as u8, Ordering::Relaxed);
        let mut unseekable = EffectSource::new(
            TestSource {
                data: vec![0.0; 16],
                pos: 0,
                channels: 2,
                rate: 44100,
                seekable: false,
            },
            fx,
        );
        assert!(unseekable.try_seek(Duration::from_millis(5)).is_err());
    }
}
