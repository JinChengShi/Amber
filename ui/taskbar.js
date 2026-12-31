// Windows taskbar lyric strip (KuGou-style).
// The main window pushes lyric state through the `taskbar:state` event (same packet as the
// desktop lyrics overlay). This page renders one karaoke line + the Amber badge; hovering swaps
// the lyric for playback controls, right-click opens the native strip menu, and dragging the
// strip sideways adjusts its position along the taskbar (persisted by the Rust side).

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const emit = (ev, payload) => window.__TAURI__.event.emit(ev, payload);
const $ = (id) => document.getElementById(id);

// Strip padding (12) + badge (19) + gap (6) — everything in the window except the lyric viewport.
const CHROME = 37;
const MIN_W = 172;
const MAX_W = 220;
// Marquee (long lyrics scroll inside the capped strip instead of stretching across the taskbar).
const MARQUEE_SPEED = 30; // logical px per second
const MARQUEE_START_HOLD = 900;
const MARQUEE_END_HOLD = 900;
const MARQUEE_RESET_HOLD = 700;
const DRAG_THRESHOLD = 4;

const S = {
  style: null,
  lines: [],
  synced: false,
  playing: false,
  durationMs: 0,
  anchorPos: 0,
  anchorAt: performance.now(),
  empty: '',
  title: '',
  artist: '',
  liked: false,
  hasTrack: false,
  lastSig: '',
  lastText: '',
  winW: 200,
  lastDesired: -1,
  fitTimer: 0,
  fitSeq: 0,
  raf: 0,
  hover: false,
  themeLight: null,
  dragEndedAt: 0,
};

const M = {
  active: false,
  overflow: 0,
  offset: 0,
  phase: 'idle', // hold-start | scroll | hold-end
  phaseUntil: 0,
  lastT: 0,
};

// ---------------------------------------------------------------- theme (follows Windows taskbar)

async function refreshTheme() {
  let light = false;
  try {
    light = !!(await invoke('taskbar_theme_light'));
  } catch {
    light = false;
  }
  if (light === S.themeLight) return;
  S.themeLight = light;
  document.documentElement.classList.toggle('dark', !light);
}

// ---------------------------------------------------------------- layout vars

function applyStyle(st) {
  const r = document.documentElement.style;
  const h = Math.max(24, window.innerHeight || 40);
  const size = Math.max(11, Math.min(22, Math.round(h * 0.38)));
  r.setProperty('--tb-size', `${size}px`);
  const font = String(st?.font || 'Microsoft YaHei').replace(/"/g, '');
  r.setProperty('--tb-font', `"${font}", "Microsoft YaHei", "PingFang SC", sans-serif`);
  r.setProperty('--tb-weight', st?.bold === false ? '500' : '600');
  // Re-measure after a font/size change.
  scheduleFit(0);
}

// ---------------------------------------------------------------- karaoke view

function currentPos() {
  let pos = S.anchorPos + (S.playing ? performance.now() - S.anchorAt : 0);
  if (S.durationMs > 0 && pos > S.durationMs) pos = S.durationMs;
  return Math.max(0, pos);
}

function computeView() {
  const pos = currentPos();
  const lines = S.lines;
  if (S.empty || !lines.length) {
    return { empty: true, cur: S.empty || '琥珀音乐', frac: 0 };
  }
  if (S.synced) {
    let idx = -1;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].t > 0 && lines[i].t <= pos + 60) idx = i;
      else break;
    }
    if (idx < 0) return { empty: false, cur: lines[0].text, frac: 0 };
    const cur = lines[idx];
    const start = cur.t > 0 ? cur.t : 0;
    let end = lines[idx + 1]?.t || 0;
    if (!(end > start)) end = S.durationMs > start ? S.durationMs : start + 7000;
    const span = Math.max(450, end - start);
    const frac = Math.max(0, Math.min(1, (pos - start) / span));
    return { empty: false, cur: cur.text, frac };
  }
  const n = lines.length;
  let idx = 0;
  if (S.durationMs > 0) idx = Math.min(n - 1, Math.floor((pos / S.durationMs) * n));
  return { empty: false, cur: lines[idx]?.text || '', frac: 1 };
}

function render(force = false) {
  const v = computeView();
  const fracPct = Math.round(v.frac * 1000) / 10;
  const sig = `${v.empty}|${v.cur}|${fracPct}`;
  if (!force && sig === S.lastSig) return;
  S.lastSig = sig;
  const line = $('line');
  if (v.empty) {
    const msg = v.cur.replace(/桌面歌词/g, '任务栏歌词');
    line.classList.add('is-plain');
    line.style.removeProperty('--p');
    if (S.lastText !== msg) {
      line.textContent = msg;
      S.lastText = msg;
      resetMarqueeVisual();
      scheduleFit();
    }
    return;
  }
  line.classList.remove('is-plain');
  if (S.lastText !== v.cur) {
    line.textContent = v.cur;
    S.lastText = v.cur;
    resetMarqueeVisual();
    scheduleFit();
  }
  line.style.setProperty('--p', String(fracPct));
}

