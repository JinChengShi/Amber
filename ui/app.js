// Amber（琥珀）— frontend application (vanilla ES modules, no build step).

import { api } from './api.js';
import {
  icon,
  GEM_SVG,
  esc,
  fmtTime,
  fmtTotal,
  fmtBytes,
  fmtDate,
  fmtRelative,
  fmtSpec,
  shortOutput,
  paletteFor,
  coverHTML,
  avatarHTML,
  seekbarHTML,
  spinner,
  eqHTML,
  toast,
  openModal,
  closeModal,
  closeTopModal,
  hasOpenModal,
  confirmDialog,
  promptDialog,
} from './ui.js';

// ---------------------------------------------------------------------------- state

const S = {
  route: { view: 'albums', params: {} },
  stats: null,
  albums: [],
  artists: [],
  playlists: [],
  roots: [],
  settings: {},
  doctor: {},
  info: {},
  liked: new Set(),
  covers: new Map(),
  coversDir: '',
  coverBase: '',
  artistImgs: new Map(),
  artistPending: new Map(),
  artistQueue: [],
  artistActive: 0,
  artistPauseUntil: 0,
  artistBackoff: 10000,
  player: {
    status: 'stopped',
    current: null,
    index: 0,
    queueLen: 0,
    positionMs: 0,
    durationMs: 0,
    volume: 0.8,
    repeat: 'off',
    shuffle: false,
    output: null,
    error: null,
  },
  queue: { items: [], index: 0, order: [], shuffle: false },
  contexts: {},
  // 列表多选：ids 仅当前表格，anchor 为 Shift 连选的起点行号
  selection: { ctx: null, ids: new Set(), anchor: -1 },
  lyricsCache: new Map(),
  lyricsLoading: new Set(),
  activeLyricIndex: -1,
  dragPosMs: null,
  modeMenuOpen: false,
  scan: null,
  pro: false,
  lastVolume: 0.8,
  renderToken: 0,
  songs: { sort: 'title', desc: false, limit: 300, genre: null, filter: '', tracks: [] },
};

const SOURCE_LABELS = {
  embedded: '内嵌歌词',
  lrc: '本地 .lrc',
  krc: '本地 .krc',
  cache: '缓存',
  kugou: '酷狗 · 在线',
  netease: '网易云音乐 · 在线',
  qq: 'QQ 音乐 · 在线',
  lrclib: 'LRCLIB · 在线',
  manual: '手动导入',
  none: '无歌词',
};

const PLAY_MODES = [
  { id: 'order', label: '顺序播放', icon: 'order', desc: '按列表顺序播放，播完停止' },
  { id: 'repeat_all', label: '列表循环', icon: 'repeat', desc: '播完最后一首后回到第一首' },
  { id: 'repeat_one', label: '单曲循环', icon: 'repeat', desc: '不断重复当前这一首' },
  { id: 'shuffle', label: '随机播放', icon: 'shuffle', desc: '随机打乱顺序播放' },
];

function currentPlayMode(p) {
  if (p?.shuffle) return 'shuffle';
  if (p?.repeat === 'one') return 'repeat_one';
  if (p?.repeat === 'all') return 'repeat_all';
  return 'order';
}

let pollingBusy = false;
let queueOpen = false;
let queueRefreshBusy = false;

const $ = (id) => document.getElementById(id);

// ---------------------------------------------------------------------------- boot

async function init() {
  bindGlobalEvents();
  await refreshLibraryData();
  await initAssetBase();
  const [info, snap] = await Promise.all([api.info().catch(() => ({})), api.playerState().catch(() => null)]);
  S.info = info || {};
  if (snap) S.player = snap;
  S.lastVolume = S.player.volume > 0 ? S.player.volume : 0.8;
  applySettingsToBody();

  const initial = parseHash();
  history.replaceState(initial, '', `#/${initial.view}`);
  S.route = initial;

  await render();
  renderPlaybar();
  await registerBackendEvents();
  setInterval(() => refreshPlayer(), 500);
  maybeShowWelcome();
}

function parseHash() {
  const v = (location.hash || '').replace(/^#\/?/, '').trim();
  const allowed = ['listen', 'albums', 'artists', 'songs', 'genres', 'playlists', 'liked', 'recent', 'top', 'doctor', 'pro', 'settings'];
  return { view: allowed.includes(v) ? v : 'albums', params: {} };
}

function applySettingsToBody() {
  S.pro = S.settings.pro_mode === '1';
  document.body.classList.toggle('pro', S.pro);
  document.body.classList.toggle('reduce-motion', S.settings.reduce_motion === '1');
}

// ---------------------------------------------------------------------------- data loading

async function refreshLibraryData() {
  const [stats, albums, artists, playlists, roots, settings, likedTracks, doctor, artistImgs] = await Promise.all([
    api.stats(),
    api.albums(),
    api.artists(),
    api.playlists(),
    api.scanRoots(),
    api.settings(),
    api.liked(),
    api.doctor(),
    api.artistImages().catch(() => ({})),
  ]);
  S.stats = stats;
  S.albums = albums;
  S.artists = artists;
  S.playlists = playlists;
  S.roots = roots;
  S.settings = settings;
  S.doctor = doctor || {};
  S.liked = new Set(likedTracks.map((t) => t.id));
  S.artistImgs = new Map(Object.entries(artistImgs || {}));
}

// 封面与歌手照片都存放在应用数据目录的 covers 文件夹里。用 Tauri asset 协议直接读取磁盘
// 文件（并交给 WebView 缓存），不再通过 IPC 逐个传 base64——那样 6000+ 张封面会非常慢。
async function initAssetBase() {
  try {
    S.coversDir = await api.coversDir();
    const cvt = window.__TAURI__?.core?.convertFileSrc;
    S.coverBase = cvt ? cvt(S.coversDir) : '';
  } catch (e) {
    console.warn('initAssetBase', e);
    S.coverBase = '';
  }
}

function coverUrl(key) {
  if (!key || !S.coverBase || !/^[A-Za-z0-9]{1,64}$/.test(key)) return null;
  return `${S.coverBase}${key}.img`;
}

async function refreshLibraryLight() {
  try {
    const [stats, playlists, likedTracks, doctor] = await Promise.all([api.stats(), api.playlists(), api.liked(), api.doctor()]);
    S.stats = stats;
    S.playlists = playlists;
    S.liked = new Set(likedTracks.map((t) => t.id));
    S.doctor = doctor || {};
    renderSidebar();
  } catch (e) {
    console.warn('refreshLibraryLight', e);
  }
}

// ---------------------------------------------------------------------------- navigation

function nav(view, params = {}) {
  if (S.route.view === view && JSON.stringify(S.route.params) === JSON.stringify(params)) {
    return render();
  }
  const state = { view, params };
  history.pushState(state, '', `#/${view}`);
  S.route = state;
  closeQueuePanel();
  return render();
}

function onPopState(e) {
  const st = e.state;
  S.route = st && st.view ? st : parseHash();
  closeQueuePanel();
  render();
}

// ---------------------------------------------------------------------------- sidebar / topbar

function navActiveKey() {
  const v = S.route.view;
  if (v === 'album') return 'albums';
  if (v === 'artist') return 'artists';
  if (v === 'songs') return S.route.params.genre ? 'genres' : 'songs';
  if (v === 'playlist') return 'playlists';
  return v;
}

function outputBadgeHTML() {
  const out = S.player.output;
  if (!out) {
    return `<div class="out-badge bad" data-action="open-pro" title="没有可用的音频输出设备"><span class="dot"></span><span class="txt">未找到输出设备</span></div>`;
  }
  return `<div class="out-badge" data-action="open-pro" title="输出设备：${esc(out.device)} · ${esc(out.backend)}"><span class="dot"></span><span class="txt">输出 · ${esc(shortOutput(out))}</span></div>`;
}

function renderSidebar() {
  const s = S.stats || {};
  const active = navActiveKey();
  const doc = S.doctor || {};
  const issues = (doc.missing_cover || 0) + (doc.missing_lyrics || 0) + (doc.missing_metadata || 0) + (doc.missing_files || 0);

  const item = (view, ic, label, extra = '') =>
    `<button class="nav-item ${active === view ? 'active' : ''}" data-action="nav" data-nav="${view}">${icon(ic, 18)}<span class="label">${label}</span>${extra}</button>`;

  const plItems = S.playlists
    .slice(0, 10)
    .map(
      (p) =>
        `<button class="nav-item ${S.route.view === 'playlist' && S.route.params.id === p.id ? 'active' : ''}" data-action="open-playlist" data-id="${p.id}"><span class="label">${esc(p.name)}</span><span class="nav-count">${p.trackCount}</span></button>`
    )
    .join('');

  $('sidebar').innerHTML = `
    <div class="brand">
      <div class="brand-gem">${GEM_SVG}</div>
      <div>
        <div class="brand-name">琥珀</div>
        <div class="brand-sub">AMBER · 本地音乐</div>
      </div>
    </div>
    <nav class="nav" aria-label="主导航">
      ${item('listen', 'disc', '聆听')}
      <div class="nav-label">曲库</div>
      ${item('albums', 'grid', '专辑', `<span class="nav-count">${s.albumCount ?? ''}</span>`)}
      ${item('artists', 'user', '艺人', `<span class="nav-count">${s.artistCount ?? ''}</span>`)}
      ${item('songs', 'list', '歌曲', `<span class="nav-count">${s.trackCount ?? ''}</span>`)}
      ${item('genres', 'tag', '流派')}
      <div class="nav-label">歌单</div>
      ${item('recent', 'clock', '最近播放')}
      ${item('top', 'trending', '最常播放')}
      ${item('liked', 'heart', '已喜欢', S.liked.size ? `<span class="nav-count">${S.liked.size}</span>` : '')}
      ${item('playlists', 'queue', '我的歌单', S.playlists.length ? `<span class="nav-count">${S.playlists.length}</span>` : '')}
      ${plItems ? `<div class="nav-sub">${plItems}</div>` : ''}
      <div class="nav-label">工具</div>
      ${item('doctor', 'doctor', '曲库医生', `<span class="nav-badge ${issues === 0 ? 'zero' : ''}">${issues === 0 ? '健康' : issues}</span>`)}
      ${S.pro ? `<div class="nav-label">专业</div>${item('pro', 'wave', '输出与技术')}` : ''}
    </nav>
    <div class="sidebar-foot">
      ${outputBadgeHTML()}
      ${item('settings', 'settings', '设置')}
    </div>`;
}

function updateSidebarOutput() {
  const foot = document.querySelector('.sidebar-foot');
  const badge = foot?.querySelector('.out-badge');
  if (badge) badge.outerHTML = outputBadgeHTML();
}

function topbarMeta() {
  const s = S.stats || {};
  const v = S.route.view;
  switch (v) {
    case 'listen':
      return { title: '聆听', sub: '此刻的声音' };
    case 'albums':
      return { title: '曲库', sub: s.trackCount ? `${s.albumCount} 张专辑 · ${s.trackCount} 首歌 · ${fmtTotal(s.totalDurationMs)}` : '你的私人唱片馆' };
    case 'album':
      return { title: '专辑', sub: '曲库 / 专辑' };
    case 'artists':
      return { title: '艺人', sub: s.artistCount ? `${s.artistCount} 位艺人` : '' };
    case 'artist':
      return { title: '艺人', sub: '曲库 / 艺人' };
    case 'songs':
      return { title: '歌曲', sub: S.route.params.genre ? `流派 · ${S.route.params.genre}` : s.trackCount ? `${s.trackCount} 首` : '' };
    case 'genres':
      return { title: '流派', sub: '按风格浏览' };
    case 'playlists':
      return { title: '我的歌单', sub: S.playlists.length ? `${S.playlists.length} 个歌单` : '把喜欢的歌收进一个夜晚' };
    case 'playlist':
      return { title: '歌单', sub: '我的歌单' };
    case 'liked':
      return { title: '已喜欢', sub: `${S.liked.size} 首` };
    case 'recent':
      return { title: '最近播放', sub: '按最近播放时间排序' };
    case 'top':
      return { title: '最常播放', sub: '按播放次数排序' };
    case 'doctor':
      return { title: '曲库医生', sub: '只读体检 · 不会修改你的文件' };
    case 'pro':
      return { title: '输出与技术', sub: '专业模式 · 输入输出规格与曲目参数' };
    case 'settings':
      return { title: '设置', sub: '曲库、歌词与联网、外观、关于' };
    default:
      return { title: '琥珀', sub: '' };
  }
}

function renderTopbar() {
  const meta = topbarMeta();
  $('topbar').innerHTML = `
    <div class="topbar-title"><h1>${esc(meta.title)}</h1><span class="topbar-sub">${esc(meta.sub || '')}</span></div>
    <div class="topbar-actions">
      <button class="search-trigger" data-action="search" title="在歌曲列表中筛选 (Ctrl+F)">${icon('search', 16)}<span>搜索曲库</span><kbd>Ctrl F</kbd></button>
      <button class="icon-btn ${S.pro ? 'on' : ''}" data-action="toggle-pro" title="${S.pro ? '退出专业模式' : '进入专业模式'}">${icon('wave', 19)}</button>
    </div>`;
}

// ---------------------------------------------------------------------------- covers / ambient

// 封面懒加载：只给进入视口（含前后一屏余量）的元素挂载图片，避免一次渲染几千张封面。
let coverIO = null;
const coverTracked = new Set();

function applyCover(el, key) {
  if (!el || !el.isConnected || !key) return;
  const url = S.covers.get(key) || coverUrl(key);
  if (!url) return;
  S.covers.set(key, url);
  el.dataset.coverLoaded = '1';
  el.style.backgroundImage = `url("${url}")`;
  el.classList.add('has-img');
  el.classList.remove('ph');
  el.querySelectorAll('.cover-glyph, span').forEach((g) => g.remove());
}

function hydrateCovers(root = document) {
  if (!coverIO) {
    coverIO = new IntersectionObserver(
      (entries) => {
        for (const en of entries) {
          if (!en.isIntersecting) continue;
          const el = en.target;
          coverIO.unobserve(el);
          coverTracked.delete(el);
          if (el.dataset.coverKey) applyCover(el, el.dataset.coverKey);
        }
      },
      { rootMargin: '600px 0px' }
    );
  }
  // 清理已从 DOM 移除的旧元素，避免反复切页后观察列表越积越多。
  for (const el of coverTracked) {
    if (!el.isConnected) {
      coverIO.unobserve(el);
      coverTracked.delete(el);
    }
  }
  root.querySelectorAll('[data-cover-key]').forEach((el) => {
    if (el.dataset.coverLoaded === '1' || coverTracked.has(el)) return;
    coverTracked.add(el);
    coverIO.observe(el);
  });
}

// 歌手照片：本地有缓存直接显示；没有且开启了在线获取时，进入视口后按队列并发查找（最多 2 个），
// 找到后缓存到本机并写回数据库，下次打开无需联网。
const SKIP_ARTIST_NAMES = new Set([
  '未知艺人',
  '未知艺术家',
  '未知歌手',
  '未知',
  '群星',
  'Various Artists',
  'Various',
  'V.A.',
  'VA',
  'Unknown',
  'Unknown Artist',
]);

function artistImagesEnabled() {
  return S.settings.online_artist_images !== '0';
}

let artistIO = null;
const artistTracked = new Set();

function applyArtistImage(name, key) {
  if (!key) return;
  document.querySelectorAll('.avatar[data-artist-name]').forEach((el) => {
    if (el.dataset.artistName === name) applyCover(el, key);
  });
}

function requestArtistImage(name) {
  if (!name || S.artistImgs.has(name) || S.artistPending.has(name)) return;
  S.artistPending.set(name, true);
  S.artistQueue.push({ name, tries: 0 });
  pumpArtistQueue();
}

let artistPumpTimer = null;
const ARTIST_GAP_MS = 1200;
const ARTIST_BACKOFF_START_MS = 10000;
const ARTIST_BACKOFF_MAX_MS = 120000;

function scheduleArtistPump(ms) {
  if (artistPumpTimer) return;
  artistPumpTimer = setTimeout(() => {
    artistPumpTimer = null;
    pumpArtistQueue();
  }, ms);
}

// 串行 + 间隔请求：歌手搜索接口对高频请求会限流，并发一高就可能返回“操作频繁”。
// 被限流时不写入缓存并进入指数退避，恢复后自动继续。
function pumpArtistQueue() {
  if (S.artistActive >= 1 || !S.artistQueue.length) return;
  const wait = Math.max(0, (S.artistPauseUntil || 0) - Date.now());
  if (wait > 0) {
    scheduleArtistPump(wait);
    return;
  }
  const job = S.artistQueue.shift();
  S.artistActive = 1;
  api
    .artistImage(job.name, true, false)
    .then((res) => {
      if (res?.retryable) {
        job.tries = (job.tries || 0) + 1;
        if (job.tries <= 3) S.artistQueue.unshift(job);
        else S.artistPending.delete(job.name);
        const backoff = S.artistBackoff || ARTIST_BACKOFF_START_MS;
        S.artistPauseUntil = Date.now() + backoff;
        S.artistBackoff = Math.min(ARTIST_BACKOFF_MAX_MS, backoff * 2);
        return;
      }
      S.artistBackoff = ARTIST_BACKOFF_START_MS;
      const key = res?.key || null;
      S.artistImgs.set(job.name, key);
      S.artistPending.delete(job.name);
      if (key) {
        applyArtistImage(job.name, key);
      } else {
        document.querySelectorAll('.avatar[data-artist-name]').forEach((el) => {
          if (el.dataset.artistName === job.name) el.dataset.artistDone = '1';
        });
      }
    })
    .catch(() => {
      // 网络 / IPC 失败不写入负缓存，下次进入页面还可以重试。
      S.artistPending.delete(job.name);
    })
    .finally(() => {
      S.artistActive = 0;
      if (S.artistQueue.length) scheduleArtistPump(ARTIST_GAP_MS);
    });
}

function hydrateArtistAvatars(root = document) {
  if (!artistIO) {
    artistIO = new IntersectionObserver(
      (entries) => {
        for (const en of entries) {
          if (!en.isIntersecting) continue;
          const el = en.target;
          artistIO.unobserve(el);
          artistTracked.delete(el);
          const name = el.dataset.artistName;
          if (name) requestArtistImage(name);
        }
      },
      { rootMargin: '200px 0px' }
    );
  }
  for (const el of artistTracked) {
    if (!el.isConnected) {
      artistIO.unobserve(el);
      artistTracked.delete(el);
    }
  }
  // 已缓存的照片直接挂上（含模板里已带 data-cover-key 的）；其余进入视口后再按队列查找。
  root.querySelectorAll('.avatar[data-artist-name]').forEach((el) => {
    if (el.dataset.coverLoaded === '1' || el.dataset.artistDone === '1' || artistTracked.has(el)) return;
    const name = el.dataset.artistName;
    if (!name) return;
    if (el.dataset.coverKey) {
      applyCover(el, el.dataset.coverKey);
      return;
    }
    if (S.artistImgs.has(name)) {
      const key = S.artistImgs.get(name);
      if (key) applyCover(el, key);
      else el.dataset.artistDone = '1';
      return;
    }
    if (!artistImagesEnabled() || SKIP_ARTIST_NAMES.has(name.trim())) {
      el.dataset.artistDone = '1';
      return;
    }
    artistTracked.add(el);
    artistIO.observe(el);
  });
}

function setAmbient(rgb) {
  $('view')?.style.setProperty('--ambient', rgb.join(', '));
}

function applyAmbient() {
  const root = $('view');
  const t = S.player.current;
  if (!root) return;
  if (!t) {
    root.style.removeProperty('--ambient');
    return;
  }
  const pal = paletteFor(t.album || t.title);
  setAmbient(pal[2]);
  const key = t.coverKey;
  if (!key) return;
  const url = S.covers.get(key);
  if (url) {
    sampleColor(url).then((rgb) => {
      if (rgb && S.player.current?.id === t.id && document.querySelector('.listen')) setAmbient(rgb);
    });
  } else {
    // Cover may finish loading a moment later; retry once.
    setTimeout(() => {
      const u = S.covers.get(key);
      if (!u || S.player.current?.id !== t.id) return;
      sampleColor(u).then((rgb) => {
        if (rgb && S.player.current?.id === t.id && document.querySelector('.listen')) setAmbient(rgb);
      });
    }, 450);
  }
}

function sampleColor(url) {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const c = document.createElement('canvas');
        c.width = 12;
        c.height = 12;
        const ctx = c.getContext('2d');
        ctx.drawImage(img, 0, 0, 12, 12);
        const d = ctx.getImageData(0, 0, 12, 12).data;
        let r = 0,
          g = 0,
          b = 0,
          n = 0;
        for (let i = 0; i < d.length; i += 4) {
          if (d[i + 3] < 40) continue;
          r += d[i];
          g += d[i + 1];
          b += d[i + 2];
          n++;
        }
        if (!n) return resolve(null);
        r /= n;
        g /= n;
        b /= n;
        const mx = Math.max(r, g, b, 1);
        const lift = Math.min(1.7, Math.max(1, 170 / mx));
        resolve([Math.min(255, Math.round(r * lift)), Math.min(255, Math.round(g * lift)), Math.min(255, Math.round(b * lift))]);
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    // asset 协议会回传 Access-Control-Allow-Origin，带上 crossOrigin 后 canvas 仍可读取像素取色。
    img.crossOrigin = 'anonymous';
    img.src = url;
  });
}

