//! Exclusive-mode (bit-perfect) output backend for Windows WASAPI.
//!
//! The shared output path goes through rodio/cpal and the Windows audio engine mixer, which
//! always resamples / converts to the shared mix format. This module bypasses that: it opens the
//! default render endpoint with `AUDCLNT_SHAREMODE_EXCLUSIVE` at the track's native sample rate,
//! feeds it from a dedicated worker thread, and reports the exact PCM format the endpoint accepted.
//! When the endpoint is busy or refuses the format, `open` returns an error and the engine falls
//! back to shared mode.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rodio::Source;

type DoneFn = Box<dyn FnOnce() + Send>;

/// Shared control block between the audio engine thread and the WASAPI worker thread.
struct Ctrl {
    volume_bits: AtomicU32,
    /// Frames consumed from the current source; the position within the track.
    frames: AtomicU64,
    rate: u32,
}

enum ExclCmd {
    Play { source: Box<dyn Source<Item = f32> + Send>, done: DoneFn },
    Pause,
    Resume,
    Stop,
    Seek(u64),
    Shutdown,
}

/// Handle to an exclusive-mode WASAPI output stream.
pub struct ExclusiveOut {
    tx: Sender<ExclCmd>,
    ctrl: Arc<Ctrl>,
    join: Option<JoinHandle<()>>,
    pub sample_rate: u32,
    pub channels: u16,
    /// Short sample-format label of the accepted PCM format ("F32" / "I32" / "I24" / "I16").
    pub format_label: String,
}

impl ExclusiveOut {
    /// Tries to open the default output endpoint in exclusive mode at `sample_rate` Hz, stereo.
    /// `prefer_bits` is the source bit depth (16/24/32) used to pick the PCM format first.
    pub fn open(sample_rate: u32, channels: u16, prefer_bits: u32) -> Result<Self, String> {
        #[cfg(target_os = "windows")]
        {
            Self::open_wasapi(sample_rate, channels, prefer_bits)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (sample_rate, channels, prefer_bits);
            Err("独占输出目前仅支持 Windows（WASAPI Exclusive）".into())
        }
    }

    #[cfg(target_os = "windows")]
    fn open_wasapi(sample_rate: u32, channels: u16, prefer_bits: u32) -> Result<Self, String> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<ExclCmd>();
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<String, String>>(1);
        let ctrl = Arc::new(Ctrl {
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            frames: AtomicU64::new(0),
            rate: sample_rate.max(1),
        });
        let ctrl_w = ctrl.clone();
        let join = thread::Builder::new()
            .name("amber-wasapi-exclusive".into())
            .spawn(move || worker(cmd_rx, ctrl_w, sample_rate, channels, prefer_bits, init_tx))
            .map_err(|e| format!("无法创建独占输出线程：{e}"))?;
        match init_rx.recv() {
            Ok(Ok(format_label)) => Ok(Self {
                tx: cmd_tx,
                ctrl,
                join: Some(join),
                sample_rate,
                channels,
                format_label,
            }),
            Ok(Err(msg)) => {
                let _ = cmd_tx.send(ExclCmd::Shutdown);
                let _ = join.join();
                Err(msg)
            }
            Err(_) => {
                let _ = join.join();
                Err("独占输出线程提前退出".into())
            }
        }
    }

    /// Starts playing `source` (already at this output's sample rate); `done` fires once the
    /// source has been exhausted.
    pub fn play_source(&self, source: Box<dyn Source<Item = f32> + Send>, done: DoneFn) {
        let _ = self.tx.send(ExclCmd::Play { source, done });
    }
    pub fn stop(&self) {
        let _ = self.tx.send(ExclCmd::Stop);
    }
    pub fn seek(&self, position_ms: u64) {
        let _ = self.tx.send(ExclCmd::Seek(position_ms));
    }
    pub fn set_paused(&self, paused: bool) {
        let _ = self.tx.send(if paused { ExclCmd::Pause } else { ExclCmd::Resume });
    }
    pub fn set_volume(&self, volume: f32) {
        self.ctrl.volume_bits.store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    pub fn position_ms(&self) -> i64 {
        let frames = self.ctrl.frames.load(Ordering::Relaxed);
        (frames as i64).saturating_mul(1000) / self.ctrl.rate as i64
    }
}

