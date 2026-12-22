// The vault's own screen: the logins Claude can use by their name, where each
// may be typed, and the vault password that locks them.
//
// A password is typed here and goes to the program at once. Nothing on this
// page ever shows one again: the program hands back names and places, never
// what is behind them.
//
// Since 0.4.6 the page also connects the user's 1Password account (onepass.js).

import { h, clock, dayName, MAC } from '../dom.js';
import { icon } from '../icons.js';
import { askTwice } from '../confirm.js';
import { onePasswordGroup } from './onepass.js';

const ABOUT_NO_PASSWORD = (MAC
  ? 'Without a vault password a login is sealed with a key in your login Keychain alone: a program that runs under your Mac account and gets that key from the Keychain can open it. '
  : 'Without a vault password a login is sealed under your Windows account alone: a program that runs under that account can ask Windows to open it. ')
  + 'With one, no login opens until you have typed the vault password here, once each time ClaudeDo starts.';
const ABOUT_FORGETTING = 'ClaudeDo keeps the vault password nowhere. If you forget it, the logins stay closed for good: you empty the vault and add them again. '
  + 'A few words in a row make a good one.';
const ABOUT_LOCKED = 'Claude cannot use a login until you unlock the vault. It locks again when ClaudeDo closes.';
const ABOUT_OPEN = 'Open until ClaudeDo closes or you lock it. Claude can have a login typed. It can never unlock the vault.';
const ABOUT_NAMES = 'ClaudeDo gives Claude the names, never what is in a login. When Claude asks, ClaudeDo types the user name or the password itself, '
  + 'and neither goes into a chat or back onto this page. ClaudeDo does not look at the field it types in: what can be read on the screen after that, Claude sees. '
  + 'That is a user name nearly always, and a password in any field that shows what is typed.';
const ABOUT_WHERE = 'ClaudeDo types a login wherever Claude put the keyboard. Name a program, or words from a window title, to keep a login to that one.';
const ABOUT_EMPTYING = 'Deletes every login, the vault password and the link with 1Password. This is the way out when the vault password is lost. Nothing in the vault can be got back. 1Password itself is not touched.';
const BROKEN = (MAC
  ? 'This login does not open. It was sealed under another Mac user account, on another Mac or under another vault password, ClaudeDo\'s key in the login Keychain is gone, or it was changed outside ClaudeDo. '
  : 'This login does not open. It was sealed under another Windows account, another PC or another vault password, or it was changed outside ClaudeDo. ')
  + 'Delete it and add it again.';
const NOT_THE_SAME = 'The two are not the same. Type the new vault password twice.';

const heading = (name) => h('h2.group__name', null, name);

/** A line to type on, under its name. `wide`: it takes the whole row of a form. */
function entry(name, props, wide = false) {
  const input = h('input.input', { type: 'text', autocomplete: 'off', spellcheck: 'false', ...props });
  return { input, el: h(wide ? 'label.entry.entry--wide' : 'label.entry', null, h('span.entry__name', null, name), input) };
}

/** A line for a password: what is typed is never shown. */
const secret = (name, props, wide = false) => entry(name, { type: 'password', maxlength: '1024', autocomplete: 'new-password', ...props }, wide);

/** On or off. `flipped` is called after each change. */
function toggle(label, on, flipped) {
  const button = h('button.switch', { type: 'button', role: 'switch', 'aria-checked': String(on) }, label, h('span.switch__track', { 'aria-hidden': 'true' }));
  button.addEventListener('click', () => {
    button.setAttribute('aria-checked', String(!isOn(button)));
    flipped();
  });
  return button;
}

const isOn = (button) => button.getAttribute('aria-checked') === 'true';

/** Where a login may be typed, in a few words. The second answer: it needs the user's eye. */
function place(login) {
  if (login.broken) return ['Does not open', true];
  return [login.titleHas ? `${login.onlyIn || 'Any program'} "${login.titleHas}"` : login.onlyIn || 'Any program', false];
}

/** "Last typed today at 13:02 in mstsc.exe, 14 times in all." */
function lastTyped(used) {
  if (!used?.times) return 'Never typed yet.';
  const day = dayName(used.last);
  const when = day === 'Today' || day === 'Yesterday' ? day.toLowerCase() : `on ${day}`;
  const where = used.program ? ` in ${used.program}` : '';
  return `Last typed ${when} at ${clock(used.last)}${where}, ${used.times} ${used.times === 1 ? 'time' : 'times'} in all.`;
}