// ---------------------------------------------------------------------------- shared HTML bits

function emptyState({ ic = 'gem', title, text, actions = '', small = false }) {
  const iconHTML = ic === 'gem' ? `<span style="width:48px;height:48px;display:block">${GEM_SVG}</span>` : icon(ic, 34);
  return `<div class="empty ${small ? 'small' : ''}"><div class="empty-icon">${iconHTML}</div><h2>${esc(title)}</h2><p>${text}</p>${actions ? `<div class="empty-actions">${actions}</div>` : ''}</div>`;
}

function errorHTML(e) {
  return emptyState({
    ic: 'info',
    title: '出了点小问题',
    text: esc(e?.message || String(e)),
    actions: `<button class="btn soft" data-action="reload">${icon('refresh', 16)} 重试</button>`,
  });
}

function emptyLibraryHTML() {
  return emptyState({
    title: '把音乐，留成琥珀',
    text: '还没有曲库。选择一个存放音乐的文件夹，Amber 会在后台读完标签、封面与时长——只读取，不会改动你的文件。',
    actions: `<button class="btn primary lg" data-action="add-folder">${icon('folder', 18)} 选择音乐文件夹</button><button class="btn ghost lg" data-action="open-welcome">看看 Amber 能做什么</button>`,
  });
}

function addCtx(key, tracks) {
  S.contexts[key] = tracks.map((t) => t.id);
  return key;
}

function listFilterBoxHTML({ id = '', placeholder = '筛选当前列表：歌名、艺人或专辑', value = '' } = {}) {
  return `<div class="filter-box">
    <span class="filter-ic">${icon('search', 15)}</span>
    <input${id ? ` id="${id}"` : ''} class="filter-input${id ? '' : ' list-filter-input'}" type="text" placeholder="${esc(placeholder)}" value="${esc(value)}" autocomplete="off" spellcheck="false" aria-label="${esc(placeholder)}" />
    <button type="button" class="filter-clear" data-action="${id ? 'songs-filter-clear' : 'list-filter-clear'}" title="清除筛选"${value ? '' : ' hidden'}>${icon('x', 14)}</button>
  </div>`;
}

function trackTableHTML(tracks, opts = {}) {
  const { ctx, showAlbum = true, startIndex = 0, playlistId = null, reorderable = false, filterable = true } = opts;
  if (!tracks.length) return '';
  const rows = tracks
    .map((t, i) => {
      const idx = startIndex + i;
      const liked = S.liked.has(t.id);
      const cover = opts.showCover ? coverHTML(t.coverKey, t.album || t.title, 'xs') : '';
      return `<tr data-ctx="${esc(ctx)}" data-index="${idx}" data-track-id="${t.id}"${playlistId != null ? ` data-pl="${playlistId}"` : ''} class="${t.missing ? 'missing-row' : ''}" aria-selected="false">
        <td class="col-idx"><span class="t-idx-num">${idx + 1}</span><span class="t-idx-eq">${eqHTML()}</span></td>
        <td class="col-title"><div class="t-title-cell">${cover}<div class="t-texts"><div class="t-title">${esc(t.title)}</div><div class="t-sub">${esc(t.artist)}</div></div></div></td>
        ${showAlbum ? `<td class="col-album">${esc(t.album)}</td>` : ''}
        <td class="col-dur num">${fmtTime(t.durationMs)}</td>
        <td class="col-act">
          ${reorderable ? `<button class="t-act-btn ${idx === 0 ? 'tact-open' : ''}" data-action="pl-move-up" data-playlist="${playlistId}" data-index="${idx}" title="上移">${icon('up', 14)}</button><button class="t-act-btn ${idx === tracks.length - 1 ? 'tact-open' : ''}" data-action="pl-move-down" data-playlist="${playlistId}" data-index="${idx}" title="下移">${icon('down', 14)}</button>` : ''}
          <button class="t-act-btn ${liked ? 'liked' : ''}" data-action="like" data-id="${t.id}" title="${liked ? '取消喜欢' : '喜欢'}">${icon(liked ? 'heartFilled' : 'heart', 16)}</button>
          <button class="t-act-btn" data-action="add-pl" data-id="${t.id}" title="添加到歌单">${icon('plus', 16)}</button>
          ${playlistId != null ? `<button class="t-act-btn" data-action="remove-from-playlist" data-playlist="${playlistId}" data-id="${t.id}" title="从歌单移除">${icon('x', 15)}</button>` : ''}
        </td>
      </tr>`;
    })
    .join('');
  const filterRow = filterable
    ? `<div class="list-filter-row">${listFilterBoxHTML()} <span class="lf-count">共 ${tracks.length} 首</span></div>`
    : '';
  const filterEmpty = filterable
    ? `<div class="list-filter-empty" hidden>${icon('search', 26)}<div class="lfe-title">没有匹配“<span data-filter-q></span>”的歌曲</div><div class="lfe-sub">试试更短的歌名、艺人或专辑片段。</div><button class="btn soft sm" data-action="list-filter-clear">${icon('x', 14)} 清除筛选</button></div>`
    : '';
  return `<div class="track-list">
    ${filterRow}
    <table class="track-table ${showAlbum ? '' : 'compact'}">
    <thead><tr><th class="col-idx"><button type="button" class="sel-all" data-action="sel-all" title="全选 / 取消全选" aria-label="全选或取消全选" aria-pressed="false"><span class="sel-all-ic">${icon('check', 11)}</span></button></th><th>标题</th>${showAlbum ? '<th class="col-album">专辑</th>' : ''}<th class="col-dur num">时长</th><th class="col-act"></th></tr></thead>
    <tbody>${rows}</tbody>
  </table>
    ${filterEmpty}
  </div>`;
}

// ---------------------------------------------------------------------------- views

function viewAlbums() {
  if (!S.stats?.trackCount) return emptyLibraryHTML();
  if (!S.albums.length) return emptyLibraryHTML();
  return `<div class="album-grid">${S.albums
    .map(
      (a) => `<button class="album-card" data-action="open-album" data-album="${esc(a.album)}" data-artist="${esc(a.albumArtist)}">
        ${coverHTML(a.coverKey, a.album, '')}
        <div class="album-title">${esc(a.album)}</div>
        <div class="album-sub">${esc(a.albumArtist)}${a.year ? ` · ${a.year}` : ''}</div>
      </button>`
    )
    .join('')}</div>`;
}

async function viewAlbum(params) {
  const album = params.album || '';
  const tracks = await api.albumTracks(album, params.artist);
  if (!tracks.length) {
    return `${backLink('返回专辑')}${emptyState({ ic: 'disc', title: '这张专辑不在曲库里了', text: '文件可能被移动或移除了，重新扫描曲库后再看看。', actions: `<button class="btn primary" data-action="scan">${icon('refresh', 16)} 重新扫描曲库</button>` })}`;
  }
  const ctxKey = `album:${album}|${params.artist || ''}`;
  addCtx(ctxKey, tracks);
  const first = tracks[0];
  const albumArtist = first.albumArtist || first.artist;
  const year = Math.max(...tracks.map((t) => t.year || 0));
  const total = tracks.reduce((s, t) => s + (t.durationMs || 0), 0);
  const cover = tracks.find((t) => t.coverKey)?.coverKey || null;
  return `${backLink('返回专辑')}
    <section class="album-hero">
      <div class="cover-wrap">${coverHTML(cover, album, '')}</div>
      <div class="album-hero-info" style="min-width:0">
        <div class="eyebrow">专辑${year ? ` · ${year}` : ''}</div>
        <h1 class="display">${esc(album)}</h1>
        <div class="hero-meta"><span>${esc(albumArtist)}</span><span class="sep">·</span><span>${tracks.length} 首</span><span class="sep">·</span><span>${fmtTotal(total)}</span></div>
        <div class="hero-actions">
          <button class="btn primary" data-action="play-ctx" data-ctx="${esc(ctxKey)}">${icon('play', 17)} 播放全部</button>
          <button class="btn soft" data-action="add-pl-many" data-ids="${tracks.map((t) => t.id).join(',')}">${icon('plus', 16)} 添加到歌单</button>
        </div>
      </div>
    </section>
    ${trackTableHTML(tracks, { ctx: ctxKey, showAlbum: false })}`;
}

function viewArtists() {
  if (!S.artists.length) {
    return emptyState({ ic: 'user', title: '还没有艺人', text: '添加音乐文件夹并扫描后，歌手会按专辑与曲目自动归类。', actions: `<button class="btn primary" data-action="add-folder">${icon('folder', 18)} 选择音乐文件夹</button>` });
  }
  return `<div class="artist-grid">${S.artists
    .map(
      (a) => `<button class="artist-card" data-action="open-artist" data-name="${esc(a.name)}">
        ${avatarHTML(a.name, S.artistImgs.get(a.name) || null)}
        <div class="name">${esc(a.name)}</div>
        <div class="sub">${a.albumCount} 张专辑 · ${a.trackCount} 首</div>
      </button>`
    )
    .join('')}</div>`;
}

async function viewArtist(params) {
  const name = params.name || '';
  const tracks = await api.artistTracks(name, 'album');
  if (!tracks.length) {
    return `${backLink('返回艺人')}${emptyState({ ic: 'user', title: '没有找到这位艺人的歌', text: '曲库可能已更新，返回艺人列表重新选择。', actions: `<button class="btn soft" data-action="back">返回</button>` })}`;
  }
  const ctxKey = `artist:${name}`;
  addCtx(ctxKey, tracks);
  const summary = S.artists.find((a) => a.name === name);
  const total = tracks.reduce((s, t) => s + (t.durationMs || 0), 0);
  return `${backLink('返回艺人')}
    <section class="artist-hero">
      ${avatarHTML(name, S.artistImgs.get(name) || null)}
      <div style="min-width:0">
        <div class="eyebrow">艺人</div>
        <h1 class="display">${esc(name)}</h1>
        <div class="hero-meta"><span>${summary?.albumCount ?? '—'} 张专辑</span><span class="sep">·</span><span>${tracks.length} 首</span><span class="sep">·</span><span>${fmtTotal(total)}</span></div>
        <div class="hero-actions">
          <button class="btn primary" data-action="play-ctx" data-ctx="${esc(ctxKey)}">${icon('play', 17)} 播放全部</button>
          <button class="btn soft" data-action="add-pl-many" data-ids="${tracks.map((t) => t.id).join(',')}">${icon('plus', 16)} 添加到歌单</button>
        </div>
      </div>
    </section>
    ${trackTableHTML(tracks, { ctx: ctxKey, showAlbum: true })}`;
}

function songsEmptyFilterHTML(filter) {
  return `<div class="list-filter-empty">${icon('search', 26)}<div class="lfe-title">没有匹配“${esc(filter)}”的歌曲</div><div class="lfe-sub">试试更短的关键词，或检查歌名 / 艺人 / 专辑中的写法。</div><button class="btn soft sm" data-action="songs-filter-clear">${icon('x', 14)} 清除筛选</button></div>`;
}

function songsBodyHTML(tracks, ctxKey, filter) {
  if (!tracks.length) return songsEmptyFilterHTML(filter);
  const shown = tracks.slice(0, S.songs.limit);
  return `${trackTableHTML(shown, { ctx: ctxKey, showAlbum: true, filterable: false })}${
    tracks.length > shown.length ? `<div class="load-more"><button class="btn soft" data-action="show-more-songs">加载更多（还有 ${tracks.length - shown.length} 首）</button></div>` : ''
  }`;
}

function songsMetaText(tracks, filter) {
  if (!tracks.length) return '0 首';
  const total = tracks.reduce((s, t) => s + (t.durationMs || 0), 0);
  return filter ? `筛选出 ${tracks.length} 首 · ${fmtTotal(total)}` : `${tracks.length} 首 · ${fmtTotal(total)}`;
}

async function viewSongs(params) {
  const genre = params.genre || null;
  if (genre !== S.songs.genre) {
    S.songs.genre = genre;
    S.songs.limit = 300;
    S.songs.filter = '';
  }
  const filter = S.songs.filter.trim();
  const q = { genre: genre || undefined, sort: S.songs.sort, descending: S.songs.desc, limit: 5000 };
  if (filter) q.search = filter;
  const tracks = await api.tracks(q);
  S.songs.tracks = tracks;
  const ctxKey = genre ? `songs:genre:${genre}` : 'songs:all';
  addCtx(ctxKey, tracks);
  if (!tracks.length && !filter) {
    if (genre) {
      return `${backLink('返回流派')}${emptyState({ ic: 'tag', title: `“${genre}”下暂时没有歌曲`, text: '检查一下标签里的流派信息，或换个流派看看。', actions: `<button class="btn soft" data-action="nav" data-nav="genres">全部流派</button>` })}`;
    }
    return emptyLibraryHTML();
  }
  const sortOptions = [
    ['title', '按标题'],
    ['artist', '按艺人'],
    ['album', '按专辑'],
    ['added', '按加入时间'],
    ['duration', '按时长'],
    ['plays', '按播放次数'],
    ['path', '按文件路径'],
  ];
  return `<div class="toolbar">
      <div class="toolbar-left">
        <button class="btn primary sm" data-action="play-ctx" data-ctx="${esc(ctxKey)}"${tracks.length ? '' : ' hidden'}>${icon('play', 15)} 播放全部</button>
        <button class="btn soft sm" data-action="add-pl-many" data-ids="${tracks.map((t) => t.id).join(',')}"${tracks.length ? '' : ' hidden'}>${icon('plus', 15)} 添加到歌单</button>
        ${genre ? `<span class="chip amber">${icon('tag', 12)} ${esc(genre)} <button class="text-btn" data-action="open-genres" style="color:inherit;text-decoration:none;margin-left:2px" title="清除流派筛选">×</button></span>` : ''}
      </div>
      <div class="toolbar-right">
        ${listFilterBoxHTML({ id: 'songsFilterInput', placeholder: '筛选歌曲、艺人或专辑', value: S.songs.filter })}
        <span id="songsCount" class="list-count">${songsMetaText(tracks, filter)}</span>
        <select class="select sort-select" aria-label="排序方式">
          ${sortOptions.map(([v, l]) => `<option value="${v}" ${S.songs.sort === v ? 'selected' : ''}>${l}</option>`).join('')}
        </select>
        <button class="icon-btn" data-action="toggle-sort-dir" title="${S.songs.desc ? '当前降序，点击切换升序' : '当前升序，点击切换降序'}">${icon(S.songs.desc ? 'down' : 'up', 16)}</button>
      </div>
    </div>
    <div id="songsListBody">${songsBodyHTML(tracks, ctxKey, filter)}</div>`;
}

async function viewGenres() {
  const genres = await api.genres();
  if (!genres.length) return emptyLibraryHTML();
  return `<div class="genre-grid">${genres
    .map(([name, count]) => `<button class="genre-card" data-action="open-genre" data-genre="${esc(name)}"><span>${esc(name)}</span><span class="n">${count} 首</span></button>`)
    .join('')}</div>`;
}

function viewPlaylists() {
  if (!S.playlists.length) {
    return `${emptyState({ ic: 'queue', title: '还没有自己的歌单', text: '把不同心情的歌收进不同的歌单——它们只是索引，不会复制或移动你的音频文件。也可以导入之前导出的 M3U8 / JSON / CSV 歌单列表。', actions: `<button class="btn primary lg" data-action="new-playlist">${icon('plus', 18)} 新建歌单</button><button class="btn soft lg" data-action="import-playlist">${icon('import', 18)} 导入歌单</button><button class="btn ghost lg" data-action="nav" data-nav="albums">去曲库逛逛</button>` })}`;
  }
  return `<div class="toolbar"><div class="toolbar-left">
      <button class="btn primary sm" data-action="new-playlist">${icon('plus', 15)} 新建歌单</button>
      <button class="btn soft sm" data-action="import-playlist">${icon('import', 15)} 导入歌单</button>
    </div><div class="toolbar-right" style="color:var(--text3);font-size:12px">${S.playlists.length} 个歌单 · 支持拖入 M3U8 / M3U / JSON / CSV 文件</div></div>
    <div class="pl-grid">${S.playlists
      .map(
        (p) => `<button class="pl-card" data-action="open-playlist" data-id="${p.id}">
          ${coverHTML(p.coverKey, p.name, '')}
          <div class="pl-name">${esc(p.name)}</div>
          <div class="pl-sub">${p.trackCount} 首 · ${fmtTotal(p.durationMs)}${p.pendingCount ? ` · <span class="pend-count">${p.pendingCount} 待定位</span>` : ''}</div>
        </button>`
      )
      .join('')}</div>`;
}

