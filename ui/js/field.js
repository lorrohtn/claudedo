import { theme, isLight, FIRST } from './themes.js';

// The moving ASCII field behind the window. One canvas, a grid of monospace
// cells, redrawn about twenty times a second. It doubles as the status light:
// a slow drift when idle, a faster stream while Claude works, and standing
// still in the stop colour after the emergency stop.
//
// Every scene is drawn in the colour of the theme (themes.js, since 0.4.11):
// it picks five of the theme's ten tones as its own small gradient, and each
// character takes a tone along it:
//   clear   nothing at all: the plain window, standing still
//   sky     stars in the accent, near white and pale with a faint milky
//           way, and now and then a slow shooting star
//   aurora  curtains of northern light across the middle, palest at the hem
//           and deepening above
//   tide    a moonlit sea of layered waves under a few stars, near white
//           where the moon falls on it
//   haze    a soft nebula of drifting specks lying across the window, deep
//           in the thin lanes and pale in the cores
//   silk    three twisting ribbons, a pale sheen gliding along
//   marble  dark stone with veins in the accent, pale threads and a slow
//           sweep of light
//   ember   a bed of glowing coals, sparks rising and cooling to the deep tones
//
// Nothing here blinks: a character only ever changes its light gradually.
// Most of the field stays soft, around a fifth of the cells or less; only a
// few highlights get brighter and glow.

const FPS = 20;
const LEVELS = 12;
const TONES = 9;
const TAU = Math.PI * 2;
// A cell is about this many times taller than it is wide (17px rows, 13px mono).
const ASPECT = 2.35;
// Where the ink of a middle character such as - ~ or / sits, as a part of the cell height.
const INK = 0.35;
// Only the top two light levels glow: a glow costs far more than a plain character.
const GLOW_FROM = LEVELS - 2;
const GLOW = 6;
// After the stop everything is dimmed, never brighter than the field used to be.
const LOCK_DIM = 0.75;
// How strongly each light level is drawn. The faint characters are still
// there to see, and only the very top reaches 0.65, so the text in front
// always reads first.
const ALPHA = Array.from({ length: LEVELS }, (_, level) => 0.07 + 0.58 * Math.pow((level + 1) / LEVELS, 1.1));
// Light shared between two cells is spread by this power, so the pair looks
// about as bright as one whole character.
const SHARE = 1 / 1.1;

function rand(low, high) {
  return low + Math.random() * (high - low);
}

function clamp(value) {
  return value < 0 ? 0 : value > 1 ? 1 : value;
}

// Spread a scene's gradient over the tone steps once, so painting only picks a colour.
// `palette`: the scene's five tones of the theme, `ramp`: the theme's ten colours.
function shade(palette, ramp) {
  palette = palette.map((step) => ramp[step]);
  const stops = palette.map((hex) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16)));
  return Array.from({ length: TONES }, (_, step) => {
    const along = (step / (TONES - 1)) * (stops.length - 1);
    const i = Math.min(stops.length - 2, Math.floor(along));
    const f = along - i;
    const [r, g, b] = stops[i].map((low, k) => Math.round(low + (stops[i + 1][k] - low) * f));
    return `rgb(${r}, ${g}, ${b})`;
  });
}

// How far something moving has handed over to the next cell. It stays whole
// in one cell most of the way and passes over around the middle, so it reads
// as one crisp character and still never jumps.
function handover(f) {
  const w = (f - 0.35) / 0.3;
  return w <= 0 ? 0 : w >= 1 ? 1 : w * w * (3 - 2 * w);
}

// A point at a fractional column x and row y, its light handed between the
// cells around it as it moves.
function point(put, x, y, glyph, light, tone) {
  const col = Math.floor(x);
  const row = Math.floor(y);
  const wx = handover(x - col);
  const wy = handover(y - row);
  const left = Math.pow(1 - wx, SHARE);
  const right = Math.pow(wx, SHARE);
  const upper = Math.pow(1 - wy, SHARE) * light;
  const lower = Math.pow(wy, SHARE) * light;
  put(col, row, glyph, left * upper, tone);
  put(col + 1, row, glyph, right * upper, tone);
  put(col, row + 1, glyph, left * lower, tone);
  put(col + 1, row + 1, glyph, right * lower, tone);
}

// One column of a line whose ink sits at the fractional row y, drawn with the
// glyph that matches its slope (pixels down per pixel across): the given flat
// glyph, a slash, or a bar when it is steep.
function line(put, x, y, slope, flat, light, tone) {
  const v = y - INK;
  const row = Math.floor(v);
  const w = handover(v - row);
  const glyph = slope > -0.6 && slope < 0.6 ? flat : slope > 4 || slope < -4 ? '|' : slope > 0 ? '\\' : '/';
  put(x, row, glyph, light * Math.pow(1 - w, SHARE), tone);
  put(x, row + 1, glyph, light * Math.pow(w, SHARE), tone);
}