impl Drop for ExclusiveOut {
    fn drop(&mut self) {
        let _ = self.tx.send(ExclCmd::Shutdown);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

#[cfg(target_os = "windows")]
mod wasapi {
    use super::*;
    use windows::core::GUID;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator,
        AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, WAVEFORMATEX,
        WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
    const SUBTYPE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
    const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

    /// Buffer/period durations (in 100 ns units) tried in order for the event-driven exclusive
    /// stream. Larger buffers are preferred: the engine clamps the scheduling period to the
    /// endpoint's own cadence, and short periods (10–20 ms) drift noticeably on some USB devices,
    /// making playback run slow. 100 ms is accurate on the endpoints tested and still fine for
    /// music control latency (pause/seek are handled between events).
    const DURATIONS: [i64; 9] = [
        1_000_000, // 100 ms
        1_500_000, // 150 ms
        2_000_000, // 200 ms
        800_000,   // 80 ms
        500_000,   // 50 ms
        400_000,   // 40 ms
        200_000,   // 20 ms
        100_000,   // 10 ms
        50_000,    // 5 ms
    ];

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) enum Fmt {
        F32,
        I32,
        I24,
        I16,
    }

    impl Fmt {
        fn label(self) -> &'static str {
            match self {
                Fmt::F32 => "F32",
                Fmt::I32 => "I32",
                Fmt::I24 => "I24",
                Fmt::I16 => "I16",
            }
        }
        fn container_bits(self) -> u16 {
            match self {
                Fmt::F32 | Fmt::I32 | Fmt::I24 => 32,
                Fmt::I16 => 16,
            }
        }
        fn valid_bits(self) -> u16 {
            match self {
                Fmt::I24 => 24,
                other => other.container_bits(),
            }
        }
        fn bytes_per_frame(self, channels: u16) -> usize {
            self.container_bits() as usize / 8 * channels as usize
        }
    }

    fn candidates(prefer_bits: u32) -> Vec<Fmt> {
        match prefer_bits {
            16 => vec![Fmt::I16, Fmt::I32, Fmt::F32],
            24 => vec![Fmt::I24, Fmt::F32, Fmt::I32, Fmt::I16],
            32 => vec![Fmt::I32, Fmt::F32, Fmt::I16],
            _ => vec![Fmt::F32, Fmt::I32, Fmt::I16],
        }
    }