function pendingBoxHTML(pending, playlistId) {
  const rows = pending
    .map(
      (p) => `<div class="pend-row">
        <span class="pend-ic">${icon('disc', 15)}</span>
        <div class="pend-main">
          <div class="pend-name">${esc(p.title || '（未知曲目）')}</div>
          <div class="pend-sub">${esc([p.artist, p.album].filter(Boolean).join(' · ') || '未知艺人')}${p.relPath ? ` · ${esc(p.relPath)}` : p.absPath ? ` · ${esc(p.absPath)}` : ''}</div>
        </div>
        <button class="icon-btn sm" data-action="pending-remove" data-id="${p.id}" title="移除此占位">${icon('x', 15)}</button>
      </div>`
    )
    .join('');
  return `<div class="pending-box">
    <div class="pending-head">
      <div class="pending-title">${icon('info', 16)}<div><b>${pending.length} 首待定位</b><span>导入列表时没有在曲库中找到这些曲目，已保留占位与元数据。</span></div></div>
      <button class="btn soft sm" data-action="relink-open" data-id="${playlistId}">${icon('folder', 15)} 重新定位文件夹…</button>
    </div>
    <div class="pending-list">${rows}</div>
  </div>`;
}

async function viewPlaylist(params) {
  const id = Number(params.id);
  const detail = await api.playlistDetail(id);
  if (!detail) {
    return `${backLink('返回歌单')}${emptyState({ ic: 'queue', title: '这个歌单不在了', text: '它可能已被删除。', actions: `<button class="btn soft" data-action="nav" data-nav="playlists">返回我的歌单</button>` })}`;
  }
  const p = detail.playlist;
  const tracks = detail.tracks;
  const pending = detail.pending || [];
  const ctxKey = `playlist:${id}`;
  addCtx(ctxKey, tracks);
  const head = `${backLink('返回歌单')}
    <section class="album-hero">
      <div class="cover-wrap">${coverHTML(p.coverKey, p.name, '')}</div>
      <div style="min-width:0">
        <div class="eyebrow">歌单</div>
        <h1 class="display">${esc(p.name)}</h1>
        <div class="hero-meta"><span>${p.trackCount} 首${pending.length ? ` + ${pending.length} 待定位` : ''}</span><span class="sep">·</span><span>${fmtTotal(p.durationMs)}</span><span class="sep">·</span><span>更新于 ${esc(fmtDate(p.updatedAt))}</span></div>
        <div class="hero-actions">
          ${tracks.length ? `<button class="btn primary" data-action="play-ctx" data-ctx="${esc(ctxKey)}">${icon('play', 17)} 播放全部</button>` : ''}
          <button class="btn soft" data-action="export-playlist" data-id="${p.id}" data-name="${esc(p.name)}" title="导出歌单列表 (Ctrl+E)">${icon('export', 16)} 导出歌单</button>
          <button class="btn soft" data-action="rename-playlist" data-id="${p.id}" data-name="${esc(p.name)}">${icon('edit', 16)} 重命名</button>
          <button class="btn danger" data-action="delete-playlist" data-id="${p.id}" data-name="${esc(p.name)}">${icon('trash', 16)} 删除歌单</button>
        </div>
      </div>
    </section>`;
  const pbox = pending.length ? pendingBoxHTML(pending, id) : '';
  if (!tracks.length) {
    if (pending.length) {
      return `${head}${pbox}<div class="pending-foot-hint">这些曲目还没有在曲库中找到音频文件。把包含它们的文件夹加入曲库后，点击上面的“重新定位文件夹…”即可批量找回。</div>`;
    }
    return `${head}${emptyState({ small: true, ic: 'queue', title: '这个歌单还是空的', text: '在曲库里点歌曲右侧的 ＋，就能把它加进来。歌单只是索引，不会动你的文件。', actions: `<button class="btn primary" data-action="nav" data-nav="albums">去曲库挑歌</button>` })}`;
  }
  return `${head}${pbox}${trackTableHTML(tracks, { ctx: ctxKey, showAlbum: true, playlistId: id, reorderable: true })}`;
}

async function viewAutoList(kind) {
  let tracks = [];
  let cfg;
  if (kind === 'liked') {
    tracks = await api.liked();
    cfg = { eyebrow: '歌单 · 自动', title: '已喜欢', seed: '喜欢', emptyTitle: '还没有喜欢的歌', emptyText: '在播放条或歌曲列表点一下心形，喜欢的歌会自动收进这里。', emptyIcon: 'heart', emptyActions: `<button class="btn primary" data-action="nav" data-nav="albums">去曲库逛逛</button>` };
  } else if (kind === 'recent') {
    tracks = await api.recent(80);
    cfg = { eyebrow: '歌单 · 自动', title: '最近播放', seed: '最近', emptyTitle: '还没有播放记录', emptyText: '播放过的歌会按时间出现在这里，一切记录只保存在这台电脑上。', emptyIcon: 'clock', emptyActions: `<button class="btn primary" data-action="nav" data-nav="albums">去曲库挑一首</button>` };
  } else {
    tracks = await api.top(80);
    cfg = { eyebrow: '歌单 · 自动', title: '最常播放', seed: '最常', emptyTitle: '还没有播放统计', emptyText: '多听几遍，你最常播放的歌会在这里排好队。', emptyIcon: 'trending', emptyActions: `<button class="btn primary" data-action="nav" data-nav="albums">去曲库挑一首</button>` };
  }
  const ctxKey = kind;
  addCtx(ctxKey, tracks);
  const total = tracks.reduce((s, t) => s + (t.durationMs || 0), 0);
  const cover = tracks.find((t) => t.coverKey)?.coverKey || null;
  const head = `<div class="album-hero" style="align-items:center;padding-bottom:20px">
      <div style="width:150px;flex:none">${coverHTML(cover, cfg.seed, '')}</div>
      <div style="min-width:0">
        <div class="eyebrow">${cfg.eyebrow}</div>
        <h1 class="display" style="font-size:36px">${cfg.title}</h1>
        <div class="hero-meta"><span>${tracks.length} 首</span>${tracks.length ? `<span class="sep">·</span><span>${fmtTotal(total)}</span>` : ''}</div>
        ${tracks.length ? `<div class="hero-actions"><button class="btn primary" data-action="play-ctx" data-ctx="${esc(ctxKey)}">${icon('play', 17)} 播放全部</button></div>` : ''}
      </div>
    </div>`;
  if (!tracks.length) {
    return `${head}${emptyState({ small: true, ic: cfg.emptyIcon, title: cfg.emptyTitle, text: cfg.emptyText, actions: cfg.emptyActions })}`;
  }
  return `${head}${trackTableHTML(tracks, { ctx: ctxKey, showAlbum: kind !== 'liked' })}`;
}

async function viewDoctor() {
  const [doc, stats] = await Promise.all([api.doctor(), api.stats()]);
  S.doctor = doc || {};
  S.stats = stats;
  renderSidebar();
  const totalIssues = (doc.missing_cover || 0) + (doc.missing_lyrics || 0) + (doc.missing_metadata || 0) + (doc.missing_files || 0);
  const card = (num, label, hint, goodWhenZero = true) => {
    const cls = num === 0 ? (goodWhenZero ? 'good' : '') : 'warn';
    return `<div class="stat-card"><div class="num ${cls}">${num}</div><div class="label">${label}</div><div class="hint">${hint}</div></div>`;
  };
  return `<div class="note" style="margin-top:0">${icon('info', 17)}<div>体检是<b>只读</b>的：只统计问题，不会修改任何文件。自动修复、写回与回滚将在下一个里程碑开放（写回会先预览、走事务日志并支持回滚）。</div></div>
    <div class="stat-grid">
      ${card(doc.missing_cover || 0, '缺封面', '内嵌封面或同目录 cover.jpg / folder.jpg 都没有的曲目。')}
      ${card(doc.missing_lyrics || 0, '无歌词', '内嵌、同目录 .lrc / .krc 都未命中的曲目；可在播放页手动查找或导入。')}
      ${card(doc.missing_metadata || 0, '标签不全', '标题、艺人或专辑仍为“未知”的曲目，可在专业模式中补全。')}
      ${card(doc.missing_files || 0, '索引中缺失的文件', '上次扫描后找不到源文件的曲目；索引会保留它们，文件回来后自动恢复。', false)}
    </div>
    <div class="stat-grid">
      <div class="stat-card"><div class="num">${stats.trackCount}</div><div class="label">曲库曲目</div><div class="hint">${stats.withCover} 首已有封面 · ${stats.losslessCount} 首无损</div></div>
      <div class="stat-card"><div class="num">${fmtBytes(stats.totalSize)}</div><div class="label">曲库体积</div><div class="hint">${stats.trackCount} 首 · ${fmtTotal(stats.totalDurationMs)}</div></div>
      <div class="stat-card"><div class="num ${totalIssues === 0 ? 'good' : ''}">${totalIssues === 0 ? '健康' : totalIssues}</div><div class="label">待处理项</div><div class="hint">${totalIssues === 0 ? '这份曲库目前没有体检发现的问题。' : '汇总以上各项；修复功能上线后可一键预览处理。'}</div></div>
    </div>
    <div class="note">${icon('sparkle', 17)}<div><b>下一站：曲库医生会自动做什么？</b> 从 MusicBrainz / Cover Art Archive / iTunes 等公开来源多源刮削封面与标签，并把歌词候选列出来让你确认；所有写回都先预览、可回滚，永不删除音频文件。</div></div>
    <div class="hero-actions" style="margin-top:20px">
      <button class="btn primary" data-action="refresh-doctor">${icon('refresh', 16)} 重新体检</button>
      <button class="btn soft" data-action="scan">${icon('folder', 16)} 重新扫描曲库</button>
    </div>`;
}

function viewPro() {
  const p = S.player;
  const t = p.current;
  const out = p.output;
  const outHTML = out
    ? `<div class="kv">
        <div class="k">输出后端</div><div class="v">${esc(out.backend)}</div>
        <div class="k">输出设备</div><div class="v">${esc(out.device)}</div>
        <div class="k">混音采样率</div><div class="v">${out.sampleRate} Hz</div>
        <div class="k">通道数</div><div class="v">${out.channels}</div>
        <div class="k">采样格式</div><div class="v">${esc(out.sampleFormat)}</div>
        <div class="k">输出模式</div><div class="v">${esc(out.mode === 'exclusive' ? '独占（bit-perfect）' : '共享（经系统混音）')}</div>
      </div>`
    : `<div class="note">${icon('info', 17)}<div>${esc(p.error || '当前没有可用的音频输出设备。连接扬声器或耳机后重试。')}</div></div>`;
  const techHTML =
    t && t.format
      ? `<div class="kv">
          <div class="k">曲目</div><div class="v">${esc(t.title)} — ${esc(t.artist)}</div>
          <div class="k">容器 / 编码</div><div class="v">${esc((t.format || '').toUpperCase())}</div>
          <div class="k">采样率</div><div class="v">${t.sampleRate || '—'} Hz</div>
          <div class="k">位深</div><div class="v">${t.bitDepth || '—'} bit</div>
          <div class="k">比特率</div><div class="v">${t.bitrate ? `${t.bitrate} kbps` : '—'}</div>
          <div class="k">声道</div><div class="v">${t.channels || '—'}</div>
          <div class="k">时长</div><div class="v">${fmtTime(t.durationMs)}</div>
          <div class="k">文件</div><div class="v mono">${esc(t.path)}</div>
        </div>`
      : `<p class="card-desc" style="margin-top:10px">没有在播放的曲目。播放一首歌后，这里会显示它的容器、采样率、位深、比特率和文件路径。</p>`;
  const roadmap = [
    ['本地曲库与索引', '增量扫描、SQLite 索引、搜索、歌单与收藏', true, '已完成'],
    ['共享输出', 'WASAPI / CoreAudio 默认设备，经音频引擎重采样', true, '已完成'],
    ['多源歌词', '本地 .lrc / .krc + QQ 音乐 / 酷狗 / 网易云 / LRCLIB 在线查找', true, '已完成'],
    ['独占输出', 'WASAPI Exclusive / CoreAudio Hog Mode，bit-perfect', false, 'M1 · G2'],
    ['采样率跟随', '文件采样率与输出设备一致时不做重采样，规格徽标如实显示', false, 'M1 · G2'],
    ['ASIO', '专业声卡低延迟输出（Windows）', false, 'P1'],
    ['10 段 PEQ / 卷积', '参数均衡与房间校正', false, 'P1'],
    ['DSD / DoP', 'DSF / DFF 原生或 DoP 输出', false, 'P1'],
    ['高级可视化', '频谱分析、示波器、VU 表', false, 'v1.1'],
  ];
  return `<div class="cards">
    <div class="card">
      <h3>${icon('speaker', 18)} 输出后端</h3>
      <p class="card-desc">Amber 目前使用系统默认输出设备的<b>共享模式</b>：稳定、即插即用，由系统混音器统一管理音量。独占与 bit-perfect 属于下一阶段的输出后端工作，接入后会在这里如实显示是否发生重采样。</p>
      ${outHTML}
    </div>
    <div class="card">
      <h3>${icon('wave', 18)} 当前曲目技术信息</h3>
      ${techHTML}
    </div>
    <div class="card">
      <h3>${icon('list', 18)} 路线图</h3>
      <div class="roadmap">
        ${roadmap.map(([name, desc, done, state]) => `<div class="rm-row ${done ? 'done' : ''}"><div class="rm-name">${name}</div><div class="rm-desc">${desc}</div><div class="rm-state">${state}</div></div>`).join('')}
      </div>
    </div>
  </div>`;
}

function viewSettings() {
  const s = S.stats || {};
  const online = S.settings.online_lyrics_enabled === '1';
  const artistPhotos = S.settings.online_artist_images !== '0';
  const reduce = S.settings.reduce_motion === '1';
  const out = S.player.output;
  const rootRows = S.roots.length
    ? S.roots
        .map(
          (r) => `<div class="root-row">
            <div class="folder-ic">${icon('folder', 18)}</div>
            <div class="root-main"><div class="root-path" title="${esc(r.path)}">${esc(r.path)}</div><div class="root-meta">${r.trackCount} 首 · 上次扫描：${esc(fmtRelative(r.lastScanAt))}</div></div>
            <button class="icon-btn" data-action="remove-root" data-path="${esc(r.path)}" title="从索引移除（不会删除文件）">${icon('trash', 16)}</button>
          </div>`
        )
        .join('')
    : `<p class="card-desc" style="margin-top:10px">还没有添加任何音乐文件夹。</p>`;

  return `<div class="cards">
    <div class="card">
      <h3>${icon('folder', 18)} 曲库与文件夹</h3>
      <p class="card-desc">Amber 只读取这些文件夹里的音频文件与标签。移除文件夹只会清理索引，<b>永远不会删除你的文件</b>。</p>
      <div style="margin:8px 0 12px">${rootRows}</div>
      <div class="hero-actions" style="margin-top:6px">
        <button class="btn primary" data-action="add-folder">${icon('folder', 16)} 添加文件夹</button>
        <button class="btn soft" data-action="scan" ${S.roots.length ? '' : 'disabled'}>${icon('refresh', 16)} 重新扫描曲库</button>
      </div>
      <div class="hero-meta" style="margin-top:14px"><span>${s.trackCount || 0} 首歌</span><span class="sep">·</span><span>${s.albumCount || 0} 张专辑</span><span class="sep">·</span><span>${s.artistCount || 0} 位艺人</span><span class="sep">·</span><span>${fmtBytes(s.totalSize || 0)}</span></div>
    </div>

    <div class="card">
      <h3>${icon('lyrics', 18)} 歌词与联网</h3>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">播放时自动在线查找缺失歌词</div>
          <div class="sr-desc">仅当本地（内嵌、同目录 .lrc / .krc）没有歌词时，同时向 QQ 音乐、酷狗、网易云音乐、LRCLIB 查询并采用最先匹配到的结果。只发送曲名、艺人、专辑、时长；不发送音频文件、账号、Cookie 或设备标识。结果只保存在本机缓存，不改源文件。<br/>QQ 音乐、酷狗与网易云音乐为非官方接口，可能随时失效或调整；适配层可单独停用。LRCLIB 为公开接口。</div>
        </div>
        <div class="sr-side"><button class="switch ${online ? 'on' : ''}" data-action="toggle-online" role="switch" aria-checked="${online}" aria-label="在线查找歌词"></button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">歌词缓存</div>
          <div class="sr-desc">在线与手动导入的歌词缓存在本机应用数据目录，可随时清空。</div>
        </div>
        <div class="sr-side"><button class="btn soft sm" data-action="clear-lyrics-cache">清空歌词缓存</button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">自动获取歌手照片</div>
          <div class="sr-desc">打开艺人列表或艺人页时，按歌手名向 QQ 音乐搜索并下载头像（只发送歌手名），压缩后缓存在本机；找不到匹配时保留首字母头像。关闭后不再发起新的查询，已经缓存的照片仍会显示。</div>
        </div>
        <div class="sr-side"><button class="switch ${artistPhotos ? 'on' : ''}" data-action="toggle-artist-images" role="switch" aria-checked="${artistPhotos}" aria-label="自动获取歌手照片"></button></div>
      </div>
    </div>

    <div class="card">
      <h3>${icon('speaker', 18)} 播放与外观</h3>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">当前输出</div><div class="sr-desc">${out ? `${esc(out.backend)} · ${esc(out.device)} · ${out.sampleRate} Hz / ${out.channels} 声道 / ${esc(out.sampleFormat)}` : '未找到音频输出设备'}</div></div>
        <div class="sr-side"><button class="btn soft sm" data-action="open-pro">${icon('wave', 15)} 技术信息</button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">专业模式</div><div class="sr-desc">展示输出后端、技术信息与专业工具；界面会降低暖色饱和度并提高信息密度。快捷键 Ctrl/Cmd+K 预留。</div></div>
        <div class="sr-side"><button class="switch ${S.pro ? 'on' : ''}" data-action="toggle-pro" role="switch" aria-checked="${S.pro}" aria-label="专业模式"></button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">减少动态效果</div><div class="sr-desc">关闭过渡动画与呼吸效果；系统开启“减少动态效果”时自动生效。</div></div>
        <div class="sr-side"><button class="switch ${reduce ? 'on' : ''}" data-action="toggle-reduce-motion" role="switch" aria-checked="${reduce}" aria-label="减少动态效果"></button></div>
      </div>
    </div>

    <div class="card">
      <h3>${icon('lock', 18)} 隐私与关于</h3>
      <p class="card-desc">没有账号、没有广告、没有内购、没有遥测。联网只发生在你主动点击查找歌词、开启在线歌词、获取歌手照片或检查更新时。源文件除你确认的写回外不会被修改，永不删除音频文件。</p>
      <div class="kv">
        <div class="k">应用</div><div class="v">${esc(S.info.name || '琥珀 Amber')} v${esc(S.info.version || '0.1.0')}</div>
        <div class="k">核心引擎</div><div class="v">${esc(S.info.engine || 'Rust · rodio/symphonia · SQLite')}</div>
        <div class="k">数据位置</div><div class="v">系统应用数据目录（可在系统设置中查看与备份）</div>
        <div class="k">第三方组件</div><div class="v">rodio / symphonia（MIT）· SQLite（公有领域）· lofty（MIT）· image-rs（MIT / Apache-2.0）· reqwest（MIT / Apache-2.0）</div>
        <div class="k">歌词在线来源</div><div class="v">LRCLIB（公开接口）；QQ 音乐、酷狗、网易云音乐（非官方可移除适配层）</div>
        <div class="k">歌手照片来源</div><div class="v">QQ 音乐（仅按歌手名搜索，非官方可移除适配层，可在设置中关闭）</div>
      </div>
    </div>
  </div>`;
}