function tick(now) {
  S.raf = 0;
  render();
  updateMarquee(now || performance.now());
  if (S.playing || M.active) S.raf = requestAnimationFrame(tick);
}

function scheduleTick() {
  if (!S.raf && (S.playing || M.active)) S.raf = requestAnimationFrame(tick);
}

// ---------------------------------------------------------------- window sizing (fits the lyric)

function scheduleFit(delay = 50) {
  clearTimeout(S.fitTimer);
  S.fitTimer = setTimeout(() => fitWidth(false), delay);
}

function clampWidth(w) {
  return Math.min(MAX_W, Math.max(MIN_W, w));
}

async function fitWidth(force) {
  const line = $('line');
  if (!line) return;
  const rectW = line.getBoundingClientRect().width || 0;
  const natural = Math.ceil(rectW);
  const desired = clampWidth(Math.ceil(natural + CHROME));
  if (!force && desired === S.lastDesired) {
    refreshMarquee(false);
    return;
  }
  S.lastDesired = desired;
  const seq = ++S.fitSeq;
  let eff = desired;
  try {
    const r = await invoke('taskbar_lyrics_set_width', { width: desired });
    if (Number.isFinite(r) && r > 0) eff = r;
  } catch {}
  if (seq !== S.fitSeq) return;
  S.winW = eff;
  refreshMarquee(true);
}

// ---------------------------------------------------------------- marquee for long lyrics

function resetMarqueeVisual() {
  M.active = false;
  M.overflow = 0;
  M.offset = 0;
  M.phase = 'idle';
  const line = $('line');
  if (line) line.style.transform = '';
  const lv = $('lyricView');
  if (lv) lv.classList.remove('scrolling');
}

function applyOffset() {
  const line = $('line');
  if (!line) return;
  line.style.transform = M.offset > 0.05 ? `translateX(${-M.offset.toFixed(1)}px)` : '';
}

function refreshMarquee(reset) {
  const line = $('line');
  const lv = $('lyricView');
  if (!line || !lv) return;
  const natural = Math.ceil(line.getBoundingClientRect().width || 0);
  const avail = Math.max(1, (S.winW || 200) - CHROME);
  const overflow = natural - avail;
  if (overflow > 1.5) {
    lv.classList.add('scrolling');
    M.active = true;
    M.overflow = overflow;
    // Also start fresh when a previous text reset left the phase idle (a long line followed by
    // another long line keeps the same capped window width, so `reset` is false in that case).
    if (reset || M.phase === 'idle') {
      M.offset = 0;
      M.phase = 'hold-start';
      M.phaseUntil = performance.now() + MARQUEE_START_HOLD;
      applyOffset();
    }
    scheduleTick();
  } else {
    lv.classList.remove('scrolling');
    M.active = false;
    M.overflow = 0;
    M.offset = 0;
    applyOffset();
  }
}

function updateMarquee(now) {
  if (!M.active) return;
  if (S.hover || S.dragActive) return;
  if (now < M.phaseUntil) return;
  if (M.phase === 'hold-start') {
    M.phase = 'scroll';
    M.lastT = now;
    return;
  }
  if (M.phase === 'scroll') {
    const dt = Math.min(64, Math.max(0, now - (M.lastT || now)));
    M.lastT = now;
    M.offset += (MARQUEE_SPEED * dt) / 1000;
    if (M.offset >= M.overflow) {
      M.offset = M.overflow;
      applyOffset();
      M.phase = 'hold-end';
      M.phaseUntil = now + MARQUEE_END_HOLD;
      return;
    }
    applyOffset();
    return;
  }
  if (M.phase === 'hold-end') {
    M.offset = 0;
    applyOffset();
    M.phase = 'hold-start';
    M.phaseUntil = now + MARQUEE_RESET_HOLD;
  }
}

// ---------------------------------------------------------------- drag along the taskbar

let drag = null;
let tickBusy = false;
let tickPending = false;

function scheduleDragTick() {
  if (tickBusy) {
    tickPending = true;
    return;
  }
  tickBusy = true;
  invoke('taskbar_lyrics_drag_tick')
    .then((still) => {
      tickBusy = false;
      if (still === false) {
        finishDrag(null, true);
        return;
      }
      if (tickPending) {
        tickPending = false;
        scheduleDragTick();
      }
    })
    .catch(() => {
      tickBusy = false;
    });
}

function finishDrag(e, remoteEnded) {
  if (!drag) return;
  const active = drag.active;
  const id = drag.id;
  drag = null;
  S.dragActive = false;
  try {
    if (!remoteEnded && e && $('strip').hasPointerCapture?.(id)) $('strip').releasePointerCapture(id);
  } catch {}
  if (active) {
    document.body.classList.remove('dragging');
    S.dragEndedAt = performance.now();
    if (!remoteEnded) invoke('taskbar_lyrics_drag_end').catch(() => {});
  }
}

