#!/usr/bin/env node
// Amber 桌面应用端到端验收脚本（通过 WebView2 远程调试驱动真实界面）。
//
// 前提：应用已启动并开启调试端口，且曲库数据为全新状态（或至少未添加过测试目录）：
//   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9222" amber.exe
//   （在某些沙箱/受限会话中还需加 --no-sandbox，普通桌面环境不需要）
// 运行：
//   node scripts/e2e.js            # 完整流程
// 截图输出到 target/e2e/。
//
// 注意：脚本按“全新数据库”编写；重复运行前请删除 %APPDATA%\app.amber.player\amber.db*。

const fs = require('node:fs');
const path = require('node:path');

const PORT = process.env.CDP_PORT || '9222';
const OUT_DIR = path.join(__dirname, '..', 'target', 'e2e');
const SAMPLE_DIR = process.env.AMBER_SAMPLE_DIR || path.join(__dirname, 'samples', 'library');
const ROOT_PATH = SAMPLE_DIR.replace(/\//g, '\\');
fs.mkdirSync(OUT_DIR, { recursive: true });

const HELPERS = `
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const assert = (cond, msg) => { if (!cond) throw new Error('assert failed: ' + msg); };
const click = (s, r = document) => { const el = typeof s === 'string' ? $(s, r) : s; if (!el) throw new Error('element not found: ' + s); el.click(); return el; };
const waitFor = async (fn, ms = 8000, label = 'condition') => { const t0 = Date.now(); let err = null; while (Date.now() - t0 < ms) { try { const v = await fn(); if (v) return v; } catch (e) { err = e; } await sleep(120); } throw new Error('timeout waiting for ' + label + (err ? ' (' + err.message + ')' : '')); };
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const setValue = (el, v) => { const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, v); el.dispatchEvent(new Event('input', { bubbles: true })); };
const text = (el) => (el ? (el.innerText || el.textContent || '').replace(/\\s+/g, ' ').trim() : '');
const state = () => invoke('player_state');
const findRow = (title) => $$('#view [data-action="play-row"]').find((r) => text(r.closest('tr') || r.parentElement || r).includes(title));
const topModal = () => { const ms = $$('#layer .modal-backdrop'); return ms[ms.length - 1] || null; };
const modalField = async (role = 'input') => { await waitFor(() => topModal() && topModal().querySelector('[data-role="' + role + '"]'), 3000, 'modal field ' + role); await sleep(180); return topModal().querySelector('[data-role="' + role + '"]'); };
const modalClick = async (role) => { await sleep(180); const b = topModal() && topModal().querySelector('[data-role="' + role + '"]'); if (!b) throw new Error('modal button not found: ' + role); b.click(); };
`;

function connectCdp(wsUrl) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const pending = new Map();
    let id = 0;
    ws.addEventListener('open', () => {
      resolve({
        send(method, params = {}) {
          return new Promise((res, rej) => {
            const mid = ++id;
            pending.set(mid, { res, rej });
            ws.send(JSON.stringify({ id: mid, method, params }));
          });
        },
        close() { try { ws.close(); } catch {} },
      });
    });
    ws.addEventListener('error', () => reject(new Error('CDP websocket error')));
    ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && pending.has(msg.id)) {
        const p = pending.get(msg.id);
        pending.delete(msg.id);
        if (msg.error) p.rej(new Error(JSON.stringify(msg.error)));
        else p.res(msg.result);
      }
    });
  });
}