// ---- Now Playing (listen)

function viewListen() {
  const p = S.player;
  const t = p.current;
  if (!t) {
    return emptyState({
      ic: 'gem',
      title: '让第一首歌响起',
      text: '从曲库选一张专辑，或者直接在歌曲列表里点一首。播放会一直在后台进行，就算你切到别的页面也不会停。',
      actions: `<button class="btn primary lg" data-action="nav" data-nav="albums">${icon('disc', 18)} 去曲库逛逛</button>${S.stats?.trackCount ? '' : `<button class="btn ghost lg" data-action="add-folder">${icon('folder', 18)} 选择音乐文件夹</button>`}`,
    });
  }
  ensureLyrics(t);
  const liked = S.liked.has(t.id);
  const playing = p.status === 'playing';
  const spec = fmtSpec(t);
  const outTxt = shortOutput(p.output);
  return `<div class="listen">
    <div class="listen-left">
      <div class="np-cover-wrap">${coverHTML(t.coverKey, t.album || t.title, 'np-cover')}</div>
      <div class="np-eyebrow">正在播放 · ${esc(t.album)}</div>
      <h1 class="np-title">${esc(t.title)}</h1>
      <div class="np-artist">${esc(t.artist)}</div>
      <div class="chips" style="justify-content:center">
        ${spec ? `<span class="chip">${esc(spec)}</span>` : ''}
        ${p.output ? `<span class="chip">${esc(outTxt)}</span>` : ''}
        ${liked ? '<span class="chip amber">已喜欢</span>' : ''}
      </div>
      <div class="np-actions">
        <button class="icon-btn ${liked ? 'liked' : ''}" data-action="like-current" title="${liked ? '取消喜欢' : '喜欢'}">${icon(liked ? 'heartFilled' : 'heart', 19)}</button>
        <button class="icon-btn" data-action="add-pl-current" title="添加到歌单">${icon('plus', 19)}</button>
        <button class="icon-btn" data-action="open-queue" title="播放队列">${icon('queue', 19)}</button>
      </div>
      <div class="np-play-row">
        <button class="icon-btn" data-action="prev" title="上一首">${icon('prev', 22)}</button>
        <button class="np-play" data-action="toggle" title="播放 / 暂停 (空格)">${icon(playing ? 'pause' : 'play', 24)}</button>
        <button class="icon-btn" data-action="next" title="下一首">${icon('next', 22)}</button>
      </div>
      <div class="np-seek">
        <span class="time cur">${fmtTime(p.positionMs)}</span>
        ${seekbarHTML('np')}
        <span class="time dur">${fmtTime(p.durationMs)}</span>
      </div>
    </div>
    <div class="listen-right">${lyricsPanelHTML(t)}</div>
  </div>`;
}

function lyricsPanelHTML(track) {
  const doc = S.lyricsCache.get(track.id);
  const loading = S.lyricsLoading.has(track.id);
  const hasLines = !!(doc && doc.lines && doc.lines.length);
  const online = doc && ['kugou', 'netease', 'qq', 'lrclib'].includes(doc.source);
  const head = `<div class="lyrics-head">
      <span class="lh-title">歌词</span>
      ${hasLines ? `<span class="source-tag ${online ? 'online' : ''}">${esc(SOURCE_LABELS[doc.source] || doc.source)}</span>` : ''}
      <span class="spacer"></span>
      ${hasLines ? `<button class="icon-btn" data-action="refresh-lyrics" title="重新查找歌词">${icon('refresh', 16)}</button>` : ''}
      <button class="icon-btn" data-action="import-lyrics" title="导入 .lrc / .krc 歌词文件">${icon('fileText', 17)}</button>
      <button class="icon-btn" data-action="paste-lyrics" title="粘贴歌词">${icon('clipboard', 17)}</button>
    </div>`;
  if (loading && !hasLines) {
    return `<div class="lyrics-panel">${head}<div class="lyrics-empty"><span class="spinner"></span><h3>正在找歌词…</h3><p>先查内嵌与同目录 .lrc / .krc，没有时再同时向 QQ 音乐、酷狗、网易云音乐、LRCLIB 在线查找。</p></div></div>`;
  }
  if (!hasLines) {
    const msg = doc?.message || '可以手动找一次，或导入本地的 .lrc / .krc 文件、粘贴已有歌词。';
    return `<div class="lyrics-panel">${head}<div class="lyrics-empty">
      <div class="le-icon">${icon('lyrics', 26)}</div>
      <h3>这里还没有歌词</h3>
      <p>${esc(msg)}</p>
      <div class="le-actions">
        <button class="btn primary sm" data-action="refresh-lyrics">${icon('search', 15)} 查找歌词</button>
        <button class="btn soft sm" data-action="import-lyrics">${icon('fileText', 15)} 导入 .lrc</button>
        <button class="btn soft sm" data-action="paste-lyrics">${icon('clipboard', 15)} 粘贴歌词</button>
      </div>
    </div></div>`;
  }
  const synced = doc.kind === 'synced' && doc.lines.some((l) => l.timeMs > 0);
  const lines = doc.lines
    .map(
      (l) =>
        `<div class="lyric-line" data-action="seek-line" data-time="${synced ? l.timeMs : ''}"><div class="lyric-orig">${esc(l.text)}</div>${l.translation ? `<div class="lyric-trans">${esc(l.translation)}</div>` : ''}</div>`
    )
    .join('');
  return `<div class="lyrics-panel">${head}<div class="lyrics ${synced ? '' : 'plain'}" id="lyricsBox">${lines}</div></div>`;
}

function renderLyricsPanelOnly() {
  const t = S.player.current;
  const host = document.querySelector('.listen-right');
  if (!t || !host) return;
  host.innerHTML = lyricsPanelHTML(t);
  S.activeLyricIndex = -1;
  syncLyrics(true);
}

function ensureLyrics(track, force = false) {
  if (!track) return;
  if (!force && (S.lyricsCache.has(track.id) || S.lyricsLoading.has(track.id))) return;
  if (force) S.lyricsCache.delete(track.id);
  S.lyricsLoading.add(track.id);
  if (S.player.current?.id === track.id && S.route.view === 'listen') renderLyricsPanelOnly();
  api
    .lyrics(track.id, true, force)
    .then((doc) => {
      S.lyricsCache.set(track.id, doc);
    })
    .catch((err) => {
      S.lyricsCache.set(track.id, { trackId: track.id, source: 'none', kind: 'none', lines: [], fetchedAt: 0, message: '歌词加载失败：' + err.message, onlineAttempted: false });
    })
    .finally(() => {
      S.lyricsLoading.delete(track.id);
      if (S.player.current?.id === track.id && S.route.view === 'listen') renderLyricsPanelOnly();
    });
}

function syncLyrics(force = false) {
  const box = $('lyricsBox');
  if (!box || box.classList.contains('plain')) return;
  const lines = box.querySelectorAll('.lyric-line');
  if (!lines.length) return;
  const pos = S.dragPosMs != null ? S.dragPosMs : S.player.positionMs || 0;
  let active = -1;
  for (let i = 0; i < lines.length; i++) {
    const t = Number(lines[i].dataset.time);
    if (!Number.isFinite(t)) continue;
    if (t <= pos + 120) active = i;
    else break;
  }
  if (!force && active === S.activeLyricIndex) return;
  S.activeLyricIndex = active;
  lines.forEach((el, i) => el.classList.toggle('active', i === active));
  if (active >= 0) {
    const el = lines[active];
    const top = el.offsetTop - box.clientHeight * 0.4 + el.offsetHeight / 2;
    box.scrollTo({ top: Math.max(0, top), behavior: force ? 'auto' : 'smooth' });
  }
}

// ---------------------------------------------------------------------------- render

async function render() {
  const token = ++S.renderToken;
  const { view, params } = S.route;
  renderSidebar();
  renderTopbar();
  let html = '';
  try {
    switch (view) {
      case 'listen':
        html = viewListen();
        break;
      case 'albums':
        html = viewAlbums();
        break;
      case 'album':
        html = await viewAlbum(params);
        break;
      case 'artists':
        html = viewArtists();
        break;
      case 'artist':
        html = await viewArtist(params);
        break;
      case 'songs':
        html = await viewSongs(params);
        break;
      case 'genres':
        html = await viewGenres();
        break;
      case 'playlists':
        html = viewPlaylists();
        break;
      case 'playlist':
        html = await viewPlaylist(params);
        break;
      case 'liked':
      case 'recent':
      case 'top':
        html = await viewAutoList(view);
        break;
      case 'doctor':
        html = await viewDoctor();
        break;
      case 'pro':
        html = viewPro();
        break;
      case 'settings':
        html = viewSettings();
        break;
      default:
        html = viewAlbums();
    }
  } catch (e) {
    console.error('view render failed', e);
    html = errorHTML(e);
  }
  if (token !== S.renderToken) return;
  S.selection = { ctx: null, ids: new Set(), anchor: -1 };
  const host = $('view');
  host.innerHTML = `<div class="page">${html}</div>`;
  host.scrollTop = 0;
  S.activeLyricIndex = -1;
  hydrateCovers(host);
  hydrateArtistAvatars(host);
  if (token !== S.renderToken) return;
  markPlayingRows(S.player.current?.id);
  if (view === 'listen') {
    applyAmbient();
    syncLyrics(true);
  }
}

function backLink(label) {
  return `<button class="back-link" data-action="back">${icon('chevronLeft', 15)} ${esc(label)}</button>`;
}

function markPlayingRows(trackId) {
  document.querySelectorAll('tr[data-track-id]').forEach((tr) => {
    tr.classList.toggle('playing', trackId != null && Number(tr.dataset.trackId) === trackId);
  });
}

// ---------------------------------------------------------------------------- list selection

function tableRows() {
  const t = document.querySelector('#view .track-table');
  return t ? [...t.querySelectorAll('tbody tr[data-track-id]:not([hidden])')] : [];
}

function clearSelection() {
  S.selection = { ctx: null, ids: new Set(), anchor: -1 };
  document.querySelectorAll('#view .track-table tbody tr.selected').forEach((tr) => {
    tr.classList.remove('selected');
    tr.setAttribute('aria-selected', 'false');
  });
  syncSelectionUI();
}

function selectedTrackIds() {
  const sel = S.selection;
  if (!sel.ctx || !sel.ids.size) return [];
  const list = S.contexts[sel.ctx];
  if (Array.isArray(list)) return list.filter((id) => sel.ids.has(id));
  return tableRows()
    .filter((tr) => sel.ids.has(Number(tr.dataset.trackId)))
    .map((tr) => Number(tr.dataset.trackId));
}

function syncSelectionUI() {
  const rows = tableRows();
  const ctx = rows[0]?.dataset.ctx || '';
  const ctxIds = S.contexts[ctx] || [];
  const ids = S.selection.ids;
  rows.forEach((tr) => {
    const on = ids.has(Number(tr.dataset.trackId));
    tr.classList.toggle('selected', on);
    tr.setAttribute('aria-selected', on ? 'true' : 'false');
  });
  const count = ids.size;
  const total = domListFiltered() ? rows.length : Math.max(ctxIds.length, rows.length);
  const allBtn = document.querySelector('#view .sel-all');
  if (allBtn) {
    allBtn.classList.toggle('checked', total > 0 && count >= total);
    allBtn.classList.toggle('partial', count > 0 && count < total);
    allBtn.setAttribute('aria-pressed', total > 0 && count >= total ? 'true' : 'false');
  }
}

/** 单击：选中；Ctrl/Cmd+单击：加选/减选；Shift+单击：从上次点击处连选。 */
function selectRowFromClick(row, e) {
  const rows = tableRows();
  const idx = rows.indexOf(row);
  if (idx < 0) return;
  const id = Number(row.dataset.trackId);
  const ctx = row.dataset.ctx || '';
  const sel = S.selection;
  const sameCtx = sel.ctx === ctx && sel.ids.size > 0;
  if (!sameCtx) {
    sel.ids.clear();
    sel.ctx = ctx;
    sel.anchor = -1;
  }
  if (e.shiftKey && sel.anchor >= 0 && sel.anchor < rows.length) {
    if (!(e.ctrlKey || e.metaKey)) sel.ids.clear();
    const [a, b] = sel.anchor <= idx ? [sel.anchor, idx] : [idx, sel.anchor];
    for (let i = a; i <= b; i++) sel.ids.add(Number(rows[i].dataset.trackId));
  } else if (e.ctrlKey || e.metaKey) {
    if (sel.ids.has(id)) sel.ids.delete(id);
    else sel.ids.add(id);
    sel.anchor = idx;
    if (!sel.ids.size) sel.ctx = null;
  } else {
    sel.ids.clear();
    sel.ids.add(id);
    sel.anchor = idx;
  }
  syncSelectionUI();
}

function selectOnlyRow(row) {
  const id = Number(row.dataset.trackId);
  const rows = tableRows();
  S.selection = { ctx: row.dataset.ctx || '', ids: new Set([id]), anchor: rows.indexOf(row) };
  syncSelectionUI();
}

function selectAllRows(force) {
  const rows = tableRows();
  if (!rows.length) return;
  const ctx = rows[0].dataset.ctx || '';
  const ctxIds = domListFiltered() ? rows.map((tr) => Number(tr.dataset.trackId)) : S.contexts[ctx] || rows.map((tr) => Number(tr.dataset.trackId));
  const ids = S.selection.ids;
  const allSelected = ctxIds.length > 0 && ctxIds.every((id) => ids.has(id));
  const want = force != null ? force : !allSelected;
  S.selection = { ctx: want ? ctx : null, ids: new Set(want ? ctxIds : []), anchor: want ? rows.length - 1 : -1 };
  syncSelectionUI();
}

async function addSelectedToNext(ids) {
  for (let i = ids.length - 1; i >= 0; i--) {
    await api.playNext(ids[i]);
  }
  toast(ids.length > 1 ? `已把选中的 ${ids.length} 首加入下一首播放` : '已添加到下一首播放', 'ok', 2200);
  if (queueOpen) {
    S.queue = await api.playerQueue();
    renderQueuePanel();
  }
}

async function toggleLikeMany(ids, want) {
  let changed = 0;
  for (const id of ids) {
    if (S.liked.has(id) === want) continue;
    const liked = await api.toggleFavorite(id);
    if (liked) S.liked.add(id);
    else S.liked.delete(id);
    changed += 1;
    syncLikeButtons(id);
  }
  renderSidebar();
  if (S.route.view === 'liked') render();
  else syncSelectionUI();
  return changed;
}

// ---------------------------------------------------------------------------- playbar & transport

function renderPlaybar() {
  const p = S.player;
  const t = p.current;
  const pb = $('playbar');
  if (!pb) return;
  if (!t) {
    pb.innerHTML = `<div class="pb-track">
        <div class="cover-art xs ph" style="--c1:#e9a84a;--c2:#7a4318"><span class="cover-glyph">琥</span></div>
        <div class="pb-info"><div class="pb-title">还没有播放</div><div class="pb-artist">从曲库里挑一首开始</div></div>
      </div>
      <div class="pb-center"></div>
      <div class="pb-right">
        <span class="pb-badge" data-action="open-pro">${esc(shortOutput(p.output))}</span>
        <button class="icon-btn" data-action="open-queue" title="播放队列">${icon('queue', 19)}</button>
      </div>`;
    return;
  }
  const liked = S.liked.has(t.id);
  const playing = p.status === 'playing';
  const mode = currentPlayMode(p);
  const modeInfo = PLAY_MODES.find((m) => m.id === mode) || PLAY_MODES[0];
  const modeMenu = S.modeMenuOpen
    ? `<div class="mode-menu" role="menu" aria-label="播放模式">${PLAY_MODES.map(
        (m) => `<button class="mm-item ${m.id === mode ? 'active' : ''}" data-action="set-mode" data-mode="${m.id}" role="menuitemradio" aria-checked="${m.id === mode}">
          <span class="mm-ic">${icon(m.icon, 16)}${m.id === 'repeat_one' ? '<span class="rep-one">1</span>' : ''}</span>
          <span class="mm-texts"><span class="mm-label">${m.label}</span><span class="mm-desc">${m.desc}</span></span>
          ${m.id === mode ? `<span class="mm-check">${icon('check', 15)}</span>` : ''}
        </button>`
      ).join('')}</div>`
    : '';
  pb.innerHTML = `<div class="pb-track">
      ${coverHTML(t.coverKey, t.album || t.title, 'sm')}
      <div class="pb-info" data-action="open-listen" title="打开聆听页">
        <div class="pb-title">${esc(t.title)}</div>
        <div class="pb-artist">${esc(t.artist)}</div>
      </div>
      <button class="icon-btn ${liked ? 'liked' : ''}" data-action="like-current" title="${liked ? '取消喜欢' : '喜欢'}">${icon(liked ? 'heartFilled' : 'heart', 18)}</button>
    </div>
    <div class="pb-center">
      <div class="pb-controls">
        <button class="icon-btn ctrl" data-action="prev" title="上一首">${icon('prev', 20)}</button>
        <button class="pb-play" data-action="toggle" title="播放 / 暂停 (空格)">${icon(playing ? 'pause' : 'play', 20)}</button>
        <button class="icon-btn ctrl" data-action="next" title="下一首">${icon('next', 20)}</button>
        <span class="mode-wrap">
          <button class="icon-btn ctrl mode-btn ${mode !== 'order' ? 'active' : ''} ${S.modeMenuOpen ? 'open' : ''}" data-action="open-mode-menu" title="播放模式：${modeInfo.label}" aria-haspopup="menu" aria-expanded="${S.modeMenuOpen}">${icon(modeInfo.icon, 18)}${mode === 'repeat_one' ? '<span class="rep-one">1</span>' : ''}</button>
          ${modeMenu}
        </span>
      </div>
      <div class="pb-progress">
        <span class="time cur">${fmtTime(p.positionMs)}</span>
        ${seekbarHTML('pb')}
        <span class="time dur">${fmtTime(p.durationMs)}</span>
      </div>
    </div>
    <div class="pb-right">
      <span class="pb-badge" data-action="open-pro" title="${esc(p.output ? `${p.output.device} · ${p.output.backend}` : '没有输出设备')}">${esc(shortOutput(p.output))}</span>
      <button class="icon-btn" data-action="open-queue" title="播放队列">${icon('queue', 19)}</button>
      <button class="icon-btn" data-action="toggle-mute" title="静音">${icon((p.volume ?? 0.8) === 0 ? 'mute' : 'volume', 19)}</button>
      <input class="vol-slider" type="range" min="0" max="1" step="0.01" value="${p.volume ?? 0.8}" style="--vol:${(p.volume ?? 0.8) * 100}%" aria-label="音量" />
    </div>`;
  hydrateCovers(pb);
  updateSeekbars(p);
  updateVolumeUI();
}

