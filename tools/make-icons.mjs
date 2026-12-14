// Draws the ClaudeDo icon and writes it in the sizes the app needs: the C and
// the D of the title, block for block as the window draws them, in three flat
// tones. The blocks are read from the title's own art (ui/js/wordmark-art.js),
// so the icon and the title cannot drift apart.
// Arithmetic, one file read and file writes only: it starts no other program.
//   node tools/make-icons.mjs
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(here, '..', 'src-tauri', 'icons');
const artFile = path.join(here, '..', 'ui', 'js', 'wordmark-art.js');

// The tones, darkest first. In the window the title stands on the window's own
// dark, in a deep violet with a bright edge where the light catches. An icon
// also has to stand on a dark taskbar and on a white folder, so here every
// tone is one step lighter: the title's deep violet is the shaded side, its
// bright violet is the letter, and the edge is lighter still.
const SHADE = [0x44, 0x00, 0xaa];
const BODY = [0x91, 0x46, 0xff];
const LIGHT = [0xcb, 0xb6, 0xff];
const TONES = [null, SHADE, BODY, LIGHT];

// Which letters of the title the icon shows, counted from the left: C, L, A,
// U, D, E, D, O. The C of Claude and the D of Do, one cell apart as in the title.
const SHOWN = [0, 6];
const ROWS = 7;   // the rows a letter stands on; the row below only holds the feet of the A

// How many pixels wide one cell of the title is in an icon of each size. Up to
// 64 the letters fill the icon from side to side: there every pixel counts.
// From 128 on they keep an eighth of the width free. 24 has no whole number of
// pixels per cell: that icon is the 48 one at half size.
const CELL = { 16: 1, 32: 2, 48: 3, 64: 4, 128: 7, 256: 14, 512: 28 };

/** The lines of one of the two tables in the art file, read as text. Nothing in that file is run. */
function table(source, name) {
  const found = source.match(new RegExp(`export const ${name} = \\[([\\s\\S]*?)\\];`));
  if (!found) throw new Error(`${name} was not found in ${artFile}`);
  const lines = [...found[1].matchAll(/'([^']*)'/g)].map((line) => line[1]);
  if (lines.length !== 8 || lines.some((line) => line.length !== lines[0].length)) {
    throw new Error(`${name} in ${artFile} is not eight lines of one length`);
  }
  return lines;
}

/** The tones of the four quarters of a cell: top left, top right, bottom left, bottom right. 0 is nothing. */
function quarters(ch, ink) {
  const tone = ink === 2 ? 3 : 2;
  switch (ch) {
    case '▓': return [1, 1, 1, 1];
    case '█': return [tone, tone, tone, tone];
    case '▀': return [tone, tone, 0, 0];
    case '▄': return [0, 0, tone, tone];
    case '▌': return [tone, 0, tone, 0];
    case ' ': return [0, 0, 0, 0];
    default: throw new Error(`the title holds a character the icon cannot draw: ${ch}`);
  }
}

/** The icon's letters as a grid of half cells, two per cell each way, each a place in TONES. */
function letters() {
  const source = fs.readFileSync(artFile, 'utf8');
  const text = table(source, 'TEXT');
  const ink = table(source, 'INK');
  if (ink[0].length !== text[0].length) throw new Error('TEXT and INK are not of one width');
  // a letter is a run of columns with something in them
  const runs = [];
  let from = -1;
  for (let c = 0; c <= text[0].length; c += 1) {
    const blank = c === text[0].length || text.every((line) => line[c] === ' ');
    if (!blank && from < 0) from = c;
    if (blank && from >= 0) { runs.push([from, c]); from = -1; }
  }
  if (runs.length !== 8) throw new Error(`the title has ${runs.length} letters, not the 8 of CLAUDE DO`);
  const cells = [];
  SHOWN.forEach((letter, i) => {
    if (i) cells.push(null);
    for (let c = runs[letter][0]; c < runs[letter][1]; c += 1) cells.push(c);
  });
  const grid = Array.from({ length: ROWS * 2 }, () => new Array(cells.length * 2).fill(0));
  for (let r = 0; r < ROWS; r += 1) {
    cells.forEach((c, i) => {
      if (c === null) return;
      const [tl, tr, bl, br] = quarters(text[r][c], Number(ink[r][c]));
      grid[r * 2][i * 2] = tl;
      grid[r * 2][i * 2 + 1] = tr;
      grid[r * 2 + 1][i * 2] = bl;
      grid[r * 2 + 1][i * 2 + 1] = br;
    });
  }
  if (cells.some((c) => c !== null && text[ROWS][c] !== ' ')) throw new Error('a letter of the icon has something below its last row');
  return { grid, cols: cells.length };
}

const ART = letters();

/**
 * The icon as RGBA bytes, for a size with a whole number of pixels per cell.
 * A cell is `wide` pixels wide and twice as tall, as in the window. An odd
 * width cannot be halved: the left half gets the extra pixel, the window's own
 * rule. Every pixel is one tone or nothing, so nothing is smoothed.
 */
