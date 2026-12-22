// Checks where a built claudedo.exe gets its Windows libraries from.
//
// Since 0.5.1 the program is linked so that Windows looks for the libraries
// it needs in the system folder only (build.rs, /DEPENDENTLOADFLAG:0x800).
// A library of the same name that somebody puts next to claudedo.exe, in a
// folder the user can write in, is then not loaded in its place. That only
// works out when every library the program asks for is one of Windows' own:
// one that is not in the system folder would keep the program from starting.
//
// This reads the bytes of the file it is given and looks whether files exist
// in the system folder. It starts nothing and loads nothing.
//
//   node tools/dll-check.mjs <program file>
//
// It says how the program was linked and which libraries it names, and ends
// with 1 when the flag is missing or a library is not Windows' own.

import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const [, , programPath] = process.argv;
if (!programPath) {
  console.error('usage: node tools/dll-check.mjs <program file>');
  process.exit(2);
}

const bytes = readFileSync(programPath);
const headerAt = bytes.readUInt32LE(0x3c);
if (bytes.toString('latin1', headerAt, headerAt + 4) !== 'PE\u0000\u0000') {
  console.error('not a Windows program file');
  process.exit(2);
}
const sectionCount = bytes.readUInt16LE(headerAt + 6);
const optionalSize = bytes.readUInt16LE(headerAt + 20);
const optionalAt = headerAt + 24;
if (bytes.readUInt16LE(optionalAt) !== 0x20b) {
  console.error('not a 64-bit program file');
  process.exit(2);
}
const directoriesAt = optionalAt + 112;
const directory = (n) => ({ at: bytes.readUInt32LE(directoriesAt + n * 8), size: bytes.readUInt32LE(directoriesAt + n * 8 + 4) });

const sections = [];
for (let n = 0; n < sectionCount; n += 1) {
  const at = optionalAt + optionalSize + n * 40;
  sections.push({ start: bytes.readUInt32LE(at + 12), size: Math.max(bytes.readUInt32LE(at + 8), bytes.readUInt32LE(at + 16)), raw: bytes.readUInt32LE(at + 20) });
}
/** Where in the file the byte is that stands at this place in memory. */
function inFile(place) {
  const section = sections.find((one) => place >= one.start && place < one.start + one.size);
  if (!section) throw new Error(`nothing in the file stands at ${place.toString(16)}`);
  return place - section.start + section.raw;
}
function textAt(place) {
  const from = inFile(place);
  let to = from;
  while (bytes[to] !== 0) to += 1;
  return bytes.toString('latin1', from, to);
}

// the libraries the program names: the ones Windows loads with it, and the
// ones it only loads when they are first used
const libraries = new Map();
const imports = directory(1);
if (imports.at) {
  for (let at = inFile(imports.at); bytes.readUInt32LE(at + 12) !== 0; at += 20) libraries.set(textAt(bytes.readUInt32LE(at + 12)).toLowerCase(), 'with the program');
}
const later = directory(13);
if (later.at) {
  for (let at = inFile(later.at); bytes.readUInt32LE(at + 4) !== 0; at += 32) {
    const name = textAt(bytes.readUInt32LE(at + 4)).toLowerCase();
    if (!libraries.has(name)) libraries.set(name, 'when first used');
  }
}

// how the program was linked: where Windows looks for those libraries
const config = directory(10);
let flags = null;
if (config.at) {
  const at = inFile(config.at);
  // the field is there in every program file built in the last years
  if (bytes.readUInt32LE(at) >= 80) flags = bytes.readUInt16LE(at + 78);
}

const systemRoot = process.env.SystemRoot || process.env.windir || 'C:\\Windows';
const system = join(systemRoot, 'System32');
const sets = /^(api|ext)-ms-/;
let wrong = 0;
const rows = [...libraries.keys()].sort();
for (const name of rows) {
  const own = sets.test(name) || existsSync(join(system, name));
  if (!own) {
    wrong += 1;
    console.log(`NOT WINDOWS' OWN  ${name}  (${libraries.get(name)})`);
  }
}
const lateOnes = rows.filter((name) => libraries.get(name) === 'when first used');
console.log(`${rows.length} libraries named, ${rows.filter((name) => sets.test(name)).length} of them sets of Windows' own, ${lateOnes.length} only loaded when first used`);
console.log(flags === null ? 'where Windows looks for them: the file does not say' : `where Windows looks for them: 0x${flags.toString(16)}${flags === 0x800 ? ' (the system folder only)' : ''}`);
if (flags !== 0x800) {
  wrong += 1;
  console.log('NOT LINKED to load from the system folder only');
}
console.log(wrong ? `${wrong} things wrong` : 'every library is one of Windows\' own, and they are loaded from the system folder only');
process.exit(wrong ? 1 : 0);
