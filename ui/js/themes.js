// The colours of the window. The user picks two things: one colour, on the
// wheel in the settings, and how light the window is, from 0 (dark) to 100
// (light). Everything else is worked out from those two, in OKLCH, so that
// what is meant to be read can be read whatever was picked: the surfaces are
// tinted with the colour, and every text, the accent and the stop colour are
// moved away from the surface behind them until they stand out enough.
//
// Everything that has a colour takes it from here: the window (as the CSS
// variables below), the title, the moving ASCII field behind it (field.js) and
// the line around the screen while Claude works (veil.js).
//
// The ten tones run from close to the surface to far from it: in a dark window
// from dark to pale, in a light one from pale to dark. By place:
//   0, 1     the faintest shade: the shadow side of the title
//   2        the body of the title
//   3, 4     for the faint parts of the field
//   5        the accent: buttons, switches, the line around the screen
//   6        a little stronger
//   7        the accent as small text, and the lit side of the title
//   8, 9     the strongest: headings and the highlights of the field
//
// The program paints the window behind the page and its edge itself: store.rs,
// `surface`, works out `ink` and `line` in the same way. Change both together;
// tools/surfaces.json is what both are tested against.

// Until there was a wheel (0.4.11) there were six colours with a name. Settings
// that still hold a name keep their colour.
export const NAMED = {
  violet: '#9146ff', blue: '#217bf4', aqua: '#05b9cf', green: '#06c281', gold: '#efad32', rose: '#e8519f',
};

export const FIRST = 'violet';

/** The colour as #rrggbb; anything that is no colour is the first one. */
export function hexOf(colour) {
  if (Object.hasOwn(NAMED, colour)) return NAMED[colour];
  return /^#[0-9a-f]{6}$/.test(colour) ? colour : NAMED[FIRST];
}

// ---------------------------------------------------------------- sRGB and OKLCH

const bytes = (hex) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
const linear = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const encoded = (v) => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055);

function oklch(hex) {
  const [r, g, b] = bytes(hex).map((v) => linear(v / 255));
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const z = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  return { L: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, C: Math.hypot(a, z), h: Math.atan2(z, a) };
}

function rgb(L, C, h) {
  const a = C * Math.cos(h);
  const z = C * Math.sin(h);
  const l = (L + 0.3963377774 * a + 0.2158037573 * z) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * z) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * z) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

/** A colour as #rrggbb. What a screen cannot show at this lightness is made paler until it can. */
function paint(L, C, h) {
  const fits = (c) => rgb(L, c, h).every((v) => v >= -0.0001 && v <= 1.0001);
  let c = C;
  if (!fits(C)) {
    let low = 0;
    let high = C;
    for (let n = 0; n < 20; n += 1) {
      const mid = (low + high) / 2;
      if (fits(mid)) low = mid; else high = mid;
    }
    c = low;
  }
  return `#${rgb(L, c, h).map((v) => Math.round(Math.min(1, Math.max(0, encoded(Math.max(0, v)))) * 255).toString(16).padStart(2, '0')).join('')}`;
}

