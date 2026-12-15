// Small helpers shared by the views. No framework: the window is a handful of nodes.

/** h('button.btn.btn--primary', { type: 'button', onclick }, 'Unlock') */
export function h(spec, props, ...kids) {
  const [tag, ...classes] = spec.split('.');
  const el = document.createElement(tag || 'div');
  if (classes.length) el.className = classes.join(' ');
  for (const [key, value] of Object.entries(props || {})) {
    if (value == null || value === false) continue;
    if (key.startsWith('on') && typeof value === 'function') el.addEventListener(key.slice(2), value);
    else el.setAttribute(key, value === true ? '' : String(value));
  }
  for (const kid of kids.flat()) {
    if (kid == null || kid === false) continue;
    el.append(kid.nodeType ? kid : document.createTextNode(String(kid)));
  }
  return el;
}

/** ClaudeDo runs on a Mac. */
export const MAC = /Mac/.test(navigator.platform || navigator.userAgent);

/**
 * One key as the settings keep it ("Win", "Alt", "K"), by the name it has on
 * this keyboard: on a Mac the Windows key is Cmd and Alt is Option. The
 * settings keep the Windows names on both, which the program reads on both.
 */
export function keyName(key) {
  if (!MAC) return key;
  if (/^win$/i.test(key)) return 'Cmd';
  if (/^alt$/i.test(key)) return 'Option';
  return key;
}

/** Keys as the settings keep them ("Ctrl+Win+K"), as they are called on this keyboard. */
export const keysName = (keys) => String(keys || '').split('+').map(keyName).join('+');

const SVG = 'http://www.w3.org/2000/svg';

/** svg('path', { d: 'M0 0h1v1z' }) */
export function svg(tag, attrs, ...kids) {
  const el = document.createElementNS(SVG, tag);
  for (const [key, value] of Object.entries(attrs || {})) el.setAttribute(key, String(value));
  el.append(...kids);
  return el;
}

const two = (n) => String(n).padStart(2, '0');
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const midnight = (ms) => { const d = new Date(ms); return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime(); };

/** 14:02 */
export function clock(ms) {
  const d = new Date(ms);
  return `${two(d.getHours())}:${two(d.getMinutes())}`;
}

/** Today, Yesterday, 3 Dec, 3 Dec 2025 */
export function dayName(ms, now = Date.now()) {
  const days = Math.round((midnight(now) - midnight(ms)) / 86400000);
  if (days <= 0) return 'Today';
  if (days === 1) return 'Yesterday';
  const d = new Date(ms);
  const year = d.getFullYear() === new Date(now).getFullYear() ? '' : ` ${d.getFullYear()}`;
  return `${d.getDate()} ${MONTHS[d.getMonth()]}${year}`;
}