function updateVolumeUI() {
  const vol = S.player.volume ?? 0.8;
  const slider = document.querySelector('.playbar .vol-slider');
  if (slider && document.activeElement !== slider) {
    slider.value = String(vol);
    slider.style.setProperty('--vol', `${vol * 100}%`);
  }
  const muteBtn = document.querySelector('.playbar [data-action="toggle-mute"]');
  if (muteBtn) {
    muteBtn.innerHTML = icon(vol === 0 ? 'mute' : 'volume', 19);
    muteBtn.title = vol === 0 ? '取消静音' : '静音';
  }
}

function updateSeekbars(snap) {
  const pos = snap.positionMs || 0;
  const dur = snap.durationMs || 0;
  document.querySelectorAll('.seekbar').forEach((bar) => {
    if (seekDrag && seekDrag.bar === bar) return;
    const pct = dur > 0 ? Math.max(0, Math.min(100, (pos / dur) * 100)) : 0;
    const fill = bar.querySelector('.sb-fill');
    const thumb = bar.querySelector('.sb-thumb');
    if (fill) fill.style.width = `${pct}%`;
    if (thumb) thumb.style.left = `${pct}%`;
    const wrap = bar.closest('.pb-progress, .np-seek');
    if (wrap) {
      const cur = wrap.querySelector('.time.cur');
      if (cur) cur.textContent = fmtTime(pos);
      const d = wrap.querySelector('.time.dur');
      if (d) d.textContent = fmtTime(dur);
    }
    bar.classList.toggle('disabled', !snap.current || !dur);
  });
}

// ---------------------------------------------------------------------------- player polling

async function refreshPlayer() {
  if (pollingBusy) return;
  pollingBusy = true;
  try {
    const snap = await api.playerState();
    await applySnapshot(snap);
  } catch (e) {
    // Transient IPC errors while the window is closing should not spam the UI.
  } finally {
    pollingBusy = false;
  }
}

async function applySnapshot(snap) {
  const prev = S.player || {};
  const trackChanged = (prev.current?.id ?? null) !== (snap.current?.id ?? null);
  const structural =
    trackChanged ||
    prev.status !== snap.status ||
    prev.repeat !== snap.repeat ||
    prev.shuffle !== snap.shuffle ||
    prev.error !== snap.error ||
    prev.queueLen !== snap.queueLen ||
    prev.index !== snap.index ||
    JSON.stringify(prev.output ?? null) !== JSON.stringify(snap.output ?? null);
  S.player = snap;
  updateSeekbars(snap);
  const volChanged = Math.abs((prev.volume ?? -1) - (snap.volume ?? 0)) > 0.001;
  if (volChanged) {
    if (snap.volume > 0) S.lastVolume = snap.volume;
    updateVolumeUI();
  }
  if (trackChanged) {
    S.activeLyricIndex = -1;
    if (snap.current) ensureLyrics(snap.current);
    renderPlaybar();
    updateSidebarOutput();
    markPlayingRows(snap.current?.id);
    if (S.route.view === 'listen') {
      await render();
    }
    if (queueOpen) refreshQueuePanel();
    if (snap.status === 'error' && snap.error) toast(snap.error, 'err', 4200);
  } else {
    if (structural) {
      renderPlaybar();
      updateSidebarOutput();
      if (snap.status === 'error' && snap.error && prev.error !== snap.error) toast(snap.error, 'err', 4200);
      if (queueOpen) refreshQueuePanel();
    }
    if (S.route.view === 'listen') syncLyrics();
  }
}

// ---------------------------------------------------------------------------- playback helpers

async function playIds(ids, start = 0) {
  if (!ids || !ids.length) {
    toast('没有可播放的曲目', 'err');
    return;
  }
  try {
    await api.playTracks(ids, Math.max(0, Math.min(start, ids.length - 1)));
    await refreshPlayer();
  } catch (e) {
    toast(e.message, 'err');
  }
}

function playContext(ctx, start = 0) {
  const ids = S.contexts[ctx];
  if (!ids) return;
  playIds(ids, start);
}

async function toggleLike(id) {
  try {
    const liked = await api.toggleFavorite(id);
    if (liked) S.liked.add(id);
    else S.liked.delete(id);
    syncLikeButtons(id);
    if (liked !== undefined && S.player.current?.id === id && S.route.view === 'listen') {
      render(); // refresh the "已喜欢" chip and any list view
    }
    renderSidebar();
    if (S.route.view === 'liked') render();
  } catch (e) {
    toast(e.message, 'err');
  }
}

function syncLikeButtons(id) {
  const liked = S.liked.has(id);
  document.querySelectorAll(`tr [data-action="like"][data-id="${id}"]`).forEach((b) => {
    b.classList.toggle('liked', liked);
    b.innerHTML = icon(liked ? 'heartFilled' : 'heart', 16);
    b.title = liked ? '取消喜欢' : '喜欢';
  });
  if (S.player.current?.id === id) {
    const pbBtn = document.querySelector('.playbar [data-action="like-current"]');
    if (pbBtn) {
      pbBtn.classList.toggle('liked', liked);
      pbBtn.innerHTML = icon(liked ? 'heartFilled' : 'heart', 18);
      pbBtn.title = liked ? '取消喜欢' : '喜欢';
    }
    if (S.route.view === 'listen') {
      const npBtn = document.querySelector('.np-actions [data-action="like-current"]');
      if (npBtn) {
        npBtn.classList.toggle('liked', liked);
        npBtn.innerHTML = icon(liked ? 'heartFilled' : 'heart', 19);
        npBtn.title = liked ? '取消喜欢' : '喜欢';
      }
    }
  }
}

// ---------------------------------------------------------------------------- queue panel

async function refreshQueuePanel() {
  if (queueRefreshBusy) return;
  queueRefreshBusy = true;
  try {
    S.queue = await api.playerQueue();
    if (queueOpen) renderQueuePanel();
  } catch (e) {
    console.warn('queue', e);
  } finally {
    queueRefreshBusy = false;
  }
}

async function openQueuePanel() {
  queueOpen = true;
  try {
    S.queue = await api.playerQueue();
  } catch (e) {
    S.queue = { items: [], index: 0, order: [], shuffle: false };
  }
  renderQueuePanel();
}

function closeQueuePanel() {
  queueOpen = false;
  document.querySelectorAll('.queue-panel, .queue-scrim').forEach((el) => el.remove());
}

function renderQueuePanel() {
  document.querySelectorAll('.queue-panel, .queue-scrim').forEach((el) => el.remove());
  if (!queueOpen) return;
  const q = S.queue || { items: [], index: 0 };
  const total = q.items.reduce((s, t) => s + (t.durationMs || 0), 0);
  addCtx('queue', q.items);
  const rows = q.items
    .map(
      (t, i) => `<button class="q-row ${i === q.index ? 'current' : ''}" data-action="play-index" data-index="${i}" data-ctx="queue" data-track-id="${t.id}">
        <span class="q-idx">${i === q.index ? eqHTML() : i + 1}</span>
        ${coverHTML(t.coverKey, t.album || t.title, 'sm')}
        <div class="q-main"><div class="q-title">${esc(t.title)}</div><div class="q-artist">${esc(t.artist)}</div></div>
        <span class="q-dur">${fmtTime(t.durationMs)}</span>
      </button>`
    )
    .join('');
  const html = `<div class="queue-scrim" data-action="close-queue"></div>
    <aside class="queue-panel" aria-label="播放队列">
      <div class="queue-head"><h2>播放队列</h2><button class="icon-btn" data-action="close-queue" title="关闭">${icon('x', 18)}</button></div>
      <div class="qh-sub">${q.items.length ? `${q.items.length} 首 · ${fmtTotal(total)} · ${q.shuffle ? '随机播放' : '顺序播放'}` : '队列为空'}</div>
      <div class="queue-list">${rows || '<div class="search-empty">队列是空的。<br/>在曲库里挑一首歌，或播放整张专辑。</div>'}</div>
    </aside>`;
  $('layer').insertAdjacentHTML('beforeend', html);
  hydrateCovers($('layer'));
  markPlayingRows(S.player.current?.id);
}

// ---------------------------------------------------------------------------- inline list filter

let songsFilterTimer = null;
let songsFetchSeq = 0;

function songsCtxKey() {
  return S.route.params.genre ? `songs:genre:${S.route.params.genre}` : 'songs:all';
}

/** 歌曲页筛选：状态存 S.songs.filter，延迟刷新表格，避免每次按键重建输入框。 */
function setSongsFilter(value, { immediate = false } = {}) {
  S.songs.filter = value;
  const input = document.getElementById('songsFilterInput');
  const clear = input?.closest('.filter-box')?.querySelector('.filter-clear');
  if (clear) clear.hidden = !value;
  clearTimeout(songsFilterTimer);
  songsFilterTimer = null;
  if (immediate) {
    refreshSongsList();
  } else {
    songsFilterTimer = setTimeout(() => {
      songsFilterTimer = null;
      refreshSongsList();
    }, 160);
  }
}

async function refreshSongsList() {
  if (S.route.view !== 'songs') return;
  const seq = ++songsFetchSeq;
  const filter = S.songs.filter.trim();
  const genre = S.route.params.genre || null;
  const ctxKey = songsCtxKey();
  const q = { genre: genre || undefined, sort: S.songs.sort, descending: S.songs.desc, limit: 5000 };
  if (filter) q.search = filter;
  let tracks;
  try {
    tracks = await api.tracks(q);
  } catch (e) {
    if (seq === songsFetchSeq) toast(e.message, 'err');
    return;
  }
  if (seq !== songsFetchSeq || S.route.view !== 'songs' || !document.getElementById('songsListBody')) return;
  S.songs.tracks = tracks;
  S.songs.limit = 300;
  addCtx(ctxKey, tracks);
  S.selection = { ctx: null, ids: new Set(), anchor: -1 };
  const body = document.getElementById('songsListBody');
  body.innerHTML = songsBodyHTML(tracks, ctxKey, filter);
  const meta = document.getElementById('songsCount');
  if (meta) meta.textContent = songsMetaText(tracks, filter);
  const playBtn = document.querySelector('#view .toolbar [data-action="play-ctx"]');
  if (playBtn) playBtn.hidden = !tracks.length;
  const addBtn = document.querySelector('#view .toolbar [data-action="add-pl-many"]');
  if (addBtn) {
    addBtn.dataset.ids = tracks.map((t) => t.id).join(',');
    addBtn.hidden = !tracks.length;
  }
  hydrateCovers(body);
  markPlayingRows(S.player.current?.id);
}

/** 侧栏“搜索曲库” / Ctrl+F：跳到歌曲列表并聚焦筛选框，不再弹出对话框。 */
async function focusSongsFilter() {
  if (S.route.view !== 'songs' || S.route.params.genre) await nav('songs');
  for (let i = 0; i < 60; i++) {
    const input = document.getElementById('songsFilterInput');
    if (input) {
      input.focus();
      input.select();
      return;
    }
    await new Promise((r) => setTimeout(r, 50));
  }
}

/** 其余列表页的即时筛选：只隐藏不匹配的表格行，保留原始 data-index 与播放上下文。 */
function domListFiltered() {
  const input = document.querySelector('#view .track-list .list-filter-input');
  return !!(input && input.value.trim());
}

function applyDomFilter(input) {
  const wrap = input.closest('.track-list');
  if (!wrap) return;
  const raw = input.value;
  const q = raw.trim().toLowerCase();
  const rows = [...wrap.querySelectorAll('tbody tr[data-track-id]')];
  let visible = 0;
  rows.forEach((tr) => {
    const hay = [tr.querySelector('.t-title')?.textContent || '', tr.querySelector('.t-sub')?.textContent || '', tr.querySelector('.col-album')?.textContent || ''].join('\n').toLowerCase();
    const on = !q || hay.includes(q);
    tr.hidden = !on;
    if (on) visible += 1;
  });
  const count = wrap.querySelector('.lf-count');
  if (count) count.textContent = q ? `筛出 ${visible} / ${rows.length} 首` : `共 ${rows.length} 首`;
  const clear = wrap.querySelector('.filter-clear');
  if (clear) clear.hidden = !raw;
  const empty = wrap.querySelector('.list-filter-empty');
  if (empty) {
    empty.hidden = !(q && visible === 0);
    const qEl = empty.querySelector('[data-filter-q]');
    if (qEl) qEl.textContent = raw.trim();
  }
  if (q && S.selection.ids.size) clearSelection();
  else syncSelectionUI();
}

// ---------------------------------------------------------------------------- track context menu

let ctxMenuEl = null;

function closeCtxMenu() {
  if (ctxMenuEl) {
    ctxMenuEl.remove();
    ctxMenuEl = null;
  }
}

async function openTrackInfo(trackId) {
  let t;
  try {
    t = await api.getTrack(trackId);
  } catch (e) {
    toast(e.message, 'err');
    return;
  }
  if (!t) {
    toast('曲目已不在曲库中', 'err');
    return;
  }
  const tech = [fmtSpec(t), t.bitrate ? `${t.bitrate} kbps` : '', t.channels ? `${t.channels} 声道` : ''].filter(Boolean).join(' · ');
  const lyrics = t.hasLyrics ? SOURCE_LABELS[t.lyricsSource] || '本地歌词' : '本地未找到（播放时可按需在线查询）';
  const rows = [
    ['标题', esc(t.title || '—')],
    ['艺人', esc(t.artist || '—')],
    ['专辑', esc(t.album && t.album !== '未知专辑' ? t.album : '—')],
  ];
  if (t.albumArtist && t.albumArtist !== t.artist) rows.push(['专辑艺人', esc(t.albumArtist)]);
  if (t.year) rows.push(['年份', String(t.year)]);
  if (t.trackNo) rows.push(['曲目', `${t.discNo ? `碟 ${t.discNo} · ` : ''}第 ${t.trackNo} 首`]);
  if (t.genre && t.genre !== '未知流派') rows.push(['流派', esc(t.genre)]);
  rows.push(['时长', t.durationMs > 0 ? fmtTime(t.durationMs) : '—']);
  rows.push(['格式', esc(tech || '—')]);
  rows.push(['文件大小', fmtBytes(t.fileSize)]);
  rows.push(['播放次数', `${t.playCount || 0} 次`]);
  rows.push(['歌词', esc(lyrics)]);
  rows.push(['文件路径', esc(t.path), 'mono']);
  const wrap = openModal(
    `<div class="ti-head">
       ${coverHTML(t.coverKey, t.album || t.title, 'sm')}
       <div class="ti-main">
         <h2>${esc(t.title || '未知歌曲')}</h2>
         <div class="ti-sub">${esc(t.artist || '未知艺人')}${t.album ? ` · ${esc(t.album)}` : ''}</div>
       </div>
     </div>
     <div class="kv info-kv">${rows
       .map(([k, v, cls]) => `<div class="k">${k}</div><div class="v ${cls || ''}">${v}</div>`)
       .join('')}</div>
     <div class="modal-foot">
       <button class="btn ghost" data-dismiss>关闭</button>
       <button class="btn soft" data-role="reveal">${icon('folder', 15)} 打开所在目录</button>
     </div>`,
    {
      onMount(modal) {
        modal.querySelector('[data-role="reveal"]').addEventListener('click', async () => {
          try {
            await api.revealInFolder(t.id);
          } catch (e) {
            toast(e.message, 'err');
          }
        });
      },
    }
  );
  hydrateCovers(wrap);
}

function openTrackContextMenu({ trackId, ctxKey = null, index = 0, playlistId = null, selectedIds = null, x = 0, y = 0 }) {
  closeCtxMenu();
  const ids = selectedIds && selectedIds.length ? [...selectedIds] : [trackId];
  const multi = ids.length > 1;
  const allLiked = ids.every((id) => S.liked.has(id));
  const item = (cm, ic, label) =>
    `<button class="ctx-item" role="menuitem" data-cm="${cm}">${icon(ic, 16)}<span class="ctx-label">${label}</span></button>`;
  const sep = '<div class="ctx-sep" role="separator"></div>';
  const subRows = S.playlists
    .map(
      (p) => `<button class="ctx-item" role="menuitem" data-cm="addto-pick" data-pid="${p.id}" data-name="${esc(p.name)}">
        ${icon('queue', 15)}<span class="ctx-label">${esc(p.name)}</span><span class="ctx-count">${p.trackCount}</span>
      </button>`
    )
    .join('');
  const addTo = `<div class="ctx-item has-sub" role="menuitem" aria-haspopup="menu" data-cm="addto">
      ${icon('plus', 16)}<span class="ctx-label">${multi ? '添加所选到歌单' : '添加到歌单'}</span><span class="ctx-more">${icon('chevronRight', 14)}</span>
      <div class="ctx-sub" role="menu">
        ${subRows || '<div class="ctx-empty">还没有歌单</div>'}
        ${subRows ? sep : ''}
        <button class="ctx-item" role="menuitem" data-cm="addto-new">${icon('plus', 15)}<span class="ctx-label">新建歌单并添加…</span></button>
      </div>
    </div>`;
  const playing = ctxKey
    ? item('play', 'play', multi ? '播放所选歌曲' : '播放') + item('play-next', 'next', multi ? '下一首播放所选' : '下一首播放')
    : '';
  const likeLabel = multi ? (allLiked ? '取消喜欢所选' : '喜欢所选') : allLiked ? '取消喜欢' : '喜欢';
  const head = multi ? `<div class="ctx-head">已选 ${ids.length} 首</div>` : '';
  const html = `${head}${playing}${addTo}${sep}
    ${item('like', allLiked ? 'heartFilled' : 'heart', likeLabel)}
    ${item('info', 'info', '查看歌曲信息')}
    ${item('export-sel', 'export', multi ? `导出所选 ${ids.length} 首为歌单列表…` : '导出为歌单列表…')}
    ${playlistId != null ? `${sep}${item('remove-pl', 'x', multi ? `从歌单中移除所选（${ids.length} 首）` : '从歌单中移除')}` : ''}
    ${sep}${item('reveal', 'folder', '打开文件所在目录')}`;

  const menu = document.createElement('div');
  menu.className = 'ctx-menu';
  menu.setAttribute('role', 'menu');
  menu.innerHTML = html;
  menu.style.left = '0px';
  menu.style.top = '0px';
  menu.style.visibility = 'hidden';
  document.body.appendChild(menu);
  ctxMenuEl = menu;

  const r = menu.getBoundingClientRect();
  let left = x;
  let top = y;
  if (left + r.width > window.innerWidth - 8) left = Math.max(8, x - r.width);
  if (top + r.height > window.innerHeight - 8) top = Math.max(8, window.innerHeight - r.height - 8);
  menu.style.left = `${left}px`;
  menu.style.top = `${top}px`;
  menu.style.visibility = '';
  const hasSub = menu.querySelector('.ctx-item.has-sub');
  if (hasSub) {
    const sr = hasSub.getBoundingClientRect();
    if (sr.right + 224 > window.innerWidth - 8) hasSub.classList.add('flip');
    if (sr.top + 300 > window.innerHeight - 8) hasSub.classList.add('up');
  }

  menu.addEventListener('click', async (e) => {
    const btn = e.target.closest('[data-cm]');
    if (!btn || !menu.contains(btn)) return;
    const act = btn.dataset.cm;
    if (act === 'addto') {
      hasSub?.classList.toggle('open');
      return;
    }
    const pid = btn.dataset.pid ? Number(btn.dataset.pid) : null;
    const pname = btn.dataset.name || '';
    closeCtxMenu();
    try {
      switch (act) {
        case 'play':
          if (multi) playIds(ids, 0);
          else if (ctxKey) playContext(ctxKey, index);
          break;
        case 'play-next':
          await addSelectedToNext(ids);
          break;
        case 'addto-pick': {
          const n = await api.addToPlaylist(pid, ids);
          toast(n ? `已添加 ${n} 首到《${pname}》` : `《${pname}》里已经有${multi ? '这些' : '这首'}歌了`, n ? 'ok' : 'info');
          await refreshLibraryLight();
          break;
        }
        case 'addto-new':
          openAddToPlaylist(ids);
          break;
        case 'like': {
          const changed = await toggleLikeMany(ids, !allLiked);
          if (multi) toast(allLiked ? `已取消喜欢 ${changed} 首` : `已喜欢 ${changed} 首`, 'ok', 2000);
          break;
        }
        case 'info':
          await openTrackInfo(trackId);
          break;
        case 'export-sel':
          await openExportModal({
            trackIds: ids,
            name: multi ? `所选 ${ids.length} 首` : '所选歌曲',
          });
          break;
        case 'remove-pl': {
          for (const id of ids) await api.removeFromPlaylist(playlistId, id);
          await refreshLibraryLight();
          toast(multi ? `已从歌单移除 ${ids.length} 首（文件与收藏不受影响）` : '已从歌单移除（文件与收藏不受影响）', 'info', 2000);
          render();
          break;
        }
        case 'reveal':
          await api.revealInFolder(trackId);
          break;
      }
    } catch (err) {
      toast(err.message, 'err');
    }
  });
}

