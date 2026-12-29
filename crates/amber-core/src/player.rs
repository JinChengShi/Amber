//! Audio playback engine. Owns the output device and rodio player on a dedicated thread so the
//! UI (and WebView) can never block decoding or output. The UI polls `snapshot()` / `queue()`.

use std::fs::File;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::source::EmptyCallback;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::effects::{EffectSource, SoundEffect};
use crate::eq::{EqHandle, EqSource};
use crate::models::{OutputSpec, PlayableTrack, PlayerSnapshot, QueueSnapshot, RepeatMode};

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
    seq: Arc<AtomicU64>,
}

impl AudioEngine {
    pub fn new(initial_volume: f32, initial_effect: SoundEffect, eq: EqHandle, events: EventCallback) -> Self {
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
        let snap_for_thread = snapshot.clone();
        let queue_for_thread = queue.clone();
        let tx_for_thread = tx.clone();
        let _ = thread::Builder::new()
            .name("amber-audio".into())
            .spawn(move || {
                audio_loop(rx, tx_for_thread, snap_for_thread, queue_for_thread, volume, initial_effect, eq, events);
            });
        Self {
            tx,
            snapshot,
            queue,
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

struct Inner {
    player: Player,
    _sink: MixerDeviceSink,
    output: OutputSpec,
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
    rng: u64,
    error: Option<String>,
    engine_tx: Sender<EngineMsg>,
}

const HISTORY_STOP: i64 = 3000;

fn audio_loop(
    rx: mpsc::Receiver<EngineMsg>,
    tx: Sender<EngineMsg>,
    snapshot: Arc<Mutex<PlayerSnapshot>>,
    queue_snap: Arc<Mutex<QueueSnapshot>>,
    initial_volume: f32,
    initial_effect: SoundEffect,
    eq: EqHandle,
    events: EventCallback,
) {
    // Open the default output device once. If it fails, keep the control loop alive so the UI
    // can still show a clear error and recover on the next Play attempt.
    let opened = DeviceSinkBuilder::open_default_sink();
    let (sink, output) = match opened {
        Ok(mut sink) => {
            sink.log_on_drop(false);
            let cfg = *sink.config();
            let device = rodio::cpal::default_host()
                .default_output_device()
                .and_then(|d| d.description().ok())
                .map(|d| d.name().to_string())
                .unwrap_or_else(|| "默认输出设备".to_string());
            let backend = if cfg!(target_os = "windows") {
                "WASAPI"
            } else if cfg!(target_os = "macos") {
                "CoreAudio"
            } else {
                "ALSA"
            };
            let output = OutputSpec {
                backend: format!("{backend} · 共享"),
                device,
                sample_rate: cfg.sample_rate().get(),
                channels: cfg.channel_count().get(),
                sample_format: format!("{:?}", cfg.sample_format()),
                mode: "shared".into(),
            };
            (Some(sink), Some(output))
        }
        Err(e) => {
            let mut s = snapshot.lock().unwrap();
            s.status = "error".into();
            s.error = Some(format!("无法打开音频输出设备：{e}"));
            drop(s);
            events(EngineEvent::StateChanged);
            (None, None)
        }
    };

    let Some(sink) = sink else {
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
    };

    let player = Player::connect_new(sink.mixer());
    player.set_volume(initial_volume);
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E3779B97F4A7C15)
        | 1;

    let mut inner = Inner {
        player,
        _sink: sink,
        output: output.unwrap_or_default(),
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
        rng: seed,
        error: None,
        engine_tx: tx.clone(),
    };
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
    inner.player.stop();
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

    fn publish(&self, snapshot: &Arc<Mutex<PlayerSnapshot>>, queue_snap: &Arc<Mutex<QueueSnapshot>>) {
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
    fn start_index(&mut self, idx: usize, snapshot: &Arc<Mutex<PlayerSnapshot>>, queue_snap: &Arc<Mutex<QueueSnapshot>>, events: &EventCallback) -> bool {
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

        let opened = File::open(&track.path).map_err(|e| format!("无法打开文件：{e}")).and_then(|f| {
            Decoder::try_from(f).map_err(|e| format!("无法解码此文件：{e}"))
        });
        let decoder = match opened {
            Ok(d) => d,
            Err(msg) => {
                self.player.clear();
                self.status = Status::Error;
                self.error = Some(format!("{}：{}", track.filename, msg));
                self.publish(snapshot, queue_snap);
                events(EngineEvent::StateChanged);
                return false;
            }
        };

        self.player.clear();
        // Wrap the decoder with the live effect chain. It always renders stereo f32 and reads the
        // active preset from `fx` on every frame, so later effect changes apply without a restart.
        self.player.append(EqSource::new(EffectSource::new(decoder, self.fx.clone()), self.eq.clone()));
        let done_tx = self.engine_tx.clone();
        self.player.append(EmptyCallback::new(Box::new(move || {
            let _ = done_tx.send(EngineMsg::Finished(gen));
        })));
        self.player.set_volume(self.volume);
        self.player.play();
        self.status = Status::Playing;
        self.error = None;
        self.publish(snapshot, queue_snap);
        if let Ok(mut s) = snapshot.lock() {
            s.position_ms = 0;
        }
        events(EngineEvent::TrackStarted(track));
        events(EngineEvent::StateChanged);
        true
    }

    fn stop_playback(&mut self, snapshot: &Arc<Mutex<PlayerSnapshot>>, queue_snap: &Arc<Mutex<QueueSnapshot>>, events: &EventCallback) {
        self.generation += 1;
        self.player.clear();
        self.status = Status::Stopped;
        self.error = None;
        self.publish(snapshot, queue_snap);
        events(EngineEvent::StateChanged);
    }

    fn tick(&mut self, snapshot: &Arc<Mutex<PlayerSnapshot>>) {
        if self.status == Status::Playing || self.status == Status::Paused {
            let pos = self.player.get_pos().as_millis() as i64;
            let mut s = snapshot.lock().unwrap();
            s.position_ms = pos.max(0);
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
            PlayerCommand::Toggle => match self.status {
                Status::Playing => {
                    self.player.pause();
                    self.status = Status::Paused;
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                }
                Status::Paused => {
                    self.player.play();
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
                    self.player.pause();
                    self.status = Status::Paused;
                    self.publish(snapshot, queue_snap);
                    events(EngineEvent::StateChanged);
                }
            }
            PlayerCommand::Resume => {
                if self.status == Status::Paused {
                    self.player.play();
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
                let pos = self.player.get_pos().as_millis() as i64;
                if pos > HISTORY_STOP && (self.status == Status::Playing || self.status == Status::Paused) {
                    let _ = self.player.try_seek(Duration::from_millis(0));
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
                    let _ = self.player.try_seek(Duration::from_millis(ms as u64));
                    if let Ok(mut s) = snapshot.lock() {
                        s.position_ms = ms;
                    }
                }
            }
            PlayerCommand::SetVolume(v) => {
                self.volume = v.clamp(0.0, 1.0);
                self.player.set_volume(self.volume);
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
            PlayerCommand::Stop => self.stop_playback(snapshot, queue_snap, events),
            PlayerCommand::Shutdown => return false,
        }
        let _ = tx;
        true
    }
}
