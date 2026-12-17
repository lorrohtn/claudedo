// The frame around the four views: top bar, the name, the card that says
// "working" or "stopped", the status line, and the moving field behind it all.

import { h, MAC, keysName } from './dom.js';
import { icon } from './icons.js';
import { call, on, preview } from './bridge.js';
import { createField } from './field.js';
import { wear } from './themes.js';
import { wordmark } from './wordmark.js';
import { homeView } from './views/home.js';
import { chatView } from './views/chat.js';
import { settingsView } from './views/settings.js';
import { vaultView } from './views/vault.js';

const VIEWS = { home: homeView, chat: chatView, settings: settingsView, vault: vaultView };
const $ = (id) => document.getElementById(id);

const shell = $('shell');
const field = createField($('field'));

/** The whole window in one colour, dark or light: every surface and text, the title and the field behind it.
 *  Kept only in the settings: the page itself remembers nothing. */
function dress({ theme, light }) {
  wear(theme, light);
  field.setTheme(theme, light);
}

/** The typeface the user picked: "dyslexic" (what Claude says in OpenDyslexic), "inter" or "system". */
function typeface(font) {
  document.documentElement.dataset.font = font || 'dyslexic';
}
// `acting`: Claude has looked at the screen or done something on the PC in
// this run. Until then the window stays up and Claude only thinks and answers.
// `vault`: whether the vault has a password and is open, and the logins by
// their names. Never a user name or a password: the program does not hand
// those to this page.
const app = { run: { state: 'idle', step: 0, chatId: null, acting: false }, settings: null, info: null, vault: null, pins: [] };
let current = null;
let flashing = 0;
// Where the window is: the view, and for a chat which one. A new chat has its
// id from the moment its first message starts a run.
let seat = { name: 'home', chat: null };
// The chat the user was in when they went to the vault or the settings. The
// way back leads there again, not to the list of chats.
let cameFrom = null;

if (preview) document.documentElement.classList.add('preview');
// the page itself says "this PC": on a Mac the words of macOS
if (MAC) document.querySelector('.locked .dock__more').textContent = 'Claude can do nothing on this Mac until you unlock.';

const back = h('button.icon-btn', { type: 'button', title: 'Back to chats', 'aria-label': 'Back to chats', onclick: () => goBack() }, icon('back'));

/** One step back: from the vault or the settings to the chat the user came from, and otherwise to the list of chats. */
function goBack() {
  const chat = seat.name === 'chat' ? null : cameFrom;
  if (chat) open('chat', { id: chat });
  else open('home');
}
// The vault has its own screen, one click away from every other view: a key
// while its logins can be used, a padlock while it is locked.
const vaultButton = h('button.icon-btn', { type: 'button', onclick: () => open('vault') });
$('bar-actions').before(vaultButton);
$('hide').append(icon('close'));
// The name stands above every view, not in one of them.
$('mast').append(wordmark());

// What a view gets to work with.
const ctx = {
  call,
  field,
  get run() { return app.run; },
  get settings() { return app.settings; },
  get info() { return app.info; },
  get vault() { return app.vault; },
  /** The pinned tasks, as the program said last. */
  get pins() { return app.pins; },
  /** The program has the pinned tasks as they are now. */
  applyPins(pins) { app.pins = pins; },
  open,
  dress,
  typeface,
  setTitle,
  setActions,
  readVault,
  /** The vault's own screen changed something: this is how the vault stands now. */
  applyVault(vault) {
    app.vault = vault;
    paintVault();
  },
  applySettings(settings) {
    // a hotkey that was saved is a hotkey Windows gave out
    if (settings.hotkey !== app.settings.hotkey) app.info.hotkeyTaken = false;
    if (settings.mic_key !== app.settings.mic_key) app.info.micKeyTaken = false;
    app.settings = settings;
    field.setScene(settings.background);
    dress(settings);
    typeface(settings.font);
    paintStatus();
  },
};

/** The text in the top bar: what a chat is about. The home screen has none. */
function setTitle(text) {
  $('bar-title').textContent = text || '';
}

function setActions(buttons) {
  $('bar-actions').replaceChildren(...buttons);
}

/** The button to the vault: a padlock in the colour of the stop while the vault is locked. */
function paintVault() {
  const locked = Boolean(app.vault?.hasPassword && !app.vault.open);
  const name = locked ? 'Vault, locked' : 'Vault';
  vaultButton.title = name;
  vaultButton.setAttribute('aria-label', name);
  vaultButton.classList.toggle('icon-btn--warn', locked);
  vaultButton.replaceChildren(icon(locked ? 'lock' : 'key'));
  // on the vault's own screen it would lead to where you are
  vaultButton.hidden = shell.dataset.view === 'vault';
}

/** Ask the program how the vault stands, and tell the view that is up. */
async function readVault() {
  try {
    app.vault = await call('vault_state');
  } catch {
    // what was known stays: the vault's own screen says what is wrong when it is opened
  }
  paintVault();
  current?.onEvent?.({ type: 'vault' });
}

