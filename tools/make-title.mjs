// Draws the title of the window as an SVG picture, for places that show
// pictures and no fonts of their own, such as a README. It is the same art
// (ui/js/wordmark-art.js) in the same tones of a theme (ui/js/themes.js) and
// lit the same way as in the window (ui/js/wordmark.js), on a dark panel so
// it reads on a light page as well as on a dark one.
//
//   node tools/make-title.mjs <out.svg> [theme]
//
// The theme is one of the names in themes.js or a colour as #rrggbb; violet when left out.

import { writeFileSync } from 'node:fs';
import { TEXT, INK, INKS, COVER } from '../ui/js/wordmark-art.js';
import { NAMED, FIRST, hexOf, theme } from '../ui/js/themes.js';

const [, , out, name = FIRST] = process.argv;
if (!out || (hexOf(name) !== name && !Object.hasOwn(NAMED, name))) {
  console.error(`usage: node tools/make-title.mjs <out.svg> [${Object.keys(NAMED).join('|')}|#rrggbb]`);
  process.exit(2);
}
const look = theme(name);
const tones = look.tones;

// The inks of the title as in app.css (.mark): each lit at the top and in
// shade at the bottom.
const INKED = {
  deep: { lit: tones[3], mid: tones[2], shade: tones[1] },
  bright: { lit: tones[7], mid: tones[5], shade: tones[4] },
};

// A shade character is its ink mixed with what is behind it.
function mix(hex, cover, under) {
  const rgb = (h) => [1, 3, 5].map((at) => parseInt(h.slice(at, at + 2), 16));
  const [a, b] = [rgb(hex), rgb(under)];
  return '#' + a.map((v, i) => Math.round((v * cover + b[i] * (100 - cover)) / 100).toString(16).padStart(2, '0')).join('');
}

function quarters(ch, ink) {
  const over = INKS[ink];
  if (ch in COVER) {
    const paint = `${over}-${COVER[ch]}`;
    return [paint, paint, paint, paint];
  }
  switch (ch) {
    case '█': return [over, over, over, over];
    case '▀': return [over, over, null, null];
    case '▄': return [null, null, over, over];
    case '▌': return [over, null, over, null];
    default: return [null, null, null, null];
  }
}

const COLS = TEXT[0].length;
const ROWS = TEXT.length;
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

// One path per paint, made of runs of half cells. A half cell is HX wide and
// HY tall, so a whole cell is twice as tall as it is wide, as on a text screen.
const HX = 4;
const HY = 8;
const PAD_X = 48;
const PAD_Y = 36;
const paths = new Map();
GRID.forEach((line, row) => {
  let from = 0;
  for (let half = 1; half <= line.length; half += 1) {
    if (line[half] === line[from]) continue;
    if (line[from]) {
      const run = `M${PAD_X + from * HX} ${PAD_Y + row * HY}h${(half - from) * HX}v${HY}h${-(half - from) * HX}z`;
      paths.set(line[from], (paths.get(line[from]) ?? '') + run);
    }
    from = half;
  }
});

const W = COLS * 2 * HX + PAD_X * 2;
const H = ROWS * 2 * HY + PAD_Y * 2;
const top = PAD_Y;
const bottom = PAD_Y + ROWS * 2 * HY;

const defs = [];
const shapes = [];
for (const [paint, d] of paths) {
  const [ink, cover] = paint.split('-');
  const stops = [['0', INKED[ink].lit], ['0.55', INKED[ink].mid], ['1', INKED[ink].shade]]
    .map(([at, hex]) => `<stop offset="${at}" stop-color="${cover ? mix(hex, Number(cover), look.ink) : hex}"/>`)
    .join('');
  defs.push(`<linearGradient id="${paint}" gradientUnits="userSpaceOnUse" x1="0" y1="${top}" x2="0" y2="${bottom}">${stops}</linearGradient>`);
  shapes.push(`<path fill="url(#${paint})" d="${d}"/>`);
}

const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" role="img" aria-labelledby="title">
<title id="title">ClaudeDo</title>
<defs>
<radialGradient id="glow" cx="0.5" cy="0.5" r="0.6"><stop offset="0" stop-color="${tones[5]}" stop-opacity="0.22"/><stop offset="1" stop-color="${tones[5]}" stop-opacity="0"/></radialGradient>
${defs.join('\n')}
</defs>
<rect x="0.5" y="0.5" width="${W - 1}" height="${H - 1}" rx="14" fill="${look.ink}" stroke="${look.line}"/>
<rect x="1" y="1" width="${W - 2}" height="${H - 2}" rx="13" fill="url(#glow)"/>
<g shape-rendering="crispEdges">
${shapes.join('\n')}
</g>
</svg>
`;

writeFileSync(out, svg);
console.log(`${out}: ${W} x ${H}, theme ${name}, ${paths.size} paints`);
