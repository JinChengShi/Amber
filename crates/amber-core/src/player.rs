//! Audio playback engine. Owns the output device and rodio player on a dedicated thread so the
//! UI (and WebView) can never block decoding or output. The UI polls `snapshot()` / `queue()`.
//!
//! Output backends:
//! - **Shared** (default): rodio → cpal → WASAPI shared / CoreAudio / ALSA, mixed by the OS.
//!   With "采样率跟随" enabled the stream is re-opened at the track's native sample rate when the
//!   device supports it, so the audio engine does no resampling. `OutputSpec.resampled` reports
//!   truthfully whether resampling happened.
//! - **Exclusive** (Windows, opt-in): WASAPI Exclusive at the track's native rate and PCM format
//!   (see `exclusive.rs`). Falls back to shared mode when the endpoint refuses; the reason is
//!   surfaced in `OutputSpec.note`.

use std::fs::File;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::source::EmptyCallback;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

use crate::effects::{EffectSource, SoundEffect};
use crate::eq::{EqHandle, EqSource};
use crate::exclusive::ExclusiveOut;
use crate::models::{OutputPrefs, OutputSpec, PlayableTrack, PlaybackSession, PlayerSnapshot, QueueSnapshot, RepeatMode};
use crate::vis::{VisHandle, VisSource};

#[derive(Debug)]
pub enum PlayerCommand {
    Play { tracks: Vec<PlayableTrack>, start: usize },
    Toggle,
    Pause,
    Resume,
    Next,
    Prev,
    Seek(i64),
    SetVolume(f32),
    SetEffect(SoundEffect),
    CycleRepeat,
    ToggleShuffle,
    SetMode { repeat: RepeatMode, shuffle: bool },
    PlayIndex(usize),
    /// Inserts a track right after the current one (plays immediately when the queue is empty).
    PlayNext(PlayableTrack),
    /// Changes the output backend preferences; re-opens the output for the current track if playing.
    SetOutputPrefs(OutputPrefs),
    /// Loads a previous session without starting playback (status becomes Paused at the saved
    /// position; does not emit `TrackStarted`, so it is not counted as a new play).
    Restore { tracks: Vec<PlayableTrack>, index: usize, position_ms: u64, repeat: RepeatMode, shuffle: bool },
    Stop,
    Shutdown,
}

enum EngineMsg {
    Cmd(PlayerCommand),
    Finished(u64),
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    TrackStarted(PlayableTrack),
    StateChanged,
}

pub type EventCallback = Arc<dyn Fn(EngineEvent) + Send + Sync>;

#[derive(Clone)]
pub struct AudioEngine {
    tx: Sender<EngineMsg>,
    snapshot: Arc<Mutex<PlayerSnapshot>>,
    queue: Arc<Mutex<QueueSnapshot>>,
    session: Arc<Mutex<PlaybackSession>>,
    seq: Arc<AtomicU64>,
}

impl AudioEngine {
    pub fn new(
        initial_volume: f32,
        initial_effect: SoundEffect,
        eq: EqHandle,
        vis: VisHandle,
        prefs: OutputPrefs,
        events: EventCallback,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<EngineMsg>();
        let volume = initial_volume.clamp(0.0, 1.0);
        let snapshot = Arc::new(Mutex::new(PlayerSnapshot {
            status: "stopped".into(),
            volume,
            repeat: RepeatMode::Off,
            effect: initial_effect.as_str().to_string(),
            ..Default::default()
        }));
        let queue = Arc::new(Mutex::new(QueueSnapshot::default()));
        let session = Arc::new(Mutex::new(PlaybackSession::default()));
        let snap_for_thread = snapshot.clone();
        let queue_for_thread = queue.clone();
        let session_for_thread = session.clone();
        let tx_for_thread = tx.clone();
        let _ = thread::Builder::new()
            .name("amber-audio".into())
            .spawn(move || {
                audio_loop(
                    rx,
                    tx_for_thread,
                    snap_for_thread,
                    queue_for_thread,
                    session_for_thread,
                    volume,
                    initial_effect,
                    eq,
                    vis,
                    prefs,
                    events,
                );
            });
        Self {
            tx,
            snapshot,
            queue,
            session,
            seq: Arc::new(AtomicU64::new(0)),
        }
    }

