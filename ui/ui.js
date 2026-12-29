// Small UI helpers shared across views: formatting, placeholder art, toasts, dialogs.

import { icon, fxIcon, GEM_SVG } from './icons.js';

export { icon, fxIcon, GEM_SVG };

export function esc(v) {
  return String(v ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

export function pad2(n) {
  return String(n).padStart(2, '0');
}

export function fmtTime(ms) {
  if (!Number.isFinite(ms) || ms <= 0) return '0:00';
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h > 0 ? `${h}:${pad2(m)}:${pad2(s)}` : `${m}:${pad2(s)}`;
}

export function fmtTotal(ms) {
  if (!ms || ms <= 0) return '0 分钟';
  const minutes = Math.round(ms / 60000);
  if (minutes < 1) return '不到 1 分钟';
  if (minutes < 60) return `${minutes} 分钟`;
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return m ? `${h} 小时 ${m} 分钟` : `${h} 小时`;
}

export function fmtBytes(n) {
  if (!n || n <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2)} ${units[i]}`;
}

export function fmtDate(ts) {
  if (!ts) return '—';
  const d = new Date(ts);
  if (Number.isNaN(d.getTime())) return '—';
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

export function fmtRelative(ts) {
  if (!ts) return '尚未扫描';
  const diff = Date.now() - ts;
  if (diff < 60_000) return '刚刚';
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`;
  if (diff < 7 * 86_400_000) return `${Math.floor(diff / 86_400_000)} 天前`;
  return fmtDate(ts).slice(0, 10);
}

export function fmtSpec(t) {
  if (!t) return '';
  const parts = [];
  if (t.format) parts.push(String(t.format).toUpperCase());
  if (t.sampleRate) {
    const khz = t.sampleRate % 1000 === 0 ? t.sampleRate / 1000 : (t.sampleRate / 1000).toFixed(1);
    parts.push(`${khz}kHz${t.bitDepth ? `/${t.bitDepth}bit` : ''}`);
  }
  return parts.join(' · ');
}

const SAMPLE_BITS = { F32: 32, F64: 64, I16: 16, I24: 24, I32: 32, U16: 16, I8: 8, U8: 8 };

export function sampleBits(format) {
  if (!format) return 0;
  return SAMPLE_BITS[format] || Number(String(format).replace(/\D/g, '')) || 0;
}

export function shortOutput(output) {
  if (!output) return '没有输出设备';
  const khz = output.sampleRate ? (output.sampleRate % 1000 === 0 ? output.sampleRate / 1000 : (output.sampleRate / 1000).toFixed(1)) : '?';
  const bits = sampleBits(output.sampleFormat) || output.sampleFormat || '';
  return `${khz}kHz/${bits}bit · ${output.mode === 'exclusive' ? '独占' : '共享'}`;
}

export function fmtHz(rate) {
  if (!rate) return '—';
  return `${rate % 1000 === 0 ? rate / 1000 : (rate / 1000).toFixed(1)} kHz`;
}

// ------------------------------------------------------------------ placeholder art

const PALETTES = [
  ['#e9a84a', '#7a4318', [233, 168, 74]],
  ['#cf7a45', '#5e2f1f', [207, 122, 69]],
  ['#d8b25f', '#6d5526', [216, 178, 95]],
  ['#b06a56', '#432923', [176, 106, 86]],
  ['#8f9b62', '#394022', [143, 155, 98]],
  ['#c98d6e', '#573b2e', [201, 141, 110]],
  ['#b1865a', '#413020', [177, 134, 90]],
  ['#d98f5a', '#703b23', [217, 143, 90]],
  ['#a27a8a', '#3e2a33', [162, 122, 138]],
  ['#9d8a6b', '#3c3325', [157, 138, 107]],
];

export function hashStr(s) {
  let h = 2166136261 >>> 0;
  const str = String(s ?? 'amber');
  for (let i = 0; i < str.length; i++) {
    h ^= str.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h >>> 0;
}

export function paletteFor(seed) {
  return PALETTES[hashStr(seed || 'amber') % PALETTES.length];
}

export function coverHTML(key, seed, cls = '') {
  const pal = paletteFor(seed || key || 'amber');
  const glyph = esc(String(seed || '琥').trim().charAt(0) || '琥');
  const style = `--c1:${pal[0]};--c2:${pal[1]}`;
  if (key) {
    return `<div class="cover-art ${cls}" data-cover-key="${esc(key)}" style="${style}"><span class="cover-glyph">${glyph}</span></div>`;
  }
  return `<div class="cover-art ph ${cls}" style="${style}"><span class="cover-glyph">${glyph}</span></div>`;
}

export function avatarHTML(name, key = null) {
  const pal = paletteFor(name || key || 'amber');
  const initial = esc(String(name || '?').trim().charAt(0) || '?');
  const style = `--c1:${pal[0]};--c2:${pal[1]}`;
  return `<div class="avatar" data-artist-name="${esc(name)}"${key ? ` data-cover-key="${esc(key)}"` : ''} style="${style}"><span>${initial}</span></div>`;
}

export function seekbarHTML(kind) {
  return `<div class="seekbar" data-seek="${esc(kind)}"><div class="sb-track"><div class="sb-fill"></div></div><div class="sb-thumb"></div></div>`;
}

export function spinner(label = '加载中…') {
  return `<div class="loading-line"><span class="spinner"></span><span>${esc(label)}</span></div>`;
}

export function eqHTML() {
  return `<span class="eq"><i></i><i></i><i></i></span>`;
}

// ------------------------------------------------------------------ toasts

export function toast(message, type = 'info', ms = 3200) {
  const host = document.getElementById('toasts');
  if (!host) return;
  const el = document.createElement('div');
  el.className = `toast ${type === 'ok' ? 'ok' : type === 'err' ? 'err' : type === 'warn' ? 'warn' : ''}`;
  const ic = type === 'ok' ? 'check' : type === 'err' || type === 'warn' ? 'info' : 'sparkle';
  el.innerHTML = `${icon(ic, 15)}<span>${esc(message)}</span>`;
  host.appendChild(el);
  const remove = () => {
    el.classList.add('out');
    setTimeout(() => el.remove(), 220);
  };
  el.addEventListener('click', remove);
  setTimeout(remove, ms);
}

// ------------------------------------------------------------------ modal infrastructure

const layer = () => document.getElementById('layer');

export function openModal(html, opts = {}) {
  const wrap = document.createElement('div');
  wrap.className = 'modal-backdrop';
  wrap.innerHTML = `<div class="modal ${opts.className || ''}" role="dialog" aria-modal="true">${html}</div>`;
  layer().appendChild(wrap);
  const modal = wrap.querySelector('.modal');
  wrap.addEventListener('mousedown', (e) => {
    if (e.target === wrap && opts.dismissable !== false) {
      closeModal(wrap);
      opts.onClose?.();
    }
  });
  wrap.querySelectorAll('[data-dismiss]').forEach((b) =>
    b.addEventListener('click', () => {
      closeModal(wrap);
      opts.onClose?.();
    })
  );
  // Only the top-most modal should react to clicks; close any modal stacked underneath.
  setTimeout(() => opts.onMount?.(modal, () => closeModal(wrap)), 0);
  return wrap;
}

export function closeModal(el) {
  if (!el) {
    closeTopModal();
    return;
  }
  el.remove();
}

export function closeTopModal() {
  const modals = layer()?.querySelectorAll('.modal-backdrop');
  if (modals && modals.length) {
    modals[modals.length - 1].remove();
    return true;
  }
  return false;
}

export function hasOpenModal() {
  return !!layer()?.querySelector('.modal-backdrop');
}

export function confirmDialog({ title, desc = '', okText = '确定', cancelText = '取消', danger = false }) {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v) => {
      if (done) return;
      done = true;
      resolve(v);
    };
    openModal(
      `<h2>${esc(title)}</h2>
       ${desc ? `<p class="modal-desc">${esc(desc)}</p>` : ''}
       <div class="modal-foot">
         <button class="btn ghost" data-role="cancel">${esc(cancelText)}</button>
         <button class="btn ${danger ? 'danger' : 'primary'}" data-role="ok">${esc(okText)}</button>
       </div>`,
      {
        onMount(modal, close) {
          modal.querySelector('[data-role="cancel"]').addEventListener('click', () => {
            finish(false);
            close();
          });
          modal.querySelector('[data-role="ok"]').addEventListener('click', () => {
            finish(true);
            close();
          });
          modal.querySelector('[data-role="ok"]').focus();
        },
        onClose: () => finish(false),
      }
    );
  });
}

