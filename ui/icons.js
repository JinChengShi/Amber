// Inline SVG icon set (24px grid, 1.6px stroke, round caps) — no external assets.

const P = {
  play: '<path d="M8 5.2v13.6a.6.6 0 0 0 .92.5l10.4-6.8a.6.6 0 0 0 0-1L8.92 4.7A.6.6 0 0 0 8 5.2z" fill="currentColor" stroke="none"/>',
  pause: '<rect x="6.5" y="5" width="3.6" height="14" rx="1.2" fill="currentColor" stroke="none"/><rect x="13.9" y="5" width="3.6" height="14" rx="1.2" fill="currentColor" stroke="none"/>',
  prev: '<path d="M6 5v14" stroke-width="2"/><path d="M19.5 5.8v12.4a.6.6 0 0 1-.94.5L9.4 12.5a.6.6 0 0 1 0-1l9.16-6.2a.6.6 0 0 1 .94.5z" fill="currentColor" stroke="none"/>',
  next: '<path d="M18 5v14" stroke-width="2"/><path d="M4.5 5.8v12.4a.6.6 0 0 0 .94.5l9.16-6.2a.6.6 0 0 0 0-1L5.44 5.3a.6.6 0 0 0-.94.5z" fill="currentColor" stroke="none"/>',
  order: '<path d="M4 6h12"/><path d="M4 12h12"/><path d="M4 18h7"/><path d="M14.5 15.5 18 19l-3.5 3.5"/>',
  shuffle: '<path d="M17 3.5h4v4"/><path d="M4 20 20.5 3.5"/><path d="M20.5 16.5v4h-4"/><path d="M14.8 14.8l5.7 5.7"/><path d="M4 4l4.8 4.8"/>',
  repeat: '<path d="M17 2.5l3.5 3.5L17 9.5"/><path d="M3.5 11.5V11a4 4 0 0 1 4-4h13"/><path d="M7 21.5 3.5 18 7 14.5"/><path d="M20.5 12.5V13a4 4 0 0 1-4 4h-13"/>',
  heart: '<path d="M12 20.3s-7.3-4.5-9.1-9C1.6 8 3.7 4.7 7 4.7c2 0 3.6 1 5 2.8 1.4-1.8 3-2.8 5-2.8 3.3 0 5.4 3.3 4.1 6.6-1.8 4.5-9.1 9-9.1 9z"/>',
  heartFilled: '<path d="M12 20.3s-7.3-4.5-9.1-9C1.6 8 3.7 4.7 7 4.7c2 0 3.6 1 5 2.8 1.4-1.8 3-2.8 5-2.8 3.3 0 5.4 3.3 4.1 6.6-1.8 4.5-9.1 9-9.1 9z" fill="currentColor" stroke="none"/>',
  volume: '<path d="M4 9.5v5h3.6L12 18.5v-13L7.6 9.5z"/><path d="M15.5 8.6a5 5 0 0 1 0 6.8"/><path d="M18.2 6a9 9 0 0 1 0 12"/>',
  mute: '<path d="M4 9.5v5h3.6L12 18.5v-13L7.6 9.5z"/><path d="M16 9.5l5 5"/><path d="M21 9.5l-5 5"/>',
  queue: '<path d="M4 6.5h11"/><path d="M4 11.5h11"/><path d="M4 16.5h7"/><path d="M15.5 13.2v6.6l5.5-3.3z" fill="currentColor" stroke="none"/>',
  lyrics: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0"/><path d="M12 17.5V21"/><path d="M8.5 21h7"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.3-4.3"/>',
  folder: '<path d="M3 7.2A2.2 2.2 0 0 1 5.2 5h3.6l2 2.4h8A2.2 2.2 0 0 1 21 9.6v7.2a2.2 2.2 0 0 1-2.2 2.2H5.2A2.2 2.2 0 0 1 3 16.8z"/>',
  plus: '<path d="M12 5v14"/><path d="M5 12h14"/>',
  settings: '<path d="M4 6.5h9"/><circle cx="16.5" cy="6.5" r="2.3"/><path d="M20 12h-9"/><circle cx="10.5" cy="12" r="2.3"/><path d="M4 17.5h9"/><circle cx="16.5" cy="17.5" r="2.3"/>',
  doctor: '<path d="M12 20.3s-7.3-4.5-9.1-9C1.6 8 3.7 4.7 7 4.7c2 0 3.6 1 5 2.8 1.4-1.8 3-2.8 5-2.8 3.3 0 5.4 3.3 4.1 6.6-1.8 4.5-9.1 9-9.1 9z"/><path d="M4.5 12h3.2l1.5-2.6L12 14l1.6-2.6h5.6"/>',
  disc: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3.2"/><circle cx="12" cy="12" r="0.6" fill="currentColor"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4.5 20.5c.8-4 3.7-6 7.5-6s6.7 2 7.5 6"/>',
  list: '<path d="M8 6.5h12"/><path d="M8 12h12"/><path d="M8 17.5h12"/><circle cx="4.2" cy="6.5" r="1" fill="currentColor" stroke="none"/><circle cx="4.2" cy="12" r="1" fill="currentColor" stroke="none"/><circle cx="4.2" cy="17.5" r="1" fill="currentColor" stroke="none"/>',
  tag: '<path d="M3.5 11.2V4.8a1.3 1.3 0 0 1 1.3-1.3h6.4a1.3 1.3 0 0 1 .9.4l8.2 8.2a1.3 1.3 0 0 1 0 1.8l-6.4 6.4a1.3 1.3 0 0 1-1.8 0L4 12.1a1.3 1.3 0 0 1-.5-.9z"/><circle cx="8" cy="8" r="1.3" fill="currentColor" stroke="none"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5.2l3.4 2"/>',
  trending: '<path d="M3.5 17L9 11.5l4 4 7.5-8"/><path d="M15 7.5h5.5V13"/>',
  gem: '<path d="M12 2.8l5.6 7.1L21 12.2 12 21.2 3 12.2l3.4-2.3z"/><path d="M3 12.2h18"/><path d="M12 2.8l-3.4 9.4L12 21.2l3.4-9z"/>',
  chevronLeft: '<path d="M14.5 5.5 8 12l6.5 6.5"/>',
  chevronRight: '<path d="M9.5 5.5 16 12l-6.5 6.5"/>',
  chevronDown: '<path d="M5.5 9.5 12 16l6.5-6.5"/>',
  more: '<circle cx="5" cy="12" r="1.5" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.5" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.5" fill="currentColor" stroke="none"/>',
  x: '<path d="M6 6l12 12"/><path d="M18 6 6 18"/>',
  check: '<path d="M4.5 12.5 9.5 17.5 19.5 6.5"/>',
  edit: '<path d="M4 20h4.2L20 8.2a2 2 0 0 0 0-2.8l-1.4-1.4a2 2 0 0 0-2.8 0L4 15.8z"/><path d="M13.5 6.5l4 4"/>',
  trash: '<path d="M4 7h16"/><path d="M9.5 7V4.8h5V7"/><path d="M6 7l1 12.2a1.6 1.6 0 0 0 1.6 1.3h6.8a1.6 1.6 0 0 0 1.6-1.3L18 7"/><path d="M10 11v5.5"/><path d="M14 11v5.5"/>',
  refresh: '<path d="M20 11a8 8 0 0 0-14.3-4.2L4 8.5"/><path d="M4 4v4.5h4.5"/><path d="M4 13a8 8 0 0 0 14.3 4.2L20 15.5"/><path d="M20 20v-4.5h-4.5"/>',
  import: '<path d="M12 4v11"/><path d="M7.5 10.5 12 15l4.5-4.5"/><path d="M4 19.5h16"/>',
  export: '<path d="M12 15V4"/><path d="M7.5 8.5 12 4l4.5 4.5"/><path d="M4 19.5h16"/>',
  fileText: '<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/><path d="M9 12h6"/><path d="M9 16h6"/>',
  clipboard: '<rect x="5" y="4.5" width="14" height="16" rx="2"/><path d="M9 4.5V3.2h6v1.3"/><path d="M9 10.5h6"/><path d="M9 14.5h4"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5"/><circle cx="12" cy="7.8" r="0.9" fill="currentColor" stroke="none"/>',
  speaker: '<rect x="5" y="3" width="14" height="18" rx="2.5"/><circle cx="12" cy="14" r="3.6"/><circle cx="12" cy="7.2" r="1" fill="currentColor" stroke="none"/>',
  wave: '<path d="M3 12h2"/><path d="M7 8v8"/><path d="M11 4.5v15"/><path d="M15 9v6"/><path d="M19 6.5v11"/><path d="M21.5 11v2"/>',
  sparkle: '<path d="M12 3l1.8 5.4L19 10l-5.2 1.6L12 17l-1.8-5.4L5 10l5.2-1.6z"/><path d="M18.5 15.5l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8z"/>',
  up: '<path d="M12 19V5"/><path d="M6 11l6-6 6 6"/>',
  down: '<path d="M12 5v14"/><path d="M6 13l6 6 6-6"/>',
  wifi: '<path d="M2.5 9a14 14 0 0 1 19 0"/><path d="M5.8 12.5a9.4 9.4 0 0 1 12.4 0"/><path d="M9 15.8a5 5 0 0 1 6 0"/><circle cx="12" cy="19" r="1" fill="currentColor" stroke="none"/>',
  lock: '<rect x="5" y="10.5" width="14" height="10" rx="2"/><path d="M8.2 10.5V8a3.8 3.8 0 0 1 7.6 0v2.5"/>',
  grid: '<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>',
  compact: '<rect x="3.5" y="5" width="12" height="9.5" rx="2"/><rect x="8.5" y="9.5" width="12" height="9.5" rx="2"/>',
  expand: '<path d="M9 4H4v5"/><path d="M15 20h5v-5"/><path d="M4 4l5.5 5.5"/><path d="M20 20l-5.5-5.5"/>',
  image: '<rect x="3.5" y="5" width="17" height="14" rx="2"/><circle cx="8.5" cy="10" r="1.5"/><path d="M4.5 17l4.8-4.6 3.4 3.2 2.6-2.4 4.2 3.8"/>',
  tagEdit: '<path d="M4 7.2a2 2 0 0 1 2-2h6.3l4.7 4.7-6.3 6.3H8.4L4 11.9z"/><circle cx="8.3" cy="9.3" r="1.1" fill="currentColor" stroke="none"/><path d="M15.6 14.1l4.2-4.2a1.25 1.25 0 0 1 1.8 1.8l-4.2 4.2-2.4.6z"/>',
  winMin: '<path d="M5 12h14"/>',
  winMax: '<rect x="5" y="5" width="14" height="14" rx="1.6"/>',
  winRestore: '<rect x="4.5" y="8.5" width="11" height="11" rx="1.6"/><path d="M8.5 8.5V6.8A1.8 1.8 0 0 1 10.3 5h6.9A1.8 1.8 0 0 1 19 6.8v6.9a1.8 1.8 0 0 1-1.8 1.8h-1.7"/>',
};

