// Inline SVG icon set — a single cohesive rounded-line family (24px grid, 1.8px stroke,
// round caps) plus solid glyphs for transport controls. No external assets.

const P = {
  play: '<path d="M8 5.6c0-.95.99-1.53 1.8-1.06l9.65 5.86c.8.49.8 1.66 0 2.15L9.8 18.4c-.81.47-1.8-.11-1.8-1.06z" fill="currentColor" stroke="none"/>',
  pause: '<rect x="6.7" y="4.8" width="3.9" height="14.4" rx="1.5" fill="currentColor" stroke="none"/><rect x="13.4" y="4.8" width="3.9" height="14.4" rx="1.5" fill="currentColor" stroke="none"/>',
  prev: '<rect x="5" y="5.2" width="2.5" height="13.6" rx="1.25" fill="currentColor" stroke="none"/><path d="M19.6 6.4c0-.96-1.02-1.53-1.82-1.04l-8.4 5.1a1.22 1.22 0 0 0 0 2.08l8.4 5.1c.8.49 1.82-.08 1.82-1.04z" fill="currentColor" stroke="none"/>',
  next: '<rect x="16.5" y="5.2" width="2.5" height="13.6" rx="1.25" fill="currentColor" stroke="none"/><path d="M4.4 6.4c0-.96 1.02-1.53 1.82-1.04l8.4 5.1a1.22 1.22 0 0 1 0 2.08l-8.4 5.1c-.8.49-1.82-.08-1.82-1.04z" fill="currentColor" stroke="none"/>',
  order: '<path d="M4 6.5h9"/><path d="M4 12h9"/><path d="M4 17.5h6"/><path d="M17.6 8.8v9.6"/><path d="m14.4 15.4 3.2 3.2 3.2-3.2"/>',
  shuffle: '<path d="M3 7h2.4c1.8 0 3.4 1 4.3 2.5l3.6 5.8c.9 1.6 2.6 2.5 4.5 2.5H21"/><path d="M3 17h2.4c1.8 0 3.4-1 4.3-2.5l.6-1"/><path d="M13.7 9.8l.6-1c.9-1.2 2.5-1.8 4.3-1.8H21"/><path d="m18.4 4.4 2.8 2.6-2.8 2.6"/><path d="m18.4 14.4 2.8 2.6-2.8 2.6"/>',
  repeat: '<path d="M16.8 3.4 20 6.6l-3.2 3.2"/><path d="M20 6.6H8.2A4.2 4.2 0 0 0 4 10.8v1.4"/><path d="M7.2 20.6 4 17.4l3.2-3.2"/><path d="M4 17.4h11.8a4.2 4.2 0 0 0 4.2-4.2v-1.4"/>',
  heart: '<path d="M12 20.3 4.8 13.6C3.4 12.3 2.4 10.8 2.4 8.9 2.4 6.1 4.6 4 7.3 4c1.7 0 3.3.8 4.7 2.4C13.4 4.8 15 4 16.7 4c2.7 0 4.9 2.1 4.9 4.9 0 1.9-1 3.4-2.4 4.7z"/>',
  heartFilled: '<path d="M12 20.3 4.8 13.6C3.4 12.3 2.4 10.8 2.4 8.9 2.4 6.1 4.6 4 7.3 4c1.7 0 3.3.8 4.7 2.4C13.4 4.8 15 4 16.7 4c2.7 0 4.9 2.1 4.9 4.9 0 1.9-1 3.4-2.4 4.7z" fill="currentColor" stroke="none"/>',
  volume: '<path d="M11.4 5.2 7.2 8.7H4.5c-.7 0-1.3.6-1.3 1.3v4c0 .7.6 1.3 1.3 1.3h2.7l4.2 3.5c.6.5 1.6.1 1.6-.8V6c0-.9-1-1.3-1.6-.8z"/><path d="M16.2 8.8a4.6 4.6 0 0 1 0 6.4"/><path d="M19 6.2a8.6 8.6 0 0 1 0 11.6"/>',
  mute: '<path d="M11.4 5.2 7.2 8.7H4.5c-.7 0-1.3.6-1.3 1.3v4c0 .7.6 1.3 1.3 1.3h2.7l4.2 3.5c.6.5 1.6.1 1.6-.8V6c0-.9-1-1.3-1.6-.8z"/><path d="m16.4 9.6 5 4.8"/><path d="m21.4 9.6-5 4.8"/>',
  queue: '<path d="M4 6.5h10"/><path d="M4 12h10"/><path d="M4 17.5h6.5"/><path d="M15.2 12.4c0-.6.66-.97 1.17-.66l4.6 2.86c.5.31.5 1.04 0 1.35l-4.6 2.86c-.51.32-1.17-.06-1.17-.66z" fill="currentColor" stroke="none"/>',
  lyrics: '<rect x="9.2" y="3" width="5.6" height="10.4" rx="2.8"/><path d="M5.8 10.6a6.2 6.2 0 0 0 12.4 0"/><path d="M12 16.8v3.6"/><path d="M8.6 20.6h6.8"/>',
  search: '<circle cx="10.8" cy="10.8" r="6.6"/><path d="m15.8 15.8 4.7 4.7"/>',
  folder: '<path d="M3.2 7.4c0-1.3 1-2.4 2.4-2.4h3.2c.7 0 1.3.3 1.8.8l1.3 1.5h6.5c1.3 0 2.4 1 2.4 2.4v7c0 1.3-1 2.4-2.4 2.4H5.6a2.4 2.4 0 0 1-2.4-2.4z"/>',
  plus: '<path d="M12 5.2v13.6"/><path d="M5.2 12h13.6"/>',
  settings:
    '<path d="M12.2 2.4h-.4a2 2 0 0 0-2 2v.14a2 2 0 0 1-1 1.73l-.42.24a2 2 0 0 1-2 0l-.13-.07a2 2 0 0 0-2.72.73l-.22.38a2 2 0 0 0 .73 2.73l.13.08a2 2 0 0 1 1 1.74v.5a2 2 0 0 1-1 1.73l-.13.08a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.13-.08a2 2 0 0 1 2 0l.42.25a2 2 0 0 1 1 1.73v.15a2 2 0 0 0 2 2h.4a2 2 0 0 0 2-2v-.15a2 2 0 0 1 1-1.73l.42-.25a2 2 0 0 1 2 0l.13.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.13-.08a2 2 0 0 1-1-1.73v-.5a2 2 0 0 1 1-1.74l.13-.08a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.72-.73l-.13.07a2 2 0 0 1-2 0l-.42-.24a2 2 0 0 1-1-1.73v-.14a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>',
  doctor:
    '<path d="M20.4 8.7c0 4.6-8.4 10.7-8.4 10.7S3.6 13.3 3.6 8.7C3.6 6.1 5.7 4 8.3 4c1.6 0 2.9.7 3.7 1.9C12.8 4.7 14.1 4 15.7 4c2.6 0 4.7 2.1 4.7 4.7z"/><path d="M4.2 11.4h3l1.4-2.5 2.5 4.6 1.5-2.5h6.8"/>',
  disc: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3"/><circle cx="12" cy="12" r=".9" fill="currentColor" stroke="none"/>',
  user: '<circle cx="12" cy="8.2" r="3.9"/><path d="M4.6 20.2c1-4 3.9-6 7.4-6s6.4 2 7.4 6"/>',
  list: '<path d="M8.6 6h11.4"/><path d="M8.6 12h11.4"/><path d="M8.6 18h11.4"/><circle cx="4.2" cy="6" r="1.15" fill="currentColor" stroke="none"/><circle cx="4.2" cy="12" r="1.15" fill="currentColor" stroke="none"/><circle cx="4.2" cy="18" r="1.15" fill="currentColor" stroke="none"/>',
  tag: '<path d="M3.8 11V5.2c0-.8.6-1.4 1.4-1.4H11c.4 0 .8.1 1 .4l8 8c.6.6.6 1.5 0 2.1l-6.7 6.7c-.6.6-1.5.6-2.1 0l-8-8a1.4 1.4 0 0 1-.4-1z"/><circle cx="8.1" cy="8.1" r="1.4" fill="currentColor" stroke="none"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7.2v5l3.4 2"/>',
  trending: '<path d="M3.5 17 9 11.5l4 4 7.5-8"/><path d="M15.5 7.5H20V12"/>',
  gem: '<path d="M12 3.2 20.2 11 12 20.8 3.8 11z"/><path d="M3.8 11h16.4"/><path d="M12 3.2 9 11l3 9.8L15 11z"/>',
  chevronLeft: '<path d="M14.5 5.5 8 12l6.5 6.5"/>',
  chevronRight: '<path d="M9.5 5.5 16 12l-6.5 6.5"/>',
  chevronDown: '<path d="M5.5 9.5 12 16l6.5-6.5"/>',
  more: '<circle cx="5" cy="12" r="1.5" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.5" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.5" fill="currentColor" stroke="none"/>',
  x: '<path d="M6.2 6.2l11.6 11.6"/><path d="M17.8 6.2 6.2 17.8"/>',
  check: '<path d="m4.8 12.6 4.8 4.8 9.6-10.8"/>',
  edit: '<path d="M4.2 19.8h4.2L20 8.2a2 2 0 0 0 0-2.8l-1.4-1.4a2 2 0 0 0-2.8 0L4.2 15.6z"/><path d="m13.6 6.6 3.8 3.8"/>',
  trash: '<path d="M4 7h16"/><path d="M9.5 7V4.9h5V7"/><path d="M6.2 7l.9 11.7a1.7 1.7 0 0 0 1.7 1.6h6.4a1.7 1.7 0 0 0 1.7-1.6L17.8 7"/><path d="M10.1 11v5.4"/><path d="M13.9 11v5.4"/>',
  refresh: '<path d="M20 11a8 8 0 0 0-14.2-4.3L4 8.5"/><path d="M4 4v4.5h4.5"/><path d="M4 13a8 8 0 0 0 14.2 4.3L20 15.5"/><path d="M20 20v-4.5h-4.5"/>',
  import: '<path d="M12 4v11"/><path d="m7.5 10.5 4.5 4.5 4.5-4.5"/><path d="M4.2 19.6h15.6"/>',
  export: '<path d="M12 15V4"/><path d="m7.5 8.5 4.5-4.5 4.5 4.5"/><path d="M4.2 19.6h15.6"/>',
  fileText: '<path d="M6.2 3h7.6l4.2 4.2v13.6H6.2z"/><path d="M13.8 3v4.2h4.2"/><path d="M9.2 12h5.8"/><path d="M9.2 16h5.8"/>',
  clipboard: '<rect x="5" y="4.4" width="14" height="16.2" rx="2.2"/><path d="M9 4.4V3.2h6v1.2"/><path d="M9 10.4h6"/><path d="M9 14.4h4"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5.6"/><circle cx="12" cy="7.8" r=".95" fill="currentColor" stroke="none"/>',
  speaker: '<rect x="5" y="3" width="14" height="18" rx="2.6"/><circle cx="12" cy="14.2" r="3.5"/><circle cx="12" cy="7.4" r="1.1" fill="currentColor" stroke="none"/>',
  wave: '<path d="M3.6 10.2v3.6" stroke-width="2.1"/><path d="M7.8 7.2v9.6" stroke-width="2.1"/><path d="M12 4.6v14.8" stroke-width="2.1"/><path d="M16.2 8.2v7.6" stroke-width="2.1"/><path d="M20.4 10.2v3.6" stroke-width="2.1"/>',
  activity: '<path d="M2.6 12.4h3.6l2.3-6.6 4.1 12.4 2.7-8.2 1.6 2.4h4.5"/>',
  sparkle: '<path d="M11 3.4 12.9 8.6 18 10.5l-5.1 1.9L11 17.6l-1.9-5.2L4 10.5l5.1-1.9z"/><path d="m18.4 15 .7 1.9 1.9.7-1.9.7-.7 1.9-.7-1.9-1.9-.7 1.9-.7z"/>',
  up: '<path d="M12 19V5.4"/><path d="m6.2 11.2 5.8-5.8 5.8 5.8"/>',
  down: '<path d="M12 5v13.6"/><path d="m6.2 12.8 5.8 5.8 5.8-5.8"/>',
  wifi: '<path d="M2.5 9a14 14 0 0 1 19 0"/><path d="M5.8 12.5a9.4 9.4 0 0 1 12.4 0"/><path d="M9 15.8a5 5 0 0 1 6 0"/><circle cx="12" cy="19" r="1.05" fill="currentColor" stroke="none"/>',
  lock: '<rect x="5" y="10.4" width="14" height="10" rx="2.4"/><path d="M8.2 10.4V8a3.8 3.8 0 0 1 7.6 0v2.4"/>',
  grid: '<rect x="4" y="4" width="6.6" height="6.6" rx="1.9"/><rect x="13.4" y="4" width="6.6" height="6.6" rx="1.9"/><rect x="4" y="13.4" width="6.6" height="6.6" rx="1.9"/><rect x="13.4" y="13.4" width="6.6" height="6.6" rx="1.9"/>',
  compact: '<rect x="3.6" y="5" width="12.4" height="9.8" rx="2.2"/><rect x="8.4" y="9.4" width="12" height="9.6" rx="2.2" fill="var(--panel, #231b18)"/>',
  expand: '<path d="M9.2 4.4H4.4v4.8"/><path d="M14.8 19.6h4.8v-4.8"/><path d="m4.4 4.4 5.4 5.4"/><path d="m19.6 19.6-5.4-5.4"/>',
  image: '<rect x="3.6" y="5" width="16.8" height="14" rx="2.4"/><circle cx="8.6" cy="10" r="1.5"/><path d="m4.6 17 4.8-4.6 3.4 3.2 2.6-2.4 4.2 3.8"/>',
  tagEdit: '<path d="M4 7.4a2.2 2.2 0 0 1 2.2-2.2h6.2l4.6 4.6-6.2 6.2H8.4L4 11.8z"/><circle cx="8.3" cy="9.4" r="1.15" fill="currentColor" stroke="none"/><path d="m15.6 14.2 4.2-4.2a1.3 1.3 0 0 1 1.8 1.8l-4.2 4.2-2.5.6z"/>',
  winMin: '<path d="M5.5 12h13"/>',
  winMax: '<rect x="5" y="5" width="14" height="14" rx="1.8"/>',
  winRestore: '<rect x="4.5" y="8.5" width="11" height="11" rx="1.8"/><path d="M8.5 8.5V6.9a1.9 1.9 0 0 1 1.9-1.9h6.8A1.9 1.9 0 0 1 19.1 6.9v6.8a1.9 1.9 0 0 1-1.9 1.9h-1.7"/>',
  // --- dock / new settings icons
  key:
    '<circle cx="7.6" cy="15.8" r="4.2"/><path d="M10.7 12.9 19.4 4.2"/><path d="m16.2 7.4 2.8 2.8"/><path d="m18.8 4.8 2 2"/>',
  shield:
    '<path d="M12 3.2 19.6 6v5.6c0 4.4-3 7.6-7.6 9.2-4.6-1.6-7.6-4.8-7.6-9.2V6z"/><path d="m8.8 12.2 2.3 2.3 4.2-4.6"/>',
  palette:
    '<path d="M12 3a9 9 0 1 0 0 18c1.3 0 2.2-.9 2.2-2 0-.6-.2-1-.5-1.4-.3-.4-.5-.8-.5-1.3 0-1 .8-1.8 1.8-1.8h2.1A3.9 3.9 0 0 0 21 10.6C21 6.4 17 3 12 3z"/><circle cx="7.6" cy="11.2" r="1.15" fill="currentColor" stroke="none"/><circle cx="10.4" cy="7.5" r="1.15" fill="currentColor" stroke="none"/><circle cx="14.8" cy="7.3" r="1.15" fill="currentColor" stroke="none"/><circle cx="17.2" cy="11.2" r="1.15" fill="currentColor" stroke="none"/>',
  monitorLyrics:
    '<rect x="2.8" y="4.2" width="18.4" height="12.4" rx="2.4"/><path d="M8.2 20.2h7.6"/><path d="M12 16.6v3.6"/><path d="M7.4 8.2h9.2"/><path d="M7.4 11.8h5.6"/>',
  keyboard:
    '<rect x="2.8" y="6" width="18.4" height="12" rx="2.6"/><path d="M6.6 10h.01" stroke-width="2.2"/><path d="M10.2 10h.01" stroke-width="2.2"/><path d="M13.8 10h.01" stroke-width="2.2"/><path d="M17.4 10h.01" stroke-width="2.2"/><path d="M8 14h8"/>',
  sliders:
    '<path d="M5.4 4.2v5.4"/><path d="M5.4 14.4v5.4"/><path d="M12 4.2v9"/><path d="M12 18v1.8"/><path d="M18.6 4.2v1.8"/><path d="M18.6 10.8v9"/><circle cx="5.4" cy="12" r="2.2"/><circle cx="12" cy="15.6" r="2.2"/><circle cx="18.6" cy="8.4" r="2.2"/>',
};