// ---------------------------------------------------------------- interaction

function bind() {
  const strip = $('strip');

  strip.addEventListener('pointerdown', (e) => {
    S.hover = true;
    if (e.button !== 0) return;
    if (e.target?.closest?.('[data-act]')) return;
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY, active: false, ready: false };
    try {
      strip.setPointerCapture(e.pointerId);
    } catch {}
  });

  strip.addEventListener('pointermove', (e) => {
    if (!drag || e.pointerId !== drag.id) return;
    if (!drag.active) {
      if (Math.abs(e.clientX - drag.x) < DRAG_THRESHOLD && Math.abs(e.clientY - drag.y) < DRAG_THRESHOLD) return;
      drag.active = true;
      drag.ready = false;
      S.dragActive = true;
      document.body.classList.add('dragging');
      // Wait for the native drag state before polling it (the Rust side records the cursor
      // origin; a tick that raced ahead would find no drag and end it immediately).
      const cur = drag;
      invoke('taskbar_lyrics_drag_start')
        .then(() => {
          if (drag !== cur) return;
          cur.ready = true;
          scheduleDragTick();
        })
        .catch(() => {
          if (drag === cur) finishDrag(null, true);
        });
      return;
    }
    if (drag.ready) scheduleDragTick();
  });

  strip.addEventListener('pointerup', (e) => finishDrag(e, false));
  strip.addEventListener('pointercancel', (e) => finishDrag(e, false));
  strip.addEventListener('lostpointercapture', () => finishDrag(null, false));
  strip.addEventListener('pointerenter', () => {
    S.hover = true;
  });
  strip.addEventListener('pointerleave', () => {
    if (!drag) S.hover = false;
  });

  document.addEventListener('click', async (e) => {
    if (performance.now() - S.dragEndedAt < 300) return;
    const btn = e.target?.closest?.('[data-act]');
    if (btn) {
      const act = btn.dataset.act;
      try {
        if (act === 'prev') await invoke('player_prev');
        else if (act === 'next') await invoke('player_next');
        else if (act === 'toggle') await invoke('player_toggle');
        else if (act === 'like') await invoke('taskbar_lyrics_like');
        else if (act === 'open') await invoke('taskbar_lyrics_open_main');
      } catch (err) {
        console.warn('taskbar action failed', act, err);
      }
      return;
    }
    // Click on the lyric itself opens the main window (like clicking the KuGou badge).
    if (S.dragActive) return;
    try {
      await invoke('taskbar_lyrics_open_main');
    } catch {}
  });

  document.addEventListener('contextmenu', async (e) => {
    e.preventDefault();
    try {
      await invoke('taskbar_lyrics_menu');
    } catch (err) {
      console.warn('taskbar menu failed', err);
    }
  });

  // Keep the strip from starting a native drag.
  document.addEventListener('dragstart', (e) => e.preventDefault());
  window.addEventListener('resize', () => {
    S.winW = Math.max(MIN_W, Math.round((window.innerWidth || S.winW) * 1));
    if (S.style) applyStyle(S.style);
    render(true);
    scheduleFit(120);
  });
}

// ---------------------------------------------------------------- state

async function listenState() {
  await window.__TAURI__.event.listen('taskbar:state', (e) => {
    const p = e?.payload || {};
    if (p.style) {
      S.style = p.style;
      applyStyle(p.style);
    }
    S.lines = Array.isArray(p.lines) ? p.lines : [];
    S.synced = !!p.synced;
    S.playing = !!p.playing;
    S.durationMs = Number(p.durationMs) || 0;
    S.empty = p.empty || '';
    S.title = p.title || '';
    S.artist = p.artist || '';
    S.liked = !!p.liked;
    S.hasTrack = !!S.title;
    S.anchorPos = Number(p.positionMs) || 0;
    S.anchorAt = performance.now();
    document.body.classList.toggle('playing', S.playing);
    $('btnLike').classList.toggle('liked', S.liked);
    for (const id of ['btnToggle', 'btnLike']) {
      const b = $(id);
      if (b) b.disabled = !S.hasTrack;
    }
    const prev = $('ctrlView')?.querySelector('[data-act="prev"]');
    const next = $('ctrlView')?.querySelector('[data-act="next"]');
    if (prev) prev.disabled = !S.hasTrack;
    if (next) next.disabled = !S.hasTrack;
    render();
    scheduleTick();
  });
}

async function boot() {
  S.dragActive = false;
  S.winW = clampWidth(window.innerWidth || 200);
  bind();
  await refreshTheme();
  await listenState();
  emit('tb_lyrics:hello', {}).catch(() => {});
  setTimeout(() => {
    if (!S.style) emit('tb_lyrics:hello', {}).catch(() => {});
  }, 400);
  // Taskbar theme can flip while the app runs (Settings → Personalization).
  setInterval(refreshTheme, 20000);
}

boot().catch((e) => console.error('taskbar lyrics boot failed', e));
