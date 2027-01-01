// Tauri IPC wrapper. Keeps all command names and argument shapes in one place.

const core = () => window.__TAURI__?.core;

export async function call(cmd, args) {
  if (!core()) throw new Error('当前不在桌面应用中运行');
  try {
    return await core().invoke(cmd, args);
  } catch (e) {
    const msg = typeof e === 'string' ? e : e?.message || String(e);
    throw new Error(msg);
  }
}

// ---------------------------------------------------------------------------- dialog memory

// Each native picker reopens at the last folder used for the same purpose (per-purpose keys,
// e.g. unlock folder vs. export folder vs. audio files are remembered independently). Stored
// in the WebView profile (localStorage) so it survives restarts without touching the app database.
const PICK_MEM_KEY = 'amber.pick.dirs.v1';

function pickMemory() {
  try {
    const raw = localStorage.getItem(PICK_MEM_KEY);
    const obj = raw ? JSON.parse(raw) : null;
    return obj && typeof obj === 'object' ? obj : {};
  } catch {
    return {};
  }
}

function lastPickDir(key) {
  if (!key) return undefined;
  const v = pickMemory()[key];
  return typeof v === 'string' && v.trim() ? v : undefined;
}

function dirOfFile(path) {
  const s = String(path || '');
  const i = Math.max(s.lastIndexOf('\\'), s.lastIndexOf('/'));
  if (i < 0) return '';
  if (i === 2 && s[1] === ':') return s.slice(0, 3); // C:\file -> C:\
  if (i === 0) return s.slice(0, 1);
  return s.slice(0, i);
}

function joinPath(dir, name) {
  if (!dir) return name;
  const sep = dir.includes('\\') ? '\\' : '/';
  const base = dir.endsWith('\\') || dir.endsWith('/') ? dir : dir + sep;
  return base + name;
}

function rememberPick(key, picked, isFolder) {
  const first = Array.isArray(picked) ? picked[0] : picked;
  if (!first) return;
  const dir = isFolder ? String(first) : dirOfFile(first);
  if (!dir) return;
  try {
    const mem = pickMemory();
    let changed = false;
    if ('last' in mem) {
      delete mem.last; // drop the legacy shared entry
      changed = true;
    }
    if (key && mem[key] !== dir) {
      mem[key] = dir;
      changed = true;
    }
    if (changed) localStorage.setItem(PICK_MEM_KEY, JSON.stringify(mem));
  } catch {
    /* storage unavailable: remembering paths is best-effort */
  }
}

function withDefaultPath(opts, key) {
  const dir = lastPickDir(key);
  return dir ? { ...opts, defaultPath: dir } : opts;
}