function open(name, params = {}) {
  const aside = name === 'vault' || name === 'settings';
  // from a chat to the vault or the settings: the chat is kept in mind for the way back
  if (aside && seat.name === 'chat' && seat.chat) cameFrom = seat.chat;
  else if (!aside) cameFrom = null;
  seat = { name, chat: name === 'chat' ? params.id ?? null : null };
  const to = aside && cameFrom ? 'Back to the chat' : 'Back to chats';
  back.title = to;
  back.setAttribute('aria-label', to);
  // the view that goes lets go of what it set up on the page itself
  current?.left?.();
  current = VIEWS[name](ctx, params);
  shell.dataset.view = name;
  $('view').replaceChildren(current.el);
  $('bar-left').replaceChildren(...(name === 'home' ? [] : [back]));
  setTitle(current.title || '');
  setActions(current.actions || []);
  paintVault();
  current.shown?.();
}

function hint() {
  if (app.run.state === 'running' && preview) return 'Esc stops the made-up run';
  // once Claude acts, the real window lets every click through to what is behind it
  if (app.run.state === 'running' && app.run.acting) return 'View only while Claude works';
  if (app.run.state === 'locked') return '';
  if (preview) return 'Preview, made-up data';
  if (app.info.hotkeyTaken) return MAC ? 'Hotkey taken, open from the menu bar icon' : 'Hotkey taken, open from the tray icon';
  const talk = app.settings.mic_key && !app.info.micKeyTaken ? `, ${keysName(app.settings.mic_key)} talks` : '';
  return `${keysName(app.settings.hotkey)} opens and hides${talk}`;
}

/** What a running Claude is doing, in a word: it thinks until it first looks at the screen or acts. */
function doing() {
  const { step, acting } = app.run;
  if (!acting) return 'Thinking';
  return step ? `Working, step ${step}` : 'Working';
}

function paintStatus() {
  const { state, acting } = app.run;
  shell.dataset.run = state;
  field.setMode(state);
  $('working-title').textContent = acting ? 'Claude is working' : 'Claude is thinking';
  $('status-run').textContent = state === 'running' ? doing() : state === 'locked' ? 'Stopped' : 'Ready';
  if (!flashing) $('status-hint').textContent = hint();
}

/** A short remark in the status line, gone again after a few seconds. */
function flash(text) {
  clearTimeout(flashing);
  $('status-hint').textContent = text;
  flashing = setTimeout(() => {
    flashing = 0;
    $('status-hint').textContent = hint();
  }, 3000);
}

const ask = (name) => call(name).catch((err) => flash(String(err)));

on((event) => {
  if (event.type === 'state') {
    // Claude's side takes a while to come up and to answer: say that nothing
    // has happened on the PC so far, or the wait looks like a hang
    if (event.state === 'running' && app.run.state !== 'running') $('working-step').textContent = MAC ? 'No steps on this Mac yet' : 'No steps on this PC yet';
    const ended = app.run.state === 'running' && event.state !== 'running';
    // the chat Claude worked in, for as long as the run that is over was going
    const ran = ended ? app.run.chatId : null;
    app.run = { state: event.state, step: event.step || 0, chatId: event.chatId ?? null, acting: Boolean(event.acting) };
    // a new chat has its id now: its first message started this run
    if (event.state === 'running' && event.chatId && seat.name === 'chat' && !seat.chat) seat.chat = event.chatId;
    paintStatus();
    // a task may have had logins typed: the vault knows when each was last used
    if (ended) readVault();
    // Claude is done or was stopped with Esc: the chat it worked in is what the
    // user comes back to, at its newest line, and not the list of chats or
    // whatever other view the window stood on
    if (ran && !(seat.name === 'chat' && seat.chat === ran)) open('chat', { id: ran });
  } else if (event.type === 'item' && event.item.kind === 'step' && event.chatId === app.run.chatId) {
    $('working-step').textContent = `Step ${event.item.n}: ${event.item.tool}`;
  } else if (event.type === 'pins') {
    // a task was pinned, changed or unpinned: read them before the view hears of it
    call('list_pins').then((pins) => {
      app.pins = pins;
      current?.onEvent?.(event);
    }).catch(() => {});
    return;
  } else if (event.type === 'shown') {
    field.setAwake(true);
    readVault();
  } else if (event.type === 'hidden') {
    field.setAwake(false);
  } else if (event.type === 'mic') {
    // the microphone key: talking goes into the card of the chat that is open,
    // and from any other view into a new chat
    if (app.run.state === 'idle') {
      if (!current?.mic) open('home');
      current?.mic?.();
    }
    return;
  }
  current?.onEvent?.(event);
});

$('hide').addEventListener('click', () => (preview ? flash('The real window hides here') : ask('hide_window')));
$('unlock').addEventListener('click', () => ask('unlock'));

// The stop is not in this window. It is the Esc key, and the program itself
// listens for it everywhere on the pc while Claude works, also while Claude
// only thinks and this window is still up: this page has no way to stop a
// run and no way to start one that is not a message of yours.

// Inside the app a right click is only useful where text can be copied or pasted.
if (!preview) {
  document.addEventListener('contextmenu', (event) => {
    if (!event.target.closest('.log, textarea, input, .path')) event.preventDefault();
  });
}

try {
  // the window opens without the vault when the vault cannot be read: its own screen says what is wrong
  [app.settings, app.info, app.run, app.vault, app.pins] = await Promise.all([call('get_settings'), call('app_info'), call('get_state'), call('vault_state').catch(() => null), call('list_pins').catch(() => [])]);
  field.setScene(app.settings.background);
  dress(app.settings);
  typeface(app.settings.font);
  paintStatus();
  open('home');
} catch (err) {
  $('view').replaceChildren(h('p.empty', null, `ClaudeDo could not start: ${err}`));
}