// Smooth gradient noise for the nebula, the marble and the coals: one shuffled
// table, built once. noise() gives about -1..1 and never jumps.
const PERM = new Uint8Array(512);
const GX = new Float32Array(256);
const GY = new Float32Array(256);
for (let i = 0; i < 256; i++) {
  const angle = Math.random() * TAU;
  PERM[i] = i;
  GX[i] = Math.cos(angle);
  GY[i] = Math.sin(angle);
}
for (let i = 255; i > 0; i--) {
  const j = Math.floor(Math.random() * (i + 1));
  const keep = PERM[i];
  PERM[i] = PERM[j];
  PERM[j] = keep;
}
PERM.copyWithin(256, 0, 256);

function noise(x, y) {
  const xi = Math.floor(x);
  const yi = Math.floor(y);
  const fx = x - xi;
  const fy = y - yi;
  const u = fx * fx * fx * (fx * (fx * 6 - 15) + 10);
  const v = fy * fy * fy * (fy * (fy * 6 - 15) + 10);
  const i = xi & 255;
  const a = PERM[i] + (yi & 255);
  const b = PERM[i + 1] + (yi & 255);
  const h00 = PERM[a];
  const h10 = PERM[b];
  const h01 = PERM[a + 1];
  const h11 = PERM[b + 1];
  const n00 = GX[h00] * fx + GY[h00] * fy;
  const n10 = GX[h10] * (fx - 1) + GY[h10] * fy;
  const n01 = GX[h01] * fx + GY[h01] * (fy - 1);
  const n11 = GX[h11] * (fx - 1) + GY[h11] * (fy - 1);
  const top = n00 + (n10 - n00) * u;
  return (top + (n01 + (n11 - n01) * u - top) * v) * 1.4;
}

// Noise in three layers, each finer and fainter: a soft, natural cloud.
function cloud(x, y) {
  return noise(x, y) * 0.55 + noise(x * 2.03 + 17.1, y * 2.03 - 9.4) * 0.3 + noise(x * 4.1 - 31.7, y * 4.1 + 23.9) * 0.15;
}

// A fixed random value per cell, so a dithered texture keeps its grain while the light moves.
function grains(count) {
  const grain = new Float32Array(count);
  for (let i = 0; i < count; i++) grain[i] = Math.random();
  return grain;
}

function star(s, cols, rows, anywhere) {
  // about a third gather in a soft band across the sky, like a faint milky way
  const band = Math.random() < 0.35;
  s.depth = band ? rand(0.2, 0.55) : 0.2 + 0.8 * Math.pow(Math.random(), 1.4);
  s.x = anywhere ? Math.random() * cols : cols + Math.random() * 3;
  const y = band ? rows * (0.38 + (Math.random() + Math.random() + Math.random() - 1.5) * 0.14) : Math.random() * rows;
  s.y = Math.min(rows - 1, Math.max(0, Math.floor(y)));
  s.glyph = s.depth > 0.85 ? '*' : s.depth > 0.55 ? '+' : '.';
  s.light = 0.3 + 0.7 * Math.pow(s.depth, 1.5);
  // mostly in the accent, some near white, now and then a pale one
  const kind = Math.random();
  s.tone = kind < 0.5 ? rand(0.05, 0.32) : kind < 0.85 ? rand(0.44, 0.56) : rand(0.78, 1);
  s.rate = rand(0.25, 0.8);
  s.phase = Math.random() * TAU;
  return s;
}

function meteor(m, cols, rows) {
  m.on = true;
  m.way = Math.random() < 0.5 ? -1 : 1;
  m.speed = rand(11, 17); // columns a second: slow enough to follow
  m.dip = rand(0.1, 0.22); // rows it falls for every column it crosses
  m.x = cols * (m.way < 0 ? rand(0.4, 0.95) : rand(0.05, 0.6));
  m.y = rows * rand(0.06, 0.45);
  m.len = rand(8, 14);
  m.age = 0;
  m.life = rand(2.4, 3.6);
}

function spark(s, cols, rows, anywhere) {
  s.life = rand(9, 18);
  s.age = anywhere ? Math.random() * s.life : 0;
  // rows a second: most climb well up the window before they fade
  s.rise = Math.min(rows, 45) * rand(0.035, 0.06);
  // born among the coals; at the start spread as if already rising a while
  s.y = rows * rand(0.86, 1.02) - s.age * s.rise;
  s.x = Math.random() * cols;
  s.drift = rand(-0.25, 0.25);
  s.sway = rand(0.3, 0.9);
  s.rate = rand(0.35, 0.8);
  s.phase = Math.random() * TAU;
  // most are soft, a few burn bright enough to glow
  s.heat = Math.random() < 0.16 ? rand(0.85, 1.15) : rand(0.4, 0.75);
  return s;
}

