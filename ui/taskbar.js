// Windows taskbar lyric strip renderer. Same state packet as the desktop lyrics overlay
// (`taskbar:state`), rendered as a single karaoke line inside the transparent taskbar window.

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
  empty: '琥珀音乐',
  lastSig: '',
  raf: 0,
};

function applyStyle(st) {
  const r = document.documentElement.style;
  const h = Math.max(24, window.innerHeight || 40);
  const size = Math.max(11, Math.min(22, Math.round(h * 0.48)));
  r.setProperty('--tb-size', `${size}px`);
  r.setProperty(
    '--tb-font',
    `"${String(st.font || 'Microsoft YaHei').replace(/"/g, '')}", "Microsoft YaHei", "PingFang SC", sans-serif`
  );
  r.setProperty('--tb-played', st.played || '#ffe45c');
  r.setProperty('--tb-unplayed', st.unplayed || '#5ab4ff');
  r.setProperty('--tb-opacity', String(Math.max(0.45, Math.min(1, Number(st.opacity) || 0.92))));
  r.setProperty('--tb-weight', st.bold ? '700' : '600');
  r.setProperty(
    '--tb-shadow',
    st.border
      ? '1px 0 0 #000, -1px 0 0 #000, 0 1px 0 #000, 0 -1px 0 #000, 0 2px 4px rgba(0,0,0,.8)'
      : '0 1px 2px rgba(0,0,0,.85)'
  );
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
  const base = $('base');
  const play = $('play');
  const playText = $('playText');
  if (v.empty) {
    base.textContent = v.cur.replace(/桌面歌词/g, '任务栏歌词');
    playText.textContent = '';
    play.style.width = '0%';
    return;
  }
  base.textContent = v.cur;
  playText.textContent = v.cur;
  play.style.width = `${fracPct}%`;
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
    S.anchorPos = Number(p.positionMs) || 0;
    S.anchorAt = performance.now();
    render();
    scheduleTick();
  });
}

window.addEventListener('resize', () => {
  if (S.style) applyStyle(S.style);
  render(true);
});
window.addEventListener('contextmenu', (e) => e.preventDefault());

async function boot() {
  await listenState();
  emit('tb_lyrics:hello', {}).catch(() => {});
  setTimeout(() => {
    if (!S.style) emit('tb_lyrics:hello', {}).catch(() => {});
  }, 400);
}

boot().catch((e) => console.error('taskbar lyrics boot failed', e));
