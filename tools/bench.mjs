// Where the time of ClaudeDo's tasks went, from its own log. Since 0.5.0.
//
//   node tools/bench.mjs [--log <file>] [--last <n>] [--since <yyyy-mm-dd>] [--json]
//
// It reads claudedo.log (by default the one in ClaudeDo's data folder) and
// writes one line per task and a sum: how long the task took, how much of
// that was Claude thinking, how much went to typing, clicking, waiting and
// looking, how long looks were held back, and how often Claude was asked
// for an answer. The log holds numbers and kinds of steps, never what was
// typed or seen, so neither does this. It only reads: it starts nothing,
// changes nothing and sends nothing anywhere.
//
// Run it before and after a change, on the same kind of tasks, to see what
// the change did.

import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const args = process.argv.slice(2);
const option = (name) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : undefined;
};
const datas = [
  process.env.APPDATA && join(process.env.APPDATA, 'com.claudedo.app', 'claudedo.log'),
  process.env.APPDATA && join(process.env.APPDATA, 'com.claudedo.app', 'claudedo.log'),
].filter(Boolean);
const file = option('--log') ?? datas.find((path) => existsSync(path));
if (!file || !existsSync(file)) {
  console.error('No log found. Give one with --log <file>.');
  process.exit(2);
}
const last = Number(option('--last') ?? 20);
const since = option('--since');
const asJson = args.includes('--json');

const seconds = (text) => {
  const number = Number.parseFloat(text);
  return Number.isFinite(number) ? number : 0;
};

/** The tasks in the log, in the order they ran. */
function tasks(text) {
  const all = [];
  let task = null;
  let print = null;
  for (const raw of text.split(/\r?\n/)) {
    const match = /^(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}) (.*)$/.exec(raw);
    if (!match) continue;
    const [, at, line] = match;
    let found;
    if ((found = /^run: task fingerprint ([0-9a-f]{16})$/.exec(line))) {
      print = found[1];
    } else if ((found = /^run: started with model (\S+) .*thinking (\S+),/.exec(line))) {
      task = { at, model: found[1], thinking: found[2], fingerprint: print, kinds: {}, steps: 0, waits: null };
      print = null;
      all.push(task);
    } else if (!task) {
      continue;
    } else if ((found = /^engine: result (\S+), (\d+|\?) turns, (\d+) refused/.exec(line))) {
      task.result = found[1];
      task.refused = Number(found[3]);
    } else if ((found = /^engine: rounds: (\d+) answers from claude, (\d+) tool calls/.exec(line))) {
      task.answers = Number(found[1]);
      task.calls = Number(found[2]);
    } else if ((found = /^engine: time: ([\d.]+) s in all, ([\d.]+) s of it waiting for claude's answers/.exec(line))) {
      task.model_s = seconds(found[2]);
    } else if ((found = /^engine: tokens: .*?(\d+) out, (\d+) of those thinking$/.exec(line))) {
      task.out = Number(found[1]);
    } else if ((found = /^run: ([\d.]+) s in all, ([\d.]+) s of it in (\d+) calls, ([\d.]+) s held before a look, ([\d.]+) s for the pointer$/.exec(line))) {
      task.whole_s = seconds(found[1]);
      task.in_calls_s = seconds(found[2]);
      task.steps = Number(found[3]);
      task.held_s = seconds(found[4]);
      task.pointer_s = seconds(found[5]);
    } else if ((found = /^run: calls by time: (.*)$/.exec(line))) {
      for (const part of found[1].split(', ')) {
        const kind = /^(.+) (\d+)x ([\d.]+) s$/.exec(part);
        if (kind) task.kinds[kind[1]] = { times: Number(kind[2]), s: seconds(kind[3]) };
      }
    } else if ((found = /^run: \d+ waits?, ([\d.]+) s allowed, ([\d.]+) s taken: (\d+) ended early, (\d+) ran out with the screen unchanged, (\d+) ran out with the screen still changing, (\d+) not watched/.exec(line))) {
      task.waits = { allowed_s: seconds(found[1]), taken_s: seconds(found[2]), early: Number(found[3]), unchanged: Number(found[4]), changing: Number(found[5]), unwatched: Number(found[6]) };
    }
  }
  return all.filter((one) => one.whole_s !== undefined);
}

let chosen = tasks(readFileSync(file, 'utf8'));
if (since) chosen = chosen.filter((task) => task.at >= since);
const fingerprints = chosen.map((task) => task.fingerprint).filter(Boolean);
chosen = chosen.slice(-Math.max(1, last));

