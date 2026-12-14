// The title: "Claude Do" set in UG Fortress, a TheDraw font from the DOS art
// scene, with its two blues turned into tones of the chosen theme (themes.js).
// In the original every cell is one character in an ink on black. Here each
// cell becomes rectangles, so the art needs no font and stays sharp: one cell
// is always a whole number of screen pixels wide. Each ink runs from a lighter
// tone at the top to a deeper one at the bottom, as if lit from above.

import { h, svg } from './dom.js';
import { TEXT, INK, INKS, COVER } from './wordmark-art.js';

const COLS = TEXT[0].length;
const ROWS = TEXT.length;
// The widest the title gets, in CSS pixels.
const WIDEST = 430;

const tone = (name) => `var(--mark-${name})`;

// The four quarters of one cell (top left, top right, bottom left, bottom
// right), each as a paint or nothing: an ink, or an ink and how much of the
// cell it covers. A shade character is drawn as a mix of its ink and what is
// behind it: at this size its dots would blur into that anyway.
function quarters(ch, ink) {
  const over = INKS[ink];
  if (ch in COVER) {
    const mix = `mark-${over}-${COVER[ch]}`;
    return [mix, mix, mix, mix];
  }
  const solid = `mark-${over}`;
  switch (ch) {
    case '█': return [solid, solid, solid, solid];
    case '▀': return [solid, solid, null, null];
    case '▄': return [null, null, solid, solid];
    case '▌': return [solid, null, solid, null];
    default: return [null, null, null, null];
  }
}

// The whole title as a grid of half cells: two per cell each way.
const GRID = Array.from({ length: ROWS * 2 }, () => new Array(COLS * 2).fill(null));
for (let r = 0; r < ROWS; r += 1) {
  for (let c = 0; c < COLS; c += 1) {
    const [tl, tr, bl, br] = quarters(TEXT[r][c], Number(INK[r][c]));
    GRID[r * 2][c * 2] = tl;
    GRID[r * 2][c * 2 + 1] = tr;
    GRID[r * 2 + 1][c * 2] = bl;
    GRID[r * 2 + 1][c * 2 + 1] = br;
  }
}

// One path per colour, each a list of rectangles, for cells `wide` screen
// pixels wide and twice as tall. An odd width cannot be halved: the left half
// then gets the extra pixel, so a right half and a left half side by side are
// still exactly one cell wide.
function outlines(wide) {
  const left = Math.ceil(wide / 2);
  const edge = (half) => (half >> 1) * wide + (half & 1 ? left : 0);
  const paths = new Map();
  GRID.forEach((line, row) => {
    let from = 0;
    for (let half = 1; half <= line.length; half += 1) {
      if (line[half] === line[from]) continue;
      if (line[from]) {
        const run = `M${edge(from)} ${row * wide}H${edge(half)}v${wide}H${edge(from)}z`;
        paths.set(line[from], (paths.get(line[from]) ?? '') + run);
      }
      from = half;
    }
  });
  return paths;
}

let made = null;

/** The title as a node. There is only ever one: asking again gives the same. */
export function wordmark() {
  if (made) return made;

  const art = svg('svg', { 'shape-rendering': 'crispEdges', 'aria-hidden': 'true' });
  // One gradient per paint, from top to bottom. Its colours are the theme's
  // CSS variables, so the title changes with the theme by itself.
  const paints = svg('defs', {});
  art.append(paints);
  const shapes = new Map();
  for (const paint of outlines(2).keys()) {
    const [, ink, cover] = paint.split('-');
    const sheen = svg('linearGradient', { id: paint, x1: '0', y1: '0', x2: '0', y2: '1' });
    for (const [at, end] of [['0', 'lit'], ['0.55', ''], ['1', 'shade']]) {
      const stop = svg('stop', { offset: at });
      const colour = tone(end ? `${ink}-${end}` : ink);
      stop.style.stopColor = cover ? `color-mix(in srgb, ${colour} ${cover}%, ${tone('none')})` : colour;
      sheen.append(stop);
    }
    paints.append(sheen);
    const shape = svg('path', {});
    shape.style.fill = `url(#${paint})`;
    shapes.set(paint, shape);
    art.append(shape);
  }

  // The ruler is as wide as the room the title has and has no height of its
  // own. It is what gets watched: fitting changes the title, never the ruler.
  const ruler = h('span.mark__ruler', { 'aria-hidden': 'true' });
  made = h('div.mark', { role: 'img', 'aria-label': 'ClaudeDo' }, ruler, art);

  let drawn = 0;
  const fit = () => {
    const room = Math.min(ruler.getBoundingClientRect().width, WIDEST);
    if (!room) return;
    const ratio = window.devicePixelRatio || 1;
    const wide = Math.max(1, Math.floor((room * ratio) / COLS));
    if (wide !== drawn) {
      drawn = wide;
      art.setAttribute('viewBox', `0 0 ${COLS * wide} ${ROWS * 2 * wide}`);
      for (const [paint, d] of outlines(wide)) shapes.get(paint).setAttribute('d', d);
    }
    art.style.width = `${(COLS * wide) / ratio}px`;
    art.style.height = `${(ROWS * 2 * wide) / ratio}px`;
  };

  new ResizeObserver(fit).observe(ruler);

  // Another screen can have another scale while the window keeps its size.
  const watchScale = () => {
    matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`)
      .addEventListener('change', () => { fit(); watchScale(); }, { once: true });
  };
  watchScale();

  return made;
}