export function promptDialog({ title, desc = '', value = '', placeholder = '', okText = '确定', maxLength = 60, multiline = false, mono = false }) {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v) => {
      if (done) return;
      done = true;
      resolve(v);
    };
    const field = multiline
      ? `<textarea class="textarea ${mono ? 'mono' : ''}" data-role="input" placeholder="${esc(placeholder)}" maxlength="${multiline === true ? 100000 : multiline}">${esc(value)}</textarea>`
      : `<input class="input" data-role="input" value="${esc(value)}" placeholder="${esc(placeholder)}" maxlength="${maxLength}" />`;
    openModal(
      `<h2>${esc(title)}</h2>
       ${desc ? `<p class="modal-desc">${esc(desc)}</p>` : ''}
       ${field}
       <div class="modal-foot">
         <button class="btn ghost" data-role="cancel">取消</button>
         <button class="btn primary" data-role="ok">${esc(okText)}</button>
       </div>`,
      {
        onMount(modal, close) {
          const input = modal.querySelector('[data-role="input"]');
          const submit = () => {
            const v = input.value.trim();
            if (!v) {
              input.focus();
              return;
            }
            finish(v);
            close();
          };
          modal.querySelector('[data-role="cancel"]').addEventListener('click', () => {
            finish(null);
            close();
          });
          modal.querySelector('[data-role="ok"]').addEventListener('click', submit);
          input.addEventListener('keydown', (e) => {
            if (e.key === 'Enter' && (!multiline || e.ctrlKey || e.metaKey)) {
              e.preventDefault();
              submit();
            }
          });
          input.focus();
          if (!multiline) input.select();
        },
        onClose: () => finish(null),
      }
    );
  });
}