export const api = {
  // library
  stats: () => call('library_stats'),
  scanRoots: () => call('list_scan_roots'),
  addRoot: (path) => call('add_scan_root', { path }),
  removeRoot: (path) => call('remove_scan_root', { path }),
  scan: () => call('scan_library'),
  tracks: (q) => call('list_tracks', { q }),
  getTrack: (id) => call('get_track', { id }),
  albums: () => call('list_albums'),
  artists: () => call('list_artists'),
  genres: () => call('list_genres'),
  albumTracks: (album) => call('album_tracks', { album }),
  artistTracks: (artist, sort) => call('artist_tracks', { artist, sort }),
  search: (q, limit = 40) => call('search_library', { q, limit }),
  cover: (key) => call('cover_data', { key }),
  coversDir: () => call('covers_dir'),
  artistImages: () => call('list_artist_images'),
  artistImage: (artist, allowOnline = true, forceRefresh = false) =>
    call('get_artist_image', { artist, allowOnline, forceRefresh }),

  // favorites & history
  toggleFavorite: (trackId) => call('toggle_favorite', { trackId }),
  liked: () => call('list_liked'),
  recent: (limit = 80) => call('list_recent', { limit }),
  top: (limit = 80) => call('list_top', { limit }),

  // playlists
  playlists: () => call('list_playlists'),
  createPlaylist: (name) => call('create_playlist', { name }),
  renamePlaylist: (id, name) => call('rename_playlist', { id, name }),
  deletePlaylist: (id) => call('delete_playlist', { id }),
  playlistDetail: (id) => call('playlist_detail', { id }),
  addToPlaylist: (playlistId, trackIds) => call('add_to_playlist', { playlistId, trackIds }),
  removeFromPlaylist: (playlistId, trackId) => call('remove_from_playlist', { playlistId, trackId }),
  removeTracksFromPlaylist: (playlistId, trackIds) => call('remove_tracks_from_playlist', { playlistId, trackIds }),
  reorderPlaylist: (playlistId, orderedTrackIds) => call('reorder_playlist', { playlistId, orderedTrackIds }),

  // playlist export / import
  exportPlaylist: (req) => call('export_playlist', { req }),
  exportAllPlaylists: (req) => call('export_all_playlists', { req }),
  previewPlaylistImport: (paths) => call('preview_playlist_import', { paths }),
  importPlaylistFiles: (items) => call('import_playlist_files', { req: { items } }),
  relinkPreview: (playlistId, rootDir) => call('relink_playlist_preview', { playlistId, rootDir }),
  relinkApply: (playlistId, assignments) => call('relink_playlist_apply', { playlistId, assignments }),
  removePendingItem: (pendingId) => call('remove_pending_item', { pendingId }),
  revealPath: (path) => call('reveal_path', { path }),

  // audio export (bit-perfect copy / transcode / sidecars)
  previewAudioExport: (req) => call('export_audio_preview', { req }),
  startAudioExport: (req) => call('export_audio_start', { req }),
  cancelAudioExport: (jobId) => call('export_audio_cancel', { jobId }),
  retryAudioExport: (jobId) => call('export_audio_retry', { jobId }),
  exportDisks: () => call('export_list_disks'),
  exportFfmpegInfo: (custom) => call('export_ffmpeg_info', { custom: custom || null }),
  exportPresets: () => call('export_presets'),
  exportSavePreset: (preset) => call('export_save_preset', { preset }),
  exportDeletePreset: (id) => call('export_delete_preset', { id }),
  exportSuggestDir: () => call('export_suggest_dir'),

  // tag editor (MusicTag-style batch metadata editing)
  tagCollectPaths: (paths) => call('tag_collect_paths', { paths }),
  tagReadFiles: (paths) => call('tag_read_files', { paths }),
  tagWriteFiles: (items) => call('tag_write_files', { items }),
  tagCoverData: (path) => call('tag_cover_data', { path }),
  tagReadImage: (path) => call('tag_read_image', { path }),

  // compact (mini) window control
  compactWindow: (mode) => call('compact_window', { mode }),

  // frameless main window (custom title bar)
  windowControl: (action) => call('window_control', { action }),
  windowMaximized: () => call('window_maximized'),

  // shell integration (Explorer "Open with" / file association)
  takePendingOpen: () => call('take_pending_open'),
  openAudioFiles: (paths) => call('open_audio_files', { paths }),
  fileAssociationStatus: () => call('file_association_status'),
  registerFileAssociations: () => call('register_file_associations'),
  unregisterFileAssociations: () => call('unregister_file_associations'),
  openDefaultApps: () => call('open_default_apps_settings'),

  // encrypted audio (local decode cache / unlock & export page)
  unlockCacheInfo: () => call('unlock_cache_info'),
  clearUnlockCache: () => call('clear_unlock_cache'),
  unlockStatus: () => call('unlock_status'),
  setKugouDb: (path) => call('set_kugou_db', { path: path || null }),
  unlockCollect: (paths) => call('unlock_collect', { paths }),
  unlockExport: (req) => call('unlock_export', { req }),
  unlockImport: (paths, ekey) => call('unlock_import', { paths, ekey: ekey || null }),

  // player
  playTracks: (trackIds, startIndex = 0) => call('player_play_tracks', { trackIds, startIndex }),
  playNext: (trackId) => call('player_play_next', { trackId }),
  revealInFolder: (trackId) => call('reveal_in_folder', { trackId }),
  toggle: () => call('player_toggle'),
  pause: () => call('player_pause'),
  resume: () => call('player_resume'),
  next: () => call('player_next'),
  prev: () => call('player_prev'),
  seek: (positionMs) => call('player_seek', { positionMs: Math.round(positionMs) }),
  setVolume: (volume) => call('player_set_volume', { volume }),
  setEffect: (effect) => call('player_set_effect', { effect }),
  soundEffects: () => call('get_sound_effects'),
  getEq: () => call('get_eq'),
  setEq: (config) => call('set_eq', { config }),
  getOutputPrefs: () => call('get_output_prefs'),
  setOutputPrefs: (prefs) => call('set_output_prefs', { prefs }),
  visFrame: () => call('get_vis_frame'),
  setMode: (mode) => call('player_set_mode', { mode }),
  playIndex: (index) => call('player_play_index', { index }),
  stop: () => call('player_stop'),
  playerState: () => call('player_state'),
  playerQueue: () => call('player_queue'),

  // license / activation (offline signed keys)
  licenseStatus: () => call('license_status'),
  licenseActivate: (key) => call('license_activate', { key }),
  licenseRemove: () => call('license_remove'),

  // settings / lyrics / doctor
  settings: () => call('get_settings'),
  setSetting: (key, value) => call('set_setting', { key, value }),
  lyrics: (trackId, allowOnline = true, forceRefresh = false) => call('get_lyrics', { trackId, allowOnline, forceRefresh }),
  saveManualLyrics: (trackId, text) => call('save_manual_lyrics_cmd', { trackId, text }),
  importLyrics: (trackId, path) => call('import_lyrics_file', { trackId, path }),
  clearLyricsCache: () => call('clear_lyrics_cache'),
  doctor: () => call('doctor_summary'),
  doctorReport: () => call('doctor_report'),
  doctorPreview: (req) => call('doctor_preview', { req }),
  doctorApply: (planId, selected) => call('doctor_apply', { planId, selected }),
  doctorRollback: (batchId) => call('doctor_rollback', { batchId }),
  doctorBatches: () => call('doctor_batches'),
  info: () => call('app_info'),

  // global shortcuts
  applyGlobalShortcuts: (enabled, bindings) => call('global_shortcuts_apply', { enabled, bindings }),

  // desktop lyrics floating window
  dlyricsShow: () => call('dlyrics_show'),
  dlyricsHide: () => call('dlyrics_hide'),
  dlyricsToggle: () => call('dlyrics_toggle'),
  dlyricsStatus: () => call('dlyrics_status'),
  dlyricsSetHeight: (height) => call('dlyrics_set_height', { height }),
  dlyricsSetClickThrough: (on) => call('dlyrics_set_click_through', { on }),
  dlyricsDrag: () => call('dlyrics_drag'),
  dlyricsResetPosition: () => call('dlyrics_reset_position'),
  taskbarLyricsShow: () => call('taskbar_lyrics_show'),
  taskbarLyricsHide: () => call('taskbar_lyrics_hide'),
  taskbarLyricsStatus: () => call('taskbar_lyrics_status'),
  taskbarLyricsSupported: () => call('taskbar_lyrics_supported'),

  // events
  listen: (event, handler) => window.__TAURI__?.event?.listen(event, handler),
  emit: (event, payload) => window.__TAURI__?.event?.emit(event, payload),

  // native dialogs
  lastPickDir: (key) => lastPickDir(key) || null,
  pickAudioFiles: async (title = '选择音频文件（含加密音乐）', key = 'audioFiles') => {
    const plain = ['mp3', 'flac', 'wav', 'wave', 'ogg', 'oga', 'opus', 'm4a', 'mp4', 'aac', 'aiff', 'aif', 'ape', 'wv', 'dsf', 'dff', 'mka', 'wma'];
    const enc = ['ncm', 'kgm', 'kgma', 'vpr', 'kgg', 'kwm', 'qmc0', 'qmc2', 'qmc3', 'qmc4', 'qmc6', 'qmc8', 'qmcflac', 'qmcogg', 'qflac', 'tkm', 'bkc', 'bkcmp3', 'bkcm4a', 'bkcflac', 'bkcwav', 'bkcape', 'bkcogg', 'bkcwma', 'mmp4', 'mflac', 'mflac0', 'mflac1', 'mflac2', 'mflac4', 'mflaca', 'mflach', 'mflacl', 'mflacm', 'mgg', 'mgg0', 'mgg1', 'mgg2', 'mgg4', 'mgga', 'mggl'];
    try {
      const r = await window.__TAURI__.dialog.open(
        withDefaultPath(
          {
            directory: false,
            multiple: true,
            title,
            filters: [
              { name: '音频与加密音乐', extensions: [...enc, ...plain] },
              { name: '加密音乐（NCM / KGM / KGG / KWM / QMC 等）', extensions: enc },
              { name: '普通音频', extensions: plain },
            ],
          },
          key,
        ),
      );
      if (!r) return [];
      const list = Array.isArray(r) ? r : [r];
      rememberPick(key, list, false);
      return list;
    } catch (e) {
      console.error('pickAudioFiles failed', e);
      return [];
    }
  },
  pickFolder: async (title = '选择音乐文件夹', key = 'folder') => {
    try {
      const r = await window.__TAURI__.dialog.open(
        withDefaultPath({ directory: true, multiple: false, title }, key),
      );
      const folder = typeof r === 'string' ? r : Array.isArray(r) ? r[0] : null;
      if (folder) rememberPick(key, folder, true);
      return folder;
    } catch (e) {
      console.error('pickFolder failed', e);
      return null;
    }
  },
  pickPlaylistFiles: async () => {
    try {
      const r = await window.__TAURI__.dialog.open(
        withDefaultPath(
          {
            directory: false,
            multiple: true,
            title: '导入歌单（M3U8 / M3U / JSON / CSV）',
            filters: [{ name: '歌单列表', extensions: ['m3u8', 'm3u', 'json', 'csv', 'txt'] }],
          },
          'playlistFiles',
        ),
      );
      if (!r) return [];
      const list = Array.isArray(r) ? r : [r];
      rememberPick('playlistFiles', list, false);
      return list;
    } catch (e) {
      console.error('pickPlaylistFiles failed', e);
      return [];
    }
  },
  savePlaylistFile: async (defaultPath, ext) => {
    try {
      const names = { m3u8: 'M3U8 歌单', m3u: 'M3U 歌单', json: 'Amber JSON 歌单', csv: 'CSV 表格', txt: '文本清单' };
      const lastDir = lastPickDir('savePlaylist');
      const withDir =
        defaultPath && lastDir && !/[\\/]/.test(defaultPath) ? joinPath(lastDir, defaultPath) : defaultPath;
      const r = await window.__TAURI__.dialog.save({
        title: '导出歌单列表',
        defaultPath: withDir,
        filters: [{ name: names[ext] || '歌单列表', extensions: [ext || 'm3u8'] }],
      });
      if (typeof r !== 'string' || !r) return null;
      rememberPick('savePlaylist', r, false);
      return r;
    } catch (e) {
      console.error('savePlaylistFile failed', e);
      return null;
    }
  },
  pickKugouDbFile: async () => {
    try {
      const r = await window.__TAURI__.dialog.open(
        withDefaultPath(
          {
            directory: false,
            multiple: false,
            title: '选择酷狗数据库 KGMusicV3.db',
            filters: [
              { name: '酷狗数据库（KGMusicV3.db）', extensions: ['db', 'sqlite', 'sqlite3', 'dat'] },
              { name: '所有文件', extensions: ['*'] },
            ],
          },
          'kugouDb',
        ),
      );
      const file = typeof r === 'string' ? r : Array.isArray(r) ? r[0] : null;
      if (file) rememberPick('kugouDb', file, false);
      return file;
    } catch (e) {
      console.error('pickKugouDbFile failed', e);
      return null;
    }
  },
  pickFfmpegFile: async () => {
    try {
      const r = await window.__TAURI__.dialog.open(
        withDefaultPath({ directory: false, multiple: false, title: '选择 ffmpeg 可执行文件' }, 'ffmpeg'),
      );
      const file = typeof r === 'string' ? r : Array.isArray(r) ? r[0] : null;
      if (file) rememberPick('ffmpeg', file, false);
      return file;
    } catch (e) {
      console.error('pickFfmpegFile failed', e);
      return null;
    }
  },
  pickCoverImage: async () => {
    try {
      const r = await window.__TAURI__.dialog.open(
        withDefaultPath(
          {
            directory: false,
            multiple: false,
            title: '选择封面图片',
            filters: [{ name: '图片（JPG / PNG / WebP / GIF / BMP）', extensions: ['jpg', 'jpeg', 'png', 'webp', 'gif', 'bmp'] }],
          },
          'tagCover',
        ),
      );
      const file = typeof r === 'string' ? r : Array.isArray(r) ? r[0] : null;
      if (file) rememberPick('tagCover', file, false);
      return file;
    } catch (e) {
      console.error('pickCoverImage failed', e);
      return null;
    }
  },
  pickLyricFile: async () => {
    try {
      const r = await window.__TAURI__.dialog.open(
        withDefaultPath(
          {
            directory: false,
            multiple: false,
            title: '选择歌词文件',
            filters: [{ name: '歌词文件', extensions: ['lrc', 'krc', 'txt'] }],
          },
          'lyric',
        ),
      );
      const file = typeof r === 'string' ? r : Array.isArray(r) ? r[0] : null;
      if (file) rememberPick('lyric', file, false);
      return file;
    } catch (e) {
      console.error('pickLyricFile failed', e);
      return null;
    }
  },
};
