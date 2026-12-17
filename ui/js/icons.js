// The few line icons of the window, drawn on a 16 px grid.

import { svg } from './dom.js';

const SHAPES = {
  send: 'M8 12.75V3.5M3.75 7.5 8 3.25l4.25 4.25',
  back: 'M9.5 3.5 5 8l4.5 4.5',
  close: 'M4 4l8 8M12 4l-8 8',
  settings: 'M2.5 5h6m3 0h2m-11 6h2m3 0h6M8.5 5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0M4.5 11a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0',
  trash: 'M3 4.5h10M6.5 4.5V3h3v1.5M4.25 4.5l.5 8.25h6.5l.5-8.25M6.75 7v3.5M9.25 7v3.5',
  chevron: 'M6 4l4 4-4 4',
  // the vault: a key while it can be used, a padlock while it is locked
  key: 'M2.5 8a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0M7.5 8h6M11 8v2M13.5 8v2.5',
  lock: 'M4.5 7.5h7a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1M5.75 7.5V5.25a2.25 2.25 0 0 1 4.5 0V7.5',
  // talking instead of typing: a microphone, and a square while it listens
  mic: 'M8 2.25a2 2 0 0 1 2 2v3a2 2 0 0 1-4 0v-3a2 2 0 0 1 2-2M4.25 7.5a3.75 3.75 0 0 0 7.5 0M8 11.25v2.25',
  stop: 'M5.5 5.5h5v5h-5Z',
  // a step of connecting 1Password that is done
  check: 'M3.75 8.25 6.5 11l5.75-6',
  // a pinned task, and changing one
  pin: 'M5.75 2.5h4.5M6.5 2.5v3.75L4.5 9.25h7l-2-3V2.5M8 9.25v4.25',
  edit: 'M3 13l.5-2.75 7-7 2.25 2.25-7 7ZM9.25 4.5l2.25 2.25',
};

/** icon('send'): decoration only, so the button around it carries the name. */
export function icon(name, size = 16) {
  return svg('svg', {
    class: 'icon',
    viewBox: '0 0 16 16',
    width: size,
    height: size,
    fill: 'none',
    stroke: 'currentColor',
    'stroke-width': '1.5',
    'stroke-linecap': 'round',
    'stroke-linejoin': 'round',
    'aria-hidden': 'true',
  }, svg('path', { d: SHAPES[name] }));
}
