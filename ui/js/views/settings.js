import { h, keyName } from '../dom.js';
import { askTwice } from '../confirm.js';
import { spoken, spokenChoices } from '../voice.js';
import { hexOf, toWheel, fromWheel } from '../themes.js';

/** ClaudeDo runs on a Mac: the parts and the words of macOS. */
const MAC = /Mac/.test(navigator.platform || navigator.userAgent);

// The parts a task needs, under the names the program reports them by, and
// what brings a missing one in. `engine` is what the program said: it knows
// where ClaudeDo's engine folder is, or where it looked for it.
const PARTS = [
  ['node', 'Node.js', () => 'Install Node.js, version 20 or newer.'],
  ['link', 'Claude Agent SDK', (engine) => (engine.folderFound
    ? `Open a terminal in ${engine.folder} and run: npm install`
    : `ClaudeDo's engine folder, with sidecar.mjs and package.json in it, belongs at ${engine.folder}`)],
  ['claude', 'Claude Code', () => (MAC ? 'Comes with the Claude Agent SDK. Without that: install Claude Code for this Mac account.' : 'Comes with the Claude Agent SDK. Without that: install Claude Code for this Windows account.')],
  MAC
    ? ['windowsMcp', 'Screen and mouse', (engine) => `mac-mcp.mjs and bin/mac-helper belong in ${engine.folder}. Building ClaudeDo again (cargo build) makes bin/mac-helper.`]
    : ['windowsMcp', 'Windows-MCP', () => 'Run in a terminal: uv tool install windows-mcp'],
  MAC
    ? ['keys', 'Keyboard', () => 'Allow ClaudeDo in System Settings, Privacy & Security, Accessibility.']
    : ['keys', 'Typing script', (engine) => `ClaudeDo's own keys.ps1 belongs in ${engine.folder}, unchanged, and needs Windows PowerShell. Installing ClaudeDo again puts it back.`],
];

// What Claude may do on top of seeing the screen and using the mouse, the
// keyboard, windows and the clipboard (putting text on it and pasting; since
// 0.4.7 Claude does not read it). Searching the web starts switched on;
// the three that reach into this PC start switched off.
const EXTRAS = [
  ['web', 'Search the web'],
  ['powershell', MAC ? 'Run Terminal (zsh) commands, start programs directly' : 'Run PowerShell commands, start programs directly'],
  ['files', 'Read and write files directly'],
  ['system', MAC ? 'End processes' : 'Change registry, end processes'],
];
const ABOUT_WEB = 'Search the web: Claude looks things up by itself, as it does in the Claude app. '
  + `The search runs at Anthropic, so what Claude searches for goes there. Nothing on this ${MAC ? 'Mac' : 'PC'} is touched by it.`;

const MODIFIERS = ['Control', 'Alt', 'Shift', 'Meta'];
// Keys that are pressed on the way to a combination, or by mistake, and are no
// part of one: the recorder goes on listening past them (fn and the globe key
// on a Mac, Caps Lock everywhere).
const PASSING = ['CapsLock', 'Fn', 'FnLock', 'Hyper', 'Super', 'Symbol', 'SymbolLock', 'NumLock', 'ScrollLock', 'AltGraph', 'OS', 'Unidentified', 'Dead', 'Process'];
const NAMED = {
  Delete: 'Delete', Insert: 'Insert', Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown',
  Space: 'Space', Backspace: 'Backspace', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right',
};
// The keys that can be the hotkey with nothing held. The program has the same list.
const ALONE = ['Home', 'End', 'Insert', 'PageUp', 'PageDown'];
const NOT_A_HOTKEY = MAC ? 'Hold Cmd, Ctrl or Option (Shift may be held too) and press a letter, a digit, an F-key, Space or an arrow. On their own only Home (fn+←), End (fn+→), Page Up and Page Down can be the hotkey.' : 'Use Ctrl, Alt or Win together with a key. On their own only Home, End, Insert, Page Up and Page Down can be the hotkey.';

const TEST = 'Test the Esc key';
const ABOUT_TEST = MAC ? 'Some windows may keep the keyboard to themselves. '
  + 'The test listens for 10 seconds, so you can press Esc in the window Claude is going to work in.' : 'Some windows keep the keyboard to themselves, a Remote Desktop in full screen for one. '
  + 'ClaudeDo takes Remote Desktop out of full screen while Claude works, and puts it back after. '
  + 'The test listens for 10 seconds, so you can press Esc in the window Claude is going to work in.';
const ABOUT_CLAUDE = 'Claude works through Claude Code, with a Claude sign-in that is ClaudeDo\'s own: the Claude app and Claude Code in a terminal keep theirs. '
  + 'ClaudeDo itself makes no connection to the internet.';
