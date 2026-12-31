// Windows taskbar lyric strip (KuGou-style).
// The main window pushes lyric state through the `taskbar:state` event (same packet as the
// desktop lyrics overlay). This page renders one karaoke line + the Amber badge; hovering swaps
// the lyric for playback controls, right-click opens the native strip menu.

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const emit = (ev, payload) => window.__TAURI__.event.emit(ev, payload);
const $ = (id) => document.getElementById(id);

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
  lastWidth: 0,
  raf: 0,
  fitTimer: 0,
  themeLight: null,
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
      scheduleFit();
    }
    return;
  }
  line.classList.remove('is-plain');
  if (S.lastText !== v.cur) {
    line.textContent = v.cur;
    S.lastText = v.cur;
    scheduleFit();
  }
  line.style.setProperty('--p', String(fracPct));
}

function tick() {
  S.raf = 0;
  render();
  if (S.playing) S.raf = requestAnimationFrame(tick);
}

function scheduleTick() {
  if (!S.raf && S.playing) S.raf = requestAnimationFrame(tick);
}

// ---------------------------------------------------------------- window sizing (fits the lyric)

function scheduleFit(delay = 50) {
  clearTimeout(S.fitTimer);
  S.fitTimer = setTimeout(fitWidth, delay);
}

function fitWidth() {
  const line = $('line');
  if (!line) return;
  // scrollWidth returns the full text width even while the element is ellipsized.
  const contentW = line.scrollWidth || 0;
  // padding (12) + logo (17) + gap (6) + small slack
  const desired = Math.min(640, Math.max(200, Math.ceil(contentW + 40)));
  if (Math.abs(desired - S.lastWidth) < 4) return;
  S.lastWidth = desired;
  invoke('taskbar_lyrics_set_width', { width: desired }).catch(() => {});
}

// ---------------------------------------------------------------- interaction

function bind() {
  document.addEventListener('click', async (e) => {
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

  // Keep the strip from starting a drag.
  document.addEventListener('dragstart', (e) => e.preventDefault());
  window.addEventListener('resize', () => {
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