// ---------------------------------------------------------------------------- modals: playlists & lyrics

function openAddToPlaylist(trackIds) {
  const ids = [...new Set(trackIds.map(Number).filter(Boolean))];
  if (!ids.length) return;
  const rows = S.playlists
    .map(
      (p) => `<button class="pick-row" data-role="pick" data-id="${p.id}" data-name="${esc(p.name)}">
        ${coverHTML(p.coverKey, p.name, 'xs')}
        <div class="pr-main"><div class="pr-name">${esc(p.name)}</div><div class="pr-sub">${p.trackCount} 首</div></div>
        ${icon('plus', 16)}
      </button>`
    )
    .join('');
  openModal(
    `<h2>添加到歌单</h2>
     <p class="modal-desc">${ids.length > 1 ? `已选 ${ids.length} 首歌曲，` : ''}选择一个歌单，或在下方新建。已在歌单里的歌曲会自动跳过。</p>
     <div class="pick-list">${rows || '<div class="search-empty">还没有歌单，先新建一个吧。</div>'}</div>
     <div class="pick-new"><input class="input" data-role="new-name" placeholder="新歌单名称" maxlength="60" /><button class="btn primary" data-role="new-btn">${icon('plus', 16)} 新建并添加</button></div>
     <div class="modal-foot"><button class="btn ghost" data-dismiss>取消</button></div>`,
    {
      onMount(modal, close) {
        const input = modal.querySelector('[data-role="new-name"]');
        const finishAdd = async (playlistId, name) => {
          try {
            const n = await api.addToPlaylist(playlistId, ids);
            toast(n ? `已添加 ${n} 首到《${name}》` : `《${name}》里已经有这些歌了`, n ? 'ok' : 'info');
            await refreshLibraryLight();
            close();
          } catch (e) {
            toast(e.message, 'err');
          }
        };
        modal.querySelectorAll('[data-role="pick"]').forEach((b) =>
          b.addEventListener('click', () => finishAdd(Number(b.dataset.id), b.dataset.name))
        );
        const createAndAdd = async () => {
          const name = input.value.trim();
          if (!name) {
            input.focus();
            return;
          }
          try {
            const pid = await api.createPlaylist(name);
            await finishAdd(pid, name);
          } catch (e) {
            toast(e.message, 'err');
          }
        };
        modal.querySelector('[data-role="new-btn"]').addEventListener('click', createAndAdd);
        input.addEventListener('keydown', (e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            createAndAdd();
          }
        });
      },
    }
  );
}

async function newPlaylistFlow() {
  const name = await promptDialog({
    title: '新建歌单',
    desc: '给它起一个名字。歌单只是曲目的索引，不会复制或移动你的音频文件。',
    placeholder: '例如：深夜开车、2026 年度收藏',
    okText: '创建',
  });
  if (!name) return;
  try {
    const id = await api.createPlaylist(name);
    await refreshLibraryData();
    toast(`已创建歌单《${name}》`, 'ok');
    nav('playlist', { id });
  } catch (e) {
    toast(e.message, 'err');
  }
}

async function renamePlaylistFlow(id, oldName) {
  const name = await promptDialog({ title: '重命名歌单', value: oldName, okText: '保存' });
  if (!name || name === oldName) return;
  try {
    await api.renamePlaylist(id, name);
    await refreshLibraryData();
    toast('歌单已重命名', 'ok');
    render();
  } catch (e) {
    toast(e.message, 'err');
  }
}

async function deletePlaylistFlow(id, name) {
  const ok = await confirmDialog({
    title: `删除歌单《${name}》？`,
    desc: '只会删除这个歌单和它的曲目列表；音频文件、收藏与播放记录都不受影响。',
    okText: '删除歌单',
    danger: true,
  });
  if (!ok) return;
  try {
    await api.deletePlaylist(id);
    await refreshLibraryData();
    toast('歌单已删除', 'ok');
    nav('playlists');
  } catch (e) {
    toast(e.message, 'err');
  }
}

// ---------------------------------------------------------------------------- playlist export / import / relink

const EXPORT_FORMATS = [
  { id: 'm3u8', label: 'M3U8', desc: 'UTF-8、相对路径；foobar2000 / 车机 / 多数播放器通用（推荐）' },
  { id: 'json', label: 'JSON', desc: 'Amber 专用，保留完整元数据、缺失标记与基准目录，往返导入最准确' },
  { id: 'csv', label: 'CSV', desc: 'UTF-8 带 BOM，可在 Excel 中打开查看，含相对路径列' },
  { id: 'm3u', label: 'M3U', desc: '传统 M3U 列表，兼容老播放器' },
  { id: 'txt', label: 'TXT', desc: '仅供人阅读的清单，不能导入' },
];