const SIGNING_IN = MAC ? 'Claude Code opened its sign-in in Terminal. Finish it there and in your browser. This list is read again when that window closes.' : 'Claude Code opened its sign-in in a console window. Finish it there and in your browser. This list is read again when that window closes.';
const SWITCHING = (MAC ? 'ClaudeDo signed out, and Claude Code opened its sign-in in Terminal. ' : 'ClaudeDo signed out, and Claude Code opened its sign-in in a console window. ')
  + 'Your browser signs in with the account claude.ai has open there: check that it is the one you want before you approve. '
  + 'This list is read again when that window closes.';
// Claude Code's word for a subscription, as people know it
const PLANS = { max: 'Claude Max', pro: 'Claude Pro', team: 'Team', enterprise: 'Enterprise', free: 'Claude Free' };

/** Which account ClaudeDo is signed in with, in one line: the address, the subscription and the organisation. */
function whose(engine) {
  if (engine?.signedIn !== true || !engine.email) return '';
  const plan = engine.plan ? PLANS[engine.plan] || capital(engine.plan) : '';
  // a personal account has an organisation named after its address: no need to say it twice
  const org = engine.org && !engine.org.includes(engine.email) ? engine.org : '';
  return [engine.email, [plan, org].filter(Boolean).join(', ')].filter(Boolean).join(' · ');
}
const START_WITH_WINDOWS = MAC ? 'macOS then starts ClaudeDo when you log in, without its window. It waits in the menu bar for the hotkey. The switch puts one file in your own LaunchAgents folder.' : 'Windows then starts ClaudeDo when you sign in, without its window. It waits in the tray for the hotkey. '
  + 'The switch puts one line in your own Windows start-up list. On a managed PC, security software may report a program that does that.';
const ABOUT_AHEAD = 'ClaudeDo then starts Claude Code and the engine as soon as you type a message, so the task begins a few seconds sooner. '
  + 'They get no task until you send one, and they are ended when you hide this window or stop typing for three minutes.';
// Rules of the user's own, which go along with every task. The program keeps
// the same most.
const MOST_RULES = 4000;
const RULES_EXAMPLE = 'Keep your answers short.\nAsk me before you close a window or restart anything.';
const ABOUT_RULES = 'Claude gets these with every task, after ClaudeDo\'s own rules: how you want it to work and to answer. '
  + 'They cannot switch on what is off under Claude may. Used from your next message on.';
const ABOUT_WATCH = 'While Claude waits for something that takes long, such as a logon or a page that loads, ClaudeDo watches the screen '
  + 'and ends the wait as soon as the screen has changed and stands still again, or as soon as the text Claude waits for is there. '
  + 'After a click or a key press, Claude looks as soon as the screen has answered. '
  + 'For that it takes pictures of the window Claude works on. They stay in memory, are never saved or sent, and are gone when the task ends. '
  + 'Off: a wait takes as long as Claude asked for, Claude cannot wait for a text, and a look waits a fixed moment. '
  + 'Only when Claude asks to read the text on the screen is it copied once, as for a Screenshot.';
const ABOUT_TURBO = 'Claude answers faster: the same model, in the fast mode of Claude Code. '
  + 'It is paid from the extra usage of your Claude account, apart from your subscription: roughly a dollar for a typical task, several for a long one. '
  + 'It only works when extra usage is on for your account and your organisation allows fast mode; otherwise Claude runs at its normal speed. '
  + 'Used from your next message on.';
const ABOUT_TALKING = 'The microphone button next to Send, or the microphone key under Keys, writes down what you say, so you can talk instead of type. '
  + 'What you say appears in grey while you talk, and turns white when you are done. '
  + `ClaudeDo does that on this ${MAC ? 'Mac' : 'PC'}: the microphone is open only while you record, and the sound is never saved or sent. `
  + 'Pick the language you talk in. Auto tells it by ear, which takes a little longer.';
const ABOUT_FONT = 'OpenDyslexic, the typeface the Claude app calls "Dyslexic friendly", is for what Claude says, and the rest of the window is in Inter. Inter and '
  + (MAC ? 'San Francisco, the Mac\'s own,' : 'Segoe UI, the one of Windows,') + ' are for the whole window.';
const ABOUT_COLOUR = 'Drag over the wheel to pick a colour; the middle is without colour. The window, the title, the background and the line around the screen while Claude works all take it. '
  + 'Text is always kept clear enough to read: on a very light or very dark window the colour may be shown a little darker or lighter than you picked it.';
const ABOUT_AUTO_SEND = 'On: when you end talking with the microphone button, the microphone key or Enter, '
  + 'the message is sent to Claude as soon as your words stand in the box, and Claude starts on it. '
  + 'Off: the text waits in the box, so you can read it and change it before you send it. Either way, Esc while you talk throws it all away.';

/** Rules as the program keeps them: line ends of one kind, and nothing around the text. */
const tidy = (rules) => String(rules ?? '').replace(/\r\n?/g, '\n').trim();