const kindS = (task, kind) => task.kinds[kind]?.s ?? 0;
const typing = (task) => kindS(task, 'type') + kindS(task, 'shortcut') + kindS(task, 'login');
const mouse = (task) => kindS(task, 'click') + kindS(task, 'scroll') + kindS(task, 'move');
const looking = (task) => kindS(task, 'screenshot') + kindS(task, 'snapshot') + kindS(task, 'read');
const waiting = (task) => kindS(task, 'wait');

const rows = chosen.map((task) => ({
  at: task.at,
  result: task.result ?? '?',
  whole_s: task.whole_s,
  model_s: task.model_s ?? 0,
  typing_s: typing(task),
  mouse_s: mouse(task),
  wait_s: waiting(task),
  look_s: looking(task),
  other_s: Math.max(0, task.in_calls_s - typing(task) - mouse(task) - waiting(task) - looking(task)),
  held_s: task.held_s,
  pointer_s: task.pointer_s,
  steps: task.steps,
  answers: task.answers ?? null,
  out: task.out ?? null,
  waits: task.waits,
  thinking: task.thinking,
}));

if (asJson) {
  console.log(JSON.stringify({ log: file, tasks: rows }, null, 2));
  process.exit(0);
}

const pad = (value, width) => String(value).padStart(width);
const s = (value) => (Number.isFinite(value) ? value.toFixed(1) : '?');
console.log(`ClaudeDo bench, ${rows.length} task${rows.length === 1 ? '' : 's'} from ${file}`);
console.log('');
console.log(`${'started'.padEnd(19)} ${pad('result', 8)} ${pad('all s', 7)} ${pad('claude', 7)} ${pad('typing', 7)} ${pad('mouse', 6)} ${pad('waits', 6)} ${pad('looks', 6)} ${pad('held', 5)} ${pad('ptr', 5)} ${pad('steps', 5)} ${pad('answers', 7)}`);
for (const row of rows) {
  console.log(
    `${row.at} ${pad(row.result.slice(0, 8), 8)} ${pad(s(row.whole_s), 7)} ${pad(s(row.model_s), 7)} ${pad(s(row.typing_s), 7)} ${pad(s(row.mouse_s), 6)} ${pad(s(row.wait_s), 6)} ${pad(s(row.look_s), 6)} ${pad(s(row.held_s), 5)} ${pad(s(row.pointer_s), 5)} ${pad(row.steps, 5)} ${pad(row.answers ?? '-', 7)}`,
  );
}
const sum = (key) => rows.reduce((total, row) => total + (Number(row[key]) || 0), 0);
const whole = sum('whole_s');
if (rows.length && whole > 0) {
  const share = (value) => `${s(value)} s (${Math.round((value / whole) * 100)}%)`;
  const rest = whole - sum('model_s') - sum('typing_s') - sum('mouse_s') - sum('wait_s') - sum('look_s') - sum('other_s') - sum('held_s') - sum('pointer_s');
  console.log('');
  console.log(`Where ${s(whole)} s went, ${s(whole / rows.length)} s a task on average:`);
  console.log(`  claude thinking  ${share(sum('model_s'))}`);
  console.log(`  typing and keys  ${share(sum('typing_s'))}`);
  console.log(`  mouse            ${share(sum('mouse_s'))}`);
  console.log(`  waits            ${share(sum('wait_s'))}`);
  console.log(`  looks            ${share(sum('look_s'))}`);
  console.log(`  other tools      ${share(sum('other_s'))}`);
  console.log(`  held before look ${share(sum('held_s'))}`);
  console.log(`  pointer          ${share(sum('pointer_s'))}`);
  console.log(`  everything else  ${share(Math.max(0, rest))}`);
  const withAnswers = rows.filter((row) => row.answers);
  if (withAnswers.length) {
    const answers = withAnswers.reduce((total, row) => total + row.answers, 0);
    const steps = withAnswers.reduce((total, row) => total + row.steps, 0);
    console.log(`  ${answers} answers from claude for ${steps} steps: ${(steps / answers).toFixed(2)} steps per answer`);
  }
  const waits = rows.map((row) => row.waits).filter(Boolean);
  if (waits.length) {
    const count = (key) => waits.reduce((total, one) => total + one[key], 0);
    console.log(`  waits: ${count('early')} ended early, ${count('unchanged')} ran out unchanged, ${count('changing')} ran out changing, ${count('unwatched')} not watched`);
  }
}
if (fingerprints.length > 1) {
  const seen = new Map();
  for (const print of fingerprints) seen.set(print, (seen.get(print) ?? 0) + 1);
  const again = fingerprints.length - seen.size;
  console.log('');
  console.log(`Tasks that came back: ${again} of ${fingerprints.length} (${Math.round((again / fingerprints.length) * 100)}%), counted by fingerprint.`);
}