function sanitizeExportName(name) {
  const s = String(name || '歌单')
    .replace(/[\\/:*?"<>|\x00-\x1f]/g, '_')
    .replace(/[. ]+$/g, '')
    .trim()
    .slice(0, 80);
  return s || '歌单';
}

function baseNameOf(p) {
  return String(p || '').split(/[\\/]/).filter(Boolean).pop() || String(p || '');
}

async function copyTextToClipboard(text) {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {}
  try {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand('copy');
    ta.remove();
    return ok;
  } catch {
    return false;
  }
}

function showExportResult(res) {
  const warnings = (res.warnings || []).map((w) => `<div class="exp-warn">${icon('info', 15)} ${esc(w)}</div>`).join('');
  openModal(
    `<h2>导出完成</h2>
     <p class="modal-desc">已导出《${esc(res.name)}》共 <b>${res.entryCount}</b> 首${res.missingCount ? `（含 ${res.missingCount} 首缺失标记）` : ''}。</p>
     <div class="exp-result-path">${icon('fileText', 15)} <span>${esc(res.path || res.fileName)}</span></div>
     ${res.baseDir ? `<div class="exp-hint">相对路径基准：${esc(res.baseDir)}</div>` : ''}
     ${warnings}
     <div class="modal-foot">
       <button class="btn ghost" data-role="done">完成</button>
       ${res.path ? `<button class="btn primary" data-role="open-folder">${icon('folder', 15)} 打开所在文件夹</button>` : ''}
     </div>`,
    {
      onMount(modal, close) {
        modal.querySelector('[data-role="done"]').addEventListener('click', close);
        modal.querySelector('[data-role="open-folder"]')?.addEventListener('click', async () => {
          try {
            await api.revealPath(res.path);
          } catch (e) {
            toast(e.message, 'err');
          }
        });
      },
    }
  );
}

async function openExportModal(opts = {}) {
  let { playlistId = null, trackIds = null, name = '' } = opts;
  let tracks = [];
  let pendingCount = 0;
  let title = name || '歌单';
  try {
    if (playlistId != null) {
      const detail = await api.playlistDetail(Number(playlistId));
      if (!detail) {
        toast('歌单不存在', 'err');
        return;
      }
      tracks = detail.tracks || [];
      pendingCount = (detail.pending || []).length;
      title = detail.playlist.name;
      playlistId = detail.playlist.id;
    } else if (trackIds && trackIds.length) {
      const all = await Promise.all(trackIds.map((id) => api.getTrack(id).catch(() => null)));
      tracks = all.filter(Boolean);
      title = name || '所选歌曲';
      trackIds = tracks.map((t) => t.id);
    }
  } catch (e) {
    toast(e.message, 'err');
    return;
  }
  if (!tracks.length && !pendingCount) {
    toast('没有可以导出的曲目', 'info');
    return;
  }
  const totalText = `${tracks.length} 首${pendingCount ? `，另有 ${pendingCount} 首待定位` : ''}`;
  const formatCards = EXPORT_FORMATS.map(
    (f) => `<label class="fmt-card">
      <input type="radio" name="expFmt" value="${f.id}" ${f.id === 'm3u8' ? 'checked' : ''}>
      <span class="fmt-body"><b>${f.label}</b><span>${f.desc}</span></span>
    </label>`
  ).join('');
  const warnHtml = pendingCount
    ? `<div class="exp-warn">${icon('info', 15)} 有 ${pendingCount} 首待定位曲目，会作为缺失标记写入列表（JSON 保留完整占位信息，便于之后重新定位）。</div>`
    : '';

  openModal(
    `<h2>导出歌单</h2>
     <p class="modal-desc">《${esc(title)}》· ${totalText}。只导出歌单列表，不复制音频文件；另一台电脑需要有对应音频，或导入后重新定位。</p>
     <div class="exp-section">
       <div class="exp-label">格式</div>
       <div class="fmt-grid">${formatCards}</div>
     </div>
     <div class="exp-section">
       <div class="exp-label">相对路径基准文件夹</div>
       <div class="exp-row">
         <input class="input" data-role="base" placeholder="留空则自动使用曲目所在的公共目录" autocomplete="off" spellcheck="false">
         <button class="btn soft" type="button" data-role="pick-base">选择…</button>
       </div>
       <div class="exp-hint" data-role="base-hint"></div>
     </div>
     <label class="exp-check" data-role="abs-wrap"><input type="checkbox" data-role="abs"> 使用绝对路径（仅 M3U8 / M3U；换机器后可能失效）</label>
     ${warnHtml}
     <div class="modal-foot">
       <button class="btn ghost" data-dismiss>取消</button>
       <button class="btn soft" data-role="copy">${icon('clipboard', 15)} 复制到剪贴板</button>
       <button class="btn primary" data-role="save">${icon('export', 15)} 导出文件…</button>
     </div>`,
    {
      className: 'modal-lg',
      onMount(modal, close) {
        const baseInput = modal.querySelector('[data-role="base"]');
        const absWrap = modal.querySelector('[data-role="abs-wrap"]');
        const absCheck = modal.querySelector('[data-role="abs"]');
        const hint = modal.querySelector('[data-role="base-hint"]');
        const currentFormat = () => modal.querySelector('input[name="expFmt"]:checked')?.value || 'm3u8';
        const syncFormat = () => {
          const f = currentFormat();
          const allowAbs = f === 'm3u8' || f === 'm3u';
          absWrap.hidden = !allowAbs;
          if (!allowAbs) absCheck.checked = false;
          hint.textContent =
            f === 'json'
              ? '相对路径会相对于这个文件夹写入 JSON 的 base 字段；留空则自动取曲目公共目录。'
              : f === 'csv'
                ? 'CSV 的“相对路径”列相对于这个文件夹；留空则自动取曲目公共目录。'
                : f === 'txt'
                  ? 'TXT 仅供阅读，路径按相对基准文件夹展示；留空则自动取曲目公共目录。'
                  : 'M3U8/M3U 里的相对路径相对于这个文件夹；留空则自动取曲目公共目录。';
        };
        syncFormat();
        modal.querySelectorAll('input[name="expFmt"]').forEach((r) => r.addEventListener('change', syncFormat));
        modal.querySelector('[data-role="pick-base"]').addEventListener('click', async () => {
          const dir = await api.pickFolder('选择音频根目录（相对路径基准）');
          if (dir) baseInput.value = dir;
        });
        const buildReq = (targetPath) => ({
          playlistId,
          trackIds,
          name: title,
          format: currentFormat(),
          baseDir: baseInput.value.trim() || null,
          absolutePaths: absCheck.checked,
          targetPath: targetPath || null,
        });
        let busy = false;
        modal.querySelector('[data-role="copy"]').addEventListener('click', async () => {
          if (busy) return;
          busy = true;
          try {
            const res = await api.exportPlaylist(buildReq(null));
            const ok = await copyTextToClipboard(res.content || '');
            if (ok) {
              close();
              toast(`已复制 ${res.entryCount} 首的 ${res.format.toUpperCase()} 列表到剪贴板`, 'ok');
            } else {
              toast('复制到剪贴板失败', 'err');
            }
          } catch (e) {
            toast(e.message, 'err');
          } finally {
            busy = false;
          }
        });
        modal.querySelector('[data-role="save"]').addEventListener('click', async () => {
          if (busy) return;
          const fmt = currentFormat();
          const ext = fmt;
          const defaultName = `${sanitizeExportName(title)}.${ext}`;
          const picked = await api.savePlaylistFile(defaultName, ext);
          if (!picked) return;
          const targetPath = /\.[A-Za-z0-9]{2,5}$/.test(picked) ? picked : `${picked}.${ext}`;
          busy = true;
          try {
            const res = await api.exportPlaylist(buildReq(targetPath));
            close();
            showExportResult(res);
          } catch (e) {
            toast(e.message, 'err');
          } finally {
            busy = false;
          }
        });
      },
    }
  );
}

function importFileCard(p, idx) {
  const fmt = (p.format || '').toUpperCase() || 'FILE';
  if (p.error) {
    return `<div class="imp-file bad" data-idx="${idx}" data-importable="0">
      <div class="imp-head"><span class="imp-fmt">${esc(fmt)}</span><div class="imp-name">${esc(p.name || baseNameOf(p.path))}</div></div>
      <div class="imp-filename" title="${esc(p.path)}">${esc(p.fileName)}</div>
      <div class="imp-error">${icon('info', 15)} ${esc(p.error)}</div>
    </div>`;
  }
  const samples = (p.sample || [])
    .slice(0, 4)
    .map((s) => `<span class="imp-chip ${s.matched ? 'ok' : 'miss'}" title="${s.matched ? '已在曲库中找到' : '未找到，将保留为待定位'}">${esc(s.title)}${s.artist ? ` · ${esc(s.artist)}` : ''}</span>`)
    .join('');
  const warnings = (p.warnings || []).map((w) => `<div class="exp-warn">${icon('info', 14)} ${esc(w)}</div>`).join('');
  const same = p.sameNamePlaylistId != null;
  const dup = p.alreadyImported
    ? `<div class="imp-dup">${icon('info', 15)}<div>
        <b>这个文件之前已经导入过${p.importedPlaylistName ? `（《${esc(p.importedPlaylistName)}》）` : ''}</b>
        <span>${p.importedAt ? `上次导入：${esc(fmtDate(p.importedAt))}。` : ''}默认会跳过，不会重复创建歌单。</span>
        <label class="exp-check"><input type="checkbox" data-role="force"> 仍然再导入一份</label>
      </div></div>`
    : '';
  const modeRow = same
    ? `<div class="imp-field">
        <span>同名歌单</span>
        <select class="select" data-role="mode">
          <option value="copy">导入为副本（新建歌单，推荐）</option>
          <option value="merge">合并到《${esc(p.sameNamePlaylistName)}》</option>
          <option value="replace">替换《${esc(p.sameNamePlaylistName)}》</option>
        </select>
      </div>
      <div class="imp-replace-warn" data-role="replace-warn" hidden>${icon('info', 14)} 将清空《${esc(p.sameNamePlaylistName)}》原有的全部曲目后写入这份列表，原歌单内容不可恢复。</div>`
    : '';
  const importable = p.total > 0 ? '1' : '0';
  return `<div class="imp-file" data-idx="${idx}" data-importable="${importable}">
    <div class="imp-head">
      <span class="imp-fmt">${esc(fmt)}</span>
      <div class="imp-name">${esc(p.name)}</div>
      <div class="imp-counts">
        <span><b>${p.total}</b> 首</span>
        <span class="ok">可直接播放 ${p.matched}</span>
        ${p.pending ? `<span class="miss">待定位 ${p.pending}</span>` : ''}
      </div>
    </div>
    <div class="imp-filename" title="${esc(p.path)}">${esc(p.fileName)}</div>
    ${samples ? `<div class="imp-samples">${samples}</div>` : ''}
    ${modeRow}
    <div class="imp-field"><span>歌单名称</span><input class="input" data-role="name" value="${esc(p.name)}" maxlength="60" autocomplete="off"></div>
    ${warnings}
    ${dup}
  </div>`;
}

function showImportOutcomes(outcomes, routeView) {
  const rows = outcomes
    .map((o) => {
      const cls = !o.ok ? 'bad' : o.skipped ? 'skip' : 'ok';
      const ic = !o.ok ? 'info' : o.skipped ? 'info' : 'check';
      const name = baseNameOf(o.path);
      return `<div class="imp-outcome ${cls}">${icon(ic, 16)}<div><b>${esc(name)}</b><span>${esc(o.message || (o.ok ? '完成' : '失败'))}</span></div></div>`;
    })
    .join('');
  const success = outcomes.filter((o) => o.ok && !o.skipped);
  let actionId = null;
  if (success.length) {
    const ids = [...new Set(success.map((o) => o.playlistId).filter((x) => x != null))];
    if (ids.length === 1 && success[0].playlistId != null) actionId = success[0].playlistId;
  }
  let navigated = false;
  let closedByAction = false;
  openModal(
    `<h2>导入结果</h2>
     <div class="imp-outcomes">${rows}</div>
     <div class="modal-foot">
       <button class="btn ghost" data-role="done">完成</button>
       ${actionId != null ? `<button class="btn primary" data-role="open-pl">${icon('play', 15)} 查看歌单</button>` : ''}
     </div>`,
    {
      onMount(modal, close) {
        modal.querySelector('[data-role="done"]').addEventListener('click', () => {
          closedByAction = true;
          close();
          if (routeView === 'playlists' || routeView === 'playlist') render();
        });
        modal.querySelector('[data-role="open-pl"]')?.addEventListener('click', async () => {
          navigated = true;
          closedByAction = true;
          close();
          await refreshLibraryLight();
          nav('playlist', { id: actionId });
        });
      },
      onClose: () => {
        if (!navigated && !closedByAction && (routeView === 'playlists' || routeView === 'playlist')) render();
      },
    }
  );
}

async function openImportFlow(inputPaths) {
  let paths = Array.isArray(inputPaths) ? inputPaths : [];
  if (!paths.length) {
    paths = await api.pickPlaylistFiles();
    if (!paths || !paths.length) return;
  }
  const supported = paths.filter((p) => /\.(m3u8?|json|csv|txt)$/i.test(p));
  if (!supported.length) {
    toast('请选择 M3U8 / M3U / JSON / CSV 歌单文件（TXT 仅供阅读，不能导入）', 'info');
    return;
  }
  let previews;
  try {
    previews = await api.previewPlaylistImport(supported);
  } catch (e) {
    toast(e.message, 'err');
    return;
  }
  if (!previews || !previews.length) return;
  const cards = previews.map((p, i) => importFileCard(p, i)).join('');
  const importableCount = previews.filter((p) => !p.error && p.total > 0).length;
  const routeView = S.route.view;
  openModal(
    `<h2>导入歌单</h2>
     <p class="modal-desc">共选择 ${previews.length} 个文件，导入前先确认。导入只读取歌单列表，不修改原文件和音频文件，也不会联网。</p>
     <div class="imp-list">${cards}</div>
     <div class="modal-foot">
       <button class="btn ghost" data-dismiss>取消</button>
       <button class="btn primary" data-role="import" ${importableCount ? '' : 'disabled'}>${icon('import', 15)} 开始导入${importableCount ? `（${importableCount} 个列表）` : ''}</button>
     </div>`,
    {
      className: 'modal-xl',
      onMount(modal, close) {
        modal.querySelectorAll('.imp-file').forEach((card) => {
          const mode = card.querySelector('[data-role="mode"]');
          if (!mode) return;
          const warn = card.querySelector('[data-role="replace-warn"]');
          const nameInput = card.querySelector('[data-role="name"]');
          const sync = () => {
            const replace = mode.value === 'replace';
            const targetExisting = mode.value !== 'copy';
            if (warn) warn.hidden = !replace;
            if (nameInput) {
              nameInput.disabled = targetExisting;
              nameInput.closest('.imp-field')?.classList.toggle('disabled', targetExisting);
            }
          };
          mode.addEventListener('change', sync);
          sync();
        });
        const btn = modal.querySelector('[data-role="import"]');
        btn.addEventListener('click', async () => {
          const items = [];
          modal.querySelectorAll('.imp-file[data-importable="1"]').forEach((card) => {
            const p = previews[Number(card.dataset.idx)];
            if (!p || p.error || p.total <= 0) return;
            const force = !!card.querySelector('[data-role="force"]')?.checked;
            const mode = card.querySelector('[data-role="mode"]')?.value || 'copy';
            const name = card.querySelector('[data-role="name"]')?.value.trim() || p.name;
            const playlistId = mode === 'copy' ? null : p.sameNamePlaylistId ?? null;
            items.push({ path: p.path, name, mode, playlistId, force });
          });
          if (!items.length) {
            toast('没有可导入的歌单文件', 'info');
            return;
          }
          btn.disabled = true;
          btn.innerHTML = `${icon('import', 15)} 正在导入…`;
          try {
            const outcomes = await api.importPlaylistFiles(items);
            await refreshLibraryLight();
            close();
            showImportOutcomes(outcomes || [], routeView);
          } catch (e) {
            toast(e.message, 'err');
            btn.disabled = false;
            btn.innerHTML = `${icon('import', 15)} 开始导入`;
          }
        });
      },
    }
  );
}

function candidateLabel(c) {
  const parts = [c.title || '未知曲目', c.artist || '未知艺人', c.album || ''].filter(Boolean);
  const dur = c.durationMs ? ` · ${fmtTime(c.durationMs)}` : '';
  const path = c.path ? ` — ${c.path}` : '';
  return `${parts.join(' - ')}${dur}${path}`;
}

async function openRelinkModal(playlistId) {
  const folder = await api.pickFolder('选择歌曲原来所在的文件夹（重新定位）');
  if (!folder) return;
  let preview;
  try {
    preview = await api.relinkPreview(Number(playlistId), folder);
  } catch (e) {
    toast(e.message, 'err');
    return;
  }
  const entries = preview.entries || [];
  if (!entries.length) {
    toast('这个歌单没有待定位曲目', 'info');
    return;
  }
  const matched = entries.filter((e) => e.status === 'matched');
  const ambiguous = entries.filter((e) => e.status === 'ambiguous');
  const notFound = entries.filter((e) => e.status === 'not_found');
  const matchedRows = matched
    .slice(0, 12)
    .map((e) => `<div class="rel-row ok">${icon('check', 14)}<span>${esc(e.title)}${e.artist ? ` · ${esc(e.artist)}` : ''}</span></div>`)
    .join('');
  const ambRows = ambiguous
    .map((e) => {
      const opts = (e.candidates || [])
        .map((c) => `<option value="${c.trackId}">${esc(candidateLabel(c))}</option>`)
        .join('');
      return `<div class="rel-amb" data-pending="${e.pendingId}">
        <div class="rel-amb-title">${esc(e.title)}${e.artist ? ` · ${esc(e.artist)}` : ''}${e.relPath ? `<span class="rel-path">${esc(e.relPath)}</span>` : ''}</div>
        <select class="select" data-role="amb">
          <option value="">不关联（保留为待定位）</option>
          ${opts}
        </select>
      </div>`;
    })
    .join('');
  const nfRows = notFound
    .slice(0, 12)
    .map((e) => `<div class="rel-row miss">${icon('x', 13)}<span>${esc(e.title)}${e.artist ? ` · ${esc(e.artist)}` : ''}${e.relPath ? ` <em>${esc(e.relPath)}</em>` : ''}</span></div>`)
    .join('');
  openModal(
    `<h2>重新定位文件夹</h2>
     <p class="modal-desc">在 <b>${esc(folder)}</b> 中查找待定位曲目：命中项会自动关联；有多个候选项的必须由你逐个确认，不会自动套用。</p>
     <div class="rel-stats">
       <span class="rel-stat ok"><b>${preview.matched || 0}</b> 可直接关联</span>
       <span class="rel-stat warn"><b>${preview.ambiguous || 0}</b> 需确认</span>
       <span class="rel-stat miss"><b>${preview.notFound || 0}</b> 未找到</span>
     </div>
     ${matched.length ? `<div class="rel-section"><div class="rel-label">将自动关联</div>${matchedRows}${matched.length > 12 ? `<div class="rel-more">…等共 ${matched.length} 首</div>` : ''}</div>` : ''}
     ${ambiguous.length ? `<div class="rel-section"><div class="rel-label">需确认（${ambiguous.length}）</div>${ambRows}</div>` : ''}
     ${notFound.length ? `<div class="rel-section"><div class="rel-label">未找到（${notFound.length}）</div>${nfRows}${notFound.length > 12 ? `<div class="rel-more">…等共 ${notFound.length} 首，可换一个文件夹再试</div>` : ''}</div>` : ''}
     <div class="modal-foot">
       <button class="btn ghost" data-dismiss>取消</button>
       <button class="btn primary" data-role="apply" ${matched.length || ambiguous.length ? '' : 'disabled'}>${icon('folder', 15)} 应用关联</button>
     </div>`,
    {
      className: 'modal-lg',
      onMount(modal, close) {
        const btn = modal.querySelector('[data-role="apply"]');
        btn.addEventListener('click', async () => {
          const assignments = [];
          matched.forEach((e) => {
            if (e.trackId != null) assignments.push({ pendingId: e.pendingId, trackId: e.trackId });
          });
          modal.querySelectorAll('.rel-amb').forEach((row) => {
            const sel = row.querySelector('[data-role="amb"]');
            const tid = sel && sel.value ? Number(sel.value) : null;
            if (tid) assignments.push({ pendingId: Number(row.dataset.pending), trackId: tid });
          });
          if (!assignments.length) {
            toast('请先为歧义项选择要关联的曲目，或直接取消', 'info');
            return;
          }
          btn.disabled = true;
          try {
            const res = await api.relinkApply(Number(playlistId), assignments);
            close();
            await refreshLibraryLight();
            toast(`已重新定位 ${res.resolved} 首${res.failed ? `，${res.failed} 首未成功` : ''}`, 'ok');
            render();
          } catch (e) {
            toast(e.message, 'err');
            btn.disabled = false;
          }
        });
      },
    }
  );
}

async function pasteLyricsFlow() {
  const track = S.player.current;
  if (!track) return;
  const text = await promptDialog({
    title: '粘贴歌词',
    desc: '支持带时间轴的 LRC（[00:12.30]歌词）或纯文本。只保存在本机，不会修改音频文件。',
    placeholder: '[00:04.50]故事的小黄花\n[00:08.12]从出生那年就飘着',
    okText: '保存歌词',
    multiline: true,
    mono: true,
  });
  if (!text) return;
  try {
    const doc = await api.saveManualLyrics(track.id, text);
    S.lyricsCache.set(track.id, doc);
    toast('歌词已保存', 'ok');
    if (S.route.view === 'listen') renderLyricsPanelOnly();
  } catch (e) {
    toast(e.message, 'err');
  }
}

// ---------------------------------------------------------------------------- settings / folders / scanning

async function addFolderFlow() {
  const folder = await api.pickFolder();
  if (!folder) return;
  try {
    S.roots = await api.addRoot(folder);
    toast('文件夹已添加，开始扫描…', 'ok');
    await startScan();
  } catch (e) {
    toast(e.message, 'err');
  }
}

async function startScan() {
  S.scan = { phase: 'scanning', processed: 0, totalFound: 0, added: 0, updated: 0, skipped: 0, missing: 0, current: '', elapsedMs: 0, message: '正在准备扫描…' };
  renderScanHud();
  try {
    await api.scan();
  } catch (e) {
    S.scan = null;
    renderScanHud();
    toast(e.message, 'err');
  }
}

function onScanProgress(p) {
  S.scan = p;
  if (p.phase === 'done') {
    const empty = !p.totalFound;
    if (empty) {
      toast(p.message || '没有在所选文件夹中找到音频文件', 'warn', 6000);
    } else {
      toast(`扫描完成：新增 ${p.added} 首，更新 ${p.updated} 首，共 ${p.totalFound} 个音频文件`, 'ok', 3800);
    }
    renderScanHud();
    const doneRef = p;
    setTimeout(() => {
      if (S.scan === doneRef) {
        S.scan = null;
        renderScanHud();
      }
    }, empty ? 6000 : 1800);
  } else {
    renderScanHud();
  }
}

// 只就地更新数值与文本，不重建节点：重建会让进场动画和 spinner 动画重播，看起来一闪一闪。
function setHudText(el, text) {
  if (el && el.textContent !== text) el.textContent = text;
}

function renderScanHud() {
  let el = $('scanHud');
  if (!S.scan) {
    el?.remove();
    return;
  }
  const p = S.scan;
  const pct = p.totalFound > 0 ? Math.min(100, Math.round((p.processed / p.totalFound) * 100)) : p.phase === 'done' ? 100 : 6;
  const done = p.phase === 'done';
  const empty = done && !p.totalFound;
  const err = p.phase === 'error' || p.phase === 'cancelled' || empty;
  const title = empty ? '没有找到音频文件' : err ? (p.phase === 'error' ? '扫描遇到问题' : '扫描已取消') : done ? '扫描完成' : '正在整理曲库…';
  const fileName = p.current ? String(p.current).split(/[\\/]/).pop() : '';
  const showMessage = !!p.message && (done || err);
  const showFile = !showMessage && !done && fileName;
  const state = empty ? 'warn' : err ? 'error' : '';

  if (!el) {
    $('layer').insertAdjacentHTML('beforeend', `<div class="scan-hud" id="scanHud" role="status">
      <div class="sh-top"><span class="sh-ic"></span><span class="sh-title"></span><span style="flex:1"></span><button class="icon-btn sh-close" data-action="close-scan-hud" style="width:24px;height:24px" title="关闭">${icon('x', 14)}</button></div>
      <div class="sh-file"></div>
      <div class="sh-bar"><div class="sh-fill"></div></div>
      <div class="sh-stats"><span class="sh-left"></span><span class="sh-right"></span></div>
    </div>`);
    el = $('scanHud');
  }
  el.className = `scan-hud${state ? ' ' + state : ''}`;
  const ic = el.querySelector('.sh-ic');
  const icKey = done && !empty ? 'check' : err ? 'info' : 'spin';
  if (ic.dataset.k !== icKey) {
    ic.dataset.k = icKey;
    ic.innerHTML = icKey === 'spin' ? '<span class="spinner"></span>' : icon(icKey, 16);
  }
  setHudText(el.querySelector('.sh-title'), title);
  el.querySelector('.sh-close').style.display = err ? '' : 'none';
  const fileEl = el.querySelector('.sh-file');
  const fileText = showMessage ? p.message : showFile ? fileName : '';
  setHudText(fileEl, fileText);
  fileEl.classList.toggle('wrap', showMessage);
  fileEl.style.display = fileText ? '' : 'none';
  el.querySelector('.sh-fill').style.width = `${pct}%`;
  setHudText(el.querySelector('.sh-left'), `${p.processed} / ${p.totalFound} 个文件`);
  setHudText(el.querySelector('.sh-right'), `新增 ${p.added} · 更新 ${p.updated} · 跳过 ${p.skipped}`);
}

async function toggleOnlineLyricsFlow() {
  const currentlyOn = S.settings.online_lyrics_enabled === '1';
  if (!currentlyOn) {
    const ok = await confirmDialog({
      title: '开启在线查找歌词？',
      desc: '播放到本地（内嵌、同目录 .lrc / .krc）没有歌词的歌曲时，Amber 会在后台同时向 QQ 音乐、酷狗、网易云音乐、LRCLIB 查询并采用最先匹配到的结果。只发送：曲名、艺人、专辑、时长；不发送音频文件、账号、Cookie 或设备标识。歌词只缓存在本机、不改源文件。QQ 音乐、酷狗与网易云音乐为非官方接口，可能随时失效，可随时在这里关闭。',
      okText: '同意并开启',
    });
    if (!ok) return;
  }
  try {
    const next = currentlyOn ? '0' : '1';
    await api.setSetting('online_lyrics_enabled', next);
    S.settings.online_lyrics_enabled = next;
    toast(next === '1' ? '已开启在线查找歌词' : '已关闭在线查找歌词', 'ok');
    if (S.route.view === 'settings') render();
  } catch (e) {
    toast(e.message, 'err');
  }
}

async function toggleProFlow() {
  try {
    const next = !S.pro;
    await api.setSetting('pro_mode', next ? '1' : '0');
    S.settings.pro_mode = next ? '1' : '0';
    applySettingsToBody();
    renderSidebar();
    renderTopbar();
    if (S.route.view === 'pro' && !next) nav('albums');
    else if (S.route.view === 'settings' || S.route.view === 'pro') render();
    toast(next ? '已进入专业模式' : '已退出专业模式', 'info', 1800);
  } catch (e) {
    toast(e.message, 'err');
  }
}

async function toggleReduceMotionFlow() {
  const next = S.settings.reduce_motion === '1' ? '0' : '1';
  try {
    await api.setSetting('reduce_motion', next);
    S.settings.reduce_motion = next;
    applySettingsToBody();
    if (S.route.view === 'settings') render();
  } catch (e) {
    toast(e.message, 'err');
  }
}

async function removeRootFlow(path) {
  const ok = await confirmDialog({
    title: '从曲库移除此文件夹？',
    desc: `只会从 Amber 的索引里移除“${path}”下的曲目，不会删除磁盘上的任何文件。该文件夹里的歌单条目与喜欢状态会一并清理。`,
    okText: '从索引移除',
    danger: true,
  });
  if (!ok) return;
  try {
    await api.removeRoot(path);
    await refreshLibraryData();
    toast('已从索引移除，磁盘文件未受影响', 'ok');
    render();
  } catch (e) {
    toast(e.message, 'err');
  }
}

// ---------------------------------------------------------------------------- welcome

function maybeShowWelcome() {
  const onboarded = S.settings.onboarded === '1';
  if (!onboarded && !(S.stats?.trackCount > 0)) showWelcome();
}

function showWelcome() {
  if ($('welcome')) return;
  const html = `<div class="welcome" id="welcome">
    <div class="welcome-inner">
      <div>
        <div class="welcome-brand">
          <div class="brand-gem">${GEM_SVG}</div>
          <div><div class="brand-name">琥珀</div><div class="brand-sub">AMBER · 本地音乐播放器</div></div>
        </div>
        <h1>把音乐，<br/><em>留成琥珀。</em></h1>
        <p class="lead">离线优先、为收藏而生的桌面音乐播放器。没有账号、没有广告、没有下架——你的曲库、歌词和聆听，都只属于你。</p>
        <div class="welcome-points">
          <div class="welcome-point">${icon('folder', 18)}<span><b>选一个音乐文件夹</b>，曲库、专辑墙和索引会自动建好</span></div>
          <div class="welcome-point">${icon('lyrics', 18)}<span><b>本地 .lrc / .krc 歌词优先</b>，需要时再按需在线查找</span></div>
          <div class="welcome-point">${icon('lock', 18)}<span><b>只读打开音频文件</b>，不修改、不删除、不上传</span></div>
        </div>
      </div>
      <div class="welcome-panel">
        <h2>从你的音乐文件夹开始</h2>
        <p class="wp-desc">支持 MP3 / FLAC / WAV / M4A / OGG 等格式。扫描只读取标签与封面，不会移动或改动文件。</p>
        <button class="btn primary lg welcome-folder-btn" data-action="welcome-pick">${icon('folder', 19)} 选择音乐文件夹</button>
        <label class="welcome-check">
          <input type="checkbox" id="welcomeOnline" checked />
          <div>
            <div class="wc-title">播放时自动在线查找缺失歌词</div>
            <div class="wc-desc">只发送曲名、艺人、专辑、时长（不发送文件、账号或设备标识）。来源：QQ 音乐 / 酷狗 / 网易云音乐 / LRCLIB；前三者为非官方接口。只写入本地缓存、不改源文件，可随时在设置中关闭。</div>
          </div>
        </label>
        <button class="welcome-later" data-action="welcome-skip">先不用，直接进入</button>
        <div class="welcome-foot">Amber v0.1 · 完全免费 · 无广告 · 无内购</div>
      </div>
    </div>
  </div>`;
  $('layer').insertAdjacentHTML('beforeend', html);
}

async function onWelcomePick() {
  const online = !!$('welcomeOnline')?.checked;
  const folder = await api.pickFolder();
  if (!folder) return;
  try {
    await api.addRoot(folder);
    await api.setSetting('online_lyrics_enabled', online ? '1' : '0');
    await api.setSetting('onboarded', '1');
    S.settings.online_lyrics_enabled = online ? '1' : '0';
    S.settings.onboarded = '1';
    $('welcome')?.remove();
    await refreshLibraryData();
    nav('albums');
    await startScan();
  } catch (e) {
    toast(e.message, 'err');
  }
}

async function onWelcomeSkip() {
  const online = !!$('welcomeOnline')?.checked;
  try {
    await api.setSetting('online_lyrics_enabled', online ? '1' : '0');
    await api.setSetting('onboarded', '1');
    S.settings.online_lyrics_enabled = online ? '1' : '0';
    S.settings.onboarded = '1';
  } catch (e) {
    console.warn(e);
  }
  $('welcome')?.remove();
  renderSidebar();
}

// ---------------------------------------------------------------------------- events

async function registerBackendEvents() {
  try {
    await api.listen('player:track', () => {
      refreshPlayer();
    });
    await api.listen('player:state', () => {
      refreshPlayer();
    });
    await api.listen('scan:progress', (e) => {
      if (e?.payload) onScanProgress(e.payload);
    });
    await api.listen('library:changed', async () => {
      try {
        await refreshLibraryData();
        renderSidebar();
        const v = S.route.view;
        if (['albums', 'artists', 'songs', 'genres', 'playlists', 'doctor', 'settings', 'liked', 'recent', 'top', 'album', 'artist', 'playlist', 'pro'].includes(v)) {
          await render();
        }
      } catch (err) {
        console.warn('library:changed', err);
      }
    });
    // Drag playlist list files (M3U8 / M3U / JSON / CSV) into the window to import.
    const toggleDropOverlay = (on) => {
      let el = document.getElementById('dropOverlay');
      if (on) {
        if (!el) {
          el = document.createElement('div');
          el.id = 'dropOverlay';
          el.className = 'drop-overlay';
          el.innerHTML = `<div class="drop-card">${icon('import', 36)}<div class="drop-title">松开以导入歌单</div><div class="drop-sub">支持 M3U8 / M3U / JSON / CSV（TXT 仅供阅读，不能导入）</div></div>`;
          document.body.appendChild(el);
        }
      } else if (el) {
        el.remove();
      }
    };
    await api.listen('tauri://drag-enter', () => toggleDropOverlay(true));
    await api.listen('tauri://drag-over', () => toggleDropOverlay(true));
    await api.listen('tauri://drag-leave', () => toggleDropOverlay(false));
    await api.listen('tauri://drag-drop', async (e) => {
      toggleDropOverlay(false);
      const paths = e?.payload?.paths || [];
      if (!paths.length) return;
      const files = paths.filter((p) => /\.(m3u8?|json|csv|txt)$/i.test(p));
      if (!files.length) {
        toast('只支持拖入 M3U8 / M3U / JSON / CSV 歌单文件', 'info');
        return;
      }
      await openImportFlow(files);
    });
  } catch (e) {
    console.warn('event registration failed', e);
  }
}

let seekDrag = null;

function bindGlobalEvents() {
  window.addEventListener('popstate', onPopState);

  // Never show the WebView's built-in browser menu (back / refresh / print / inspect) inside the app.
  window.addEventListener('contextmenu', (e) => {
    if (e.target.closest && e.target.closest('input, textarea, [contenteditable="true"]')) {
      closeCtxMenu();
      return; // keep the native editing menu for text fields
    }
    e.preventDefault();
    const row = e.target.closest && e.target.closest('tr[data-track-id], .sr-row[data-track-id], .q-row[data-track-id]');
    if (!row) {
      closeCtxMenu();
      return;
    }
    const trackId = Number(row.dataset.trackId);
    const inTable = row.matches('.track-table tbody tr[data-track-id]');
    let selectedIds = [trackId];
    if (inTable) {
      const ctx = row.dataset.ctx || '';
      if (S.selection.ctx !== ctx || !S.selection.ids.has(trackId)) selectOnlyRow(row);
      selectedIds = selectedTrackIds();
      if (!selectedIds.length) selectedIds = [trackId];
    }
    openTrackContextMenu({
      trackId,
      ctxKey: row.dataset.ctx || null,
      index: Number(row.dataset.index || 0),
      playlistId: row.dataset.pl ? Number(row.dataset.pl) : null,
      selectedIds,
      x: e.clientX,
      y: e.clientY,
    });
  });

  window.addEventListener(
    'scroll',
    (e) => {
      if (ctxMenuEl && !(e.target instanceof Element && e.target.closest('.ctx-menu'))) closeCtxMenu();
    },
    true
  );
  window.addEventListener('resize', () => closeCtxMenu());
  window.addEventListener('blur', () => closeCtxMenu());

  // Single click selects a row; double click plays it. Keyboard modifiers extend the selection.
  const rowOf = (target) => (target && target.closest ? target.closest('#view .track-table tbody tr[data-track-id]') : null);
  const fromRowControl = (target) => !!(target && target.closest && target.closest('button, a, input, select, textarea'));
  document.addEventListener('click', (e) => {
    if (ctxMenuEl && !e.target.closest('.ctx-menu')) closeCtxMenu();
    if (S.modeMenuOpen && !e.target.closest('.mode-wrap')) {
      S.modeMenuOpen = false;
      renderPlaybar();
    }
    const row = rowOf(e.target);
    if (row && !fromRowControl(e.target)) {
      selectRowFromClick(row, e);
      return;
    }
    const el = e.target.closest('[data-action]');
    if (!el) return;
    handleAction(el.dataset.action, el, e);
  });

  document.addEventListener('dblclick', (e) => {
    const row = rowOf(e.target);
    if (!row || fromRowControl(e.target)) return;
    const ctx = row.dataset.ctx;
    if (!ctx) return;
    playContext(ctx, Number(row.dataset.index || 0));
  });

  document.addEventListener('change', (e) => {
    if (e.target.matches('.sort-select')) {
      S.songs.sort = e.target.value;
      S.songs.limit = 300;
      render();
    }
  });

  document.addEventListener('input', (e) => {
    if (e.target.matches('.vol-slider')) {
      const v = parseFloat(e.target.value);
      e.target.style.setProperty('--vol', `${v * 100}%`);
      if (v > 0) S.lastVolume = v;
      api.setVolume(v).catch(() => {});
      return;
    }
    if (e.target.id === 'songsFilterInput') {
      setSongsFilter(e.target.value);
      return;
    }
    if (e.target.matches('.list-filter-input')) applyDomFilter(e.target);
  });

  // Seekbar dragging
  document.addEventListener('pointerdown', (e) => {
    const bar = e.target.closest('.seekbar');
    if (!bar || bar.classList.contains('disabled') || !S.player.current) return;
    seekDrag = { bar, ms: S.player.positionMs || 0 };
    bar.classList.add('dragging');
    try {
      bar.setPointerCapture(e.pointerId);
    } catch {}
    seekFromEvent(e);
    e.preventDefault();
  });
  document.addEventListener('pointermove', (e) => {
    if (seekDrag) seekFromEvent(e);
  });
  const endSeek = async (e) => {
    if (!seekDrag) return;
    const bar = seekDrag.bar;
    const ms = seekDrag.ms;
    bar.classList.remove('dragging');
    seekDrag = null;
    S.dragPosMs = null;
    try {
      await api.seek(ms);
      await refreshPlayer();
    } catch {}
  };
  document.addEventListener('pointerup', endSeek);
  document.addEventListener('pointercancel', endSeek);

  document.addEventListener('keydown', (e) => {
    const t = e.target;
    const editing = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
    // Filter boxes: Esc clears (then blurs), Enter plays from the first match.
    if (t && e.key === 'Escape') {
      if (t.id === 'songsFilterInput') {
        e.preventDefault();
        if (t.value) {
          t.value = '';
          setSongsFilter('', { immediate: true });
        } else {
          t.blur();
        }
        return;
      }
      if (t.classList && t.classList.contains('list-filter-input')) {
        e.preventDefault();
        if (t.value) {
          t.value = '';
          applyDomFilter(t);
        } else {
          t.blur();
        }
        return;
      }
    }
    if (t && e.key === 'Enter') {
      if (t.id === 'songsFilterInput') {
        e.preventDefault();
        const ctx = songsCtxKey();
        const run = async () => {
          if (songsFilterTimer) {
            clearTimeout(songsFilterTimer);
            songsFilterTimer = null;
            await refreshSongsList();
          }
          if ((S.contexts[ctx] || []).length) playContext(ctx, 0);
        };
        run().catch(() => {});
        return;
      }
      if (t.classList && t.classList.contains('list-filter-input')) {
        e.preventDefault();
        const row = t.closest('.track-list')?.querySelector('tbody tr[data-track-id]:not([hidden])');
        if (row) playContext(row.dataset.ctx, Number(row.dataset.index || 0));
        return;
      }
    }
    if (e.key === 'Escape') {
      if (ctxMenuEl) {
        closeCtxMenu();
        return;
      }
      if (S.modeMenuOpen) {
        S.modeMenuOpen = false;
        renderPlaybar();
        return;
      }
      if (queueOpen) {
        closeQueuePanel();
        return;
      }
      if (hasOpenModal()) {
        closeTopModal();
        return;
      }
      if (S.selection.ids.size) {
        clearSelection();
        return;
      }
      if (editing) t.blur();
      return;
    }
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      focusSongsFilter().catch(() => {});
      return;
    }
    if (mod && e.key.toLowerCase() === 'l') {
      e.preventDefault();
      nav('listen');
      return;
    }
    if (mod && e.key.toLowerCase() === 'o') {
      e.preventDefault();
      addFolderFlow();
      return;
    }
    if (mod && e.key.toLowerCase() === 'e') {
      if (!editing && !hasOpenModal() && S.route.view === 'playlist') {
        e.preventDefault();
        openExportModal({ playlistId: Number(S.route.params.id) });
      }
      return;
    }
    if (editing || hasOpenModal()) return;
    if (mod && e.key.toLowerCase() === 'a') {
      if (tableRows().length) {
        e.preventDefault();
        selectAllRows(true);
      }
      return;
    }
    if (e.key === ' ' || e.code === 'Space') {
      e.preventDefault();
      api.toggle().catch(() => {});
      return;
    }
    if (e.key === 'ArrowLeft' && S.player.current) {
      e.preventDefault();
      api.seek(Math.max(0, (S.player.positionMs || 0) - 5000)).catch(() => {});
      return;
    }
    if (e.key === 'ArrowRight' && S.player.current) {
      e.preventDefault();
      api.seek(Math.min(S.player.durationMs || 0, (S.player.positionMs || 0) + 5000)).catch(() => {});
    }
  });
}

function seekFromEvent(e) {
  if (!seekDrag) return;
  const bar = seekDrag.bar;
  const rect = bar.getBoundingClientRect();
  const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / Math.max(1, rect.width)));
  const dur = S.player.durationMs || 0;
  const ms = Math.round(ratio * dur);
  seekDrag.ms = ms;
  const fill = bar.querySelector('.sb-fill');
  const thumb = bar.querySelector('.sb-thumb');
  if (fill) fill.style.width = `${ratio * 100}%`;
  if (thumb) thumb.style.left = `${ratio * 100}%`;
  const wrap = bar.closest('.pb-progress, .np-seek');
  if (wrap) {
    const cur = wrap.querySelector('.time.cur');
    if (cur) cur.textContent = fmtTime(ms);
  }
  S.dragPosMs = ms;
  syncLyrics();
}