/** The keys of a keydown as "Ctrl+Alt+K" or "Home". '' while only modifiers are down, null when it cannot be a hotkey. */
function combo(event) {
  if (MODIFIERS.includes(event.key)) return '';
  // a key with no place of its own on the keyboard (fn, the globe key), or
  // one that is no key of a combination: wait for the next
  if (PASSING.includes(event.key) && !NAMED[event.code] && !/^(Key|Digit|F\d)/.test(event.code)) return '';
  const code = event.code;
  let key = NAMED[code];
  if (!key && /^Key[A-Z]$/.test(code)) key = code.slice(3);
  if (!key && /^Digit[0-9]$/.test(code)) key = code.slice(5);
  if (!key && /^F([1-9]|1[0-2])$/.test(code)) key = code;
  if (!key) return null;
  const mods = [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Win'].filter(Boolean);
  if (mods.some((mod) => mod !== 'Shift')) return [...mods, key].join('+');
  // Nothing held: only a few keys may be taken from every program like that.
  // Shift alone is not enough for any key.
  return !mods.length && ALONE.includes(key) ? key : null;
}

/** What a keydown was, said the way this keyboard names it: "Shift+K", "Cmd+/". */
function heard(event) {
  const mods = [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Win'].filter(Boolean).map(keyName);
  const code = event.code || '';
  const key = NAMED[code] || code.replace(/^(Key|Digit)/, '') || event.key || '?';
  return [...mods, key].join('+');
}

/** Is this hotkey one key with nothing held? Then no other program gets that key while ClaudeDo runs. */
const alone = (hotkey) => !hotkey.includes('+');

const capital = (word) => word[0].toUpperCase() + word.slice(1);
const heading = (name) => h('h2.group__name', null, name);

export function settingsView(ctx) {
  let settings = ctx.settings;
  let busy = ctx.run.state === 'running';

  const el = h('section.settings');
  const lock = h('p.banner');
  const problem = h('p.banner.banner--bad', { role: 'alert' });
  // Each group keeps its own node, so reading one again never wipes what is
  // being typed in another.
  const groups = Object.fromEntries(['claude', 'logins', 'stop', 'may', 'rules', 'talking', 'hotkey', 'startup', 'waiting', 'colour', 'background', 'font', 'about']
    .map((name) => [name, h('section.group')]));
  el.append(lock, problem, ...Object.values(groups));

  // ---------------------------------------------------------------- the colour, and how light the window is

  // The wheel and the slider are made once and stay: a new node under the
  // pointer would end a drag. While one is being moved the whole window goes
  // along at once; what was picked is saved when it is let go.
  let look = { theme: hexOf(settings.theme), light: settings.light || 0 };
  let spot = toWheel(look.theme);   // kept apart from the colour: in the middle of the wheel a colour has no hue
  let moving = false;               // picked but not saved yet
  let later = 0;

  const dot = h('span.wheel__dot', { 'aria-hidden': 'true' });
  const wheel = h('div.wheel', { role: 'slider', tabindex: '0', 'aria-label': 'Colour', 'aria-valuemin': '0', 'aria-valuemax': '359', 'data-key': 'wheel' }, dot);
  const slider = h('input.shine__slider', { type: 'range', min: '0', max: '100', step: '1', 'aria-label': 'Dark or light', 'data-key': 'light' });

  function showLook() {
    const turn = (spot.hue * Math.PI) / 180;
    // red at the top, then clockwise, as the wheel is painted in app.css
    dot.style.left = `${50 + 50 * spot.strength * Math.sin(turn)}%`;
    dot.style.top = `${50 - 50 * spot.strength * Math.cos(turn)}%`;
    dot.style.backgroundColor = fromWheel(spot);
    wheel.setAttribute('aria-valuenow', String(Math.round(spot.hue) % 360));
    wheel.setAttribute('aria-valuetext', `${Math.round(spot.hue) % 360} degrees, ${Math.round(spot.strength * 100)}% strong`);
    wheel.setAttribute('aria-disabled', String(busy));
    slider.disabled = busy;
    if (Number(slider.value) !== look.light) slider.value = String(look.light);
  }

  function tryLook() {
    moving = true;
    ctx.dress(look);
    showLook();
  }

  function keepLook() {
    clearTimeout(later);
    if (!moving) return;
    moving = false;
    if (look.theme !== hexOf(settings.theme) || look.light !== settings.light) save({ ...look });
  }

  function pick(next) {
    spot = next;
    look = { ...look, theme: fromWheel(spot) };
    tryLook();
  }

  function pickAt(event) {
    const box = wheel.getBoundingClientRect();
    const x = (event.clientX - box.left) / (box.width / 2) - 1;
    const y = (event.clientY - box.top) / (box.height / 2) - 1;
    pick({ hue: ((Math.atan2(x, -y) * 180) / Math.PI + 360) % 360, strength: Math.min(1, Math.hypot(x, y)) });
  }

  wheel.addEventListener('pointerdown', (event) => {
    if (busy || event.button !== 0) return;
    wheel.setPointerCapture(event.pointerId);
    pickAt(event);
  });
  wheel.addEventListener('pointermove', (event) => {
    if (!busy && wheel.hasPointerCapture(event.pointerId)) pickAt(event);
  });
  wheel.addEventListener('lostpointercapture', keepLook);
  wheel.addEventListener('keydown', (event) => {
    const [turn, out] = { ArrowLeft: [-5, 0], ArrowRight: [5, 0], ArrowUp: [0, 0.05], ArrowDown: [0, -0.05] }[event.key] || [];
    if (turn === undefined || busy) return;
    event.preventDefault();
    pick({ hue: (spot.hue + turn + 360) % 360, strength: Math.min(1, Math.max(0, spot.strength + out)) });
    // one save for a run of key presses
    clearTimeout(later);
    later = setTimeout(keepLook, 400);
  });
  slider.addEventListener('input', () => {
    look = { ...look, light: Number(slider.value) };
    tryLook();
  });
  slider.addEventListener('change', keepLook);

  groups.colour.append(heading('Colour'), wheel,
    h('div.shine', null, h('span', { 'aria-hidden': 'true' }, 'Dark'), slider, h('span', { 'aria-hidden': 'true' }, 'Light')),
    h('p.hint', null, ABOUT_COLOUR));

  /** As the settings have it now, unless something newer is being picked. */
  function paintColour() {
    if (moving && !busy) {
      ctx.dress(look);
    } else {
      // Claude began to work in the middle of a pick: what was not saved is let go
      if (moving) ctx.dress(settings);
      moving = false;
      const colour = hexOf(settings.theme);
      if (colour !== fromWheel(spot)) spot = toWheel(colour);
      look = { theme: colour, light: settings.light || 0 };
    }
    showLook();
  }

  /** Give a group its content again, and the keyboard back to the control that had it. */
  function fill(group, name, ...kids) {
    const key = group.contains(document.activeElement) ? document.activeElement.dataset.key : null;
    group.replaceChildren(heading(name), ...kids.flat().filter(Boolean));
    if (key) group.querySelector(`[data-key="${key}"]`)?.focus();
  }

  // ---------------------------------------------------------------- Claude's side

  let engine = null;    // what the program said last about the parts a task needs
  let asking = false;   // Claude Code is being asked whether it is signed in
  let signing = '';     // Claude Code's own sign-in is open in a console window: 'in', or 'again' to switch accounts
  let reads = 0;        // only the newest answer counts

  /** The words for the sign-in, and whether they are good news. */
  function account() {
    if (!engine) return ['Checking', true];
    if (!engine.claude) return ['Needs Claude Code', false];
    if (asking) return ['Checking', true];
    if (engine.signedIn === true) {
      const how = engine.method === 'claude.ai' ? 'Claude subscription' : engine.method;
      return [how ? `Signed in, ${how}` : 'Signed in', true];
    }
    if (engine.signedIn === false) return ['Not signed in', false];
    return [busy ? 'Not checked while Claude works' : 'Could not be checked', true];
  }

  function paintClaude() {
    const [said, fine] = account();
    const rows = PARTS.map(([key, name, fix]) => {
      const there = engine ? Boolean(engine[key]) : null;
      return h(there === false ? 'li.part.part--bad' : 'li.part', null,
        h('span.part__name', null, name),
        h('span.part__state', null, there === null ? 'Checking' : there ? 'Installed' : 'Missing'),
        there === false ? h('p.part__fix', null, fix(engine)) : null);
    });
    const who = asking ? '' : whose(engine);
    rows.push(h(fine ? 'li.part' : 'li.part.part--bad', null,
      h('span.part__name', null, 'Claude account'),
      h('span.part__state', null, said),
      who ? h('p.part__fix.part__who', { 'data-key': 'who' }, who) : null));
    const other = engine?.signedIn === true && engine.method && engine.method !== 'claude.ai';
    const canSignIn = Boolean(engine?.claude) && !asking && engine.signedIn !== true;
    const canSwitch = Boolean(engine?.claude) && !asking && engine.signedIn === true;
    fill(groups.claude, 'Claude',
      h('ul.parts', null, rows),
      h('div.actions', null,
        canSignIn ? h('button.btn.btn--primary', { type: 'button', disabled: busy, 'data-key': 'signin', onclick: () => signIn(false) }, 'Sign in') : null,
        canSwitch ? h('button.btn', { type: 'button', disabled: busy, 'data-key': 'switch', onclick: () => signIn(true) }, 'Switch account') : null,
        h('button.btn', { type: 'button', disabled: asking, 'data-key': 'check', onclick: readEngine }, 'Check again')),
      other ? h('p.hint.hint--bad', null, 'This is not a Claude subscription. Tasks may be billed apart from it.') : null,
      h('p.hint', null, signing === 'again' ? SWITCHING : signing ? SIGNING_IN : ABOUT_CLAUDE));
  }

  /** First what is on this PC, which is quick. Then the sign-in, which starts Claude Code for a moment. */
  async function readEngine() {
    const mine = ++reads;
    try {
      const parts = await ctx.call('engine_status', { account: false });
      if (mine !== reads) return;
      engine = parts;
      if (!busy && parts.claude) {
        asking = true;
        paintClaude();
        const full = await ctx.call('engine_status', { account: true });
        if (mine !== reads) return;
        engine = full;
      }
    } catch (err) {
      if (mine !== reads) return;
      problem.textContent = String(err);
    }
    asking = false;
    paintClaude();
  }

  /** Open Claude Code's sign-in. `again`: sign out first, to pick another account. */
  async function signIn(again) {
    problem.textContent = '';
    try {
      await ctx.call('sign_in', { again });
      signing = again ? 'again' : 'in';
      // signed out now, or about to be signed in: what was shown is no longer so
      if (again && engine) engine = { ...engine, signedIn: false, email: null, org: null, plan: null };
    } catch (err) {
      problem.textContent = String(err);
    }
    paintClaude();
  }

  // ---------------------------------------------------------------- the vault

  // The logins have a screen of their own: the key in the top bar. This is
  // the way there from where they used to be.
  function paintLogins() {
    const vault = ctx.vault;
    const count = vault?.logins.length || 0;
    const stands = !vault ? 'The vault could not be read.'
      : vault.hasPassword && !vault.open ? 'The vault is locked. Claude cannot use a login until you unlock it.'
        : !count ? 'No logins yet.'
          : `${count} ${count === 1 ? 'login' : 'logins'}, ${vault.hasPassword ? 'under your vault password' : 'without a vault password'}.`;
    // since 0.4.6: the logins of the user's 1Password account, beside the vault's own
    const linked = vault?.onePassword;
    const onePassword = !linked ? 'Your 1Password logins are not connected.'
      : linked.broken ? 'The link with 1Password does not open. Open the vault to connect it again.'
        : !linked.open ? '1Password is connected. Unlock the vault to use it.'
          : `1Password is connected${linked.email ? ` to ${linked.email}` : ''}.`;
    fill(groups.logins, 'Logins',
      h('p', null, stands),
      h('p', null, onePassword),
      h('div.actions', null,
        h('button.btn', { type: 'button', 'data-key': 'vault', onclick: () => ctx.open('vault') }, 'Open the vault'),
        linked ? null : h('button.btn', { type: 'button', 'data-key': 'onepass', disabled: busy || !vault, onclick: () => ctx.open('vault', { connect: true }) }, 'Connect 1Password')),
      h('p.hint', null, 'ClaudeDo gives Claude the names of your logins, never what is in them: it types a user name or a password itself, and neither goes into a chat. ClaudeDo does not look at the field it types in. What can be read on the screen after that, Claude sees: a user name nearly always, a password in any field that shows what is typed.'));
  }

  // ---------------------------------------------------------------- the stop

  let testing = 0;   // the clock that counts down while ClaudeDo listens for Esc
  const testButton = h('button.btn', { type: 'button', onclick: testEsc }, TEST);
  const testSaid = h('p.hint', { role: 'status' }, ABOUT_TEST);
  groups.stop.append(
    heading('Emergency stop'),
    h('p', null, 'Esc stops Claude at once, from any window, and locks ClaudeDo until you unlock it.'),
    testButton,
    testSaid);

  async function testEsc() {
    if (testing || busy) return;
    let left = 10;
    const tell = () => { testButton.textContent = `Press Esc now, ${left} s`; };
    testButton.disabled = true;
    testSaid.className = 'hint';
    testSaid.textContent = 'Listening. Go to the window Claude is going to work in and press Esc there.';
    tell();
    testing = setInterval(() => {
      left = Math.max(0, left - 1);
      tell();
    }, 1000);
    let said;
    let bad = true;
    try {
      const heard = await ctx.call('test_stop');
      bad = !heard;
      said = heard
        ? 'Heard. From that window Esc reaches ClaudeDo, so it stops Claude there.'
        : 'Not heard. From that window Esc does not reach ClaudeDo, so Claude could not be stopped there. Do not let Claude work in it.';
    } catch (err) {
      said = String(err);
    }
    clearInterval(testing);
    testing = 0;
    testButton.textContent = TEST;
    testButton.disabled = busy;
    testSaid.className = bad ? 'hint hint--bad' : 'hint';
    testSaid.textContent = said;
  }

  // ---------------------------------------------------------------- the user's own rules

  // Built once, like the stop: what is being typed here is never wiped by
  // another group that is read again.
  let rulesSaved = false;    // the rules were saved since this page was opened
  let rulesSaving = false;   // they are on their way to the program
  const rulesBox = h('textarea.input.input--area', {
    rows: '5',
    maxlength: String(MOST_RULES),
    spellcheck: 'false',
    placeholder: RULES_EXAMPLE,
    'aria-label': 'Your rules for Claude',
  });
  rulesBox.value = settings.rules || '';
  const rulesButton = h('button.btn', { type: 'button', onclick: saveRules }, 'Save rules');
  const rulesSaid = h('p.hint', { role: 'status' });
  groups.rules.append(
    heading('Your rules'),
    rulesBox,
    h('div.actions', null, rulesButton),
    rulesSaid,
    h('p.hint', null, ABOUT_RULES));

  /** Is what stands typed something else than what was saved? */
  const rulesChanged = () => tidy(rulesBox.value) !== (settings.rules || '');

  function paintRules() {
    const changed = rulesChanged();
    const room = MOST_RULES - rulesBox.value.length;
    rulesBox.disabled = busy;
    rulesButton.disabled = busy || rulesSaving || !changed;
    rulesButton.classList.toggle('btn--primary', changed);
    rulesSaid.textContent = changed
      ? (room < 400 ? `Not saved yet. Room for ${room} more ${room === 1 ? 'character' : 'characters'}.` : 'Not saved yet.')
      : rulesSaved ? 'Saved.' : '';
  }

  async function saveRules() {
    if (busy || rulesSaving || !rulesChanged()) return;
    rulesSaving = true;
    const typed = rulesBox.value;
    const kept = await save({ rules: typed });
    rulesSaving = false;
    if (kept) {
      rulesSaved = true;
      // The program keeps them its own way, and what it kept is what stands
      // here from now on. What was typed on in the meantime stays as it is.
      if (rulesBox.value === typed) rulesBox.value = settings.rules || '';
    }
    paintRules();
  }

  rulesBox.addEventListener('input', paintRules);
  // Leaving the box saves it: rules that were typed and never saved would be
  // rules Claude does not get.
  rulesBox.addEventListener('blur', saveRules);

  // ---------------------------------------------------------------- starting with Windows

  let autostart = null;   // what the program said last about Windows' start-up list
  let flipping = false;   // the switch is on its way to the program
  const startupProblem = h('p.hint.hint--bad', { role: 'alert' });

  /** The button that takes the line of another program out of Windows' start-up list. */
  function clearStartup(still) {
    const button = askTwice({ label: 'Remove that line', question: 'Remove it for good?', run: () => setAutostart(false), disabled: still });
    button.dataset.key = 'autostart-clear';
    return button;
  }

  function paintStartup() {
    const on = Boolean(autostart?.on);
    // not switched off while a flip is on its way: that would take the keyboard away from it
    const still = busy || !autostart;
    const ahead = settings.ahead !== false;
    fill(groups.startup, 'Start-up',
      h('button.switch', {
        type: 'button',
        role: 'switch',
        disabled: still,
        'aria-checked': String(on),
        'data-key': 'autostart',
        onclick: () => setAutostart(!on),
      }, MAC ? 'Open at login' : 'Start with Windows', h('span.switch__track', { 'aria-hidden': 'true' })),
      autostart?.elsewhere ? [
        h('p.hint.hint--bad.path', null, MAC
          ? `macOS now starts something else under ClaudeDo's name when you log in: ${autostart.elsewhere}`
          : `Windows now starts something else under ClaudeDo's name when you sign in: ${autostart.elsewhere}`),
        // it takes a line out of the system's own start-up list: two clicks, like everything that cannot be undone
        h('div.actions', null, clearStartup(still)),
      ] : null,
      startupProblem,
      h('p.hint', null, START_WITH_WINDOWS),
      // the other thing that is about starting: Claude's side, before a message is sent
      h('button.switch', {
        type: 'button',
        role: 'switch',
        disabled: busy,
        'aria-checked': String(ahead),
        'data-key': 'ahead',
        onclick: () => save({ ahead: !ahead }),
      }, 'Start Claude while I type', h('span.switch__track', { 'aria-hidden': 'true' })),
      h('p.hint', null, ABOUT_AHEAD));
  }

  async function readAutostart() {
    try {
      autostart = await ctx.call('get_autostart');
      startupProblem.textContent = '';
    } catch (err) {
      startupProblem.textContent = String(err);
    }
    paintStartup();
  }

  async function setAutostart(on) {
    if (flipping || busy) return;
    flipping = true;
    startupProblem.textContent = '';
    try {
      autostart = await ctx.call('set_autostart', { on });
      // the switch is as you put it: the first screen has nothing left to say about it
      ctx.info.autostartDropped = false;
    } catch (err) {
      startupProblem.textContent = String(err);
    }
    flipping = false;
    paintStartup();
  }

  // ---------------------------------------------------------------- the rest

  /** Saves a change. Says whether the program kept it. */
  async function save(change) {
    problem.textContent = '';
    let kept = true;
    try {
      settings = await ctx.call('save_settings', { settings: { ...settings, ...change } });
      ctx.applySettings(settings);
    } catch (err) {
      kept = false;
      problem.textContent = String(err);
      ctx.field.setScene(settings.background);
      ctx.dress(settings);
      ctx.typeface(settings.font);
    }
    paintRest();
    // one of the saved settings has its switch under Start-up
    paintStartup();
    return kept;
  }

  /**
   * One key of ClaudeDo's own, as a button that takes the next keys pressed:
   * the hotkey that opens the window, or the microphone key (0.4.9). The
   * microphone key can be none: Backspace or Delete while it listens.
   */
  function keyParts({ name, field, taken, about, canBeNone }) {
    const button = h('button.keys', { type: 'button', disabled: busy, 'data-key': field });
    const note = h('p.hint');
    let listening = false;
    const show = () => {
      const now = settings[field] || '';
      const keys = now ? now.split('+').map(keyName) : [];
      const isTaken = !listening && taken();
      button.classList.toggle('keys--listening', listening);
      button.setAttribute('aria-label', listening ? 'Press the new keys' : keys.length ? `${name} ${keys.join(' plus ')}. Change it.` : `${name}: none. Pick one.`);
      button.replaceChildren(...(listening
        ? ['Press the new keys']
        : keys.length
          ? keys.flatMap((key, i) => (i ? [h('span.keys__plus', null, '+'), h('kbd.key', null, key)] : [h('kbd.key', null, key)]))
          : [h('span.keys__none', null, 'None')]));
      note.classList.toggle('hint--bad', isTaken);
      note.textContent = listening
        ? (canBeNone ? 'Esc keeps the old keys. Backspace: no key.' : 'Esc keeps the old keys.')
          + (MAC ? ' Cmd with Q, W, H, M, C, V, X, A or Z is macOS\'s own and never reaches ClaudeDo.' : '')
        : isTaken ? 'Another program has these keys. Pick other keys.'
          : about(now);
    };
    const end = () => { listening = false; show(); };

    button.addEventListener('click', () => {
      listening = true;
      problem.textContent = '';
      show();
      // WebKit on a Mac gives a clicked button no focus, so its keydown would never come
      button.focus();
    });
    button.addEventListener('blur', () => { if (listening) end(); });
    button.addEventListener('keydown', (event) => {
      if (!listening || event.key === 'Tab') return;
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') { end(); return; }
      if (canBeNone && (event.key === 'Backspace' || event.key === 'Delete') && !event.ctrlKey && !event.altKey && !event.metaKey) {
        end();
        if (settings[field]) save({ [field]: '' });
        return;
      }
      const keys = combo(event);
      if (keys === '') return;
      // keys that cannot be the hotkey: say what was heard, and go on
      // listening, so the next try needs no click
      if (keys === null) {
        problem.textContent = `${heard(event)} cannot be the hotkey. ${NOT_A_HOTKEY}`;
        return;
      }
      problem.textContent = '';
      end();
      if (keys !== settings[field]) save({ [field]: keys });
    });

    show();
    return [h('span.keys__name', null, name), button, note];
  }

  function hotkeyParts() {
    return [
      ...keyParts({
        name: 'Open and hide',
        field: 'hotkey',
        taken: () => ctx.info.hotkeyTaken,
        about: (keys) => (alone(keys)
          ? `Opens and hides this window from anywhere. While ClaudeDo runs, no other program gets the ${keys} key. Click to change.`
          : 'Opens and hides this window from anywhere. Click to change.'),
      }),
      ...keyParts({
        name: 'Microphone',
        field: 'mic_key',
        canBeNone: true,
        taken: () => ctx.info.micKeyTaken,
        about: (keys) => (!keys
          ? 'No key: talk with the microphone button. Click to pick a key.'
          : `Press it to start talking into the message box, from anywhere, and press it again when you are done. ${alone(keys)
            ? `While ClaudeDo waits for a task, no other program gets the ${keys} key; while Claude works it is an ordinary key. `
            : ''}Click to change.`),
      }),
    ];
  }

  function choice(name, options, value, pick, kind = 'div.seg') {
    return h(kind, { role: 'group', 'aria-label': name }, options.map(([id, label]) => h('button', {
      type: 'button',
      disabled: busy,
      'aria-pressed': String(id === value),
      'data-key': `${name}:${id}`,
      onclick: () => { if (id !== value) pick(id); },
    }, label)));
  }

  function toggle([id, label]) {
    const on = Boolean(settings.tools[id]);
    return h('button.switch', {
      type: 'button',
      role: 'switch',
      disabled: busy,
      'aria-checked': String(on),
      'data-key': `tool:${id}`,
      onclick: () => save({ tools: { ...settings.tools, [id]: !on } }),
    }, label, h('span.switch__track', { 'aria-hidden': 'true' }));
  }

  function paintRest() {
    fill(groups.may, 'Claude may',
      EXTRAS.map(toggle),
      h('p.hint', null, 'Seeing the screen and using mouse, keyboard, windows and clipboard is always on. '
        + 'A switch that is off closes that direct road. With the mouse and the keyboard Claude can still do what you could do by hand.'),
      h('p.hint', null, 'Claude can put text on the clipboard and paste, but cannot read what is on it: what you copy can be a password. '
        + 'Whatever is pasted into a field Claude can see on the screen, so do not copy a password yourself while Claude is at work. Your logins are typed without the clipboard.'),
      h('p.hint', null, ABOUT_WEB));
    // The language of what is said into the microphone. Until one is picked
    // it is the language Windows is shown in.
    fill(groups.talking, 'Talking',
      choice('Language', spokenChoices(settings), spoken(settings), (voice) => save({ voice })),
      h('p.hint', null, ABOUT_TALKING),
      h('button.switch', {
        type: 'button',
        role: 'switch',
        disabled: busy,
        'aria-checked': String(Boolean(settings.auto_send)),
        'data-key': 'auto_send',
        onclick: () => save({ auto_send: !settings.auto_send }),
      }, 'Auto send after speech', h('span.switch__track', { 'aria-hidden': 'true' })),
      h('p.hint', null, ABOUT_AUTO_SEND));
    fill(groups.hotkey, 'Keys', hotkeyParts());
    // The model, and how hard it thinks, are picked where a message is typed
    // (composer.js), and since 0.4.3 no longer here as well.
    const watch = settings.watch !== false;
    fill(groups.waiting, 'Speed',
      h('button.switch', {
        type: 'button',
        role: 'switch',
        disabled: busy,
        'aria-checked': String(watch),
        'data-key': 'watch',
        onclick: () => save({ watch: !watch }),
      }, 'End a wait when the screen is ready', h('span.switch__track', { 'aria-hidden': 'true' })),
      h('p.hint', null, ABOUT_WATCH),
      h('button.switch', {
        type: 'button',
        role: 'switch',
        disabled: busy,
        'aria-checked': String(Boolean(settings.turbo)),
        'data-key': 'turbo',
        onclick: () => save({ turbo: !settings.turbo }),
      }, 'Turbo: faster answers, paid', h('span.switch__track', { 'aria-hidden': 'true' })),
      h('p.hint', null, ABOUT_TURBO));
    paintColour();
    fill(groups.background, 'Background',
      choice('Background', ctx.field.scenes.map((name) => [name, capital(name)]), settings.background, (background) => {
        ctx.field.setScene(background);
        save({ background });
      }, 'div.seg.seg--grid'),
      h('p.hint', null, 'Clear is a plain window, with nothing moving behind it.'));
    fill(groups.font, 'Font',
      choice('Font', [['dyslexic', 'OpenDyslexic'], ['inter', 'Inter'], ['system', MAC ? 'San Francisco' : 'Segoe UI']], settings.font || 'dyslexic', (font) => {
        ctx.typeface(font);
        save({ font });
      }),
      h('p.hint', null, ABOUT_FONT));
    fill(groups.about, 'About',
      h('p', null, `ClaudeDo ${ctx.info.version}`),
      h('p.hint.path', null, `Chats, settings, the vault and the log (claudedo.log) are kept in ${ctx.info.dataDir}`),
      h('button.btn', { type: 'button', 'data-key': 'quit', onclick: () => ctx.call('quit_app') }, 'Quit ClaudeDo'));
  }

  function paint() {
    lock.textContent = busy ? 'Locked while Claude is working.' : '';
    paintClaude();
    paintLogins();
    if (!testing) testButton.disabled = busy;
    paintRules();
    paintStartup();
    paintRest();
  }

  paint();
  readEngine();
  readAutostart();

  return {
    el,
    title: 'Settings',
    onEvent(event) {
      if (event.type === 'state') {
        const now = event.state === 'running';
        if (now === busy) return;
        busy = now;
        paint();
        // the sign-in is not asked about while Claude works: ask now that it can be
        if (!busy) readEngine();
      } else if (event.type === 'engine') {
        signing = '';
        readEngine();
      } else if (event.type === 'vault') {
        paintLogins();
      } else if (event.type === 'shown') {
        readEngine();
        readAutostart();
      }
    },
  };
}