// A scene keeps its own things, moves them in step() and draws them with
// put(x, y, glyph, light, tone); its palette runs from tone 0 to tone 1, and
// names the tones of the theme (0 darkest, 5 the accent, 9 near white) it is made of.
const SCENES = {
  // no field: nothing moves behind the window
  clear() {
    return { palette: [5, 5, 5, 5, 5], resize() {}, step() {}, draw() {} };
  },

  // stars of different depths drifting left, the near ones faster and brighter
  sky() {
    let stars = [];
    let wait = rand(6, 14);
    const fall = { on: false, way: 1, speed: 0, dip: 0, x: 0, y: 0, len: 1, age: 0, life: 1 };
    return {
      palette: [5, 7, 9, 8, 7],
      resize(cols, rows) {
        stars = Array.from({ length: Math.round(cols * rows * 0.085) }, () => star({}, cols, rows, true));
      },
      step(dt, cols, rows) {
        for (const s of stars) {
          s.x -= dt * 0.32 * s.depth;
          if (s.x < -1) star(s, cols, rows, false);
        }
        if (fall.on) {
          fall.age += dt;
          fall.x += fall.way * fall.speed * dt;
          fall.y += fall.dip * fall.speed * dt;
          if (fall.age >= fall.life) {
            fall.on = false;
            wait = rand(9, 22);
          }
        } else if ((wait -= dt) <= 0) {
          meteor(fall, cols, rows);
        }
      },
      draw(put, t, flow) {
        // at speed the near stars pull a faint tail, growing in as the flow rises
        const streak = flow > 1.3 ? 0.45 * Math.min(1, (flow - 1.3) / 1.4) : 0;
        for (const s of stars) {
          const light = s.light * (0.75 + 0.25 * Math.sin(t * s.rate + s.phase));
          point(put, s.x, s.y, s.glyph, light, s.tone);
          if (streak > 0 && s.depth > 0.55) point(put, s.x + 1, s.y, '-', light * streak, s.tone * 0.6);
        }
        if (!fall.on) return;
        // a shooting star swells in and fades out over its short life
        const swell = Math.sin(Math.PI * Math.min(1, fall.age / fall.life));
        point(put, fall.x, fall.y, '*', swell, 0.5);
        // its tail: a line back along the path, cooling to the accent as it fades
        const end = fall.x - fall.way * fall.len;
        const from = Math.floor(Math.min(fall.x, end));
        const to = Math.floor(Math.max(fall.x, end));
        for (let c = from; c <= to; c++) {
          const back = (fall.x - c - 0.5) * fall.way;
          if (back < 1 || back > fall.len) continue;
          const fade = 1 - back / fall.len;
          line(put, c, fall.y + INK - fall.dip * back, fall.way * fall.dip * ASPECT, '-', 0.8 * swell * fade * fade, 0.1 + 0.42 * fade);
        }
      },
    };
  },

  // curtains of northern light: dense and bright at the hem, rays fading upward
  aurora() {
    // three curtains, each with its own place, height, folds and pace
    const curtains = [
      { base: 0.62, tall: 0.42, fold: 2.6, k: 0.07, pace: 0.1, strength: 1, tint: 0, seed: rand(0, TAU) },
      { base: 0.75, tall: 0.34, fold: 2, k: 0.09, pace: -0.08, strength: 0.75, tint: 0.12, seed: rand(0, TAU) },
      { base: 0.4, tall: 0.2, fold: 1.8, k: 0.06, pace: 0.06, strength: 0.65, tint: 0.3, seed: rand(0, TAU) },
    ];
    let lit = new Float32Array(0);
    let hue = new Float32Array(0);
    let rise = new Float32Array(0);
    let grain = new Float32Array(0);
    let stars = [];
    return {
      palette: [9, 8, 7, 6, 5],
      resize(cols, rows) {
        lit = new Float32Array(cols * rows);
        hue = new Float32Array(cols * rows);
        rise = new Float32Array(cols * rows);
        grain = grains(cols * rows);
        // a few stars behind the light
        stars = Array.from({ length: Math.round(cols * rows * 0.02) }, () => ({
          x: Math.floor(Math.random() * cols),
          y: Math.floor(Math.random() * rows),
          glyph: Math.random() < 0.15 ? '+' : '.',
          light: rand(0.25, 0.45),
          rate: rand(0.2, 0.6),
          phase: Math.random() * TAU,
        }));
      },
      step() {},
      draw(put, t, flow, cols, rows) {
        // the curtains add up first, so where they overlap one character carries both
        lit.fill(0);
        hue.fill(0);
        rise.fill(0);
        for (const c of curtains) {
          // the fold is in rows, so the hem stays a gentle curve at any window size
          const fold = Math.min(c.fold, rows * 0.07);
          for (let x = 0; x < cols; x++) {
            // the hem folds slowly back and forth
            const edge = rows * c.base + fold * (Math.sin(x * c.k + t * c.pace + c.seed)
              + 0.4 * Math.sin(x * c.k * 2.3 - t * c.pace * 1.6 + c.seed * 2));
            // some stretches are brighter than others, and the stretches wander
            const reach = 0.25 + 0.75 * (0.5 + 0.5 * Math.sin(x * 0.06 + t * c.pace * 0.7 + c.seed * 3));
            // uneven rays that sway sideways
            const ray = 0.5 + 0.5 * Math.sin(x * 0.55 + 2.5 * Math.sin(x * 0.17 + t * 0.25 + c.seed) + t * 0.3);
            const strength = c.strength * reach * (0.35 + 0.65 * ray);
            const tall = rows * c.tall * (0.7 + 0.3 * ray);
            const top = Math.max(0, Math.floor(edge - tall));
            const bottom = Math.min(rows - 1, Math.floor(edge));
            for (let y = top; y <= bottom; y++) {
              // a bright hem, then the rays fading upward and deepening in tone
              const up = (edge - y - 0.5) / tall;
              if (up >= 1) continue;
              const light = strength * (up < 0 ? 1 + up * tall : 1 - up);
              if (light <= 0) continue;
              const i = y * cols + x;
              lit[i] += light;
              hue[i] += light * Math.min(1, c.tint + (up > 0 ? up : 0) * 0.9);
              rise[i] += light * (up > 0 ? up : 0);
            }
          }
        }
        for (const s of stars) {
          // the curtains outshine the stars behind them
          const veil = clamp(1 - lit[s.y * cols + s.x] * 4);
          put(s.x, s.y, s.glyph, s.light * (0.75 + 0.25 * Math.sin(t * s.rate + s.phase)) * veil, 0.5);
        }
        // The rays are scattered over the cells, dense low down and sparse
        // above, so they read as fine drapery and not as solid columns.
        for (let y = 0, i = 0; y < rows; y++) {
          for (let x = 0; x < cols; x++, i++) {
            const light = lit[i];
            const show = clamp((light * 1.3 - grain[i]) * 5);
            if (show <= 0) continue;
            const up = rise[i] / light;
            const glyph = up < 0.06 ? '|' : up < 0.2 ? '!' : up < 0.45 ? ':' : up < 0.7 ? '\'' : '.';
            // where curtains overlap the light adds up, but only so far
            put(x, y, glyph, show * (0.14 + 0.52 * Math.min(1, light)), hue[i] / light);
          }
        }
      },
    };
  },

  // a moonlit sea below a strip of sky: far water small and dim, long swells
  // close by, and a path of moonlight that catches the crests
  tide() {
    // a wave seen side on: low water, flank, crest
    const PROFILE = ['.', '-', '~', '~', '~'];
    let sea = 0;
    let crestRow = new Uint8Array(0);
    let near = new Float32Array(0);
    let wave = new Float32Array(0);
    let pace = new Float32Array(0);
    let seed = new Float32Array(0);
    let moon = new Float32Array(0);
    let stars = [];
    return {
      palette: [4, 5, 7, 8, 9],
      resize(cols, rows) {
        sea = Math.floor(rows * 0.34);
        crestRow = new Uint8Array(rows);
        near = new Float32Array(rows);
        wave = new Float32Array(rows);
        pace = new Float32Array(rows);
        seed = new Float32Array(rows);
        moon = new Float32Array(cols * rows);
        const centre = cols * 0.64;
        // the rows of waves lie close together far off and further apart close by
        for (let y = sea; y < rows; y += 1 + Math.round(2.4 * (y - sea) / (rows - sea))) crestRow[y] = 1;
        for (let y = sea; y < rows; y++) {
          const p = (y - sea + 1) / (rows - sea);
          near[y] = p;
          wave[y] = 0.55 - 0.33 * p;
          // every row its own pace, so the layers slide past each other
          pace[y] = (0.25 + 0.5 * p) * rand(0.8, 1.2);
          seed[y] = Math.random() * TAU;
          // the path of moonlight widens towards the viewer
          const spread = cols * (0.03 + 0.1 * p) + 1;
          for (let x = 0; x < cols; x++) {
            const d = (x - centre) / spread;
            moon[y * cols + x] = Math.exp(-d * d);
          }
        }
        stars = Array.from({ length: Math.round(cols * sea * 0.05) }, () => ({
          x: Math.floor(Math.random() * cols),
          y: Math.floor(Math.random() * Math.max(1, sea - 1)),
          glyph: Math.random() < 0.2 ? '+' : '.',
          light: rand(0.2, 0.45),
          rate: rand(0.2, 0.6),
          phase: Math.random() * TAU,
        }));
      },
      step() {},
      draw(put, t, flow, cols, rows) {
        for (const s of stars) put(s.x, s.y, s.glyph, s.light * (0.75 + 0.25 * Math.sin(t * s.rate + s.phase)), 0.8);
        for (let y = sea; y < rows; y++) {
          const k = wave[y];
          const s = pace[y];
          const ph = seed[y];
          const base = 0.36 + 0.44 * near[y];
          for (let x = 0, i = y * cols; x < cols; x++, i++) {
            const g = moon[i];
            if (!crestRow[y]) {
              // between the rows of waves only the moonlight shimmers
              const shimmer = (Math.sin(x * 0.9 + y * 1.7 + t * 0.8) - 0.4) / 0.6;
              if (shimmer > 0 && g > 0.05) put(x, y, '-', g * shimmer * 0.75, 0.75 + 0.25 * shimmer);
              continue;
            }
            // the short chop of this row rides on a longer swell running the other way
            const crest = 0.65 * Math.sin(x * k + ph + t * s) + 0.35 * Math.sin(x * k * 0.37 - ph - t * s * 0.5);
            const c = crest;
            if (c <= 0.15) continue;
            // broad bands of brighter and darker water drift slowly over the sea
            const band = 0.7 + 0.3 * Math.sin(x * 0.05 - y * 0.5 + t * 0.07);
            const glint = c * c;
            const light = base * band * clamp((c - 0.15) * 6) * (0.35 + 0.65 * c) + g * 0.8 * glint * glint;
            put(x, y, PROFILE[Math.min(PROFILE.length - 1, Math.floor(c * PROFILE.length))], light, 0.12 + 0.35 * c + 0.55 * g * c);
          }
        }
      },
    };
  },

  // a soft nebula: specks gather where the cloud is thick, curl as it drifts,
  // deep in the thin lanes and pale in the cores
  haze() {
    // round marks only, so the clouds never set into lines of text
    const RAMP = ['.', ',', ':', ';', '+', '*'];
    let grain = new Float32Array(0);
    return {
      palette: [4, 5, 6, 8, 9],
      resize(cols, rows) {
        grain = grains(cols * rows);
      },
      step() {},
      draw(put, t, flow, cols, rows) {
        for (let y = 0, i = 0; y < rows; y++) {
          const Y = y * ASPECT * 0.045;
          for (let x = 0; x < cols; x++, i++) {
            const X = x * 0.045;
            // bend the space a little, so the clouds curl instead of only sliding by
            const bx = noise(X * 0.6 + t * 0.02, Y * 0.6 + 4.7);
            const by = noise(X * 0.6 - 8.3, Y * 0.6 - t * 0.016);
            const n = cloud(X + bx * 1.2 + t * 0.02, Y + by * 1.2 + t * 0.006);
            // the nebula lies as a broad, slowly swaying arm from top left to
            // bottom right, so there is always some of it in the window, with
            // a thin veil of specks drifting over the rest
            const u = x / cols;
            const off = (y / rows - 0.22 - 0.56 * u - 0.07 * Math.sin(u * 5 + t * 0.04)) / 0.32;
            const arm = Math.exp(-off * off);
            const thick = clamp(0.2 + 0.55 * n + arm * (0.3 + 0.5 * n));
            // a cell shows once the cloud is denser than its own grain, fading
            // in: the thin veils stay sparse, the cores fill up
            const show = clamp((thick * thick * 1.1 - grain[i]) * 10);
            if (show <= 0) continue;
            // the colour wanders on a wider scale of its own
            const tint = noise(X * 0.3 + 12.5, Y * 0.3 - t * 0.008);
            // the heavier marks only in the very heart of a cloud, and each cell
            // a little off by its own grain, so no two neighbours line up in a row
            const mark = Math.floor(thick * 7 - 0.8 + (grain[i] - 0.5) * 2.5);
            put(x, y, RAMP[mark < 0 ? 0 : mark < RAMP.length ? mark : RAMP.length - 1], show * (0.28 + 0.36 * thick), 0.05 + 0.6 * thick + 0.3 * tint);
          }
        }
      },
    };
  },

  // ribbons of silk that sway and turn over, a pale sheen sliding along them
  silk() {
    // three ribbons, each with its own height, sway, twist and pace
    const ribbons = [0.26, 0.5, 0.74].map((base, n) => ({
      base,
      // gentle: a ribbon never climbs much more than a row for every few columns
      swing: rand(2.5, 3.5),
      k: rand(0.05, 0.065),
      pace: rand(0.12, 0.18) * (n === 1 ? -1 : 1),
      wide: rand(1.3, 1.8),
      twist: rand(0.06, 0.08),
      turn: rand(0.22, 0.32),
      tint: [0.32, 0.45, 0.25][n],
      seed: Math.random() * TAU,
    }));
    let mid = new Float32Array(0);
    let half = new Float32Array(0);
    let sheen = new Float32Array(0);
    return {
      palette: [5, 6, 8, 7, 9],
      resize(cols) {
        mid = new Float32Array(cols + 1);
        half = new Float32Array(cols + 1);
        sheen = new Float32Array(cols + 1);
      },
      step() {},
      draw(put, t, flow, cols, rows) {
        for (const r of ribbons) {
          for (let x = 0; x <= cols; x++) {
            // the sway is in rows, capped by the window, so slopes stay soft at any size
            const swing = Math.min(r.swing, rows * 0.08);
            mid[x] = rows * r.base + swing * (Math.sin(x * r.k + t * r.pace + r.seed)
              + 0.3 * Math.sin(x * r.k * 1.9 - t * r.pace * 1.3 + r.seed * 1.7));
            // the ribbon turns over as it flows: full width face on, its edges meet edge on
            half[x] = r.wide * Math.cos(x * r.twist - t * r.turn + r.seed);
            sheen[x] = Math.pow(0.5 + 0.5 * Math.sin(x * 0.09 - t * 0.35 + r.seed * 2), 3);
          }
          for (let x = 0; x < cols; x++) {
            const s = sheen[x];
            const face = Math.abs(half[x]) / r.wide;
            // its two edges, one drawn ~ and one -, so the turn of the ribbon shows
            for (let side = -1; side <= 1; side += 2) {
              const y = mid[x] + side * half[x];
              const slope = (mid[x + 1] + side * half[x + 1] - y) * ASPECT;
              line(put, x, y, slope, side < 0 ? '~' : '-', 0.28 + 0.1 * face + 0.5 * s, r.tint + 0.5 * s);
            }
            // where the sheen falls on the open face, the silk between the edges lights up
            const fill = (s - 0.25) * clamp((face - 0.4) / 0.6) * 0.9;
            if (fill > 0) line(put, x, mid[x], (mid[x + 1] - mid[x]) * ASPECT, '=', fill, r.tint + 0.6 * s);
          }
        }
      },
    };
  },

  // dark marble with veins in the accent and fine pale threads, a band of light sweeping over it
  marble() {
    const SPECKS = ['.', ',', '\'', ':', '.'];
    let vein = new Float32Array(0);
    let fine = new Float32Array(0);
    let mist = new Float32Array(0);
    let grain = new Float32Array(0);
    let speck = [];
    let way = '-';
    // How near cell i lies to a vein, where the field crosses a whole number:
    // 1 within about a third of a cell, 0 from two thirds of a cell away, and
    // handed over smoothly between, so a vein stays one crisp, even line.
    // Measured along the slope of the field, so it never breaks however it
    // bends. The glyph for the way the vein runs is left in `way`.
    function nearness(field, i, x, y, cols, rows) {
      const left = x > 0 ? i - 1 : i;
      const right = x < cols - 1 ? i + 1 : i;
      const up = y > 0 ? i - cols : i;
      const down = y < rows - 1 ? i + cols : i;
      const gx = (field[right] - field[left]) / ((right - left) || 1);
      const gy = (field[down] - field[up]) / ((down - up) / cols || 1);
      const v = field[i];
      const d = Math.abs(v - Math.round(v)) / (Math.sqrt(gx * gx + gy * gy) || 1e-6);
      if (d >= 0.65) return 0;
      // the vein runs across the slope of the field
      const ax = Math.abs(gx) * ASPECT;
      const ay = Math.abs(gy);
      way = ax < ay * 0.45 ? '-' : ax > ay * 5 ? '|' : gx * gy < 0 ? '\\' : '/';
      return Math.pow(1 - handover(d), SHARE);
    }
    return {
      palette: [3, 4, 8, 6, 7],
      resize(cols, rows) {
        const n = cols * rows;
        vein = new Float32Array(n);
        fine = new Float32Array(n);
        mist = new Float32Array(n);
        // a fixed speckle per cell, so the stone keeps its grain while the light moves
        grain = grains(n);
        speck = Array.from({ length: n }, () => SPECKS[Math.floor(Math.random() * SPECKS.length)]);
      },
      step() {},
      draw(put, t, flow, cols, rows) {
        // first the fields for every cell, so a vein can read its way from its neighbours
        for (let y = 0, i = 0; y < rows; y++) {
          const Y = y * ASPECT * 0.03;
          for (let x = 0; x < cols; x++, i++) {
            const X = x * 0.03;
            const swirl = cloud(X + t * 0.01, Y - t * 0.007);
            mist[i] = swirl;
            // the bends stay weaker than the drift of the veins, so they meander
            // and seldom close in rings; the pale ones run alongside the veins,
            // wander on their own and now and then meet it
            vein[i] = X * 0.9 + Y * 0.5 + swirl * 1.1;
            fine[i] = X * 0.85 + Y * 0.6 + swirl * 1.7 + noise(X * 1.7 + 5.3, Y * 1.7 - 1.9) * 0.25 + 0.5;
          }
        }
        // then one character per cell: a vein, a pale thread or a speck of stone
        for (let y = 0, i = 0; y < rows; y++) {
          const Y = y * ASPECT * 0.03;
          for (let x = 0; x < cols; x++, i++) {
            const X = x * 0.03;
            const m = mist[i];
            const sweep = Math.pow(0.5 + 0.5 * Math.sin(X * 1.2 - Y * 0.6 - t * 0.25), 8);
            const close = nearness(vein, i, x, y, cols, rows);
            const gold = close > 0 ? close * (0.48 + 0.1 * Math.sin(m * 7 + vein[i]) + 0.42 * sweep) : 0;
            const goldWay = way;
            // the pale threads come and go in patches, as in real stone
            const touch = nearness(fine, i, x, y, cols, rows);
            const pale = touch > 0 ? touch * clamp(0.1 + m * 3) * (0.34 + 0.2 * sweep) : 0;
            const stone = clamp((0.01 + 0.05 * (m + 0.5) - grain[i]) * 15) * (0.22 + 0.12 * (m + 0.5));
            // one character per cell: whichever is brightest here
            if (gold >= pale && gold >= stone) {
              put(x, y, goldWay, gold, 0.78 + 0.22 * sweep);
            } else if (pale >= stone) {
              put(x, y, way, pale, 0.48);
            } else {
              put(x, y, speck[i], stone, 0.15 + 0.3 * (m + 0.5));
            }
          }
        }
      },
    };
  },

  // a bed of coals along the bottom, warm sparks rising, swaying and cooling
  ember() {
    const BED = ['.', ',', ':', '^', '*'];
    let sparks = [];
    let grain = new Float32Array(0);
    let bed = 3;
    return {
      palette: [4, 5, 6, 8, 9],
      resize(cols, rows) {
        bed = Math.max(3, Math.round(rows * 0.14));
        grain = grains(cols * rows);
        sparks = Array.from({ length: Math.max(24, Math.round(cols * rows * 0.035)) }, () => spark({}, cols, rows, true));
      },
      step(dt, cols, rows) {
        for (const s of sparks) {
          s.age += dt;
          s.y -= dt * s.rise;
          s.x += dt * s.drift;
          if (s.age >= s.life || s.y < -1) spark(s, cols, rows, false);
        }
      },
      draw(put, t, flow, cols, rows) {
        // the coals glow and dim slowly, hottest at the very bottom
        for (let y = Math.max(0, rows - bed); y < rows; y++) {
          const deep = (y - (rows - bed) + 1) / bed;
          for (let x = 0, i = y * cols; x < cols; x++, i++) {
            const heat = clamp(noise(x * 0.18 + t * 0.12, y * 0.5 - t * 0.2) * 0.8 + deep * 0.6 - 0.05);
            const show = clamp((heat * 0.7 - grain[i]) * 8);
            if (show <= 0) continue;
            put(x, y, BED[Math.min(BED.length - 1, Math.floor(heat * BED.length))], show * (0.16 + 0.6 * heat), 0.1 + 0.85 * heat);
          }
        }
        for (const s of sparks) {
          const k = s.age / s.life;
          // kindles over a second, then cools as it climbs and fades near the end
          const light = 1.2 * s.heat * Math.min(1, s.age / 1.2) * (1 - k * k);
          if (light <= 0.03) continue;
          const x = s.x + s.sway * Math.sin(t * s.rate + s.phase);
          point(put, x, s.y, light > 0.62 ? '*' : light > 0.36 ? '+' : light > 0.2 ? '\'' : '.', light, 1 - k);
          // a short faint trail just below it
          point(put, x, s.y + 1, ':', light * 0.4, 0.8 - k);
        }
      },
    };
  },
};

