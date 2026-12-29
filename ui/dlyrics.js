// Desktop lyrics overlay renderer (separate transparent window).
// The main window pushes { style, lines, synced, playing, positionMs, durationMs, empty }
// through the `dlyrics:state` event; this page interpolates playback time locally with rAF
// so the karaoke highlight sweeps smoothly between sync packets.

const call = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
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
  empty: '琥珀音乐 · 桌面歌词',
  loaded: false,
  lastSig: '',
  raf: 0,
};

function applyStyle(st) {
  const r = document.documentElement.style;
  const size = Math.max(16, Math.min(84, Number(st.size) || 36));
  r.setProperty('--ly-size', `${size}px`);
  r.setProperty('--ly-font', `"${String(st.font || 'Microsoft YaHei').replace(/"/g, '')}", "Microsoft YaHei", "PingFang SC", sans-serif`);
  r.setProperty('--ly-played', st.played || '#ffe45c');
  r.setProperty('--ly-unplayed', st.unplayed || '#5ab4ff');
  r.setProperty('--ly-opacity', String(Math.max(0.15, Math.min(1, Number(st.opacity) || 0.92))));
  r.setProperty('--ly-weight', st.bold ? '700' : '500');
  r.setProperty(
    '--ly-shadow',
    st.border
      ? '1px 0 0 #000, -1px 0 0 #000, 0 1px 0 #000, 0 -1px 0 #000, 1px 1px 0 #000, -1px -1px 0 #000, 1px -1px 0 #000, -1px 1px 0 #000, 0 2px 8px rgba(0,0,0,.65)'
      : '0 2px 10px rgba(0,0,0,.55)'
  );
  document.body.dataset.lines = String(Number(st.lines) === 1 ? 1 : 2);
  document.body.dataset.align = ['left', 'center', 'right'].includes(st.align) ? st.align : 'center';
  document.body.classList.toggle('locked', !!st.clickThrough);
}

function currentPos() {
  let pos = S.anchorPos + (S.playing ? performance.now() - S.anchorAt : 0);
  if (S.durationMs > 0 && pos > S.durationMs) pos = S.durationMs;
  return Math.max(0, pos);
}

function computeView() {
  const pos = currentPos();
  const lines = S.lines;
  if (S.empty || !lines.length) {
    return { empty: true, cur: S.empty || '琥珀音乐 · 桌面歌词', next: '', frac: 0 };
  }
  if (S.synced) {
    let idx = -1;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].t > 0 && lines[i].t <= pos + 60) idx = i;
      else break;
    }
    if (idx < 0) {
      return { empty: false, cur: lines[0].text, next: lines[1]?.text || '', frac: 0 };
    }
    const cur = lines[idx];
    const next = lines[idx + 1]?.text || '';
    const start = cur.t > 0 ? cur.t : 0;
    let end = lines[idx + 1]?.t || 0;
    if (!(end > start)) end = S.durationMs > start ? S.durationMs : start + 7000;
    const span = Math.max(450, end - start);
    const frac = Math.max(0, Math.min(1, (pos - start) / span));
    return { empty: false, cur: cur.text, next, frac };
  }
  // Unsynced lyrics: distribute lines over the track duration as a gentle slideshow.
  const n = lines.length;
  let idx = 0;
  if (S.durationMs > 0) idx = Math.min(n - 1, Math.floor((pos / S.durationMs) * n));
  return { empty: false, cur: lines[idx]?.text || '', next: lines[idx + 1]?.text || '', frac: 1 };
}

function render(force = false) {
  const v = computeView();
  const fracPct = Math.round(v.frac * 1000) / 10;
  const sig = `${v.empty}|${v.cur}|${v.next}|${fracPct}`;
  if (!force && sig === S.lastSig) return;
  S.lastSig = sig;

  const wrap = $('lyricWrap');
  const base = $('curBase');
  const play = $('curPlay');
  const playText = $('curPlayText');
  const next = $('curNext');
  document.body.classList.toggle('is-empty', !!v.empty);
  if (v.empty) {
    base.textContent = v.cur;
    playText.textContent = '';
    play.style.width = '0%';
    next.textContent = '';
    return;
  }
  base.textContent = v.cur;
  playText.textContent = v.cur;
  play.style.width = `${fracPct}%`;
  next.textContent = v.next;
  wrap.style.textAlign = '';
}

function tick() {
  S.raf = 0;
  render();
  if (S.playing) S.raf = requestAnimationFrame(tick);
}

function scheduleTick() {
  if (!S.raf && S.playing) S.raf = requestAnimationFrame(tick);
}

async function listenState() {
  await window.__TAURI__.event.listen('dlyrics:state', (e) => {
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
    S.anchorPos = Number(p.positionMs) || 0;
    S.anchorAt = performance.now();
    document.body.dataset.playing = S.playing ? '1' : '0';
    render();
    scheduleTick();
  });
}

function bindTools() {
  const stage = $('stage');
  stage.addEventListener('mousedown', (e) => {
    if (e.button !== 0) return;
    if (e.target.closest('button')) return;
    call('dlyrics_drag').catch(() => {});
  });
  $('btnLock').addEventListener('click', async () => {
    try {
      await call('dlyrics_set_click_through', { on: true });
      document.body.classList.add('locked');
      emit('dlyrics:lock', true).catch(() => {});
    } catch (e) {
      console.warn('lock failed', e);
    }
  });
  $('btnPrev').addEventListener('click', () => call('player_prev').catch(() => {}));
  $('btnNext').addEventListener('click', () => call('player_next').catch(() => {}));
  $('btnPlay').addEventListener('click', () => call('player_toggle').catch(() => {}));
  $('btnClose').addEventListener('click', () => call('dlyrics_hide').catch(() => {}));
  // Keep the overlay from showing the browser context menu.
  window.addEventListener('contextmenu', (e) => e.preventDefault());
}

async function boot() {
  bindTools();
  await listenState();
  S.loaded = true;
  emit('dlyrics:hello', {}).catch(() => {});
  // Safety heartbeat: ask the main window for a fresh state if nothing arrived yet.
  setTimeout(() => {
    if (!S.style) emit('dlyrics:hello', {}).catch(() => {});
  }, 400);
}

boot().catch((e) => console.error('dlyrics boot failed', e));