    fn wave_format(rate: u32, channels: u16, fmt: Fmt) -> WAVEFORMATEXTENSIBLE {
        let block = fmt.bytes_per_frame(channels) as u16;
        let is_float = fmt == Fmt::F32;
        WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE,
                nChannels: channels,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * block as u32,
                nBlockAlign: block,
                wBitsPerSample: fmt.container_bits(),
                cbSize: 22,
            },
            Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: fmt.valid_bits() },
            // SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT (or FRONT_CENTER for mono)
            dwChannelMask: if channels == 1 { 0x4 } else { 0x3 },
            SubFormat: if is_float { SUBTYPE_FLOAT } else { SUBTYPE_PCM },
        }
    }

    /// Writes one stereo frame in the device's PCM format into `out` (2 or 4 bytes per sample).
    #[inline]
    fn write_stereo(out: &mut [u8], fmt: Fmt, l: f32, r: f32) {
        match fmt {
            Fmt::F32 => {
                out[0..4].copy_from_slice(&l.to_le_bytes());
                out[4..8].copy_from_slice(&r.to_le_bytes());
            }
            Fmt::I32 => {
                let q = |v: f32| -> i32 { ((v.clamp(-1.0, 1.0) as f64) * 2147483647.0).round() as i32 };
                out[0..4].copy_from_slice(&q(l).to_le_bytes());
                out[4..8].copy_from_slice(&q(r).to_le_bytes());
            }
            Fmt::I24 => {
                // 24 valid bits left-aligned in a 32-bit container.
                let q = |v: f32| -> i32 { (((v.clamp(-1.0, 1.0) as f64) * 8388607.0).round() as i32) << 8 };
                out[0..4].copy_from_slice(&q(l).to_le_bytes());
                out[4..8].copy_from_slice(&q(r).to_le_bytes());
            }
            Fmt::I16 => {
                let q = |v: f32| -> i16 { ((v.clamp(-1.0, 1.0) as f64) * 32767.0).round() as i16 };
                out[0..2].copy_from_slice(&q(l).to_le_bytes());
                out[2..4].copy_from_slice(&q(r).to_le_bytes());
            }
        }
    }

    struct Device {
        client: IAudioClient,
        render: IAudioRenderClient,
        event: HANDLE,
        buf_frames: u32,
        fmt: Fmt,
        started: bool,
    }

    impl Drop for Device {
        fn drop(&mut self) {
            unsafe {
                if self.started {
                    let _ = self.client.Stop();
                }
                let _ = CloseHandle(self.event);
            }
        }
    }

    struct CurrentSource {
        src: Box<dyn Source<Item = f32> + Send>,
        done: Option<DoneFn>,
    }

    fn init_device(sample_rate: u32, channels: u16, prefer_bits: u32) -> Result<(Device, String), String> {
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("无法创建音频设备枚举器：{e}"))?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(|e| format!("无法获取默认输出设备：{e}"))?;
            let client: IAudioClient = device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| format!("无法激活输出设备：{e}"))?;

            let mut chosen: Option<(Fmt, WAVEFORMATEXTENSIBLE)> = None;
            for f in candidates(prefer_bits) {
                let wf = wave_format(sample_rate, channels, f);
                let hr = client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &wf.Format, None);
                if hr.0 == 0 {
                    chosen = Some((f, wf));
                    break;
                }
            }
            let Some((fmt, wf)) = chosen else {
                return Err(format!(
                    "设备不支持独占模式的 {sample_rate} Hz / {channels} 声道 PCM 格式（可能被其他程序占用或驱动不支持）"
                ));
            };

            let event = CreateEventW(None, false, false, None).map_err(|e| format!("无法创建音频事件：{e}"))?;
            let mut init_err: Option<String> = None;
            let mut buf_ok = false;
            // Exclusive + event-driven: hnsPeriodicity must be nonzero and equal hnsBufferDuration.
            for dur in DURATIONS {
                match client.Initialize(
                    AUDCLNT_SHAREMODE_EXCLUSIVE,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    dur,
                    dur,
                    &wf.Format,
                    None,
                ) {
                    Ok(()) => {
                        buf_ok = true;
                        break;
                    }
                    Err(e) => init_err = Some(e.to_string()),
                }
            }
            if !buf_ok {
                let _ = CloseHandle(event);
                return Err(format!("独占模式初始化失败：{}", init_err.unwrap_or_else(|| "未知错误".into())));
            }
            if let Err(e) = client.SetEventHandle(event) {
                let _ = CloseHandle(event);
                return Err(format!("独占模式设置事件失败：{e}"));
            }
            let render: IAudioRenderClient = client.GetService().map_err(|e| format!("无法获取渲染接口：{e}"))?;
            let buf_frames = client.GetBufferSize().map_err(|e| format!("无法读取缓冲区大小：{e}"))?;
            Ok((
                Device {
                    client,
                    render,
                    event,
                    buf_frames,
                    fmt,
                    started: false,
                },
                fmt.label().to_string(),
            ))
        }
    }

    pub(super) fn run_worker(
        cmd_rx: Receiver<ExclCmd>,
        ctrl: Arc<Ctrl>,
        sample_rate: u32,
        channels: u16,
        prefer_bits: u32,
        init_tx: mpsc::SyncSender<Result<String, String>>,
    ) {
        unsafe {
            // RPC_E_CHANGED_MODE is fine: COM is already initialised on this thread.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let (mut dev, label) = match init_device(sample_rate, channels, prefer_bits) {
                Ok(pair) => pair,
                Err(msg) => {
                    let _ = init_tx.send(Err(msg));
                    return;
                }
            };
            let _ = init_tx.send(Ok(label));

            let mut current: Option<CurrentSource> = None;
            let mut pending: Option<ExclCmd> = None;
            let mut paused = false;
            let bytes_per_frame = dev.fmt.bytes_per_frame(channels);

            'outer: loop {
                // 1. Apply all queued control commands.
                loop {
                    let next = match pending.take() {
                        Some(c) => Ok(c),
                        None => cmd_rx.try_recv(),
                    };
                    match next {
                        Ok(ExclCmd::Play { source, done }) => {
                            current = Some(CurrentSource { src: source, done: Some(done) });
                            ctrl.frames.store(0, Ordering::Relaxed);
                            paused = false;
                            let _ = dev.client.Stop();
                            let _ = dev.client.Reset();
                            dev.started = dev.client.Start().is_ok();
                        }
                        Ok(ExclCmd::Pause) => {
                            if !paused {
                                paused = true;
                                if dev.started {
                                    let _ = dev.client.Stop();
                                }
                            }
                        }
                        Ok(ExclCmd::Resume) => {
                            if paused {
                                paused = false;
                                if dev.started {
                                    let _ = dev.client.Start();
                                }
                            }
                        }
                        Ok(ExclCmd::Stop) => {
                            current = None;
                            paused = false;
                            if dev.started {
                                let _ = dev.client.Stop();
                                let _ = dev.client.Reset();
                                dev.started = false;
                            }
                        }
                        Ok(ExclCmd::Seek(ms)) => {
                            if let Some(cur) = current.as_mut() {
                                let _ = cur.src.try_seek(Duration::from_millis(ms));
                                ctrl.frames.store(ms * ctrl.rate as u64 / 1000, Ordering::Relaxed);
                                if dev.started {
                                    // Flush queued audio so the new position is heard right away.
                                    let _ = dev.client.Stop();
                                    let _ = dev.client.Reset();
                                    if !paused {
                                        let _ = dev.client.Start();
                                    }
                                }
                            }
                        }
                        Ok(ExclCmd::Shutdown) => break 'outer,
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => break 'outer,
                    }
                }

                // 2. Nothing to play (or paused): wait briefly for the next command.
                if current.is_none() || !dev.started || paused {
                    match cmd_rx.recv_timeout(Duration::from_millis(15)) {
                        Ok(c) => pending = Some(c),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break 'outer,
                    }
                    continue;
                }

                // 3. Refill the full buffer whenever the endpoint signals that one is free.
                // Event-driven exclusive mode uses two ping-pong buffers: every event frees one
                // whole buffer and the packet size must equal the buffer size exactly.
                if WaitForSingleObject(dev.event, 15) != WAIT_OBJECT_0 {
                    continue;
                }
                let ptr = match dev.render.GetBuffer(dev.buf_frames) {
                    Ok(p) => p,
                    Err(_) => continue,
                };
                let data = std::slice::from_raw_parts_mut(ptr as *mut u8, dev.buf_frames as usize * bytes_per_frame);
                let vol = f32::from_bits(ctrl.volume_bits.load(Ordering::Relaxed)) as f64;
                let mut consumed: u32 = 0;
                let mut finished = false;

                for i in 0..dev.buf_frames as usize {
                    let (l, r) = if finished {
                        (0.0f32, 0.0f32)
                    } else if let Some(cur) = current.as_mut() {
                        match (cur.src.next(), cur.src.next()) {
                            (Some(l), Some(r)) => {
                                consumed += 1;
                                ((l as f64 * vol) as f32, (r as f64 * vol) as f32)
                            }
                            _ => {
                                finished = true;
                                (0.0f32, 0.0f32)
                            }
                        }
                    } else {
                        (0.0f32, 0.0f32)
                    };
                    let off = i * bytes_per_frame;
                    // Render one frame into a scratch buffer first: write_stereo writes a full
                    // 32-bit-container stereo frame, while the device may want 16-bit (4 bytes)
                    // or mono (half a stereo frame), so only the leading bytes are copied.
                    let mut frame = [0u8; 8];
                    write_stereo(&mut frame, dev.fmt, l, r);
                    data[off..off + bytes_per_frame].copy_from_slice(&frame[..bytes_per_frame]);
                }
                let _ = dev.render.ReleaseBuffer(dev.buf_frames, 0);
                if consumed > 0 {
                    ctrl.frames.fetch_add(consumed as u64, Ordering::Relaxed);
                }
                if finished {
                    if let Some(mut cur) = current.take() {
                        if let Some(done) = cur.done.take() {
                            done();
                        }
                    }
                    if dev.started {
                        let _ = dev.client.Stop();
                        dev.started = false;
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn worker(
    cmd_rx: Receiver<ExclCmd>,
    ctrl: Arc<Ctrl>,
    sample_rate: u32,
    channels: u16,
    prefer_bits: u32,
    init_tx: mpsc::SyncSender<Result<String, String>>,
) {
    wasapi::run_worker(cmd_rx, ctrl, sample_rate, channels, prefer_bits, init_tx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_reports_error_instead_of_panicking() {
        // Whatever the machine has (or lacks), opening an unsupported rate must fail cleanly.
        let r = ExclusiveOut::open(7, 2, 16);
        assert!(r.is_err());
    }
}