function exact(size) {
  const wide = CELL[size];
  const left = Math.ceil(wide / 2);
  const edge = (half) => (half >> 1) * wide + (half & 1 ? left : 0);
  const halves = ART.cols * 2;
  // the letters stand in the middle, counted over what is drawn of them
  let last = 0;
  ART.grid.forEach((line) => line.forEach((tone, half) => { if (tone && half > last) last = half; }));
  const x0 = Math.floor((size - edge(last + 1)) / 2);
  const y0 = Math.floor((size - ROWS * 2 * wide) / 2);
  if (x0 < 0 || y0 < 0) throw new Error(`the letters do not fit an icon of ${size}`);
  const rgba = Buffer.alloc(size * size * 4);
  ART.grid.forEach((line, row) => {
    for (let half = 0; half < halves; half += 1) {
      const tone = TONES[line[half]];
      if (!tone) continue;
      for (let y = y0 + row * wide; y < y0 + (row + 1) * wide; y += 1) {
        for (let x = x0 + edge(half); x < x0 + edge(half + 1); x += 1) {
          const i = (y * size + x) * 4;
          rgba[i] = tone[0];
          rgba[i + 1] = tone[1];
          rgba[i + 2] = tone[2];
          rgba[i + 3] = 255;
        }
      }
    }
  });
  return rgba;
}

/** A picture at half its size: every pixel the mean of the four it stands for. */
function halved(size, big) {
  const from = size * 2;
  const rgba = Buffer.alloc(size * size * 4);
  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      const sum = [0, 0, 0];
      let cover = 0;
      for (const [dx, dy] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
        const s = ((y * 2 + dy) * from + x * 2 + dx) * 4;
        const alpha = big[s + 3];
        cover += alpha;
        for (let c = 0; c < 3; c += 1) sum[c] += big[s + c] * alpha;
      }
      const i = (y * size + x) * 4;
      if (cover) for (let c = 0; c < 3; c += 1) rgba[i + c] = Math.round(sum[c] / cover);
      rgba[i + 3] = Math.round(cover / 4);
    }
  }
  return rgba;
}

const render = (size) => (CELL[size] ? exact(size) : halved(size, exact(size * 2)));

function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, 'ascii');
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(zlib.crc32(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, crc]);
}

function png(size, rgba) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8;   // bits per channel
  ihdr[9] = 6;   // red, green, blue and alpha
  const row = size * 4 + 1;
  const raw = Buffer.alloc(size * row);
  for (let y = 0; y < size; y++) rgba.copy(raw, y * row + 1, y * size * 4, (y + 1) * size * 4);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

/** One picture inside an .ico the old way: a bitmap, bottom row first, with a mask of what is see-through. */
function dib(size, rgba) {
  const head = Buffer.alloc(40);
  head.writeUInt32LE(40, 0);
  head.writeInt32LE(size, 4);
  head.writeInt32LE(size * 2, 8);
  head.writeUInt16LE(1, 12);
  head.writeUInt16LE(32, 14);
  const colour = Buffer.alloc(size * size * 4);
  const maskRow = Math.ceil(size / 32) * 4;
  const mask = Buffer.alloc(maskRow * size);
  for (let y = 0; y < size; y++) {
    const from = (size - 1 - y) * size * 4;
    for (let x = 0; x < size; x++) {
      const s = from + x * 4;
      const d = (y * size + x) * 4;
      colour[d] = rgba[s + 2];
      colour[d + 1] = rgba[s + 1];
      colour[d + 2] = rgba[s];
      colour[d + 3] = rgba[s + 3];
      if (rgba[s + 3] === 0) mask[y * maskRow + (x >> 3)] |= 0x80 >> (x & 7);
    }
  }
  head.writeUInt32LE(colour.length + mask.length, 20);
  return Buffer.concat([head, colour, mask]);
}

function ico(images) {
  const dir = Buffer.alloc(6 + images.length * 16);
  dir.writeUInt16LE(1, 2);
  dir.writeUInt16LE(images.length, 4);
  let offset = dir.length;
  images.forEach(({ size, data }, i) => {
    const at = 6 + i * 16;
    dir[at] = size >= 256 ? 0 : size;
    dir[at + 1] = size >= 256 ? 0 : size;
    dir.writeUInt16LE(1, at + 4);
    dir.writeUInt16LE(32, at + 6);
    dir.writeUInt32LE(data.length, at + 8);
    dir.writeUInt32LE(offset, at + 12);
    offset += data.length;
  });
  return Buffer.concat([dir, ...images.map((image) => image.data)]);
}

fs.mkdirSync(out, { recursive: true });
const write = (name, data) => {
  fs.writeFileSync(path.join(out, name), data);
  console.log(`${name}  ${data.length} bytes`);
};

write('32x32.png', png(32, render(32)));
write('128x128.png', png(128, render(128)));
write('128x128@2x.png', png(256, render(256)));
write('icon.png', png(512, render(512)));
// 32 first: that is the picture the window and the tray icon are made from
write('icon.ico', ico([
  ...[32, 16, 24, 48, 64].map((size) => ({ size, data: dib(size, render(size)) })),
  { size: 256, data: png(256, render(256)) },
]));