    fn send(&self, cmd: PlayerCommand) {
        self.seq.fetch_add(1, Ordering::Relaxed);
        let _ = self.tx.send(EngineMsg::Cmd(cmd));
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn queue(&self) -> QueueSnapshot {
        self.queue.lock().unwrap().clone()
    }

    /// Compact snapshot of what is loaded/playing right now, cheap enough to poll periodically
    /// and persist as "restore last session".
    pub fn session_state(&self) -> PlaybackSession {
        self.session.lock().unwrap().clone()
    }

    /// Loads a previous session paused at `position_ms` so the user can resume where they left off.
    pub fn restore_session(&self, tracks: Vec<PlayableTrack>, index: usize, position_ms: u64, repeat: RepeatMode, shuffle: bool) {
        if tracks.is_empty() {
            return;
        }
        self.send(PlayerCommand::Restore { tracks, index, position_ms, repeat, shuffle });
    }

    pub fn state_seq(&self) -> u64 {
        self.seq.load(Ordering::Relaxed)
    }

    pub fn play(&self, tracks: Vec<PlayableTrack>, start: usize) {
        self.send(PlayerCommand::Play { tracks, start });
    }
    pub fn toggle(&self) {
        self.send(PlayerCommand::Toggle);
    }
    pub fn pause(&self) {
        self.send(PlayerCommand::Pause);
    }
    pub fn resume(&self) {
        self.send(PlayerCommand::Resume);
    }
    pub fn next(&self) {
        self.send(PlayerCommand::Next);
    }
    pub fn prev(&self) {
        self.send(PlayerCommand::Prev);
    }
    pub fn seek(&self, position_ms: i64) {
        self.send(PlayerCommand::Seek(position_ms));
    }
    pub fn set_volume(&self, volume: f32) {
        self.send(PlayerCommand::SetVolume(volume.clamp(0.0, 1.0)));
    }
    pub fn set_effect(&self, effect: SoundEffect) {
        self.send(PlayerCommand::SetEffect(effect));
    }
    pub fn cycle_repeat(&self) {
        self.send(PlayerCommand::CycleRepeat);
    }
    pub fn toggle_shuffle(&self) {
        self.send(PlayerCommand::ToggleShuffle);
    }
    /// Sets the playback mode as one atomic change (used by the mode menu in the UI).
    pub fn set_mode(&self, repeat: RepeatMode, shuffle: bool) {
        self.send(PlayerCommand::SetMode { repeat, shuffle });
    }
    pub fn play_index(&self, index: usize) {
        self.send(PlayerCommand::PlayIndex(index));
    }
    pub fn play_next(&self, track: PlayableTrack) {
        self.send(PlayerCommand::PlayNext(track));
    }
    pub fn set_output_prefs(&self, prefs: OutputPrefs) {
        self.send(PlayerCommand::SetOutputPrefs(prefs));
    }
    pub fn stop(&self) {
        self.send(PlayerCommand::Stop);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Stopped,
    Playing,
    Paused,
    Error,
}

impl Status {
    fn as_str(&self) -> &'static str {
        match self {
            Status::Stopped => "stopped",
            Status::Playing => "playing",
            Status::Paused => "paused",
            Status::Error => "error",
        }
    }
}

/// Shared-mode output: a rodio player fed into a cpal stream opened by the OS mixer.
struct SharedPlayer {
    // `player` must be dropped before `_sink` so the mixer detaches cleanly.
    player: Player,
    _sink: MixerDeviceSink,
    rate: u32,
    channels: u16,
    sample_format: String,
    device: String,
    backend: String,
}

enum ActiveOut {
    Shared(SharedPlayer),
    Exclusive(ExclusiveOut),
}

struct Inner {
    out: Option<ActiveOut>,
    output: OutputSpec,
    prefs: OutputPrefs,
    /// Set after an exclusive open fails so following tracks don't keep tearing down the device.
    excl_blocked: bool,
    /// Last exclusive failure reason, surfaced on the next shared OutputSpec.
    excl_note: Option<String>,
    device_name: String,
    queue: Vec<PlayableTrack>,
    /// Playback order over queue indices.
    order: Vec<usize>,
    /// Position inside `order` for the currently loaded track.
    pos: usize,
    index: usize,
    generation: u64,
    status: Status,
    volume: f32,
    repeat: RepeatMode,
    shuffle: bool,
    effect: SoundEffect,
    /// Shared with every effect-wrapped source so switching presets is lock-free and instant.
    fx: Arc<AtomicU8>,
    /// Shared 10-band equalizer applied after the effect stage.
    eq: EqHandle,
    /// Real-time visualisation tap at the end of the chain.
    vis: VisHandle,
    rng: u64,
    error: Option<String>,
    engine_tx: Sender<EngineMsg>,
    /// Shared with `AudioEngine::session_state()` so the shell can persist "last session".
    session: Arc<Mutex<PlaybackSession>>,
}

const HISTORY_STOP: i64 = 3000;

fn backend_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "WASAPI"
    } else if cfg!(target_os = "macos") {
        "CoreAudio"
    } else {
        "ALSA"
    }
}