export function icon(name, size = 20, cls = '') {
  const body = P[name] || P.disc;
  return `<svg class="ic ${cls}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
}

// Gold effect icons (44px grid) for the sound-effect picker, echoing the reference layout.
// Most paths paint with the shared `#fxGold` gradient defined in index.html; fx_off adapts to text color.
const FX_P = {
  fx_off:
    '<circle cx="12" cy="12" r="8.4" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M8.6 10.2v3.6M11.6 8.2v7.6M14.6 10.6v2.8M17 11.4v1.2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" opacity=".8"/>',
  '3d_plus':
    '<path d="M12 2.8c5 0 8.9 3.7 8.9 8.4 0 4.4-3.3 7.9-7.7 7.9-3.4 0-6.1-2.3-6.1-5.5 0-2.5 1.9-4.4 4.3-4.4 1.8 0 3.2 1.2 3.2 2.9 0 1.3-1 2.3-2.3 2.3-1 0-1.8-.7-1.8-1.7" fill="none" stroke="url(#fxGold)" stroke-width="2.1" stroke-linecap="round"/>',
  viper:
    '<path d="M12 2.6 18.8 9.2 12 21.4 5.2 9.2z" fill="url(#fxGold)"/><path d="M5.2 9.2h13.6M12 2.6 9.2 9.2l2.8 12.2 2.8-12.2z" fill="none" stroke="#23160f" stroke-opacity=".5" stroke-width=".9"/><path d="M3.8 3.2l.7 1.7 1.7.7-1.7.7-.7 1.7-.7-1.7-1.7-.7 1.7-.7z" fill="url(#fxGold)"/><circle cx="20.5" cy="4.6" r="1.05" fill="url(#fxGold)"/><circle cx="20.2" cy="9.2" r=".65" fill="url(#fxGold)"/>',
  '3d':
    '<circle cx="12" cy="8.2" r="3.2" fill="url(#fxGold)"/><path d="M6.2 20.2c.8-3.8 3.1-5.8 5.8-5.8s5 2 5.8 5.8z" fill="url(#fxGold)"/><path d="M4.2 12V9.4a7.8 7.8 0 0 1 15.6 0V12" fill="none" stroke="url(#fxGold)" stroke-width="2.2" stroke-linecap="round"/><rect x="2.4" y="10.4" width="3.4" height="5.4" rx="1.7" fill="url(#fxGold)"/><rect x="18.2" y="10.4" width="3.4" height="5.4" rx="1.7" fill="url(#fxGold)"/><path d="M20 15.8c0 1.7-1.4 2.8-3.2 3.1" fill="none" stroke="url(#fxGold)" stroke-width="1.6" stroke-linecap="round"/>',
  surround:
    '<path d="M12 3a9 9 0 1 0 9 9" fill="none" stroke="url(#fxGold)" stroke-width="2.5" stroke-linecap="round"/><path d="M12 6.6a5.4 5.4 0 1 1-5.4 5.4" fill="none" stroke="url(#fxGold)" stroke-width="2" stroke-linecap="round" opacity=".9"/><circle cx="12" cy="12" r="1.9" fill="url(#fxGold)"/>',
  hifi_live:
    '<path d="M6.4 11.2V8.6A2.6 2.6 0 0 1 9 6h6a2.6 2.6 0 0 1 2.6 2.6v2.6" fill="none" stroke="url(#fxGold)" stroke-width="2.2" stroke-linecap="round"/><path d="M4.4 11.6a1.9 1.9 0 0 1 3.8 0v3h7.6v-3a1.9 1.9 0 0 1 3.8 0v4.6a2.6 2.6 0 0 1-2.6 2.6H7a2.6 2.6 0 0 1-2.6-2.6z" fill="url(#fxGold)"/><path d="M7.4 19.8v1.4M16.6 19.8v1.4" stroke="url(#fxGold)" stroke-width="2" stroke-linecap="round"/><path d="M1.8 8.2c1-.9 2.2-.9 3.2 0M19 8.2c1-.9 2.2-.9 3.2 0" fill="none" stroke="url(#fxGold)" stroke-width="1.5" stroke-linecap="round"/>',
  concert:
    '<rect x="4.2" y="3.6" width="15.6" height="11" rx="2.2" fill="url(#fxGold)"/><circle cx="8.6" cy="9" r="2.1" fill="#23160f"/><circle cx="8.6" cy="9" r=".8" fill="url(#fxGold)"/><circle cx="15.4" cy="9" r="2.1" fill="#23160f"/><circle cx="15.4" cy="9" r=".8" fill="url(#fxGold)"/><path d="M6.6 14.6h10.8l1.8 3.6H4.8z" fill="url(#fxGold)"/><path d="M2.6 20.8h18.8" stroke="url(#fxGold)" stroke-width="2.1" stroke-linecap="round"/>',
  classical:
    '<circle cx="12" cy="12" r="9.2" fill="none" stroke="url(#fxGold)" stroke-width="1.3" opacity=".55"/><path d="M14.6 9.6 20.6 3.6" stroke="url(#fxGold)" stroke-width="2.6" stroke-linecap="round"/><path d="M18.6 2.2l3.2 3.2" stroke="url(#fxGold)" stroke-width="2.2" stroke-linecap="round"/><ellipse cx="10.8" cy="13.4" rx="5.2" ry="4.1" transform="rotate(-38 10.8 13.4)" fill="url(#fxGold)"/><circle cx="10.6" cy="13.6" r="1.5" fill="#23160f"/>',
  vocal:
    '<path d="M3.2 6.2a9.4 9.4 0 0 0 2.8 12.4" fill="none" stroke="url(#fxGold)" stroke-width="1.5" stroke-linecap="round" opacity=".65"/><path d="M20.8 6.2a9.4 9.4 0 0 1-2.8 12.4" fill="none" stroke="url(#fxGold)" stroke-width="1.5" stroke-linecap="round" opacity=".65"/><rect x="9" y="2.6" width="6" height="10.4" rx="3" fill="url(#fxGold)"/><path d="M6.2 10.6a5.8 5.8 0 0 0 11.6 0" fill="none" stroke="url(#fxGold)" stroke-width="2" stroke-linecap="round"/><path d="M12 16.6v3.2" stroke="url(#fxGold)" stroke-width="2"/><path d="M8.2 21.4h7.6" stroke="url(#fxGold)" stroke-width="2" stroke-linecap="round"/><path d="M9.6 6.2h4.8M9.6 8.6h4.8" stroke="#23160f" stroke-opacity=".45" stroke-width=".9"/>',
  panorama:
    '<path d="M4.2 13.6v-2.2a7.8 7.8 0 0 1 15.6 0v2.2" fill="none" stroke="url(#fxGold)" stroke-width="2.3" stroke-linecap="round"/><rect x="2.2" y="11.6" width="4.2" height="7.4" rx="2.1" fill="url(#fxGold)"/><rect x="17.6" y="11.6" width="4.2" height="7.4" rx="2.1" fill="url(#fxGold)"/><path d="M12 8.8a4.4 4.4 0 1 0 0 8.8" fill="none" stroke="url(#fxGold)" stroke-width="1.8" stroke-linecap="round"/><circle cx="12" cy="13.2" r="1.7" fill="url(#fxGold)"/>',
  rotate:
    '<circle cx="12" cy="12" r="2.2" fill="url(#fxGold)"/><ellipse cx="12" cy="12" rx="9.6" ry="3.9" fill="none" stroke="url(#fxGold)" stroke-width="1.7" transform="rotate(-28 12 12)"/><ellipse cx="12" cy="12" rx="9.6" ry="3.9" fill="none" stroke="url(#fxGold)" stroke-width="1.7" transform="rotate(32 12 12)"/><ellipse cx="12" cy="12" rx="9.6" ry="3.9" fill="none" stroke="url(#fxGold)" stroke-width="1.3" opacity=".7" transform="rotate(90 12 12)"/>',
  surround3d:
    '<circle cx="12" cy="12" r="7" fill="none" stroke="url(#fxGold)" stroke-width="2.2"/><ellipse cx="12" cy="12" rx="10.2" ry="3.7" fill="none" stroke="url(#fxGold)" stroke-width="1.7" transform="rotate(45 12 12)"/><ellipse cx="12" cy="12" rx="10.2" ry="3.7" fill="none" stroke="url(#fxGold)" stroke-width="1.7" transform="rotate(-45 12 12)"/><path d="M19.6 3.4l.7 1.7 1.7.7-1.7.7-.7 1.7-.7-1.7-1.7-.7 1.7-.7z" fill="url(#fxGold)"/>',
  spatial:
    '<circle cx="12" cy="8.8" r="2.8" fill="url(#fxGold)"/><path d="M7 19.4c.9-3.3 2.7-5 5-5s4.1 1.7 5 5z" fill="url(#fxGold)"/><path d="M5.6 8.6a6.8 6.8 0 0 1 2.9-4.9M18.4 8.6a6.8 6.8 0 0 0-2.9-4.9" fill="none" stroke="url(#fxGold)" stroke-width="1.8" stroke-linecap="round"/><path d="M3.2 9.6a9.2 9.2 0 0 1 3.4-6.6M20.8 9.6a9.2 9.2 0 0 0-3.4-6.6" fill="none" stroke="url(#fxGold)" stroke-width="1.4" stroke-linecap="round" opacity=".7"/><path d="M3.4 19.6h17.2" stroke="url(#fxGold)" stroke-width="2" stroke-linecap="round"/><path d="M6.4 22.2h11.2" stroke="url(#fxGold)" stroke-width="1.4" stroke-linecap="round" opacity=".6"/>',
  bass:
    '<rect x="8.2" y="2.4" width="7.6" height="15.2" rx="2.3" fill="url(#fxGold)"/><circle cx="12" cy="12.8" r="2.6" fill="#23160f"/><circle cx="12" cy="12.8" r=".95" fill="url(#fxGold)"/><circle cx="12" cy="6" r="1.05" fill="#23160f"/><path d="M3 18.6c3 0 4.4-2.2 9-2.2s6 2.2 9 2.2" fill="none" stroke="url(#fxGold)" stroke-width="2" stroke-linecap="round"/><path d="M2.6 22.2c3.4 0 5-2 9.4-2s6 2 9.4 2" fill="none" stroke="url(#fxGold)" stroke-width="1.5" stroke-linecap="round" opacity=".65"/>',
  vinyl:
    '<circle cx="12" cy="12" r="9.2" fill="url(#fxGold)"/><circle cx="12" cy="12" r="7.4" fill="none" stroke="#23160f" stroke-opacity=".3" stroke-width=".8"/><circle cx="12" cy="12" r="5.6" fill="none" stroke="#23160f" stroke-opacity=".32" stroke-width="1"/><circle cx="12" cy="12" r="3.2" fill="#23160f"/><circle cx="12" cy="12" r="1.1" fill="url(#fxGold)"/><path d="M12 2.8a9.2 9.2 0 0 1 7.8 4.4" fill="none" stroke="#fff" stroke-opacity=".4" stroke-width=".9"/>',
  virtual:
    '<circle cx="12" cy="12" r="9" fill="none" stroke="url(#fxGold)" stroke-width="1.5" opacity=".6"/><path d="M6.2 14.8c3.2-.2 5.3-1.9 6.9-4.4.8-1.2 2.1-2.5 3.8-2.9-.2 1.5-.6 2.5-1.5 3.4 1.6.2 2.9 0 4.2-1.1-.3 1.7-1.3 2.9-2.9 3.6-2 .8-4.2 1-6.4.6l-2.8 3.1c-.6.7-1.8.3-1.5-.6z" fill="url(#fxGold)"/><circle cx="15.1" cy="9.9" r=".55" fill="#23160f"/>',
};

export function fxIcon(name, size = 46) {
  const body = FX_P[name] || FX_P.fx_off;
  return `<svg class="fx-ic" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" aria-hidden="true">${body}</svg>`;
}

export const GEM_SVG = `<svg viewBox="0 0 48 48" class="gem-svg" aria-hidden="true">
  <defs>
    <linearGradient id="g1" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#FFE3B8"/><stop offset="1" stop-color="#E8A33D"/></linearGradient>
    <linearGradient id="g2" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#E8A33D"/><stop offset="1" stop-color="#A9631D"/></linearGradient>
    <linearGradient id="g3" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#B8742A"/><stop offset="1" stop-color="#7E4614"/></linearGradient>
  </defs>
  <path d="M24 3 34.6 16.5 43 22 24 45 5 22l8.4-5.5z" fill="url(#g2)"/>
  <path d="M24 3 14.2 16.5 24 25 33.8 16.5z" fill="url(#g1)"/>
  <path d="M5 22l9.2-5.5L24 25 12 45z" fill="#D99435"/>
  <path d="M43 22l-9.2-5.5L24 25l12 20z" fill="url(#g3)"/>
  <path d="M14.2 16.5 24 3l9.8 13.5L24 25z" fill="url(#g1)" opacity=".9"/>
  <path d="M5 22h38" stroke="#FFE9C9" stroke-opacity=".35" stroke-width=".8"/>
  <path d="M14.2 16.5 24 25l9.8-8.5" stroke="#FFE9C9" stroke-opacity=".35" stroke-width=".8" fill="none"/>
</svg>`;
