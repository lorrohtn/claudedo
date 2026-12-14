// The colours the window can wear (since 0.4.11). Each theme is one colour in
// ten tones, darkest first, and the dark surfaces and the greys of the text
// tinted with that same colour. Everything that has a colour takes it from
// here: the window (as the CSS variables below), the title, the moving ASCII
// field behind it (field.js) and the line around the screen while Claude works
// (veil.js). Worked out in OKLCH, so every theme has its tones at the same
// steps of lightness; violet is the colour ClaudeDo always had.
//
// The tones, by place:
//   0, 1     the deepest shade: the shadow side of the title
//   2        deep: the body of the title
//   3, 4     dark, for the faint parts of the field
//   5        the accent: buttons, switches, the line around the screen
//   6        the accent under the pointer
//   7        the accent as small text, and the light side of the title
//   8, 9     pale: the highlights of the field
//
// The program knows the names (store.rs, THEMES): keep both lists the same.

export const THEMES = {
  violet: {
    name: 'Violet', on: '#ffffff',
    tones: ['#22004a', '#350e66', '#4400aa', '#6222b5', '#7a36db', '#9146ff', '#a260ff', '#b592ff', '#d2c3ff', '#ede7ff'],
    ink: '#0c0914', panel: '#171027', panelHi: '#231940', line: '#2d2149', lineHi: '#46357a', text: '#ece6fa', soft: '#b9aed6', dim: '#8f84ae',
  },
  blue: {
    name: 'Sapphire', on: '#ffffff',
    tones: ['#031545', '#092761', '#063688', '#104dac', '#1a64d0', '#217bf4', '#348bfe', '#64a6fe', '#aed1fe', '#dfedfe'],
    ink: '#060b15', panel: '#071529', panelHi: '#092043', line: '#11294d', lineHi: '#17427e', text: '#dfebfd', soft: '#9fb7da', dim: '#748db2',
  },
  aqua: {
    name: 'Aqua', on: '#04161c',
    tones: ['#001f27', '#003641', '#024e5c', '#016b7c', '#0b8a9d', '#05b9cf', '#05c9df', '#67dfef', '#a3e9f1', '#d4f2f5'],
    ink: '#020e10', panel: '#01191d', panelHi: '#01272c', line: '#013037', lineHi: '#034d57', text: '#d8eff3', soft: '#8fbfc8', dim: '#62959f',
  },
  green: {
    name: 'Emerald', on: '#03170e',
    tones: ['#002117', '#023929', '#02523b', '#01714f', '#059163', '#06c281', '#30d289', '#7be4a6', '#afecc1', '#daf3df'],
    ink: '#040e08', panel: '#031a0f', panelHi: '#002918', line: '#04331f', lineHi: '#025133', text: '#ddefe4', soft: '#9bbfab', dim: '#6f9680',
  },
  gold: {
    name: 'Gold', on: '#1a1204',
    tones: ['#281600', '#452b02', '#654102', '#8a5c03', '#b07802', '#efad32', '#fbbd48', '#f8c973', '#fadda9', '#fcf1d9'],
    ink: '#100a04', panel: '#1e1302', panelHi: '#2f1e01', line: '#392602', lineHi: '#5b3d00', text: '#f2e8da', soft: '#c6b295', dim: '#9d8869',
  },
  rose: {
    name: 'Rose', on: '#ffffff',
    tones: ['#340128', '#4f0e3c', '#721053', '#95246b', '#ba3782', '#e8519f', '#f861a7', '#fe8fb9', '#ffb6cc', '#ffe3e9'],
    ink: '#12070c', panel: '#230c17', panelHi: '#371225', line: '#411b2d', lineHi: '#6a2949', text: '#f8e3eb', soft: '#d0a8b9', dim: '#a87e8f',
  },
};

export const FIRST = 'violet';

/** The theme by its name; an unknown name is the first one. */
export function theme(name) {
  return THEMES[name] || THEMES[FIRST];
}

/** "#9146ff" as "145 70 255", for a colour with a see-through part in CSS. */
export function channels(hex) {
  return [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16)).join(' ');
}

/** Dress the page in a theme: every colour of the window is one of these variables. */
export function wear(name, root = document.documentElement) {
  const t = theme(name);
  const set = (key, value) => root.style.setProperty(key, value);
  set('--ink', t.ink);
  set('--panel', t.panel);
  set('--panel-hi', t.panelHi);
  set('--line', t.line);
  set('--line-hi', t.lineHi);
  set('--text', t.text);
  set('--soft', t.soft);
  set('--dim', t.dim);
  t.tones.forEach((hex, step) => set(`--tone-${step}`, hex));
  set('--accent', t.tones[5]);
  set('--accent-up', t.tones[6]);
  set('--accent-hi', t.tones[7]);
  set('--on-accent', t.on);
  set('--accent-rgb', channels(t.tones[5]));
  return t;
}