function luminance(hex) {
  const [r, g, b] = bytes(hex).map((v) => linear(v / 255));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** How well one colour stands out on another, as WCAG counts it: 1 is not at all, 4.5 is enough for text. */
export function contrast(one, other) {
  const a = luminance(one);
  const b = luminance(other);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

// ---------------------------------------------------------------- one look

// The surfaces: lightness away from the window itself, and how much of the colour is in them.
const DARK = { ink: [0, 0.02], panel: [0.045, 0.04], panelHi: [0.09, 0.065], line: [0.125, 0.065], lineHi: [0.22, 0.105] };
const LIGHT = { ink: [0, 0.008], panel: [-0.03, 0.014], panelHi: [-0.065, 0.022], line: [-0.12, 0.03], lineHi: [-0.24, 0.055] };

/** Is the window light at this place of the slider? */
export const isLight = (light) => light > 50;

// The slider skips the greys in the middle, on which neither light nor dark
// text reads well: up to the half the window is dark, from there it is light.
const floorOf = (light) => (isLight(light) ? 0.86 + 0.125 * ((light - 50) / 50) : 0.15 + 0.17 * (light / 50));

function work(hex, light) {
  const { L, C, h } = oklch(hex);
  const day = isLight(light);
  const way = day ? -1 : 1;
  const floor = floorOf(light);
  // a grey leaves everything grey, a full colour tints it in full
  const tint = Math.min(1, C / 0.2);
  const t = { light: day };
  for (const [key, [step, chroma]] of Object.entries(day ? LIGHT : DARK)) t[key] = paint(floor + step, chroma * tint, h);

  // From lightness `from`, away from the surface, until it stands out `enough` on the chosen option
  const stand = (from, chroma, hue, enough) => {
    let at = from;
    let hexed = paint(at, chroma, hue);
    while (contrast(hexed, t.panelHi) < enough && at > 0 && at < 1) {
      at = Math.min(1, Math.max(0, at + way * 0.01));
      hexed = paint(at, chroma, hue);
    }
    return { at, hex: hexed };
  };
  t.text = stand(day ? 0.22 : 0.94, 0.02 * tint, h, 10).hex;
  t.soft = stand(day ? 0.4 : 0.8, 0.055 * tint, h, 6.5).hex;
  t.dim = stand(day ? 0.5 : 0.66, 0.06 * tint, h, 4.6).hex;
  const alarm = oklch('#ff3d5a');
  t.stop = stand(day ? 0.55 : alarm.L, alarm.C, alarm.h, 4.6).hex;

  // The accent: as it was picked where that can be seen, and always with a text that can be read on it.
  let accent = stand(day ? Math.min(0.66, Math.max(0.35, L)) : Math.min(0.9, Math.max(0.55, L)), C, h, 3);
  const dark = paint(0.12, 0.02 * tint, h);
  // in a light window it is dark enough for white, which looks clearer there than black
  const best = (on) => (day || contrast('#ffffff', on) >= contrast(dark, on) ? '#ffffff' : dark);
  while (contrast(best(accent.hex), accent.hex) < 4.5 && accent.at > 0.05 && accent.at < 0.95) {
    const at = accent.at + way * 0.005;
    accent = { at, hex: paint(at, C, h) };
  }
  t.on = best(accent.hex);
  // under the pointer the accent moves away from the text on it, so that only gets clearer
  t.fillUp = paint(accent.at + (t.on === '#ffffff' ? -0.05 : 0.05), C, h);

  const A = accent.at;
  const end = day ? 0.2 : 0.96;
  const beyond = (value) => (day ? Math.max(end, value) : Math.min(end, value));
  const small = stand(beyond(A + way * 0.1), C, h, 5.5);
  const between = (f) => paint(floor + (A - floor) * f, C * 0.95, h);
  t.tones = [
    // on a light window the same steps look fainter, so there they are larger
    ...(day ? [0.25, 0.48, 0.66, 0.78, 0.9] : [0.15, 0.3, 0.46, 0.62, 0.8]).map(between),
    accent.hex,
    paint(beyond(A + way * 0.05), C, h),
    small.hex,
    stand((small.at + end) / 2, C * 0.7, h, 7).hex,
    paint(end, C * 0.25, h),
  ];
  return t;
}

// The last look is kept: the window, the title and the field each ask for the same one.
let kept = null;

/** The look of the window: a colour (#rrggbb, or one of the old names) and how light it is, 0 to 100. */
export function theme(colour, light = 0) {
  const hex = hexOf(colour);
  const shine = Math.min(100, Math.max(0, Math.round(Number(light)) || 0));
  const key = `${hex} ${shine}`;
  if (kept?.key !== key) kept = { key, look: work(hex, shine) };
  return kept.look;
}

/** "#9146ff" as "145 70 255", for a colour with a see-through part in CSS. */
export function channels(hex) {
  return bytes(hex).join(' ');
}

// ---------------------------------------------------------------- the wheel: the hue around it, in degrees, the strength from its middle, 0 to 1

/** The place on the wheel where a colour is picked. */
export function toWheel(colour) {
  const [r, g, b] = bytes(hexOf(colour));
  const most = Math.max(r, g, b);
  const span = most - Math.min(r, g, b);
  if (!span) return { hue: 0, strength: 0 };
  const sixth = most === r ? ((g - b) / span + 6) % 6 : most === g ? (b - r) / span + 2 : (r - g) / span + 4;
  return { hue: sixth * 60, strength: span / most };
}

/** The colour at a place on the wheel, as #rrggbb. */
export function fromWheel({ hue, strength }) {
  const part = (n) => {
    const k = (n + hue / 60) % 6;
    return Math.round(255 * (1 - strength * Math.max(0, Math.min(k, 4 - k, 1))));
  };
  return `#${[5, 3, 1].map((n) => part(n).toString(16).padStart(2, '0')).join('')}`;
}

/** Dress the page: every colour of the window is one of these variables. */
export function wear(colour, light, root = document.documentElement) {
  const t = theme(colour, light);
  const set = (key, value) => root.style.setProperty(key, value);
  set('color-scheme', t.light ? 'light' : 'dark');
  set('--ink', t.ink);
  set('--panel', t.panel);
  set('--panel-hi', t.panelHi);
  set('--line', t.line);
  set('--line-hi', t.lineHi);
  set('--text', t.text);
  set('--soft', t.soft);
  set('--dim', t.dim);
  set('--stop', t.stop);
  t.tones.forEach((hex, step) => set(`--tone-${step}`, hex));
  set('--accent', t.tones[5]);
  set('--accent-up', t.fillUp);
  set('--accent-hi', t.tones[7]);
  set('--on-accent', t.on);
  set('--accent-rgb', channels(t.tones[5]));
  return t;
}
