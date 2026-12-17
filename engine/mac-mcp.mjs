// ClaudeDo's eyes and mouse on macOS: what Windows-MCP is on Windows.
//
// A Model Context Protocol server over standard input and output (one line of
// JSON-RPC per message), started by Claude Code for one task. It offers the
// same tool names as Windows-MCP, so that ClaudeDo's rules (policy.rs) weigh
// the same calls the same way: Screenshot, Snapshot, DisplayInventory,
// WaitFor, Click, Scroll, Move, Clipboard, App and, only when the user's
// switches allow them, PowerShell (here: the macOS shell), FileSystem and
// Process. It has no keyboard tools: every key goes through ClaudeDo itself.
//
// Coordinates: Claude sees the screen in pictures that are made smaller to fit
// (SCALE below). Every place Claude names is in the pixels of those pictures,
// and is turned into screen points here before the mouse goes there.
//
// The native half, bin/mac-helper (mac-helper.swift), does the clicking and
// reads the accessibility tree; screencapture and sips, both part of macOS,
// take and shrink the pictures. Nothing is kept after the task: pictures go
// to a temporary folder and are deleted at once.

import { execFile } from 'node:child_process';
import { createInterface } from 'node:readline';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const HELPER = process.env.CLAUDEDO_MAC_HELPER || path.join(here, 'bin', 'mac-helper');
/** The tools the user's switches allow, from ClaudeDo (engine.rs); all when not said. */
const ALLOWED = (process.env.CLAUDEDO_TOOLS || '').split(',').map((t) => t.trim()).filter(Boolean);
/** The longest side a picture of the screen gets, in pixels. */
const LONGEST = 1456;

const run = (file, args, { timeout = 20_000, input, env } = {}) =>
  new Promise((resolve) => {
    const child = execFile(file, args, { timeout, maxBuffer: 32 * 1024 * 1024, encoding: 'utf8', env: env ?? process.env }, (error, stdout, stderr) => {
      resolve({ code: error ? (typeof error.code === 'number' ? error.code : 1) : 0, stdout: stdout ?? '', stderr: stderr ?? '', error });
    });
    if (input !== undefined) {
      child.stdin.end(input);
    }
  });

async function helper(...args) {
  const result = await run(HELPER, args.map(String));
  const line = result.stdout.trim().split('\n').pop() || '';
  let answer;
  try {
    answer = JSON.parse(line);
  } catch {
    throw new Error(`mac-helper ${args[0]} failed: ${(result.stderr || line || 'no answer').slice(0, 300)}`);
  }
  if (answer.ok !== true) {
    throw new Error(answer.error || `mac-helper ${args[0]} failed`);
  }
  return answer;
}

// ---------------------------------------------------------------- screens and scale

let screens = [];
let SCALE = 1;

async function measure() {
  screens = (await helper('displays')).displays;
  const widest = Math.max(...screens.map((s) => Math.max(s.width, s.height)), 1);
  SCALE = Math.min(1, LONGEST / widest);
}

/** A place in picture pixels → screen points. */
const toPoints = ([x, y]) => [Number(x) / SCALE, Number(y) / SCALE];
/** Screen points → picture pixels. */
const toPixels = (x, y) => [Math.round(x * SCALE), Math.round(y * SCALE)];

function point(value) {
  if (Array.isArray(value) && value.length === 2) return value.map(Number);
  if (typeof value === 'string') {
    const parts = value.replace(/[[\]()]/g, '').split(/[ ,]+/).filter(Boolean).map(Number);
    if (parts.length === 2 && parts.every(Number.isFinite)) return parts;
  }
  return null;
}

function numbers(value) {
  if (Array.isArray(value)) return value.map(Number);
  if (typeof value === 'string') return value.replace(/[[\]()]/g, '').split(/[ ,]+/).filter(Boolean).map(Number);
  if (typeof value === 'number') return [value];
  return null;
}

