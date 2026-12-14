// The art of the title: "Claude Do" set in UG Fortress, a TheDraw font from
// the DOS art scene, as the characters and the inks of its cells. The title in
// the window (wordmark.js) and the app icon (tools/make-icons.mjs) are both
// drawn from this, so the icon is made of the very blocks of the title.
// Data only: this file does nothing.

// The character in each cell.
export const TEXT = [
  ' ▄█▄     █▄       ▄▄       █▄  █▄  ▄▄      ▄▄▄▄▄       ▄▄       ▄▄▄    ',
  '▓▄▀██▄   ▓█▌      ▀██▄     ▓█▌ ▓█▌ ▀██▄    ▄▀▀▀█▌      ▀██▄    ▓█▀██▄  ',
  '▓█▌ ▀█▌  ▓█▌      ▓▄▀██▄   ▓█▌ ▓█▌ ▓▄▀██▄  ▓█▌         ▓▄▀██▄  ▓█▌ ▀██▌',
  '▓█▌      ▓█▌      ▓█▌ ▀██▌ ▓█▌ ▓█▌ ▓█▌ ▓█▌ ▓███▌       ▓█▌ ▓█▌ ▓█▌  ▓█▌',
  '▓█▌      ▓█▌      ▓██████▌ ▓█▌ ▓█▌ ▓█▌ ▓█▌ ▓█▌         ▓█▌ ▓█▌ ▓█▌  ▓█▌',
  '▓█▄  ██▌ ▓█▄  ██▌ ▓█▌  ▓█▌ ██▌ ██▌ ██▌▄██▌ ██▌         ██▌▄██▌ ▓█▄ ▄██▌',
  ' ▀███▀    ▀███▀   ▓█▌  ▓█▌ █▀▄██▀  ▓███▀   ▀████▌      ▓███▀    ▀███▀  ',
  '                   ▀    ▀                                              ',
];

// The ink of each cell, as a place in INKS.
export const INK = [
  '01110000011000000011000000011001100110000001111100000001100000001110000',
  '11111100011200000011110000011201120111100001111120000001111000011111100',
  '11201120011200000011111100011201120111111001120000000001111110011201112',
  '11200000011200000011201112011201120112011201111200000001120112011200112',
  '11200000011200000011111112011201120112011201120000000001120112011200112',
  '11100112011100112011200112011201120112111201120000000001121112011101112',
  '01111100001111100011200112011111100111110001111120000001111100001111100',
  '00000000000000000001000010000000000000000000000000000000000000000000000',
];

// The original's inks in order: light grey, blue, light blue. The light grey
// only ever sits on empty cells, so it needs no tone here.
export const INKS = ['', 'deep', 'bright'];
// How much of a cell a shade character covers with its ink.
export const COVER = { '▓': 75 };