async function handleAction(action, el, e) {
  const d = el.dataset;
  try {
    switch (action) {
      case 'nav':
        nav(d.nav);
        break;
      case 'open-listen':
        nav('listen');
        break;
      case 'back':
        if (history.length > 1) history.back();
        else nav('albums');
        break;
      case 'reload':
        render();
        break;
      case 'open-album':
        nav('album', { album: d.album, artist: d.artist });
        break;
      case 'open-artist':
        nav('artist', { name: d.name });
        break;
      case 'open-genre':
        nav('songs', { genre: d.genre });
        break;
      case 'open-genres':
        nav('genres');
        break;
      case 'open-playlist':
        nav('playlist', { id: Number(d.id) });
        break;
      case 'open-pro':
        nav('pro');
        break;
      case 'search':
        focusSongsFilter().catch(() => {});
        break;
      case 'songs-filter-clear': {
        const input = document.getElementById('songsFilterInput');
        if (input) {
          input.value = '';
          setSongsFilter('', { immediate: true });
          input.focus();
        }
        break;
      }
      case 'list-filter-clear': {
        const input = el.closest('.track-list')?.querySelector('.list-filter-input');
        if (input) {
          input.value = '';
          applyDomFilter(input);
          input.focus();
        }
        break;
      }
      case 'toggle':
        await api.toggle();
        await refreshPlayer();
        break;
      case 'next':
        await api.next();
        await refreshPlayer();
        break;
      case 'prev':
        await api.prev();
        await refreshPlayer();
        break;
      case 'open-mode-menu':
        S.modeMenuOpen = !S.modeMenuOpen;
        renderPlaybar();
        break;
      case 'set-mode': {
        const mode = d.mode;
        S.modeMenuOpen = false;
        renderPlaybar();
        try {
          await api.setMode(mode);
          await refreshPlayer();
        } catch (err) {
          toast(err.message, 'err');
        }
        break;
      }
      case 'toggle-mute': {
        const v = (S.player.volume ?? 0.8) > 0 ? 0 : S.lastVolume || 0.8;
        await api.setVolume(v);
        await refreshPlayer();
        break;
      }
      case 'toggle-pro':
        await toggleProFlow();
        break;
      case 'toggle-reduce-motion':
        await toggleReduceMotionFlow();
        break;
      case 'toggle-online':
        await toggleOnlineLyricsFlow();
        break;
      case 'toggle-artist-images': {
        const next = !artistImagesEnabled();
        try {
          await api.setSetting('online_artist_images', next ? '1' : '0');
          S.settings.online_artist_images = next ? '1' : '0';
          toast(next ? '已开启自动获取歌手照片' : '已关闭自动获取歌手照片，已有照片仍会显示', 'ok');
          if (S.route.view === 'settings') render();
        } catch (e) {
          toast(e.message, 'err');
        }
        break;
      }
      case 'clear-lyrics-cache': {
        const ok = await confirmDialog({ title: '清空歌词缓存？', desc: '在线查找与手动导入的歌词缓存会被清除，本地 .lrc / .krc 文件和内嵌歌词不受影响。下次播放时会重新查询。', okText: '清空缓存' });
        if (!ok) break;
        const n = await api.clearLyricsCache();
        S.lyricsCache.clear();
        toast(`已清空 ${n} 条歌词缓存`, 'ok');
        break;
      }
      case 'sel-all':
        selectAllRows();
        break;
      case 'play-ctx':
        playContext(d.ctx, Number(d.start || 0));
        break;
      case 'play-index': {
        const idx = Number(d.index);
        await api.playIndex(idx);
        closeQueuePanel();
        await refreshPlayer();
        break;
      }
      case 'like':
        await toggleLike(Number(d.id));
        break;
      case 'like-current': {
        const cur = S.player.current;
        if (cur) await toggleLike(cur.id);
        break;
      }
      case 'add-pl':
        openAddToPlaylist([Number(d.id)]);
        break;
      case 'add-pl-current': {
        const cur = S.player.current;
        if (cur) openAddToPlaylist([cur.id]);
        break;
      }
      case 'add-pl-many': {
        const ids = (d.ids || '').split(',').map(Number).filter(Boolean);
        openAddToPlaylist(ids);
        break;
      }
      case 'open-queue':
        if (queueOpen) closeQueuePanel();
        else await openQueuePanel();
        break;
      case 'close-queue':
        closeQueuePanel();
        break;
      case 'close-scan-hud':
        S.scan = null;
        renderScanHud();
        break;
      case 'new-playlist':
        await newPlaylistFlow();
        break;
      case 'rename-playlist':
        await renamePlaylistFlow(Number(d.id), d.name);
        break;
      case 'delete-playlist':
        await deletePlaylistFlow(Number(d.id), d.name);
        break;
      case 'import-playlist':
        await openImportFlow();
        break;
      case 'export-playlist':
        await openExportModal({ playlistId: Number(d.id), name: d.name });
        break;
      case 'relink-open':
        await openRelinkModal(Number(d.id));
        break;
      case 'pending-remove': {
        const pid = Number(d.id);
        try {
          await api.removePendingItem(pid);
          await refreshLibraryLight();
          toast('已移除待定位占位', 'info', 1800);
          render();
        } catch (e) {
          toast(e.message, 'err');
        }
        break;
      }
      case 'remove-from-playlist': {
        const pid = Number(d.playlist);
        const tid = Number(d.id);
        await api.removeFromPlaylist(pid, tid);
        await refreshLibraryLight();
        toast('已从歌单移除（文件与收藏不受影响）', 'info', 2000);
        render();
        break;
      }
      case 'pl-move-up':
      case 'pl-move-down': {
        const pid = Number(d.playlist);
        const idx = Number(d.index);
        const key = `playlist:${pid}`;
        const ids = [...(S.contexts[key] || [])];
        const swap = action === 'pl-move-up' ? idx - 1 : idx + 1;
        if (swap < 0 || swap >= ids.length) break;
        [ids[idx], ids[swap]] = [ids[swap], ids[idx]];
        await api.reorderPlaylist(pid, ids);
        render();
        break;
      }
      case 'refresh-lyrics': {
        const cur = S.player.current;
        if (!cur) break;
        ensureLyrics(cur, true);
        toast('正在重新查找歌词…', 'info', 1800);
        break;
      }
      case 'import-lyrics': {
        const cur = S.player.current;
        if (!cur) break;
        const file = await api.pickLyricFile();
        if (!file) break;
        const doc = await api.importLyrics(cur.id, file);
        S.lyricsCache.set(cur.id, doc);
        toast('歌词已导入', 'ok');
        if (S.route.view === 'listen') renderLyricsPanelOnly();
        break;
      }
      case 'paste-lyrics':
        await pasteLyricsFlow();
        break;
      case 'seek-line': {
        if (d.time === '' || d.time == null) break;
        const ms = Number(d.time);
        if (!Number.isFinite(ms)) break;
        await api.seek(ms);
        await refreshPlayer();
        break;
      }
      case 'toggle-sort-dir':
        S.songs.desc = !S.songs.desc;
        S.songs.limit = 300;
        render();
        break;
      case 'show-more-songs':
        S.songs.limit += 300;
        render();
        break;
      case 'scan':
        await startScan();
        break;
      case 'add-folder':
        await addFolderFlow();
        break;
      case 'remove-root':
        await removeRootFlow(d.path);
        break;
      case 'refresh-doctor':
        await refreshLibraryLight();
        toast('体检已更新', 'ok', 1600);
        render();
        break;
      case 'open-welcome':
        showWelcome();
        break;
      case 'welcome-pick':
        await onWelcomePick();
        break;
      case 'welcome-skip':
        await onWelcomeSkip();
        break;
      default:
        console.warn('unknown action', action);
    }
  } catch (err) {
    console.error('action failed', action, err);
    toast(err?.message || String(err), 'err');
  }
}

// ---------------------------------------------------------------------------- go

init().catch((e) => {
  console.error('Amber init failed', e);
  const view = document.getElementById('view');
  if (view) {
    view.innerHTML = `<div class="page">${emptyState({ ic: 'info', title: 'Amber 启动遇到问题', text: esc(e?.message || String(e)) + '<br/>请重新打开应用；如果问题持续，请检查安装是否完整。' })}</div>`;
  }
});