/// Opens the default output device in shared mode. When `preferred_rate` is given the stream is
/// opened at that sample rate; if the device refuses it, the device default rate is used instead.
fn open_shared(preferred_rate: Option<u32>) -> Result<SharedPlayer, String> {
    let host = rodio::cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "没有可用的音频输出设备".to_string())?;
    let device_name = device
        .description()
        .ok()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|| "默认输出设备".to_string());
    let try_open = |rate: Option<u32>| -> Result<MixerDeviceSink, String> {
        let mut builder = DeviceSinkBuilder::from_device(device.clone()).map_err(|e| e.to_string())?;
        if let Some(r) = rate {
            if let Some(nz) = rodio::SampleRate::new(r) {
                builder = builder.with_sample_rate(nz);
            }
        }
        let mut sink = builder.open_stream().map_err(|e| e.to_string())?;
        sink.log_on_drop(false);
        Ok(sink)
    };
    let mut sink = match preferred_rate {
        Some(r) => match try_open(Some(r)) {
            Ok(s) => s,
            Err(_) => try_open(None).map_err(|e| format!("无法打开音频输出设备：{e}"))?,
        },
        None => try_open(None).map_err(|e| format!("无法打开音频输出设备：{e}"))?,
    };
    let cfg = *sink.config();
    let player = Player::connect_new(sink.mixer());
    let _ = &mut sink;
    Ok(SharedPlayer {
        player,
        _sink: sink,
        rate: cfg.sample_rate().get(),
        channels: cfg.channel_count().get(),
        sample_format: format!("{:?}", cfg.sample_format()),
        device: device_name,
        backend: backend_name().to_string(),
    })
}