export function createField(canvas) {
  const ctx = canvas.getContext('2d');
  const calm = window.matchMedia('(prefers-reduced-motion: reduce)');
  // one bucket per light level and tone step, so the colour changes only per bucket
  const buckets = Array.from({ length: LEVELS * TONES }, () => []);
  const counts = new Uint32Array(LEVELS * TONES);
  const cellH = 17;
  let cols = 0;
  let rows = 0;
  let cellW = 8;
  let width = 1;
  let height = 1;
  let ratio = 1;
  let name = 'sky';
  let scene = SCENES.sky();
  let ramp = theme(FIRST).tones;
  let tones = shade(scene.palette, ramp);
  let mode = 'idle';
  let awake = true;
  let flow = 1;
  let t = 0;
  let last = 0;
  let frame = 0;
  let stopInk = '#ff3d5a';
  // in a light window a glow would only be a smudge around a dark character
  let glows = true;

  function put(x, y, glyph, light, tone = 0.5) {
    // written this way round, a light that is not a number is turned away too
    if (x < 0 || y < 0 || x >= cols || y >= rows || !(light > 0.03)) return;
    const level = light < 1 ? Math.floor(light * LEVELS) : LEVELS - 1;
    const step = tone > 0 ? (tone < 1 ? Math.round(tone * (TONES - 1)) : TONES - 1) : 0;
    const slot = level * TONES + step;
    const bucket = buckets[slot];
    const n = counts[slot];
    // the buckets keep their room from frame to frame, so filling them allocates nothing
    bucket[n] = x;
    bucket[n + 1] = y;
    bucket[n + 2] = glyph;
    counts[slot] = n + 3;
  }

  function paint() {
    counts.fill(0);
    scene.draw(put, t, flow, cols, rows);
    ctx.clearRect(0, 0, width, height);
    const locked = mode === 'locked';
    // after the stop it is all the stop colour, dimmed, without glow
    if (locked) ctx.fillStyle = stopInk;
    for (let level = 0; level < LEVELS; level++) {
      const glow = glows && !locked && level >= GLOW_FROM;
      ctx.globalAlpha = locked ? ALPHA[level] * LOCK_DIM : ALPHA[level];
      ctx.shadowBlur = glow ? GLOW * ratio : 0;
      for (let step = 0; step < TONES; step++) {
        const slot = level * TONES + step;
        const n = counts[slot];
        if (!n) continue;
        if (!locked) ctx.fillStyle = tones[step];
        if (glow) ctx.shadowColor = tones[step];
        const bucket = buckets[slot];
        for (let k = 0; k < n; k += 3) ctx.fillText(bucket[k + 2], bucket[k] * cellW, bucket[k + 1] * cellH);
      }
    }
    ctx.globalAlpha = 1;
    ctx.shadowBlur = 0;
  }

  function measure() {
    const style = getComputedStyle(document.documentElement);
    stopInk = style.getPropertyValue('--stop').trim() || stopInk;
    const box = canvas.getBoundingClientRect();
    ratio = window.devicePixelRatio || 1;
    width = Math.max(1, box.width);
    height = Math.max(1, box.height);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    // light strokes: bright characters on a dark window read heavier than they are
    ctx.font = `350 13px ${style.getPropertyValue('--font-mono').trim() || 'monospace'}`;
    ctx.textBaseline = 'top';
    cellW = ctx.measureText('M').width || 8;
    cols = Math.ceil(width / cellW);
    rows = Math.ceil(height / cellH);
    scene.resize(cols, rows);
  }

  function tick(now) {
    frame = requestAnimationFrame(tick);
    const gap = now - last;
    if (gap < 1000 / FPS) return;
    last = now;
    const dt = Math.min(0.1, gap / 1000);
    // the speed eases from one state to the other instead of jumping
    flow += ((mode === 'running' ? 3 : 1) - flow) * Math.min(1, dt * 1.2);
    scene.step(dt * flow, cols, rows);
    t += dt * flow;
    paint();
  }

  // Move only when there is someone to see it: not when hidden, not when the
  // system asks for less motion, and not after the stop (stillness says "stopped").
  function sync() {
    cancelAnimationFrame(frame);
    frame = 0;
    if (awake && name !== 'clear' && mode !== 'locked' && !document.hidden && !calm.matches) {
      last = performance.now();
      frame = requestAnimationFrame(tick);
    } else {
      paint();
    }
  }

  new ResizeObserver(() => { measure(); paint(); }).observe(canvas);
  document.addEventListener('visibilitychange', sync);
  calm.addEventListener('change', sync);
  measure();
  sync();

  return {
    scenes: Object.keys(SCENES),
    setScene(next) {
      if (!SCENES[next] || next === name) return;
      name = next;
      scene = SCENES[next]();
      tones = shade(scene.palette, ramp);
      scene.resize(cols, rows);
      sync();
      paint();
    },
    /** The colour of the window and how light it is: the same scene, in other tones. */
    setTheme(colour, light) {
      const look = theme(colour, light);
      if (look.tones === ramp) return;
      ramp = look.tones;
      stopInk = look.stop;
      glows = !isLight(light);
      tones = shade(scene.palette, ramp);
      paint();
    },
    setMode(next) {
      if (next === mode) return;
      mode = next;
      sync();
    },
    setAwake(next) {
      if (next === awake) return;
      awake = next;
      sync();
    },
  };
}
