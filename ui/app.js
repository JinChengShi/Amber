// Amber（琥珀）— frontend application (vanilla ES modules, no build step).

import { api } from './api.js';
import {
  icon,
  fxIcon,
  GEM_SVG,
  esc,
  fmtTime,
  fmtTotal,
  fmtBytes,
  fmtDate,
  fmtRelative,
  fmtSpec,
  fmtHz,
  shortOutput,
  sampleBits,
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
  doctorReport: null,
  doctorKind: null,
  doctorBatches: [],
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
    effect: 'off',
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
  songs: { sort: 'title', desc: false, limit: 300, genre: null, filter: '', tracks: [], menu: false },
  albumsFilter: '',
  artistsFilter: '',
  // 歌单详情渐进渲染：首屏 300 首，后续按批追加，避免 7000+ 首时整页重排卡顿
  plLimit: { id: 0, limit: 300 },
  plTracks: { id: 0, tracks: [] },
  assoc: null,
  unlockCache: null,
  unlockStatus: null,
  // 授权状态（离线激活码 / 试用期，由后端 license_status 返回）
  license: null,
  // 加密音乐解锁 / 导出页
  unlock: {
    files: [],
    selected: new Set(),
    filter: 'encrypted',
    destDir: '',
    format: 'original',
    ekey: '',
    busy: null,
    results: {},
    imports: {},
    importedIds: [],
  },
  // 标签编辑（MusicTag 风格）
  tagedit: {
    files: [],
    map: new Map(),
    selected: new Set(),
    active: '',
    filter: '',
    loading: false,
    saving: false,
  },
  // 精简模式（酷狗式迷你播放条）
  compact: { on: false, queue: false },
  // 桌面歌词窗口
  dlyrics: { enabled: false, on: false, style: {} },
  // 10 段图形均衡器（实时 DSP，配置由后端在音频线程外持久化）
  eq: { enabled: false, gains: Array(10).fill(0), preset: 'flat', presets: [], custom: [] },
  // 输出偏好：独占（WASAPI Exclusive）与采样率跟随
  outputPrefs: { exclusive: false, followRate: true },
};

// 皮肤：只换 token，不改布局。id 对应 styles.css 里 body[data-skin="…"] 的配色块。
const SKINS = [
  { id: 'amber', name: '琥珀暖金', desc: '默认 · 暖黑底与琥珀橙', bg: '#1a1412', panel: '#231b18', accent: '#e8a33d', ink: '#241507', text: '#f2e9de' },
  { id: 'midnight', name: '午夜靛蓝', desc: '低饱和靛蓝底 · 雾蓝柔光', bg: '#0d1119', panel: '#141924', accent: '#7c9cf2', ink: '#0a1128', text: '#e9edf6' },
  { id: 'forest', name: '松林晨雾', desc: '墨松冷杉底 · 玉青薄雾', bg: '#0c1311', panel: '#121c19', accent: '#63bfa0', ink: '#06201a', text: '#e7f0ec' },
  { id: 'kugou', name: '极夜翡翠', desc: '玄黑机壳 · 翡翠流光', bg: '#0d0f10', panel: '#141718', accent: '#2fc9a0', ink: '#041a15', text: '#edf1f1' },
  { id: 'sakura', name: '夜樱玫瑰', desc: '暖炭暗绯底 · 雾粉玫瑰', bg: '#161012', panel: '#201619', accent: '#ef8fa8', ink: '#2a0c15', text: '#f7ecee' },
  { id: 'graphite', name: '石墨银灰', desc: '冷灰金属底 · 银白高光', bg: '#101214', panel: '#181b1f', accent: '#d3dbe4', ink: '#14181d', text: '#eef1f4' },
];

function currentSkin() {
  return SKINS.find((s) => s.id === S.settings.skin) || SKINS[0];
}

// 曲库排序字段：[字段, 显示名, 首次选择该字段时的默认方向(是否降序)]。
// 再次点击当前已选字段会在升序 / 降序之间切换（酷狗式排序菜单）。
const SONG_SORTS = [
  ['title', '歌曲名', false],
  ['artist', '歌手', false],
  ['album', '专辑', false],
  ['added', '添加时间', true],
  ['duration', '时长', false],
  ['plays', '播放次数', true],
  ['path', '文件路径', false],
];

function currentSortInfo() {
  return SONG_SORTS.find((s) => s[0] === S.songs.sort) || SONG_SORTS[0];
}

function songsSortMenuHTML() {
  const cur = currentSortInfo();
  const dirLabel = S.songs.desc ? '降序' : '升序';
  const rows = SONG_SORTS.map(([id, label]) => {
    const on = id === cur[0];
    return `<button class="sort-item${on ? ' on' : ''}" role="menuitemradio" aria-checked="${on}" data-action="pick-sort" data-sort="${id}">
        <span class="sort-item-label">${label}</span>
        ${on ? `<span class="sort-item-dir">${icon(S.songs.desc ? 'down' : 'up', 13)}<span>${dirLabel}</span></span>` : ''}
      </button>`;
  }).join('');
  return `${rows}<div class="sort-hint">${icon('sparkle', 12)}<span>再次点击已选项切换升序 / 降序</span></div>`;
}

function closeSortMenu() {
  if (!S.songs.menu) return;
  S.songs.menu = false;
  document.querySelector('.sort-menu')?.remove();
  const btn = document.querySelector('.sort-btn');
  if (btn) {
    btn.classList.remove('open');
    btn.setAttribute('aria-expanded', 'false');
  }
}

function toggleSortMenu(btn) {
  if (S.songs.menu) {
    closeSortMenu();
    return;
  }
  const wrap = btn.closest('.sort-wrap');
  if (!wrap) return;
  S.songs.menu = true;
  btn.classList.add('open');
  btn.setAttribute('aria-expanded', 'true');
  wrap.insertAdjacentHTML('beforeend', `<div class="sort-menu" role="menu" aria-label="排序方式">${songsSortMenuHTML()}</div>`);
}

// 桌面歌词默认样式（与设置页「桌面歌词」一致；持久化在 settings 的同名键里）
const DLYRICS_DEFAULTS = {
  dlyrics_lines: '2',
  dlyrics_align: 'center',
  dlyrics_font: 'Microsoft YaHei',
  dlyrics_size: '36',
  dlyrics_color_played: '#ffe45c',
  dlyrics_color_unplayed: '#5ab4ff',
  dlyrics_border: '1',
  dlyrics_bold: '1',
  dlyrics_opacity: '0.92',
  dlyrics_locked: '0',
};
const DLYRICS_FONTS = [
  ['Microsoft YaHei', '微软雅黑'],
  ['Noto Sans SC', '思源黑体'],
  ['PingFang SC', '苹方'],
  ['SimHei', '黑体'],
  ['SimSun', '宋体'],
  ['KaiTi', '楷体'],
  ['YouYuan', '幼圆'],
  ['Segoe UI', 'Segoe UI'],
];
const DLYRICS_SIZES = [24, 28, 32, 36, 40, 44, 48, 52, 56, 64];

// 全局快捷键动作定义（顺序即设置页展示顺序）
const SHORTCUT_DEFS = [
  { action: 'toggle', label: '播放 / 暂停', icon: 'play', group: '播放控制' },
  { action: 'prev', label: '上一首', icon: 'prev', group: '播放控制' },
  { action: 'next', label: '下一首', icon: 'next', group: '播放控制' },
  { action: 'vol_up', label: '增大音量', icon: 'volume', group: '播放控制' },
  { action: 'vol_down', label: '减小音量', icon: 'volume', group: '播放控制' },
  { action: 'like', label: '添加喜欢', icon: 'heart', group: '其他' },
  { action: 'show_hide', label: '显示/隐藏音乐界面', icon: 'compact', group: '其他' },
  { action: 'dlyrics', label: '显示/隐藏桌面歌词', icon: 'monitorLyrics', group: '其他' },
];
// 默认使用 Ctrl+Alt+Shift 组合：常见输入法 / 聊天软件已大量占用 Ctrl+Alt+字母与方向键。
const SHORTCUT_DEFAULTS = {
  toggle: 'Ctrl+Alt+Shift+Space',
  prev: 'Ctrl+Alt+Shift+Left',
  next: 'Ctrl+Alt+Shift+Right',
  vol_up: 'Ctrl+Alt+Shift+Up',
  vol_down: 'Ctrl+Alt+Shift+Down',
  like: 'Ctrl+Alt+Shift+V',
  show_hide: 'Ctrl+Alt+Shift+Q',
  dlyrics: 'Ctrl+Alt+Shift+W',
};
const SHORTCUT_LOCAL = [
  { label: '快退', keys: 'Ctrl + Left', desc: '仅在客户端内生效' },
  { label: '快进', keys: 'Ctrl + Right', desc: '仅在客户端内生效' },
];

// 设置页分区（参考 QQ 音乐的设置标签栏）
const SETTINGS_TABS = [
  ['general', '常规设置', 'settings'],
  ['license', '授权激活', 'key'],
  ['skin', '皮肤', 'palette'],
  ['dlyrics', '桌面歌词', 'monitorLyrics'],
  ['shortcuts', '快捷键', 'keyboard'],
  ['network', '歌词与联网', 'wifi'],
  ['about', '关于', 'info'],
];

// 给设置页 / 全局快捷键使用的运行时状态
S.settingsTab = 'general';
S.shortcuts = { config: {}, status: {}, recording: null };
S.dlyrics = { enabled: false, style: {} };

let dlPushAt = 0;

function dlyricsConfig() {
  const s = S.settings || {};
  const pick = (k) => {
    const v = s[k];
    return v === undefined || v === null || v === '' ? DLYRICS_DEFAULTS[k] : String(v);
  };
  const clampNum = (v, lo, hi, fb) => {
    const n = Number(v);
    return Number.isFinite(n) ? Math.max(lo, Math.min(hi, n)) : fb;
  };
  const size = Math.round(clampNum(pick('dlyrics_size'), 18, 84, 36));
  const align = ['left', 'center', 'right'].includes(pick('dlyrics_align')) ? pick('dlyrics_align') : 'center';
  const font = DLYRICS_FONTS.some(([id]) => id === pick('dlyrics_font')) ? pick('dlyrics_font') : 'Microsoft YaHei';
  return {
    lines: pick('dlyrics_lines') === '1' ? 1 : 2,
    align,
    font,
    size,
    played: /^#[0-9a-f]{6}$/i.test(pick('dlyrics_color_played')) ? pick('dlyrics_color_played') : DLYRICS_DEFAULTS.dlyrics_color_played,
    unplayed: /^#[0-9a-f]{6}$/i.test(pick('dlyrics_color_unplayed')) ? pick('dlyrics_color_unplayed') : DLYRICS_DEFAULTS.dlyrics_color_unplayed,
    border: pick('dlyrics_border') === '1',
    bold: pick('dlyrics_bold') === '1',
    opacity: clampNum(pick('dlyrics_opacity'), 0.15, 1, 0.92),
    locked: pick('dlyrics_locked') === '1',
  };
}

function dlyricsHeight(cfg) {
  return cfg.lines === 1 ? Math.round(cfg.size * 1.45 + 46) : Math.round(cfg.size * 2.85 + 62);
}

function loadShortcutsConfig() {
  const raw = S.settings.shortcuts_config;
  let parsed = {};
  if (raw) {
    try {
      const obj = JSON.parse(raw);
      if (obj && typeof obj === 'object') parsed = obj;
    } catch {
      parsed = {};
    }
  }
  const cfg = {};
  for (const def of SHORTCUT_DEFS) {
    const v = parsed[def.action];
    cfg[def.action] = typeof v === 'string' ? v : SHORTCUT_DEFAULTS[def.action];
  }
  S.shortcuts.config = cfg;
}

function shortcutsEnabled() {
  return (S.settings || {}).shortcuts_enabled !== '0';
}

function shortcutsDuplicateMap() {
  const seen = new Map();
  const dups = new Set();
  for (const def of SHORTCUT_DEFS) {
    const acc = (S.shortcuts.config[def.action] || '').trim().toLowerCase();
    if (!acc) continue;
    if (seen.has(acc)) {
      dups.add(def.action);
      dups.add(seen.get(acc));
    } else seen.set(acc, def.action);
  }
  return dups;
}

async function syncGlobalShortcuts() {
  const enabled = shortcutsEnabled();
  const bindings = SHORTCUT_DEFS.map((d) => ({ action: d.action, accelerator: S.shortcuts.config[d.action] || '' }));
  try {
    const res = await api.applyGlobalShortcuts(enabled, bindings);
    const map = {};
    for (const r of res || []) map[r.action] = r;
    S.shortcuts.status = map;
  } catch (e) {
    console.warn('global shortcuts apply failed', e);
  }
}

async function persistShortcuts() {
  try {
    await api.setSetting('shortcuts_config', JSON.stringify(S.shortcuts.config));
    S.settings.shortcuts_config = JSON.stringify(S.shortcuts.config);
  } catch (e) {
    toast(e.message, 'err');
  }
}

function shortcutStatus(action) {
  if (!shortcutsEnabled()) return { cls: 'off', text: '未启用', title: '全局快捷键已关闭' };
  const dups = shortcutsDuplicateMap();
  if (dups.has(action)) return { cls: 'bad', text: '冲突', title: '与其他动作使用了相同的快捷键' };
  const r = S.shortcuts.status?.[action];
  if (!r) return { cls: 'off', text: '检查中', title: '正在检查快捷键状态' };
  if (r.ok) return { cls: 'ok', text: '正常', title: '已注册，应用在后台或最小化时也生效' };
  const err = r.error || '无法注册';
  if (err === 'disabled') return { cls: 'off', text: '未启用', title: '全局快捷键已关闭' };
  return { cls: 'bad', text: '冲突', title: err };
}

function formatAccelerator(acc) {
  if (!acc) return '未设置';
  const map = { Left: '←', Right: '→', Up: '↑', Down: '↓', Space: 'Space' };
  return acc
    .split('+')
    .map((p) => map[p] || p)
    .join(' + ');
}

/** True when either the floating desktop lyrics or the taskbar lyrics strip is visible. */
function lyricsOverlayActive() {
  return !!S.dlyrics?.enabled || S.settings?.taskbar_lyrics_enabled === '1';
}

function buildLyricsPayload() {
  const p = S.player || {};
  const t = p.current;
  const cfg = dlyricsConfig();
  let lines = [];
  let synced = false;
  let empty = '';
  if (!t) {
    empty = '琥珀音乐 · 桌面歌词';
  } else {
    const doc = S.lyricsCache.get(t.id);
    if (!doc) {
      empty = S.lyricsLoading.has(t.id) ? '歌词加载中…' : '正在准备歌词…';
    } else {
      const raw = (doc.lines || []).filter((l) => l && l.text);
      synced = doc.kind === 'synced' && raw.some((l) => l.timeMs > 0);
      if (synced) lines = raw.filter((l) => l.timeMs > 0).map((l) => ({ t: l.timeMs, text: l.text }));
      else lines = raw.map((l) => ({ t: 0, text: l.text }));
      if (!lines.length) empty = `${t.title} - ${t.artist} · 暂无歌词`;
    }
  }
  return {
    style: { ...cfg, clickThrough: cfg.locked, accent: currentSkin().accent },
    title: t?.title || '',
    artist: t?.artist || '',
    liked: t ? S.liked.has(t.id) : false,
    playing: p.status === 'playing',
    synced,
    lines,
    positionMs: p.positionMs || 0,
    durationMs: p.durationMs || 0,
    empty,
  };
}

function pushDesktopLyrics(force = false) {
  const wantDl = !!S.dlyrics?.enabled;
  const wantTb = S.settings?.taskbar_lyrics_enabled === '1';
  if (!wantDl && !wantTb) return;
  const now = performance.now();
  if (!force && now - dlPushAt < 380) return;
  dlPushAt = now;
  // A restored paused session (or turning an overlay on later) may have a current track whose
  // lyrics were never requested: fetch them here so the strip does not stay on 「正在准备歌词…」.
  const cur = S.player?.current;
  if (cur && !S.lyricsCache.has(cur.id) && !S.lyricsLoading.has(cur.id)) ensureLyrics(cur);
  const payload = buildLyricsPayload();
  if (wantDl) api.emit('dlyrics:state', payload).catch(() => {});
  if (wantTb) api.emit('taskbar:state', payload).catch(() => {});
}

async function setTaskbarLyrics(on) {
  try {
    if (on) await api.taskbarLyricsShow();
    else await api.taskbarLyricsHide();
    S.settings.taskbar_lyrics_enabled = on ? '1' : '0';
    await api.setSetting('taskbar_lyrics_enabled', on ? '1' : '0');
    if (on) pushDesktopLyrics(true);
    rerenderSettingsPane();
    toast(on ? '任务栏歌词已开启（任务栏图标左侧，可按住拖动）' : '任务栏歌词已关闭', 'ok', 2200);
  } catch (e) {
    toast(e?.message || String(e), 'err');
  }
}

async function applyDlyricsWindow() {
  if (!S.dlyrics?.enabled) return;
  const cfg = dlyricsConfig();
  try {
    await api.dlyricsSetHeight(dlyricsHeight(cfg));
    await api.dlyricsSetClickThrough(cfg.locked);
  } catch {}
}

async function syncDlyricsOpen(open) {
  const changed = S.dlyrics.enabled !== open;
  S.dlyrics.enabled = open;
  S.settings.dlyrics_enabled = open ? '1' : '0';
  try {
    await api.setSetting('dlyrics_enabled', open ? '1' : '0');
  } catch {}
  if (open) {
    await applyDlyricsWindow();
    pushDesktopLyrics(true);
  }
  renderDock();
  if (changed && S.route.view === 'settings') await render();
}

async function setDesktopLyrics(on) {
  try {
    if (on) {
      await api.dlyricsShow();
      await syncDlyricsOpen(true);
    } else {
      await api.dlyricsHide();
      await syncDlyricsOpen(false);
    }
  } catch (e) {
    toast(e?.message || String(e), 'err');
  }
}

async function toggleDesktopLyrics() {
  const next = !S.dlyrics.enabled;
  await setDesktopLyrics(next);
  toast(next ? '桌面歌词已开启，可拖动歌词条调整位置' : '桌面歌词已关闭', 'ok', 2200);
}

async function saveDlyricsSetting(key, value) {
  const v = String(value);
  S.settings[key] = v;
  try {
    await api.setSetting(key, v);
  } catch (e) {
    toast(e.message, 'err');
  }
  const cfg = dlyricsConfig();
  if (S.dlyrics.enabled) {
    try {
      await api.dlyricsSetHeight(dlyricsHeight(cfg));
      if (key === 'dlyrics_locked') await api.dlyricsSetClickThrough(cfg.locked);
    } catch {}
  }
  if (lyricsOverlayActive()) pushDesktopLyrics(true);
}

async function resetDlyricsSettings() {
  for (const [k, v] of Object.entries(DLYRICS_DEFAULTS)) {
    S.settings[k] = v;
    try {
      await api.setSetting(k, v);
    } catch {}
  }
  await applyDlyricsWindow();
  pushDesktopLyrics(true);
  rerenderSettingsPane();
  toast('桌面歌词设置已恢复默认', 'ok', 1800);
}

async function resetDlyricsPosition() {
  try {
    await api.dlyricsResetPosition();
    toast('桌面歌词已回到屏幕底部居中', 'ok', 1800);
  } catch (e) {
    toast(e?.message || String(e), 'err');
  }
}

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

const SRC_KIND_LABELS = {
  ncm: '网易云 NCM',
  kgm: '酷狗 KGM',
  kgma: '酷狗 KGMA',
  vpr: '酷狗 VPR',
  kwm: '酷我 KWM',
  kgg: '酷狗 KGG',
  qmc1: 'QQ 音乐 QMC',
  qmc2: 'QQ 音乐 QMC',
};

function srcKindLabel(kind) {
  const k = String(kind || '').toLowerCase();
  return SRC_KIND_LABELS[k] || (k ? k.toUpperCase() : '加密音频');
}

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
let fxOpen = false;
let eqOpen = false;
let eqPushTimer = null;
let fxCatalog = null;
let fxCatalogLoading = null;

const $ = (id) => document.getElementById(id);

// ---------------------------------------------------------------------------- boot

async function init() {
  bindGlobalEvents();
  await refreshLibraryData();
  // Restore the last unlock export choices so a restart keeps the applied output directory/format.
  // If no saved setting exists yet, carry over the folder remembered by the native picker.
  if (S.settings.unlock_dest_dir === undefined) {
    const legacy = api.lastPickDir('unlockExportDir');
    S.unlock.destDir = legacy || '';
    if (legacy) {
      api
        .setSetting('unlock_dest_dir', legacy)
        .then(() => {
          S.settings.unlock_dest_dir = legacy;
        })
        .catch(() => {});
    }
  } else {
    S.unlock.destDir = (S.settings.unlock_dest_dir || '').trim();
  }
  S.unlock.format = ['original', 'mp3', 'flac', 'wav'].includes(S.settings.unlock_format)
    ? S.settings.unlock_format
    : 'original';
  await initAssetBase();
  const [info, snap] = await Promise.all([api.info().catch(() => ({})), api.playerState().catch(() => null)]);
  S.info = info || {};
  if (snap) S.player = snap;
  // The effect picker needs the catalog for labels on the very first paint (e.g. a persisted effect).
  await ensureFxCatalog().catch(() => {});
  await loadEq().catch(() => {});
  S.outputPrefs = await api.getOutputPrefs().catch(() => ({ exclusive: false, followRate: true }));
  S.lastVolume = S.player.volume > 0 ? S.player.volume : 0.8;
  applySettingsToBody();
  loadShortcutsConfig();

  const initial = parseHash();
  history.replaceState(initial, '', `#/${initial.view}`);
  S.route = initial;

  await render();
  renderPlaybar();
  // 恢复全局快捷键（失败/冲突状态会显示在设置页）与上次开启的桌面歌词窗口。
  syncGlobalShortcuts().then(() => {
    if (S.route.view === 'settings') rerenderSettingsPane();
  });
  if (S.settings.dlyrics_enabled === '1') {
    api
      .dlyricsShow()
      .then(() => syncDlyricsOpen(true))
      .catch(() => {});
  }
  if (S.settings.taskbar_lyrics_enabled === '1') {
    api
      .taskbarLyricsShow()
      .then(() => pushDesktopLyrics(true))
      .catch(() => {});
  }
  await registerBackendEvents();
  setInterval(() => refreshPlayer(), 500);
  maybeShowWelcome();
  await consumePendingOpen();
}

// Files handed to Amber at launch (Explorer "Open with" / double-click on an audio file).
async function consumePendingOpen() {
  try {
    const paths = await api.takePendingOpen();
    if (paths && paths.length) await openAndPlayFiles(paths);
  } catch (e) {
    console.warn('pending open', e);
  }
}

// Indexes the files (if needed) and plays them; used by launch arguments and by a second
// Amber launch while this window is already running.
async function openAndPlayFiles(paths) {
  if (!paths || !paths.length) return;
  let res;
  try {
    res = await api.openAudioFiles(paths);
  } catch (e) {
    toast(`无法打开文件：${e.message}`, 'err');
    return;
  }
  const ids = res?.ids || [];
  const errs = res?.errors || [];
  if (!ids.length) {
    toast(`无法打开：${errs.length ? errs.join('；') : '文件不存在或格式暂不支持'}`, 'err', 7000);
    return;
  }
  if (errs.length) toast(`已打开 ${ids.length} 首；跳过：${errs.join('；')}`, 'warn', 7000);
  else if (res.skipped) toast(`已忽略 ${res.skipped} 个无法播放的文件`, 'warn');
  try {
    await refreshLibraryData();
    renderSidebar();
    if (S.route.view !== 'listen') nav('listen');
    await api.playTracks(ids, 0);
    await refreshPlayer();
  } catch (e) {
    toast(`播放失败：${e.message}`, 'err');
  }
}

function parseHash() {
  const v = (location.hash || '').replace(/^#\/?/, '').trim();
  const allowed = ['listen', 'albums', 'artists', 'songs', 'genres', 'playlists', 'liked', 'recent', 'top', 'doctor', 'unlock', 'tagedit', 'pro', 'settings'];
  return { view: allowed.includes(v) ? v : 'albums', params: {} };
}

function applySettingsToBody() {
  S.pro = S.settings.pro_mode === '1';
  document.body.classList.toggle('pro', S.pro);
  document.body.classList.toggle('reduce-motion', S.settings.reduce_motion === '1');
  document.body.dataset.skin = currentSkin().id;
}

// ---------------------------------------------------------------------------- data loading

async function refreshLibraryData() {
  const [stats, albums, artists, playlists, roots, settings, likedTracks, doctor, artistImgs, assoc, unlockCache, unlockStatus, lic] = await Promise.all([
    api.stats(),
    api.albums(),
    api.artists(),
    api.playlists(),
    api.scanRoots(),
    api.settings(),
    api.liked(),
    api.doctor(),
    api.artistImages().catch(() => ({})),
    api.fileAssociationStatus().catch(() => null),
    api.unlockCacheInfo().catch(() => null),
    api.unlockStatus().catch(() => null),
    api.licenseStatus().catch(() => null),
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
  S.assoc = assoc;
  if (unlockCache) S.unlockCache = unlockCache;
  if (unlockStatus) {
    S.unlockStatus = unlockStatus;
    if (unlockStatus.cache) S.unlockCache = unlockStatus.cache;
  }
  if (lic) S.license = lic;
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

function stopShortcutRecording() {
  if (!S.shortcuts?.recording) return;
  S.shortcuts.recording = null;
  syncGlobalShortcuts();
}

function nav(view, params = {}) {
  stopShortcutRecording();
  closeSortMenu();
  if (S.route.view === view && JSON.stringify(S.route.params) === JSON.stringify(params)) {
    return render();
  }
  const state = { view, params };
  history.pushState(state, '', `#/${view}`);
  S.route = state;
  resetPlaylistPaging(view, params);
  closeQueuePanel();
  closeFxPanel();
  closeSkinsPanel();
  return render();
}

/** 进入某个歌单（从其它页面跳转 / 前进后退）时回到首屏 300 首；移动、移除等原地重渲染保留已展开数量。 */
function resetPlaylistPaging(view, params) {
  if (view !== 'playlist') return;
  S.plLimit = { id: Number(params.id), limit: 300 };
}

function onPopState(e) {
  stopShortcutRecording();
  closeSortMenu();
  const st = e.state;
  S.route = st && st.view ? st : parseHash();
  resetPlaylistPaging(S.route.view, S.route.params);
  closeQueuePanel();
  closeFxPanel();
  closeSkinsPanel();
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
  const issues =
    (doc.missing_cover || 0) +
    (doc.missing_lyrics || 0) +
    (doc.missing_metadata || 0) +
    (doc.missing_files || 0) +
    (doc.duplicate_files || 0) +
    (doc.naming_issues || 0);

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
      ${item('tagedit', 'tagEdit', '标签编辑', S.license && !S.license.pro ? `<span class="nav-badge">${S.license.state === 'trial' ? `试用 ${S.license.trialDaysLeft} 天` : '专业版'}</span>` : '')}
      ${item('unlock', 'lock', '加密音乐解锁')}
      ${item('doctor', 'doctor', '曲库医生', `<span class="nav-badge ${issues === 0 ? 'zero' : ''}">${issues === 0 ? '健康' : issues}</span>`)}
      ${S.pro ? `<div class="nav-label">专业</div>${item('pro', 'wave', '输出与技术')}` : ''}
    </nav>
    <div class="sidebar-foot">
      ${outputBadgeHTML()}
    </div>`;
  renderTopNav();
  renderDock();
}

function updateSidebarOutput() {
  const foot = document.querySelector('.sidebar-foot');
  const badge = foot?.querySelector('.out-badge');
  if (badge) badge.outerHTML = outputBadgeHTML();
}

// ---------------------------------------------------------------------------- bottom dock & skins

let skinOpen = false;

function renderDock() {
  const el = $('dockbar');
  if (!el) return;
  const d = S.dlyrics || {};
  el.innerHTML = `
    <button class="dock-btn ${S.route.view === 'settings' ? 'active' : ''}" data-action="nav" data-nav="settings" title="设置" aria-label="设置">${icon('settings', 20)}</button>
    <button class="dock-btn ${skinOpen ? 'active' : ''}" data-action="open-skins" title="皮肤" aria-label="皮肤" aria-haspopup="dialog">${icon('palette', 20)}</button>
    <button class="dock-btn ${d.enabled ? 'active' : ''}" data-action="toggle-dlyrics" title="${d.enabled ? '关闭桌面歌词' : '开启桌面歌词'}" aria-label="桌面歌词">${icon('monitorLyrics', 20)}</button>
    <button class="dock-btn" data-action="compact-enter" title="精简模式 (Ctrl+M)" aria-label="精简模式">${icon('compact', 20)}</button>`;
}

function skinCardHTML(s, active) {
  const on = s.id === active;
  return `<button class="skin-card ${on ? 'on' : ''}" data-action="set-skin" data-skin="${s.id}" aria-pressed="${on}" title="${esc(s.desc)}">
    <span class="skin-prev" style="--p-bg:${s.bg};--p-panel:${s.panel};--p-accent:${s.accent};--p-ink:${s.ink};--p-text:${s.text}">
      <span class="sp-side"><i></i><i></i><i></i><i></i></span>
      <span class="sp-main"><b class="sp-title"></b><i class="sp-line"></i><i class="sp-line short"></i><span class="sp-play"></span></span>
    </span>
    <span class="skin-meta"><span class="skin-name">${esc(s.name)}</span><span class="skin-desc">${esc(s.desc)}</span></span>
    ${on ? `<span class="skin-check">${icon('check', 12)}</span>` : ''}
  </button>`;
}

function skinPanelInner() {
  const active = currentSkin().id;
  return `<div class="skin-head">
      <div class="skin-emblem">${icon('palette', 18)}</div>
      <div>
        <h2>皮肤</h2>
        <div class="skin-sub">选一套配色立即生效，重启后继续使用</div>
      </div>
      <button class="icon-btn" data-action="close-skins" title="关闭 (Esc)">${icon('x', 17)}</button>
    </div>
    <div class="skin-grid">${SKINS.map((s) => skinCardHTML(s, active)).join('')}</div>
    <div class="skin-foot">${icon('sparkle', 13)} 皮肤会同时改变背景、强调色与各处细节，桌面歌词同步换色</div>`;
}

function renderSkinsPanel() {
  const layer = $('layer');
  if (!layer) return;
  if (!skinOpen) {
    layer.querySelectorAll('.skin-wrap').forEach((el) => el.remove());
    return;
  }
  const existing = layer.querySelector('.skin-wrap .skin-panel');
  if (existing) {
    existing.innerHTML = skinPanelInner();
    return;
  }
  const wrap = document.createElement('div');
  wrap.className = 'skin-wrap';
  wrap.innerHTML = `<div class="skin-scrim" data-action="close-skins"></div>
    <div class="skin-panel" role="dialog" aria-modal="true" aria-label="皮肤">${skinPanelInner()}</div>`;
  layer.appendChild(wrap);
}

function closeSkinsPanel() {
  skinOpen = false;
  document.querySelectorAll('.skin-wrap').forEach((el) => el.remove());
  renderDock();
}

function toggleSkinsPanel() {
  if (skinOpen) {
    closeSkinsPanel();
    return;
  }
  closeFxPanel();
  closeQueuePanel();
  skinOpen = true;
  renderSkinsPanel();
  renderDock();
}

async function applySkin(id) {
  const skin = SKINS.find((s) => s.id === id);
  if (!skin) return;
  if (currentSkin().id === skin.id && S.settings.skin === skin.id) {
    closeSkinsPanel();
    return;
  }
  S.settings.skin = skin.id;
  applySettingsToBody();
  renderSkinsPanel();
  renderDock();
  if (S.route.view === 'settings') await render();
  pushDesktopLyrics(true);
  try {
    await api.setSetting('skin', skin.id);
  } catch (e) {
    toast(e.message, 'err');
  }
  toast(`已切换皮肤：${skin.name}`, 'ok', 1800);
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
      return { title: '曲库医生', sub: '先预览、再写回、可回滚' };
    case 'unlock':
      return { title: '加密音乐解锁与导出', sub: '本机解密导出 · 不修改源文件' };
    case 'tagedit':
      return { title: '标签编辑', sub: '批量读写音频标签 · 保存后写回文件并同步曲库' };
    case 'pro':
      return { title: '输出与技术', sub: '专业模式 · 输入输出规格与曲目参数' };
    case 'settings':
      return { title: '设置', sub: '曲库、歌词与联网、外观、关于' };
    default:
      return { title: '琥珀', sub: '' };
  }
}

const TOP_TABS = [
  ['listen', '聆听'],
  ['albums', '专辑'],
  ['artists', '艺人'],
  ['songs', '歌曲'],
  ['genres', '流派'],
  ['recent', '最近播放'],
  ['top', '最常播放'],
  ['liked', '已喜欢'],
  ['playlists', '我的歌单'],
];

// Custom title bar for the frameless main window (Kugou-style header): brand block over the
// sidebar column, history / search controls, quick tools and the window buttons.
function mountTitlebar() {
  const el = $('titlebar');
  if (!el || el.dataset.mounted === '1') return;
  el.dataset.mounted = '1';
  el.innerHTML = `
    <div class="tb-brand">
      <div class="tb-logo">${GEM_SVG}</div>
      <div class="tb-name">琥珀音乐</div>
    </div>
    <div class="tb-main">
      <button class="tb-nav-btn" data-action="nav-back" title="后退" aria-label="后退">${icon('chevronLeft', 18)}</button>
      <button class="tb-nav-btn" data-action="nav-forward" title="前进" aria-label="前进">${icon('chevronRight', 18)}</button>
      <button class="tb-nav-btn" data-action="nav-refresh" title="刷新" aria-label="刷新">${icon('refresh', 17)}</button>
      <div class="tb-search" title="搜索曲库 (Ctrl+F)">
        ${icon('search', 15)}
        <input id="globalSearchInput" type="text" placeholder="搜索歌曲、艺人或专辑" autocomplete="off" spellcheck="false" aria-label="搜索曲库" />
        <kbd>Ctrl F</kbd>
      </div>
      <div class="tb-spacer"></div>
      <div class="tb-right">
        <button class="tb-tool" data-action="compact-enter" title="精简模式 (Ctrl+M)" aria-label="精简模式">${icon('compact', 18)}</button>
        <button class="tb-tool" id="tbPro" data-action="toggle-pro" title="进入专业模式" aria-label="专业模式">${icon('wave', 18)}</button>
      </div>
      <div class="tb-sep"></div>
      <div class="wc-group">
        <button class="wc-btn" data-action="win-min" title="最小化" aria-label="最小化">${icon('winMin', 14)}</button>
        <button class="wc-btn" id="wcMax" data-action="win-max" title="最大化" aria-label="最大化">${icon('winMax', 14)}</button>
        <button class="wc-btn wc-close" data-action="win-close" title="关闭" aria-label="关闭">${icon('x', 15)}</button>
      </div>
    </div>`;
}

function syncTitlebar() {
  const pro = document.getElementById('tbPro');
  if (pro) {
    pro.classList.toggle('on', !!S.pro);
    pro.title = S.pro ? '退出专业模式' : '进入专业模式';
  }
  refreshWindowState();
}

async function refreshWindowState() {
  try {
    const max = await api.windowMaximized();
    const btn = document.getElementById('wcMax');
    if (btn) {
      const want = max ? 'winRestore' : 'winMax';
      if (btn.dataset.k !== want) {
        btn.dataset.k = want;
        btn.innerHTML = icon(want, 14);
      }
      btn.title = max ? '还原' : '最大化';
      btn.setAttribute('aria-label', max ? '还原' : '最大化');
    }
    document.body.classList.toggle('win-max', !!max);
  } catch {}
}

function renderTopNav() {
  const el = $('topnav');
  if (!el) return;
  const meta = topbarMeta();
  const active = navActiveKey();
  const tabs = TOP_TABS.map(
    ([v, label]) =>
      `<button class="nav-tab ${active === v ? 'active' : ''}" data-action="nav" data-nav="${v}"${active === v ? ' aria-current="page"' : ''}>${label}</button>`
  ).join('');
  const hasActive = TOP_TABS.some(([v]) => v === active);
  const metaText = hasActive ? meta.sub || '' : `${meta.title}${meta.sub ? ' · ' + meta.sub : ''}`;
  el.innerHTML = `<div class="topnav-tabs" role="tablist" aria-label="频道">${tabs}</div>${
    metaText ? `<div class="topnav-meta" title="${esc(metaText)}">${esc(metaText)}</div>` : ''
  }`;
}

function renderTopbar() {
  mountTitlebar();
  syncTitlebar();
  renderTopNav();
}

function focusGlobalSearch() {
  const input = document.getElementById('globalSearchInput');
  if (input) {
    input.focus();
    input.select();
    return;
  }
  focusSongsFilter().catch(() => {});
}

async function globalSearch() {
  const input = document.getElementById('globalSearchInput');
  const q = (input?.value || '').trim();
  const view = S.route.view;
  if (!q) {
    const localId = view === 'albums' ? 'albumsFilterInput' : view === 'artists' ? 'artistsFilterInput' : view === 'songs' ? 'songsFilterInput' : '';
    const local = localId ? document.getElementById(localId) : null;
    if (local) {
      local.focus();
      local.select();
      return;
    }
    focusSongsFilter().catch(() => {});
    return;
  }
  // 专辑 / 艺人页的搜索只筛选当前页，不跳去歌曲列表。
  if (view === 'albums') {
    setAlbumsFilter(q);
    return;
  }
  if (view === 'artists') {
    setArtistsFilter(q);
    return;
  }
  S.songs.filter = q;
  S.songs.limit = 300;
  if (view !== 'songs' || S.route.params.genre) await nav('songs');
  else await render();
}

/** 顶部搜索框与当前页的筛选词保持一致（专辑 / 艺人 / 歌曲各自独立）。 */
function syncSearchInput() {
  const input = document.getElementById('globalSearchInput');
  if (!input) return;
  const v = S.route.view;
  if (v === 'albums') input.value = S.albumsFilter;
  else if (v === 'artists') input.value = S.artistsFilter;
  else if (v === 'songs' && !S.route.params.genre) input.value = S.songs.filter;
  else input.value = '';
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
  // 在线搜索歌手照片是专业版功能；免费版仍会显示已缓存到本机的照片。
  return proUnlocked() && S.settings.online_artist_images !== '0';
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
  const isGem = ic === 'gem';
  const iconHTML = isGem ? `<span class="empty-gem">${GEM_SVG}</span>` : icon(ic, 34);
  return `<div class="empty ${small ? 'small' : ''}"><div class="empty-icon ${isGem ? 'gem' : ''}">${iconHTML}</div><h2>${esc(title)}</h2><p>${text}</p>${actions ? `<div class="empty-actions">${actions}</div>` : ''}</div>`;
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

function listFilterBoxHTML({ id = '', placeholder = '筛选当前列表：歌名、艺人或专辑', value = '', clearAction = '' } = {}) {
  const action = clearAction || (id ? 'songs-filter-clear' : 'list-filter-clear');
  return `<div class="filter-box">
    <span class="filter-ic">${icon('search', 15)}</span>
    <input${id ? ` id="${id}"` : ''} class="filter-input${id ? '' : ' list-filter-input'}" type="text" placeholder="${esc(placeholder)}" value="${esc(value)}" autocomplete="off" spellcheck="false" aria-label="${esc(placeholder)}" />
    <button type="button" class="filter-clear" data-action="${action}" title="清除筛选"${value ? '' : ' hidden'}>${icon('x', 14)}</button>
  </div>`;
}

function trackRowsHTML(tracks, opts = {}) {
  const { ctx, showAlbum = true, startIndex = 0, playlistId = null, reorderable = false } = opts;
  const totalCount = opts.totalCount ?? tracks.length;
  return tracks
    .map((t, i) => {
      const idx = startIndex + i;
      const liked = S.liked.has(t.id);
      const cover = opts.showCover ? coverHTML(t.coverKey, t.album || t.title, 'xs') : '';
      return `<tr data-ctx="${esc(ctx)}" data-index="${idx}" data-track-id="${t.id}"${playlistId != null ? ` data-pl="${playlistId}"` : ''} class="${t.missing ? 'missing-row' : ''}" aria-selected="false">
        <td class="col-idx"><span class="t-idx-num">${idx + 1}</span><span class="t-idx-eq">${eqHTML()}</span></td>
        <td class="col-title"><div class="t-title-cell">${cover}<div class="t-texts"><div class="t-title">${esc(t.title)}</div><div class="t-sub">${esc(t.artist)}${t.srcKind ? `<span class="src-badge" title="加密音频（${esc(srcKindLabel(t.srcKind))}）：本机解密播放，源文件未修改">${icon('lock', 10)} ${esc(srcKindLabel(t.srcKind))}</span>` : ''}</div></div></div></td>
        ${showAlbum ? `<td class="col-album">${esc(t.album)}</td>` : ''}
        <td class="col-dur num">${fmtTime(t.durationMs)}</td>
        <td class="col-act">
          ${reorderable ? `<button class="t-act-btn ${idx === 0 ? 'tact-open' : ''}" data-action="pl-move-up" data-playlist="${playlistId}" data-index="${idx}" title="上移">${icon('up', 14)}</button><button class="t-act-btn ${idx === totalCount - 1 ? 'tact-open' : ''}" data-action="pl-move-down" data-playlist="${playlistId}" data-index="${idx}" title="下移">${icon('down', 14)}</button>` : ''}
          <button class="t-act-btn ${liked ? 'liked' : ''}" data-action="like" data-id="${t.id}" title="${liked ? '取消喜欢' : '喜欢'}">${icon(liked ? 'heartFilled' : 'heart', 16)}</button>
          <button class="t-act-btn" data-action="add-pl" data-id="${t.id}" title="添加到歌单">${icon('plus', 16)}</button>
          ${playlistId != null ? `<button class="t-act-btn" data-action="remove-from-playlist" data-playlist="${playlistId}" data-id="${t.id}" title="从歌单移除">${icon('x', 15)}</button>` : ''}
        </td>
      </tr>`;
    })
    .join('');
}

function trackTableHTML(tracks, opts = {}) {
  const { ctx, showAlbum = true, startIndex = 0, playlistId = null, reorderable = false, filterable = true } = opts;
  if (!tracks.length) return '';
  const rows = trackRowsHTML(tracks, opts);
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

function filterTokens(raw) {
  return String(raw || '')
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);
}

function filteredAlbums() {
  const tokens = filterTokens(S.albumsFilter);
  if (!tokens.length) return S.albums;
  return S.albums.filter((a) => {
    const hay = `${a.album}\n${a.albumArtist || ''}`.toLowerCase();
    return tokens.every((t) => hay.includes(t));
  });
}

function albumsMetaText(shown, total, q) {
  return q ? `筛出 ${shown} / ${total} 张专辑` : `共 ${total} 张专辑`;
}

function gridFilterEmptyHTML(kind, q) {
  const isAlbums = kind === 'albums';
  const noun = isAlbums ? '专辑' : '艺人';
  return `<div class="list-filter-empty grid-filter-empty">${icon('search', 26)}<div class="lfe-title">没有匹配“${esc(q)}”的${noun}</div><div class="lfe-sub">试试更短的关键词，或检查${noun}名称中的写法。</div><button class="btn soft sm" data-action="${isAlbums ? 'albums-filter-clear' : 'artists-filter-clear'}">${icon('x', 14)} 清除筛选</button></div>`;
}

function albumsGridHTML(list, filterText) {
  if (!list.length) return gridFilterEmptyHTML('albums', filterText);
  return `<div class="album-grid">${list
    .map(
      (a) => `<button class="album-card" data-action="open-album" data-album="${esc(a.album)}">
        ${coverHTML(a.coverKey, a.album, '')}
        <div class="album-title">${esc(a.album)}</div>
        <div class="album-sub">${esc(a.albumArtist)}${a.year ? ` · ${a.year}` : ''}</div>
      </button>`
    )
    .join('')}</div>`;
}

function viewAlbums() {
  if (!S.stats?.trackCount) return emptyLibraryHTML();
  if (!S.albums.length) return emptyLibraryHTML();
  const q = S.albumsFilter.trim();
  const shown = filteredAlbums();
  return `<div class="toolbar">
      <div class="toolbar-left"><span id="albumsCount" class="list-count">${albumsMetaText(shown.length, S.albums.length, q)}</span></div>
      <div class="toolbar-right">
        ${listFilterBoxHTML({ id: 'albumsFilterInput', placeholder: '筛选专辑或艺人', value: S.albumsFilter, clearAction: 'albums-filter-clear' })}
      </div>
    </div>
    <div id="albumsGrid">${albumsGridHTML(shown, q)}</div>`;
}

function setAlbumsFilter(value) {
  S.albumsFilter = value;
  const input = document.getElementById('albumsFilterInput');
  if (input && input.value !== value) input.value = value;
  const clear = input?.closest('.filter-box')?.querySelector('.filter-clear');
  if (clear) clear.hidden = !value;
  if (S.route.view !== 'albums') return;
  syncSearchInput();
  const q = value.trim();
  const shown = filteredAlbums();
  const grid = document.getElementById('albumsGrid');
  if (grid) {
    grid.innerHTML = albumsGridHTML(shown, q);
    hydrateCovers(grid);
  }
  const count = document.getElementById('albumsCount');
  if (count) count.textContent = albumsMetaText(shown.length, S.albums.length, q);
}

function albumTracksArtist(tracks) {
  const names = [...new Set(tracks.map((t) => t.albumArtist || t.artist).filter(Boolean))];
  if (names.length === 1) return names[0];
  return names.length ? '多位艺人' : '';
}

async function viewAlbum(params) {
  const album = params.album || '';
  const tracks = await api.albumTracks(album);
  if (!tracks.length) {
    return `${backLink('返回专辑')}${emptyState({ ic: 'disc', title: '这张专辑不在曲库里了', text: '文件可能被移动或移除了，重新扫描曲库后再看看。', actions: `<button class="btn primary" data-action="scan">${icon('refresh', 16)} 重新扫描曲库</button>` })}`;
  }
  const ctxKey = `album:${album}`;
  addCtx(ctxKey, tracks);
  const summary = S.albums.find((a) => a.album === album);
  const albumArtist = summary?.albumArtist || albumTracksArtist(tracks);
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
          <button class="btn soft" data-action="add-pl-ctx" data-ctx="${esc(ctxKey)}">${icon('plus', 16)} 添加到歌单</button>
          <button class="btn soft" data-action="export-audio-route" title="导出这张专辑的音频文件（Ctrl+E）">${icon('export', 16)} 导出音频…</button>
        </div>
      </div>
    </section>
    ${trackTableHTML(tracks, { ctx: ctxKey, showAlbum: false })}`;
}

function filteredArtists() {
  const tokens = filterTokens(S.artistsFilter);
  if (!tokens.length) return S.artists;
  return S.artists.filter((a) => {
    const hay = String(a.name || '').toLowerCase();
    return tokens.every((t) => hay.includes(t));
  });
}

function artistsMetaText(shown, total, q) {
  return q ? `筛出 ${shown} / ${total} 位艺人` : `共 ${total} 位艺人`;
}

function artistsGridHTML(list, filterText) {
  if (!list.length) return gridFilterEmptyHTML('artists', filterText);
  return `<div class="artist-grid">${list
    .map(
      (a) => `<button class="artist-card" data-action="open-artist" data-name="${esc(a.name)}">
        ${avatarHTML(a.name, S.artistImgs.get(a.name) || null)}
        <div class="name">${esc(a.name)}</div>
        <div class="sub">${a.albumCount} 张专辑 · ${a.trackCount} 首</div>
      </button>`
    )
    .join('')}</div>`;
}

function viewArtists() {
  if (!S.artists.length) {
    return emptyState({ ic: 'user', title: '还没有艺人', text: '添加音乐文件夹并扫描后，歌手会按专辑与曲目自动归类。', actions: `<button class="btn primary" data-action="add-folder">${icon('folder', 18)} 选择音乐文件夹</button>` });
  }
  const q = S.artistsFilter.trim();
  const shown = filteredArtists();
  return `<div class="toolbar">
      <div class="toolbar-left"><span id="artistsCount" class="list-count">${artistsMetaText(shown.length, S.artists.length, q)}</span></div>
      <div class="toolbar-right">
        ${listFilterBoxHTML({ id: 'artistsFilterInput', placeholder: '筛选艺人', value: S.artistsFilter, clearAction: 'artists-filter-clear' })}
      </div>
    </div>
    <div id="artistsGrid">${artistsGridHTML(shown, q)}</div>`;
}

function setArtistsFilter(value) {
  S.artistsFilter = value;
  const input = document.getElementById('artistsFilterInput');
  if (input && input.value !== value) input.value = value;
  const clear = input?.closest('.filter-box')?.querySelector('.filter-clear');
  if (clear) clear.hidden = !value;
  if (S.route.view !== 'artists') return;
  syncSearchInput();
  const q = value.trim();
  const shown = filteredArtists();
  const grid = document.getElementById('artistsGrid');
  if (grid) {
    grid.innerHTML = artistsGridHTML(shown, q);
    hydrateArtistAvatars(grid);
  }
  const count = document.getElementById('artistsCount');
  if (count) count.textContent = artistsMetaText(shown.length, S.artists.length, q);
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
          <button class="btn soft" data-action="add-pl-ctx" data-ctx="${esc(ctxKey)}">${icon('plus', 16)} 添加到歌单</button>
          <button class="btn soft" data-action="export-audio-route" title="导出这位艺人的音频文件（Ctrl+E）">${icon('export', 16)} 导出音频…</button>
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
  // 不设 limit：曲库可能超过 5000 首，列表、全选、播放全部、添加到歌单都要覆盖完整曲库。
  const q = { genre: genre || undefined, sort: S.songs.sort, descending: S.songs.desc };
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
  const curSort = currentSortInfo();
  const sortDir = S.songs.desc ? '降序' : '升序';
  return `<div class="toolbar">
      <div class="toolbar-left">
        <button class="btn primary sm" data-action="play-ctx" data-ctx="${esc(ctxKey)}"${tracks.length ? '' : ' hidden'}>${icon('play', 15)} 播放全部</button>
        <button class="btn soft sm" data-action="add-pl-ctx" data-ctx="${esc(ctxKey)}"${tracks.length ? '' : ' hidden'}>${icon('plus', 15)} 添加到歌单</button>
        <button class="btn soft sm" data-action="export-audio-route" title="导出当前列表的音频文件（Ctrl+E）"${tracks.length ? '' : ' hidden'}>${icon('export', 15)} 导出音频…</button>
        ${genre ? `<span class="chip amber">${icon('tag', 12)} ${esc(genre)} <button class="text-btn" data-action="open-genres" style="color:inherit;text-decoration:none;margin-left:2px" title="清除流派筛选">×</button></span>` : ''}
      </div>
      <div class="toolbar-right">
        ${listFilterBoxHTML({ id: 'songsFilterInput', placeholder: '筛选歌曲、艺人或专辑', value: S.songs.filter })}
        <span id="songsCount" class="list-count">${songsMetaText(tracks, filter)}</span>
        <div class="sort-wrap">
          <button class="btn soft sm sort-btn${S.songs.menu ? ' open' : ''}" data-action="toggle-sort-menu" aria-haspopup="menu" aria-expanded="${S.songs.menu}" title="排序方式：${curSort[1]}（${sortDir}）">
            ${icon('order', 15)}
            <span class="sort-btn-label">${curSort[1]}</span>
            <span class="sort-btn-dir">${icon(S.songs.desc ? 'down' : 'up', 12)}${sortDir}</span>
            ${icon('chevronDown', 13, 'sort-caret')}
          </button>
          ${S.songs.menu ? `<div class="sort-menu" role="menu" aria-label="排序方式">${songsSortMenuHTML()}</div>` : ''}
        </div>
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
    return `${emptyState({ ic: 'queue', title: '还没有自己的歌单', text: '把不同心情的歌收进不同的歌单——它们只是索引，不会复制或移动你的音频文件。也可以导入之前导出的 M3U8 / JSON / CSV 歌单列表，或把「已喜欢」等全部歌单一次导出。', actions: `<button class="btn primary lg icon-only" data-action="new-playlist" title="新建歌单" aria-label="新建歌单">${icon('plus', 18)}</button><button class="btn soft lg icon-only" data-action="import-playlist" title="导入歌单" aria-label="导入歌单">${icon('import', 18)}</button><button class="btn soft lg icon-only" data-action="export-all-playlists" title="导出歌单" aria-label="导出歌单">${icon('export', 18)}</button><button class="btn ghost lg" data-action="nav" data-nav="albums">去曲库逛逛</button>` })}`;
  }
  return `<div class="toolbar"><div class="toolbar-left">
      <button class="btn primary sm icon-only" data-action="new-playlist" title="新建歌单" aria-label="新建歌单">${icon('plus', 16)}</button>
      <button class="btn soft sm icon-only" data-action="import-playlist" title="导入歌单" aria-label="导入歌单">${icon('import', 16)}</button>
      <button class="btn soft sm icon-only" data-action="export-all-playlists" title="导出歌单：把「已喜欢」和全部歌单各导出为一个歌单列表文件" aria-label="导出歌单">${icon('export', 16)}</button>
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
  S.plTracks = { id, tracks };
  const head = `${backLink('返回歌单')}
    <section class="album-hero">
      <div class="cover-wrap">${coverHTML(p.coverKey, p.name, '')}</div>
      <div style="min-width:0">
        <div class="eyebrow">歌单</div>
        <h1 class="display">${esc(p.name)}</h1>
        <div class="hero-meta"><span>${p.trackCount} 首${pending.length ? ` + ${pending.length} 待定位` : ''}</span><span class="sep">·</span><span>${fmtTotal(p.durationMs)}</span><span class="sep">·</span><span>更新于 ${esc(fmtDate(p.updatedAt))}</span></div>
        <div class="hero-actions">
          ${tracks.length ? `<button class="btn primary" data-action="play-ctx" data-ctx="${esc(ctxKey)}">${icon('play', 17)} 播放全部</button>` : ''}
          ${tracks.length ? `<button class="btn soft" data-action="export-audio-pl" data-id="${p.id}" data-name="${esc(p.name)}" title="导出歌单里的音频文件到指定目录（Ctrl+E）">${icon('export', 16)} 导出音频…</button>` : ''}
          <button class="btn soft" data-action="export-playlist" data-id="${p.id}" data-name="${esc(p.name)}" title="仅导出歌单列表（M3U8 / JSON / CSV…）">${icon('list', 16)} 导出列表…</button>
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
  return `${head}${pbox}${playlistTableHTML(id, ctxKey, tracks)}`;
}

/** 歌单曲目表：大歌单首屏只渲染 300 行，其余通过「加载更多」增量追加。 */
function playlistTableHTML(id, ctxKey, tracks) {
  const limit = S.plLimit.id === id ? S.plLimit.limit : 300;
  const shown = tracks.slice(0, limit);
  const more = tracks.length > shown.length
    ? `<div class="load-more"><button class="btn soft" data-action="show-more-pl" data-id="${id}">加载更多（还有 ${tracks.length - shown.length} 首）</button></div>`
    : '';
  return `${trackTableHTML(shown, { ctx: ctxKey, showAlbum: true, playlistId: id, reorderable: true })}${more}`;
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
        ${tracks.length ? `<div class="hero-actions"><button class="btn primary" data-action="play-ctx" data-ctx="${esc(ctxKey)}">${icon('play', 17)} 播放全部</button><button class="btn soft" data-action="export-audio-route" title="导出这个列表的音频文件（Ctrl+E）">${icon('export', 16)} 导出音频…</button></div>` : ''}
      </div>
    </div>`;
  if (!tracks.length) {
    return `${head}${emptyState({ small: true, ic: cfg.emptyIcon, title: cfg.emptyTitle, text: cfg.emptyText, actions: cfg.emptyActions })}`;
  }
  return `${head}${trackTableHTML(tracks, { ctx: ctxKey, showAlbum: kind !== 'liked' })}`;
}

// ---------------------------------------------------------------------------- doctor view & repair flow

const DOCTOR_FIX_KINDS = ['cover', 'lyrics', 'metadata'];

function doctorIssuesHTML() {
  const kind = S.doctorKind;
  if (!kind) return '';
  const rep = S.doctorReport || {};
  const sum = rep.summary || {};
  const trackRow = (t, extra = '', showPlay = true) => `<div class="doctor-issue-row">
      <div class="di-main"><b>${esc(t.title || t.filename)}</b><span>${esc(t.artist || '')}${t.album ? ` · ${esc(t.album)}` : ''}</span></div>
      <div class="di-path" title="${esc(t.path)}">${esc(t.path)}</div>
      ${extra}
      ${showPlay ? `<button class="btn ghost sm di-play" data-action="doctor-play" data-id="${t.id}" title="播放这首歌">${icon('play', 14)}</button>` : ''}
    </div>`;
  let title = '';
  let total = 0;
  let shown = 0;
  let body = '';
  let fixBtn = '';
  if (kind === 'cover' || kind === 'lyrics' || kind === 'metadata') {
    const items = kind === 'cover' ? rep.missingCover || [] : kind === 'lyrics' ? rep.missingLyrics || [] : rep.missingMetadata || [];
    title = kind === 'cover' ? '缺封面' : kind === 'lyrics' ? '无歌词' : '标签不全';
    total = (kind === 'cover' ? sum.missingCover : kind === 'lyrics' ? sum.missingLyrics : sum.missingMetadata) || 0;
    shown = items.length;
    const labels = { cover: '封面', lyrics: '歌词', metadata: '标签' };
    fixBtn = `<button class="btn primary sm" data-action="doctor-preview-kind" data-kind="${kind}">${icon('sparkle', 14)} 生成${labels[kind]}修复预览</button>`;
    body = items.map((t) => trackRow(t)).join('');
  } else if (kind === 'duplicates') {
    title = '重复文件';
    total = sum.duplicateFiles || 0;
    const groups = rep.duplicates || [];
    shown = total;
    body = groups.map((g) => `<div class="doctor-dup-group">
        <div class="dup-head">${icon('queue', 14)} ${g.tracks.length} 个内容完全相同的文件 · ${fmtBytes(g.fileSize)} · 修改前请自行确认保留哪一个（曲库医生不会删除音频文件）</div>
        ${g.tracks.map((t) => trackRow(t, `<span class="chip">${esc(t.format)}${t.bitrate ? ` · ${t.bitrate} kbps` : ''} · ${fmtTime(t.durationMs)}</span>`)).join('')}
      </div>`).join('');
  } else if (kind === 'naming') {
    title = '命名异常';
    total = sum.namingIssues || 0;
    const items = rep.naming || [];
    shown = items.length;
    body = items.map((n) => trackRow(n.track, `<div class="di-reasons">${(n.reasons || []).map((r) => `<span class="chip warn">${esc(r)}</span>`).join('')}</div>`)).join('');
  } else if (kind === 'missing') {
    title = '索引中缺失的文件';
    total = sum.missingFiles || 0;
    const items = rep.missingFiles || [];
    shown = items.length;
    body = items.map((t) => trackRow(t, '', false)).join('');
  } else {
    return '';
  }
  const shownNote = shown < total ? `，仅显示前 ${shown} 首` : '';
  return `<div class="doctor-panel">
    <div class="doctor-panel-head">
      <div class="dph-title"><b>${esc(title)}</b><span class="sub">共 ${total} 首${shownNote}</span></div>
      <div class="doctor-panel-actions">
        ${fixBtn}
        <button class="btn ghost sm" data-action="doctor-close-issues">${icon('x', 14)} 收起</button>
      </div>
    </div>
    <div class="doctor-issue-list">${body || `<div class="doctor-empty">${icon('check', 16)} 没有此类问题。</div>`}</div>
    ${rep.truncated ? `<div class="doctor-list-note">明细仅展示前 300 首；修复预览会按批次继续处理剩余曲目。</div>` : ''}
  </div>`;
}

async function viewDoctor() {
  let report = null;
  let batches = [];
  let stats = null;
  try {
    [report, batches, stats] = await Promise.all([api.doctorReport(), api.doctorBatches().catch(() => []), api.stats()]);
  } catch (e) {
    report = { summary: {}, missingCover: [], missingLyrics: [], missingMetadata: [], missingFiles: [], duplicates: [], naming: [] };
    toast(`体检失败：${e.message || e}`, 'err', 3600);
  }
  const sum = (report && report.summary) || {};
  S.doctorReport = report || {};
  S.doctorBatches = batches || [];
  S.stats = stats || S.stats;
  S.doctor = {
    missing_cover: sum.missingCover || 0,
    missing_lyrics: sum.missingLyrics || 0,
    missing_metadata: sum.missingMetadata || 0,
    missing_files: sum.missingFiles || 0,
    duplicate_groups: sum.duplicateGroups || 0,
    duplicate_files: sum.duplicateFiles || 0,
    naming_issues: sum.namingIssues || 0,
  };
  renderSidebar();
  const doc = S.doctor;
  const pro = proUnlocked();
  const totalFixable = (doc.missing_cover || 0) + (doc.missing_lyrics || 0) + (doc.missing_metadata || 0);
  const totalIssues = totalFixable + (doc.duplicate_files || 0) + (doc.naming_issues || 0) + (doc.missing_files || 0);
  const issueCard = (kind, num, label, hint) => {
    const active = S.doctorKind === kind;
    const cls = num === 0 ? 'good' : 'warn';
    return `<button class="stat-card doctor-card ${active ? 'active' : ''}" data-action="doctor-open" data-kind="${kind}">
      <div class="num ${cls}">${num}</div>
      <div class="label">${label}</div>
      <div class="hint">${hint}</div>
      <div class="doctor-card-foot">${num === 0 ? `${icon('check', 13)} 没有发现问题` : `查看问题曲目 ${icon('chevronRight', 13)}`}</div>
    </button>`;
  };
  const stat = (num, label, hint, cls = '') => `<div class="stat-card"><div class="num ${cls}">${num}</div><div class="label">${label}</div><div class="hint">${hint}</div></div>`;
  const batchRows = (S.doctorBatches || []).map((b) => {
    const reverted = !!b.revertedAt;
    return `<div class="doctor-batch ${reverted ? 'reverted' : ''}">
      <div class="db-main">
        <b>${esc(fmtDate(b.createdAt))}</b>
        <span>${b.appliedCount} 项改动${b.failedCount ? ` · ${b.failedCount} 项失败` : ''}${reverted ? '' : ` · ${b.pendingCount} 项未回滚`}</span>
      </div>
      ${reverted
        ? `<span class="lic-badge off">已回滚</span>`
        : `<button class="btn soft sm" data-action="doctor-rollback" data-id="${b.id}">${icon('refresh', 14)} 回滚本批</button>`}
    </div>`;
  }).join('');
  const fixNote = totalFixable === 0
    ? '曲库目前没有可自动修复的缺封面 / 无歌词 / 标签不全项。'
    : `缺封面、无歌词、标签不全三类可以自动修复（共 ${totalFixable} 首）：先预览改前 → 改后，确认后再写回，并按批次记录回滚点。` + (pro ? '' : ' 自动修复属于专业版功能，当前为免费版只读体检。');
  return `<div class="note" style="margin-top:0">${icon('info', 17)}<div><b>曲库医生</b> 体检只读、不改任何文件；修复采用<b>先预览、再写回、可回滚</b>的方式，永不删除音频文件。${fixNote}</div></div>
    <div class="stat-grid doctor-issues">
      ${issueCard('cover', doc.missing_cover, '缺封面', '内嵌封面与同目录 cover / folder / front 图片都没有的曲目。')}
      ${issueCard('lyrics', doc.missing_lyrics, '无歌词', '内嵌、同目录 .lrc / .krc 都未命中的曲目；可本地补查或在线匹配并写入 .lrc。')}
      ${issueCard('metadata', doc.missing_metadata, '标签不全', '标题、艺人或专辑仍为占位 / “未知”的曲目，可在线匹配或由文件名补全。')}
      ${issueCard('duplicates', doc.duplicate_files, '重复文件', `按文件内容 SHA-256 分组的重复曲目${(doc.duplicate_groups || 0) ? `（${doc.duplicate_groups} 组，每组保留 1 个）` : ''}；仅报告，不删除文件。`)}
      ${issueCard('naming', doc.naming_issues, '命名异常', '首尾有空格或点、含非法字符、文件名无意义（如 01.mp3）的曲目。')}
    </div>
    ${doctorIssuesHTML()}
    <div class="stat-grid">
      ${stat(S.stats?.trackCount ?? '—', '曲库曲目', `${S.stats?.withCover ?? 0} 首已有封面 · ${S.stats?.losslessCount ?? 0} 首无损`)}
      ${stat(fmtBytes(S.stats?.totalSize || 0), '曲库体积', `${S.stats?.trackCount ?? 0} 首 · ${fmtTotal(S.stats?.totalDurationMs || 0)}`)}
      ${stat(doc.missing_files || 0, '索引中缺失的文件', '上次扫描后找不到源文件的曲目；文件回来后重新扫描即可恢复。', (doc.missing_files || 0) === 0 ? 'good' : 'warn')}
      ${stat(totalIssues === 0 ? '健康' : totalIssues, '待处理项', totalIssues === 0 ? '这份曲库目前没有体检发现的问题。' : '汇总以上各项；可修复项先预览再写回。', totalIssues === 0 ? 'good' : '')}
    </div>
    <div class="hero-actions" style="margin-top:20px">
      <button class="btn primary" data-action="doctor-preview">${icon(pro ? 'sparkle' : 'lock', 16)} 自动修复 · 预览${pro ? '' : '（专业版）'}</button>
      <button class="btn soft" data-action="refresh-doctor">${icon('refresh', 16)} 重新体检</button>
      <button class="btn soft" data-action="scan">${icon('folder', 16)} 重新扫描曲库</button>
    </div>
    ${(S.doctorBatches || []).length ? `<div class="doctor-history"><h3>${icon('clock', 16)} 修复记录</h3><p class="card-desc">每个批次可整批回滚：恢复修改前的标签字段与原封面，并移除本次新增的 .lrc 文件。保留最近 20 批。</p>${batchRows}</div>` : ''}
    <div class="note">${icon('sparkle', 17)}<div><b>修复说明</b> 缺失标签与封面来自 iTunes Search（只发送曲名 / 艺人 / 时长，不发送音频文件）；歌词优先使用本地已有歌词，其次在同目录写入 .lrc（来源：QQ 音乐 / 酷狗 / 网易云音乐 / LRCLIB）。已有非空标签不会被覆盖；重复文件与命名异常目前仅报告。</div></div>`;
}

async function openDoctorPreview(opts = {}) {
  if (!proUnlocked()) {
    await ensurePro('曲库医生自动修复');
    return;
  }
  const req = {
    kinds: opts.kinds || null,
    onlineMetadata: opts.onlineMetadata !== false,
    onlineLyrics: opts.onlineLyrics !== false,
    offset: opts.offset || 0,
  };
  const wrap = openModal(
    `<h2>${icon('doctor', 20)} 修复预览</h2>
     <p class="modal-desc">${spinner()} 正在检查曲库并匹配标签 / 封面 / 歌词…${req.onlineMetadata || req.onlineLyrics ? '（包含在线匹配，可能需要等待）' : ''}</p>`,
    { className: 'modal-lg', dismissable: false }
  );
  let plan;
  try {
    plan = await api.doctorPreview(req);
  } catch (e) {
    closeModal(wrap);
    toast(`生成修复预览失败：${e.message || e}`, 'err', 3600);
    return;
  }
  closeModal(wrap);
  showDoctorPreviewModal(plan, req);
}

function showDoctorPreviewModal(plan, req) {
  const items = plan.items || [];
  const skipped = plan.skipped || [];
  const skippedHTML = skipped.length
    ? `<details class="doctor-skipped"><summary>未找到可用匹配（${skipped.length} 首）</summary><div class="doctor-skipped-list">${skipped
        .map((s) => `<div class="ds-row"><b>${esc(s.title || s.filename)}</b><span>${esc(s.artist || '')}${s.artist ? ' · ' : ''}${esc(s.reason)}</span></div>`)
        .join('')}</div></details>`
    : '';
  if (!items.length) {
    openModal(
      `<h2>${icon('doctor', 20)} 修复预览</h2>
       <p class="modal-desc">本次检查了 ${plan.candidateTotal} 首候选，没有可自动修复的内容。</p>
       ${skippedHTML}
       <div class="modal-foot">
         ${plan.truncated > 0 ? `<button class="btn soft" data-role="next">${icon('chevronRight', 14)} 继续预览下一批（剩 ${plan.truncated} 首）</button>` : ''}
         <button class="btn primary" data-dismiss>知道了</button>
       </div>`,
      {
        className: 'modal-lg',
        onMount(modal, close) {
          modal.querySelector('[data-role="next"]')?.addEventListener('click', () => {
            close();
            openDoctorPreview({ ...req, offset: plan.nextOffset });
          });
        },
      }
    );
    return;
  }
  const rowHTML = (it) => `<label class="doctor-plan-item">
      <input type="checkbox" data-role="pick" value="${it.trackId}" checked>
      <div class="dp-main">
        <div class="dp-title"><b>${esc(it.title || it.filename)}</b><span class="dp-sub">${esc(it.artist || '')}${it.album ? ` · ${esc(it.album)}` : ''}</span><span class="dp-source">${esc(it.source || '')}</span></div>
        <div class="dp-path" title="${esc(it.path)}">${esc(it.filename)}</div>
        ${it.matchNote ? `<div class="dp-note">${esc(it.matchNote)}</div>` : ''}
        <div class="dp-changes">${(it.changes || [])
          .map(
            (c) => `<div class="dp-change">
            <span class="dp-kind">${esc(c.label)}</span>
            <span class="dp-before">${esc(c.before)}</span>
            <span class="dp-arrow">→</span>
            <span class="dp-after">${esc(c.after)}</span>
            ${c.preview ? (c.kind === 'cover' && String(c.preview).startsWith('data:image/') ? `<img class="dp-cover" src="${c.preview}" alt="封面预览">` : `<span class="dp-lyric">${esc(c.preview)}</span>`) : ''}
            ${c.note ? `<span class="dp-tag">${esc(c.note)}</span>` : ''}
          </div>`
          )
          .join('')}</div>
      </div>
    </label>`;
  const html = `<h2>${icon('doctor', 20)} 修复预览</h2>
    <p class="modal-desc">本次检查 ${plan.candidateTotal} 首候选，可修复 <b>${items.length}</b> 首${skipped.length ? `，未找到匹配 ${skipped.length} 首` : ''}${plan.truncated > 0 ? `，还有 ${plan.truncated} 首未检查` : ''}。<b>预览不会改动任何文件</b>，确认后写入并记录回滚点。</p>
    <div class="doctor-plan-tools">
      <label class="dp-all"><input type="checkbox" data-role="all" checked> 全选</label>
      <span class="dp-hint">${plan.onlineMetadata ? '标签 / 封面：在线 iTunes 匹配' : '标签 / 封面：仅文件名推断（离线）'} · ${plan.onlineLyrics ? '歌词：本地优先，其次在线匹配' : '歌词：仅本地已有'}</span>
    </div>
    <div class="doctor-plan-list" data-role="list">${items.map(rowHTML).join('')}</div>
    ${skippedHTML}
    <div class="modal-foot">
      <button class="btn ghost" data-dismiss>取消</button>
      ${plan.truncated > 0 ? `<button class="btn soft" data-role="next">${icon('chevronRight', 14)} 下一批（剩 ${plan.truncated} 首）</button>` : ''}
      <button class="btn primary" data-role="apply">${icon('check', 16)} 应用选中项（<span data-role="count">${items.length}</span>）</button>
    </div>`;
  openModal(html, {
    className: 'modal-lg doctor-plan-modal',
    onMount(modal, close) {
      const picks = () => [...modal.querySelectorAll('input[data-role="pick"]')];
      const all = modal.querySelector('input[data-role="all"]');
      const applyBtn = modal.querySelector('[data-role="apply"]');
      const sync = () => {
        const n = picks().filter((p) => p.checked).length;
        const total = picks().length;
        const countEl = modal.querySelector('[data-role="count"]');
        if (countEl) countEl.textContent = String(n);
        if (all) {
          all.checked = n === total;
          all.indeterminate = n > 0 && n < total;
        }
        if (applyBtn) applyBtn.disabled = n === 0;
      };
      all?.addEventListener('change', () => {
        picks().forEach((p) => {
          p.checked = all.checked;
        });
        sync();
      });
      picks().forEach((p) => p.addEventListener('change', sync));
      sync();
      modal.querySelector('[data-role="next"]')?.addEventListener('click', () => {
        close();
        openDoctorPreview({ ...req, offset: plan.nextOffset });
      });
      applyBtn.addEventListener('click', async () => {
        const selected = picks().filter((p) => p.checked).map((p) => Number(p.value));
        if (!selected.length) return;
        applyBtn.disabled = true;
        applyBtn.innerHTML = `${spinner()} 正在写入…`;
        try {
          const res = await api.doctorApply(plan.id, selected);
          close();
          await refreshLibraryLight();
          openDoctorApplyResult(res);
          if (S.route.view === 'doctor') render();
        } catch (e) {
          toast(`写入失败：${e.message || e}`, 'err', 3600);
          applyBtn.disabled = false;
          applyBtn.innerHTML = `${icon('check', 16)} 应用选中项（<span data-role="count">${selected.length}</span>）`;
        }
      });
    },
  });
}

function openDoctorApplyResult(res) {
  const items = res.items || [];
  const okItems = items.filter((i) => i.ok);
  const failed = items.filter((i) => !i.ok);
  const okHTML = okItems
    .map((i) => `<div class="doctor-result-row"><span class="rr-ic ok">${icon('check', 13)}</span><div><b>${esc(i.title || i.path)}</b><div class="dr-changes">${(i.changes || []).map((c) => esc(c)).join(' · ') || '已更新'}</div></div></div>`)
    .join('');
  const failHTML = failed
    .map((i) => `<div class="doctor-result-row"><span class="rr-ic bad">${icon('x', 13)}</span><div><b>${esc(i.title || i.path)}</b><div class="dr-changes">${esc(i.error || '写入失败')}</div></div></div>`)
    .join('');
  openModal(
    `<h2>${icon('check', 20)} 修复完成</h2>
     <p class="modal-desc">已修复 <b>${res.fixedTracks}</b> 首（${res.applied} 项改动）${failed.length ? `，${failed.length} 项失败` : ''}。本次写入已记录为可回滚批次。</p>
     <div class="doctor-result-list">${okHTML}${failHTML}</div>
     <div class="modal-foot">
       ${res.applied > 0 ? `<button class="btn soft" data-role="rollback">${icon('refresh', 15)} 回滚本批</button>` : ''}
       <button class="btn primary" data-role="done">完成</button>
     </div>`,
    {
      className: 'modal-lg',
      onMount(modal, close) {
        modal.querySelector('[data-role="done"]')?.addEventListener('click', close);
        modal.querySelector('[data-role="rollback"]')?.addEventListener('click', async () => {
          close();
          await doctorRollbackFlow(res.batchId);
        });
      },
    }
  );
}

async function doctorRollbackFlow(batchId) {
  const ok = await confirmDialog({
    title: '回滚这批修复？',
    desc: '将恢复本批修改过的标签字段与原封面，并删除本次新增的 .lrc 歌词文件；不会删除音频文件本身。',
    okText: '回滚本批',
    cancelText: '取消',
  });
  if (!ok) return;
  try {
    const res = await api.doctorRollback(batchId);
    const failed = res.failed || [];
    if (failed.length) toast(`已回滚 ${res.restored} 项，${failed.length} 项失败：${failed[0].error}`, 'warn', 4200);
    else toast(`已回滚本批（${res.restored} 项）`, 'ok');
  } catch (e) {
    toast(`回滚失败：${e.message || e}`, 'err', 3600);
  }
  await refreshLibraryLight();
  if (S.route.view === 'doctor') render();
}

// ---------------------------------------------------------------------------- unlock / export page

function unlockVisibleFiles() {
  const u = S.unlock;
  return u.filter === 'all' ? u.files : u.files.filter((f) => f.isEncrypted);
}

function unlockSelectedFiles() {
  return S.unlock.files.filter((f) => S.unlock.selected.has(f.path));
}

function unlockRowHTML(f) {
  const u = S.unlock;
  const busy = !!u.busy;
  const checked = u.selected.has(f.path);
  const res = u.results[f.path];
  const imp = u.imports[f.path];
  const chips = [];
  if (!f.isEncrypted) chips.push(`<span class="ul-chip">普通音频</span>`);
  else if (f.cached) chips.push(`<span class="ul-chip ok" title="解码副本已存在，可直接导出">${icon('check', 11)} 已解码${f.cachedExt ? ` · ${esc(String(f.cachedExt).toUpperCase())}` : ''}</span>`);
  else chips.push(`<span class="ul-chip">未解码</span>`);
  if (res) {
    chips.push(
      res.ok
        ? `<span class="ul-chip ok" title="已导出到 ${esc(res.output || '')}">${icon('export', 11)} 已导出</span>`
        : `<span class="ul-chip err" title="${esc(res.error || '导出失败')}">${icon('x', 11)} 导出失败</span>`
    );
  }
  if (imp) {
    chips.push(
      imp.ok
        ? `<span class="ul-chip ok" title="已加入曲库${imp.trackId != null ? `（#${imp.trackId}）` : ''}">${icon('import', 11)} 已导入</span>`
        : `<span class="ul-chip err" title="${esc(imp.error || '导入失败')}">${icon('x', 11)} 导入失败</span>`
    );
  }
  return `<div class="ul-row${checked ? ' selected' : ''}${f.isEncrypted ? '' : ' plain'}" data-unlock-row="${esc(f.path)}">
    <label class="ul-check"><input type="checkbox" data-unlock-check="one" data-path="${esc(f.path)}"${checked ? ' checked' : ''}${busy ? ' disabled' : ''} aria-label="选择 ${esc(f.name)}" /></label>
    <div class="ul-main">
      <div class="ul-name" title="${esc(f.path)}">${esc(f.name)}</div>
      <div class="ul-sub" title="${esc(f.path)}">${esc(f.path)}</div>
    </div>
    <div class="ul-kind">${f.isEncrypted ? `<span class="src-badge" title="加密音频（${esc(f.kindLabel)}）">${icon('lock', 10)} ${esc(f.kindLabel)}</span>` : `<span class="ul-plain-tag">${esc(f.kindLabel)}</span>`}</div>
    <div class="ul-size">${fmtBytes(f.size)}</div>
    <div class="ul-state">${chips.join('')}</div>
    <div class="ul-act">
      <button class="btn soft sm" data-action="unlock-export-one" data-path="${esc(f.path)}"${busy ? ' disabled' : ''} title="${f.isEncrypted ? '解锁并导出这个文件' : '导出这个普通音频的副本或转成 MP3 / FLAC / WAV'}">${icon('export', 14)} 导出</button>
      <button class="btn ghost sm" data-action="unlock-import-one" data-path="${esc(f.path)}"${busy ? ' disabled' : ''} title="解码并加入曲库">${icon('import', 14)} 导入</button>
    </div>
  </div>`;
}

function unlockResultsHTML() {
  const u = S.unlock;
  const rows = [];
  let expOk = 0;
  let expFail = 0;
  let impOk = 0;
  let impFail = 0;
  for (const f of u.files) {
    const r = u.results[f.path];
    if (r) {
      if (r.ok) {
        expOk++;
        rows.push(`<div class="ul-res-row ok"><span class="ul-res-ic">${icon('check', 15)}</span><div class="ul-res-main"><div class="ul-res-name">${esc(f.name)} <span class="ul-res-arrow">→</span> <span class="ul-res-out" title="${esc(r.output || '')}">${esc(r.output || '')}</span></div><div class="ul-res-sub">${esc(String(r.ext || '').toUpperCase() || '文件')} · ${fmtBytes(r.bytes || 0)}</div></div>${r.output ? `<button class="btn ghost sm" data-action="unlock-reveal-output" data-path="${esc(r.output)}">${icon('folder', 14)} 打开所在目录</button>` : ''}</div>`);
      } else {
        expFail++;
        rows.push(`<div class="ul-res-row err"><span class="ul-res-ic">${icon('x', 15)}</span><div class="ul-res-main"><div class="ul-res-name">${esc(f.name)}</div><div class="ul-res-sub">${esc(r.error || '导出失败')}</div></div></div>`);
      }
    }
    const im = u.imports[f.path];
    if (im) {
      if (im.ok) {
        impOk++;
        rows.push(`<div class="ul-res-row ok"><span class="ul-res-ic">${icon('check', 15)}</span><div class="ul-res-main"><div class="ul-res-name">${esc(f.name)}</div><div class="ul-res-sub">已加入曲库${im.trackId != null ? ` · 曲库编号 #${im.trackId}` : ''}</div></div></div>`);
      } else {
        impFail++;
        rows.push(`<div class="ul-res-row err"><span class="ul-res-ic">${icon('x', 15)}</span><div class="ul-res-main"><div class="ul-res-name">${esc(f.name)}</div><div class="ul-res-sub">${esc(im.error || '导入失败')}</div></div></div>`);
      }
    }
  }
  if (!rows.length) return '';
  const summary = [];
  if (expOk || expFail) summary.push(`导出成功 ${expOk} 个${expFail ? `，失败 ${expFail} 个` : ''}`);
  if (impOk || impFail) summary.push(`导入成功 ${impOk} 首${impFail ? `，失败 ${impFail} 个` : ''}`);
  return `<div class="card">
    <h3>${icon('list', 18)} 处理结果</h3>
    <p class="card-desc">${esc(summary.join('；'))}。导出的文件不会覆盖已有文件（重名时自动追加序号），失败原因显示在对应条目下方。</p>
    <div class="ul-res-list">${rows.join('')}</div>
    ${u.importedIds.length ? `<div class="hero-actions"><button class="btn primary sm" data-action="unlock-play-imported">${icon('play', 15)} 播放刚导入的 ${u.importedIds.length} 首歌曲</button></div>` : ''}
  </div>`;
}

async function viewUnlock() {
  S.unlockStatus = await api.unlockStatus().catch(() => S.unlockStatus);
  if (S.unlockStatus?.cache) S.unlockCache = S.unlockStatus.cache;
  const u = S.unlock;
  const st = S.unlockStatus;
  const cache = st?.cache || S.unlockCache || { files: 0, bytes: 0, dir: '', kugouDb: false };
  const qqInfo = qqMusicStatusInfo();
  const kugou = !!(st ? st.kugouDb : cache.kugouDb);
  const kugouPath = (st && st.kugouDbPath) || '';
  const mac = isMacDesktop();
  const kugouHint = kugou
    ? `已找到酷狗数据库${kugouPath ? `：<span class="ul-dir" title="${esc(kugouPath)}">${esc(kugouPath)}</span>` : ''}，KGG 可直接解码。`
    : mac
      ? 'macOS 没有默认数据库路径。KGM / KGMA / VPR 不需要数据库；要解码 KGG，请点击下方「选择 KGMusicV3.db…」指定酷狗客户端的数据库文件。'
      : '未检测到本机酷狗客户端数据库；KGG 需要它来解密，请安装并登录酷狗客户端后重试，或点击下方「选择 KGMusicV3.db…」手动指定。';
  const ekeyDesc = mac
    ? '仅新版 QQ 音乐 musicex / STag 容器需要。macOS 无法自动读取 QQ 音乐登录态，请填写要解密那个文件的 eKey（每首歌的 eKey 不同，一次解密一首）；留空时只能解密文件内自带 eKey 的 QMC / QTag 文件。只在本机使用，不会写入曲库。'
    : '仅新版 QQ 音乐 musicex / STag 容器需要。留空时自动从本机 QQ 音乐客户端获取；自动获取失败（例如客户端未运行）时可把通过其他方式取得的 eKey 填在这里，只在本机使用，不会写入曲库。';
  const busy = u.busy;

  const encCount = u.files.filter((f) => f.isEncrypted).length;
  const plainCount = u.files.length - encCount;
  const visible = unlockVisibleFiles();
  const selFiles = unlockSelectedFiles();
  const selPlain = selFiles.filter((f) => !f.isEncrypted).length;
  const visSel = visible.filter((f) => u.selected.has(f.path)).length;
  const allChecked = visible.length > 0 && visSel === visible.length;
  const busyPct = busy?.total ? Math.round((busy.done / busy.total) * 100) : 0;
  const busyName = busy?.current ? String(busy.current).split(/[\\/]/).pop() : '';
  const busyText = busy ? (busy.kind === 'export' ? `正在解锁并导出：${esc(busyName)}` : `正在导入曲库：${esc(busyName)}`) : '';

  const listHTML = u.files.length
    ? `<div class="ul-tabs">
        <button class="ul-tab${u.filter === 'encrypted' ? ' active' : ''}" data-action="unlock-filter" data-filter="encrypted">${icon('lock', 14)} 加密音乐 <span class="ul-tab-n">${encCount}</span></button>
        <button class="ul-tab${u.filter === 'all' ? ' active' : ''}" data-action="unlock-filter" data-filter="all">全部音频 <span class="ul-tab-n">${u.files.length}</span></button>
        <span class="ul-tabs-spacer"></span>
        <label class="ul-selall"><input type="checkbox" data-unlock-check="all"${allChecked ? ' checked' : ''}${busy ? ' disabled' : ''} /> 全选当前列表</label>
      </div>
      <div class="ul-toolbar">
        <div class="ul-selinfo">已选 <b>${selFiles.length}</b> 个文件${selPlain ? `（其中 ${selPlain} 个普通音频）` : ''}</div>
        <div class="ul-toolbar-actions">
          <button class="btn primary sm" data-action="unlock-export-selected"${!selFiles.length || busy ? ' disabled' : ''}>${icon('export', 15)} <span class="ul-btn-label">解锁并导出所选${selFiles.length ? `（${selFiles.length}）` : ''}</span></button>
          <button class="btn soft sm" data-action="unlock-import-selected"${!selFiles.length || busy ? ' disabled' : ''}>${icon('import', 15)} <span class="ul-btn-label">导入所选到曲库${selFiles.length ? `（${selFiles.length}）` : ''}</span></button>
        </div>
      </div>
      <div class="ul-list">${visible.length ? visible.map(unlockRowHTML).join('') : `<div class="ul-empty small">${icon('lock', 22)}<span>${u.filter === 'encrypted' ? '当前没有加密音乐。' : '列表为空。'}${plainCount ? ' 切到“全部音频”可以看到普通音频。' : ''}</span></div>`}</div>`
    : `<div class="ul-empty">${icon('sparkle', 24)}<span>还没有添加音乐。点击上面的按钮选择文件或文件夹，或把文件 / 文件夹直接拖进窗口。</span></div>`;

  return `<div class="cards">
    <div class="card">
      <h3>${icon('lock', 18)} 加密音乐解锁与导出</h3>
      <p class="card-desc">把本地下载的加密音频在本机解锁成可播放的明文文件，或转成 MP3 / FLAC / WAV。支持网易云 NCM，酷狗 KGM / KGMA / VPR / KGG，酷我 KWM，QQ 音乐 QMC（qmc* / qflac / mflac / mgg 等）。<b>解密只在本机进行，源文件只读、不会被修改或上传</b>；明文缓存在应用数据目录里，可随时清空。</p>
      <div class="stat-grid">
        <div class="stat-card">
          <div class="num">${cache.files || 0}</div>
          <div class="label">解码缓存</div>
          <div class="hint">占用 ${fmtBytes(cache.bytes || 0)}<br/><span class="ul-dir" title="${esc(cache.dir || '')}">${esc(cache.dir || '—')}</span></div>
        </div>
        <div class="stat-card">
          <div class="num ${qqInfo.cls}">${qqInfo.num}</div>
          <div class="label">QQ 音乐密钥（musicex / STag）</div>
          <div class="hint">${qqInfo.hint}</div>
        </div>
        <div class="stat-card">
          <div class="num ${kugou ? 'good' : 'warn'}">${kugou ? '已就绪' : '未找到'}</div>
          <div class="label">酷狗数据库（KGG）</div>
          <div class="hint">${kugouHint}</div>
        </div>
      </div>
      <div class="hero-actions" style="margin-top:14px">
        <button class="btn soft sm" data-action="unlock-pick-kugou-db"${busy ? ' disabled' : ''}>${icon('folder', 15)} 选择 KGMusicV3.db…</button>
        ${kugouPath ? `<button class="btn ghost sm" data-action="unlock-clear-kugou-db"${busy ? ' disabled' : ''}>清除已选数据库</button>` : ''}
        <span class="hero-meta" style="margin:0 0 0 4px"><span>KGM / KGMA / VPR 无需数据库</span></span>
      </div>
      <div class="hero-actions" style="margin-top:10px">
        ${cache.files ? `<button class="btn soft sm" data-action="reveal-unlock-cache">${icon('folder', 15)} 打开解码缓存目录</button>` : ''}
        <button class="btn soft sm" data-action="clear-unlock-cache"${cache.files && !busy ? '' : ' disabled'}>${icon('trash', 15)} 清空解码缓存</button>
      </div>
    </div>

    <div class="card">
      <h3>${icon('folder', 18)} 选择要解锁的音乐</h3>
      <p class="card-desc">添加文件或文件夹（文件夹会递归查找其中的音频与加密音乐，最多 3000 个），也可以直接把文件或文件夹拖进窗口。添加后加密音乐会自动勾选。</p>
      <div class="hero-actions" style="margin-top:10px">
        <button class="btn primary" data-action="unlock-pick-files"${busy ? ' disabled' : ''}>${icon('fileText', 16)} 添加文件…</button>
        <button class="btn soft" data-action="unlock-pick-folder"${busy ? ' disabled' : ''}>${icon('folder', 16)} 添加文件夹…</button>
        ${u.files.length ? `<button class="btn ghost" data-action="unlock-clear-list"${busy ? ' disabled' : ''}>${icon('trash', 16)} 清空列表</button>` : ''}
      </div>
      <div id="unlockProgress" class="ul-progress"${busy ? '' : ' hidden'}>
        <div class="ulp-top"><span class="ulp-title">${busyText}</span><span class="ulp-count">${busy ? `${busy.done} / ${busy.total} · ${busyPct}%` : ''}</span></div>
        <div class="ulp-bar"><div class="ulp-fill" style="width:${busyPct}%"></div></div>
      </div>
      ${listHTML}
    </div>

    <div class="card">
      <h3>${icon('export', 18)} 导出设置</h3>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">输出目录</div>
          <div class="sr-desc">${u.destDir ? `导出到：<span class="ul-dir" title="${esc(u.destDir)}">${esc(u.destDir)}</span>` : '默认导出到每个源文件所在的文件夹；同名文件不会覆盖，会自动追加序号。'}</div>
        </div>
        <div class="sr-side" style="flex-wrap:wrap;justify-content:flex-end">
          <button class="btn soft sm" data-action="unlock-pick-dest"${busy ? ' disabled' : ''}>${icon('folder', 15)} 选择目录…</button>
          ${u.destDir ? `<button class="btn ghost sm" data-action="unlock-reveal-dest">${icon('folder', 15)} 打开</button><button class="btn ghost sm" data-action="unlock-clear-dest"${busy ? ' disabled' : ''}>恢复默认</button>` : ''}
        </div>
      </div>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">输出格式</div>
          <div class="sr-desc">原样保留：输出解码后的明文，保留原始格式（FLAC / MP3 / OGG 等）。转为 MP3：用内置 ffmpeg 输出 320 kbps MP3。转为 FLAC：无损转码为 FLAC（带封面与标签）。转为 WAV：无损输出未压缩 PCM（16/24 bit，不含封面）。本身已是目标格式时直接复制。</div>
        </div>
        <div class="sr-side">
          <div class="ul-seg" role="group" aria-label="输出格式">
            <button class="ul-seg-btn${u.format === 'original' ? ' active' : ''}" data-action="unlock-format" data-format="original"${busy ? ' disabled' : ''}>原样保留</button>
            <button class="ul-seg-btn${u.format === 'mp3' ? ' active' : ''}" data-action="unlock-format" data-format="mp3"${busy ? ' disabled' : ''}>转为 MP3</button>
            <button class="ul-seg-btn${u.format === 'flac' ? ' active' : ''}" data-action="unlock-format" data-format="flac"${busy ? ' disabled' : ''}>转为 FLAC</button>
            <button class="ul-seg-btn${u.format === 'wav' ? ' active' : ''}" data-action="unlock-format" data-format="wav"${busy ? ' disabled' : ''}>转为 WAV</button>
          </div>
        </div>
      </div>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">手动 eKey（可选）</div>
          <div class="sr-desc">${ekeyDesc}</div>
        </div>
        <div class="sr-side"><input id="unlockEkeyInput" class="input ul-ekey" type="text" placeholder="${mac ? 'macOS 请填写 eKey' : '留空自动获取'}" value="${esc(u.ekey)}" autocomplete="off" spellcheck="false"${busy ? ' disabled' : ''} /></div>
      </div>
      <div class="note" style="margin-top:4px">${icon('info', 17)}<div>解锁不会改动或删除源文件；输出文件与源文件同名（扩展名换成真实明文格式），重名时自动追加 “ (1)”。清空解码缓存不会影响已经导出的文件。</div></div>
    </div>

    ${unlockResultsHTML()}
  </div>`;
}

function outputModeLabel(out) {
  if (out.mode !== 'exclusive') return '共享（经系统混音）';
  return out.bitPerfect ? '独占（bit-perfect）' : `独占（未重采样，按 ${sampleBits(out.sampleFormat)} 位输出）`;
}

function outputResampleText(out) {
  if (!out.sourceSampleRate) return '—（未播放）';
  if (!out.resampled) {
    if (out.mode === 'exclusive') {
      return out.bitPerfect
        ? '否 · 独占直通（bit-perfect）'
        : `否 · 独占输出未重采样（设备仅接受 ${sampleBits(out.sampleFormat)} 位 PCM）`;
    }
    return out.followRate ? '否 · 采样率跟随，无重采样' : '否 · 曲目采样率与输出一致';
  }
  return `是（${fmtHz(out.sourceSampleRate)} → ${fmtHz(out.sampleRate)}，引擎重采样）`;
}

function viewPro() {
  const p = S.player;
  const t = p.current;
  const out = p.output;
  const outHTML = out
    ? `<div class="kv">
        <div class="k">输出后端</div><div class="v">${esc(out.backend)}</div>
        <div class="k">输出设备</div><div class="v">${esc(out.device)}</div>
        <div class="k">输出采样率</div><div class="v">${out.sampleRate} Hz</div>
        <div class="k">通道数</div><div class="v">${out.channels}</div>
        <div class="k">采样格式</div><div class="v">${esc(out.sampleFormat)}</div>
        <div class="k">输出模式</div><div class="v">${esc(outputModeLabel(out))}</div>
        <div class="k">曲目原始采样率</div><div class="v">${out.sourceSampleRate ? `${out.sourceSampleRate} Hz` : '—（未播放）'}</div>
        <div class="k">引擎重采样</div><div class="v">${esc(outputResampleText(out))}</div>
        <div class="k">采样率跟随</div><div class="v">${out.followRate ? '已开启' : '已关闭'}</div>
      </div>${out.note ? `<div class="note" style="margin-top:10px">${icon('info', 17)}<div>${esc(out.note)}</div></div>` : ''}`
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
    ['独占输出', 'WASAPI Exclusive，按曲目原始采样率直通声卡（bit-perfect）', true, '已完成'],
    ['采样率跟随', '切歌按曲目采样率重开输出，不做重采样；规格徽标如实显示', true, '已完成'],
    ['ASIO', '专业声卡低延迟输出（Windows）', false, 'P1'],
    ['10 段图形均衡', '31 Hz – 16 kHz 实时均衡，内置与自定义预设', true, '已完成'],
    ['卷积 / 房间校正', 'FIR 卷积与房间校正', false, 'P1'],
    ['DSD / DoP', 'DSF / DFF 原生或 DoP 输出', false, 'P1'],
    ['高级可视化', '实时频谱分析、示波器、立体声 VU 表', true, '已完成'],
  ];
  return `<div class="cards">
    <div class="card">
      <h3>${icon('speaker', 18)} 输出后端</h3>
      <p class="card-desc">Amber 支持系统默认输出设备的<b>共享模式</b>与 Windows <b>WASAPI 独占模式</b>（bit-perfect，绕过系统混音器）。开启「采样率跟随」后，输出流会按曲目原始采样率重新打开；设备不接受或独占被占用时自动回退，并在下方如实标注是否发生重采样。可在 <b>设置 → 常规设置 → 输出模式 / 采样率跟随</b> 中切换。</p>
      ${outHTML}
    </div>
    ${eqProCardHTML()}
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

// 粗略判断是否 macOS（WebView 的 UA）：macOS 缺少 Windows 专属的 QQ 音乐登录态读取，
// 也没有酷狗数据库的默认路径，界面文案据此给出对应说明。
function isMacDesktop() {
  const ua = (typeof navigator !== 'undefined' && (navigator.userAgent || navigator.platform)) || '';
  return /Macintosh|Mac OS X/i.test(ua) && !/iPhone|iPad|iPod/i.test(ua);
}

// 本机 QQ 音乐客户端状态（musicex / STag 自动获取 eKey 的前提），供设置页与解锁页共用。
function qqMusicStatusInfo() {
  const qq = S.unlockStatus?.qqmusic;
  if (!qq) {
    return {
      num: '—',
      cls: '',
      hint: '正在读取 QQ 音乐客户端状态…',
      short: '读取中',
    };
  }
  if (!qq.supported) {
    return {
      num: '手动',
      cls: '',
      hint: isMacDesktop()
        ? 'macOS 无法自动读取 QQ 音乐登录态。新版 QQ 音乐 musicex / STag 文件请在下方手动填写该文件的 eKey（每首歌的 eKey 不同，一次解密一首）。'
        : '自动读取本机 QQ 音乐登录态目前仅支持 Windows；可在下方手动填写 eKey。',
      short: '自动读取仅支持 Windows，可手动填写 eKey',
    };
  }
  if (qq.processRunning && qq.accountFound) {
    return {
      num: '可用',
      cls: 'good',
      hint: qq.cookieToken ? '检测到 QQ 音乐已登录，解锁 musicex 时会自动获取 eKey。' : '检测到已登录的 QQ 音乐客户端；解锁 musicex 时会从客户端自动获取 eKey。',
      short: 'QQ 音乐已运行并登录，musicex 可自动获取 eKey',
    };
  }
  if (qq.processRunning) {
    return {
      num: '未登录',
      cls: 'warn',
      hint: 'QQ 音乐正在运行但尚未登录；登录后即可自动获取 musicex 的 eKey。',
      short: 'QQ 音乐已运行但未登录，请先登录',
    };
  }
  if (qq.accountFound) {
    return {
      num: '未运行',
      cls: 'warn',
      hint: '已找到 QQ 音乐账号配置，但客户端未运行。请启动并登录 QQ 音乐桌面版（保持运行）后再解锁 musicex。',
      short: 'QQ 音乐未运行，请启动并保持登录后重试',
    };
  }
  return {
    num: '未就绪',
    cls: 'warn',
    hint: '未检测到 QQ 音乐客户端。请安装、启动并登录 QQ 音乐桌面版；也可在下方手动填写 eKey。',
    short: '未检测到 QQ 音乐客户端，可手动填写 eKey',
  };
}

function settingsTabsHTML() {
  return `<div class="settings-tabs" role="tablist" aria-label="设置分区">${SETTINGS_TABS.map(
    ([id, label, ic]) =>
      `<button class="settings-tab ${S.settingsTab === id ? 'active' : ''}" data-action="settings-tab" data-tab="${id}" role="tab" aria-selected="${S.settingsTab === id}">${icon(ic, 16)}<span>${label}</span></button>`
  ).join('')}</div>`;
}

function viewSettings() {
  return `<div class="settings-shell"><div class="settings-tabs-bar">${settingsTabsHTML()}</div><div class="settings-pane" id="settingsPane">${settingsPaneHTML()}</div></div>`;
}

function rerenderSettingsPane() {
  const pane = $('settingsPane');
  if (!pane) return;
  const top = $('view')?.scrollTop || 0;
  pane.innerHTML = settingsPaneHTML();
  const view = $('view');
  if (view) view.scrollTop = top;
  if (S.settingsTab === 'dlyrics') syncDlPreview();
}

function settingsPaneHTML() {
  switch (S.settingsTab) {
    case 'license':
      return licenseTabHTML();
    case 'skin':
      return skinTabHTML();
    case 'dlyrics':
      return dlTabHTML();
    case 'shortcuts':
      return scTabHTML();
    case 'network':
      return networkTabHTML();
    case 'about':
      return aboutTabHTML();
    default:
      return generalTabHTML();
  }
}

// ---- 授权激活（离线激活码 + 专业功能试用）

function proUnlocked() {
  return !!(S.license && S.license.pro);
}

function licenseBadgeHTML(lic) {
  if (!lic) return '';
  if (lic.state === 'activated') return `<span class="lic-badge ok">${icon('shield', 13)} 专业版 · 已激活</span>`;
  if (lic.state === 'trial') return `<span class="lic-badge trial">${icon('sparkle', 13)} 免费试用 · 剩余 ${lic.trialDaysLeft} 天</span>`;
  return `<span class="lic-badge off">${icon('lock', 13)} 免费版 · 试用已结束</span>`;
}

function licenseTabHTML() {
  const lic = S.license;
  if (!lic) {
    return `<div class="cards"><div class="card"><h3>${icon('key', 18)} 授权激活</h3><p class="card-desc">正在读取授权状态…</p></div></div>`;
  }
  const activated = !!lic.activated;
  const rows = [];
  if (activated) {
    rows.push(`<div class="k">授权类型</div><div class="v">专业版（${esc(lic.plan === 'std' ? '标准版' : lic.plan)}）</div>`);
    rows.push(`<div class="k">有效期</div><div class="v">${lic.expiresAt ? `至 ${esc(fmtDate(lic.expiresAt).slice(0, 10))}` : '永久有效'}</div>`);
    if (lic.reference) rows.push(`<div class="k">授权备注</div><div class="v">${esc(lic.reference)}</div>`);
    rows.push(`<div class="k">设备绑定</div><div class="v">${lic.boundMachine ? `绑定本机（<span class="mono">${esc(lic.boundMachine)}</span>）` : '不绑定设备（可在任意电脑使用）'}</div>`);
  } else if (lic.state === 'trial') {
    rows.push(`<div class="k">当前版本</div><div class="v">免费版（专业功能试用中）</div>`);
    rows.push(`<div class="k">试用期</div><div class="v">剩余 ${lic.trialDaysLeft} 天，${esc(fmtDate(lic.trialEndsAt).slice(0, 10))} 结束</div>`);
  } else {
    rows.push(`<div class="k">当前版本</div><div class="v">免费版（专业功能试用已结束）</div>`);
  }
  rows.push(`<div class="k">本机机器码</div><div class="v"><span class="mono lic-code">${esc(lic.machineCode || '—')}</span> <button class="btn ghost sm" data-action="license-copy-machine">${icon('clipboard', 14)} 复制</button></div>`);
  const warn = lic.keyError ? `<div class="lic-warn">${icon('info', 15)} 已保存的激活码未生效：${esc(lic.keyError)}</div>` : '';
  const stateHint = activated
    ? '已激活专业版，所有专业功能可用。如需更换激活码，在下方输入新的激活码并点击「激活新激活码」。'
    : lic.state === 'trial'
      ? '专业功能（在线歌词、在线搜索专辑 / 艺人图片、音乐导出、歌单导入导出、批量标签编辑）正在免费试用，试用结束后输入激活码即可继续使用。'
      : '专业功能试用已结束，输入激活码后即可继续使用；本地曲库、播放、本地歌词、音效与歌单管理等免费功能不受影响。';
  const actionRow = activated ? `<button class="btn ghost" data-action="license-remove">移除本机激活</button>` : '';
  return `<div class="cards">
    <div class="card">
      <div class="lic-head">
        <h3>${icon('key', 18)} 授权激活</h3>
        ${licenseBadgeHTML(lic)}
      </div>
      <p class="card-desc">${esc(stateHint)}</p>
      ${warn}
      <div class="kv lic-kv">${rows.join('')}</div>
      <div class="lic-activate">
        <label class="lic-label" for="licKeyInput">输入激活码</label>
        <textarea class="input lic-key-input" id="licKeyInput" spellcheck="false" autocomplete="off" placeholder="粘贴以 AMBER- 开头的激活码，或整份许可文件内容（由授权方提供）"></textarea>
        <div class="lic-actions">
          <button class="btn primary" data-action="license-activate">${icon('shield', 16)} ${activated ? '激活新激活码' : '激活'}</button>
          <button class="btn ghost" data-action="license-import">${icon('import', 16)} 从文件导入</button>
          ${actionRow}
        </div>
      </div>
      <p class="lic-note">收到授权方发来的 <code>.lic</code> 许可文件时，点「从文件导入」选择该文件即可，无需手动输入长激活码；也可把文件内容整段粘贴到输入框。激活码使用 Ed25519 签名离线校验，只保存在本机数据库，不联网、不上传机器码与任何使用数据。</p>
    </div>
    <div class="card">
      <h3>${icon('info', 18)} 版本功能说明</h3>
      <div class="lic-feats">
        <div class="lic-feat">
          <div class="lic-feat-title">免费版（永久可用）</div>
          <ul>
            <li>本地曲库扫描，专辑 / 艺人 / 流派浏览与搜索</li>
            <li>本地与加密音频播放、本地歌词（内嵌 / 同目录 .lrc / .krc / 手动导入）与桌面歌词</li>
            <li>10 段均衡器、音效、可视化与皮肤</li>
            <li>歌单新建与管理、收藏、最近播放、曲库医生</li>
            <li>加密音乐解密缓存与导入曲库</li>
          </ul>
        </div>
        <div class="lic-feat">
          <div class="lic-feat-title">专业版（激活后 / 7 天试用期内）</div>
          <ul>
            <li>在线歌词（QQ 音乐 / 酷狗 / 网易云 / LRCLIB）</li>
            <li>在线搜索专辑 / 艺人图片（自动搜索并获取歌手照片）</li>
            <li>音乐导出：音频转码与批量导出（原样复制或转成 MP3、AAC、FLAC、Opus、WAV，可改写导出文件的标签与封面）</li>
            <li>加密音乐解锁导出（解密为可播放的明文文件，或转为 MP3 / FLAC / WAV）</li>
            <li>歌单导入与导出（M3U8 / JSON / CSV）</li>
            <li>批量标签编辑（写回标签与封面并同步曲库）</li>
          </ul>
        </div>
      </div>
      <div class="kv lic-kv">
        <div class="k">换电脑 / 重装</div><div class="v">未绑定设备的激活码可直接继续使用；绑定设备的激活码请把新机器码发给授权方重新签发。移除本机激活不会重置 7 天试用。</div>
        <div class="k">授权获取</div><div class="v">激活码由授权方发放；默认发放不绑定设备的激活码，无需提供机器码；如授权方要求绑定设备，再提供「本机机器码」。</div>
      </div>
    </div>
  </div>`;
}

function proLockedPage(title, desc) {
  const lic = S.license || {};
  const extra = lic.keyError ? `已保存的激活码未生效：${lic.keyError}。` : '';
  const why = lic.state === 'expired' ? `专业功能试用已结束，当前未激活。${extra}` : '当前未激活。';
  return `<div class="cards">
    <div class="card lic-locked">
      <div class="lic-locked-ic">${icon('lock', 26)}</div>
      <h3>${esc(title)} · 专业版功能</h3>
      <p class="card-desc">${esc(desc)}</p>
      <p class="card-desc">${esc(why)}输入激活码后即可使用，本地曲库、播放、本地歌词、音效与歌单管理等免费功能不受影响。</p>
      <div class="hero-actions" style="margin-top:12px">
        <button class="btn primary" data-action="go-license">${icon('key', 16)} 前往授权激活</button>
      </div>
    </div>
  </div>`;
}

async function ensurePro(featureLabel) {
  if (proUnlocked()) return true;
  const lic = S.license || {};
  const extra = lic.keyError ? `（已保存的激活码未生效：${lic.keyError}）` : '';
  const ok = await confirmDialog({
    title: `「${featureLabel}」是专业版功能`,
    desc: `专业功能试用已结束，当前未激活。${extra}输入激活码后即可继续使用，本地曲库、播放、本地歌词、音效与歌单管理等免费功能不受影响。`,
    okText: '去激活',
    cancelText: '暂不',
  });
  if (ok) {
    S.settingsTab = 'license';
    nav('settings');
  }
  return false;
}

// ---- 常规设置

function generalTabHTML() {
  const s = S.stats || {};
  const reduce = S.settings.reduce_motion === '1';
  const closeToTray = S.settings.close_to_tray !== '0';
  const out = S.player.output;
  const outPrefs = S.outputPrefs || { exclusive: false, followRate: true };
  const assoc = S.assoc;
  const unlockCache = S.unlockCache;
  const unlockQqHint = `本机 QQ 音乐状态：${qqMusicStatusInfo().short}。`;
  const macDesk = isMacDesktop();
  const kugouSupportText = macDesk
    ? `KGG 需要酷狗客户端的数据库：macOS 没有默认路径${unlockCache?.kugouDb ? '（已指定）' : '（未指定）'}，请到解锁页点击「选择 KGMusicV3.db…」指定；KGM / KGMA / VPR 不需要数据库。`
    : `KGG 需要本机酷狗客户端的数据库（${unlockCache?.kugouDb ? '已检测到' : '未检测到'}），可在解锁页点击「选择 KGMusicV3.db…」手动指定。`;
  const qqSupportText = macDesk
    ? '新版 QQ 音乐 musicex / STag 容器不含密钥：macOS 无法自动读取 QQ 音乐登录态，需在解锁页手动填写要解密文件的 eKey（每首歌的 eKey 不同，一次解密一首）。'
    : '新版 QQ 音乐 musicex / STag 容器不含密钥：琥珀会在本机自动读取已登录的 QQ 音乐客户端登录态，向 QQ 音乐换取该文件的 eKey 后解码（需 QQ 音乐桌面版保持运行并已登录；也可在解锁页手动填写 eKey）。';
  const assocSupported = !!(assoc && assoc.supported);
  const assocRegistered = assocSupported && assoc.registered;
  const assocState = !assoc
    ? '正在读取状态…'
    : !assocSupported
      ? '当前系统由安装包声明文件关联；应用内自动注册目前仅支持 Windows。'
      : assocRegistered
        ? `已注册。右键音频文件 → “打开方式”即可看到 琥珀 Amber；启动时也会自动保持最新。<br/>当前程序：${esc(assoc.exe)}`
        : assoc.registeredExe
          ? `已注册的路径与当前程序不同：${esc(assoc.registeredExe)}。点击“重新注册”会更新为当前程序。`
          : '尚未注册。点击“注册到打开方式”后，右键音频文件即可看到 琥珀 Amber（不会修改当前默认播放器）。';
  const rootRows = S.roots.length
    ? S.roots.map(
        (r) => `<div class="root-row">
            <div class="folder-ic">${icon('folder', 18)}</div>
            <div class="root-main"><div class="root-path" title="${esc(r.path)}">${esc(r.path)}</div><div class="root-meta">${r.trackCount} 首 · 上次扫描：${esc(fmtRelative(r.lastScanAt))}</div></div>
            <button class="icon-btn" data-action="remove-root" data-path="${esc(r.path)}" title="从索引移除（不会删除文件）">${icon('trash', 16)}</button>
          </div>`
      ).join('')
    : `<p class="card-desc" style="margin-top:10px">还没有添加任何音乐文件夹。</p>`;

  return `<div class="cards">
    <div class="card">
      <h3>${icon('speaker', 18)} 播放与外观</h3>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">当前输出</div><div class="sr-desc">${out ? `${esc(out.backend)} · ${esc(out.device)} · ${out.sampleRate} Hz / ${out.channels} 声道 / ${esc(out.sampleFormat)}${out.sourceSampleRate ? ` · 曲目 ${fmtHz(out.sourceSampleRate)}${out.resampled ? '（已重采样）' : '（未重采样）'}` : ''}${out.note ? `<br/><span class="out-note">${esc(out.note)}</span>` : ''}` : '未找到音频输出设备'}</div></div>
        <div class="sr-side"><button class="btn soft sm" data-action="open-pro">${icon('wave', 15)} 技术信息</button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">输出模式</div><div class="sr-desc">共享：经系统混音器播放，稳定、多个程序可同时发声；独占：Windows WASAPI Exclusive，按曲目原始采样率与位深直接输出到声卡（bit-perfect），绕过系统混音器。设备被占用或不支持该格式时自动回退共享，并在「技术信息」中说明原因。切换立即生效并保持当前播放位置。</div></div>
        <div class="sr-side"><div class="ul-seg" role="group" aria-label="输出模式">
          <button class="ul-seg-btn${outPrefs.exclusive ? '' : ' active'}" data-action="output-mode" data-mode="shared">共享</button>
          <button class="ul-seg-btn${outPrefs.exclusive ? ' active' : ''}" data-action="output-mode" data-mode="exclusive">独占</button>
        </div></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">采样率跟随</div><div class="sr-desc">切歌时若曲目采样率与当前输出不同，会按曲目原始采样率（44.1 / 48 / 88.2 / 96 / 176.4 / 192 kHz…）重新打开输出，音频引擎不做重采样；设备不接受该采样率时自动回退到设备默认采样率，并在聆听页与专业页如实标注。关闭后始终使用设备默认采样率，必要时重采样。</div></div>
        <div class="sr-side"><button class="switch ${outPrefs.followRate ? 'on' : ''}" data-action="toggle-rate-follow" role="switch" aria-checked="${outPrefs.followRate}" aria-label="采样率跟随"></button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">皮肤</div><div class="sr-desc">当前：<b>${esc(currentSkin().name)}</b> · ${esc(currentSkin().desc)}。皮肤会改变背景、强调色与各处细节，桌面歌词也会同步换色。</div></div>
        <div class="sr-side"><button class="btn soft sm" data-action="settings-tab" data-tab="skin">${icon('palette', 15)} 更换皮肤</button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">桌面歌词</div><div class="sr-desc">悬浮在桌面上的歌词条：卡拉OK进度、单 / 双行、字号字体与颜色、透明度、鼠标穿透锁定与拖动位置记忆。</div></div>
        <div class="sr-side"><button class="btn soft sm" data-action="settings-tab" data-tab="dlyrics">${icon('monitorLyrics', 15)} 桌面歌词设置</button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">快捷键</div><div class="sr-desc">全局快捷键：播放 / 暂停、上一首 / 下一首、音量调节、添加喜欢、显示隐藏窗口与桌面歌词。</div></div>
        <div class="sr-side"><button class="btn soft sm" data-action="settings-tab" data-tab="shortcuts">${icon('keyboard', 15)} 快捷键设置</button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">专业模式</div><div class="sr-desc">展示输出后端、技术信息与专业工具；界面会降低暖色饱和度并提高信息密度。快捷键 Ctrl/Cmd+K 预留。</div></div>
        <div class="sr-side"><button class="switch ${S.pro ? 'on' : ''}" data-action="toggle-pro" role="switch" aria-checked="${S.pro}" aria-label="专业模式"></button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">减少动态效果</div><div class="sr-desc">关闭过渡动画与呼吸效果；系统开启“减少动态效果”时自动生效。</div></div>
        <div class="sr-side"><button class="switch ${reduce ? 'on' : ''}" data-action="toggle-reduce-motion" role="switch" aria-checked="${reduce}" aria-label="减少动态效果"></button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">系统托盘与关闭按钮</div><div class="sr-desc">开启后，点击窗口右上角关闭按钮会把琥珀隐藏到任务栏通知区域（托盘），音乐继续播放。左键单击托盘图标恢复窗口，右键可切换播放 / 上一首 / 下一首 / 精简模式 / 桌面歌词 / 退出琥珀；托盘提示会显示当前播放的歌曲。关闭此开关后，点关闭按钮将直接退出应用。</div></div>
        <div class="sr-side"><button class="switch ${closeToTray ? 'on' : ''}" data-action="toggle-close-to-tray" role="switch" aria-checked="${closeToTray}" aria-label="关闭窗口时最小化到托盘"></button></div>
      </div>
    </div>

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
      <h3>${icon('lock', 18)} 加密音频解码</h3>
      <p class="card-desc">直接播放本地下载的加密音频：网易云 NCM，酷狗 KGM / KGMA / VPR / KGG，酷我 KWM，QQ 音乐 QMC（qmc* / qflac / mflac / mgg 等）。加入音乐文件夹扫描时会自动识别并解出明文副本缓存，无需手动操作。解密只在本机进行，<b>源文件只读、不会被修改或上传</b>；解码出的明文暂存在应用数据目录，供播放、读取标签、歌词与导出使用。</p>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">解码缓存</div>
          <div class="sr-desc">${unlockCache ? `已有 <b>${unlockCache.files}</b> 个文件，占用 ${fmtBytes(unlockCache.bytes)}。<br/>缓存目录：<span class="mono">${esc(unlockCache.dir)}</span>` : '正在读取解码缓存…'}<br/>清空不会删除任何歌曲或源文件；下次播放、扫描或导出加密音频时会自动重新解码。</div>
        </div>
        <div class="sr-side" style="display:flex;gap:6px;flex-wrap:wrap;justify-content:flex-end">
          ${unlockCache && unlockCache.files ? `<button class="btn soft sm" data-action="reveal-unlock-cache">${icon('folder', 15)} 打开缓存目录</button>` : ''}
          <button class="btn soft sm" data-action="clear-unlock-cache" ${unlockCache && unlockCache.files ? '' : 'disabled'}>清空解码缓存</button>
        </div>
      </div>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">支持说明</div>
          <div class="sr-desc">${kugouSupportText}${qqSupportText}${unlockQqHint}</div>
        </div>
      </div>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">加密音乐解锁 / 导出页</div>
          <div class="sr-desc">需要把加密音频另存为可播放的明文文件、转成 MP3 / FLAC / WAV 或批量导入曲库时，可以到独立的解锁页操作：添加文件或文件夹，选择原样保留或转为 MP3 / FLAC / WAV，导出到指定目录（不会覆盖已有文件）。</div>
        </div>
        <div class="sr-side"><button class="btn soft sm" data-action="nav" data-nav="unlock">${icon('lock', 15)} 打开解锁页</button></div>
      </div>
    </div>

    <div class="card">
      <h3>${icon('play', 18)} 打开方式</h3>
      <p class="card-desc">让琥珀出现在 Windows 资源管理器的“打开方式”里，双击或右键音频文件即可用琥珀播放。只写入当前用户的注册表，不会修改你现有的默认播放器。</p>
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">在“打开方式”中显示 琥珀 Amber</div>
          <div class="sr-desc">${assocState}${assocSupported && assoc.extensions && assoc.extensions.length ? `<br/>已声明扩展名：${esc(assoc.extensions.slice(0, 12).join(' '))}${assoc.extensions.length > 12 ? ` 等 ${assoc.extensions.length} 种格式（含加密音频）` : ''}` : ''}</div>
        </div>
        <div class="sr-side" style="display:flex;gap:6px;flex-wrap:wrap;justify-content:flex-end">
          ${assocSupported ? `<button class="btn soft sm" data-action="register-assoc">${assocRegistered ? '重新注册' : '注册到打开方式'}</button><button class="btn soft sm" data-action="open-default-apps">设为默认应用…</button>${assocRegistered ? '<button class="btn ghost sm" data-action="unregister-assoc">移除注册</button>' : ''}` : ''}
        </div>
      </div>
    </div>
  </div>`;
}

// ---- 皮肤

function skinTabHTML() {
  const cur = currentSkin();
  return `<div class="cards">
    <div class="card">
      <h3>${icon('palette', 18)} 皮肤</h3>
      <p class="card-desc">换一套配色方案，立即生效并记住上次选择。皮肤会同时改变背景、标题栏、侧边栏、播放栏、按钮与强调色，桌面歌词的悬浮工具条也会同步换色。当前使用：<b>${esc(cur.name)}</b>（${esc(cur.desc)}）。</p>
      <div class="skin-grid wide" style="margin-top:16px">${SKINS.map((s) => skinCardHTML(s, cur.id)).join('')}</div>
      <div class="skin-foot" style="border-top:1px solid var(--line-soft);padding-top:12px;margin-top:16px">${icon('sparkle', 14)} 也可以点击底部左侧工具坞的调色盘图标快速切换皮肤</div>
    </div>
  </div>`;
}

// ---- 桌面歌词

function dlPreviewHTML(cfg) {
  const fs = Math.max(18, Math.round(cfg.size * 0.62));
  const style = `font-family:'${cfg.font}','Microsoft YaHei',sans-serif;font-size:${fs}px;font-weight:${cfg.bold ? 700 : 500};line-height:1.35;letter-spacing:.02em;`;
  const shadow = cfg.border
    ? '1px 0 0 #000,-1px 0 0 #000,0 1px 0 #000,0 -1px 0 #000,1px 1px 0 #000,-1px -1px 0 #000,1px -1px 0 #000,-1px 1px 0 #000,0 2px 8px rgba(0,0,0,.6)'
    : '0 2px 10px rgba(0,0,0,.45)';
  return `<div class="dl-preview" id="dlPreview" data-align="${cfg.align}">
    <div class="dlp-lines" id="dlPrevLines" style="${style}text-shadow:${shadow};opacity:${cfg.opacity};">
      <div class="dlp-line"><span class="dlp-kara"><span class="dlp-base" id="dlPrevBase" style="color:${cfg.unplayed}">琥珀音乐 听我想听</span><span class="dlp-played" id="dlPrevPlayed" style="color:${cfg.played};width:48%"><span>琥珀音乐 听我想听</span></span></span></div>
      <div class="dlp-line dlp-next" id="dlPrevNext" style="color:${cfg.unplayed};${cfg.lines === 1 ? 'display:none' : ''}">把喜欢的歌收进一个夜晚</div>
    </div>
  </div>`;
}

function syncDlPreview() {
  const box = $('dlPreview');
  const lines = $('dlPrevLines');
  if (!box || !lines) return;
  const cfg = dlyricsConfig();
  const fs = Math.max(18, Math.round(cfg.size * 0.62));
  lines.style.fontFamily = `'${cfg.font}','Microsoft YaHei',sans-serif`;
  lines.style.fontSize = `${fs}px`;
  lines.style.fontWeight = cfg.bold ? '700' : '500';
  lines.style.opacity = String(cfg.opacity);
  lines.style.textShadow = cfg.border
    ? '1px 0 0 #000,-1px 0 0 #000,0 1px 0 #000,0 -1px 0 #000,1px 1px 0 #000,-1px -1px 0 #000,1px -1px 0 #000,-1px 1px 0 #000,0 2px 8px rgba(0,0,0,.6)'
    : '0 2px 10px rgba(0,0,0,.45)';
  box.dataset.align = cfg.align;
  const base = $('dlPrevBase');
  const played = $('dlPrevPlayed');
  const next = $('dlPrevNext');
  if (base) base.style.color = cfg.unplayed;
  if (played) played.style.color = cfg.played;
  if (next) {
    next.style.color = cfg.unplayed;
    next.style.display = cfg.lines === 1 ? 'none' : '';
  }
  const val = $('dlOpacityVal');
  if (val) val.textContent = `${Math.round(cfg.opacity * 100)}%`;
}

function dlTabHTML() {
  const cfg = dlyricsConfig();
  const enabled = !!S.dlyrics.enabled;
  const tbEnabled = S.settings.taskbar_lyrics_enabled === '1';
  const radio = (key, value, label) => {
    const cur = key === 'dlyrics_lines' ? String(cfg.lines) : cfg.align;
    const on = cur === value;
    return `<button class="radio-row ${on ? 'on' : ''}" data-action="dl-radio" data-key="${key}" data-value="${value}" role="radio" aria-checked="${on}"><span class="radio-dot"></span><span>${label}</span></button>`;
  };
  const colorField = (key, label, value) =>
    `<label class="dl-color"><span>${label}</span><span class="dl-swatch" style="background:${esc(value)}"><input class="dl-color-input" type="color" data-dl-key="${key}" value="${esc(value)}" aria-label="${label}" /></span></label>`;
  const fontOpts = DLYRICS_FONTS.map(([id, name]) => `<option value="${id}" ${cfg.font === id ? 'selected' : ''}>${name}</option>`).join('');
  const sizeOpts = DLYRICS_SIZES.map((n) => `<option value="${n}" ${cfg.size === n ? 'selected' : ''}>${n}</option>`).join('');
  return `<div class="cards">
    <div class="card">
      <div class="dl-card-head">
        <h3>${icon('monitorLyrics', 18)} 桌面歌词</h3>
        <span class="dl-head-spacer"></span>
        <button class="btn soft sm" data-action="dl-reset">${icon('refresh', 15)} 恢复默认</button>
      </div>
      <p class="card-desc">桌面歌词以独立透明悬浮窗显示在屏幕最上层，可按住空白处拖动位置。悬浮到歌词条上会出现工具条（锁定 / 上一首 / 播放暂停 / 下一首 / 关闭）。全局快捷键 <b>Ctrl+Alt+Shift+W</b> 可随时显示或隐藏，可在「快捷键」中修改。</p>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">显示桌面歌词</div><div class="sr-desc">开关悬浮歌词条；关闭只会隐藏悬浮窗，再次开启立即恢复，并保留上次拖动的位置。</div></div>
        <div class="sr-side"><button class="switch ${enabled ? 'on' : ''}" data-action="toggle-dlyrics" role="switch" aria-checked="${enabled}" aria-label="显示桌面歌词"></button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">任务栏歌词（Windows）</div><div class="sr-desc">在 Windows 任务栏应用图标左侧（酷狗式位置）以卡拉OK形式显示当前歌词（已播放部分蓝色、未播放灰色，颜色自动跟随任务栏深浅）；宽度有上限，过长歌词在条内滚动显示；按住歌词可沿任务栏左右拖动调整位置，右键「重置歌词位置」恢复默认。鼠标悬停时变为上一首 / 播放暂停 / 下一首 / 喜欢 / 打开按钮，左键打开主界面，右键可开关桌面歌词或关闭任务栏歌词。字体与粗体沿用这里的桌面歌词设置；macOS 暂不支持。</div></div>
        <div class="sr-side"><button class="switch ${tbEnabled ? 'on' : ''}" data-action="toggle-taskbar-lyrics" role="switch" aria-checked="${tbEnabled}" aria-label="显示任务栏歌词"></button></div>
      </div>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">锁定（鼠标穿透）</div><div class="sr-desc">开启后鼠标点击会直接穿透歌词条落到下方窗口，避免遮挡操作；悬浮工具条上的锁形按钮也会开启此模式，开启后需回到这里或在快捷键中解除。</div></div>
        <div class="sr-side"><button class="switch ${cfg.locked ? 'on' : ''}" data-action="dl-lock" role="switch" aria-checked="${cfg.locked}" aria-label="锁定鼠标穿透"></button></div>
      </div>
      <div class="dl-grid">
        <div class="dl-key">行数</div>
        <div class="dl-field">${radio('dlyrics_lines', '2', '双行显示')}${radio('dlyrics_lines', '1', '单行显示')}</div>
        <div class="dl-key">对齐</div>
        <div class="dl-field">${radio('dlyrics_align', 'center', '居中对齐')}${radio('dlyrics_align', 'left', '左对齐')}${radio('dlyrics_align', 'right', '右对齐')}</div>
        <div class="dl-key">字体字号</div>
        <div class="dl-field">
          <select class="dl-select" data-dl-key="dlyrics_font" aria-label="字体">${fontOpts}</select>
          <select class="dl-select" data-dl-key="dlyrics_size" style="min-width:96px" aria-label="字号">${sizeOpts}</select>
        </div>
        <div class="dl-key">颜色（非气泡）</div>
        <div class="dl-field">
          ${colorField('dlyrics_color_played', '已播放字色', cfg.played)}
          ${colorField('dlyrics_color_unplayed', '未播放字色', cfg.unplayed)}
          <button class="dl-check ${cfg.border ? 'on' : ''}" data-action="dl-check" data-key="dlyrics_border" role="checkbox" aria-checked="${cfg.border}"><span class="box">${icon('check', 12)}</span><span>边框</span></button>
          <button class="dl-check ${cfg.bold ? 'on' : ''}" data-action="dl-check" data-key="dlyrics_bold" role="checkbox" aria-checked="${cfg.bold}"><span class="box">${icon('check', 12)}</span><span>粗体</span></button>
        </div>
        <div class="dl-key">文字透明度</div>
        <div class="dl-field">
          <div class="dl-slider-row">
            <input type="range" class="dl-range" data-dl-key="dlyrics_opacity" min="20" max="100" step="1" value="${Math.round(cfg.opacity * 100)}" aria-label="文字透明度" />
            <span class="dl-slider-val" id="dlOpacityVal">${Math.round(cfg.opacity * 100)}%</span>
          </div>
        </div>
        <div class="dl-key">预览</div>
        <div class="dl-field dl-preview-field">${dlPreviewHTML(cfg)}</div>
        <div class="dl-key">窗口位置</div>
        <div class="dl-field">
          <button class="btn soft sm" data-action="dl-reset-pos">${icon('expand', 15)} 回到屏幕底部居中</button>
          <span class="dl-hint-inline">按住歌词条空白处即可拖动，位置会自动记住</span>
        </div>
      </div>
    </div>
  </div>`;
}

// ---- 快捷键

function scStatusHTML(action) {
  const st = shortcutStatus(action);
  return `<span class="sc-status ${st.cls}" title="${esc(st.title)}">${esc(st.text)}</span>`;
}

function scRowHTML(def) {
  const acc = S.shortcuts.config[def.action] || '';
  const recording = S.shortcuts.recording === def.action;
  const st = shortcutStatus(def.action);
  const conflict = st.cls === 'bad' && !recording;
  return `<div class="sc-row" data-sc-row="${def.action}">
    <div class="sc-label">${icon(def.icon, 16)}<span>${def.label}</span></div>
    <div class="sc-cell ${recording ? 'recording' : ''} ${conflict ? 'conflict' : ''}" data-action="sc-record" data-action-key="${def.action}" title="${recording ? '按下新的快捷键，Esc 取消' : '点击后按下新的快捷键组合'}" role="button" tabindex="0">
      ${recording ? `<span class="sc-rec">请按下快捷键…（Esc 取消）</span>` : `<span class="sc-keys">${esc(formatAccelerator(acc))}</span><span class="sc-edit">${icon('edit', 14)}</span>`}
    </div>
    <span class="sc-status-wrap" data-sc-status="${def.action}">${scStatusHTML(def.action)}</span>
  </div>`;
}

function scTabHTML() {
  const enabled = shortcutsEnabled();
  const groups = ['播放控制', '其他'];
  return `<div class="cards">
    <div class="card">
      <h3>${icon('keyboard', 18)} 快捷键</h3>
      <p class="card-desc">全局快捷键在琥珀最小化或隐藏在托盘时也生效。点击快捷键框后直接按下新的组合键即可修改（组合需包含 Ctrl / Alt / Super，或使用 F1–F12 功能键；Esc 取消）。若组合键与系统或其他程序占用冲突，会显示“冲突”并保留原注册状态。</p>
      <div class="setting-row">
        <div class="sr-main"><div class="sr-title">全局设置 · 启用全局快捷键</div><div class="sr-desc">关闭后不再向系统注册任何全局热键；播放器窗口内的空格、方向键、Ctrl+←/→ 快退快进等本地按键仍然可用。</div></div>
        <div class="sr-side"><button class="switch ${enabled ? 'on' : ''}" data-action="toggle-shortcuts-global" role="switch" aria-checked="${enabled}" aria-label="启用全局快捷键"></button></div>
      </div>
      ${groups
        .map(
          (g) =>
            `<div class="sc-group-title">${g}</div>${SHORTCUT_DEFS.filter((d) => d.group === g)
              .map(scRowHTML)
              .join('')}`
        )
        .join('')}
      <div class="sc-group-title">功能键</div>
      ${SHORTCUT_LOCAL.map(
        (k) => `<div class="sc-row">
          <div class="sc-label">${icon(k.label === '快退' ? 'prev' : 'next', 16)}<span>${k.label}</span></div>
          <div class="sc-cell sc-fixed-cell"><span class="sc-keys">${esc(k.keys)}</span></div>
          <span class="sc-fixed">${k.desc}</span>
        </div>`
      ).join('')}
      <div class="setting-row" style="margin-top:10px">
        <div class="sr-main"><div class="sr-title">恢复默认快捷键</div><div class="sr-desc">恢复为 Ctrl+Alt+Shift+Space 播放 / 暂停、Ctrl+Alt+Shift+←/→ 上一首 / 下一首、Ctrl+Alt+Shift+↑/↓ 音量、Ctrl+Alt+Shift+V 喜欢、Ctrl+Alt+Shift+Q 显示 / 隐藏界面、Ctrl+Alt+Shift+W 桌面歌词。</div></div>
        <div class="sr-side"><button class="btn soft sm" data-action="sc-reset">${icon('refresh', 15)} 恢复默认</button></div>
      </div>
    </div>
  </div>`;
}

// ---- 歌词与联网

function networkTabHTML() {
  const pro = proUnlocked();
  const online = pro && S.settings.online_lyrics_enabled === '1';
  const artistPhotos = pro && S.settings.online_artist_images !== '0';
  const proTag = pro ? '' : '<span class="nav-badge">专业版</span>';
  return `<div class="cards">
    <div class="card">
      <h3>${icon('lyrics', 18)} 歌词与联网</h3>
      ${pro ? '' : `<p class="card-desc">${icon('lock', 14)} 在线歌词与在线搜索专辑 / 艺人图片是专业版功能，7 天试用期内可用；试用结束后输入激活码即可继续使用。</p>`}
      <div class="setting-row">
        <div class="sr-main">
          <div class="sr-title">播放时自动在线查找缺失歌词${proTag}</div>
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
          <div class="sr-title">自动搜索并获取歌手照片${proTag}</div>
          <div class="sr-desc">打开艺人列表或艺人页时，按歌手名向 QQ 音乐搜索并下载头像（只发送歌手名），压缩后缓存在本机；找不到匹配时保留首字母头像。关闭后不再发起新的查询，已经缓存的照片仍会显示。</div>
        </div>
        <div class="sr-side"><button class="switch ${artistPhotos ? 'on' : ''}" data-action="toggle-artist-images" role="switch" aria-checked="${artistPhotos}" aria-label="自动获取歌手照片"></button></div>
      </div>
    </div>
  </div>`;
}

// ---- 关于

function aboutTabHTML() {
  return `<div class="cards">
    <div class="card">
      <h3>${icon('info', 18)} 隐私与关于</h3>
      <p class="card-desc">没有账号、没有广告、没有遥测。联网只发生在你主动点击查找歌词、开启在线歌词、获取歌手照片、曲库医生生成修复预览或检查更新时。源文件除你确认的写回（标签编辑、曲库医生修复）外不会被修改，永不删除音频文件。</p>
      <div class="kv">
        <div class="k">应用</div><div class="v">${esc(S.info.name || '琥珀 Amber')} v${esc(S.info.version || '0.1.0')}</div>
        <div class="k">核心引擎</div><div class="v">${esc(S.info.engine || 'Rust · rodio/symphonia · SQLite')}</div>
        <div class="k">授权方式</div><div class="v">离线激活码（Ed25519 签名校验）；激活码保存在本机数据库，试用起始时间另在本机多处冗余记录（不联网、不上传）</div>
        <div class="k">数据位置</div><div class="v">系统应用数据目录（可在系统设置中查看与备份）</div>
        <div class="k">第三方组件</div><div class="v">rodio / symphonia（MIT）· SQLite（公有领域）· lofty（MIT）· image-rs（MIT / Apache-2.0）· reqwest（MIT / Apache-2.0）· ring（ISC）· tauri-plugin-global-shortcut（MIT / Apache-2.0）</div>
        <div class="k">歌词在线来源</div><div class="v">LRCLIB（公开接口）；QQ 音乐、酷狗、网易云音乐（非官方可移除适配层）</div>
        <div class="k">歌手照片来源</div><div class="v">QQ 音乐（仅按歌手名搜索，非官方可移除适配层，可在设置中关闭）</div>
      </div>
    </div>
  </div>`;
}

// ---- 快捷键录制

const RECORD_KEY_MAP = {
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  Space: 'Space',
  Enter: 'Enter',
  Tab: 'Tab',
  Backspace: 'Backspace',
  Delete: 'Delete',
  Insert: 'Insert',
  Home: 'Home',
  End: 'End',
  PageUp: 'PageUp',
  PageDown: 'PageDown',
  Minus: '-',
  Equal: '=',
  Comma: ',',
  Period: '.',
  Slash: '/',
  Backslash: '\\',
  Semicolon: ';',
  Quote: "'",
  BracketLeft: '[',
  BracketRight: ']',
  Backquote: '`',
};

function keyTokenFromEvent(e) {
  const c = e.code || '';
  if (/^Key[A-Z]$/.test(c)) return c.slice(3);
  if (/^Digit[0-9]$/.test(c)) return c.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(c)) return c;
  if (/^Numpad[0-9]$/.test(c)) return c.replace('Numpad', 'Num');
  return RECORD_KEY_MAP[c] || null;
}

function flashShortcutHint(msg) {
  const el = document.querySelector('.sc-cell.recording .sc-rec');
  if (el) el.textContent = msg;
}

function startShortcutRecording(action) {
  if (!SHORTCUT_DEFS.some((d) => d.action === action)) return;
  // 临时释放已注册的全局热键，避免录制时按下旧组合直接触发动作。
  api.applyGlobalShortcuts(false, []).catch(() => {});
  S.shortcuts.recording = action;
  rerenderSettingsPane();
  requestAnimationFrame(() => {
    document.querySelector('.sc-cell.recording')?.scrollIntoView({ block: 'nearest' });
  });
}

function cancelShortcutRecording() {
  if (!S.shortcuts.recording) return false;
  S.shortcuts.recording = null;
  rerenderSettingsPane();
  syncGlobalShortcuts().then(() => {
    if (S.route.view === 'settings' && S.settingsTab === 'shortcuts') rerenderSettingsPane();
  });
  return true;
}

async function finishShortcutRecording(action, acc) {
  S.shortcuts.recording = null;
  const dup = SHORTCUT_DEFS.find(
    (d) => d.action !== action && (S.shortcuts.config[d.action] || '').toLowerCase() === acc.toLowerCase()
  );
  S.shortcuts.config[action] = acc;
  await persistShortcuts();
  await syncGlobalShortcuts();
  rerenderSettingsPane();
  if (dup) {
    toast(`快捷键 ${formatAccelerator(acc)} 与「${dup.label}」重复，已标记为冲突`, 'warn', 2600);
    return;
  }
  if (!shortcutsEnabled()) {
    toast('已保存快捷键；当前未启用全局快捷键', 'info', 2200);
    return;
  }
  const st = shortcutStatus(action);
  if (st.cls === 'bad') toast(`无法注册 ${formatAccelerator(acc)}：${st.title}`, 'warn', 3200);
  else toast(`快捷键已更新：${formatAccelerator(acc)}`, 'ok', 1800);
}

function onShortcutRecordKey(e) {
  const action = S.shortcuts.recording;
  if (!action) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.repeat) return;
  if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
    cancelShortcutRecording();
    return;
  }
  const key = keyTokenFromEvent(e);
  if (!key) return;
  const strong = e.ctrlKey || e.altKey || e.metaKey;
  if (!strong && !/^F\d+$/.test(key)) {
    flashShortcutHint('请同时按下 Ctrl / Alt / Super 之一（或使用 F1–F12）');
    return;
  }
  const mods = [];
  if (e.ctrlKey) mods.push('Ctrl');
  if (e.altKey) mods.push('Alt');
  if (e.shiftKey) mods.push('Shift');
  if (e.metaKey) mods.push('Super');
  finishShortcutRecording(action, [...mods, key].join('+'));
}

async function resetShortcuts() {
  S.shortcuts.config = { ...SHORTCUT_DEFAULTS };
  S.shortcuts.recording = null;
  await persistShortcuts();
  await syncGlobalShortcuts();
  rerenderSettingsPane();
  toast('已恢复默认快捷键', 'ok', 1800);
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
  const outRateChip =
    p.output && p.output.sourceSampleRate
      ? p.output.resampled
        ? `<span class="chip" title="曲目 ${fmtHz(p.output.sourceSampleRate)}，输出 ${fmtHz(p.output.sampleRate)}，由音频引擎重采样">重采样 ${fmtHz(p.output.sourceSampleRate)} → ${fmtHz(p.output.sampleRate)}</span>`
        : p.output.mode === 'exclusive'
          ? p.output.bitPerfect
            ? `<span class="chip amber" title="独占输出直通声卡，未经过系统混音器，未重采样">独占直通 · ${fmtHz(p.output.sampleRate)}</span>`
            : `<span class="chip amber" title="独占输出未重采样，但设备只接受 ${sampleBits(p.output.sampleFormat)} 位 PCM，曲目位深高于此值">独占 · ${fmtHz(p.output.sampleRate)} / ${sampleBits(p.output.sampleFormat)}bit</span>`
          : `<span class="chip amber" title="输出采样率与曲目一致，未重采样">无重采样 · ${fmtHz(p.output.sampleRate)}</span>`
      : '';
  const fx = fxActiveInfo();
  const fxOn = fxActive() !== 'off';
  const eqEnabled = !!S.eq.enabled;
  return `<div class="listen">
    <div class="listen-left">
      <div class="np-cover-wrap">${coverHTML(t.coverKey, t.album || t.title, 'np-cover')}</div>
      <div class="np-eyebrow">正在播放 · ${esc(t.album)}</div>
      <h1 class="np-title">${esc(t.title)}</h1>
      <div class="np-artist">${esc(t.artist)}</div>
      <div class="chips" style="justify-content:center">
        ${spec ? `<span class="chip">${esc(spec)}</span>` : ''}
        ${p.output ? `<span class="chip">${esc(outTxt)}</span>` : ''}
        ${outRateChip}
        ${fxOn ? `<span class="chip amber">音效 · ${esc(fx.name)}</span>` : ''}
        <span class="chip amber eq-chip" data-eq-chip style="${eqEnabled ? '' : 'display:none'}">${esc(eqHintText())}</span>
        ${liked ? '<span class="chip amber">已喜欢</span>' : ''}
      </div>
      <div class="np-actions">
        <button class="icon-btn ${liked ? 'liked' : ''}" data-action="like-current" title="${liked ? '取消喜欢' : '喜欢'}">${icon(liked ? 'heartFilled' : 'heart', 19)}</button>
        <button class="icon-btn" data-action="add-pl-current" title="添加到歌单">${icon('plus', 19)}</button>
        <button class="icon-btn fx-btn ${fxOn ? 'on' : ''}" data-action="open-effects" title="音效：${esc(fx.name)}" aria-haspopup="dialog">${icon('wave', 19)}${fxOn ? '<span class="fx-dot"></span>' : ''}</button>
        <button class="icon-btn fx-btn eq-btn ${eqEnabled ? 'on' : ''}" data-action="open-eq" title="${esc(eqHintText())}" aria-haspopup="dialog">${icon('sliders', 19)}${eqEnabled ? '<span class="fx-dot"></span>' : ''}</button>
        <button class="icon-btn vis-btn" data-action="open-vis" title="高级可视化：频谱分析 / 示波器 / VU 表" aria-haspopup="dialog">${icon('activity', 19)}</button>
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
    const loadingHint = proUnlocked()
      ? '先查内嵌与同目录 .lrc / .krc，没有时再同时向 QQ 音乐、酷狗、网易云音乐、LRCLIB 在线查找。'
      : '正在查找内嵌与同目录 .lrc / .krc 歌词…';
    return `<div class="lyrics-panel">${head}<div class="lyrics-empty"><span class="spinner"></span><h3>正在找歌词…</h3><p>${loadingHint}</p></div></div>`;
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
        ${!proUnlocked() ? `<button class="btn ghost sm" data-action="go-license">${icon('key', 15)} 激活专业版解锁在线歌词</button>` : ''}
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
      if (S.compact.on) updateCompactTick();
      if (lyricsOverlayActive()) pushDesktopLyrics(true);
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
      case 'unlock':
        html = await viewUnlock();
        break;
      case 'tagedit':
        html = proUnlocked()
          ? viewTagEdit()
          : proLockedPage('标签编辑', '批量修改歌曲的标题、歌手、专辑、流派、年份与封面，保存后写回文件并自动同步曲库。');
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
  syncSearchInput();
  if (view === 'listen') {
    applyAmbient();
    syncLyrics(true);
  }
  if (view === 'tagedit' && proUnlocked()) {
    refreshTagCoverPreview();
    syncTagToolbar();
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
        ${fxButtonHTML()}
        <button class="icon-btn fx-btn eq-btn ${S.eq.enabled ? 'on' : ''}" data-action="open-eq" title="${esc(eqHintText())}" aria-haspopup="dialog">${icon('sliders', 19)}${S.eq.enabled ? '<span class="fx-dot"></span>' : ''}</button>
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
        ${fxButtonHTML()}
        <button class="icon-btn fx-btn eq-btn ${S.eq.enabled ? 'on' : ''}" data-action="open-eq" title="${esc(eqHintText())}" aria-haspopup="dialog">${icon('sliders', 19)}${S.eq.enabled ? '<span class="fx-dot"></span>' : ''}</button>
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
    const wrap = bar.closest('.pb-progress, .np-seek, .cmpq-progress');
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
  const fxChanged = (prev.effect || 'off') !== (snap.effect || 'off');
  const structural =
    trackChanged ||
    prev.status !== snap.status ||
    prev.repeat !== snap.repeat ||
    prev.shuffle !== snap.shuffle ||
    fxChanged ||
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
    if (S.compact.on) {
      if (S.compact.queue) {
        try {
          S.queue = await api.playerQueue();
        } catch {}
      }
      renderCompact();
    }
    if (snap.status === 'error' && snap.error) toast(snap.error, 'err', 4200);
  } else {
    if (structural) {
      renderPlaybar();
      updateSidebarOutput();
      if (snap.status === 'error' && snap.error && prev.error !== snap.error) toast(snap.error, 'err', 4200);
      if (queueOpen) refreshQueuePanel();
      if (S.compact.on) renderCompact();
    }
    if (S.route.view === 'listen') syncLyrics();
    if (S.compact.on) updateCompactTick();
  }
  if (fxChanged) {
    if (S.route.view === 'listen' && !trackChanged) render();
    if (fxOpen) renderFxPanel();
  }
  if (lyricsOverlayActive()) pushDesktopLyrics();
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
    document.querySelectorAll('.compact-root [data-action="like-current"]').forEach((b) => {
      b.classList.toggle('liked', liked);
      b.innerHTML = icon(liked ? 'heartFilled' : 'heart', 18);
      b.title = liked ? '取消喜欢' : '喜欢';
    });
  }
  document.querySelectorAll(`.compact-root [data-action="like"][data-id="${id}"]`).forEach((b) => {
    b.classList.toggle('liked', liked);
    b.innerHTML = icon(liked ? 'heartFilled' : 'heart', 14);
    b.title = liked ? '取消喜欢' : '喜欢';
  });
  // Taskbar lyrics heart mirrors the like state.
  if (lyricsOverlayActive()) pushDesktopLyrics(true);
}

// ---------------------------------------------------------------------------- sound effects

function fxActive() {
  return S.player?.effect || 'off';
}

function fxActiveInfo() {
  const id = fxActive();
  if (id === 'off') return { id: 'off', name: '原声', desc: '关闭全部处理，保持原始音质', tag: '' };
  return (fxCatalog || []).find((e) => e.id === id) || { id, name: id, desc: '', tag: '' };
}

/**
 * Playbar sound-effect entry: a pill showing the active effect's name right next to the wave
 * glyph (原声 when off, amber when on), so the user can tell which effect is applied without
 * hovering for a tooltip.
 */
function fxButtonHTML() {
  const on = fxActive() !== 'off';
  const name = fxActiveInfo().name || '原声';
  const tip = on ? `音效：${name}（点击更换）` : '音效：原声（点击选择音效）';
  return `<button class="fx-pill ${on ? 'on' : ''}" data-action="open-effects" title="${esc(tip)}" aria-label="${esc(tip)}" aria-haspopup="dialog">${icon('wave', 15)}<span class="fx-pill-name">${esc(name)}</span></button>`;
}

function ensureFxCatalog() {
  if (fxCatalog) return Promise.resolve(fxCatalog);
  if (!fxCatalogLoading) {
    fxCatalogLoading = api
      .soundEffects()
      .then((list) => {
        fxCatalog = Array.isArray(list) ? list : [];
        return fxCatalog;
      })
      .finally(() => {
        fxCatalogLoading = null;
      });
  }
  return fxCatalogLoading;
}

function fxCardHTML(e, active) {
  const on = e.id === active;
  return `<button class="fx-card ${on ? 'on' : ''}" data-action="set-effect" data-effect="${esc(e.id)}" aria-pressed="${on}" title="${esc(e.desc)}">
      ${e.tag ? `<span class="fx-tag">${esc(e.tag)}</span>` : ''}
      <span class="fx-card-ic">${fxIcon(e.id, 46)}</span>
      <span class="fx-card-name">${esc(e.name)}</span>
      ${on ? `<span class="fx-check">${icon('check', 13)}</span>` : ''}
    </button>`;
}

function fxPanelInner() {
  const active = fxActive();
  const info = fxActiveInfo();
  const list = fxCatalog || [];
  return `<div class="fx-head">
      <div class="fx-heading">
        <div class="fx-emblem">${fxIcon('3d_plus', 22)}</div>
        <div>
          <h2>音效</h2>
          <div class="fx-sub">实时改变正在播放的听感，导出文件不受影响</div>
        </div>
      </div>
      <button class="icon-btn fx-close" data-action="close-fx" title="关闭 (Esc)">${icon('x', 18)}</button>
    </div>
    <div class="fx-now">
      <div class="fx-now-info">
        <span class="fx-now-tag">当前</span>
        <span class="fx-now-name">${esc(info.name)}</span>
        <span class="fx-now-desc">${esc(info.desc)}</span>
      </div>
      <button class="fx-origin ${active === 'off' ? 'on' : ''}" data-action="set-effect" data-effect="off" title="关闭音效，回到原声">
        ${fxIcon('fx_off', 16)}<span>原声</span>${active === 'off' ? `<span class="fx-origin-check">${icon('check', 11)}</span>` : ''}
      </button>
    </div>
    <div class="fx-grid">${list.map((e) => fxCardHTML(e, active)).join('')}</div>
    <div class="fx-foot">点击卡片立即生效 · 会记住上次选择，重启后继续使用</div>`;
}

function renderFxPanel() {
  const layer = $('layer');
  if (!layer) return;
  if (!fxOpen) {
    layer.querySelectorAll('.fx-wrap').forEach((el) => el.remove());
    return;
  }
  const existing = layer.querySelector('.fx-wrap .fx-panel');
  if (existing) {
    existing.innerHTML = fxPanelInner();
    return;
  }
  const wrap = document.createElement('div');
  wrap.className = 'fx-wrap';
  wrap.innerHTML = `<div class="fx-scrim" data-action="close-fx"></div>
    <div class="fx-panel" role="dialog" aria-modal="true" aria-label="音效">${fxPanelInner()}</div>`;
  layer.appendChild(wrap);
}

async function openFxPanel() {
  if (eqOpen) closeEqPanel();
  if (visOpen) closeVisPanel();
  fxOpen = true;
  try {
    await ensureFxCatalog();
  } catch (e) {
    fxOpen = false;
    renderFxPanel();
    toast(`无法读取音效列表：${e?.message || e}`, 'err');
    return;
  }
  renderFxPanel();
}

function closeFxPanel() {
  fxOpen = false;
  document.querySelectorAll('.fx-wrap').forEach((el) => el.remove());
}

// ---------------------------------------------------------------------------- equalizer panel

const EQ_BAND_COUNT = 10;
const EQ_FREQ_LABELS = ['31', '62', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'];
const EQ_GAIN_MIN = -12;
const EQ_GAIN_MAX = 12;

function eqPresetList() {
  return [...(S.eq.presets || []), ...(S.eq.custom || [])];
}

function eqPresetInfo() {
  return (
    eqPresetList().find((p) => p.id === S.eq.preset) ||
    eqPresetList()[0] || { id: 'flat', name: '平直', desc: '', gains: Array(EQ_BAND_COUNT).fill(0) }
  );
}

function eqCurrentName() {
  if (S.eq.preset === 'custom') return '自定义';
  const p = eqPresetList().find((x) => x.id === S.eq.preset);
  return p ? p.name : '自定义';
}

function eqHintText() {
  if (!S.eq.enabled) return '均衡器';
  return `均衡器：${eqCurrentName()}`;
}

async function loadEq() {
  const res = await api.getEq();
  const cfg = res?.config || {};
  S.eq.enabled = !!cfg.enabled;
  const gains = Array.isArray(cfg.gains) ? cfg.gains.slice(0, EQ_BAND_COUNT).map((g) => Number(g) || 0) : [];
  while (gains.length < EQ_BAND_COUNT) gains.push(0);
  S.eq.gains = gains;
  S.eq.preset = cfg.preset || 'flat';
  S.eq.presets = res?.presets || [];
  S.eq.custom = Array.isArray(res?.custom) ? res.custom : [];
}

function eqConfigPayload() {
  return {
    enabled: !!S.eq.enabled,
    preset: S.eq.preset || 'flat',
    gains: S.eq.gains.map((g) => Math.round((Number(g) || 0) * 10) / 10),
  };
}

async function pushEqNow() {
  if (eqPushTimer) {
    clearTimeout(eqPushTimer);
    eqPushTimer = null;
  }
  try {
    await api.setEq(eqConfigPayload());
  } catch (e) {
    toast(`均衡器设置保存失败：${e?.message || e}`, 'err');
  }
}

function pushEq(delay = 70) {
  if (eqPushTimer) clearTimeout(eqPushTimer);
  eqPushTimer = setTimeout(() => {
    eqPushTimer = null;
    pushEqNow();
  }, delay);
}

function eqGainText(g) {
  const v = Math.round((Number(g) || 0) * 10) / 10;
  if (Math.abs(v) < 0.05) return '0';
  return `${v > 0 ? '+' : '−'}${Math.abs(v).toFixed(1)}`;
}

function eqBandFill(g) {
  return Math.max(0, Math.min(100, ((g - EQ_GAIN_MIN) / (EQ_GAIN_MAX - EQ_GAIN_MIN)) * 100));
}

function eqProCardHTML() {
  return `<div class="card eq-pro-card">
      <h3>${icon('sliders', 18)} 均衡器（10 段）</h3>
      <p class="card-desc">31 Hz – 16 kHz 十段图形均衡，实时作用于播放链路（位于音效之后），切换曲目保持；与音效可同时使用，导出文件不受影响。</p>
      ${eqProSummaryHTML()}
      <div class="hero-actions" style="margin-top:12px">
        <button class="btn soft sm" data-action="open-eq">${icon('sliders', 15)} 打开均衡器…</button>
        <button class="btn ghost sm" data-action="toggle-eq">${S.eq.enabled ? '关闭均衡器' : '启用均衡器'}</button>
      </div>
    </div>`;
}

function eqProSummaryHTML() {
  const curName = eqCurrentName();
  return `<div class="kv">
      <div class="k">状态</div><div class="v">${S.eq.enabled ? '已启用 · 实时作用于播放' : '已关闭 · 旁路，输出原始信号'}</div>
      <div class="k">当前预设</div><div class="v">${esc(curName)}</div>
      <div class="k">各频段增益 (dB)</div><div class="v eq-pro-gains">${S.eq.gains.map((g, i) => `<span><em>${EQ_FREQ_LABELS[i]}</em>${eqGainText(g)}</span>`).join('')}</div>
    </div>`;
}

function eqBandsHTML() {
  return S.eq.gains
    .map(
      (g, i) => `<div class="eq-band">
        <span class="eq-val${g > 0.05 ? ' up' : g < -0.05 ? ' down' : ''}" data-eq-val="${i}">${eqGainText(g)}</span>
        <input class="eq-range" type="range" min="${EQ_GAIN_MIN}" max="${EQ_GAIN_MAX}" step="0.5" value="${Number(g)}" data-eq-band="${i}" style="--eq-fill:${eqBandFill(g)}%" aria-label="${EQ_FREQ_LABELS[i]} Hz 频段增益（dB）" />
        <span class="eq-hz">${EQ_FREQ_LABELS[i]}</span>
      </div>`
    )
    .join('');
}

function eqPresetChipsHTML() {
  return eqPresetList()
    .map((p) => {
      const on = p.id === S.eq.preset;
      const custom = (S.eq.custom || []).some((c) => c.id === p.id);
      return `<span class="eq-pill-wrap${on ? ' on' : ''}">
          <button class="eq-pill${on ? ' on' : ''}" data-action="eq-preset" data-preset="${esc(p.id)}" title="${esc(p.desc || '自定义预设')}">${esc(p.name)}</button>
          ${custom ? `<button class="eq-pill-x" data-action="eq-del-preset" data-preset="${esc(p.id)}" title="删除自定义预设" aria-label="删除预设 ${esc(p.name)}">${icon('x', 11)}</button>` : ''}
        </span>`;
    })
    .join('');
}

function eqPanelInner() {
  const on = !!S.eq.enabled;
  const curName = eqCurrentName();
  return `<div class="eq-head">
      <div class="eq-heading">
        <div class="fx-emblem">${icon('sliders', 22)}</div>
        <div>
          <h2>均衡器</h2>
          <div class="fx-sub">10 段图形均衡 · 拖动即时生效，与音效叠加，不影响导出文件</div>
        </div>
      </div>
      <div class="eq-head-right">
        <span class="eq-power-label${on ? ' on' : ''}">${on ? '已启用' : '已关闭'}</span>
        <button class="switch${on ? ' on' : ''}" data-action="toggle-eq" role="switch" aria-checked="${on}" aria-label="启用均衡器" title="${on ? '关闭均衡器（旁路）' : '启用均衡器'}"></button>
        <button class="icon-btn fx-close" data-action="close-eq" title="关闭 (Esc)">${icon('x', 18)}</button>
      </div>
    </div>
    <div class="eq-presets" role="group" aria-label="均衡器预设">${eqPresetChipsHTML()}</div>
    <div class="eq-bands${on ? '' : ' bypassed'}" aria-label="10 段均衡器">${eqBandsHTML()}</div>
    <div class="eq-foot">
      <div class="eq-status${on ? ' on' : ''}">${icon(on ? 'check' : 'info', 13)}<span>${on ? `实时作用于播放 · 当前预设「${esc(curName)}」` : '均衡器已关闭 · 输出原始信号（可先调好曲线再启用）'}</span></div>
      <div class="eq-foot-actions">
        <button class="btn ghost sm" data-action="eq-reset" title="所有频段归零并回到平直">${icon('refresh', 14)} 全部归零</button>
        <button class="btn soft sm" data-action="eq-save-preset" title="把当前曲线保存为自定义预设">${icon('plus', 14)} 保存为自定义预设</button>
      </div>
    </div>`;
}

function renderEqPanel() {
  const layer = $('layer');
  if (!layer) return;
  if (!eqOpen) {
    layer.querySelectorAll('.eq-wrap').forEach((el) => el.remove());
    return;
  }
  const existing = layer.querySelector('.eq-wrap .eq-panel');
  if (existing) {
    existing.innerHTML = eqPanelInner();
    return;
  }
  const wrap = document.createElement('div');
  wrap.className = 'eq-wrap';
  wrap.innerHTML = `<div class="eq-scrim" data-action="close-eq"></div>
    <div class="eq-panel" role="dialog" aria-modal="true" aria-label="均衡器">${eqPanelInner()}</div>`;
  layer.appendChild(wrap);
}

async function openEqPanel() {
  if (fxOpen) closeFxPanel();
  if (visOpen) closeVisPanel();
  if (!S.eq.presets.length) {
    try {
      await loadEq();
    } catch (e) {
      toast(`无法读取均衡器设置：${e?.message || e}`, 'err');
      return;
    }
  }
  eqOpen = true;
  renderEqPanel();
}

function closeEqPanel() {
  if (!eqOpen) return;
  eqOpen = false;
  document.querySelectorAll('.eq-wrap').forEach((el) => el.remove());
}

// ---------------------------------------------------------------------------- output preferences

async function applyOutputPrefs(patch) {
  const cur = S.outputPrefs || { exclusive: false, followRate: true };
  const next = { exclusive: !!cur.exclusive, followRate: !!cur.followRate, ...patch };
  try {
    S.outputPrefs = await api.setOutputPrefs(next);
    // Let the engine finish re-opening the output, then pull a fresh snapshot so badges and the
    // technical info page reflect the real backend (including any exclusive → shared fallback).
    await new Promise((r) => setTimeout(r, 140));
    const snap = await api.playerState().catch(() => null);
    if (snap) S.player = snap;
    if (S.route.view === 'settings') rerenderSettingsPane();
    renderPlaybar();
    updateSidebarOutput();
    if (S.route.view === 'listen') render();
    const out = S.player.output;
    if (patch.exclusive !== undefined) {
      if (next.exclusive && out && out.mode === 'exclusive') {
        toast(
          out.bitPerfect
            ? '已切换到独占输出（bit-perfect），并保持当前播放位置'
            : `已切换到独占输出（未重采样，按 ${sampleBits(out.sampleFormat)} 位输出），并保持当前播放位置`,
          'ok'
        );
      }
      else if (next.exclusive && out && out.note) toast(out.note, 'err', 5200);
      else if (next.exclusive) toast('已启用独占输出，开始播放时按曲目格式直通声卡', 'ok');
      else toast('已切换到共享输出', 'ok');
    } else {
      toast(next.followRate ? '采样率跟随已开启：切歌时按曲目原始采样率打开输出' : '采样率跟随已关闭：输出固定为设备默认采样率', 'ok');
    }
  } catch (e) {
    toast(e?.message || String(e), 'err');
  }
}

// ---------------------------------------------------------------------------- visualizer panel

let visOpen = false;
let visRaf = 0;
let visBusy = false;
let visLastAt = 0;
let visPeaks = null;
/** Smoothed bar heights (0..1) so FFT frames glide instead of flickering. */
let visDisp = null;
/** Smoothed stereo RMS in dBFS for the VU bars. */
let visDb = [-60, -60];
let visHold = [-120, -120];
/** Cached canvas geometry & palette; refreshed on open, resize and skin change. */
let visLayout = null;
let visLayoutDirty = true;
let visColors = null;
let visColorsKey = '';

const VIS_BANDS = 64;
const VIS_MONO = 'ui-monospace, Consolas, "Cascadia Mono", monospace';

window.addEventListener('resize', () => {
  visLayoutDirty = true;
});

function visPanelHTML() {
  return `<div class="eq-head">
      <div class="eq-heading">
        <div class="fx-emblem">${icon('activity', 22)}</div>
        <div>
          <h2>高级可视化</h2>
          <div class="fx-sub">实时频谱分析（FFT 2048）· 示波器 · 立体声 VU 表 · 与当前播放同步</div>
        </div>
      </div>
      <div class="eq-head-right">
        <span class="vis-live" id="visLive"><span class="dot"></span>实时</span>
        <button class="icon-btn fx-close" data-action="close-vis" title="关闭 (Esc)">${icon('x', 18)}</button>
      </div>
    </div>
    <div class="vis-stage"><canvas id="visCanvas" class="vis-canvas"></canvas></div>
    <div class="vis-legend">
      <span>${icon('wave', 13)} 频谱：30 Hz – 16 kHz 对数分频 · 64 段</span>
      <span>${icon('activity', 13)} 示波器：最近约 23 ms 波形</span>
      <span>${icon('speaker', 13)} VU：立体声 RMS 与峰值保持（−60 – 0 dBFS）</span>
    </div>`;
}

function renderVisPanel() {
  const layer = $('layer');
  if (!layer) return;
  if (!visOpen) {
    layer.querySelectorAll('.vis-wrap').forEach((el) => el.remove());
    return;
  }
  if (layer.querySelector('.vis-wrap .vis-panel')) return;
  const wrap = document.createElement('div');
  wrap.className = 'vis-wrap';
  wrap.innerHTML = `<div class="vis-scrim" data-action="close-vis"></div>
    <div class="vis-panel" role="dialog" aria-modal="true" aria-label="高级可视化">${visPanelHTML()}</div>`;
  layer.appendChild(wrap);
}

function stopVisLoop() {
  if (visRaf) cancelAnimationFrame(visRaf);
  visRaf = 0;
}

async function pollVis(ts) {
  if (!visOpen) return;
  visRaf = requestAnimationFrame(pollVis);
  // Follow the display refresh (~60 fps): one request in flight at a time, and the round-trip
  // time on a slow machine simply lowers the frame rate instead of queueing stale frames.
  if (visBusy) return;
  const now = typeof ts === 'number' ? ts : performance.now();
  const dt = visLastAt ? Math.min(0.1, Math.max(0.001, (now - visLastAt) / 1000)) : 1 / 60;
  visLastAt = now;
  visBusy = true;
  try {
    const f = await api.visFrame();
    if (visOpen) drawVis(f, dt);
  } catch {
    // transient IPC failure: keep showing the last frame
  } finally {
    visBusy = false;
  }
}

function openVisPanel() {
  if (fxOpen) closeFxPanel();
  if (eqOpen) closeEqPanel();
  if (visOpen) return;
  if (!visPeaks || visPeaks.length !== VIS_BANDS) visPeaks = new Float32Array(VIS_BANDS);
  if (!visDisp || visDisp.length !== VIS_BANDS) visDisp = new Float32Array(VIS_BANDS);
  visDisp.fill(0);
  visPeaks.fill(0);
  visDb = [-60, -60];
  visHold = [-120, -120];
  visOpen = true;
  visLastAt = 0;
  visLayout = null;
  visLayoutDirty = true;
  visColors = null;
  renderVisPanel();
  stopVisLoop();
  visRaf = requestAnimationFrame(pollVis);
}

function closeVisPanel() {
  if (!visOpen) return;
  visOpen = false;
  stopVisLoop();
  document.querySelectorAll('.vis-wrap').forEach((el) => el.remove());
}

function visRoundRect(ctx, x, y, w, h, r) {
  const rr = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + rr, y);
  ctx.arcTo(x + w, y, x + w, y + h, rr);
  ctx.arcTo(x + w, y + h, x, y + h, rr);
  ctx.arcTo(x, y + h, x, y, rr);
  ctx.arcTo(x, y, x + w, y, rr);
  ctx.closePath();
}

function visEnsurePalette() {
  const key = `${S.skin || ''}|${document.body.dataset.skin || ''}`;
  if (visColors && visColorsKey === key) return visColors;
  const cs = getComputedStyle(document.body);
  visColors = {
    amberRgb: cs.getPropertyValue('--amber-rgb').trim() || '232, 163, 61',
    textColor: cs.getPropertyValue('--text').trim() || '#f2e9de',
    text3: cs.getPropertyValue('--text3').trim() || 'rgba(242,233,222,.55)',
    line: cs.getPropertyValue('--line').trim() || 'rgba(242,233,222,.12)',
  };
  visColorsKey = key;
  return visColors;
}

function visEnsureCanvas(canvas) {
  if (visLayout && !visLayoutDirty && visLayout.canvas === canvas && canvas.width === visLayout.pxW && canvas.height === visLayout.pxH) {
    return visLayout;
  }
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(320, Math.round(rect.width));
  const h = Math.max(220, Math.round(rect.height) || 320);
  const dpr = Math.min(2.5, window.devicePixelRatio || 1);
  const pxW = Math.round(w * dpr);
  const pxH = Math.round(h * dpr);
  if (canvas.width !== pxW || canvas.height !== pxH) {
    canvas.width = pxW;
    canvas.height = pxH;
  }
  visLayout = { canvas, w, h, dpr, pxW, pxH };
  visLayoutDirty = false;
  return visLayout;
}

function drawVis(f, dt = 1 / 60) {
  const canvas = $('visCanvas');
  if (!canvas) return;
  const { w: W, h: H, dpr } = visEnsureCanvas(canvas);
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, W, H);

  const { amberRgb, textColor, text3, line } = visEnsurePalette();

  const playing = S.player && (S.player.status === 'playing' || S.player.status === 'paused');
  const active = !!(f && f.active && playing);
  const live = $('visLive');
  if (live) live.classList.toggle('on', !!active);

  const padX = 16;
  const specTop = 12;
  const specBottom = Math.round(H * 0.52);
  const specH = specBottom - specTop;
  const lowerTop = specBottom + 30;
  const lowerH = H - lowerTop - 36;
  const waveW = Math.round((W - padX * 2) * 0.64);
  const meterX = padX + waveW + 24;
  const meterW = W - meterX - padX;
  const innerW = W - padX * 2;
  // Log-spaced grid lines at familiar frequencies.
  ctx.save();
  ctx.lineWidth = 1;
  ctx.font = `10px ${VIS_MONO}`;
  ctx.textAlign = 'center';
  for (const [freq, label] of [[60, '60'], [250, '250'], [1000, '1k'], [4000, '4k'], [12000, '12k']]) {
    const t = Math.log(freq / 30) / Math.log(16000 / 30);
    const x = Math.round(padX + t * innerW) + 0.5;
    ctx.strokeStyle = line;
    ctx.globalAlpha = 0.7;
    ctx.beginPath();
    ctx.moveTo(x, specTop);
    ctx.lineTo(x, specBottom);
    ctx.stroke();
    ctx.fillStyle = text3;
    ctx.globalAlpha = 0.9;
    ctx.fillText(label, x, specBottom + 14);
  }
  ctx.restore();

  // ---- spectrum bars with peak-hold caps
  const bands = f && f.bands && f.bands.length === VIS_BANDS ? f.bands : null;
  const gap = 2;
  const bw = Math.max(2, (innerW - gap * (VIS_BANDS - 1)) / VIS_BANDS);
  const grad = ctx.createLinearGradient(0, specTop, 0, specBottom);
  grad.addColorStop(0, `rgba(${amberRgb},0.96)`);
  grad.addColorStop(0.55, `rgba(${amberRgb},0.72)`);
  grad.addColorStop(1, `rgba(${amberRgb},0.22)`);
  for (let i = 0; i < VIS_BANDS; i++) {
    const target = active && bands ? Math.max(0, Math.min(1, bands[i])) : 0;
    const prev = visDisp[i] || 0;
    // Quick attack, slower release: bars snap to transients but glide between frames.
    const k = 1 - Math.exp(-dt / (target > prev ? 0.022 : 0.17));
    const v = prev + (target - prev) * k;
    visDisp[i] = v;
    const x = padX + i * (bw + gap);
    const pkPrev = visPeaks[i] || 0;
    const pk = active ? Math.max(v, pkPrev - 0.38 * dt) : Math.max(0, pkPrev - 1.2 * dt);
    visPeaks[i] = pk;
    const bh = Math.max(1.5, Math.pow(v, 1.3) * specH);
    const y = specBottom - bh;
    const r = Math.min(2.4, bw / 2);
    if (v > 0.004) {
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.moveTo(x, specBottom);
      ctx.lineTo(x, y + r);
      ctx.quadraticCurveTo(x, y, x + r, y);
      ctx.lineTo(x + bw - r, y);
      ctx.quadraticCurveTo(x + bw, y, x + bw, y + r);
      ctx.lineTo(x + bw, specBottom);
      ctx.closePath();
      ctx.fill();
    } else {
      ctx.fillStyle = line;
      ctx.fillRect(x, specBottom - 1.5, bw, 1.5);
    }
    if (pk > 0.01) {
      const py = specBottom - Math.max(1.5, Math.pow(pk, 1.3) * specH);
      ctx.fillStyle = `rgba(${amberRgb},0.9)`;
      ctx.fillRect(x, py - 1.5, bw, 1.5);
    }
  }
  if (!active) {
    ctx.save();
    ctx.fillStyle = text3;
    ctx.font = '12px system-ui, "Microsoft YaHei", sans-serif';
    ctx.textAlign = 'center';
    ctx.fillText(playing ? '正在等待音频数据…' : '播放音乐后显示实时频谱', padX + innerW / 2, specTop + specH / 2);
    ctx.restore();
  }

  // ---- oscilloscope
  ctx.save();
  ctx.fillStyle = `rgba(${amberRgb},0.035)`;
  ctx.strokeStyle = line;
  ctx.lineWidth = 1;
  visRoundRect(ctx, padX, lowerTop, waveW, lowerH, 10);
  ctx.fill();
  ctx.stroke();
  const midY = lowerTop + lowerH / 2;
  ctx.beginPath();
  ctx.moveTo(padX + 8, midY + 0.5);
  ctx.lineTo(padX + waveW - 8, midY + 0.5);
  ctx.stroke();
  ctx.fillStyle = text3;
  ctx.font = `10px ${VIS_MONO}`;
  ctx.textAlign = 'left';
  ctx.fillText('OSC', padX + 10, lowerTop + 14);
  if (f && f.wave && f.wave.length > 1) {
    const n = f.wave.length;
    const drawW = waveW - 16;
    const amp = lowerH / 2 - 10;
    ctx.beginPath();
    for (let i = 0; i < n; i++) {
      const x = padX + 8 + (i / (n - 1)) * drawW;
      const wy = Math.max(-1, Math.min(1, f.wave[i] || 0));
      const y = midY - wy * amp;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.strokeStyle = `rgba(${amberRgb},0.95)`;
    ctx.lineWidth = 1.6;
    ctx.lineJoin = 'round';
    ctx.stroke();
  }
  ctx.restore();

  // ---- stereo VU meters (RMS bar + peak-hold marker)
  const dbToY = (db) => lowerTop + lowerH - Math.max(0, Math.min(1, (db + 60) / 60)) * lowerH;
  const chW = Math.max(8, (meterW - 8) / 2);
  for (let c = 0; c < 2; c++) {
    const x = meterX + c * (chW + 8);
    ctx.fillStyle = `rgba(${amberRgb},0.06)`;
    visRoundRect(ctx, x, lowerTop, chW, lowerH, 7);
    ctx.fill();
    const rawDb = f && Number.isFinite(f.rms?.[c]) ? Math.max(-60, Math.min(0, f.rms[c])) : -60;
    const pkRaw = f && Number.isFinite(f.peak?.[c]) ? Math.max(-60, Math.min(0, f.peak[c])) : -60;
    const live = active && rawDb > -59.5;
    // VU ballistics: fast attack, gentler fall, integrated over real time so the needle moves
    // the same way at 60 fps as when IPC latency lowers the frame rate.
    if (live) {
      const prevDb = visDb[c];
      const kk = 1 - Math.exp(-dt / (rawDb > prevDb ? 0.045 : 0.28));
      visDb[c] = prevDb + (rawDb - prevDb) * kk;
    } else {
      visDb[c] = visDb[c] + (-60 - visDb[c]) * (1 - Math.exp(-dt / 0.35));
    }
    const db = visDb[c];
    if (active && db > -59.5) {
      const y = dbToY(db);
      ctx.save();
      visRoundRect(ctx, x, lowerTop, chW, lowerH, 7);
      ctx.clip();
      const g = ctx.createLinearGradient(0, lowerTop + lowerH, 0, lowerTop);
      g.addColorStop(0, `rgba(${amberRgb},0.78)`);
      g.addColorStop(0.72, `rgba(${amberRgb},0.96)`);
      g.addColorStop(0.9, '#f0b155');
      g.addColorStop(1, '#df6157');
      ctx.fillStyle = g;
      ctx.fillRect(x, y, chW, lowerTop + lowerH - y);
      ctx.restore();
    }
    if (active && pkRaw > -59.5) {
      const held = Math.max((visHold[c] ?? -60) - 20 * dt, -60);
      visHold[c] = Math.max(pkRaw, held);
      const py = dbToY(Math.max(-60, Math.min(0, visHold[c])));
      ctx.fillStyle = textColor;
      ctx.globalAlpha = 0.82;
      ctx.fillRect(x, Math.max(lowerTop, py - 1.2), chW, 2);
      ctx.globalAlpha = 1;
    } else {
      visHold[c] = -120;
    }
    ctx.fillStyle = text3;
    ctx.textAlign = 'center';
    ctx.font = `600 11px ${VIS_MONO}`;
    ctx.fillText(c === 0 ? 'L' : 'R', x + chW / 2, lowerTop + lowerH + 15);
    ctx.font = `10px ${VIS_MONO}`;
    ctx.fillText(active && db > -59.5 ? `${db.toFixed(1)}` : '-inf', x + chW / 2, lowerTop + lowerH + 28);
  }
}

function refreshEqIndicators() {
  renderPlaybar();
  // 聆听页：就地更新均衡器徽标与入口按钮，避免整页重绘打断歌词滚动
  document.querySelectorAll('.np-actions .eq-btn').forEach((b) => {
    b.classList.toggle('on', !!S.eq.enabled);
    let dot = b.querySelector('.fx-dot');
    if (S.eq.enabled && !dot) {
      dot = document.createElement('span');
      dot.className = 'fx-dot';
      b.appendChild(dot);
    } else if (!S.eq.enabled && dot) {
      dot.remove();
    }
    b.title = eqHintText();
  });
  const chip = document.querySelector('.listen .chips .eq-chip');
  if (chip) {
    chip.textContent = eqHintText();
    chip.style.display = S.eq.enabled ? '' : 'none';
  }
  // 专业页：只替换均衡器卡片，保留当前滚动位置
  if (S.route.view === 'pro') {
    const card = document.querySelector('#view .eq-pro-card');
    if (card) card.outerHTML = eqProCardHTML();
  }
}

async function applyEqPreset(id) {
  const p = eqPresetList().find((x) => x.id === id);
  if (!p) return;
  const gains = Array.isArray(p.gains) ? p.gains.slice(0, EQ_BAND_COUNT).map((g) => Math.round((Number(g) || 0) * 10) / 10) : [];
  while (gains.length < EQ_BAND_COUNT) gains.push(0);
  S.eq.gains = gains;
  S.eq.preset = p.id;
  await pushEqNow();
  if (eqOpen) renderEqPanel();
  refreshEqIndicators();
}

async function saveEqCustomPreset() {
  const name = await promptDialog({
    title: '保存自定义预设',
    desc: '把当前 10 段均衡曲线保存为预设，之后可以在均衡器面板里随时调用。',
    placeholder: '例如：我的耳机、车载音响',
    value: '',
    okText: '保存',
    maxLength: 20,
  });
  if (name === null) return;
  const nm = name.trim();
  if (!nm) return;
  if (eqPresetList().some((p) => p.name === nm)) {
    toast(`已存在同名预设「${nm}」，请换个名字`, 'warn');
    return;
  }
  const id = `custom-${Date.now().toString(36)}`;
  S.eq.custom = [...(S.eq.custom || []), { id, name: nm, desc: '自定义预设', gains: eqConfigPayload().gains }];
  S.eq.preset = id;
  try {
    await api.setSetting('eq_custom', JSON.stringify(S.eq.custom));
  } catch (e) {
    toast(`保存预设失败：${e?.message || e}`, 'err');
    return;
  }
  await pushEqNow();
  if (eqOpen) renderEqPanel();
  refreshEqIndicators();
  toast(`已保存自定义预设「${nm}」`, 'ok', 1800);
}

async function deleteEqCustomPreset(id) {
  const target = (S.eq.custom || []).find((p) => p.id === id);
  if (!target) return;
  const ok = await confirmDialog({
    title: '删除自定义预设',
    desc: `确定删除自定义预设「${target.name}」吗？当前的均衡曲线不会改变。`,
    okText: '删除',
    danger: true,
  });
  if (!ok) return;
  S.eq.custom = (S.eq.custom || []).filter((p) => p.id !== id);
  try {
    await api.setSetting('eq_custom', JSON.stringify(S.eq.custom));
  } catch (e) {
    toast(`删除预设失败：${e?.message || e}`, 'err');
    return;
  }
  if (S.eq.preset === id) {
    const match = eqPresetList().find(
      (p) => Array.isArray(p.gains) && p.gains.length === EQ_BAND_COUNT && p.gains.every((g, k) => Math.abs((Number(g) || 0) - S.eq.gains[k]) < 0.051)
    );
    S.eq.preset = match ? match.id : 'custom';
  }
  await pushEqNow();
  if (eqOpen) renderEqPanel();
  refreshEqIndicators();
}

function onEqSliderInput(el) {
  const i = Number(el.dataset.eqBand);
  if (!Number.isInteger(i) || i < 0 || i >= EQ_BAND_COUNT) return;
  let v = Number(el.value);
  if (!Number.isFinite(v)) v = 0;
  v = Math.max(EQ_GAIN_MIN, Math.min(EQ_GAIN_MAX, v));
  S.eq.gains[i] = v;
  el.style.setProperty('--eq-fill', `${eqBandFill(v)}%`);
  const val = document.querySelector(`[data-eq-val="${i}"]`);
  if (val) {
    val.textContent = eqGainText(v);
    val.classList.toggle('up', v > 0.05);
    val.classList.toggle('down', v < -0.05);
  }
  const match = eqPresetList().find(
    (p) => Array.isArray(p.gains) && p.gains.length === EQ_BAND_COUNT && p.gains.every((g, k) => Math.abs((Number(g) || 0) - S.eq.gains[k]) < 0.051)
  );
  S.eq.preset = match ? match.id : 'custom';
  document.querySelectorAll('.eq-pill-wrap').forEach((w) => {
    const b = w.querySelector('.eq-pill');
    const on = !!b && b.dataset.preset === S.eq.preset;
    w.classList.toggle('on', on);
    if (b) b.classList.toggle('on', on);
  });
  const statusSpan = document.querySelector('.eq-status span');
  if (statusSpan && S.eq.enabled) statusSpan.textContent = `实时作用于播放 · 当前预设「${match ? match.name : '自定义'}」`;
  pushEq(60);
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
  syncSearchInput();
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
  const q = { genre: genre || undefined, sort: S.songs.sort, descending: S.songs.desc };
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
  const addBtn = document.querySelector('#view .toolbar [data-action="add-pl-ctx"]');
  if (addBtn) addBtn.hidden = !tracks.length;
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
  if (t.srcKind) rows.push(['加密来源', `${esc(srcKindLabel(t.srcKind))} · 本机解密播放（源文件只读，未修改）`]);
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
       ${t.srcKind && t.playPath ? `<button class="btn soft" data-role="reveal-cache">${icon('lock', 15)} 打开解码缓存</button>` : ''}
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
        modal.querySelector('[data-role="reveal-cache"]')?.addEventListener('click', async () => {
          try {
            await api.revealPath(t.playPath);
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
    ${item('export-audio', 'export', multi ? `导出所选 ${ids.length} 首音频文件…` : '导出音频文件…')}
    ${item('export-sel', 'list', multi ? `导出所选 ${ids.length} 首为歌单列表…` : '导出为歌单列表…')}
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
        case 'export-audio':
          await openAudioExportWizard({
            trackIds: ids,
            name: multi ? `所选 ${ids.length} 首` : '所选歌曲',
          });
          break;
        case 'export-sel':
          await openExportModal({
            trackIds: ids,
            name: multi ? `所选 ${ids.length} 首` : '所选歌曲',
          });
          break;
        case 'remove-pl': {
          // 批量删除走单次事务命令：逐首 IPC + 逐次提交在几千首时会慢到几十秒。
          const removed = await api.removeTracksFromPlaylist(playlistId, ids);
          await refreshLibraryLight();
          toast(multi ? `已从歌单移除 ${removed || ids.length} 首（文件与收藏不受影响）` : '已从歌单移除（文件与收藏不受影响）', 'info', 2000);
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

function showExportAllResult(res) {
  const list = (res.exported || [])
    .map(
      (r) => `<div class="exp-result-path">${icon('fileText', 15)} <span>${esc(r.fileName)}</span><span style="margin-left:auto;color:var(--text3);font-size:12px">${r.entryCount} 首${r.missingCount ? ` · ${r.missingCount} 缺失` : ''}</span></div>`
    )
    .join('');
  const skipped = (res.skipped || []).length
    ? `<div class="exp-hint">已跳过 ${res.skipped.length} 个空歌单：${esc(res.skipped.join('、'))}</div>`
    : '';
  const warnings = (res.warnings || []).map((w) => `<div class="exp-warn">${icon('info', 15)} ${esc(w)}</div>`).join('');
  const firstPath = res.exported?.[0]?.path || res.dir;
  openModal(
    `<h2>导出完成</h2>
     <p class="modal-desc">已导出 <b>${res.exported?.length || 0}</b> 个歌单到文件夹（含「已喜欢」，每个歌单一个 ${esc((res.format || 'm3u8').toUpperCase())} 文件）：<br><b>${esc(res.dir)}</b></p>
     <div style="max-height:260px;overflow:auto;display:flex;flex-direction:column;gap:6px">${list}</div>
     ${skipped}${warnings}
     <div class="modal-foot">
       <button class="btn ghost" data-role="done">完成</button>
       ${firstPath ? `<button class="btn primary" data-role="open-folder">${icon('folder', 15)} 打开所在文件夹</button>` : ''}
     </div>`,
    {
      onMount(modal, close) {
        modal.querySelector('[data-role="done"]').addEventListener('click', close);
        modal.querySelector('[data-role="open-folder"]')?.addEventListener('click', async () => {
          try {
            await api.revealPath(firstPath);
          } catch (e) {
            toast(e.message, 'err');
          }
        });
      },
    }
  );
}

async function openExportAllModal() {
  if (!(await ensurePro('歌单导出'))) return;
  let likedCount = 0;
  try {
    likedCount = (await api.liked()).length;
  } catch {}
  const playlistCount = S.playlists.length;
  const total = playlistCount + (likedCount ? 1 : 0);
  if (!total) {
    toast('还没有可以导出的歌单', 'info');
    return;
  }
  const formatCards = EXPORT_FORMATS.map(
    (f) => `<label class="fmt-card">
      <input type="radio" name="expAllFmt" value="${f.id}" ${f.id === 'm3u8' ? 'checked' : ''}>
      <span class="fmt-body"><b>${f.label}</b><span>${f.desc}</span></span>
    </label>`
  ).join('');

  openModal(
    `<h2>导出全部歌单</h2>
     <p class="modal-desc">将导出${likedCount ? `「已喜欢」（${likedCount} 首）和 ` : ''}${playlistCount} 个自建歌单，每个歌单保存为一个独立文件（文件名取歌单名，重名自动加序号）。只导出歌单列表，不复制音频文件；空歌单会自动跳过。</p>
     <div class="exp-section">
       <div class="exp-label">格式</div>
       <div class="fmt-grid">${formatCards}</div>
     </div>
     <div class="exp-section">
       <div class="exp-label">相对路径基准文件夹</div>
       <div class="exp-row">
         <input class="input" data-role="base" placeholder="留空则每个歌单自动使用曲目所在的公共目录" autocomplete="off" spellcheck="false">
         <button class="btn soft" type="button" data-role="pick-base">选择…</button>
       </div>
       <div class="exp-hint" data-role="base-hint"></div>
     </div>
     <label class="exp-check" data-role="abs-wrap"><input type="checkbox" data-role="abs"> 使用绝对路径（仅 M3U8 / M3U；换机器后可能失效）</label>
     <div class="modal-foot">
       <button class="btn ghost" data-dismiss>取消</button>
       <button class="btn primary" data-role="save">${icon('export', 15)} 选择文件夹并导出…</button>
     </div>`,
    {
      className: 'modal-lg',
      onMount(modal, close) {
        const baseInput = modal.querySelector('[data-role="base"]');
        baseInput.value = (
          S.settings.playlist_base_dir !== undefined
            ? S.settings.playlist_base_dir
            : api.lastPickDir('baseDir') || ''
        ).trim();
        const saveBase = () => {
          const val = baseInput.value.trim();
          S.settings.playlist_base_dir = val;
          api.setSetting('playlist_base_dir', val).catch(() => {});
        };
        const absWrap = modal.querySelector('[data-role="abs-wrap"]');
        const absCheck = modal.querySelector('[data-role="abs"]');
        const hint = modal.querySelector('[data-role="base-hint"]');
        const currentFormat = () => modal.querySelector('input[name="expAllFmt"]:checked')?.value || 'm3u8';
        const syncFormat = () => {
          const f = currentFormat();
          const allowAbs = f === 'm3u8' || f === 'm3u';
          absWrap.hidden = !allowAbs;
          if (!allowAbs) absCheck.checked = false;
          hint.textContent =
            f === 'json'
              ? '相对路径会相对于这个文件夹写入 JSON 的 base 字段；留空则每个歌单自动取曲目公共目录。'
              : f === 'csv'
                ? 'CSV 的“相对路径”列相对于这个文件夹；留空则每个歌单自动取曲目公共目录。'
                : f === 'txt'
                  ? 'TXT 仅供阅读，路径按相对基准文件夹展示；留空则每个歌单自动取曲目公共目录。'
                  : 'M3U8/M3U 里的相对路径相对于这个文件夹；留空则每个歌单自动取曲目公共目录。';
        };
        syncFormat();
        modal.querySelectorAll('input[name="expAllFmt"]').forEach((r) => r.addEventListener('change', syncFormat));
        modal.querySelector('[data-role="pick-base"]').addEventListener('click', async () => {
          const dir = await api.pickFolder('选择音频根目录（相对路径基准）', 'baseDir');
          if (dir) {
            baseInput.value = dir;
            saveBase();
          }
        });
        baseInput.addEventListener('change', saveBase);
        let busy = false;
        modal.querySelector('[data-role="save"]').addEventListener('click', async () => {
          if (busy) return;
          const dir = await api.pickFolder('选择导出全部歌单的文件夹', 'exportAllDir');
          if (!dir) return;
          busy = true;
          try {
            const res = await api.exportAllPlaylists({
              format: currentFormat(),
              baseDir: baseInput.value.trim() || null,
              absolutePaths: absCheck.checked,
              targetDir: dir,
            });
            close();
            showExportAllResult(res);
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

// ---------------------------------------------------------------------------- audio export wizard


// ---------------------------------------------------------------------------- audio export wizard

const EXPORT_DEFAULT_CFG = {
  mode: 'original',
  template: 'playlist',
  customTemplate: '{artist} - {title}',
  sidecars: { lrc: true, cover: true, playlist: true, report: false, coverMaxPx: 1000 },
  conflict: 'rename',
  verify: true,
  skipOversizeFat32: false,
  transcode: {
    format: 'mp3',
    bitrateKbps: 320,
    mp3Vbr: false,
    flacLevel: 5,
    sampleRate: 'keep',
    bitDepth: 16,
    channels: 'keep',
    volumePercent: 100,
    normalize: false,
    normalizeTarget: 90,
    concurrency: 0,
  },
  presetId: 'portable',
  targetDir: '',
};

const EXPORT_SAMPLE_RATES = [
  ['keep', '与源音频一致'],
  ['44100', '44.1 kHz'],
  ['48000', '48 kHz'],
  ['88200', '88.2 kHz'],
  ['96000', '96 kHz'],
  ['176400', '176.4 kHz'],
  ['192000', '192 kHz'],
];

const EXPORT_TC_FORMATS = [
  ['mp3', 'MP3', '兼容性最好（车机 / 便携播放器）'],
  ['aac', 'AAC（M4A）', '同码率音质更优，苹果 / 安卓通用'],
  ['flac', 'FLAC', '无损压缩，体积约为 WAV 的六成'],
  ['opus', 'Opus', '小体积高音质（不内嵌封面，建议同时导出 cover.jpg）'],
  ['wav', 'WAV', '无压缩 PCM，适合编辑 / 刻录'],
];

const EXPORT_TPLS = [
  ['playlist', '① 歌单文件夹', '<歌单名>/<序号>-<曲名>.<ext>'],
  ['artist_album', '② 艺人 / 专辑', '<艺人>/<专辑>/<碟号>-<曲目> <曲名>.<ext>'],
  ['flat', '③ 平铺', '<曲名>.<ext>，全部放在同一目录'],
  ['custom', '④ 自定义', '使用下方变量自由组合目录与文件名'],
];

function exportBitrateOptions(fmt) {
  if (fmt === 'mp3') return [320, 256, 192, 128];
  if (fmt === 'aac') return [256, 192, 128];
  if (fmt === 'opus') return [160, 128, 96, 64];
  return [];
}

function loadExportCfg() {
  const cfg = JSON.parse(JSON.stringify(EXPORT_DEFAULT_CFG));
  try {
    const raw = S.settings.export_last;
    if (raw) {
      const saved = JSON.parse(raw);
      if (saved && typeof saved === 'object') {
        for (const k of ['mode', 'template', 'customTemplate', 'conflict', 'presetId', 'targetDir']) {
          if (typeof saved[k] === 'string') cfg[k] = saved[k];
        }
        for (const k of ['verify', 'skipOversizeFat32']) {
          if (typeof saved[k] === 'boolean') cfg[k] = saved[k];
        }
        if (saved.sidecars && typeof saved.sidecars === 'object') Object.assign(cfg.sidecars, saved.sidecars);
        if (saved.transcode && typeof saved.transcode === 'object') Object.assign(cfg.transcode, saved.transcode);
      }
    }
  } catch {}
  if (!['original', 'transcode'].includes(cfg.mode)) cfg.mode = 'original';
  if (!['playlist', 'artist_album', 'flat', 'custom'].includes(cfg.template)) cfg.template = 'playlist';
  if (!['rename', 'skip', 'overwrite'].includes(cfg.conflict)) cfg.conflict = 'rename';
  if (!EXPORT_TC_FORMATS.some(([id]) => id === cfg.transcode.format)) cfg.transcode.format = 'mp3';
  const tc = cfg.transcode;
  if (!['keep', '1', '2'].includes(tc.channels)) tc.channels = 'keep';
  const vol = Number(tc.volumePercent);
  tc.volumePercent = Number.isFinite(vol) ? Math.max(1, Math.min(400, Math.round(vol))) : 100;
  tc.normalize = !!tc.normalize;
  const nt = Number(tc.normalizeTarget);
  tc.normalizeTarget = Number.isFinite(nt) ? Math.max(50, Math.min(100, Math.round(nt))) : 90;
  if (!EXPORT_SAMPLE_RATES.some(([id]) => id === tc.sampleRate)) tc.sampleRate = 'keep';
  return cfg;
}

async function saveExportLast(cfg) {
  const toSave = JSON.parse(JSON.stringify(cfg));
  delete toSave.allowOverwrite;
  const raw = JSON.stringify(toSave);
  await api.setSetting('export_last', raw);
  S.settings.export_last = raw;
}

async function openAudioExportWizard(opts = {}) {
  if (!(await ensurePro('音频转码与批量导出'))) return;
  let { playlistId = null, trackIds = null, name = '', tracks: preloaded = null, pendingCount = 0 } = opts;
  let tracks = [];
  let title = name || '歌单';
  try {
    if (preloaded && preloaded.length) {
      tracks = preloaded;
      trackIds = tracks.map((t) => t.id);
      title = name || '所选歌曲';
    } else if (playlistId != null) {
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
  if (!tracks.length) {
    toast('没有可以导出的曲目', 'info');
    return;
  }

  const cfg = loadExportCfg();
  let presets = [];
  let disks = [];
  try {
    presets = await api.exportPresets();
  } catch {}
  try {
    disks = await api.exportDisks();
  } catch {}
  if (!cfg.targetDir) {
    cfg.targetDir = api.lastPickDir('exportDir') || '';
    if (!cfg.targetDir) {
      try {
        cfg.targetDir = await api.exportSuggestDir();
      } catch {
        cfg.targetDir = '';
      }
    }
  }

  const totalMs = tracks.reduce((s, t) => s + (t.durationMs || 0), 0);
  const totalSize = tracks.reduce((s, t) => s + (t.fileSize || 0), 0);
  const modeCards = [
    ['original', '原样导出音频文件（默认）', '字节级拷贝，不解码不转码，保留原扩展名、标签与内嵌封面；可选 SHA-256 逐文件校验。'],
    ['transcode', '转码导出', '转成 MP3 / AAC / FLAC / Opus / WAV，适合车机、便携播放器或节省空间（使用内置 ffmpeg，无需安装）。'],
  ]
    .map(
      ([v, t, d]) => `<label class="fmt-card">
        <input type="radio" name="expMode" value="${v}">
        <span class="fmt-body"><b>${t}</b><span>${d}</span></span>
      </label>`
    )
    .join('');
  const tplCards = EXPORT_TPLS.map(
    ([v, t, d]) => `<label class="fmt-card tpl-card">
      <input type="radio" name="expTpl" value="${v}">
      <span class="fmt-body"><b>${t}</b><span>${esc(d)}</span></span>
    </label>`
  ).join('');
  const tcFormatOptions = EXPORT_TC_FORMATS.map(([v, t, d]) => `<option value="${v}">${t} — ${d}</option>`).join('');
  const concOptions = [0, 1, 2, 3, 4, 6, 8]
    .map((n) => `<option value="${n}">${n === 0 ? '自动（CPU−1，最多 4）' : `${n} 个并发`}</option>`)
    .join('');
  const flacOptions = Array.from({ length: 9 }, (_, i) => `<option value="${i}">${i}${i === 5 ? '（默认）' : i === 0 ? '（最快）' : i === 8 ? '（最小）' : ''}</option>`).join('');
  const srOptions = EXPORT_SAMPLE_RATES.map(([v, t]) => `<option value="${v}">${t}</option>`).join('');

  const html = `<h2 data-role="hdr">导出音频</h2>
    <div class="exp-steps" data-role="steps">
      <span class="exp-step" data-step="1"><i>1</i>内容与方式</span>
      <span class="exp-step-sep"></span>
      <span class="exp-step" data-step="2"><i>2</i>位置与结构</span>
      <span class="exp-step-sep"></span>
      <span class="exp-step" data-step="3"><i>3</i>导出</span>
    </div>
    <p class="modal-desc" data-role="desc"></p>

    <section data-panel="1">
      <div class="exp-summary">
        <div class="exp-sum-title">《${esc(title)}》</div>
        <div class="exp-sum-meta">${tracks.length} 首 · ${fmtTotal(totalMs)} · ${fmtBytes(totalSize)}${pendingCount ? ` · ${pendingCount} 首待定位不导出` : ''}</div>
      </div>
      <div class="exp-label">导出方式</div>
      <div class="fmt-grid">${modeCards}</div>
      <div class="exp-warn">${icon('info', 15)} 导出只读取源文件，不会移动、删除或修改你的曲库文件；全过程不联网。</div>
      <div class="modal-foot exp-foot">
        <button class="btn ghost" data-dismiss>取消</button>
        <button class="btn ghost" data-role="only-list">仅导出歌单列表…</button>
        <button class="btn primary" data-role="next-2">下一步 ${icon('chevronRight', 15)}</button>
      </div>
    </section>

    <section data-panel="2" hidden>
      <div class="exp-preset-row">
        <span class="exp-label" style="margin:0">预设</span>
        <select class="select" data-role="preset" aria-label="导出预设"></select>
        <button class="btn soft sm" type="button" data-role="preset-save">${icon('plus', 13)} 保存为预设…</button>
        <button class="btn ghost sm" type="button" data-role="preset-delete" title="删除自定义预设">${icon('trash', 13)}</button>
      </div>

      <div class="exp-section">
        <div class="exp-label">目标文件夹</div>
        <div class="exp-row">
          <input class="input" data-role="target" placeholder="选择导出到哪个文件夹" autocomplete="off" spellcheck="false">
          <button class="btn soft" type="button" data-role="pick-target">选择…</button>
        </div>
        <div class="exp-device-row">
          <select class="select" data-role="device" aria-label="磁盘与可移动设备"></select>
          <span class="exp-disk" data-role="disk-info"></span>
        </div>
        <div class="exp-hint">可直接输入或选择任意文件夹；上方也可快速切换到 U 盘 / SD 卡（导出到 Amber导出 子目录）。</div>
      </div>

      <div class="exp-section">
        <div class="exp-label">输出结构</div>
        <div class="exp-tpl-grid">${tplCards}</div>
        <input class="input exp-custom-tpl" data-role="custom-tpl" placeholder="例如：{artist}/{album}/{track:02} {title}" autocomplete="off" spellcheck="false">
        <div class="exp-hint">可用变量：<code>{playlist}</code> <code>{artist}</code> <code>{album}</code> <code>{album_artist}</code> <code>{disc}</code> <code>{track}</code> <code>{title}</code> <code>{year}</code> <code>{genre}</code> <code>{index}</code> <code>{ext}</code>；数字可写 <code>{track:02}</code> 补零。非法字符会自动替换，路径过长时间自动截断。</div>
      </div>

      <div class="exp-section">
        <div class="exp-label">附带文件</div>
        <div class="exp-checks">
          <label class="exp-check"><input type="checkbox" data-role="sc-lrc"> 同名歌词 .lrc</label>
          <label class="exp-check"><input type="checkbox" data-role="sc-cover"> 封面 cover.jpg（专辑目录只放一份）</label>
          <label class="exp-check"><input type="checkbox" data-role="sc-playlist"> 歌单 playlist.m3u8</label>
          <label class="exp-check"><input type="checkbox" data-role="sc-report"> 导出报告 export-report.txt</label>
          <label class="exp-check exp-px" data-role="cover-px-wrap">封面最长边 <input class="input sm-input" type="number" min="200" max="3000" step="100" data-role="cover-px"> px</label>
        </div>
      </div>

      <div class="exp-section">
        <div class="exp-label">同名文件与校验</div>
        <div class="exp-row">
          <select class="select" data-role="conflict">
            <option value="rename">自动重命名（追加 (1)，推荐）</option>
            <option value="skip">跳过已存在的文件</option>
            <option value="overwrite">覆盖已存在的文件</option>
          </select>
        </div>
        <label class="exp-check exp-danger-check" data-role="ow-confirm-wrap" hidden><input type="checkbox" data-role="ow-confirm"> 我确认覆盖已存在的同名文件（覆盖后原文件不可恢复）</label>
        <div class="exp-checks" style="margin-top:2px">
          <label class="exp-check" data-role="verify-wrap"><input type="checkbox" data-role="verify"> 校验 SHA-256（原样导出；关闭可提速，仍会校验文件大小）</label>
          <label class="exp-check"><input type="checkbox" data-role="fat-skip"> 目标为 FAT32 且单个输出文件超过 4 GB 时跳过</label>
        </div>
      </div>

      <div class="exp-section exp-tc" data-role="tc-panel" hidden>
        <div class="exp-label">转码设置</div>
        <div class="exp-ffmpeg" data-role="ffmpeg-row"></div>
        <div class="exp-tc-grid">
          <div><div class="exp-sublabel">格式</div><select class="select" data-role="tc-format">${tcFormatOptions}</select></div>
          <div data-role="tc-br-wrap"><div class="exp-sublabel">码率</div><select class="select" data-role="tc-bitrate"></select></div>
          <div data-role="tc-flac-wrap" hidden><div class="exp-sublabel">FLAC 压缩级别</div><select class="select" data-role="tc-flac-level">${flacOptions}</select></div>
          <div><div class="exp-sublabel">采样率</div><select class="select" data-role="tc-sr">${srOptions}</select></div>
          <div><div class="exp-sublabel">声道数</div><select class="select" data-role="tc-channels"><option value="keep">与源音频一致</option><option value="2">立体声（2 声道）</option><option value="1">单声道（1 声道）</option></select></div>
          <div data-role="tc-depth-wrap" hidden><div class="exp-sublabel">位深</div><select class="select" data-role="tc-depth"><option value="16">16 bit</option><option value="24">24 bit</option></select></div>
          <div><div class="exp-sublabel">并发数</div><select class="select" data-role="tc-conc">${concOptions}</select></div>
        </div>
        <div class="exp-vol-block">
          <div class="exp-sublabel">音量倍数</div>
          <div class="exp-vol-row">
            <input type="range" min="50" max="200" step="5" data-role="tc-volume" aria-label="音量倍数">
            <input class="input sm-input" type="number" min="1" max="400" step="5" data-role="tc-volume-num" aria-label="音量倍数百分比"><span class="exp-unit">%</span>
          </div>
        </div>
        <div class="exp-norm-block">
          <label class="exp-check"><input type="checkbox" data-role="tc-normalize"> 自动统一音量（EBU R128 响度归一化）</label>
          <label class="exp-px exp-norm-target">目标音量 <input class="input sm-input" type="number" min="50" max="100" step="1" data-role="tc-norm-target" aria-label="目标音量"><span class="exp-unit">（90 ≈ −14 LUFS）</span></label>
        </div>
        <label class="exp-check" data-role="tc-vbr-wrap"><input type="checkbox" data-role="tc-vbr"> MP3 使用 VBR 可变码率（同档位音质更稳）</label>
        <div class="exp-hint" data-role="tc-hint"></div>
      </div>

      <div class="exp-section" data-role="meta-panel" hidden>
        <div class="exp-label">音乐文件信息（可选，按曲目编辑）</div>
        <div class="exp-meta-top">
          <select class="select" data-role="meta-track" aria-label="选择要编辑标签的曲目"></select>
          <button class="btn soft sm" type="button" data-role="meta-apply-all">应用到全部</button>
          <span class="exp-hint exp-meta-stat" data-role="meta-stat"></span>
        </div>
        <div class="exp-meta-grid">
          <div><div class="exp-sublabel">标题</div><input class="input" type="text" data-role="meta-title" placeholder="留空保持原值" autocomplete="off" spellcheck="false"></div>
          <div><div class="exp-sublabel">艺术家</div><input class="input" type="text" data-role="meta-artist" placeholder="留空保持原值" autocomplete="off" spellcheck="false"></div>
          <div><div class="exp-sublabel">专辑</div><input class="input" type="text" data-role="meta-album" placeholder="留空保持原值" autocomplete="off" spellcheck="false"></div>
          <div><div class="exp-sublabel">年份</div><input class="input" type="text" data-role="meta-year" placeholder="如 2025" autocomplete="off" spellcheck="false"></div>
          <div><div class="exp-sublabel">流派</div><input class="input" type="text" data-role="meta-genre" placeholder="如 Pop / 流行" autocomplete="off" spellcheck="false"></div>
        </div>
        <div class="exp-hint">选择一首歌修改它在导出文件里的标签，留空沿用原标签；点“应用到全部”把当前填写值套用到全部曲目。仅转码导出生效，原样导出是字节级拷贝，不会改动标签。</div>
      </div>

      <div class="exp-preview" data-role="preview"></div>

      <div class="modal-foot exp-foot">
        <button class="btn ghost" type="button" data-role="back-1">上一步</button>
        <button class="btn ghost" data-dismiss>取消</button>
        <button class="btn primary" type="button" data-role="start" disabled>${icon('export', 15)} 开始导出</button>
      </div>
    </section>

    <section data-panel="3" hidden>
      <div data-role="run-view">
        <div class="exp-run-head"><b data-role="run-phase">准备中…</b><span data-role="run-ratio"></span></div>
        <div class="exp-progress"><i data-role="run-fill"></i></div>
        <div class="exp-run-file" data-role="run-file"></div>
        <div class="exp-run-stats" data-role="run-stats"></div>
        <div class="exp-foot exp-run-foot">
          <button class="btn ghost" type="button" data-role="run-cancel">${icon('x', 15)} 取消导出</button>
          <span class="exp-hint" data-role="run-note">取消会在当前文件处理完成后停止，不会留下半截文件。</span>
        </div>
      </div>
      <div data-role="report-view" hidden></div>
    </section>`;

  let closed = false;
  let step = 1;
  let preview = null;
  let previewTimer = null;
  let previewSeq = 0;
  let jobId = null;
  let running = false;
  let earlyProgress = [];
  let earlyDone = null;
  let unlisteners = [];
  let onKey = null;
  let modalRef = null;

  openModal(html, {
    className: 'modal-xl exp-wizard',
    dismissable: false,
    onMount(modal, close) {
      modalRef = modal;
      const $ = (role) => modal.querySelector(`[data-role="${role}"]`);
      const panel = (n) => modal.querySelector(`[data-panel="${n}"]`);

      const cleanup = () => {
        if (closed) return;
        closed = true;
        clearTimeout(previewTimer);
        for (const fn of unlisteners) {
          try {
            fn();
          } catch {}
        }
        unlisteners = [];
        if (onKey) document.removeEventListener('keydown', onKey, true);
      };
      const closeWizard = () => {
        cleanup();
        close();
      };

      onKey = (e) => {
        if (e.key !== 'Escape' || !modal.isConnected) return;
        const top = document.querySelector('#layer .modal-backdrop:last-child .modal');
        if (top !== modal) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        if (running) {
          toast('正在导出中，请等待完成或点击“取消导出”', 'info', 2000);
        } else {
          closeWizard();
        }
      };
      document.addEventListener('keydown', onKey, true);

      modal.querySelectorAll('[data-dismiss]').forEach((b) => b.addEventListener('click', () => cleanup()));

      const setDesc = () => {
        $('desc').textContent =
          step === 1
            ? `《${title}》· ${tracks.length} 首${pendingCount ? `（另有 ${pendingCount} 首待定位）` : ''}。先确认导出方式，下一步设置目标文件夹与结构。`
            : step === 2
              ? '设置目标位置、输出结构与附带文件；下方会实时预览路径、空间与提示。'
              : '导出进行中，可随时取消；完成后可重试失败或未完成的曲目。';
      };
      const showStep = (n) => {
        step = n;
        [1, 2, 3].forEach((i) => {
          panel(i).hidden = i !== n;
          modal.querySelector(`.exp-step[data-step="${i}"]`).classList.toggle('on', i === n);
        });
        setDesc();
      };

      // ---------------- form <-> config
      const readForm = () => {
        const modeEl = modal.querySelector('input[name="expMode"]:checked');
        if (modeEl) cfg.mode = modeEl.value;
        cfg.template = modal.querySelector('input[name="expTpl"]:checked')?.value || 'playlist';
        cfg.customTemplate = $('custom-tpl').value;
        cfg.targetDir = $('target').value.trim();
        cfg.sidecars.lrc = $('sc-lrc').checked;
        cfg.sidecars.cover = $('sc-cover').checked;
        cfg.sidecars.playlist = $('sc-playlist').checked;
        cfg.sidecars.report = $('sc-report').checked;
        const px = Number($('cover-px').value);
        cfg.sidecars.coverMaxPx = Number.isFinite(px) && px > 0 ? Math.max(200, Math.min(3000, Math.round(px))) : 1000;
        cfg.conflict = $('conflict').value;
        cfg.verify = $('verify').checked;
        cfg.skipOversizeFat32 = $('fat-skip').checked;
        cfg.transcode.format = $('tc-format').value;
        const bv = $('tc-bitrate').value;
        if (bv) cfg.transcode.bitrateKbps = Number(bv);
        cfg.transcode.mp3Vbr = $('tc-vbr').checked;
        cfg.transcode.flacLevel = Number($('tc-flac-level').value);
        cfg.transcode.sampleRate = $('tc-sr').value;
        cfg.transcode.channels = $('tc-channels').value;
        const volN = Number($('tc-volume-num').value);
        if (Number.isFinite(volN) && $('tc-volume-num').value !== '') {
          cfg.transcode.volumePercent = Math.max(1, Math.min(400, Math.round(volN)));
        }
        cfg.transcode.normalize = $('tc-normalize').checked;
        const ntN = Number($('tc-norm-target').value);
        if (Number.isFinite(ntN) && $('tc-norm-target').value !== '') {
          cfg.transcode.normalizeTarget = Math.max(50, Math.min(100, Math.round(ntN)));
        }
        cfg.transcode.bitDepth = Number($('tc-depth').value);
        cfg.transcode.concurrency = Number($('tc-conc').value);
      };

      const writeForm = () => {
        modal.querySelectorAll('input[name="expMode"]').forEach((r) => {
          r.checked = r.value === cfg.mode;
        });
        modal.querySelectorAll('input[name="expTpl"]').forEach((r) => {
          r.checked = r.value === cfg.template;
        });
        $('custom-tpl').value = cfg.customTemplate || '';
        $('target').value = cfg.targetDir || '';
        $('sc-lrc').checked = !!cfg.sidecars.lrc;
        $('sc-cover').checked = !!cfg.sidecars.cover;
        $('sc-playlist').checked = !!cfg.sidecars.playlist;
        $('sc-report').checked = !!cfg.sidecars.report;
        $('cover-px').value = cfg.sidecars.coverMaxPx || 1000;
        $('conflict').value = cfg.conflict;
        $('verify').checked = !!cfg.verify;
        $('fat-skip').checked = !!cfg.skipOversizeFat32;
        $('tc-format').value = cfg.transcode.format;
        $('tc-flac-level').value = String(cfg.transcode.flacLevel);
        $('tc-sr').value = cfg.transcode.sampleRate;
        $('tc-channels').value = ['keep', '1', '2'].includes(cfg.transcode.channels) ? cfg.transcode.channels : 'keep';
        $('tc-volume-num').value = String(cfg.transcode.volumePercent || 100);
        $('tc-normalize').checked = !!cfg.transcode.normalize;
        $('tc-norm-target').value = String(cfg.transcode.normalizeTarget || 90);
        $('tc-depth').value = String(cfg.transcode.bitDepth);
        $('tc-conc').value = String(cfg.transcode.concurrency);
        $('tc-vbr').checked = !!cfg.transcode.mp3Vbr;
        renderPresetOptions();
      };

      const syncVolumeUI = () => {
        const vol = Math.max(1, Math.min(400, Number(cfg.transcode.volumePercent) || 100));
        const slider = $('tc-volume');
        if (slider) slider.value = String(Math.max(50, Math.min(200, vol)));
        const num = $('tc-volume-num');
        if (num && document.activeElement !== num) num.value = String(vol);
        const nt = $('tc-norm-target');
        if (nt) {
          if (document.activeElement !== nt) nt.value = String(cfg.transcode.normalizeTarget || 90);
          nt.disabled = !cfg.transcode.normalize;
        }
        $('tc-normalize').checked = !!cfg.transcode.normalize;
      };

      // Per-track metadata overrides (transcode only); kept in memory for this wizard session.
      const meta = new Map();
      const META_FIELDS = ['title', 'artist', 'album', 'year', 'genre'];
      let metaCur = '';
      const updateMetaStat = () => {
        const n = meta.size;
        $('meta-stat').textContent = n ? `已修改 ${n} 首的标签` : '';
      };
      const metaCommit = () => {
        if (!metaCur) return;
        const obj = {};
        let any = false;
        for (const k of META_FIELDS) {
          const v = $(`meta-${k}`).value.trim();
          obj[k] = v;
          if (v) any = true;
        }
        if (any) meta.set(metaCur, obj);
        else meta.delete(metaCur);
        updateMetaStat();
      };
      const metaLoad = (id) => {
        const cur = meta.get(String(id)) || {};
        for (const k of META_FIELDS) {
          const el = $(`meta-${k}`);
          el.value = cur[k] || '';
          el.placeholder = k === 'year' ? '如 2025' : k === 'genre' ? '如 Pop / 流行' : '留空保持原值';
        }
      };
      const renderMetaTracks = () => {
        const sel = $('meta-track');
        sel.innerHTML = tracks
          .map((t, i) => `<option value="${t.id}">${i + 1}. ${esc(t.title || '未命名')}${t.artist ? ` — ${esc(t.artist)}` : ''}</option>`)
          .join('');
        if (tracks.length) {
          metaCur = String(tracks[0].id);
          sel.value = metaCur;
          metaLoad(metaCur);
        }
        updateMetaStat();
      };

      const refillBitrates = (fmt, preferred) => {
        const sel = $('tc-bitrate');
        const opts = exportBitrateOptions(fmt);
        sel.innerHTML = opts.map((v) => `<option value="${v}">${v} kbps</option>`).join('');
        let want = Number(preferred);
        if (!opts.includes(want)) want = opts[0] || 0;
        sel.value = want ? String(want) : '';
        return want;
      };

      const syncUI = () => {
        const isTc = cfg.mode === 'transcode';
        $('tc-panel').hidden = !isTc;
        $('meta-panel').hidden = !isTc;
        $('verify-wrap').hidden = isTc;
        $('custom-tpl').hidden = cfg.template !== 'custom';
        $('ow-confirm-wrap').hidden = cfg.conflict !== 'overwrite';
        if (cfg.conflict !== 'overwrite') $('ow-confirm').checked = false;
        $('cover-px-wrap').hidden = !cfg.sidecars.cover;
        const fmt = cfg.transcode.format;
        const brOpts = exportBitrateOptions(fmt);
        $('tc-br-wrap').hidden = brOpts.length === 0;
        $('tc-flac-wrap').hidden = fmt !== 'flac';
        $('tc-depth-wrap').hidden = !(fmt === 'flac' || fmt === 'wav');
        $('tc-vbr-wrap').hidden = !isTc || fmt !== 'mp3';
        if (brOpts.length) {
          const cur = Number(cfg.transcode.bitrateKbps);
          $('tc-bitrate').value = String(brOpts.includes(cur) ? cur : brOpts[0]);
        }
        syncVolumeUI();
        $('tc-hint').textContent =
          fmt === 'opus'
            ? 'Opus 不内嵌封面；建议同时勾选“封面 cover.jpg”。'
            : fmt === 'wav'
              ? 'WAV 不内嵌封面，标签支持有限；适合编辑 / 刻录，体积较大。'
              : fmt === 'flac'
                ? 'FLAC 无损压缩，会写入标签与内嵌封面（封面来自文件内嵌图或曲库封面缓存）。'
                : '标签与内嵌封面会写入输出文件。';
      };

      const renderPresetOptions = () => {
        const sel = $('preset');
        const cur = presets.find((p) => p.id === cfg.presetId);
        sel.innerHTML =
          (cur ? '' : '<option value="">自定义设置</option>') +
          presets.map((p) => `<option value="${esc(p.id)}">${esc(p.name)}${p.builtin ? '' : '（我的）'}</option>`).join('');
        sel.value = cur ? cur.id : '';
        const del = $('preset-delete');
        del.disabled = !(cur && !cur.builtin);
        del.title = cur && !cur.builtin ? '删除这个自定义预设' : '内置预设不能删除；可修改后“保存为预设”创建自定义副本';
      };

      const applyPreset = (p) => {
        cfg.presetId = p.id;
        cfg.mode = p.mode === 'transcode' ? 'transcode' : 'original';
        cfg.template = ['playlist', 'artist_album', 'flat', 'custom'].includes(p.template) ? p.template : 'playlist';
        cfg.customTemplate = p.customTemplate || '';
        if (p.sidecars) Object.assign(cfg.sidecars, p.sidecars);
        if (p.transcode) Object.assign(cfg.transcode, p.transcode);
        if (!['keep', '1', '2'].includes(cfg.transcode.channels)) cfg.transcode.channels = 'keep';
        const pv = Number(cfg.transcode.volumePercent);
        cfg.transcode.volumePercent = Number.isFinite(pv) ? Math.max(1, Math.min(400, Math.round(pv))) : 100;
        cfg.transcode.normalize = !!cfg.transcode.normalize;
        const pnt = Number(cfg.transcode.normalizeTarget);
        cfg.transcode.normalizeTarget = Number.isFinite(pnt) ? Math.max(50, Math.min(100, Math.round(pnt))) : 90;
        cfg.conflict = ['rename', 'skip', 'overwrite'].includes(p.conflict) ? p.conflict : 'rename';
        cfg.verify = !!p.verify;
        cfg.skipOversizeFat32 = !!p.skipOversizeFat32;
        cfg.transcode.bitrateKbps = refillBitrates(cfg.transcode.format, cfg.transcode.bitrateKbps);
        writeForm();
        syncUI();
        schedulePreview();
      };

      const presetFromCfg = (id, name) => ({
        id,
        name,
        builtin: false,
        mode: cfg.mode,
        template: cfg.template,
        customTemplate: cfg.customTemplate || '',
        transcode: { ...cfg.transcode },
        sidecars: { ...cfg.sidecars },
        conflict: cfg.conflict,
        verify: cfg.verify,
        skipOversizeFat32: cfg.skipOversizeFat32,
      });

      const renderDevices = () => {
        const sel = $('device');
        const opts = ['<option value="">' + (disks.length ? '切换到磁盘 / 可移动设备…' : '没有检测到磁盘信息') + '</option>'].concat(
          disks.map((d) => {
            const label = `${d.removable ? '可移动 · ' : ''}${d.mount}${d.name ? ` ${d.name}` : ''} · ${d.fileSystem || '未知文件系统'} · 可用 ${fmtBytes(d.availableBytes || 0)}`;
            return `<option value="${esc(d.mount)}">${esc(label)}</option>`;
          })
        );
        sel.innerHTML = opts.join('');
        sel.disabled = !disks.length;
        sel.onchange = () => {
          const mount = sel.value;
          if (!mount) return;
          const isWin = mount.includes('\\');
          const sep = isWin ? '\\' : '/';
          const base = mount.replace(/[\\/]+$/, '');
          cfg.targetDir = `${base}${sep}Amber导出`;
          $('target').value = cfg.targetDir;
          sel.value = '';
          runPreview();
        };
      };

      // ---------------- ffmpeg row
      const renderFfmpeg = (info) => {
        const row = $('ffmpeg-row');
        if (!info) {
          row.innerHTML = '';
          return;
        }
        if (info.found) {
          const label = info.bundled ? '内置 ffmpeg 已就绪（无需安装）' : 'ffmpeg 已就绪';
          const detail = info.bundled
            ? (String(info.version || '').replace(/^ffmpeg version\s+/i, '').split(' Copyright')[0] || 'audio build')
            : (info.path || '');
          const pickLabel = info.bundled ? '自定义…' : '更改…';
          row.innerHTML = `<span class="exp-ffmpeg-ok">${icon('check', 14)} ${label}</span><span class="exp-ffmpeg-path" title="${esc(info.path || '')}">${esc(detail)}</span><button class="btn ghost sm" type="button" data-role="pick-ffmpeg" title="指定自己的 ffmpeg 替代内置版本">${pickLabel}</button>`;
        } else {
          row.innerHTML = `<span class="exp-bad">${icon('info', 14)} 未检测到 ffmpeg，暂时无法转码。</span><button class="btn soft sm" type="button" data-role="pick-ffmpeg">选择 ffmpeg…</button>`;
        }
        row.querySelector('[data-role="pick-ffmpeg"]')?.addEventListener('click', async () => {
          const picked = await api.pickFfmpegFile();
          if (!picked) return;
          const val = picked.trim();
          try {
            await api.setSetting('ffmpeg_path', val);
            S.settings.ffmpeg_path = val;
            toast('已保存 ffmpeg 路径', 'ok');
          } catch (e) {
            toast(e.message, 'err');
          }
          await runPreview();
        });
      };

      // ---------------- preview
      const buildReq = (forStart = false) => {
        readForm();
        const custom = (cfg.customTemplate || '').trim();
        const req = {
          playlistId: playlistId != null ? playlistId : null,
          trackIds: playlistId == null ? trackIds : null,
          name: title,
          targetDir: cfg.targetDir,
          mode: cfg.mode,
          template: cfg.template,
          customTemplate: cfg.template === 'custom' ? custom : null,
          transcode: { ...cfg.transcode },
          metadataOverrides: (() => {
            const list = [];
            for (const [id, v] of meta) {
              const o = { trackId: Number(id) };
              let any = false;
              for (const k of META_FIELDS) {
                const val = (v && v[k] ? String(v[k]).trim() : '') || null;
                o[k] = val;
                if (val) any = true;
              }
              if (any) list.push(o);
            }
            return list;
          })(),
          sidecars: { ...cfg.sidecars },
          conflict: cfg.conflict,
          verify: cfg.verify,
          skipOversizeFat32: cfg.skipOversizeFat32,
          allowOverwrite: cfg.conflict === 'overwrite' && $('ow-confirm').checked,
          ffmpegPath: (S.settings.ffmpeg_path || '').trim() || null,
        };
        return req;
      };

      const updateStartState = () => {
        const btn = $('start');
        if (!preview) {
          btn.disabled = true;
          btn.title = '';
          return;
        }
        const owOk = !preview.requiresOverwriteConfirm;
        const tcBlocked = preview.mode === 'transcode' && !(preview.ffmpeg && preview.ffmpeg.found);
        const reasons = [];
        if (!preview.exportable) reasons.push('没有可导出的曲目');
        if (!preview.targetWritable) reasons.push('目标文件夹不可写');
        if (!preview.enoughSpace) reasons.push('目标磁盘剩余空间不足');
        if (tcBlocked) reasons.push('未检测到可用的 ffmpeg');
        if (!owOk) reasons.push('请先勾选确认覆盖同名文件');
        btn.disabled = reasons.length > 0;
        btn.title = reasons.join('；');
      };

      const renderPreview = (p) => {
        const host = $('preview');
        const samples = (p.samples || [])
          .map((e) => {
            const tag = e.skip ? `<em class="skip">${esc(e.skipReason || '跳过')}</em>` : e.note ? `<em>${esc(e.note)}</em>` : '';
            const enc = e.srcKind ? `<em class="enc" title="来源为加密音频，导出的是本机解码后的明文">${icon('lock', 11)} ${esc(srcKindLabel(e.srcKind))} 已解码</em>` : '';
            return `<div class="exp-sample${e.skip ? ' is-skip' : ''}">${icon('fileText', 14)}<span class="exp-sample-path" title="${esc(e.absPath)}">${esc(e.relPath)}</span>${enc}${tag}</div>`;
          })
          .join('');
        const more = p.total > (p.samples || []).length ? `<div class="exp-more">… 其余 ${p.total - (p.samples || []).length} 首</div>` : '';
        const warns = (p.warnings || []).map((w) => `<div class="exp-warn">${icon('info', 15)} ${esc(w)}</div>`).join('');
        const space = p.freeBytes != null ? `<span class="${p.enoughSpace ? '' : 'exp-bad'}">目标可用 ${fmtBytes(p.freeBytes)}${p.targetFs ? `（${esc(p.targetFs)}）` : ''}</span>` : '';
        host.innerHTML = `<div class="exp-preview-head">
            <span>将导出 <b>${p.exportable}</b> 首${p.skipped ? `，跳过 ${p.skipped} 首` : ''}</span>
            <span>预计 <b>${fmtBytes(p.totalBytes || 0)}</b></span>
            <span>${fmtTotal(p.totalDurationMs)}</span>
            ${space}
          </div>
          ${samples ? `<div class="exp-samples">${samples}${more}</div>` : ''}
          ${warns}`;
        const diskEl = $('disk-info');
        diskEl.textContent = p.freeBytes != null ? `${p.targetFs || '未知文件系统'} · 可用 ${fmtBytes(p.freeBytes)}` : '';
        diskEl.classList.toggle('exp-bad', !p.enoughSpace);
        renderFfmpeg(p.mode === 'transcode' ? p.ffmpeg : null);
        updateStartState();
      };

      const runPreview = async () => {
        if (closed || !modal.isConnected) return;
        const req = buildReq();
        $('start').disabled = true;
        if (!req.targetDir) {
          preview = null;
          $('preview').innerHTML = `<div class="exp-empty">${icon('folder', 16)} 请选择目标文件夹后查看预览。</div>`;
          $('disk-info').textContent = '';
          updateStartState();
          return;
        }
        const seq = ++previewSeq;
        const host = $('preview');
        host.classList.add('is-loading');
        if (!preview) host.innerHTML = spinner('正在计算导出预览…');
        try {
          const p = await api.previewAudioExport(req);
          if (seq !== previewSeq || closed) return;
          preview = p;
          renderPreview(p);
        } catch (e) {
          if (seq !== previewSeq || closed) return;
          preview = null;
          host.innerHTML = `<div class="exp-warn">${icon('info', 15)} ${esc(e.message || String(e))}</div>`;
          $('disk-info').textContent = '';
          updateStartState();
        } finally {
          if (seq === previewSeq && !closed) host.classList.remove('is-loading');
        }
      };

      const schedulePreview = () => {
        clearTimeout(previewTimer);
        previewTimer = setTimeout(runPreview, 320);
      };

      // ---------------- events
      modal.querySelectorAll('input[name="expMode"]').forEach((r) =>
        r.addEventListener('change', () => {
          readForm();
          syncUI();
          schedulePreview();
        })
      );

      modal.querySelector('[data-panel="2"]').addEventListener('input', (e) => {
        if (e.target.matches('.input')) {
          readForm();
          syncUI();
          schedulePreview();
        }
      });

      $('tc-volume').addEventListener('input', () => {
        $('tc-volume-num').value = $('tc-volume').value;
        readForm();
        saveExportLast(cfg).catch(() => {});
      });
      $('tc-volume-num').addEventListener('input', () => {
        const v = Number($('tc-volume-num').value);
        if ($('tc-volume-num').value !== '' && Number.isFinite(v)) {
          $('tc-volume').value = String(Math.max(50, Math.min(200, v)));
        }
        readForm();
        saveExportLast(cfg).catch(() => {});
      });

      $('meta-track').addEventListener('change', () => {
        metaCommit();
        metaCur = $('meta-track').value;
        metaLoad(metaCur);
      });
      modal.querySelector('[data-role="meta-panel"]').addEventListener('input', (e) => {
        if (e.target.matches('.input')) {
          metaCommit();
          schedulePreview();
        }
      });
      $('meta-apply-all').addEventListener('click', () => {
        metaCommit();
        const cur = meta.get(metaCur);
        if (!cur) {
          toast('请先在上面填写要应用的标签字段', 'info');
          return;
        }
        for (const t of tracks) meta.set(String(t.id), { ...cur });
        updateMetaStat();
        schedulePreview();
        toast(`已把当前标签套用到 ${tracks.length} 首`, 'ok');
      });

      modal.querySelector('[data-panel="2"]').addEventListener('change', (e) => {
        const t = e.target;
        if (t === $('preset')) {
          const p = presets.find((x) => x.id === t.value);
          if (p) applyPreset(p);
          else {
            cfg.presetId = '';
            renderPresetOptions();
          }
          return;
        }
        if (t.dataset.role === 'device') return;
        if (t.dataset.role === 'tc-format') {
          cfg.transcode.format = t.value;
          cfg.transcode.bitrateKbps = refillBitrates(t.value, 0);
          readForm();
          if (cfg.presetId) cfg.presetId = '';
          syncUI();
          schedulePreview();
          return;
        }
        readForm();
        if (cfg.presetId) cfg.presetId = '';
        renderPresetOptions();
        syncUI();
        schedulePreview();
      });

      $('pick-target').addEventListener('click', async () => {
        const dir = await api.pickFolder('选择导出目标文件夹', 'exportDir');
        if (!dir) return;
        $('target').value = dir;
        readForm();
        saveExportLast(cfg).catch(() => {});
        runPreview();
      });
      $('target').addEventListener('change', () => {
        readForm();
        saveExportLast(cfg).catch(() => {});
      });

      $('preset-save').addEventListener('click', async () => {
        readForm();
        const current = presets.find((p) => p.id === cfg.presetId && !p.builtin);
        const defaultName = current ? current.name : '';
        const name = await promptDialog({
          title: '保存为导出预设',
          desc: '预设会保存方式、结构、附带文件、冲突策略与转码参数（不含目标文件夹）。',
          value: defaultName,
          placeholder: '例如：我的车载 U 盘',
          okText: '保存',
          maxLength: 40,
        });
        if (!name) return;
        const id = current ? current.id : `user-${Date.now()}`;
        try {
          presets = await api.exportSavePreset(presetFromCfg(id, name));
          const saved = presets.find((p) => p.name === name && !p.builtin) || presets.find((p) => p.id === id);
          if (saved) cfg.presetId = saved.id;
          renderPresetOptions();
          toast(`已保存预设「${name}」`, 'ok');
        } catch (e) {
          toast(e.message, 'err');
        }
      });

      $('preset-delete').addEventListener('click', async () => {
        const cur = presets.find((p) => p.id === cfg.presetId && !p.builtin);
        if (!cur) return;
        const ok = await confirmDialog({ title: `删除预设「${cur.name}」？`, desc: '只删除预设，不影响音频或曲库。', okText: '删除', danger: true });
        if (!ok) return;
        try {
          presets = await api.exportDeletePreset(cur.id);
          cfg.presetId = '';
          renderPresetOptions();
          toast('预设已删除', 'info');
        } catch (e) {
          toast(e.message, 'err');
        }
      });

      $('next-2').addEventListener('click', () => {
        readForm();
        if (cfg.template === 'custom' && !(cfg.customTemplate || '').trim()) {
          toast('请填写自定义命名模板', 'info');
          return;
        }
        showStep(2);
        runPreview();
      });
      $('back-1').addEventListener('click', () => {
        if (running) return;
        showStep(1);
      });
      $('only-list').addEventListener('click', () => {
        closeWizard();
        openExportModal({ playlistId, trackIds, name: title });
      });

      // ---------------- run & report
      const resetRunUI = () => {
        $('run-phase').textContent = '准备中…';
        $('run-fill').style.width = '0%';
        $('run-ratio').textContent = '';
        $('run-file').textContent = '';
        $('run-stats').textContent = '';
        const cancelBtn = $('run-cancel');
        cancelBtn.disabled = false;
        cancelBtn.innerHTML = `${icon('x', 15)} 取消导出`;
        $('run-note').textContent = '取消会在当前文件处理完成后停止，不会留下半截文件。';
      };

      const updateRun = (p) => {
        const ph = p.phase || '';
        const labelMap = { copying: '正在拷贝音频', transcoding: '正在转码', verifying: '正在校验 SHA-256', sidecars: '正在写入附带文件', done: '即将完成' };
        $('run-phase').textContent = p.cancelled ? `${labelMap[ph] || '处理中'} · 正在取消` : labelMap[ph] || '处理中';
        const totalB = p.bytesTotal || 0;
        let ratio = 0;
        if (ph === 'sidecars') ratio = 1;
        else if (totalB > 0) {
          const cur = ph === 'copying' || ph === 'transcoding' ? Math.min(totalB, (p.bytesDone || 0) + (p.currentBytes || 0)) : Math.min(totalB, p.bytesDone || 0);
          ratio = cur / totalB;
        } else if (p.total > 0) {
          ratio = (p.done || 0) / p.total;
        }
        ratio = Math.max(0, Math.min(1, ratio));
        $('run-fill').style.width = `${Math.round(ratio * 100)}%`;
        $('run-ratio').textContent = `${Math.round(ratio * 100)}% · ${p.done || 0}/${p.total || 0}`;
        const curFile = p.currentFile ? `${p.currentFile}${p.currentTotal ? `（${fmtBytes(p.currentBytes || 0)} / ${fmtBytes(p.currentTotal)}）` : ''}` : '';
        $('run-file').textContent = curFile;
        const eta = !p.cancelled && p.etaSecs > 2 ? `剩余约 ${fmtTime(p.etaSecs * 1000)}` : '';
        $('run-stats').textContent = `成功 ${p.ok || 0} · 跳过 ${p.skipped || 0} · 失败 ${p.failed || 0}${p.speedBps > 0 ? ` · ${fmtBytes(p.speedBps)}/s` : ''}${eta ? ` · ${eta}` : ''}`;
        if (p.cancelled) {
          $('run-note').textContent = '正在取消：当前文件完成后停止，不会留下半截文件…';
          $('run-cancel').disabled = true;
          $('run-cancel').innerHTML = '正在取消…';
        }
      };

      const outcomeRow = (o, kind) => {
        const ic = kind === 'failed' ? 'info' : 'fileText';
        const who = o.artist ? `${o.artist} - ${o.title}` : o.title;
        return `<div class="exp-outcome ${kind}">${icon(ic, 14)}<div><b>${esc(who)}</b><span>${esc(o.error || '')}${o.error ? ' · ' : ''}${esc(o.relPath || '')}</span></div></div>`;
      };

      const outcomeList = (list, kind) =>
        list.slice(0, 200).map((o) => outcomeRow(o, kind)).join('') +
        (list.length > 200 ? `<div class="exp-more">… 其余 ${list.length - 200} 项见 export-report.txt</div>` : '');

      const renderReport = (r) => {
        const outcomes = r.outcomes || [];
        const failed = outcomes.filter((o) => o.status === 'failed');
        const skipped = outcomes.filter((o) => o.status === 'skipped');
        const cancelledList = outcomes.filter((o) => o.status === 'cancelled');
        const retryCount = failed.length + cancelledList.length;
        const title = r.cancelled ? '导出已取消' : failed.length ? '导出完成（部分失败）' : '导出完成';
        const cls = r.cancelled ? 'warn' : failed.length ? 'bad' : 'ok';
        const verified = r.verifyEnabled ? `SHA-256 通过 ${r.verifiedOk} 首${r.verifiedFailed ? `，失败 ${r.verifiedFailed} 首` : ''}` : '';
        const side = r.sidecars || {};
        const sideBits = [];
        if (side.lrcWritten) sideBits.push(`歌词 ${side.lrcWritten} 个`);
        if (side.coversWritten) sideBits.push(`封面 ${side.coversWritten} 张`);
        if (side.playlistPath) sideBits.push('playlist.m3u8');
        if (side.reportPath) sideBits.push('export-report.txt');
        const elapsed = r.elapsedMs >= 1000 ? `${(r.elapsedMs / 1000).toFixed(1)} 秒` : `${r.elapsedMs || 0} 毫秒`;
        const warns = (r.warnings || []).map((w) => `<div class="exp-warn">${icon('info', 15)} ${esc(w)}</div>`).join('');
        const failedHtml = failed.length
          ? `<div class="exp-out-block"><div class="exp-out-title">失败 ${failed.length} 首</div><div class="exp-out-list">${outcomeList(failed, 'failed')}</div></div>`
          : '';
        const cancelledHtml = cancelledList.length
          ? `<div class="exp-out-block"><div class="exp-out-title">未完成 ${cancelledList.length} 首（可重试）</div><div class="exp-out-list">${outcomeList(cancelledList, 'cancelled')}</div></div>`
          : '';
        const skippedHtml = skipped.length
          ? `<details class="exp-out-details"><summary>查看跳过 / 源文件缺失的 ${skipped.length} 首</summary><div class="exp-out-list">${outcomeList(skipped, 'skipped')}</div></details>`
          : '';
        const report = $('report-view');
        $('desc').textContent = r.cancelled
          ? '导出已取消：可重试未完成的曲目，或打开目标文件夹查看已导出的文件。'
          : failed.length
            ? '导出结束：部分曲目失败，可查看原因并重试，或打开目标文件夹查看已导出的文件。'
            : '导出已完成，可打开目标文件夹查看结果。';
        report.innerHTML = `<div class="exp-report">
          <div class="exp-report-head ${cls}">
            <span class="exp-report-ic">${failed.length === 0 && !r.cancelled ? icon('check', 26) : icon('info', 26)}</span>
            <div>
              <b>${title}</b>
              <span>《${esc(r.name)}》· 成功 ${r.okCount} 首${r.skipped ? ` · 跳过 ${r.skipped} 首` : ''}${r.failed ? ` · 失败 ${r.failed} 首` : ''}${r.unfinished ? ` · 未完成 ${r.unfinished} 首` : ''}</span>
            </div>
          </div>
          <div class="exp-report-grid">
            <div><span>方式</span><b>${esc(r.transcodeSummary || '')}</b></div>
            <div><span>写入大小</span><b>${fmtBytes(r.bytes || 0)}</b></div>
            <div><span>耗时</span><b>${esc(elapsed)}</b></div>
            ${verified ? `<div><span>校验</span><b>${esc(verified)}</b></div>` : ''}
            ${sideBits.length ? `<div><span>附带文件</span><b>${esc(sideBits.join(' · '))}</b></div>` : ''}
          </div>
          <div class="exp-result-path">${icon('folder', 15)} <span>${esc(r.targetDir)}</span></div>
          ${warns}
          ${failedHtml}${cancelledHtml}${skippedHtml}
          <div class="modal-foot exp-foot">
            <button class="btn ghost" type="button" data-role="report-close">完成</button>
            ${retryCount ? `<button class="btn soft" type="button" data-role="report-retry">${icon('refresh', 15)} 重试未完成（${retryCount} 首）</button>` : ''}
            <button class="btn primary" type="button" data-role="report-open">${icon('folder', 15)} 打开目标文件夹</button>
          </div>
        </div>`;
        $('run-view').hidden = true;
        report.hidden = false;
        report.querySelector('[data-role="report-close"]')?.addEventListener('click', closeWizard);
        report.querySelector('[data-role="report-open"]')?.addEventListener('click', async () => {
          try {
            await api.revealPath(r.targetDir);
          } catch (e) {
            toast(e.message, 'err');
          }
        });
        report.querySelector('[data-role="report-retry"]')?.addEventListener('click', async () => {
          if (running) return;
          try {
            report.hidden = true;
            $('run-view').hidden = false;
            resetRunUI();
            running = true;
            await api.retryAudioExport(jobId);
          } catch (e) {
            running = false;
            $('run-view').hidden = true;
            report.hidden = false;
            toast(e.message, 'err');
          }
        });
      };

      const onProgress = (e) => {
        const p = e.payload;
        if (!p) return;
        if (!jobId) {
          if (running) earlyProgress.push(p);
          return;
        }
        if (p.jobId !== jobId) return;
        updateRun(p);
      };
      const onDone = (e) => {
        const p = e.payload;
        if (!p) return;
        if (!jobId) {
          if (running) earlyDone = p;
          return;
        }
        if (p.jobId !== jobId) return;
        running = false;
        renderReport(p.report);
      };
      (async () => {
        try {
          unlisteners.push(await api.listen('export:progress', onProgress));
          unlisteners.push(await api.listen('export:done', onDone));
        } catch {}
      })();

      $('run-cancel').addEventListener('click', async () => {
        if (!jobId || !running) return;
        $('run-cancel').disabled = true;
        $('run-cancel').innerHTML = '正在取消…';
        $('run-note').textContent = '正在取消：当前文件完成后停止，不会留下半截文件…';
        try {
          await api.cancelAudioExport(jobId);
        } catch (e) {
          if (running) toast(e.message, 'err');
        }
      });

      $('start').addEventListener('click', async () => {
        if (running || !preview) return;
        readForm();
        if (cfg.template === 'custom' && !(cfg.customTemplate || '').trim()) {
          toast('请填写自定义命名模板', 'info');
          return;
        }
        const req = buildReq(true);
        // Persist settings for next time (without the overwrite confirmation).
        running = true;
        try {
          await saveExportLast(cfg);
        } catch {}
        showStep(3);
        $('report-view').hidden = true;
        $('run-view').hidden = false;
        resetRunUI();
        jobId = null;
        earlyProgress = [];
        earlyDone = null;
        try {
          const res = await api.startAudioExport(req);
          jobId = res.jobId;
          const buffered = earlyProgress.filter((p) => p.jobId === jobId);
          earlyProgress = [];
          for (const p of buffered) updateRun(p);
          if (earlyDone && earlyDone.jobId === jobId) {
            const done = earlyDone;
            earlyDone = null;
            running = false;
            renderReport(done.report);
          } else {
            earlyDone = null;
          }
        } catch (e) {
          running = false;
          earlyProgress = [];
          earlyDone = null;
          toast(e.message, 'err');
          showStep(2);
          runPreview();
        }
      });

      // ---------------- init
      refillBitrates(cfg.transcode.format, cfg.transcode.bitrateKbps);
      writeForm();
      syncUI();
      renderMetaTracks();
      renderDevices();
      setDesc();
      showStep(1);
      runPreview();
    },
    onClose() {
      if (closed) return;
      closed = true;
      clearTimeout(previewTimer);
      for (const fn of unlisteners) {
        try {
          fn();
        } catch {}
      }
      unlisteners = [];
      if (onKey) document.removeEventListener('keydown', onKey, true);
    },
  });
}

async function openAudioExportForRoute(quiet = false) {
  const v = S.route.view;
  const p = S.route.params || {};
  try {
    if (v === 'playlist') return await openAudioExportWizard({ playlistId: Number(p.id) });
    if (v === 'album') {
      const tracks = await api.albumTracks(p.album || '');
      if (!tracks.length) {
        if (!quiet) toast('这张专辑没有可以导出的曲目', 'info');
        return;
      }
      return await openAudioExportWizard({ tracks, name: p.album || '专辑' });
    }
    if (v === 'artist') {
      const tracks = await api.artistTracks(p.name || '', 'album');
      if (!tracks.length) {
        if (!quiet) toast('这位艺人没有可以导出的曲目', 'info');
        return;
      }
      return await openAudioExportWizard({ tracks, name: p.name || '艺人' });
    }
    if (v === 'songs') {
      const tracks = S.songs.tracks || [];
      if (!tracks.length) {
        if (!quiet) toast('当前列表没有可以导出的曲目', 'info');
        return;
      }
      const filter = (S.songs.filter || '').trim();
      return await openAudioExportWizard({ tracks, name: `${p.genre || '全部歌曲'}${filter ? `（${filter}）` : ''}` });
    }
    if (v === 'liked' || v === 'recent' || v === 'top') {
      const tracks = v === 'liked' ? await api.liked() : v === 'recent' ? await api.recent(80) : await api.top(80);
      if (!tracks.length) {
        if (!quiet) toast('这个列表没有可以导出的曲目', 'info');
        return;
      }
      const name = v === 'liked' ? '已喜欢' : v === 'recent' ? '最近播放' : '最常播放';
      return await openAudioExportWizard({ tracks, name });
    }
    if (!quiet) toast('当前页面没有可导出的歌曲列表；可在歌曲、专辑、艺人或歌单页导出音频', 'info');
  } catch (e) {
    toast(e.message, 'err');
  }
}

async function openExportModal(opts = {}) {
  if (!(await ensurePro('歌单导出'))) return;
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
        baseInput.value = (
          S.settings.playlist_base_dir !== undefined
            ? S.settings.playlist_base_dir
            : api.lastPickDir('baseDir') || ''
        ).trim();
        const saveBase = () => {
          const val = baseInput.value.trim();
          S.settings.playlist_base_dir = val;
          api.setSetting('playlist_base_dir', val).catch(() => {});
        };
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
          const dir = await api.pickFolder('选择音频根目录（相对路径基准）', 'baseDir');
          if (dir) {
            baseInput.value = dir;
            saveBase();
          }
        });
        baseInput.addEventListener('change', saveBase);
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
  if (!(await ensurePro('歌单导入'))) return;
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
  const folder = await api.pickFolder('选择歌曲原来所在的文件夹（重新定位）', 'relinkFolder');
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

// ---------------------------------------------------------------------------- unlock flows

async function addUnlockPaths(paths) {
  if (!paths || !paths.length) return;
  if (S.unlock.busy) return;
  let added;
  try {
    added = await api.unlockCollect(paths);
  } catch (e) {
    toast(`添加失败：${e.message}`, 'err');
    return;
  }
  if (!added || !added.length) {
    toast('没有找到支持的音频文件（支持常见音频与 NCM / KGM / KGMA / VPR / KGG / KWM / QMC / mflac 等加密格式）', 'warn', 5200);
    return;
  }
  const u = S.unlock;
  const map = new Map(u.files.map((f) => [f.path.toLowerCase(), f]));
  let newCount = 0;
  let newEnc = 0;
  for (const c of added) {
    const key = c.path.toLowerCase();
    if (!map.has(key)) {
      newCount++;
      if (c.isEncrypted) newEnc++;
    }
    map.set(key, c);
    if (c.isEncrypted) u.selected.add(c.path);
  }
  u.files = [...map.values()];
  if (!u.files.some((f) => f.isEncrypted)) u.filter = 'all';
  await renderKeepScroll();
  if (newCount) toast(`已添加 ${newCount} 个文件${newEnc ? `，其中 ${newEnc} 个加密音乐已勾选` : '（均为普通音频）'}`, 'ok', 3200);
  else toast('这些文件已经在列表里了', 'info', 2200);
}

async function renderKeepScroll() {
  const host = $('view');
  const top = host ? host.scrollTop : 0;
  await render();
  if (host && S.route.view === 'unlock') host.scrollTop = top;
}

async function refreshUnlockAfterOp() {
  const u = S.unlock;
  try {
    if (u.files.length) {
      const fresh = await api.unlockCollect(u.files.map((f) => f.path));
      const byPath = new Map(fresh.map((c) => [c.path.toLowerCase(), c]));
      u.files = u.files.map((f) => byPath.get(f.path.toLowerCase()) || f);
    }
  } catch (e) {
    console.warn('refresh unlock list', e);
  }
  S.unlockStatus = await api.unlockStatus().catch(() => S.unlockStatus);
  if (S.unlockStatus?.cache) S.unlockCache = S.unlockStatus.cache;
  await renderKeepScroll();
  renderSidebar();
}

function updateUnlockProgressDom() {
  const el = $('unlockProgress');
  if (!el) return;
  const b = S.unlock.busy;
  if (!b) {
    el.hidden = true;
    return;
  }
  el.hidden = false;
  const pct = b.total ? Math.round((b.done / b.total) * 100) : 0;
  const name = b.current ? String(b.current).split(/[\\/]/).pop() : '';
  const title = el.querySelector('.ulp-title');
  const count = el.querySelector('.ulp-count');
  const fill = el.querySelector('.ulp-fill');
  if (title) title.textContent = b.kind === 'export' ? `正在解锁并导出：${name}` : `正在导入曲库：${name}`;
  if (count) count.textContent = `${b.done} / ${b.total} · ${pct}%`;
  if (fill) fill.style.width = `${pct}%`;
}

async function runUnlockExport(paths) {
  const u = S.unlock;
  if (!paths || !paths.length || u.busy) return;
  if (!(await ensurePro('加密音乐解锁与导出'))) return;
  const ekey = (u.ekey || '').trim();
  const format = ['mp3', 'flac', 'wav'].includes(u.format) ? u.format : 'original';
  const destDir = (u.destDir || '').trim();
  u.results = {};
  u.busy = { kind: 'export', done: 0, total: paths.length, current: paths[0] };
  await renderKeepScroll();
  for (let i = 0; i < paths.length; i++) {
    const p = paths[i];
    u.busy.current = p;
    updateUnlockProgressDom();
    let r;
    try {
      r = await api.unlockExport({ path: p, destDir, format, ekey: ekey || null });
    } catch (err) {
      r = { path: p, ok: false, error: err?.message || String(err) };
    }
    u.results[p] = r;
    u.busy.done = i + 1;
    updateUnlockProgressDom();
  }
  const results = Object.values(u.results);
  const okN = results.filter((r) => r.ok).length;
  const failN = results.length - okN;
  u.busy = null;
  await refreshUnlockAfterOp();
  if (failN) toast(`导出完成：成功 ${okN} 个，失败 ${failN} 个`, okN ? 'warn' : 'err', 6000);
  else toast(`已导出 ${okN} 个文件${destDir ? `到 ${destDir}` : '到源文件所在文件夹'}`, 'ok', 4200);
}

async function runUnlockImport(paths) {
  const u = S.unlock;
  if (!paths || !paths.length || u.busy) return;
  const ekey = (u.ekey || '').trim();
  u.imports = {};
  u.importedIds = [];
  u.busy = { kind: 'import', done: 0, total: paths.length, current: paths[0] };
  await renderKeepScroll();
  for (let i = 0; i < paths.length; i++) {
    const p = paths[i];
    u.busy.current = p;
    updateUnlockProgressDom();
    try {
      const items = await api.unlockImport([p], ekey || null);
      const it = items && items[0];
      if (it) {
        u.imports[p] = it;
        if (it.ok && it.trackId != null) u.importedIds.push(it.trackId);
      } else {
        u.imports[p] = { path: p, ok: false, error: '后端没有返回结果' };
      }
    } catch (err) {
      u.imports[p] = { path: p, ok: false, error: err?.message || String(err) };
    }
    u.busy.done = i + 1;
    updateUnlockProgressDom();
  }
  const items = Object.values(u.imports);
  const okN = items.filter((x) => x.ok).length;
  const failN = items.length - okN;
  u.busy = null;
  await refreshLibraryData().catch(() => {});
  await refreshUnlockAfterOp();
  if (failN) toast(`导入完成：成功 ${okN} 首，失败 ${failN} 个`, okN ? 'warn' : 'err', 6000);
  else toast(`已导入 ${okN} 首到曲库`, 'ok', 4200);
}

function onUnlockCheckChange(input) {
  const u = S.unlock;
  if (u.busy) return;
  if (input.dataset.unlockCheck === 'all') {
    for (const f of unlockVisibleFiles()) {
      if (input.checked) u.selected.add(f.path);
      else u.selected.delete(f.path);
    }
  } else {
    const p = input.dataset.path;
    if (!p) return;
    if (input.checked) u.selected.add(p);
    else u.selected.delete(p);
  }
  syncUnlockSelectionDom();
}

function syncUnlockSelectionDom() {
  const u = S.unlock;
  const visible = unlockVisibleFiles();
  document.querySelectorAll('#view .ul-row[data-unlock-row]').forEach((row) => {
    const on = u.selected.has(row.dataset.unlockRow);
    row.classList.toggle('selected', on);
    const cb = row.querySelector('input[data-unlock-check="one"]');
    if (cb) cb.checked = on;
  });
  const all = document.querySelector('#view input[data-unlock-check="all"]');
  if (all) {
    const visSel = visible.filter((f) => u.selected.has(f.path)).length;
    all.checked = visible.length > 0 && visSel === visible.length;
    all.indeterminate = visSel > 0 && visSel < visible.length;
  }
  const selFiles = unlockSelectedFiles();
  const selPlain = selFiles.filter((f) => !f.isEncrypted).length;
  const info = document.querySelector('#view .ul-selinfo');
  if (info) info.innerHTML = `已选 <b>${selFiles.length}</b> 个文件${selPlain ? `（其中 ${selPlain} 个普通音频）` : ''}`;
  const busy = !!u.busy;
  const expBtn = document.querySelector('#view [data-action="unlock-export-selected"]');
  if (expBtn) {
    expBtn.disabled = busy || !selFiles.length;
    const lab = expBtn.querySelector('.ul-btn-label');
    if (lab) lab.textContent = `解锁并导出所选${selFiles.length ? `（${selFiles.length}）` : ''}`;
  }
  const impBtn = document.querySelector('#view [data-action="unlock-import-selected"]');
  if (impBtn) {
    impBtn.disabled = busy || !selFiles.length;
    const lab = impBtn.querySelector('.ul-btn-label');
    if (lab) lab.textContent = `导入所选到曲库${selFiles.length ? `（${selFiles.length}）` : ''}`;
  }
}

async function addFolderFlow() {
  const folder = await api.pickFolder('选择音乐文件夹', 'musicFolder');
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
    const unlockFailed = Number(p.unlockFailed || 0);
    if (empty) {
      toast(p.message || '没有在所选文件夹中找到音频文件', 'warn', 6000);
    } else {
      const base = `扫描完成：新增 ${p.added} 首，更新 ${p.updated} 首，共 ${p.totalFound} 个音频文件`;
      if (unlockFailed > 0) toast(`${base}；${unlockFailed} 个加密文件无法解码：${p.message || ''}`, 'warn', 7000);
      else toast(base, 'ok', 3800);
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
  const unlockFailed = Number(p.unlockFailed || 0);
  const warnOnly = done && !empty && unlockFailed > 0;
  const err = p.phase === 'error' || p.phase === 'cancelled' || empty;
  const title = empty ? '没有找到音频文件' : err ? (p.phase === 'error' ? '扫描遇到问题' : '扫描已取消') : done ? (warnOnly ? `扫描完成（${unlockFailed} 个加密文件无法解码）` : '扫描完成') : '正在整理曲库…';
  const fileName = p.current ? String(p.current).split(/[\\/]/).pop() : '';
  const showMessage = !!p.message && (done || err);
  const showFile = !showMessage && !done && fileName;
  const state = empty || warnOnly ? 'warn' : err ? 'error' : '';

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
  setHudText(el.querySelector('.sh-left'), p.processed === 0 && !done ? `已发现 ${p.totalFound} 个文件` : `${p.processed} / ${p.totalFound} 个文件`);
  setHudText(el.querySelector('.sh-right'), `新增 ${p.added} · 更新 ${p.updated} · 跳过 ${p.skipped}${unlockFailed ? ` · 无法解码 ${unlockFailed}` : ''}`);
}

async function toggleOnlineLyricsFlow() {
  const pro = proUnlocked();
  const currentlyOn = pro && S.settings.online_lyrics_enabled === '1';
  if (!currentlyOn && !pro) {
    await ensurePro('在线歌词');
    return;
  }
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
  const folder = await api.pickFolder('选择音乐文件夹', 'musicFolder');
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
    // Tray menu can toggle compact (mini) mode; the window is already shown by the backend.
    await api.listen('tray:action', async (e) => {
      const action = e?.payload;
      if (action === 'compact-enter' && !S.compact.on) await enterCompact();
      else if (action === 'compact-exit' && S.compact.on) await exitCompact();
    });
    await api.listen('app:open-files', async (e) => {
      const paths = Array.isArray(e?.payload) ? e.payload : [];
      await openAndPlayFiles(paths);
    });
    // 桌面歌词窗口生命周期（由托盘、全局快捷键、悬浮工具条或主窗口按钮触发）
    await api.listen('dlyrics:opened', () => {
      syncDlyricsOpen(true).catch(() => {});
    });
    await api.listen('dlyrics:closed', () => {
      if (S.dlyrics.enabled) syncDlyricsOpen(false).catch(() => {});
      else renderDock();
    });
    await api.listen('dlyrics:hello', () => {
      pushDesktopLyrics(true);
    });
    await api.listen('tb_lyrics:hello', () => {
      pushDesktopLyrics(true);
    });
    // 托盘菜单 / 右键菜单能开关任务栏歌词：把开关状态同步回设置并刷新任务栏歌词数据。
    await api.listen('tb_lyrics:opened', () => {
      if (S.settings.taskbar_lyrics_enabled !== '1') {
        S.settings.taskbar_lyrics_enabled = '1';
        api.setSetting('taskbar_lyrics_enabled', '1').catch(() => {});
        if (S.route.view === 'settings') rerenderSettingsPane();
      }
      pushDesktopLyrics(true);
    });
    await api.listen('tb_lyrics:closed', () => {
      if (S.settings.taskbar_lyrics_enabled === '1') {
        S.settings.taskbar_lyrics_enabled = '0';
        api.setSetting('taskbar_lyrics_enabled', '0').catch(() => {});
        if (S.route.view === 'settings') rerenderSettingsPane();
      }
      pushDesktopLyrics(true);
    });
    await api.listen('tb_lyrics:navigate', async (e) => {
      if (e?.payload === 'settings') {
        S.settingsTab = 'dlyrics';
        await nav('settings');
      }
    });
    await api.listen('tb_lyrics:error', (e) => {
      toast(String(e?.payload || '任务栏歌词窗口创建失败'), 'err', 3200);
    });
    await api.listen('dlyrics:error', (e) => {
      S.dlyrics.enabled = false;
      S.settings.dlyrics_enabled = '0';
      renderDock();
      toast(String(e?.payload || '桌面歌词窗口创建失败'), 'err', 3200);
      if (S.route.view === 'settings') rerenderSettingsPane();
    });
    await api.listen('dlyrics:lock', async (e) => {
      const locked = !!e?.payload;
      S.settings.dlyrics_locked = locked ? '1' : '0';
      try {
        await api.setSetting('dlyrics_locked', locked ? '1' : '0');
      } catch {}
      if (S.route.view === 'settings') rerenderSettingsPane();
      toast('桌面歌词已锁定（鼠标穿透），可在设置 → 桌面歌词中解除', 'info', 2600);
    });
    await api.listen('shortcut:liked', async (e) => {
      const p = e?.payload || {};
      if (p.id != null) {
        if (p.liked) S.liked.add(p.id);
        else S.liked.delete(p.id);
        syncLikeButtons(p.id);
      }
      toast(p.liked ? '已添加到喜欢' : '已取消喜欢', 'ok', 1600);
    });
    await api.listen('scan:progress', (e) => {
      if (e?.payload) onScanProgress(e.payload);
    });
    await api.listen('library:changed', async () => {
      try {
        await refreshLibraryData();
        renderSidebar();
        const v = S.route.view;
        if (['albums', 'artists', 'songs', 'genres', 'playlists', 'doctor', 'unlock', 'settings', 'liked', 'recent', 'top', 'album', 'artist', 'playlist', 'pro'].includes(v)) {
          await render();
        }
      } catch (err) {
        console.warn('library:changed', err);
      }
    });
    // Drag files / folders into the window: unlock page accepts music, other pages accept playlist files.
    const toggleDropOverlay = (on) => {
      let el = document.getElementById('dropOverlay');
      if (on) {
        const unlockMode = S.route.view === 'unlock';
        const tagMode = S.route.view === 'tagedit';
        const title = unlockMode ? '松开以添加要解锁的音乐' : tagMode ? '松开以添加要编辑标签的音频' : '松开以导入歌单';
        const sub = unlockMode
          ? '支持音频文件与文件夹（NCM / KGM·KGMA / VPR / KGG / KWM / QMC·mflac 等）'
          : tagMode
            ? '支持 MP3 / FLAC / WAV / M4A / OGG / APE / AIFF 等普通音频文件与文件夹'
            : '支持 M3U8 / M3U / JSON / CSV（TXT 仅供阅读，不能导入）';
        if (!el) {
          el = document.createElement('div');
          el.id = 'dropOverlay';
          el.className = 'drop-overlay';
          document.body.appendChild(el);
        }
        el.innerHTML = `<div class="drop-card">${icon('import', 36)}<div class="drop-title">${title}</div><div class="drop-sub">${sub}</div></div>`;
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
      if (S.route.view === 'unlock') {
        await addUnlockPaths(paths);
        return;
      }
      if (S.route.view === 'tagedit') {
        await addTagPaths(paths);
        return;
      }
      const files = paths.filter((p) => /\.(m3u8?|json|csv|txt)$/i.test(p));
      if (!files.length) {
        toast('只支持拖入 M3U8 / M3U / JSON / CSV 歌单文件；想解锁音频请先打开「加密音乐解锁」页', 'info', 4200);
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

  // 快捷键录制期间独占键盘：在捕获阶段拦截，避免触发搜索、Esc 关面板等其他快捷键。
  document.addEventListener(
    'keydown',
    (e) => {
      if (S.shortcuts?.recording) onShortcutRecordKey(e);
    },
    true
  );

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
  window.addEventListener('resize', () => {
    closeCtxMenu();
    refreshWindowState();
  });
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
    if (S.songs.menu && !e.target.closest('.sort-wrap')) closeSortMenu();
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
    if (S.compact.on) {
      // 双击迷你播放条空白处返回完整界面（按钮区域除外）
      if (e.target.closest('.cmp-bar') && !e.target.closest('button')) exitCompact();
      return;
    }
    if (e.target.closest('.titlebar') && !e.target.closest('button, input, a, .tb-search')) {
      api
        .windowControl('toggle_maximize')
        .then(() => setTimeout(refreshWindowState, 120))
        .catch(() => {});
      return;
    }
    const row = rowOf(e.target);
    if (!row || fromRowControl(e.target)) return;
    const ctx = row.dataset.ctx;
    if (!ctx) return;
    playContext(ctx, Number(row.dataset.index || 0));
  });

  // 无边框窗口：精简模式拖动区与自定义标题栏的拖动（双击留给 dblclick 切换最大化）。
  document.addEventListener('mousedown', (e) => {
    if (e.button !== 0) return;
    if (S.compact.on) {
      const zone = e.target.closest('.cmp-drag');
      if (!zone || e.target.closest('button')) return;
      api.compactWindow('drag').catch(() => {});
      return;
    }
    if (e.target.closest('.titlebar') && !e.target.closest('button, input, a, .tb-search') && e.detail <= 1) {
      api.windowControl('drag').catch(() => {});
    }
  });

  document.addEventListener('change', (e) => {
    if (e.target.matches('select[data-dl-key]')) {
      const key = e.target.dataset.dlKey;
      if (key === 'dlyrics_font' || key === 'dlyrics_size') {
        saveDlyricsSetting(key, e.target.value).then(() => syncDlPreview());
      }
      return;
    }
    if (e.target.matches('input.dl-color-input[data-dl-key]')) {
      const key = e.target.dataset.dlKey;
      const v = String(e.target.value || '').toLowerCase();
      if (!['dlyrics_color_played', 'dlyrics_color_unplayed'].includes(key) || !/^#[0-9a-f]{6}$/.test(v)) return;
      const sw = e.target.closest('.dl-swatch');
      if (sw) sw.style.background = v;
      saveDlyricsSetting(key, v).then(() => syncDlPreview());
      return;
    }
    if (e.target.matches('input.dl-range[data-dl-key="dlyrics_opacity"]')) {
      const pct = Math.max(20, Math.min(100, Number(e.target.value) || 92));
      saveDlyricsSetting('dlyrics_opacity', (pct / 100).toFixed(2)).then(() => syncDlPreview());
      return;
    }
    if (e.target.matches('[data-unlock-check]')) {
      onUnlockCheckChange(e.target);
    }
  });

  document.addEventListener('input', (e) => {
    if (e.target.matches('.eq-range[data-eq-band]')) {
      onEqSliderInput(e.target);
      return;
    }
    if (e.target.matches('input.dl-range[data-dl-key="dlyrics_opacity"]')) {
      const pct = Math.max(20, Math.min(100, Number(e.target.value) || 92));
      S.settings.dlyrics_opacity = (pct / 100).toFixed(2);
      syncDlPreview();
      return;
    }
    if (e.target.matches('.vol-slider')) {
      const v = parseFloat(e.target.value);
      e.target.style.setProperty('--vol', `${v * 100}%`);
      if (v > 0) S.lastVolume = v;
      api.setVolume(v).catch(() => {});
      return;
    }
    if (e.target.id === 'unlockEkeyInput') {
      S.unlock.ekey = e.target.value;
      return;
    }
    if (e.target.id === 'songsFilterInput') {
      setSongsFilter(e.target.value);
      return;
    }
    if (e.target.id === 'albumsFilterInput') {
      setAlbumsFilter(e.target.value);
      return;
    }
    if (e.target.id === 'artistsFilterInput') {
      setArtistsFilter(e.target.value);
      return;
    }
    if (e.target.matches('.list-filter-input')) applyDomFilter(e.target);
    if (e.target.matches('[data-tag-field]')) {
      onTagFieldInput(e.target);
      return;
    }
    if (e.target.id === 'tagFilterInput') {
      S.tagedit.filter = e.target.value;
      renderTagTableBody();
      return;
    }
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
    if (S.shortcuts?.recording) {
      onShortcutRecordKey(e);
      return;
    }
    const t = e.target;
    if (t && t.matches && t.matches('.sc-cell[data-action]') && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault();
      handleAction(t.dataset.action, t, e);
      return;
    }
    const editing = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
    // Filter boxes: Esc clears (then blurs), Enter plays from the first match.
    if (t && e.key === 'Escape') {
      if (t.id === 'globalSearchInput') {
        e.preventDefault();
        if (t.value) t.value = '';
        else t.blur();
        return;
      }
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
      if (t.id === 'albumsFilterInput' || t.id === 'artistsFilterInput') {
        e.preventDefault();
        if (t.value) {
          t.value = '';
          if (t.id === 'albumsFilterInput') setAlbumsFilter('');
          else setArtistsFilter('');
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
      if (t.id === 'globalSearchInput') {
        e.preventDefault();
        globalSearch().catch(() => {});
        return;
      }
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
      if (S.compact.on) {
        if (S.compact.queue) toggleCompactQueue(false);
        else exitCompact();
        return;
      }
      if (visOpen) {
        closeVisPanel();
        return;
      }
      if (eqOpen) {
        closeEqPanel();
        return;
      }
      if (fxOpen) {
        closeFxPanel();
        return;
      }
      if (skinOpen) {
        closeSkinsPanel();
        return;
      }
      if (ctxMenuEl) {
        closeCtxMenu();
        return;
      }
      if (S.songs.menu) {
        closeSortMenu();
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
    if (mod && e.key.toLowerCase() === 'm') {
      e.preventDefault();
      if (S.compact.on) exitCompact();
      else enterCompact();
      return;
    }
    if (mod && e.key.toLowerCase() === 's' && S.route.view === 'tagedit') {
      e.preventDefault();
      saveTagEdits();
      return;
    }
    if (mod && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      focusGlobalSearch();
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
      if (!editing && !hasOpenModal()) {
        e.preventDefault();
        openAudioExportForRoute(true);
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
  const wrap = bar.closest('.pb-progress, .np-seek, .cmpq-progress');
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
        nav('album', { album: d.album });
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
        focusGlobalSearch();
        break;
      case 'nav-back':
        if (history.length > 1) history.back();
        break;
      case 'nav-forward':
        history.forward();
        break;
      case 'nav-refresh':
        location.reload();
        break;
      case 'win-min':
        api.windowControl('minimize').catch(() => {});
        break;
      case 'win-max':
        api
          .windowControl('toggle_maximize')
          .then(() => setTimeout(refreshWindowState, 120))
          .catch(() => {});
        break;
      case 'win-close':
        api.windowControl('close').catch(() => {});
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
      case 'albums-filter-clear': {
        setAlbumsFilter('');
        document.getElementById('albumsFilterInput')?.focus();
        break;
      }
      case 'artists-filter-clear': {
        setArtistsFilter('');
        document.getElementById('artistsFilterInput')?.focus();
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
          if (S.compact.on) renderCompact();
        } catch (err) {
          toast(err.message, 'err');
        }
        break;
      }
      case 'toggle-mute': {
        const v = (S.player.volume ?? 0.8) > 0 ? 0 : S.lastVolume || 0.8;
        await api.setVolume(v);
        await refreshPlayer();
        if (S.compact.on) renderCompact();
        break;
      }
      case 'toggle-pro':
        await toggleProFlow();
        break;
      case 'go-license':
        S.settingsTab = 'license';
        nav('settings');
        break;
      case 'license-copy-machine': {
        const code = S.license?.machineCode || '';
        if (!code) break;
        if (await copyTextToClipboard(code)) toast('已复制本机机器码', 'ok', 1800);
        else toast('复制失败，请手动选择机器码复制', 'err');
        break;
      }
      case 'license-activate': {
        const input = $('licKeyInput');
        const key = (input?.value || '').trim();
        if (!key) {
          toast('请先粘贴激活码', 'info', 1800);
          input?.focus();
          break;
        }
        try {
          const st = await api.licenseActivate(key);
          S.license = st;
          toast('激活成功，专业功能已解锁', 'ok', 2400);
          renderSidebar();
          if (S.route.view === 'settings') {
            rerenderSettingsPane();
          } else if (S.route.view === 'tagedit') {
            await render();
          }
        } catch (e) {
          toast(e?.message || String(e), 'err', 6500);
        }
        break;
      }
      case 'license-import': {
        // Native file picker: read a .lic license file produced by LicenseStudio and activate
        // its key. The backend ignores `#` comment lines, so the whole file text is sent.
        const picker = document.createElement('input');
        picker.type = 'file';
        picker.accept = '.lic,.amberlic,.txt,text/plain';
        picker.style.display = 'none';
        picker.addEventListener('change', async () => {
          const file = picker.files && picker.files[0];
          picker.remove();
          if (!file) return;
          if (file.size > 64 * 1024) {
            toast('文件过大，不像许可文件（应小于 64 KB）', 'err');
            return;
          }
          try {
            const text = await file.text();
            if (!text.trim()) {
              toast('许可文件是空的', 'err');
              return;
            }
            const st = await api.licenseActivate(text);
            S.license = st;
            toast('已从文件导入并激活，专业功能已解锁', 'ok', 2600);
            renderSidebar();
            if (S.route.view === 'settings') {
              rerenderSettingsPane();
            } else if (S.route.view === 'tagedit') {
              await render();
            }
          } catch (e) {
            toast(e?.message || String(e), 'err', 6500);
          }
        });
        document.body.appendChild(picker);
        picker.click();
        break;
      }
      case 'license-remove': {
        const ok = await confirmDialog({
          title: '移除本机激活？',
          desc: '移除后本机将回到免费版（试用期不会重置），重新输入同一个激活码可以再次激活。',
          okText: '移除激活',
          danger: true,
        });
        if (!ok) break;
        try {
          const st = await api.licenseRemove();
          S.license = st;
          toast('已移除本机激活码', 'ok', 2200);
          renderSidebar();
          if (S.route.view === 'settings') rerenderSettingsPane();
        } catch (e) {
          toast(e?.message || String(e), 'err', 5500);
        }
        break;
      }
      case 'toggle-reduce-motion':
        await toggleReduceMotionFlow();
        break;
      case 'toggle-close-to-tray': {
        const next = !(S.settings.close_to_tray !== '0');
        try {
          await api.setSetting('close_to_tray', next ? '1' : '0');
          S.settings.close_to_tray = next ? '1' : '0';
          toast(next ? '关闭窗口时将最小化到系统托盘，右键托盘图标可退出' : '关闭窗口时将直接退出应用', 'ok');
          if (S.route.view === 'settings') render();
        } catch (e) {
          toast(e.message, 'err');
        }
        break;
      }
      case 'toggle-online':
        await toggleOnlineLyricsFlow();
        break;
      case 'toggle-artist-images': {
        const pro = proUnlocked();
        const currentlyOn = pro && S.settings.online_artist_images !== '0';
        if (!currentlyOn && !pro) {
          await ensurePro('在线搜索专辑 / 艺人图片');
          break;
        }
        const next = !currentlyOn;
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
      case 'reveal-unlock-cache': {
        try {
          if (S.unlockCache?.dir) await api.revealPath(S.unlockCache.dir);
        } catch (err) {
          toast(err?.message || String(err), 'err');
        }
        break;
      }
      case 'clear-unlock-cache': {
        const ok = await confirmDialog({ title: '清空解码缓存？', desc: '会删除应用数据目录里已解码的明文音频副本，不会删除任何源文件、歌单或曲库记录，也不会删除已经导出的文件。下次播放或扫描加密音频时会自动重新解码。', okText: '清空缓存' });
        if (!ok) break;
        try {
          const info = await api.clearUnlockCache();
          S.unlockCache = info;
          S.unlockStatus = await api.unlockStatus().catch(() => S.unlockStatus);
          if (S.unlockStatus?.cache) S.unlockCache = S.unlockStatus.cache;
          toast('已清空解码缓存，加密音频播放时会自动重新解码', 'ok');
          if (S.route.view === 'unlock') {
            await refreshUnlockAfterOp();
          } else {
            S.unlock.files = S.unlock.files.map((f) => (f.isEncrypted ? { ...f, cached: false, cachedExt: null } : f));
            if (S.route.view === 'settings') await render();
          }
        } catch (err) {
          toast(err?.message || String(err), 'err');
        }
        break;
      }
      case 'unlock-pick-kugou-db': {
        const file = await api.pickKugouDbFile();
        if (!file) break;
        try {
          const st = await api.setKugouDb(file);
          S.unlockStatus = st;
          if (st && st.cache) S.unlockCache = st.cache;
          S.settings.kugou_db_path = file;
          toast('已指定酷狗数据库，KGG 现在可以直接解码', 'ok');
          if (S.route.view === 'unlock' || S.route.view === 'settings') await renderKeepScroll();
        } catch (err) {
          toast(err?.message || String(err), 'err', 6000);
        }
        break;
      }
      case 'unlock-clear-kugou-db': {
        try {
          const st = await api.setKugouDb('');
          S.unlockStatus = st;
          if (st && st.cache) S.unlockCache = st.cache;
          S.settings.kugou_db_path = '';
          toast('已清除指定的酷狗数据库', 'ok');
          if (S.route.view === 'unlock' || S.route.view === 'settings') await renderKeepScroll();
        } catch (err) {
          toast(err?.message || String(err), 'err');
        }
        break;
      }
      case 'unlock-pick-files': {
        const files = await api.pickAudioFiles();
        if (files.length) await addUnlockPaths(files);
        break;
      }
      case 'unlock-pick-folder': {
        const folder = await api.pickFolder('选择要解锁的音乐文件夹', 'unlockFolder');
        if (folder) await addUnlockPaths([folder]);
        break;
      }
      case 'unlock-clear-list': {
        if (S.unlock.busy) break;
        S.unlock.files = [];
        S.unlock.selected = new Set();
        S.unlock.results = {};
        S.unlock.imports = {};
        S.unlock.importedIds = [];
        S.unlock.filter = 'encrypted';
        await renderKeepScroll();
        break;
      }
      case 'unlock-filter': {
        S.unlock.filter = d.filter === 'all' ? 'all' : 'encrypted';
        await renderKeepScroll();
        break;
      }
      case 'unlock-pick-dest': {
        const folder = await api.pickFolder('选择导出目录', 'unlockExportDir');
        if (folder) {
          S.unlock.destDir = folder;
          try {
            await api.setSetting('unlock_dest_dir', folder);
            S.settings.unlock_dest_dir = folder;
          } catch (e) {
            toast(e.message, 'err');
          }
          await renderKeepScroll();
        }
        break;
      }
      case 'unlock-clear-dest': {
        S.unlock.destDir = '';
        try {
          await api.setSetting('unlock_dest_dir', '');
          S.settings.unlock_dest_dir = '';
        } catch (e) {
          toast(e.message, 'err');
        }
        await renderKeepScroll();
        break;
      }
      case 'unlock-reveal-dest': {
        if (S.unlock.destDir) await api.revealPath(S.unlock.destDir);
        break;
      }
      case 'unlock-format': {
        const fmt = ['mp3', 'flac', 'wav'].includes(d.format) ? d.format : 'original';
        if (S.unlock.format === fmt) break;
        S.unlock.format = fmt;
        try {
          await api.setSetting('unlock_format', fmt);
          S.settings.unlock_format = fmt;
        } catch (e) {
          toast(e.message, 'err');
        }
        const seg = document.querySelector('#view .ul-seg');
        if (!seg) {
          await renderKeepScroll();
          break;
        }
        // Toggle the active button in place: a full view re-render makes the whole page flash.
        for (const b of seg.querySelectorAll('.ul-seg-btn')) {
          b.classList.toggle('active', b.dataset.format === fmt);
        }
        break;
      }
      case 'unlock-export-selected': {
        const files = unlockSelectedFiles();
        if (!files.length) break;
        await runUnlockExport(files.map((f) => f.path));
        break;
      }
      case 'unlock-export-one': {
        if (d.path) await runUnlockExport([d.path]);
        break;
      }
      case 'unlock-import-selected': {
        const files = unlockSelectedFiles();
        if (!files.length) break;
        await runUnlockImport(files.map((f) => f.path));
        break;
      }
      case 'unlock-import-one': {
        if (d.path) await runUnlockImport([d.path]);
        break;
      }
      case 'unlock-reveal-output': {
        if (d.path) await api.revealPath(d.path);
        break;
      }
      case 'unlock-play-imported': {
        const ids = S.unlock.importedIds || [];
        if (!ids.length) break;
        await api.playTracks(ids, 0);
        await refreshPlayer();
        nav('listen');
        break;
      }
      case 'register-assoc': {
        try {
          S.assoc = await api.registerFileAssociations();
          toast('已加入系统“打开方式”，右键音频文件即可看到 琥珀 Amber', 'ok');
          if (S.route.view === 'settings') render();
        } catch (err) {
          toast(err?.message || String(err), 'err');
        }
        break;
      }
      case 'unregister-assoc': {
        const ok = await confirmDialog({ title: '移除“打开方式”注册？', desc: '会删除当前用户注册表里琥珀的打开方式项，不影响音乐文件和现有默认播放器；下次启动琥珀时会重新注册。', okText: '移除注册' });
        if (!ok) break;
        try {
          S.assoc = await api.unregisterFileAssociations();
          toast('已移除打开方式注册', 'ok');
          if (S.route.view === 'settings') render();
        } catch (err) {
          toast(err?.message || String(err), 'err');
        }
        break;
      }
      case 'open-default-apps': {
        try {
          await api.openDefaultApps();
        } catch (err) {
          toast(err?.message || String(err), 'err');
        }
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
        if (S.compact.on) {
          await refreshPlayer();
          if (S.compact.queue) {
            try {
              S.queue = await api.playerQueue();
            } catch {}
          }
          renderCompact();
          requestAnimationFrame(() => document.querySelector('.cmpq-row.current')?.scrollIntoView({ block: 'nearest' }));
        } else {
          closeQueuePanel();
          await refreshPlayer();
        }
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
      case 'add-pl-ctx': {
        const ids = S.contexts[d.ctx] || [];
        if (ids.length) openAddToPlaylist(ids);
        break;
      }
      case 'open-queue':
        if (queueOpen) closeQueuePanel();
        else await openQueuePanel();
        break;
      case 'close-queue':
        closeQueuePanel();
        break;
      case 'open-effects':
        if (fxOpen) closeFxPanel();
        else await openFxPanel();
        break;
      case 'close-fx':
        closeFxPanel();
        break;
      case 'open-eq':
        if (eqOpen) closeEqPanel();
        else await openEqPanel();
        break;
      case 'close-eq':
        closeEqPanel();
        break;
      case 'open-vis':
        if (visOpen) closeVisPanel();
        else openVisPanel();
        break;
      case 'close-vis':
        closeVisPanel();
        break;
      case 'output-mode':
        await applyOutputPrefs({ exclusive: d.mode === 'exclusive' });
        break;
      case 'toggle-rate-follow':
        await applyOutputPrefs({ followRate: !S.outputPrefs.followRate });
        break;
      case 'toggle-eq':
        S.eq.enabled = !S.eq.enabled;
        await pushEqNow();
        if (eqOpen) renderEqPanel();
        refreshEqIndicators();
        break;
      case 'eq-preset':
        applyEqPreset(d.preset || 'flat');
        break;
      case 'eq-reset':
        S.eq.gains = Array(EQ_BAND_COUNT).fill(0);
        S.eq.preset = 'flat';
        await pushEqNow();
        if (eqOpen) renderEqPanel();
        refreshEqIndicators();
        break;
      case 'eq-save-preset':
        await saveEqCustomPreset();
        break;
      case 'eq-del-preset':
        await deleteEqCustomPreset(d.preset || '');
        break;
      case 'open-skins':
        toggleSkinsPanel();
        break;
      case 'close-skins':
        closeSkinsPanel();
        break;
      case 'set-skin':
        await applySkin(d.skin);
        break;
      case 'settings-tab': {
        const tab = d.tab;
        if (!SETTINGS_TABS.some((t) => t[0] === tab) || S.settingsTab === tab) break;
        stopShortcutRecording();
        S.settingsTab = tab;
        document.querySelectorAll('.settings-tab').forEach((b) => {
          const on = b.dataset.tab === tab;
          b.classList.toggle('active', on);
          b.setAttribute('aria-selected', String(on));
        });
        const pane = $('settingsPane');
        if (pane) {
          pane.innerHTML = settingsPaneHTML();
          if (tab === 'dlyrics') syncDlPreview();
          if (tab === 'shortcuts' && shortcutsEnabled() && !Object.keys(S.shortcuts.status || {}).length) {
            syncGlobalShortcuts().then(() => {
              if (S.route.view === 'settings' && S.settingsTab === 'shortcuts') rerenderSettingsPane();
            });
          }
          $('view')?.scrollTo({ top: 0 });
        } else {
          await render();
        }
        break;
      }
      case 'toggle-dlyrics':
        await toggleDesktopLyrics();
        if (S.route.view === 'settings') rerenderSettingsPane();
        break;
      case 'toggle-taskbar-lyrics':
        await setTaskbarLyrics(S.settings.taskbar_lyrics_enabled !== '1');
        break;
      case 'dl-lock': {
        if (!S.dlyrics.enabled) {
          toast('请先开启桌面歌词，再设置鼠标穿透锁定', 'info', 2200);
          break;
        }
        await saveDlyricsSetting('dlyrics_locked', dlyricsConfig().locked ? '0' : '1');
        rerenderSettingsPane();
        break;
      }
      case 'dl-radio': {
        const key = d.key || '';
        const value = d.value || '';
        if (!['dlyrics_lines', 'dlyrics_align'].includes(key)) break;
        if (key === 'dlyrics_align' && !['left', 'center', 'right'].includes(value)) break;
        await saveDlyricsSetting(key, value);
        rerenderSettingsPane();
        break;
      }
      case 'dl-check': {
        const key = d.key || '';
        if (!['dlyrics_border', 'dlyrics_bold'].includes(key)) break;
        const cur = key === 'dlyrics_border' ? dlyricsConfig().border : dlyricsConfig().bold;
        await saveDlyricsSetting(key, cur ? '0' : '1');
        rerenderSettingsPane();
        break;
      }
      case 'dl-reset':
        await resetDlyricsSettings();
        break;
      case 'dl-reset-pos':
        await resetDlyricsPosition();
        break;
      case 'toggle-shortcuts-global': {
        const next = !shortcutsEnabled();
        try {
          await api.setSetting('shortcuts_enabled', next ? '1' : '0');
          S.settings.shortcuts_enabled = next ? '1' : '0';
          await syncGlobalShortcuts();
          rerenderSettingsPane();
          toast(next ? '已启用全局快捷键' : '已关闭全局快捷键', 'ok', 2000);
        } catch (err) {
          toast(err?.message || String(err), 'err');
        }
        break;
      }
      case 'sc-record':
        startShortcutRecording(d.actionKey);
        break;
      case 'sc-reset':
        await resetShortcuts();
        break;
      case 'set-effect': {
        const id = d.effect || 'off';
        if (fxActive() === id) break;
        const applied = await api.setEffect(id);
        S.player = { ...S.player, effect: applied || id };
        renderPlaybar();
        if (S.route.view === 'listen') render();
        if (fxOpen) renderFxPanel();
        break;
      }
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
      case 'export-all-playlists':
        await openExportAllModal();
        break;
      case 'export-audio-pl':
        await openAudioExportWizard({ playlistId: Number(d.id), name: d.name });
        break;
      case 'export-audio-route':
        await openAudioExportForRoute(false);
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
      case 'toggle-sort-menu':
        toggleSortMenu(el);
        break;
      case 'pick-sort': {
        const id = d.sort;
        const opt = SONG_SORTS.find((x) => x[0] === id);
        if (!opt) break;
        if (S.songs.sort === id) {
          S.songs.desc = !S.songs.desc;
        } else {
          S.songs.sort = id;
          S.songs.desc = !!opt[2];
        }
        S.songs.menu = false;
        S.songs.limit = 300;
        await render();
        break;
      }
      case 'show-more-songs':
        S.songs.limit += 300;
        render();
        break;
      case 'show-more-pl': {
        const pid = Number(d.id);
        const key = `playlist:${pid}`;
        const cached = S.plTracks.id === pid ? S.plTracks.tracks : null;
        const cur = S.plLimit.id === pid ? S.plLimit.limit : 300;
        const tbody = document.querySelector('#view .track-table tbody');
        if (!cached || !tbody || cur >= cached.length) {
          S.plLimit = { id: pid, limit: cur + 300 };
          render();
          break;
        }
        const next = Math.min(cached.length, cur + 300);
        tbody.insertAdjacentHTML(
          'beforeend',
          trackRowsHTML(cached.slice(cur, next), { ctx: key, showAlbum: true, startIndex: cur, playlistId: pid, reorderable: true, totalCount: cached.length })
        );
        S.plLimit = { id: pid, limit: next };
        const remaining = cached.length - next;
        const moreBtn = document.querySelector('#view .load-more [data-action="show-more-pl"]');
        if (!remaining) moreBtn?.closest('.load-more')?.remove();
        else if (moreBtn) moreBtn.textContent = `加载更多（还有 ${remaining} 首）`;
        markPlayingRows(S.player.current?.id);
        break;
      }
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
      case 'doctor-open':
        S.doctorKind = d.kind || null;
        render();
        break;
      case 'doctor-close-issues':
        S.doctorKind = null;
        render();
        break;
      case 'doctor-preview':
        await openDoctorPreview();
        break;
      case 'doctor-preview-kind':
        if (DOCTOR_FIX_KINDS.includes(d.kind)) await openDoctorPreview({ kinds: [d.kind] });
        break;
      case 'doctor-rollback':
        await doctorRollbackFlow(Number(d.id));
        break;
      case 'doctor-play': {
        const id = Number(d.id);
        if (!id) break;
        try {
          await api.playTracks([id], 0);
          refreshPlayer();
          toast('开始播放', 'ok', 1400);
        } catch (e) {
          toast(`无法播放：${e.message || e}`, 'err', 3200);
        }
        break;
      }
      case 'open-welcome':
        showWelcome();
        break;
      case 'welcome-pick':
        await onWelcomePick();
        break;
      case 'welcome-skip':
        await onWelcomeSkip();
        break;
      case 'compact-enter':
        await enterCompact();
        break;
      case 'compact-exit':
        await exitCompact();
        break;
      case 'compact-queue-open':
        await toggleCompactQueue(true);
        break;
      case 'compact-queue-close':
        await toggleCompactQueue(false);
        break;
      case 'tag-add-files':
        await pickTagFiles();
        break;
      case 'tag-add-folder':
        await pickTagFolder();
        break;
      case 'tag-save':
        await saveTagEdits();
        break;
      case 'tag-revert':
        revertTagEdits();
        break;
      case 'tag-remove-selected':
        removeSelectedTagFiles();
        break;
      case 'tag-clear':
        await clearTagFiles();
        break;
      case 'tag-select-row':
        selectTagRow(d.path, e);
        break;
      case 'tag-toggle-check':
        toggleTagCheck(d.path);
        break;
      case 'tag-check-all':
        toggleAllTagRows();
        break;
      case 'tag-cover-pick':
        await pickTagCover();
        break;
      case 'tag-cover-remove':
        removeTagCover();
        break;
      default:
        console.warn('unknown action', action);
    }
  } catch (err) {
    console.error('action failed', action, err);
    toast(err?.message || String(err), 'err');
  }
}

// ---------------------------------------------------------------------------- compact (mini) mode

const COMPACT_NEXT_MODE = { order: 'repeat_all', repeat_all: 'repeat_one', repeat_one: 'shuffle', shuffle: 'order' };

function compactNextMode(mode) {
  return COMPACT_NEXT_MODE[mode] || 'repeat_all';
}

async function enterCompact() {
  if (S.compact.on) return;
  closeQueuePanel();
  closeFxPanel();
  if (hasOpenModal()) closeTopModal();
  closeCtxMenu();
  S.modeMenuOpen = false;
  try {
    await api.compactWindow('enter');
  } catch (e) {
    toast(e?.message || String(e), 'err');
    return;
  }
  S.compact.on = true;
  S.compact.queue = false;
  document.body.classList.add('compact-mode');
  if (S.player.current) ensureLyrics(S.player.current);
  renderCompact(false);
  updateCompactTick();
}

async function exitCompact() {
  if (!S.compact.on) return;
  S.compact.on = false;
  S.compact.queue = false;
  document.body.classList.remove('compact-mode');
  const root = $('compactRoot');
  if (root) {
    root.hidden = true;
    root.innerHTML = '';
    root.classList.remove('queue-open');
  }
  try {
    await api.compactWindow('exit');
  } catch (e) {
    toast(e?.message || String(e), 'err');
  }
  renderPlaybar();
}

async function toggleCompactQueue(open) {
  if (!S.compact.on) return;
  const want = open ?? !S.compact.queue;
  if (want === S.compact.queue) return;
  try {
    await api.compactWindow(want ? 'queue' : 'bar');
  } catch (e) {
    toast(e?.message || String(e), 'err');
    return;
  }
  S.compact.queue = want;
  if (want) {
    try {
      S.queue = await api.playerQueue();
    } catch {
      S.queue = { items: [], index: 0, order: [], shuffle: false };
    }
    renderCompact(false);
    requestAnimationFrame(() => document.querySelector('.cmpq-row.current')?.scrollIntoView({ block: 'center' }));
  } else {
    renderCompact(false);
  }
}

function compactBarHTML() {
  const p = S.player;
  const t = p.current;
  if (!t) {
    return `<div class="cmp-bar cmp-drag">
      <div class="cmp-cover">${coverHTML(null, '琥', 'cmp-cover-art')}</div>
      <div class="cmp-main">
        <div class="cmp-title">还没有播放</div>
        <div class="cmp-sub" id="cmpLyric">从曲库挑一首歌开始</div>
      </div>
      <div class="cmp-actions">
        <button class="cmp-btn cmp-expand" data-action="compact-exit" title="退出精简模式 (Ctrl+M)">${icon('expand', 17)}</button>
      </div>
      <div class="cmp-progress"><div class="cmp-fill" id="cmpFill"></div></div>
    </div>`;
  }
  const liked = S.liked.has(t.id);
  return `<div class="cmp-bar cmp-drag">
    <div class="cmp-cover">${coverHTML(t.coverKey, t.album || t.title, 'cmp-cover-art')}</div>
    <div class="cmp-main">
      <div class="cmp-title" title="${esc(t.title)} - ${esc(t.artist)}">${esc(t.title)}<span class="cmp-dash"> - </span>${esc(t.artist)}</div>
      <div class="cmp-sub" id="cmpLyric"></div>
    </div>
    <div class="cmp-actions">
      <button class="cmp-btn ${liked ? 'liked' : ''}" data-action="like-current" title="${liked ? '取消喜欢' : '喜欢'}">${icon(liked ? 'heartFilled' : 'heart', 18)}</button>
      <button class="cmp-btn" data-action="compact-queue-open" title="播放队列">${icon('queue', 18)}</button>
      <button class="cmp-btn cmp-expand" data-action="compact-exit" title="退出精简模式 (Ctrl+M)">${icon('expand', 17)}</button>
    </div>
    <div class="cmp-progress"><div class="cmp-fill" id="cmpFill"></div></div>
  </div>`;
}

function compactQueueHTML() {
  const q = S.queue || { items: [], index: 0 };
  const p = S.player;
  const t = p.current;
  const liked = t ? S.liked.has(t.id) : false;
  const playing = p.status === 'playing';
  const mode = currentPlayMode(p);
  const modeInfo = PLAY_MODES.find((m) => m.id === mode) || PLAY_MODES[0];
  const vol = p.volume ?? 0.8;
  const rows = (q.items || [])
    .map((it, i) => {
      const isCur = i === q.index;
      const lk = S.liked.has(it.id);
      return `<div class="cmpq-row ${isCur ? 'current' : ''}" data-action="play-index" data-index="${i}" data-ctx="queue" data-track-id="${it.id}">
        <span class="cmpq-idx">${i + 1}</span>
        <button class="cmpq-heart ${lk ? 'liked' : ''}" data-action="like" data-id="${it.id}" title="${lk ? '取消喜欢' : '喜欢'}">${icon(lk ? 'heartFilled' : 'heart', 14)}</button>
        <div class="cmpq-name" title="${esc(it.title)} - ${esc(it.artist)}">${esc(it.title)} - ${esc(it.artist)}</div>
        <span class="cmpq-dur">${fmtTime(it.durationMs)}</span>
      </div>`;
    })
    .join('');
  return `<div class="cmpq">
    <div class="cmpq-head cmp-drag">
      <button class="cmpq-icon" data-action="compact-queue-close" title="收起队列">${icon('chevronDown', 18)}</button>
      <div class="cmpq-title">${icon('queue', 16)}<span>播放队列</span></div>
      <button class="cmpq-link" data-action="compact-exit" title="回到完整界面">全屏 ${icon('chevronRight', 13)}</button>
    </div>
    <div class="cmpq-list" id="cmpqList">${rows || '<div class="cmpq-empty">队列是空的<br/>在曲库里挑一首歌开始播放</div>'}</div>
    <div class="cmpq-foot">
      <div class="cmpq-progress">
        <span class="time cur">${fmtTime(p.positionMs)}</span>
        ${seekbarHTML('cmpq')}
        <span class="time dur">${fmtTime(p.durationMs)}</span>
      </div>
      <div class="cmpq-ctrls">
        <button class="cmpq-icon" data-action="set-mode" data-mode="${compactNextMode(mode)}" title="播放模式：${modeInfo.label}（点击切换）">${icon(modeInfo.icon, 17)}${mode === 'repeat_one' ? '<span class="rep-one">1</span>' : ''}</button>
        <button class="cmpq-icon" data-action="toggle-mute" title="${vol === 0 ? '取消静音' : '静音'}">${icon(vol === 0 ? 'mute' : 'volume', 17)}</button>
        <button class="cmpq-icon" data-action="prev" title="上一首">${icon('prev', 20)}</button>
        <button class="cmpq-play" data-action="toggle" title="播放 / 暂停 (空格)">${icon(playing ? 'pause' : 'play', 21)}</button>
        <button class="cmpq-icon" data-action="next" title="下一首">${icon('next', 20)}</button>
        <button class="cmpq-icon ${liked ? 'liked' : ''}" data-action="like-current" title="${liked ? '取消喜欢' : '喜欢'}">${icon(liked ? 'heartFilled' : 'heart', 17)}</button>
        <button class="cmpq-icon" data-action="compact-queue-close" title="收起队列">${icon('queue', 17)}</button>
      </div>
    </div>
  </div>`;
}

function compactCurrentLyric() {
  const t = S.player.current;
  if (!t) return '从曲库挑一首歌开始';
  const doc = S.lyricsCache.get(t.id);
  if (!doc) return S.lyricsLoading.has(t.id) ? '歌词加载中…' : '';
  const lines = doc.lines || [];
  if (!lines.length) return '暂无歌词';
  const synced = doc.kind === 'synced' && lines.some((l) => l.timeMs > 0);
  if (synced) {
    const pos = (S.player.positionMs || 0) + 100;
    let cur = '';
    for (const l of lines) {
      if (l.timeMs > 0 && l.timeMs <= pos) {
        if (l.text) cur = l.text;
      }
    }
    return cur || (lines.find((l) => l.timeMs > 0)?.text ?? lines[0].text ?? '');
  }
  return lines[0].text || (doc.message || '暂无歌词');
}

function updateCompactTick() {
  if (!S.compact.on) return;
  const p = S.player;
  const pos = p.positionMs || 0;
  const dur = p.durationMs || 0;
  const pct = dur > 0 ? Math.max(0, Math.min(100, (pos / dur) * 100)) : 0;
  const fill = $('cmpFill');
  if (fill) fill.style.width = `${pct}%`;
  const ly = $('cmpLyric');
  if (ly) {
    const txt = compactCurrentLyric();
    if (ly.textContent !== txt) ly.textContent = txt;
  }
}

function renderCompact(preserveScroll = true) {
  const root = $('compactRoot');
  if (!root) return;
  if (!S.compact.on) {
    root.hidden = true;
    root.innerHTML = '';
    return;
  }
  const oldList = root.querySelector('#cmpqList');
  const keepTop = preserveScroll && oldList ? oldList.scrollTop : null;
  root.hidden = false;
  root.classList.toggle('queue-open', !!S.compact.queue);
  root.innerHTML = S.compact.queue ? compactQueueHTML() : compactBarHTML();
  hydrateCovers(root);
  const newList = root.querySelector('#cmpqList');
  if (newList && keepTop != null) newList.scrollTop = keepTop;
  updateCompactTick();
}

// ---------------------------------------------------------------------------- tag editor (MusicTag)

const TAG_TOP_FIELDS = [
  { key: 'title', label: '标题', ph: '歌曲标题' },
  { key: 'artist', label: '艺术家', ph: '歌手' },
  { key: 'album', label: '专辑', ph: '专辑名' },
];
const TAG_NUM_FIELDS = [
  { key: 'year', label: '年份', ph: '2024' },
  { key: 'track_no', label: '音轨号', ph: '1' },
  { key: 'disc_no', label: '碟号', ph: '1' },
];
const TAG_MID_FIELDS = [
  { key: 'genre', label: '风格', ph: 'Pop / Rock / 民谣…' },
  { key: 'album_artist', label: '专辑艺术家', ph: '专辑艺人' },
  { key: 'composer', label: '作曲家', ph: '作曲' },
  { key: 'lyricist', label: '作词家', ph: '作词' },
  { key: 'comment', label: '注释', ph: '备注信息' },
];
const TAG_ALL_KEYS = [...TAG_TOP_FIELDS, ...TAG_NUM_FIELDS, ...TAG_MID_FIELDS].map((d) => d.key).concat('lyrics');
const TAG_TABLE_COLS = [
  { key: 'title', label: '标题' },
  { key: 'artist', label: '艺术家' },
  { key: 'album', label: '专辑' },
  { key: 'album_artist', label: '专辑艺术家' },
  { key: 'year', label: '年份' },
  { key: 'track_no', label: '音轨号' },
  { key: 'disc_no', label: '碟号' },
];

function tagSelectedFiles() {
  const td = S.tagedit;
  return td.files.filter((f) => td.selected.has(f.path));
}

function tagActiveFile() {
  const td = S.tagedit;
  if (td.selected.size !== 1) return null;
  return td.map.get([...td.selected][0]) || null;
}

function tagDirty(f) {
  if (!f) return false;
  if (f.coverEdit && (f.coverEdit.action === 'set' || f.coverEdit.action === 'remove')) return true;
  for (const k of TAG_ALL_KEYS) {
    if ((f.cur[k] ?? '') !== (f.orig[k] ?? '')) return true;
  }
  return false;
}

function tagFieldCommon(field) {
  const sel = tagSelectedFiles();
  if (!sel.length) return { value: '', mixed: false, empty: true };
  const first = sel[0].cur[field] ?? '';
  const mixed = sel.some((f) => (f.cur[field] ?? '') !== first);
  return { value: mixed ? '' : first, mixed, empty: !mixed && !first };
}

function tagFieldsHTML() {
  const td = S.tagedit;
  const sel = tagSelectedFiles();
  const disabled = sel.length && !td.saving ? '' : 'disabled';
  const inputRow = (def) => {
    const c = tagFieldCommon(def.key);
    return `<label class="tf-row"><span class="tf-label">${def.label}</span><input class="input tf-input ${c.mixed ? 'mixed' : ''}" data-tag-field="${def.key}" value="${esc(c.mixed ? '' : c.value)}" placeholder="${esc(c.mixed ? '多个值，输入以统一' : def.ph)}" ${disabled} autocomplete="off" spellcheck="false" /></label>`;
  };
  const numRows = TAG_NUM_FIELDS.map((def) => {
    const c = tagFieldCommon(def.key);
    return `<label class="tf-num"><span class="tf-label">${def.label}</span><input class="input tf-input ${c.mixed ? 'mixed' : ''}" data-tag-field="${def.key}" value="${esc(c.mixed ? '' : c.value)}" placeholder="${esc(c.mixed ? '多个值' : def.ph)}" ${disabled} autocomplete="off" /></label>`;
  }).join('');
  const lyrics = tagFieldCommon('lyrics');
  return `
    ${TAG_TOP_FIELDS.map(inputRow).join('')}
    <div class="tf-nums">${numRows}</div>
    ${TAG_MID_FIELDS.map(inputRow).join('')}
    <label class="tf-row tf-lyrics-row"><span class="tf-label">歌词</span><textarea class="textarea tf-input tf-lyrics ${lyrics.mixed ? 'mixed' : ''}" data-tag-field="lyrics" placeholder="${esc(lyrics.mixed ? '多个值，输入以统一（支持 LRC 时间轴）' : '内嵌歌词，支持 LRC 时间轴；留空则清除')}" ${disabled} spellcheck="false">${esc(lyrics.mixed ? '' : lyrics.value)}</textarea></label>`;
}

function tagPreviewCover(file) {
  if (!file) return null;
  if (file.coverEdit?.action === 'set') return file.coverEdit.preview || null;
  if (file.coverEdit?.action === 'remove') return null;
  return file.coverUrl || null;
}

function tagCoverPreviewHTML() {
  const td = S.tagedit;
  const sel = tagSelectedFiles();
  if (!sel.length) return `<div class="tags-cover-ph">${icon('image', 30)}<span>未选择文件</span></div>`;
  const f = tagActiveFile() || sel[0];
  const hasPending = !!f.coverEdit;
  const url = tagPreviewCover(f);
  if (url) return `<img src="${esc(url)}" alt="封面预览" draggable="false" />`;
  if (!hasPending && td.selected.size === 1 && f.coverUrl === undefined) {
    return `<div class="tags-cover-ph">${icon('image', 30)}<span>读取封面…</span></div>`;
  }
  return `<div class="tags-cover-ph">${icon('image', 30)}<span>没有封面</span></div>`;
}

function tagCoverHintText() {
  const sel = tagSelectedFiles();
  if (!sel.length) return '选中文件后可更换封面';
  const pending = sel.filter((f) => f.coverEdit?.action === 'set' || f.coverEdit?.action === 'remove').length;
  if (pending) return `封面改动将应用到 ${pending} 个文件，保存后写入`;
  if (sel.length > 1) return `已选 ${sel.length} 首；更换封面会应用到全部所选文件`;
  return '封面改动在保存后写入文件';
}

async function refreshTagCoverPreview() {
  const td = S.tagedit;
  const box = $('tagCover');
  if (!box) return;
  const sel = tagSelectedFiles();
  const hint = $('tagCoverHint');
  if (hint) hint.textContent = tagCoverHintText();
  if (sel.length !== 1) {
    box.innerHTML = tagCoverPreviewHTML();
    return;
  }
  const f = sel[0];
  box.innerHTML = tagCoverPreviewHTML();
  if (f.coverEdit || f.coverUrl !== undefined) return;
  const path = f.path;
  try {
    const url = await api.tagCoverData(path);
    f.coverUrl = url || null;
  } catch {
    f.coverUrl = null;
  }
  if (S.tagedit === td && S.tagedit.selected.size === 1 && S.tagedit.map.get(path) === f) {
    const b = $('tagCover');
    if (b) b.innerHTML = tagCoverPreviewHTML();
  }
}

function tagCountText() {
  const td = S.tagedit;
  if (td.loading) return '正在读取标签…';
  if (!td.files.length) return '尚未添加文件';
  const dirty = td.files.filter(tagDirty).length;
  return `共 ${td.files.length} 首${td.selected.size ? ` · 已选 ${td.selected.size} 首` : ''}${dirty ? ` · 待保存 ${dirty} 首` : ''}`;
}

function tagVisibleFiles() {
  const td = S.tagedit;
  const q = td.filter.trim().toLowerCase();
  if (!q) return td.files;
  const tokens = q.split(/\s+/).filter(Boolean);
  return td.files.filter((f) => {
    const hay = `${f.filename} ${f.dir} ${f.cur.title || ''} ${f.cur.artist || ''} ${f.cur.album || ''} ${f.cur.album_artist || ''}`.toLowerCase();
    return tokens.every((t) => hay.includes(t));
  });
}

function tagRowStatusHTML(f) {
  if (f.saving) return `<span class="tt-st saving">保存中…</span>`;
  if (f.error) return `<span class="tt-st err" title="${esc(f.error)}">失败</span>`;
  if (tagDirty(f)) return `<span class="tt-st dirty">未保存</span>`;
  if (f.savedAt) return `<span class="tt-st ok">已保存</span>`;
  if (f.inLibrary === false) return `<span class="tt-st muted">未入库</span>`;
  return `<span class="tt-st muted">—</span>`;
}

function tagRowsHTML(list) {
  const td = S.tagedit;
  if (!list.length) {
    return `<tr class="tt-nofilter"><td colspan="12">没有符合筛选条件的文件</td></tr>`;
  }
  return list
    .map((f) => {
      const sel = td.selected.has(f.path);
      const active = td.active === f.path;
      const dirty = tagDirty(f);
      const cells = TAG_TABLE_COLS.map((c) => {
        const v = f.cur[c.key] ?? '';
        const changed = (f.cur[c.key] ?? '') !== (f.orig[c.key] ?? '');
        return `<td data-cell="${c.key}" class="${changed ? 'changed' : ''}" title="${esc(v)}">${esc(v)}</td>`;
      }).join('');
      return `<tr data-tag-path="${esc(f.path)}" class="${sel ? 'sel' : ''} ${active ? 'active' : ''} ${dirty ? 'dirty' : ''}" data-action="tag-select-row" data-path="${esc(f.path)}">
        <td class="tt-check"><span class="tt-checkbox ${sel ? 'on' : ''}" role="checkbox" aria-checked="${sel}" data-action="tag-toggle-check" data-path="${esc(f.path)}"></span></td>
        <td class="tt-file" title="${esc(f.path)}"><span class="tt-fname">${esc(f.filename)}</span><span class="tt-dir">${esc(f.dir)}</span></td>
        <td class="tt-fmt">${esc(f.tagFormat || '—')}<span class="tt-ext">${esc(f.format || '')}</span></td>
        ${cells}
        <td class="tt-dur">${fmtTime(f.durationMs)}</td>
        <td class="tt-status" data-cell="__status">${tagRowStatusHTML(f)}</td>
      </tr>`;
    })
    .join('');
}

function tagTableHTML() {
  const td = S.tagedit;
  if (!td.files.length) {
    return `<div class="tags-empty">
      <div class="tags-empty-ic">${icon('tagEdit', 36)}</div>
      <h3>${td.loading ? '正在读取标签…' : '把要编辑的音乐加进来'}</h3>
      <p>支持 MP3、FLAC、WAV、M4A、OGG、APE、AIFF 等普通音频。添加文件或文件夹（也可以直接拖进窗口），在左侧修改字段，保存后写回文件标签并同步曲库；加密音乐请先到「加密音乐解锁」导出为普通音频。</p>
      <div class="tags-empty-actions">
        <button class="btn primary" data-action="tag-add-folder" ${td.loading ? 'disabled' : ''}>${icon('folder', 16)} 添加文件夹</button>
        <button class="btn soft" data-action="tag-add-files" ${td.loading ? 'disabled' : ''}>${icon('plus', 16)} 添加文件</button>
      </div>
    </div>`;
  }
  return `<table class="tags-table">
    <thead><tr>
      <th class="tt-check"><span class="tt-checkbox" id="tagCheckAll" role="checkbox" aria-label="全选当前列表" data-action="tag-check-all"></span></th>
      <th class="tt-file">文件名</th>
      <th>标签格式</th>
      ${TAG_TABLE_COLS.map((c) => `<th data-col="${c.key}">${c.label}</th>`).join('')}
      <th>时长</th>
      <th>状态</th>
    </tr></thead>
    <tbody id="tagListBody">${tagRowsHTML(tagVisibleFiles())}</tbody>
  </table>`;
}

function viewTagEdit() {
  const td = S.tagedit;
  const sel = tagSelectedFiles();
  const dirty = td.files.filter(tagDirty).length;
  const busy = td.saving;
  return `<div class="tags-page">
    <div class="tags-toolbar">
      <div class="tags-tools">
        <button class="btn soft sm" data-action="tag-add-files" ${busy ? 'disabled' : ''}>${icon('plus', 15)} 添加文件</button>
        <button class="btn soft sm" data-action="tag-add-folder" ${busy ? 'disabled' : ''}>${icon('folder', 15)} 添加文件夹</button>
        <span class="tags-sep"></span>
        <button class="btn primary sm" data-action="tag-save" id="tagSaveBtn" ${dirty && !busy ? '' : 'disabled'}>${icon('check', 15)} <span id="tagSaveLabel">保存更改${dirty ? ` (${dirty})` : ''}</span></button>
        <button class="btn ghost sm" data-action="tag-revert" id="tagRevertBtn" ${dirty && !busy ? '' : 'disabled'}>撤销更改</button>
        <button class="btn ghost sm" data-action="tag-remove-selected" id="tagRemoveBtn" ${sel.length && !busy ? '' : 'disabled'}>移除所选</button>
        <button class="btn ghost sm" data-action="tag-clear" id="tagClearBtn" ${td.files.length && !busy ? '' : 'disabled'}>清空列表</button>
      </div>
      <div class="tags-tool-right">
        <span class="tags-count" id="tagCount">${esc(tagCountText())}</span>
        <input class="input tags-filter" id="tagFilterInput" placeholder="筛选：文件、标题、艺术家…" value="${esc(td.filter)}" ${td.files.length ? '' : 'disabled'} autocomplete="off" spellcheck="false" />
      </div>
    </div>
    <div class="tags-body">
      <aside class="tags-side">
        <div class="tags-side-scroll" id="tagFields">${tagFieldsHTML()}</div>
        <div class="tags-cover-box">
          <div class="tags-cover" id="tagCover">${tagCoverPreviewHTML()}</div>
          <div class="tags-cover-main">
            <div class="tags-cover-btns">
              <button class="btn soft sm" data-action="tag-cover-pick" ${sel.length && !busy ? '' : 'disabled'}>${icon('image', 15)} 更换封面…</button>
              <button class="btn ghost sm" data-action="tag-cover-remove" ${sel.length && !busy ? '' : 'disabled'}>移除封面</button>
            </div>
            <div class="tags-cover-hint" id="tagCoverHint">${esc(tagCoverHintText())}</div>
          </div>
        </div>
      </aside>
      <section class="tags-table-wrap" id="tagTableWrap">${tagTableHTML()}</section>
    </div>
  </div>`;
}

function renderTagTableBody() {
  const td = S.tagedit;
  const wrap = $('tagTableWrap');
  if (!wrap) return;
  if (!td.files.length) {
    wrap.innerHTML = tagTableHTML();
    return;
  }
  let body = $('tagListBody');
  if (!body) {
    wrap.innerHTML = tagTableHTML();
    body = $('tagListBody');
  }
  if (body) body.innerHTML = tagRowsHTML(tagVisibleFiles());
  updateTagCheckAllState();
}

function renderTagFieldsPanel() {
  const host = $('tagFields');
  if (!host) return;
  host.innerHTML = tagFieldsHTML();
  const hint = $('tagCoverHint');
  if (hint) hint.textContent = tagCoverHintText();
}

function updateTagCheckAllState() {
  const all = $('tagCheckAll');
  if (!all) return;
  const td = S.tagedit;
  const vis = tagVisibleFiles();
  const picked = vis.filter((f) => td.selected.has(f.path)).length;
  all.classList.toggle('on', vis.length > 0 && picked === vis.length);
  all.classList.toggle('partial', picked > 0 && picked < vis.length);
  all.setAttribute('aria-checked', picked === 0 ? 'false' : picked === vis.length ? 'true' : 'mixed');
}

function syncTagSelectionDom() {
  const td = S.tagedit;
  document.querySelectorAll('#tagListBody tr[data-tag-path]').forEach((tr) => {
    const p = tr.dataset.tagPath;
    const on = td.selected.has(p);
    tr.classList.toggle('sel', on);
    tr.classList.toggle('active', td.active === p);
    const cb = tr.querySelector('.tt-checkbox');
    if (cb) {
      cb.classList.toggle('on', on);
      cb.setAttribute('aria-checked', String(on));
    }
  });
  updateTagCheckAllState();
}

function syncTagRowsState() {
  const td = S.tagedit;
  document.querySelectorAll('#tagListBody tr[data-tag-path]').forEach((tr) => {
    const f = td.map.get(tr.dataset.tagPath);
    if (!f) return;
    tr.classList.toggle('dirty', tagDirty(f));
    const st = tr.querySelector('[data-cell="__status"]');
    if (st) st.innerHTML = tagRowStatusHTML(f);
  });
}

function syncTagToolbar() {
  const td = S.tagedit;
  const sel = tagSelectedFiles();
  const dirty = td.files.filter(tagDirty).length;
  const count = $('tagCount');
  if (count) count.textContent = tagCountText();
  const setDisabled = (id, disabled) => {
    const b = $(id);
    if (b) b.disabled = !!disabled;
  };
  setDisabled('tagSaveBtn', !dirty || td.saving);
  setDisabled('tagRevertBtn', !dirty || td.saving);
  setDisabled('tagRemoveBtn', !sel.length || td.saving);
  setDisabled('tagClearBtn', !td.files.length || td.saving);
  const lbl = $('tagSaveLabel');
  if (lbl) lbl.textContent = `保存更改${dirty ? ` (${dirty})` : ''}`;
  const filter = $('tagFilterInput');
  if (filter) filter.disabled = !td.files.length;
  const lock = !sel.length || td.saving;
  document.querySelectorAll('.tags-side [data-tag-field]').forEach((el) => {
    el.disabled = lock;
  });
  document.querySelectorAll('.tags-side [data-action="tag-cover-pick"], .tags-side [data-action="tag-cover-remove"]').forEach((b) => {
    b.disabled = lock;
  });
}

function selectTagRow(path, e) {
  const td = S.tagedit;
  if (!td.map.has(path)) return;
  const multi = e && (e.ctrlKey || e.metaKey || e.shiftKey);
  if (multi) {
    if (td.selected.has(path) && td.selected.size > 1) td.selected.delete(path);
    else td.selected.add(path);
    td.active = path;
  } else {
    td.selected = new Set([path]);
    td.active = path;
  }
  syncTagSelectionDom();
  renderTagFieldsPanel();
  syncTagToolbar();
  refreshTagCoverPreview();
}

function toggleTagCheck(path) {
  const td = S.tagedit;
  if (!td.map.has(path)) return;
  if (td.selected.has(path)) td.selected.delete(path);
  else td.selected.add(path);
  td.active = td.selected.has(path) ? path : td.selected.size ? [...td.selected][td.selected.size - 1] : '';
  syncTagSelectionDom();
  renderTagFieldsPanel();
  syncTagToolbar();
  refreshTagCoverPreview();
}

function toggleAllTagRows() {
  const td = S.tagedit;
  const vis = tagVisibleFiles();
  if (!vis.length) return;
  const allOn = vis.every((f) => td.selected.has(f.path));
  if (allOn) {
    for (const f of vis) td.selected.delete(f.path);
    if (td.active && !td.selected.has(td.active)) td.active = td.selected.size ? [...td.selected][td.selected.size - 1] : '';
  } else {
    for (const f of vis) td.selected.add(f.path);
    td.active = td.active && td.selected.has(td.active) ? td.active : vis[0].path;
  }
  syncTagSelectionDom();
  renderTagFieldsPanel();
  syncTagToolbar();
  refreshTagCoverPreview();
}

function onTagFieldInput(el) {
  const td = S.tagedit;
  const field = el.dataset.tagField;
  const value = el.value;
  el.classList.remove('mixed');
  const sel = tagSelectedFiles();
  if (!sel.length || td.saving) return;
  const paths = new Set(sel.map((f) => f.path));
  for (const f of sel) {
    f.cur[field] = value;
    f.savedAt = false;
    f.error = '';
  }
  document.querySelectorAll('#tagListBody tr[data-tag-path]').forEach((tr) => {
    if (!paths.has(tr.dataset.tagPath)) return;
    const f = td.map.get(tr.dataset.tagPath);
    if (!f) return;
    const cell = tr.querySelector(`[data-cell="${field}"]`);
    if (cell) {
      const changed = (f.cur[field] ?? '') !== (f.orig[field] ?? '');
      cell.textContent = value;
      cell.title = value;
      cell.classList.toggle('changed', changed);
    }
    tr.classList.toggle('dirty', tagDirty(f));
    const st = tr.querySelector('[data-cell="__status"]');
    if (st) st.innerHTML = tagRowStatusHTML(f);
  });
  syncTagToolbar();
}

async function pickTagFiles() {
  const files = await api.pickAudioFiles('选择要编辑标签的音频文件', 'tagFiles');
  if (files.length) await addTagPaths(files);
}

async function pickTagFolder() {
  const folder = await api.pickFolder('选择要编辑标签的音乐文件夹', 'tagFolder');
  if (folder) await addTagPaths([folder]);
}

async function addTagPaths(inputs) {
  const td = S.tagedit;
  if (!inputs || !inputs.length) return;
  if (td.loading || td.saving) {
    toast('正在处理，请稍候…', 'info', 1600);
    return;
  }
  let paths = [];
  try {
    paths = await api.tagCollectPaths(inputs);
  } catch (e) {
    toast(e?.message || String(e), 'err');
    return;
  }
  const fresh = paths.filter((p) => !td.map.has(p));
  if (!fresh.length) {
    toast(paths.length ? '这些音频已经在列表里了' : '没有找到可编辑标签的普通音频文件（加密音频请先解锁导出）', paths.length ? 'info' : 'warn', 3200);
    return;
  }
  const hadSelection = td.selected.size > 0;
  td.loading = true;
  if (S.route.view === 'tagedit') render();
  const CH = 40;
  const chunks = [];
  for (let i = 0; i < fresh.length; i += CH) chunks.push(fresh.slice(i, i + CH));
  const results = new Array(fresh.length);
  let cursor = 0;
  const worker = async () => {
    while (cursor < chunks.length) {
      const idx = cursor++;
      let part;
      try {
        part = await api.tagReadFiles(chunks[idx]);
      } catch (e) {
        part = chunks[idx].map((p) => ({ path: p, ok: false, error: e?.message || String(e) }));
      }
      const base = idx * CH;
      part.forEach((r, i) => {
        results[base + i] = r;
      });
    }
  };
  await Promise.all(Array.from({ length: Math.min(3, chunks.length) }, worker));
  let okCount = 0;
  const fails = [];
  for (const r of results) {
    if (!r) continue;
    if (r.ok && r.info) {
      const info = r.info;
      const file = {
        path: info.path,
        filename: info.filename,
        dir: info.dir,
        format: info.format,
        tagFormat: info.tagFormat,
        durationMs: info.durationMs,
        hasCover: info.hasCover,
        inLibrary: r.inLibrary !== false,
        orig: { ...info.fields },
        cur: { ...info.fields },
        coverEdit: null,
        coverUrl: undefined,
        error: '',
        savedAt: false,
        saving: false,
      };
      td.files.push(file);
      td.map.set(file.path, file);
      okCount++;
    } else {
      fails.push(`${String(r.path || '').split(/[\\/]/).pop()}：${r.error || '读取失败'}`);
    }
  }
  td.loading = false;
  if (okCount && !hadSelection) {
    const first = results.find((r) => r && r.ok && r.info);
    if (first?.info) {
      td.selected = new Set([first.info.path]);
      td.active = first.info.path;
    }
  }
  if (S.route.view === 'tagedit') render();
  if (okCount && !fails.length) toast(`已添加 ${okCount} 个文件`, 'ok', 2000);
  else if (okCount) toast(`已添加 ${okCount} 个文件，${fails.length} 个读取失败：${fails.slice(0, 2).join('；')}`, 'warn', 5200);
  else toast(`读取标签失败：${fails.slice(0, 2).join('；')}`, 'err', 5200);
}

function revertTagEdits() {
  const td = S.tagedit;
  if (td.saving) return;
  for (const f of td.files) {
    f.cur = { ...f.orig };
    f.coverEdit = null;
    f.error = '';
    f.savedAt = false;
  }
  if (S.route.view === 'tagedit') render();
  toast('已撤销未保存的修改', 'info', 1800);
}

function removeSelectedTagFiles() {
  const td = S.tagedit;
  if (td.saving || !td.selected.size) return;
  const removed = td.selected.size;
  td.files = td.files.filter((f) => !td.selected.has(f.path));
  for (const p of td.selected) td.map.delete(p);
  td.selected = new Set();
  td.active = '';
  if (S.route.view === 'tagedit') render();
  toast(`已从列表移除 ${removed} 个文件（不会删除磁盘文件）`, 'info', 2200);
}

async function clearTagFiles() {
  const td = S.tagedit;
  if (td.saving) return;
  if (td.files.some(tagDirty)) {
    const ok = await confirmDialog({
      title: '清空列表？',
      desc: '列表中有尚未保存的修改，清空后这些修改会丢失（磁盘上的文件不会被修改）。',
      okText: '清空',
      danger: true,
    });
    if (!ok) return;
  }
  td.files = [];
  td.map.clear();
  td.selected = new Set();
  td.active = '';
  td.filter = '';
  if (S.route.view === 'tagedit') render();
}

async function pickTagCover() {
  const td = S.tagedit;
  const sel = tagSelectedFiles();
  if (!sel.length || td.saving) return;
  const file = await api.pickCoverImage();
  if (!file) return;
  let url = '';
  try {
    url = await api.tagReadImage(file);
  } catch (e) {
    toast(e?.message || String(e), 'err');
    return;
  }
  for (const f of sel) {
    f.coverEdit = { action: 'set', file, preview: url };
    f.savedAt = false;
    f.error = '';
  }
  syncTagRowsState();
  refreshTagCoverPreview();
  syncTagToolbar();
}

function removeTagCover() {
  const td = S.tagedit;
  const sel = tagSelectedFiles();
  if (!sel.length || td.saving) return;
  for (const f of sel) {
    f.coverEdit = { action: 'remove' };
    f.savedAt = false;
    f.error = '';
  }
  syncTagRowsState();
  refreshTagCoverPreview();
  syncTagToolbar();
}

async function saveTagEdits() {
  const td = S.tagedit;
  if (td.saving) return;
  const dirty = td.files.filter(tagDirty);
  if (!dirty.length) {
    toast('没有需要保存的修改', 'info', 1800);
    return;
  }
  td.saving = true;
  for (const f of dirty) {
    f.saving = true;
    f.error = '';
  }
  syncTagToolbar();
  syncTagRowsState();
  try {
    const items = dirty.map((f) => ({
      path: f.path,
      fields: { ...f.cur },
      cover: f.coverEdit && (f.coverEdit.action === 'set' || f.coverEdit.action === 'remove') ? { action: f.coverEdit.action, file: f.coverEdit.file || null } : null,
    }));
    const results = await api.tagWriteFiles(items);
    const byPath = new Map((results || []).map((r) => [r.path, r]));
    let okCount = 0;
    const fails = [];
    for (const f of dirty) {
      const r = byPath.get(f.path);
      f.saving = false;
      if (r && r.ok) {
        okCount++;
        if (r.info) {
          f.orig = { ...r.info.fields };
          f.cur = { ...r.info.fields };
          f.tagFormat = r.info.tagFormat;
          f.hasCover = r.info.hasCover;
          f.format = r.info.format;
          f.durationMs = r.info.durationMs;
        } else {
          f.orig = { ...f.cur };
          f.cur = { ...f.orig };
        }
        f.coverEdit = null;
        f.coverUrl = undefined;
        f.savedAt = true;
        f.error = '';
        f.inLibrary = f.inLibrary || !!r.libraryUpdated;
      } else {
        f.error = r?.error || '写入失败';
        fails.push(`${f.filename}：${f.error}`);
      }
    }
    td.saving = false;
    try {
      await refreshLibraryData();
      renderSidebar();
    } catch {}
    if (S.route.view === 'tagedit') render();
    if (!fails.length) toast(`已保存 ${okCount} 个文件的标签`, 'ok');
    else if (okCount) toast(`已保存 ${okCount} 个，${fails.length} 个失败：${fails.slice(0, 2).join('；')}`, 'err', 6000);
    else toast(`保存失败：${fails.slice(0, 2).join('；')}`, 'err', 6000);
  } catch (e) {
    for (const f of dirty) f.saving = false;
    td.saving = false;
    if (S.route.view === 'tagedit') {
      syncTagToolbar();
      syncTagRowsState();
    }
    toast(e?.message || String(e), 'err', 5200);
  } finally {
    td.saving = false;
    if (S.route.view === 'tagedit') {
      syncTagToolbar();
      syncTagRowsState();
    }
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