export function icon(name, size = 20, cls = '') {
  const body = P[name] || P.disc;
  return `<svg class="ic ${cls}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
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

// Brand mark: the same amber vinyl record as the app icon (warm-dark squircle, grooves,
// soft sheen and a dark centre label with glowing equalizer bars), self-contained in 48x48.
export const GEM_SVG = `<svg viewBox="0 0 48 48" class="gem-svg" aria-hidden="true">
  <defs>
    <linearGradient id="gmv-bg" x1="0.2" y1="0" x2="0.8" y2="1"><stop offset="0" stop-color="#33221a"/><stop offset="0.46" stop-color="#1c130f"/><stop offset="1" stop-color="#110b09"/></linearGradient>
    <radialGradient id="gmv-glow" cx="0.5" cy="0.48" r="0.5"><stop offset="0" stop-color="#ff9e2e" stop-opacity="0.5"/><stop offset="0.55" stop-color="#f0821a" stop-opacity="0.16"/><stop offset="1" stop-color="#f0821a" stop-opacity="0"/></radialGradient>
    <linearGradient id="gmv-disc" x1="0.12" y1="0.06" x2="0.88" y2="0.94"><stop offset="0" stop-color="#ffd792"/><stop offset="0.26" stop-color="#f2a43c"/><stop offset="0.52" stop-color="#dc7f1c"/><stop offset="0.78" stop-color="#a85112"/><stop offset="1" stop-color="#692f0a"/></linearGradient>
    <linearGradient id="gmv-sheen" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fffaf0" stop-opacity="0.46"/><stop offset="1" stop-color="#fffaf0" stop-opacity="0"/></linearGradient>
    <linearGradient id="gmv-sheen2" x1="1" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#fff3dc" stop-opacity="0.3"/><stop offset="1" stop-color="#fff3dc" stop-opacity="0"/></linearGradient>
    <linearGradient id="gmv-bar" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe8b2"/><stop offset="1" stop-color="#ee9f32"/></linearGradient>
    <clipPath id="gmv-clip"><circle cx="24" cy="23.5" r="16.5"/></clipPath>
  </defs>
  <rect x="2" y="2" width="44" height="44" rx="10.6" fill="url(#gmv-bg)"/>
  <rect x="2.6" y="2.6" width="42.8" height="42.8" rx="10.2" fill="none" stroke="#ffd9a0" stroke-opacity="0.22" stroke-width="0.6"/>
  <circle cx="24" cy="23.5" r="18.5" fill="url(#gmv-glow)"/>
  <circle cx="24" cy="23.5" r="16.5" fill="url(#gmv-disc)"/>
  <g clip-path="url(#gmv-clip)">
    <ellipse cx="24" cy="23.5" rx="17" ry="5.6" transform="rotate(-38 24 23.5)" fill="url(#gmv-sheen)"/>
    <ellipse cx="24" cy="23.5" rx="17" ry="4.6" transform="rotate(52 24 23.5)" fill="url(#gmv-sheen2)"/>
    <circle cx="24" cy="23.5" r="14.1" fill="none" stroke="#5c2c06" stroke-opacity="0.3" stroke-width="0.34"/>
    <circle cx="24" cy="23.5" r="12.1" fill="none" stroke="#5c2c06" stroke-opacity="0.3" stroke-width="0.34"/>
    <circle cx="24" cy="23.5" r="10.1" fill="none" stroke="#5c2c06" stroke-opacity="0.28" stroke-width="0.34"/>
    <circle cx="24" cy="23.5" r="8.4" fill="none" stroke="#ffefd2" stroke-opacity="0.2" stroke-width="0.3"/>
  </g>
  <circle cx="24" cy="23.5" r="16.25" fill="none" stroke="#ffe6bc" stroke-opacity="0.42" stroke-width="0.5"/>
  <circle cx="24" cy="23.5" r="6.1" fill="#1a100b"/>
  <circle cx="24" cy="23.5" r="6.1" fill="none" stroke="#f2b055" stroke-opacity="0.55" stroke-width="0.42"/>
  <rect x="20.36" y="22.3" width="1.2" height="2.4" rx="0.6" fill="url(#gmv-bar)"/>
  <rect x="22.18" y="21.2" width="1.2" height="4.6" rx="0.6" fill="url(#gmv-bar)"/>
  <rect x="24" y="20.1" width="1.2" height="6.8" rx="0.6" fill="url(#gmv-bar)"/>
  <rect x="25.82" y="21.6" width="1.2" height="3.8" rx="0.6" fill="url(#gmv-bar)"/>
  <rect x="27.64" y="22.4" width="1.2" height="2.2" rx="0.6" fill="url(#gmv-bar)"/>
</svg>`;