fn audio_loop(
    rx: mpsc::Receiver<EngineMsg>,
    tx: Sender<EngineMsg>,
    snapshot: Arc<Mutex<PlayerSnapshot>>,
    queue_snap: Arc<Mutex<QueueSnapshot>>,
    session: Arc<Mutex<PlaybackSession>>,
    initial_volume: f32,
    initial_effect: SoundEffect,
    eq: EqHandle,
    vis: VisHandle,
    prefs: OutputPrefs,
    events: EventCallback,
) {
    // Open the default output device once. If it fails, keep the control loop alive so the UI
    // can still show a clear error and recover on the next Play attempt.
    let opened = open_shared(None);
    let (out, output, device_name) = match opened {
        Ok(sp) => {
            let spec = OutputSpec {
                backend: format!("{} · 共享", sp.backend),
                device: sp.device.clone(),
                sample_rate: sp.rate,
                channels: sp.channels,
                sample_format: sp.sample_format.clone(),
                mode: "shared".into(),
                source_sample_rate: 0,
                resampled: false,
                bit_perfect: false,
                follow_rate: prefs.follow_rate,
                note: None,
            };
            let device = sp.device.clone();
            (Some(ActiveOut::Shared(sp)), spec, device)
        }
        Err(e) => {
            let mut s = snapshot.lock().unwrap();
            s.status = "error".into();
            s.error = Some(format!("无法打开音频输出设备：{e}"));
            drop(s);
            events(EngineEvent::StateChanged);
            (None, OutputSpec::default(), String::new())
        }
    };

    if out.is_none() {
        // No usable device at startup: drain commands so senders never block, and report errors.
        while let Ok(msg) = rx.recv() {
            if let EngineMsg::Cmd(PlayerCommand::Shutdown) = msg {
                break;
            }
            let mut s = snapshot.lock().unwrap();
            s.status = "error".into();
            s.error = Some("音频输出设备不可用，请检查系统声音设置或连接扬声器/耳机后再试".to_string());
        }
        return;
    }

    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E3779B97F4A7C15)
        | 1;

    let mut inner = Inner {
        out,
        output,
        prefs,
        excl_blocked: false,
        excl_note: None,
        device_name,
        queue: Vec::new(),
        order: Vec::new(),
        pos: 0,
        index: 0,
        generation: 0,
        status: Status::Stopped,
        volume: initial_volume,
        repeat: RepeatMode::Off,
        shuffle: false,
        effect: initial_effect,
        fx: Arc::new(AtomicU8::new(initial_effect as u8)),
        eq,
        vis,
        rng: seed,
        error: None,
        engine_tx: tx.clone(),
        session,
    };
    inner.out_set_volume(inner.volume);
    inner.publish(&snapshot, &queue_snap);
    events(EngineEvent::StateChanged);

    loop {
        match rx.recv_timeout(Duration::from_millis(60)) {
            Ok(EngineMsg::Cmd(cmd)) => {
                let keep_running = inner.handle_command(cmd, &tx, &snapshot, &queue_snap, &events);
                if !keep_running {
                    break;
                }
            }
            Ok(EngineMsg::Finished(gen)) => {
                if gen == inner.generation {
                    inner.on_track_finished(&snapshot, &queue_snap, &events);
                }
            }
            Err(RecvTimeoutError::Timeout) => inner.tick(&snapshot),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    inner.out_stop();
    inner.vis.set_active(false);
}

impl Inner {
    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn shuffled_order(&mut self, n: usize, first: Option<usize>) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = (self.next_rand() as usize) % (i + 1);
            v.swap(i, j);
        }
        if let Some(f) = first {
            if let Some(p) = v.iter().position(|&x| x == f) {
                v.remove(p);
                v.insert(0, f);
            }
        }
        v
    }

    // ---- output backend helpers -------------------------------------------------------------

    fn out_clear(&mut self) {
        match &mut self.out {
            Some(ActiveOut::Shared(s)) => s.player.clear(),
            Some(ActiveOut::Exclusive(x)) => x.stop(),
            None => {}
        }
    }

    fn out_pause(&mut self) {
        match &mut self.out {
            Some(ActiveOut::Shared(s)) => s.player.pause(),
            Some(ActiveOut::Exclusive(x)) => x.set_paused(true),
            None => {}
        }
    }

    fn out_resume(&mut self) {
        match &mut self.out {
            Some(ActiveOut::Shared(s)) => s.player.play(),
            Some(ActiveOut::Exclusive(x)) => x.set_paused(false),
            None => {}
        }
    }

    fn out_stop(&mut self) {
        match &mut self.out {
            Some(ActiveOut::Shared(s)) => s.player.stop(),
            Some(ActiveOut::Exclusive(x)) => x.stop(),
            None => {}
        }
    }

    fn out_set_volume(&mut self, v: f32) {
        match &mut self.out {
            Some(ActiveOut::Shared(s)) => s.player.set_volume(v),
            Some(ActiveOut::Exclusive(x)) => x.set_volume(v),
            None => {}
        }
    }

    fn out_pos_ms(&self) -> i64 {
        match &self.out {
            Some(ActiveOut::Shared(s)) => s.player.get_pos().as_millis() as i64,
            Some(ActiveOut::Exclusive(x)) => x.position_ms(),
            None => 0,
        }
    }

    fn out_seek(&mut self, ms: u64) {
        match &mut self.out {
            Some(ActiveOut::Shared(s)) => {
                let _ = s.player.try_seek(Duration::from_millis(ms));
            }
            Some(ActiveOut::Exclusive(x)) => x.seek(ms),
            None => {}
        }
    }

    /// Makes sure the output backend is ready for a track with the given native sample rate and
    /// bit depth, re-opening the stream when needed (rate following / exclusive mode / fallback).
    fn prepare_output(&mut self, track_rate: u32, bit_depth: i32) -> Result<(), String> {
        if self.prefs.exclusive && !self.excl_blocked {
            // Exclusive mode needs the endpoint to itself, so release the shared stream first.
            self.out = None;
            match ExclusiveOut::open(track_rate, 2, bit_depth.max(0) as u32) {
                Ok(x) => {
                    x.set_volume(self.volume);
                    let device = if self.device_name.is_empty() {
                        "默认输出设备".to_string()
                    } else {
                        self.device_name.clone()
                    };
                    // Exclusive keeps the sample rate untouched, but the endpoint may only accept
                    // a narrower PCM container than the source bit depth (e.g. 24-bit FLAC on a
                    // 16-bit-only USB headset). Say so instead of silently claiming bit-perfect.
                    let out_bits = match x.format_label.as_str() {
                        "I16" => Some(16u32),
                        "I24" => Some(24),
                        "I32" | "F32" => Some(32),
                        _ => None,
                    };
                    let note = match out_bits {
                        Some(b) if bit_depth > 0 && bit_depth as u32 > b => Some(format!(
                            "设备独占模式仅接受 {b} 位 PCM，{bit_depth} 位曲目已按 {b} 位输出（采样率保持 {} Hz）",
                            track_rate
                        )),
                        _ => None,
                    };
                    // Bit-perfect only when the endpoint took a container at least as wide as the
                    // source. The sample rate is always untouched on the exclusive path.
                    let bit_perfect = match out_bits {
                        Some(b) => bit_depth <= 0 || bit_depth as u32 <= b,
                        None => true,
                    };
                    self.output = OutputSpec {
                        backend: format!("{} · 独占", backend_name()),
                        device,
                        sample_rate: track_rate,
                        channels: 2,
                        sample_format: x.format_label.clone(),
                        mode: "exclusive".into(),
                        source_sample_rate: track_rate,
                        resampled: false,
                        bit_perfect,
                        follow_rate: self.prefs.follow_rate,
                        note,
                    };
                    self.out = Some(ActiveOut::Exclusive(x));
                    return Ok(());
                }
                Err(msg) => {
                    self.excl_blocked = true;
                    self.excl_note = Some(msg);
                }
            }
        }

        let want_rate = if self.prefs.follow_rate { Some(track_rate) } else { None };
        let need_open = match &self.out {
            Some(ActiveOut::Shared(s)) => match want_rate {
                Some(r) => s.rate != r,
                None => false,
            },
            _ => true,
        };
        if need_open {
            self.out = None;
            let sp = open_shared(want_rate)?;
            self.device_name = sp.device.clone();
            self.out = Some(ActiveOut::Shared(sp));
        }
        let Some(ActiveOut::Shared(s)) = self.out.as_ref() else {
            return Err("音频输出不可用".into());
        };
        let resampled = s.rate != track_rate;
        let mut note = self
            .excl_note
            .take()
            .map(|m| format!("独占输出不可用，已回退共享模式：{m}"));
        if note.is_none() && self.prefs.follow_rate && resampled {
            note = Some(format!(
                "设备不接受跟随 {} Hz 输出，已改用 {} Hz 并重采样",
                track_rate, s.rate
            ));
        }
        self.output = OutputSpec {
            backend: format!("{} · 共享", s.backend),
            device: s.device.clone(),
            sample_rate: s.rate,
            channels: s.channels,
            sample_format: s.sample_format.clone(),
            mode: "shared".into(),
            source_sample_rate: track_rate,
            resampled,
            bit_perfect: false,
            follow_rate: self.prefs.follow_rate,
            note,
        };
        Ok(())
    }

    fn publish(&self, snapshot: &Arc<Mutex<PlayerSnapshot>>, queue_snap: &Arc<Mutex<QueueSnapshot>>) {
        {
            let mut sess = self.session.lock().unwrap();
            sess.queue.clear();
            sess.queue.extend(self.queue.iter().map(|t| t.id));
            sess.index = self.index;
            sess.repeat = self.repeat;
            sess.shuffle = self.shuffle;
        }
        {
            let mut q = queue_snap.lock().unwrap();
            q.items = self.queue.clone();
            q.index = self.index;
            q.order = self.order.clone();
            q.shuffle = self.shuffle;
        }
        let current = self.queue.get(self.index).cloned();
        let duration_ms = current.as_ref().map(|t| t.duration_ms).unwrap_or(0);
        {
            let mut s = snapshot.lock().unwrap();
            s.status = self.status.as_str().to_string();
            s.current = current;
            s.index = self.index;
            s.queue_len = self.queue.len();
            s.duration_ms = duration_ms;
            s.volume = self.volume;
            s.repeat = self.repeat;
            s.shuffle = self.shuffle;
            s.output = Some(self.output.clone());
            s.effect = self.effect.as_str().to_string();
            s.error = self.error.clone();
            if self.status == Status::Stopped || self.status == Status::Error {
                s.position_ms = 0;
            }
        }
    }

    /// Loads and starts the queue item at `idx`. Returns false if it could not be decoded.
    fn start_index(
        &mut self,
        idx: usize,
        snapshot: &Arc<Mutex<PlayerSnapshot>>,
        queue_snap: &Arc<Mutex<QueueSnapshot>>,
        events: &EventCallback,
    ) -> bool {
        self.start_index_ex(idx, snapshot, queue_snap, events, true)
    }

    /// `announce = false` restarts the current track (e.g. after an output backend change) without
    /// emitting `TrackStarted`, so it is not counted as a new play.
    fn start_index_ex(
        &mut self,
        idx: usize,
        snapshot: &Arc<Mutex<PlayerSnapshot>>,
        queue_snap: &Arc<Mutex<QueueSnapshot>>,
        events: &EventCallback,
        announce: bool,
    ) -> bool {
        let Some(track) = self.queue.get(idx).cloned() else {
            self.stop_playback(snapshot, queue_snap, events);
            return false;
        };
        self.index = idx;
        if !self.shuffle {
            self.pos = idx;
        } else if let Some(p) = self.order.iter().position(|&x| x == idx) {
            self.pos = p;
        }
        self.generation += 1;
        let gen = self.generation;
        // Every track gets its own chance at exclusive mode: an earlier failure (rate not
        // supported by the endpoint, device briefly busy with another app) must not pin the
        // rest of the session to the shared path.
        self.excl_blocked = false;
        self.excl_note = None;

        let opened = File::open(&track.path)
            .map_err(|e| format!("无法打开文件：{e}"))
            .and_then(|f| Decoder::try_from(f).map_err(|e| format!("无法解码此文件：{e}")));
        let decoder = match opened {
            Ok(d) => d,
            Err(msg) => {
                self.out_clear();
                self.status = Status::Error;
                self.error = Some(format!("{}：{}", track.filename, msg));
                self.publish(snapshot, queue_snap);
                events(EngineEvent::StateChanged);
                return false;
            }
        };

        let track_rate = decoder.sample_rate().get();
        if let Err(msg) = self.prepare_output(track_rate, track.bit_depth) {
            self.out = None;
            self.status = Status::Error;
            self.error = Some(format!("无法打开音频输出：{msg}"));
            self.publish(snapshot, queue_snap);
            events(EngineEvent::StateChanged);
            return false;
        }
        self.out_clear();
        // Wrap the decoder with the live effect chain, the 10-band EQ and the visualisation tap.
        // EffectSource/EqSource always render stereo f32 at the decoder's sample rate and read
        // their live parameters on every frame, so changes apply without a restart.
        let chain = VisSource::new(
            EqSource::new(EffectSource::new(decoder, self.fx.clone()), self.eq.clone()),
            self.vis.clone(),
        );
        let done_tx = self.engine_tx.clone();
        let finish = move || {
            let _ = done_tx.send(EngineMsg::Finished(gen));
        };
        match self.out.as_mut() {
            Some(ActiveOut::Shared(s)) => {
                s.player.append(chain);
                s.player.append(EmptyCallback::new(Box::new(finish)));
                s.player.set_volume(self.volume);
                s.player.play();
            }
            Some(ActiveOut::Exclusive(x)) => {
                x.set_paused(false);
                x.set_volume(self.volume);
                x.play_source(Box::new(chain), Box::new(finish));
            }
            None => {
                self.status = Status::Error;
                self.error = Some("音频输出设备不可用".into());
                self.publish(snapshot, queue_snap);
                events(EngineEvent::StateChanged);
                return false;
            }
        }
        self.status = Status::Playing;
        self.error = None;
        self.publish(snapshot, queue_snap);
        if let Ok(mut s) = snapshot.lock() {
            s.position_ms = 0;
        }
        self.session.lock().unwrap().position_ms = 0;
        if announce {
            events(EngineEvent::TrackStarted(track));
        }
        events(EngineEvent::StateChanged);
        true
    }

    fn stop_playback(&mut self, snapshot: &Arc<Mutex<PlayerSnapshot>>, queue_snap: &Arc<Mutex<QueueSnapshot>>, events: &EventCallback) {
        self.generation += 1;
        self.out_clear();
        self.vis.set_active(false);
        self.status = Status::Stopped;
        self.error = None;
        self.session.lock().unwrap().position_ms = 0;
        self.publish(snapshot, queue_snap);
        events(EngineEvent::StateChanged);
    }

    fn tick(&mut self, snapshot: &Arc<Mutex<PlayerSnapshot>>) {
        if self.status == Status::Playing || self.status == Status::Paused {
            let pos = self.out_pos_ms().max(0);
            let mut s = snapshot.lock().unwrap();
            s.position_ms = pos;
            drop(s);
            self.session.lock().unwrap().position_ms = pos;
        }
    }

    fn on_track_finished(&mut self, snapshot: &Arc<Mutex<PlayerSnapshot>>, queue_snap: &Arc<Mutex<QueueSnapshot>>, events: &EventCallback) {
        if self.queue.is_empty() {
            self.stop_playback(snapshot, queue_snap, events);
            return;
        }
        if self.repeat == RepeatMode::One {
            let idx = self.index;
            self.start_index(idx, snapshot, queue_snap, events);
            return;
        }
        if self.shuffle {
            if self.pos + 1 < self.order.len() {
                self.pos += 1;
                let idx = self.order[self.pos];
                self.start_index(idx, snapshot, queue_snap, events);
            } else if self.repeat != RepeatMode::Off {
                let first = self.order.first().copied();
                self.order = self.shuffled_order(self.queue.len(), first);
                self.pos = 0;
                if let Some(idx) = self.order.first().copied() {
                    self.start_index(idx, snapshot, queue_snap, events);
                }
            } else {
                self.stop_playback(snapshot, queue_snap, events);
            }
        } else if self.index + 1 < self.queue.len() {
            let idx = self.index + 1;
            self.start_index(idx, snapshot, queue_snap, events);
        } else if self.repeat == RepeatMode::All && !self.queue.is_empty() {
            self.start_index(0, snapshot, queue_snap, events);
        } else {
            self.stop_playback(snapshot, queue_snap, events);
        }
    }

    fn handle_command(
        &mut self,
        cmd: PlayerCommand,
        tx: &Sender<EngineMsg>,
        snapshot: &Arc<Mutex<PlayerSnapshot>>,
        queue_snap: &Arc<Mutex<QueueSnapshot>>,
        events: &EventCallback,
    ) -> bool {
        match cmd {
            PlayerCommand::Play { tracks, start } => {
                self.queue = tracks;
                if self.queue.is_empty() {
                    self.stop_playback(snapshot, queue_snap, events);
                    return true;
                }
                let start = start.min(self.queue.len() - 1);
                if self.shuffle {
                    self.order = self.shuffled_order(self.queue.len(), Some(start));
                    self.pos = 0;
                } else {
                    self.order = (0..self.queue.len()).collect();
                    self.pos = start;
                }
                self.start_index(start, snapshot, queue_snap, events);
            }
            PlayerCommand::Restore { tracks, index, position_ms, repeat, shuffle } => {
                if tracks.is_empty() {
                    return true;
                }
                self.queue = tracks;
                self.index = index.min(self.queue.len() - 1);
                self.repeat = repeat;
                self.shuffle = shuffle;
                if self.shuffle {
                    self.order = self.shuffled_order(self.queue.len(), Some(self.index));
                    self.pos = 0;
                } else {
                    self.order = (0..self.queue.len()).collect();
                    self.pos = self.index;
                }
                // Prepare the track like a normal start, then rewind, pause and mark the tap idle:
                // the restored session is loaded but silent until the user presses play, and it
                // does not count as a new play (announce = false).
                if self.start_index_ex(self.index, snapshot, queue_snap, events, false) {
                    let dur = self.queue.get(self.index).map(|t| t.duration_ms).unwrap_or(0).max(0) as u64;
                    let pos = position_ms.min(dur);
                    if pos > 0 {
                        self.out_seek(pos);
                    }
                    self.out_pause();
                    self.vis.set_active(false);
                    self.status = Status::Paused;
                    if let Ok(mut s) = snapshot.lock() {
                        s.position_ms = pos as i64;
                    }
                    self.session.lock().unwrap().position_ms = pos as i64;
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                }
            }
            PlayerCommand::Toggle => match self.status {
                Status::Playing => {
                    self.out_pause();
                    self.status = Status::Paused;
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                }
                Status::Paused => {
                    self.out_resume();
                    self.vis.set_active(true);
                    self.status = Status::Playing;
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                }
                Status::Stopped | Status::Error => {
                    if !self.queue.is_empty() {
                        let idx = self.index.min(self.queue.len() - 1);
                        self.start_index(idx, snapshot, queue_snap, events);
                    }
                }
            },
            PlayerCommand::Pause => {
                if self.status == Status::Playing {
                    self.out_pause();
                    self.status = Status::Paused;
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                }
            }
            PlayerCommand::Resume => {
                if self.status == Status::Paused {
                    self.out_resume();
                    self.vis.set_active(true);
                    self.status = Status::Playing;
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                }
            }
            PlayerCommand::Next => {
                if self.queue.is_empty() {
                    return true;
                }
                if self.shuffle {
                    if self.pos + 1 < self.order.len() {
                        self.pos += 1;
                        let idx = self.order[self.pos];
                        self.start_index(idx, snapshot, queue_snap, events);
                    } else if self.repeat == RepeatMode::All {
                        self.order = self.shuffled_order(self.queue.len(), None);
                        self.pos = 0;
                        let idx = self.order[0];
                        self.start_index(idx, snapshot, queue_snap, events);
                    } else {
                        self.stop_playback(snapshot, queue_snap, events);
                    }
                } else if self.index + 1 < self.queue.len() {
                    let idx = self.index + 1;
                    self.start_index(idx, snapshot, queue_snap, events);
                } else if self.repeat == RepeatMode::All {
                    self.start_index(0, snapshot, queue_snap, events);
                } else {
                    self.stop_playback(snapshot, queue_snap, events);
                }
            }
            PlayerCommand::Prev => {
                if self.queue.is_empty() {
                    return true;
                }
                let pos = self.out_pos_ms();
                if pos > HISTORY_STOP && (self.status == Status::Playing || self.status == Status::Paused) {
                    self.out_seek(0);
                    if let Ok(mut s) = snapshot.lock() {
                        s.position_ms = 0;
                    }
                    return true;
                }
                if self.shuffle {
                    if self.pos > 0 {
                        self.pos -= 1;
                        let idx = self.order[self.pos];
                        self.start_index(idx, snapshot, queue_snap, events);
                    } else {
                        let idx = self.order[self.pos];
                        self.start_index(idx, snapshot, queue_snap, events);
                    }
                } else if self.index > 0 {
                    let idx = self.index - 1;
                    self.start_index(idx, snapshot, queue_snap, events);
                } else {
                    let idx = if self.repeat == RepeatMode::All { self.queue.len() - 1 } else { 0 };
                    self.start_index(idx, snapshot, queue_snap, events);
                }
            }
            PlayerCommand::Seek(ms) => {
                if self.status == Status::Playing || self.status == Status::Paused {
                    let dur = self.queue.get(self.index).map(|t| t.duration_ms).unwrap_or(0);
                    let ms = ms.max(0).min(dur.max(0));
                    self.out_seek(ms as u64);
                    if let Ok(mut s) = snapshot.lock() {
                        s.position_ms = ms;
                    }
                }
            }
            PlayerCommand::SetVolume(v) => {
                self.volume = v.clamp(0.0, 1.0);
                self.out_set_volume(self.volume);
                if let Ok(mut s) = snapshot.lock() {
                    s.volume = self.volume;
                }
            }
            PlayerCommand::SetEffect(effect) => {
                self.effect = effect;
                self.fx.store(effect as u8, Ordering::Relaxed);
                self.publish(snapshot, queue_snap);
                events(EngineEvent::StateChanged);
            }
            PlayerCommand::CycleRepeat => {
                self.repeat = match self.repeat {
                    RepeatMode::Off => RepeatMode::All,
                    RepeatMode::All => RepeatMode::One,
                    RepeatMode::One => RepeatMode::Off,
                };
                self.publish(snapshot, queue_snap);
                events(EngineEvent::StateChanged);
            }
            PlayerCommand::ToggleShuffle => {
                self.shuffle = !self.shuffle;
                if self.queue.is_empty() {
                    self.order.clear();
                    self.pos = 0;
                } else if self.shuffle {
                    self.order = self.shuffled_order(self.queue.len(), Some(self.index));
                    self.pos = 0;
                } else {
                    self.order = (0..self.queue.len()).collect();
                    self.pos = self.index;
                }
                self.publish(snapshot, queue_snap);
                events(EngineEvent::StateChanged);
            }
            PlayerCommand::SetMode { repeat, shuffle } => {
                let shuffle_changed = self.shuffle != shuffle;
                self.repeat = repeat;
                self.shuffle = shuffle;
                if shuffle_changed {
                    if self.queue.is_empty() {
                        self.order.clear();
                        self.pos = 0;
                    } else if self.shuffle {
                        self.order = self.shuffled_order(self.queue.len(), Some(self.index));
                        self.pos = 0;
                    } else {
                        self.order = (0..self.queue.len()).collect();
                        self.pos = self.index;
                    }
                }
                self.publish(snapshot, queue_snap);
                events(EngineEvent::StateChanged);
            }
            PlayerCommand::PlayIndex(idx) => {
                if idx < self.queue.len() {
                    if self.shuffle {
                        if let Some(p) = self.order.iter().position(|&x| x == idx) {
                            self.pos = p;
                        }
                    }
                    self.start_index(idx, snapshot, queue_snap, events);
                }
            }
            PlayerCommand::PlayNext(track) => {
                if self.queue.is_empty() {
                    self.queue.push(track);
                    self.order = if self.shuffle {
                        self.shuffled_order(1, Some(0))
                    } else {
                        vec![0]
                    };
                    self.pos = 0;
                    self.start_index(0, snapshot, queue_snap, events);
                } else if self.shuffle {
                    let new_idx = self.queue.len();
                    self.queue.push(track);
                    let at = (self.pos + 1).min(self.order.len());
                    self.order.insert(at, new_idx);
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                } else {
                    let at = (self.index + 1).min(self.queue.len());
                    self.queue.insert(at, track);
                    self.order = (0..self.queue.len()).collect();
                    self.pos = self.index;
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                }
            }
            PlayerCommand::SetOutputPrefs(prefs) => {
                if self.prefs != prefs {
                    let active = matches!(self.status, Status::Playing | Status::Paused);
                    let was_paused = self.status == Status::Paused;
                    let pos = self.out_pos_ms().max(0) as u64;
                    self.prefs = prefs;
                    self.excl_blocked = false;
                    self.excl_note = None;
                    if active && !self.queue.is_empty() {
                        let idx = self.index;
                        // Re-open the output with the new preference; keep the listening position
                        // and do not count this as a new play.
                        self.start_index_ex(idx, snapshot, queue_snap, events, false);
                        if self.status == Status::Playing {
                            if pos > 0 {
                                self.out_seek(pos);
                                if let Ok(mut s) = snapshot.lock() {
                                    s.position_ms = pos as i64;
                                }
                            }
                            if was_paused {
                                self.out_pause();
                                self.status = Status::Paused;
                                self.publish(snapshot, queue_snap);
                                events(EngineEvent::StateChanged);
                            }
                        }
                    } else {
                        self.output.follow_rate = prefs.follow_rate;
                        self.publish(snapshot, queue_snap);
                        events(EngineEvent::StateChanged);
                    }
                }
            }
            PlayerCommand::Stop => self.stop_playback(snapshot, queue_snap, events),
            PlayerCommand::Shutdown => return false,
        }
        let _ = tx;
        true
    }
}