// ---------------------------------------------------------------- pictures

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'claudedo-'));
process.on('exit', () => fs.rmSync(tmp, { recursive: true, force: true }));
// Claude Code ends this server with a signal, and on a signal Node leaves
// without its 'exit' handlers: the folder, and a picture in it, would stay.
for (const signal of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(signal, () => process.exit(0));
let shot = 0;

/** The screens, for a look when there is more than one. */
const screenList = () => screens.length > 1
  ? `\nScreens (index: where it lies in these coordinates): ${screens.map((s) => {
    const [x, y] = toPixels(s.x, s.y);
    const [w, h] = toPixels(s.width, s.height);
    return `${s.index}: at (${x}, ${y}), ${w}x${h}${s.main ? ' (main)' : ''}`;
  }).join('; ')}. Look at another screen with display set to its index.`
  : '';

/** Take a picture of one screen, or of a region in picture pixels. */
async function picture({ display, region } = {}) {
  await measure();
  shot += 1;
  const raw = path.join(tmp, `s${shot}.png`);
  const small = path.join(tmp, `s${shot}.jpg`);
  const args = ['-x', '-t', 'png'];
  let width;
  let height;
  let left = 0;
  let top = 0;
  const edges = numbers(region);
  if (edges && edges.length === 4) {
    const [l, t] = toPoints([edges[0], edges[1]]);
    const [r, b] = toPoints([edges[2], edges[3]]);
    left = l;
    top = t;
    width = Math.max(1, r - l);
    height = Math.max(1, b - t);
    args.push('-R', `${Math.round(l)},${Math.round(t)},${Math.round(width)},${Math.round(height)}`);
  } else {
    const index = Math.max(0, Math.min(screens.length - 1, (numbers(display) ?? [0])[0] || 0));
    const screen = screens[index];
    left = screen.x;
    top = screen.y;
    width = screen.width;
    height = screen.height;
    args.push('-D', String(index + 1));
  }
  args.push(raw);
  const taken = await run('/usr/sbin/screencapture', args);
  if (taken.code !== 0 || !fs.existsSync(raw) || fs.statSync(raw).size === 0) {
    throw new Error('macOS did not give a picture of the screen. ClaudeDo needs Screen Recording: System Settings > Privacy & Security > Screen & System Audio Recording.');
  }
  const pixelsWide = Math.max(1, Math.round(width * SCALE));
  await run('/usr/bin/sips', ['--resampleWidth', String(pixelsWide), '-s', 'format', 'jpeg', '-s', 'formatOptions', '80', raw, '--out', small]);
  const data = fs.readFileSync(fs.existsSync(small) ? small : raw).toString('base64');
  const mime = fs.existsSync(small) ? 'image/jpeg' : 'image/png';
  fs.rmSync(raw, { force: true });
  fs.rmSync(small, { force: true });
  const [ox, oy] = toPixels(left, top);
  return { data, mime, ox, oy, w: pixelsWide, h: Math.round(height * SCALE) };
}

// ---------------------------------------------------------------- the accessibility tree

/** The numbered elements of the last Snapshot, for Click and friends by label. */
let labels = [];

async function snapshot() {
  await measure();
  const tree = await helper('tree', 'text');
  labels = tree.elements.map((e) => ({ ...e, px: toPixels(e.x, e.y) }));
  const lines = labels.map((e, i) => {
    const name = e.name ? ` "${e.name}"` : '';
    const value = e.value && e.value !== e.name ? ` value="${e.value}"` : '';
    const flags = `${e.focused ? ' focused' : ''}${e.enabled ? '' : ' disabled'}`;
    return `${i} ${e.role.replace(/^AX/, '')}${name}${value} at (${e.px[0]}, ${e.px[1]})${flags}`;
  });
  return `Program in front: ${tree.program}\nWindow: ${tree.window || '(no title)'}\n` +
    `Elements (label role "name" at (x, y) in screenshot pixels):\n${lines.join('\n') || '(none found)'}`;
}

function aim(input) {
  if (input.label !== undefined && input.label !== null) {
    const element = labels[Number(input.label)];
    if (!element) throw new Error(`There is no element ${input.label}: take a Snapshot first.`);
    return [element.x, element.y];
  }
  const at = point(input.loc);
  if (!at) return null;
  return toPoints(at);
}

// ---------------------------------------------------------------- the tools

/** pbcopy and pbpaste read and write UTF-8 only when the locale says so, and
 * ClaudeDo started from the Finder has no locale: é would become √©. */
const UTF8 = { ...process.env, LC_ALL: 'en_US.UTF-8' };

const text = (t) => ({ content: [{ type: 'text', text: String(t) }] });
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

const TOOLS = {
  Screenshot: {
    description: 'Take a picture of a screen (default the main one) or of a region. Places in the picture are the coordinates the other tools take.',
    schema: {
      type: 'object',
      properties: {
        display: { type: 'array', items: { type: 'integer' }, description: 'Which screen, by its index from DisplayInventory, e.g. [0]' },
        region: { type: 'array', items: { type: 'number' }, description: '[left, top, right, bottom] in screenshot pixels' },
      },
    },
    async run(input) {
      const p = await picture(input);
      const note = `Screen picture ${p.w}x${p.h} px, its top-left corner is at (${p.ox}, ${p.oy}) in the coordinates the other tools use.${screenList()}`;
      return { content: [{ type: 'image', data: p.data, mimeType: p.mime }, { type: 'text', text: note }] };
    },
  },
  Snapshot: {
    description: 'Read the window in front through the macOS accessibility tree: its buttons, fields, menus, links and text, numbered, with their places. Click, Scroll and Move take a label from here. With use_vision a screenshot comes along.',
    schema: {
      type: 'object',
      properties: {
        use_vision: { type: 'boolean', description: 'Add a screenshot of the main screen' },
        display: { type: 'array', items: { type: 'integer' } },
      },
    },
    async run(input) {
      const said = await snapshot();
      if (input.use_vision) {
        const p = await picture({ display: input.display });
        return { content: [{ type: 'text', text: said }, { type: 'image', data: p.data, mimeType: p.mime }] };
      }
      return text(said);
    },
  },
  DisplayInventory: {
    description: 'List the screens: index, name, and where each lies in screenshot coordinates.',
    schema: { type: 'object', properties: {} },
    async run() {
      await measure();
      return text(screens.map((s) => {
        const [x, y] = toPixels(s.x, s.y);
        const [w, h] = toPixels(s.width, s.height);
        return `${s.index}: ${s.name}${s.main ? ' (main)' : ''}, at (${x}, ${y}), ${w}x${h}`;
      }).join('\n'));
    },
  },
  WaitFor: {
    description: 'Wait until a window with a title, or a text in the window in front, appears or is gone. At most 30 seconds.',
    schema: {
      type: 'object',
      properties: {
        condition: { type: 'string', enum: ['window', 'window_gone', 'text', 'text_gone'] },
        window_name: { type: 'string' },
        text: { type: 'string' },
        timeout: { type: 'number', description: 'Seconds, at most 30' },
      },
      required: ['condition'],
    },
    async run(input) {
      const until = Date.now() + Math.min(30, Math.max(1, Number(input.timeout) || 10)) * 1000;
      const wanted = String(input.window_name ?? input.text ?? '').toLowerCase();
      const condition = String(input.condition);
      while (Date.now() < until) {
        let there;
        if (condition.startsWith('window')) {
          const { windows } = await helper('windows');
          there = windows.some((w) => `${w.program} ${w.title}`.toLowerCase().includes(wanted));
        } else {
          const tree = await helper('tree', 'text');
          there = tree.elements.some((e) => `${e.name} ${e.value}`.toLowerCase().includes(wanted));
        }
        if (there !== condition.endsWith('_gone')) return text(`Done: ${condition} "${wanted}".`);
        await pause(500);
      }
      return { ...text(`Not seen in time: ${condition} "${wanted}".`), isError: true };
    },
  },
  Click: {
    description: 'Click at a place (loc, screenshot pixels) or on a numbered element from Snapshot (label). clicks: 1 single, 2 double, 3 triple, 0 only moves there.',
    schema: {
      type: 'object',
      properties: {
        loc: { type: 'array', items: { type: 'number' }, description: '[x, y]' },
        label: { type: 'integer' },
        button: { type: 'string', enum: ['left', 'right', 'middle'] },
        clicks: { type: 'integer', minimum: 0, maximum: 3 },
      },
    },
    async run(input) {
      const at = aim(input);
      if (!at) throw new Error('Give loc [x, y] or a label.');
      // at most a triple click: a helper stopped halfway would leave a button down
      const clicks = Math.max(0, Math.min(3, Math.trunc(Number(input.clicks ?? 1)) || 0));
      await helper('click', at[0], at[1], input.button ?? 'left', clicks);
      return text('Clicked.');
    },
  },
  Scroll: {
    description: 'Scroll at a place (or where the pointer is). type vertical or horizontal; direction up, down, left or right; wheel_times notches.',
    schema: {
      type: 'object',
      properties: {
        loc: { type: 'array', items: { type: 'number' } },
        label: { type: 'integer' },
        type: { type: 'string', enum: ['vertical', 'horizontal'] },
        direction: { type: 'string', enum: ['up', 'down', 'left', 'right'] },
        wheel_times: { type: 'integer', minimum: 1, maximum: 30 },
      },
    },
    async run(input) {
      let at = aim(input);
      if (!at) {
        const c = await helper('cursor');
        at = [c.x, c.y];
      }
      const times = Math.max(1, Math.min(30, Number(input.wheel_times) || 1)) * 3;
      const way = input.direction ?? 'down';
      const dy = way === 'up' ? times : way === 'down' ? -times : 0;
      const dx = way === 'left' ? times : way === 'right' ? -times : 0;
      await helper('scroll', at[0], at[1], dx, dy);
      return text('Scrolled.');
    },
  },
  Move: {
    description: 'Move the pointer to loc, or with drag true hold the left button and drag from from_loc (or where the pointer is) to loc.',
    schema: {
      type: 'object',
      properties: {
        loc: { type: 'array', items: { type: 'number' } },
        label: { type: 'integer' },
        from_loc: { type: 'array', items: { type: 'number' } },
        drag: { type: 'boolean' },
      },
    },
    async run(input) {
      const to = aim(input);
      if (!to) throw new Error('Give loc [x, y] or a label.');
      if (input.drag) {
        let from = point(input.from_loc);
        if (from) {
          from = toPoints(from);
        } else {
          const c = await helper('cursor');
          from = [c.x, c.y];
        }
        await helper('drag', from[0], from[1], to[0], to[1]);
        return text('Dragged.');
      }
      await helper('move', to[0], to[1]);
      return text('Moved.');
    },
  },
  Clipboard: {
    description: 'Put text on the clipboard (mode set). Paste it with press_keys cmd+v.',
    schema: {
      type: 'object',
      properties: { mode: { type: 'string', enum: ['get', 'set'] }, text: { type: 'string' } },
      required: ['mode'],
    },
    async run(input) {
      if (input.mode === 'set') {
        await run('/usr/bin/pbcopy', [], { input: String(input.text ?? ''), env: UTF8 });
        return text('The text is on the clipboard.');
      }
      const got = await run('/usr/bin/pbpaste', [], { env: UTF8 });
      return text(got.stdout.slice(0, 8000));
    },
  },
  App: {
    description: 'Programs and their windows. mode launch: start a program by name (e.g. "Safari", "Notes"). mode switch: bring a running program to the front. mode resize: move/resize the front window of a program (window_loc [x, y], window_size [w, h], in screenshot pixels). Without a name it lists the running programs.',
    schema: {
      type: 'object',
      properties: {
        mode: { type: 'string', enum: ['launch', 'switch', 'resize'] },
        name: { type: 'string' },
        window_loc: { type: 'array', items: { type: 'number' } },
        window_size: { type: 'array', items: { type: 'number' } },
      },
    },
    async run(input) {
      const mode = input.mode ?? 'launch';
      const name = typeof input.name === 'string' ? input.name.trim() : '';
      if (mode === 'resize') {
        await measure();
        const at = point(input.window_loc);
        const size = point(input.window_size);
        const [x, y] = at ? toPoints(at) : ['-', '-'];
        const [w, h] = size ? toPoints(size) : ['-', '-'];
        const done = await helper('resize', name || '-', x, y, w, h);
        const [px, py] = toPixels(done.x, done.y);
        const [pw, ph] = toPixels(done.width, done.height);
        return text(`${done.program}: window at (${px}, ${py}), ${pw}x${ph}.`);
      }
      if (!name) {
        const { apps } = await helper('apps');
        return text(apps.map((a) => `${a.name}${a.front ? ' (in front)' : ''}${a.hidden ? ' (hidden)' : ''}`).join('\n'));
      }
      if (mode === 'switch') {
        const done = await helper('activate', name);
        return text(`${done.name} is in front.`);
      }
      const opened = await run('/usr/bin/open', ['-a', name]);
      if (opened.code !== 0) throw new Error(`macOS could not start "${name}": ${opened.stderr.trim().slice(0, 200)}`);
      await pause(1200);
      try {
        await helper('activate', name);
      } catch {
        // started, but under another name: it is in front anyway as a rule
      }
      return text(`${name} was started.`);
    },
  },
  PowerShell: {
    description: 'Run a command in the macOS shell (zsh) and get its output. Use macOS commands (ls, open, osascript, defaults, ...), not Windows PowerShell.',
    schema: {
      type: 'object',
      properties: { command: { type: 'string' }, timeout: { type: 'number', description: 'Seconds, at most 120' } },
      required: ['command'],
    },
    async run(input) {
      const seconds = Math.min(120, Math.max(1, Number(input.timeout) || 30));
      const done = await run('/bin/zsh', ['-lc', String(input.command)], { timeout: seconds * 1000 });
      const said = `${done.stdout}${done.stderr ? `\n[stderr]\n${done.stderr}` : ''}`.slice(0, 12000);
      return { ...text(`exit code ${done.code}\n${said}`), isError: done.code !== 0 };
    },
  },
  FileSystem: {
    description: 'Files: mode list (a folder), read, write or append (a text file).',
    schema: {
      type: 'object',
      properties: {
        mode: { type: 'string', enum: ['list', 'read', 'write', 'append'] },
        path: { type: 'string' },
        content: { type: 'string' },
      },
      required: ['mode', 'path'],
    },
    async run(input) {
      const target = String(input.path).replace(/^~(?=\/|$)/, os.homedir());
      switch (input.mode) {
        case 'list':
          return text(fs.readdirSync(target, { withFileTypes: true }).map((e) => `${e.isDirectory() ? '[dir] ' : ''}${e.name}`).join('\n') || '(empty)');
        case 'read':
          return text(fs.readFileSync(target, 'utf8').slice(0, 50_000));
        case 'write':
          fs.writeFileSync(target, String(input.content ?? ''));
          return text(`Written: ${target}`);
        case 'append':
          fs.appendFileSync(target, String(input.content ?? ''));
          return text(`Appended: ${target}`);
        default:
          throw new Error('mode is list, read, write or append');
      }
    },
  },
  Process: {
    description: 'Processes: mode list (with a name to filter) or kill (by pid or name).',
    schema: {
      type: 'object',
      properties: { mode: { type: 'string', enum: ['list', 'kill'] }, name: { type: 'string' }, pid: { type: 'integer' } },
      required: ['mode'],
    },
    async run(input) {
      if (input.mode === 'kill') {
        // pkill reads a name as a pattern, and ".*" is every program of the user: the name is meant as it is written
        const done = input.pid ? await run('/bin/kill', [String(input.pid)]) : await run('/usr/bin/pkill', ['-x', String(input.name ?? '').replace(/[.*+?^${}()|[\]\\]/g, '\\$&')]);
        return { ...text(done.code === 0 ? 'Ended.' : `Not ended: ${done.stderr.trim()}`), isError: done.code !== 0 };
      }
      const done = await run('/bin/ps', ['-axo', 'pid,pcpu,rss,comm']);
      const wanted = String(input.name ?? '').toLowerCase();
      return text(done.stdout.split('\n').filter((l, i) => i === 0 || !wanted || l.toLowerCase().includes(wanted)).slice(0, 200).join('\n'));
    },
  },
};

const offered = () => Object.entries(TOOLS).filter(([name]) => ALLOWED.length === 0 || ALLOWED.includes(name));

// ---------------------------------------------------------------- the protocol

const send = (message) => process.stdout.write(`${JSON.stringify(message)}\n`);
const reply = (id, result) => send({ jsonrpc: '2.0', id, result });

async function handle(message) {
  const { id, method, params } = message;
  if (id === undefined || id === null) return; // a notification
  switch (method) {
    case 'initialize':
      reply(id, {
        protocolVersion: params?.protocolVersion ?? '2025-06-18',
        capabilities: { tools: {} },
        serverInfo: { name: 'claudedo-mac', version: '0.1.0' },
      });
      return;
    case 'ping':
      reply(id, {});
      return;
    case 'tools/list':
      reply(id, { tools: offered().map(([name, t]) => ({ name, description: t.description, inputSchema: t.schema })) });
      return;
    case 'tools/call': {
      const name = params?.name;
      const tool = offered().find(([n]) => n === name)?.[1];
      if (!tool) {
        reply(id, { ...text(`There is no tool ${name}.`), isError: true });
        return;
      }
      try {
        reply(id, await tool.run(params?.arguments ?? {}));
      } catch (error) {
        reply(id, { ...text(String(error?.message ?? error)), isError: true });
      }
      return;
    }
    default:
      send({ jsonrpc: '2.0', id, error: { code: -32601, message: `unknown method ${method}` } });
  }
}

const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
lines.on('line', (line) => {
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    return;
  }
  handle(message).catch((error) => {
    if (message?.id !== undefined) send({ jsonrpc: '2.0', id: message.id, error: { code: -32603, message: String(error?.message ?? error) } });
  });
});
lines.on('close', () => process.exit(0));
