// Makes the installer script ClaudeDo's installer is built from.
//
// The Tauri build tool carries its own installer script inside itself. That
// script shows a page when ClaudeDo is installed already, with "Uninstall
// before installing" picked beforehand. Left as it is, that choice starts the
// uninstaller of the version that is there, and that uninstaller takes the
// "Start with Windows" line out of the registry and offers a box "Delete the
// application data". An update of ClaudeDo must never cost a setting, so
// ClaudeDo is built from the same script with one addition: that page is left
// out when ClaudeDo is installed already. The new files are then written over
// the old ones, which is what the choice "Do not uninstall" on that page did.
//
// Nothing is typed over by hand. This tool takes the script out of the build
// tool that is on this PC, checks that it is the script it expects, and adds
// the one block after the one line it belongs to. Two files come out, in
// src-tauri/installer:
//
//   installer.stock.nsi   the script as the build tool carries it
//   installer.nsi         the same script with the addition (tauri.conf.json
//                         names this one as bundle.windows.nsis.template)
//
// Run it before every build, from the folder claudedo:
//
//   node tools/nsis-template.mjs            writes both files
//   node tools/nsis-template.mjs --check    writes nothing, says whether they are up to date
//
// It reads one file (cargo-tauri.exe), starts nothing and asks nothing of the
// network. When a newer build tool carries another script, the files change
// with it and this tool says so; when the line the addition belongs to is no
// longer there, it stops and writes nothing.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, '..', 'src-tauri', 'installer');
const cli = join(process.env.CARGO_HOME || join(homedir(), '.cargo'), 'bin', 'cargo-tauri.exe');

// How the script begins and how it ends inside the build tool.
const FIRST = 'Unicode true\nManifestDPIAware true\n';
const LAST_FUNCTION = '\nFunction CreateOrUpdateDesktopShortcut\n';
const END = '\nFunctionEnd\n';

// The lines the addition comes after. They are the script's own check for
// "nothing is installed yet": its last line leaves the page out for a first
// install, in the same way the addition does for every other one.
const AFTER = [
  '  ; Check if there is an existing installation, if not, abort the reinstall page',
  '  ReadRegStr $R0 SHCTX "${UNINSTKEY}" ""',
  '  ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"',
  '  ${IfThen} "$R0$R1" == "" ${|} Abort ${|}',
  '',
].join('\n');

const ADDED = [
  '',
  '  ; ClaudeDo: this page is left out when ClaudeDo is installed already, so an',
  '  ; update never starts the uninstaller of the version that is there. That',
  '  ; uninstaller takes the "Start with Windows" line out of the registry and',
  '  ; offers to delete the application data. Without this page the new files are',
  '  ; written over the old ones, which is what its choice "Do not uninstall" did.',
  '  ; Uninstalling stays possible from the list of installed apps in Windows.',
  '  Abort',
  '',
].join('\n');

// What has to be in the script, each exactly once, for it to be the script
// this tool knows.
const LANDMARKS = [
  '\nPage custom PageReinstall PageLeaveReinstall\n',
  '\nFunction PageReinstall\n',
  '\nFunction PageLeaveReinstall\n',
  '\n  compare_version:\n',
  '\nSection Install\n',
  '\nSection Uninstall\n',
];

function count(text, part) {
  return text.split(part).length - 1;
}

function stop(why) {
  console.error(`nsis-template: ${why}`);
  process.exit(1);
}

function stock() {
  if (!existsSync(cli)) stop(`the build tool is not at ${cli}`);
  const bytes = readFileSync(cli);
  const first = Buffer.from(FIRST, 'utf8');
  const start = bytes.indexOf(first);
  if (start === -1) stop('the build tool does not carry the installer script this tool knows (its beginning was not found)');
  if (bytes.indexOf(first, start + 1) !== -1) stop('the build tool carries the beginning of the installer script more than once');
  const last = bytes.indexOf(Buffer.from(LAST_FUNCTION, 'utf8'), start);
  if (last === -1) stop('the end of the installer script was not found in the build tool');
  const end = bytes.indexOf(Buffer.from(END, 'utf8'), last + LAST_FUNCTION.length);
  if (end === -1) stop('the end of the installer script was not found in the build tool');
  const raw = bytes.subarray(start, end + END.length);
  if (raw.includes(0)) stop('what was found in the build tool is not one piece of text');
  const text = raw.toString('utf8');
  if (!Buffer.from(text, 'utf8').equals(raw)) stop('what was found in the build tool is not plain text');
  if (text.includes('\r')) stop('the installer script in the build tool has other line ends than this tool expects');
  for (const mark of [...LANDMARKS, AFTER]) {
    const times = count(text, mark);
    if (times !== 1) stop(`the installer script in the build tool is not the one this tool knows: ${JSON.stringify(mark.trim().split('\n')[0])} is in it ${times} times, not once`);
  }
  if (text.includes('ClaudeDo')) stop('the installer script in the build tool already names ClaudeDo');
  return text;
}

function withAddition(text) {
  const at = text.indexOf(AFTER) + AFTER.length;
  const made = text.slice(0, at) + ADDED + text.slice(at);
  // the addition has to stand between the check for "nothing installed" and the comparing of versions
  const check = made.indexOf(AFTER);
  const abort = made.indexOf('\n  Abort\n', check);
  const compare = made.indexOf('\n  compare_version:\n');
  if (!(check < abort && abort < compare)) stop('the addition did not land where it belongs');
  return made;
}

function same(path, text) {
  return existsSync(path) && readFileSync(path, 'utf8') === text;
}

const plain = stock();
const made = withAddition(plain);
const files = [
  [join(out, 'installer.stock.nsi'), plain],
  [join(out, 'installer.nsi'), made],
];
const lines = (text) => text.split('\n').length - 1;
const added = lines(made) - lines(plain);

if (process.argv.includes('--check')) {
  const stale = files.filter(([path, text]) => !same(path, text)).map(([path]) => path);
  if (stale.length) stop(`not up to date with the build tool on this PC: ${stale.join(', ')}. Run this tool without --check.`);
  console.log(`nsis-template: up to date. The script has ${lines(plain)} lines, ClaudeDo's has ${added} more.`);
} else {
  mkdirSync(out, { recursive: true });
  for (const [path, text] of files) {
    const was = same(path, text);
    if (!was) writeFileSync(path, text, 'utf8');
    console.log(`nsis-template: ${was ? 'unchanged' : 'written'}  ${path}`);
  }
  console.log(`nsis-template: the script has ${lines(plain)} lines, ClaudeDo's has ${added} more.`);
}