export function vaultView(ctx, params = {}) {
  let vault = ctx.vault;      // what the program said last: has it a password, is it open, the logins
  let wantConnect = Boolean(params.connect);   // came here from "Connect 1Password" in the settings
  let busy = ctx.run.state === 'running';
  let sending = false;        // one change at a time is on its way to the program
  let openId = null;          // the login whose settings are folded out
  let changing = false;       // the lines to change the vault password are folded out
  let doorKind = '';          // which form the first group shows now
  let lookAtOpen = null;      // the folded-out login looks at `busy` and `sending` again

  const el = h('section.settings.vault');
  const lock = h('p.banner');
  const problem = h('p.banner.banner--bad', { role: 'alert' });
  // Each group keeps its own node and its own lines to type on, so reading
  // the vault again never wipes what is being typed.
  const door = h('section.group');
  const list = h('section.group');
  const add = h('section.group');
  const reset = h('section.group');
  const onepass = onePasswordGroup({ ctx, send, entry, toggle, isOn, heading });
  el.append(lock, problem, door, onepass.el, list, add, reset);

  // ---------------------------------------------------------------- the vault password

  const doorSaid = h('p.hint.hint--bad', { role: 'alert' });

  const fresh = { password: secret('Vault password'), again: secret('Once more') };
  const setButton = h('button.btn.btn--primary', { type: 'submit' }, 'Set vault password');
  const setForm = h('form.form', { autocomplete: 'off', onsubmit: setPassword },
    fresh.password.el, fresh.again.el, h('div.form__end', null, setButton));

  const given = secret('Vault password', { autocomplete: 'off' });
  const unlockButton = h('button.btn.btn--primary', { type: 'submit' }, 'Unlock the vault');
  const unlockForm = h('form.form.form--line', { autocomplete: 'off', onsubmit: unlock }, given.el, unlockButton);

  const lockButton = h('button.btn', { type: 'button', onclick: lockNow }, 'Lock now');
  const changeButton = h('button.btn', { type: 'button', onclick: foldChange }, 'Change password');
  const other = { current: secret('Current vault password', { autocomplete: 'off' }, true), password: secret('New vault password'), again: secret('Once more') };
  const changeSubmit = h('button.btn.btn--primary', { type: 'submit' }, 'Change vault password');
  const changeForm = h('form.form', { autocomplete: 'off', onsubmit: changePassword },
    other.current.el, other.password.el, other.again.el, h('div.form__end', null, changeSubmit));

  /** Every line on this page that can hold a password. */
  const secrets = () => [fresh.password, fresh.again, given, other.current, other.password, other.again, fields.secret];

  function paintDoor() {
    const has = Boolean(vault?.hasPassword);
    const open = Boolean(vault?.open);
    // nothing was read yet, or the vault file cannot be read: there is no password to set or to give
    const kind = !vault || (!has && !open) ? 'none' : !has ? 'set' : !open ? 'locked' : changing ? 'change' : 'open';
    if (kind === doorKind) return;
    doorKind = kind;
    door.hidden = kind === 'none';
    if (kind === 'set') {
      door.replaceChildren(heading('Vault password'), h('p.hint', null, ABOUT_NO_PASSWORD), setForm, doorSaid, h('p.hint', null, ABOUT_FORGETTING));
    } else if (kind === 'locked') {
      door.replaceChildren(heading('The vault is locked'), unlockForm, doorSaid, h('p.hint', null, ABOUT_LOCKED));
    } else if (kind !== 'none') {
      door.replaceChildren(heading('Vault password'), h('p.hint', null, ABOUT_OPEN),
        h('div.actions', null, lockButton, changeButton),
        ...(changing ? [changeForm] : []),
        doorSaid);
    }
  }

  async function setPassword(event) {
    event.preventDefault();
    if (fresh.password.input.value !== fresh.again.input.value) {
      doorSaid.textContent = NOT_THE_SAME;
      return;
    }
    if (await send('vault_set_password', { password: fresh.password.input.value }, doorSaid)) {
      fresh.password.input.value = '';
      fresh.again.input.value = '';
    }
  }

  async function unlock(event) {
    event.preventDefault();
    const password = given.input.value;
    if (!password) return;
    // right or wrong, it does not stay on the page
    given.input.value = '';
    if (!await send('vault_unlock', { password }, doorSaid)) given.input.focus();
  }

  /** Locking only ever closes, so it is the one thing that also goes while Claude works. */
  async function lockNow() {
    changing = false;
    for (const one of secrets()) one.input.value = '';
    await send('vault_lock', {}, doorSaid, true);
  }

  function foldChange() {
    changing = !changing;
    doorSaid.textContent = '';
    for (const one of Object.values(other)) one.input.value = '';
    paintDoor();
    if (changing) other.current.input.focus();
  }

  async function changePassword(event) {
    event.preventDefault();
    if (other.password.input.value !== other.again.input.value) {
      doorSaid.textContent = NOT_THE_SAME;
      return;
    }
    const sent = { current: other.current.input.value, next: other.password.input.value };
    if (await send('vault_change_password', sent, doorSaid)) {
      changing = false;
      for (const one of Object.values(other)) one.input.value = '';
      paintDoor();
    }
  }

  // ---------------------------------------------------------------- the logins

  /** What can be changed about one login: where it may be typed, and its password. Never what the password is. */
  function settingsOf(login) {
    const said = h('p.hint.hint--bad', { role: 'alert' });
    const remove = askTwice({ label: 'Delete login', question: 'Delete for good?', run: () => send('delete_login', { id: login.id }, said) });
    if (login.broken) {
      lookAtOpen = () => { remove.disabled = busy || sending; };
      lookAtOpen();
      return h('div.login__more', null, h('p.hint.hint--bad', null, BROKEN), h('div.actions', null, remove), said);
    }

    const program = entry('Only in this program', { maxlength: '64', placeholder: 'Any program', value: login.onlyIn });
    const title = entry('Window title holds', { maxlength: '60', placeholder: 'Any window', value: login.titleHas });
    const password = secret('New password', { placeholder: 'Keeps the one it has' }, true);
    const save = h('button.btn.btn--primary', { type: 'submit' }, 'Save changes');
    const enter = toggle('Press Enter after the password', login.enter, () => look());
    // it was typed somewhere and is tied to no program yet: one click names that program
    const lastProgram = login.used?.program && !login.onlyIn
      ? h('button.btn.btn--small', { type: 'button', onclick: () => { program.input.value = login.used.program; look(); } }, `Use ${login.used.program}`)
      : null;

    const changed = () => isOn(enter) !== login.enter
      || program.input.value.trim() !== login.onlyIn
      || title.input.value.trim() !== login.titleHas
      || password.input.value !== '';

    function look() {
      for (const control of [enter, program.input, title.input, password.input]) control.disabled = busy;
      if (lastProgram) lastProgram.disabled = busy;
      remove.disabled = busy || sending;
      save.disabled = busy || sending || !changed();
    }

    const form = h('form.login__more', {
      autocomplete: 'off',
      onsubmit: (event) => {
        event.preventDefault();
        if (save.disabled) return;
        send('update_login', {
          id: login.id,
          onlyIn: program.input.value,
          titleHas: title.input.value,
          enter: isOn(enter),
          // the password goes as it was typed: a space at either end can be part of it
          secret: password.input.value || null,
        }, said);
      },
    },
    enter,
    h('div.form', null, program.el, title.el, lastProgram ? h('div.form__end', null, lastProgram) : null, password.el),
    h('p.hint', null, lastTyped(login.used)),
    h('div.actions', null, save, remove),
    said);
    form.addEventListener('input', look);
    lookAtOpen = look;
    look();
    return form;
  }

  function row(login, usable) {
    const [where, bad] = place(login);
    const folded = !(usable && openId === login.id);
    const words = [
      h('span.login__name', null, login.name),
      h(bad ? 'span.login__where.login__where--bad' : 'span.login__where', null, where),
    ];
    // while the vault is locked a login can be read, not opened
    const head = usable
      ? h('button.login', {
        type: 'button',
        'aria-expanded': String(!folded),
        onclick: () => {
          openId = folded ? login.id : null;
          paintList();
        },
      }, icon('chevron', 14), words)
      : h('div.login', null, words);
    return h('li', null, head, folded ? null : settingsOf(login));
  }

  function paintList() {
    const logins = vault?.logins || [];
    const usable = Boolean(vault?.open);
    lookAtOpen = null;
    if (!logins.some((login) => login.id === openId)) openId = null;
    // a vault file that cannot be read has no list to show: "no logins" would not be true
    list.hidden = Boolean(vault?.problem) && !logins.length;
    list.replaceChildren(
      heading('Logins'),
      logins.length
        ? h('ul.logins', null, logins.map((login) => row(login, usable)))
        : h('p.logins__none', null, usable ? 'No logins yet. Add one below and Claude can use it by its name.' : 'No logins.'),
      ...(logins.length && !usable ? [h('p.hint', null, 'Unlock the vault to change a login.')] : []));
  }

  // ---------------------------------------------------------------- a new login

  const fields = {
    name: entry('Name', { maxlength: '40', placeholder: 'lab ssh' }),
    user: entry('User name', { maxlength: '256', autocapitalize: 'off' }),
    secret: secret('Password', null, true),
    onlyIn: entry('Only in this program', { maxlength: '64', placeholder: 'Any program' }),
    titleHas: entry('Window title holds', { maxlength: '60', placeholder: 'Any window' }),
  };
  const addEnter = toggle('Press Enter after the password', true, () => {});
  const addButton = h('button.btn.btn--primary', { type: 'submit' }, 'Add login');
  const addSaid = h('p.hint.hint--bad', { role: 'alert' });
  const addForm = h('form.form', { autocomplete: 'off', onsubmit: addLogin },
    Object.values(fields).map((one) => one.el),
    h('div.form__end', null, addEnter),
    h('div.form__end', null, addButton));
  add.append(heading('Add a login'), addForm, addSaid, h('p.hint', null, ABOUT_NAMES), h('p.hint', null, ABOUT_WHERE));

  async function addLogin(event) {
    event.preventDefault();
    const sent = {
      name: fields.name.input.value,
      user: fields.user.input.value.trim(),
      // the password goes as it was typed: a space at either end can be part of it
      secret: fields.secret.input.value,
      onlyIn: fields.onlyIn.input.value,
      titleHas: fields.titleHas.input.value,
      enter: isOn(addEnter),
    };
    if (!await send('save_login', sent, addSaid)) return;
    for (const one of Object.values(fields)) one.input.value = '';
    addEnter.setAttribute('aria-checked', 'true');
    fields.name.input.focus();
  }

  // ---------------------------------------------------------------- starting again

  const resetSaid = h('p.hint.hint--bad', { role: 'alert' });
  let emptyButton = null;

  function paintReset() {
    const count = vault?.logins.length || 0;
    // an empty vault without a password has nothing to throw away
    const something = Boolean(vault && (vault.hasPassword || count || vault.problem || vault.onePassword));
    reset.hidden = !something;
    emptyButton = something
      ? askTwice({
        label: 'Empty the vault',
        question: count ? `Delete all ${count} ${count === 1 ? 'login' : 'logins'}?` : 'Empty it for good?',
        disabled: busy || sending,
        run: () => send('vault_empty', {}, resetSaid),
      })
      : null;
    reset.replaceChildren(heading('Start again'), h('p.hint', null, ABOUT_EMPTYING), ...(emptyButton ? [emptyButton] : []), resetSaid);
  }

  // ---------------------------------------------------------------- the whole page

  /** Every control looks again at whether it may be used right now. */
  function refresh() {
    const still = busy || sending;
    for (const one of [...secrets(), ...Object.values(fields)]) one.input.disabled = busy;
    for (const button of [setButton, unlockButton, changeButton, changeSubmit, addButton]) button.disabled = still;
    addEnter.disabled = busy;
    lockButton.disabled = sending;
    if (emptyButton) emptyButton.disabled = still;
    lookAtOpen?.();
  }

  function paint() {
    lock.textContent = busy ? 'Locked while Claude is working.' : '';
    problem.textContent = vault?.problem || '';
    paintDoor();
    onepass.update(vault, busy);
    paintList();
    // a login is added to a vault that is open
    add.hidden = !vault?.open;
    paintReset();
    refresh();
    if (wantConnect && vault?.open && !busy) {
      wantConnect = false;
      onepass.connect();
    }
  }

  /**
   * Ask the program for a change. It answers with the vault as it stands
   * after it, or with a sentence that says why not; that sentence lands in
   * `said`. True: the change was made.
   */
  async function send(name, args, said, always = false) {
    if (sending || (busy && !always)) return false;
    sending = true;
    said.textContent = '';
    refresh();
    try {
      const next = await ctx.call(name, args);
      sending = false;
      vault = next;
      // the key in the top bar shows whether the vault is locked
      ctx.applyVault(next);
      paint();
      return true;
    } catch (err) {
      sending = false;
      said.textContent = String(err);
      refresh();
      return false;
    }
  }

  paint();
  // what the window knew may be from before the last task: logins are typed while it is away
  ctx.readVault();

  return {
    el,
    title: 'Vault',
    shown() {
      if (doorKind === 'locked' && !busy) given.input.focus();
    },
    onEvent(event) {
      if (event.type === 'state') {
        const now = event.state === 'running';
        if (now === busy) return;
        busy = now;
        if (busy) {
          // nothing that was typed here stays on the page while Claude works
          for (const one of secrets()) one.input.value = '';
          changing = false;
        }
        paint();
      } else if (event.type === 'vault') {
        // read again by the window: paint only when something is different
        if (JSON.stringify(ctx.vault) === JSON.stringify(vault)) return;
        vault = ctx.vault;
        paint();
      }
    },
  };
}
