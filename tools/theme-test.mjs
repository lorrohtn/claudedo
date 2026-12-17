// Holds the colours of the window (ui/js/themes.js) to what they promise:
// whatever colour is picked and however light the window is, what is meant to
// be read can be read. It also holds the page to tools/surfaces.json, the list
// the program is tested against as well (store.rs), so that both paint the
// same window.
//
//   node tools/theme-test.mjs            test
//   node tools/theme-test.mjs --write    write surfaces.json again, after a change on purpose

import { readFileSync, writeFileSync } from 'node:fs';
import { NAMED, theme, contrast, hexOf, toWheel, fromWheel } from '../ui/js/themes.js';

const LIST = new URL('./surfaces.json', import.meta.url);
const rows = [...Object.keys(NAMED), '#ffffff', '#ffff00', '#0000ff', '#ff0000', '#2fa8ff', '#808080']
  .flatMap((colour) => [0, 35, 50, 51, 75, 100].map((light) => {
    const { ink, line } = theme(colour, light);
    return { colour, light, ink, line };
  }));
if (process.argv.includes('--write')) {
  writeFileSync(LIST, `[\n${rows.map((row) => `  ${JSON.stringify(row)}`).join(',\n')}\n]\n`);
}

const wrong = [];
const kept = JSON.parse(readFileSync(LIST, 'utf8'));
if (JSON.stringify(kept) !== JSON.stringify(rows)) wrong.push('surfaces.json is not what themes.js makes: see --write, and change store.rs along');

// every ten degrees of the wheel, from the middle to the edge, at every fifth place of the slider
const colours = [...Object.values(NAMED)];
for (let hue = 0; hue < 360; hue += 10) for (const strength of [0, 0.25, 0.5, 0.75, 1]) colours.push(fromWheel({ hue, strength }));
const least = {};
let looks = 0;
for (const colour of new Set(colours)) {
  for (let light = 0; light <= 100; light += light === 50 ? 1 : light === 51 ? 4 : 5) {
    const t = theme(colour, light);
    looks += 1;
    const need = (what, one, other, enough) => {
      const is = contrast(one, other);
      if (!(is >= (least[what] ?? Infinity))) least[what] = is;
      if (!(is >= enough)) wrong.push(`${colour} at ${light}: ${what} stands out ${is.toFixed(2)}, not ${enough}`);
    };
    for (const [on, surface] of [['the window', t.ink], ['a panel', t.panel], ['a chosen option', t.panelHi]]) {
      // white itself reaches 8.5 on the lightest chosen option of a dark window
      need(`text on ${on}`, t.text, surface, 8);
      need(`soft text on ${on}`, t.soft, surface, 6);
      need(`captions on ${on}`, t.dim, surface, 4.5);
      need(`small accent text on ${on}`, t.tones[7], surface, 4.5);
      need(`headings on ${on}`, t.tones[8], surface, 4.5);
      need(`the stop colour on ${on}`, t.stop, surface, 4.5);
      need(`the accent on ${on}`, t.tones[5], surface, 3);
    }
    need('text on the accent', t.on, t.tones[5], 4.5);
    need('text on the accent under the pointer', t.on, t.fillUp, 4.5);
    for (const hex of [...t.tones, t.ink, t.line, t.lineHi, t.on, t.fillUp]) if (!/^#[0-9a-f]{6}$/.test(hex)) wrong.push(`${colour} at ${light}: ${hex} is no colour`);
  }
}

// a place on the wheel and back
for (const colour of colours) {
  const there = fromWheel(toWheel(colour));
  if (toWheel(colour).strength === toWheel(there).strength && Math.abs(toWheel(colour).hue - toWheel(there).hue) < 1) continue;
  if (colour !== there && !Object.values(NAMED).includes(colour)) wrong.push(`${colour} comes back from the wheel as ${there}`);
}
for (const odd of ['lava', '#FFFFFF', '#fff', 'constructor', '', undefined, null, "#fffff'"]) if (hexOf(odd) !== NAMED.violet) wrong.push(`${odd} is taken for a colour`);

for (const [what, is] of Object.entries(least)) console.log(`${is.toFixed(2).padStart(6)}  ${what}`);
if (wrong.length) {
  console.error(`\n${wrong.length} wrong:\n${wrong.slice(0, 25).join('\n')}`);
  process.exit(1);
}
console.log(`\nall ${looks} looks can be read`);