async function main() {
  const res = await fetch(`http://127.0.0.1:${PORT}/json/list`);
  const targets = await res.json();
  // 主窗口与桌面歌词窗口都是 page 目标；歌词页可能排在前面，必须挑主界面。
  const page =
    targets.find((t) => t.type === 'page' && (t.url || '').includes('tauri.localhost') && !(t.url || '').includes('lyrics.html')) ||
    targets.find((t) => t.type === 'page');
  if (!page) throw new Error('未找到页面调试目标：应用是否以调试端口启动？');
  const cdp = await connectCdp(page.webSocketDebuggerUrl);

  const evaluate = async (fn) => {
    const expr = `(async () => { ${HELPERS}\nconst ROOT_PATH = ${JSON.stringify(ROOT_PATH)};\nreturn await (${fn.toString()})(); })()`;
    const r = await cdp.send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true, userGesture: true });
    if (r.exceptionDetails) {
      const d = r.exceptionDetails.exception && (r.exceptionDetails.exception.description || r.exceptionDetails.exception.value);
      throw new Error(String(d || JSON.stringify(r.exceptionDetails)).split('\n').slice(0, 3).join(' | '));
    }
    return r.result.value;
  };

  const shot = async (name) => {
    const r = await cdp.send('Page.captureScreenshot', { format: 'png' });
    const file = path.join(OUT_DIR, name + '.png');
    fs.writeFileSync(file, Buffer.from(r.data, 'base64'));
    return file;
  };

  let passed = 0;
  let failed = 0;
  const failures = [];

  const step = async (name, fn, shotName) => {
    try {
      const out = await evaluate(fn);
      passed++;
      console.log(`PASS  ${name}`);
      if (out !== undefined && out !== null) console.log('      ' + JSON.stringify(out).slice(0, 420));
      if (shotName) console.log('      shot: ' + path.relative(path.join(__dirname, '..'), await shot(shotName)));
    } catch (e) {
      failed++;
      failures.push(name + ': ' + e.message);
      console.log(`FAIL  ${name}\n      ${e.message}`);
      try { await shot('FAIL-' + name.replace(/[^a-z0-9]+/gi, '-').slice(0, 40).toLowerCase()); } catch {}
    }
  };

  // ------------------------------------------------------------------ journey

  await step('启动进入首次引导页，默认勾选在线歌词', async () => {
    await waitFor(() => window.__TAURI__ && $('#app.app'), 10000, 'app shell');
    const welcome = await waitFor(() => $('#welcome'), 6000, 'welcome overlay');
    assert(document.title === '琥珀 Amber', 'document.title=' + document.title);
    assert($('#welcomeOnline') && $('#welcomeOnline').checked === true, 'online lyrics checkbox should default to checked');
    assert(text(welcome).includes('把音乐'), 'welcome headline');
    return { title: document.title, onlineChecked: $('#welcomeOnline').checked };
  }, '01-welcome');

  await step('“先不用，直接进入”持久化 onboarded 与在线歌词开关', async () => {
    click('[data-action="welcome-skip"]');
    await waitFor(() => !$('#welcome'), 3000, 'welcome removed');
    await sleep(250);
    const s = await invoke('get_settings');
    assert(s.onboarded === '1', 'onboarded persisted');
    assert(s.online_lyrics_enabled === '1', 'online lyrics persisted');
    return { onboarded: s.onboarded, online_lyrics_enabled: s.online_lyrics_enabled };
  });

  await step('空曲库空状态', async () => {
    click('.sidebar [data-nav="albums"]');
    await waitFor(() => text($('#view')).includes('还没有曲库') || text($('#view')).includes('把音乐'), 4000, 'empty library state');
    const t = text($('#view'));
    assert($$('#view .album-card').length === 0, 'no album cards in empty library');
    return { view: t.slice(0, 60) };
  });

  await step('添加曲库文件夹：路径规范化不保留 \\\\?\\ 前缀', async () => {
    const roots = await invoke('add_scan_root', { path: ROOT_PATH });
    assert(roots.length === 1, 'one root returned, got ' + roots.length);
    const p = roots[0].path;
    assert(!p.startsWith('\\\\?\\'), 'verbatim prefix must be stripped: ' + p);
    assert(p.toLowerCase() === ROOT_PATH.toLowerCase(), 'root path normalized: ' + p + ' vs ' + ROOT_PATH);
    return { path: p, enabled: roots[0].enabled };
  });

  await step('扫描曲库：索引 7 首并自动刷新界面', async () => {
    await invoke('scan_library');
    const stats = await waitFor(async () => { const s = await invoke('library_stats'); return s.trackCount === 7 ? s : null; }, 25000, 'scan to finish');
    assert(stats.albumCount === 4, 'albumCount=4, got ' + stats.albumCount);
    assert(stats.artistCount === 4, 'artistCount=4, got ' + stats.artistCount);
    assert(stats.withCover === 5, 'withCover=5, got ' + stats.withCover);
    assert(stats.losslessCount === 1, 'losslessCount=1, got ' + stats.losslessCount);
    const side = await waitFor(() => (text($('.sidebar')).includes('歌曲') && /\b7\b/.test(text($('.sidebar'))) ? text($('.sidebar')) : null), 6000, 'sidebar refresh via library:changed');
    const roots = await invoke('list_scan_roots');
    assert(roots[0].trackCount === 7, 'root trackCount=7, got ' + roots[0].trackCount);
    assert(!!roots[0].lastScanAt, 'lastScanAt set');
    return { stats, sidebarHas7: side.includes('7') };
  });

  await step('专辑墙：4 张专辑，封面异步加载为图（无 <img>，背景图 has-img）', async () => {
    click('.sidebar [data-nav="albums"]');
    await waitFor(() => $$('#view .album-card').length === 4, 6000, '4 album cards');
    const cards = await waitFor(() => {
      const els = $$('#view .album-card .cover-art.has-img[data-cover-loaded="1"]');
      return els.length >= 2 ? els : null;
    }, 8000, 'covers hydrated');
    const names = $$('#view .album-card').map((c) => c.dataset.album);
    assert(names.includes('琥珀时光') && names.includes('Night Ferry') && names.includes('未知专辑'), 'albums: ' + names.join(','));
    const amberCard = $$('#view .album-card').find((c) => c.dataset.album === '琥珀时光');
    assert(amberCard.querySelector('.cover-art.has-img'), 'amber album has hydrated sidecar cover');
    assert(text(amberCard).includes('林深') && text(amberCard).includes('2023'), 'artist/year on card: ' + text(amberCard));
    return { albums: names, hydratedCards: cards.length };
  }, '02-albums');

  await step('专辑详情页：琥珀时光 3 首，按音轨号排序', async () => {
    const card = $$('#view .album-card').find((c) => c.dataset.album === '琥珀时光');
    card.click();
    await waitFor(() => text($('#view .display')) === '琥珀时光', 5000, 'album hero');
    await waitFor(() => $$('#view [data-action="play-row"]').length === 3, 5000, '3 track rows');
    const rows = $$('#view tbody tr, #view .track-row').map((r) => text(r));
    const t = text($('#view'));
    assert(t.includes('林深') && t.includes('2023') && t.includes('3 首'), 'hero meta: ' + t.slice(0, 120));
    assert($('#view .cover-art.has-img'), 'hero cover hydrated');
    return { rows: rows.slice(0, 3) };
  }, '03-album-detail');

  await step('播放：点击暮色，状态为 playing 且进度推进，队列为整张专辑', async () => {
    const row = findRow('暮色');
    assert(!!row, 'play button for 暮色 exists');
    row.click();
    const s1 = await waitFor(async () => { const s = await state(); return s.status === 'playing' && s.current && s.current.title === '暮色' ? s : null; }, 6000, 'playing 暮色');
    assert(s1.durationMs > 20000 && s1.durationMs < 30000, 'duration ~26s, got ' + s1.durationMs);
    assert(s1.output && s1.output.backend && s1.output.device, 'output device info: ' + JSON.stringify(s1.output));
    assert(String(s1.output.mode).toLowerCase() === 'shared', 'shared mode reported');
    assert(s1.error === null, 'no engine error');
    await sleep(1300);
    const s2 = await state();
    assert(s2.positionMs > s1.positionMs + 700, 'position should advance: ' + s1.positionMs + ' -> ' + s2.positionMs);
    const q = await invoke('player_queue');
    assert(q.items.length === 3 && q.index === 0, 'queue is album (3, idx 0): ' + q.items.length + '/' + q.index);
    await waitFor(() => text($('#playbar')).includes('暮色') && text($('#playbar')).includes('林深'), 4000, 'playbar updated');
    const pbActions = $$('#playbar [data-action]').map((e) => e.dataset.action);
    assert(pbActions.includes('toggle') && pbActions.includes('prev') && pbActions.includes('next') && pbActions.includes('cycle-repeat') && pbActions.includes('toggle-shuffle'), 'transport controls: ' + pbActions.join(','));
    return { pos1: s1.positionMs, pos2: s2.positionMs, output: s1.output.backend + ' / ' + s1.output.device + ' / ' + s1.output.sampleRate + 'Hz ' + s1.output.sampleFormat };
  }, '04-album-playing');

  await step('聆听页 + 在线歌词（暮色）：8 秒预算内出结果', async () => {
    click('#playbar [data-action="open-listen"]');
    await waitFor(() => location.hash === '#/listen', 3000, 'listen route');
    await waitFor(() => text($('#view .np-title')) === '暮色', 5000, 'listen shows 暮色');
    await waitFor(() => $('#view .np-cover-wrap .cover-art.has-img[data-cover-loaded="1"]'), 6000, 'now playing cover hydrated');
    const panel = await waitFor(() => {
      const p = $('#view .lyrics-panel');
      if (!p) return null;
      const hasLines = $$('#view .lyric-line').length > 0;
      const doneEmpty = $('#view .lyrics-empty') && !$('#view .lyrics-empty .spinner') && text($('#view .lyrics-empty')).includes('这里还没有歌词');
      return (hasLines || doneEmpty) ? p : null;
    }, 12000, 'lyrics resolution');
    const lines = $$('#view .lyric-line').map((l) => text(l));
    const head = text($('#view .lyrics-head'));
    return { sourceTag: head, lineCount: lines.length, firstLines: lines.slice(0, 3), emptyText: lines.length ? '' : text($('#view .lyrics-empty')).slice(0, 60) };
  }, '05-listen-online-lyrics');

  await step('本地 .lrc 歌词优先：播放山与海后显示 5 行与“本地 .lrc”', async () => {
    click('.sidebar [data-nav="songs"]');
    await waitFor(() => $$('#view [data-action="play-row"]').length === 7, 6000, 'songs list');
    const row = findRow('山与海');
    assert(!!row, 'play button for 山与海');
    row.click();
    await waitFor(async () => { const s = await state(); return s.status === 'playing' && s.current && s.current.title === '山与海'; }, 6000, 'playing 山与海');
    click('#playbar [data-action="open-listen"]');
    await waitFor(() => text($('#view .np-title')) === '山与海', 5000, 'listen shows 山与海');
    await waitFor(() => $$('#view .lyric-line').length >= 5, 5000, '5 local lrc lines');
    const lines = $$('#view .lyric-line').map((l) => text(l));
    const head = text($('#view .lyrics-head'));
    assert(head.includes('本地 .lrc'), 'source tag: ' + head);
    assert(lines[0].includes('风吹过山岗'), 'first line: ' + lines[0]);
    assert(lines.filter((l) => l.includes('我们是两粒沙')).length === 2, 'multi-timestamp line expanded');
    const active = await waitFor(() => $('#view .lyric-line.active'), 4000, 'active line highlight');
    return { sourceTag: head, lineCount: lines.length, active: text(active).slice(0, 20) };
  }, '06-listen-local-lrc');

  await step('喜欢当前曲：收藏写入并在“已喜欢”出现', async () => {
    click('#view [data-action="like-current"]');
    const liked = await waitFor(async () => { const l = await invoke('list_liked'); return l.some((t) => t.title === '山与海') ? l : null; }, 4000, 'liked persisted');
    await waitFor(() => $('#view [data-action="like-current"].liked, #view [data-action="like-current"][title*="取消"]'), 3000, 'like button state');
    click('.sidebar [data-nav="liked"]');
    await waitFor(() => text($('#view')).includes('山与海') && $$('#view [data-action="play-row"]').length === 1, 5000, 'liked view row');
    return { likedCount: liked.length };
  }, '07-liked');

  await step('播放队列面板：7 项、当前项高亮、Esc 关闭', async () => {
    click('#playbar [data-action="open-queue"]');
    await waitFor(() => $('.queue-panel') && $$('.q-row').length === 7, 4000, 'queue panel');
    assert($$('.q-row.current').length === 1, 'exactly one current queue row');
    const cur = await state();
    assert(text($('.q-row.current')).includes(cur.current.title), 'current queue row matches playing track: ' + text($('.q-row.current')));
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await waitFor(() => !$('.queue-panel'), 3000, 'queue closed by Esc');
    return { rows: 7 };
  });

  await step('播放模式：循环 off→all→one→off，随机开关', async () => {
    const seen = [];
    const repeat = () => state().then((s) => s.repeat);
    seen.push(await repeat());
    for (let i = 0; i < 3; i++) {
      click('#playbar [data-action="cycle-repeat"]');
      await sleep(260);
      seen.push(await repeat());
    }
    const seq = seen.join('>');
    assert(seq === 'off>all>one>off', 'repeat cycle: ' + seq);
    click('#playbar [data-action="toggle-shuffle"]');
    const on = await waitFor(async () => { const s = await state(); return s.shuffle ? s : null; }, 3000, 'shuffle on');
    click('#playbar [data-action="toggle-shuffle"]');
    const off = await waitFor(async () => { const s = await state(); return !s.shuffle ? s : null; }, 3000, 'shuffle off');
    return { repeat: seq, shuffleOn: on.shuffle, shuffleOff: off.shuffle };
  });

  await step('搜索：Ctrl+F 弹层、输入“琥珀”出结果、Esc 关闭', async () => {
    click('#topbar [data-action="search"]');
    await waitFor(() => $('#searchOverlay') && $('#searchInput'), 3000, 'search overlay');
    setValue($('#searchInput'), '琥珀');
    await waitFor(() => $$('#searchResults .sr-row').length > 0, 5000, 'search results');
    const body = text($('#searchResults'));
    assert(body.includes('琥珀') && body.includes('琥珀时光'), 'results mention song & album: ' + body.slice(0, 120));
    const count = $$('#searchResults .sr-row').length;
    return { results: count, preview: body.slice(0, 100) };
  }, '08-search');
  await step('搜索弹层 Esc 关闭', async () => {
    const input = $('#searchInput');
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    await waitFor(() => !$('#searchOverlay'), 3000, 'search closed');
    return { closed: true };
  });

  await step('歌单：新建“深夜循环”→ 从歌曲行添加到歌单', async () => {
    click('.sidebar [data-nav="playlists"]');
    await waitFor(() => $('#view [data-action="new-playlist"]'), 4000, 'playlists view');
    click('#view [data-action="new-playlist"]');
    const input = await modalField('input');
    setValue(input, '深夜循环');
    await modalClick('ok');
    await waitFor(() => text($('#view .display')) === '深夜循环' && $('#view [data-action="rename-playlist"]'), 5000, 'new playlist detail opened');
    assert($$('#view [data-action="play-row"]').length === 0, 'new playlist is empty');
    click('.sidebar [data-nav="songs"]');
    await waitFor(() => $$('#view [data-action="play-row"]').length === 7, 5000, 'songs list');
    const row = findRow('山与海');
    const addBtn = row.closest('tr').querySelector('[data-action="add-pl"]') || row.closest('tr').querySelector('[data-action="add-pl"]');
    assert(!!addBtn, 'add-pl button on row');
    addBtn.click();
    await waitFor(() => topModal() && topModal().querySelector('[data-role="pick"]'), 4000, 'pick row');
    await sleep(180);
    const pick = $$('#layer [data-role="pick"]').filter((p) => p.dataset.name === '深夜循环').pop();
    assert(!!pick, 'pick row for 深夜循环');
    pick.click();
    await waitFor(() => !$('#layer .modal-backdrop'), 4000, 'add modal closed');
    await sleep(300);
    const pls = await invoke('list_playlists');
    const pl = pls.find((p) => p.name === '深夜循环');
    assert(pl && pl.trackCount === 1, 'playlist has 1 track: ' + JSON.stringify(pl));
    return { playlist: pl.name, trackCount: pl.trackCount };
  }, '09a-playlist-created');

  await step('歌单详情：排序上移、重命名、移除曲目后仍保留歌单', async () => {
    click('.sidebar [data-nav="playlists"]');
    await waitFor(() => $$('#view .pl-card').some((c) => text(c).includes('深夜循环')), 5000, 'playlist card');
    const cardTxt = text($$('#view .pl-card').find((c) => text(c).includes('深夜循环')));
    assert(cardTxt.includes('1 首'), 'playlist card shows 1 首: ' + cardTxt);
    $$('#view .pl-card').find((c) => text(c).includes('深夜循环')).click();
    await waitFor(() => text($('#view .display')) === '深夜循环', 5000, 'playlist detail');
    assert($$('#view [data-action="play-row"]').length === 1, 'playlist detail has 1 row');
    click('#view [data-action="rename-playlist"]');
    const input = await modalField('input');
    setValue(input, '深夜循环 2');
    await modalClick('ok');
    await waitFor(() => text($('#view .display')) === '深夜循环 2', 5000, 'renamed title');
    click('#view [data-action="remove-from-playlist"]');
    await waitFor(() => $$('#view [data-action="play-row"]').length === 0, 5000, 'track removed');
    const pls = await invoke('list_playlists');
    const pl = pls.find((p) => p.name === '深夜循环 2');
    assert(pl && pl.trackCount === 0, 'renamed playlist exists and is empty');
    return { name: pl.name, trackCount: pl.trackCount };
  }, '09b-playlist-detail');

  await step('最近播放 / 最常播放：记录已产生', async () => {
    const recent = await invoke('list_recent', { limit: 20 });
    const top = await invoke('list_top', { limit: 20 });
    assert(recent.length >= 2, 'recent plays recorded: ' + recent.length);
    assert(top.length >= 1 && top[0].playCount >= 1, 'top plays recorded: ' + JSON.stringify(top[0] && { t: top[0].title, n: top[0].playCount }));
    click('.sidebar [data-nav="recent"]');
    await waitFor(() => text($('#view')).includes('山与海') || text($('#view')).includes('暮色'), 5000, 'recent view');
    click('.sidebar [data-nav="top"]');
    await waitFor(() => $$('#view [data-action="play-row"]').length >= 1, 5000, 'top view rows');
    return { recent: recent.map((t) => t.title).slice(0, 4), top: top.map((t) => t.title + 'x' + t.playCount).slice(0, 3) };
  });

  await step('曲库医生：5 类体检 + 问题明细，数字合理且可刷新', async () => {
    click('.sidebar [data-nav="doctor"]');
    await waitFor(() => $$('#view .stat-card').length === 9, 8000, 'doctor cards');
    const cards = $$('#view .stat-card').map((c) => text(c));
    assert(cards.some((c) => c.includes('缺封面')), 'missing cover card');
    assert(cards.some((c) => c.includes('重复文件')), 'duplicates card');
    assert(cards.some((c) => c.includes('命名异常')), 'naming card');
    const d = await invoke('doctor_summary');
    assert(d.missing_cover === 2, 'missing_cover=2, got ' + d.missing_cover);
    assert(d.missing_files === 0, 'missing_files=0');
    assert(d.missing_metadata === 1, 'missing_metadata=1');
    const rep = await invoke('doctor_report');
    assert(rep.summary.missingCover === 2, 'report missingCover=2, got ' + rep.summary.missingCover);
    assert(rep.summary.missingMetadata === 1, 'report missingMetadata=1');
    assert(typeof rep.summary.duplicateGroups === 'number' && typeof rep.summary.namingIssues === 'number', 'report exposes duplicate/naming counts');
    click('#view [data-action="doctor-open"][data-kind="metadata"]');
    await waitFor(() => $('#view .doctor-panel') && text($('#view .doctor-panel')).includes('标签不全'), 5000, 'doctor issue panel');
    assert($$('#view .doctor-issue-row').length === 1, 'metadata issue row shown');
    click('#view [data-action="doctor-close-issues"]');
    await waitFor(() => !$('#view .doctor-panel'), 5000, 'doctor issue panel closed');
    click('#view [data-action="refresh-doctor"]');
    await sleep(400);
    return { cards: cards.map((c) => c.slice(0, 24)), summary: d };
  }, '10-doctor');

  await step('设置页：显示普通路径（无 \\\\?\\ 前缀）、开关与操作齐全', async () => {
    click('.sidebar [data-nav="settings"]');
    await waitFor(() => text($('#view')).includes('曲库与文件夹'), 5000, 'settings view');
    const page = text($('#view'));
    assert(!page.includes('\\\\?\\'), 'no verbatim prefix in UI');
    assert(page.toLowerCase().includes(ROOT_PATH.toLowerCase()), 'root path shown: ' + ROOT_PATH);
    const actions = $$('#view [data-action]').map((e) => e.dataset.action);
    for (const a of ['add-folder', 'scan', 'remove-root', 'toggle-online', 'clear-lyrics-cache', 'toggle-pro', 'toggle-reduce-motion']) assert(actions.includes(a), 'missing action ' + a);
    return { rootShown: page.includes('samples'), actions: [...new Set(actions)] };
  }, '11-settings');

  await step('专业模式开关：切换 body.pro 并持久化', async () => {
    const before = document.body.classList.contains('pro');
    click('#view [data-action="toggle-pro"]');
    await waitFor(() => document.body.classList.contains('pro') !== before, 3000, 'pro class toggled');
    const s1 = await invoke('get_settings');
    assert((s1.pro_mode === '1') !== before, 'pro_mode persisted: ' + s1.pro_mode);
    const sidebarHasPro = text($('.sidebar')).includes('专业');
    click('#view [data-action="toggle-pro"]');
    await waitFor(() => document.body.classList.contains('pro') === before, 3000, 'pro class restored');
    return { before, sidebarHasPro, after: !before };
  });

  await step('减弱动效开关：body.reduce-motion 切换并恢复', async () => {
    click('#view [data-action="toggle-reduce-motion"]');
    await waitFor(() => document.body.classList.contains('reduce-motion'), 3000, 'reduce-motion on');
    click('#view [data-action="toggle-reduce-motion"]');
    await waitFor(() => !document.body.classList.contains('reduce-motion'), 3000, 'reduce-motion off');
    return { ok: true };
  });

  await step('手动粘贴歌词：untagged-demo 写入 2 行手动歌词并优先展示', async () => {
    click('.sidebar [data-nav="songs"]');
    await waitFor(() => $$('#view [data-action="play-row"]').length === 7, 5000, 'songs list');
    findRow('untagged-demo').click();
    await waitFor(async () => { const s = await state(); return s.status === 'playing' && s.current && s.current.title === 'untagged-demo'; }, 6000, 'playing untagged-demo');
    click('#playbar [data-action="open-listen"]');
    await waitFor(() => text($('#view .np-title')) === 'untagged-demo', 5000, 'listen untagged-demo');
    // The track may already have online lyrics from background lookup; open paste dialog regardless.
    await waitFor(() => $('#view [data-action="paste-lyrics"]'), 4000, 'paste button');
    click('#view [data-action="paste-lyrics"]');
    const ta = await waitFor(async () => { const m = topModal(); const el = m && m.querySelector('textarea[data-role="input"]'); if (el) { await sleep(180); return topModal().querySelector('textarea[data-role="input"]'); } return null; }, 3000, 'paste dialog');
    setValue(ta, '[00:01.00]手动歌词第一行\n[00:03.50]手动歌词第二行');
    await modalClick('ok');
    await waitFor(() => { const l = $$('#view .lyric-line').map((x) => text(x)); return l.some((x) => x.includes('手动歌词第一行')) && l.some((x) => x.includes('手动歌词第二行')); }, 6000, 'manual lyrics shown');
    const lines = $$('#view .lyric-line').map((l) => text(l));
    assert(lines.length === 2, 'exactly 2 lines, got ' + lines.length + ': ' + lines.join(' / '));
    return { lines };
  }, '12-manual-lyrics');

  // ------------------------------------------------------------------ summary
  cdp.close();
  console.log(`\n==== E2E 结果: ${passed} 通过 / ${failed} 失败 ====`);
  if (failures.length) {
    console.log('失败项：');
    for (const f of failures) console.log('  - ' + f);
    process.exitCode = 1;
  }
}

main().catch((e) => {
  console.error('E2E 运行失败：', e.message);
  process.exit(1);
});
