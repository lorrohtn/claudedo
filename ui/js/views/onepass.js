// The 1Password part of the vault's screen, since 0.4.6: connecting the
// user's 1Password account in four steps, and what Claude may do with its
// logins after that.
//
// Nothing here ever holds a user name or a password. The program hands back
// accounts, the names and vaults of logins, and rules. A login itself stays
// in 1Password until ClaudeDo types it.

import { h, MAC } from '../dom.js';
import { icon } from '../icons.js';
import { askTwice } from '../confirm.js';

const ABOUT = 'Connect your 1Password account and Claude can use its logins by their names, like the logins in this vault. '
  + 'ClaudeDo asks 1Password for a password only at the moment it types it, and wipes it after. '
  + 'While Claude works it holds the list of your logins in memory, with their user names, to search in. '
  + 'On disk it keeps only the link, sealed like a login: which account, and the rules you give a login.';
const ABOUT_CLI = "ClaudeDo talks to 1Password through 1Password's own command line tool, the 1Password CLI. "
  + (MAC ? 'Homebrew installs it for you, in Terminal. If it asks you something there, answer it there.' : 'winget installs it for you, in a window of its own. If it asks you something there, answer it there.');
const ABOUT_SWITCH = 'In 1Password, open Settings > Developer and turn on "Integrate with 1Password CLI". '
  + "ClaudeDo does not change 1Password's settings itself. Keep 1Password open and unlocked.";
const HELLO = MAC ? 'Touch ID' : 'Windows Hello';
const ABOUT_HELLO = `1Password now asks you to approve ClaudeDo with ${HELLO}. That lasts until ClaudeDo has not asked for 10 minutes, `
  + `12 hours at most, or until you lock 1Password. Only approve ClaudeDo: when 1Password asks for another program, such as ${MAC ? 'Terminal' : 'PowerShell or a terminal'}, say no.`;
const ABOUT_RULES = 'This counts for every login of the account. After connecting you can give one login rules of its own, or keep it from Claude.';
const ABOUT_LINKED = 'ClaudeDo gives Claude the names of these logins, the vault each is in and its web address, never a user name or a password. '
  + 'What ClaudeDo types can be read on the screen where the field shows it, and Claude sees the screen. '
  + `1Password may ask you to approve ClaudeDo again with ${HELLO} while Claude works. `
  + 'In 1Password\'s own reports the 1Password CLI is the program that used a login.';
const LOCKED_LINK = '1Password is connected. Unlock the vault to use it or change it.';
const BROKEN_LINK = MAC
  ? 'The link with 1Password does not open. It was made under another Mac user account, on another Mac or under another vault password, ClaudeDo\'s key in the login Keychain is gone, or it was changed outside ClaudeDo. Disconnect 1Password and connect it again.'
  : 'The link with 1Password does not open. It was made under another Windows account, on another PC or under another vault password, or it was changed outside ClaudeDo. Disconnect 1Password and connect it again.';
// what the computer is called, and what installs the 1Password CLI on it
const THIS = MAC ? 'this Mac' : 'this PC';
const INSTALLER = MAC ? 'Homebrew' : 'winget';

/** Where a login of 1Password may be typed, in a few words. */
function place(row) {
  if (row.off) return 'Kept from Claude';
  const words = [row.titleHas ? `${row.onlyIn || 'Any program'} "${row.titleHas}"` : row.onlyIn || 'Any program'];
  if (row.own) words.push('own rules');
  return words.join(', ');
}

/**
 * The 1Password group of the vault's screen. `send` asks the program for a
 * change that hands back the vault as it stands; the rest is lent by the
 * vault's screen so both look the same.
 */
export function onePasswordGroup({ ctx, send, entry, toggle, isOn, heading }) {
  const group = h('section.group');
  let vault = null;
  let busy = false;
  let asking = '';        // what 1Password or winget is being asked right now
  let wizard = null;      // the steps of connecting, while they are open
  let rows = null;        // the logins of the account, while they are shown
  let openId = null;      // the login whose rules are folded out
  let found = null;       // what connecting found, said once
  let lookAtOpen = null;
  const said = h('p.hint.hint--bad', { role: 'alert' });
  const search = entry('Search', { maxlength: '60', placeholder: 'A part of the name', type: 'search' }, true);
  search.input.addEventListener('input', () => paintRows());

  /** Give the group its content again; what is left out (null) takes no place. */
  const fill = (...kids) => group.replaceChildren(...kids.flat().filter(Boolean));

  /** Ask the program something that is not a change of the vault. Undefined: it said no, and why is on the page. */
  async function ask(name, args, what) {
    if (asking || busy) return undefined;
    asking = what;
    said.textContent = '';
    paint();
    try {
      return await ctx.call(name, args);
    } catch (err) {
      said.textContent = String(err);
      return undefined;
    } finally {
      asking = '';
      paint();
    }
  }

  /** A change that hands back the vault. */
  async function change(name, args) {
    if (asking || busy) return false;
    asking = 'saving';
    said.textContent = '';
    paint();
    const done = await send(name, args, said);
    asking = '';
    paint();
    return done;
  }

  // ---------------------------------------------------------------- connecting

  async function start() {
    wizard = { cli: null, switched: false, accounts: null, account: '', enter: true };
    found = null;
    paint();
    const status = await ask('onepass_status', {}, 'looking');
    if (status && wizard) wizard.cli = status.cli;
    paint();
  }

  async function install() {
    const there = await ask('onepass_install', {}, 'installing');
    if (wizard && there !== undefined) {
      wizard.cli = there;
      if (!there) said.textContent = `The 1Password CLI is not there yet. When ${INSTALLER} is done, press Check again.`;
    }
    paint();
  }

  async function checkAgain() {
    const status = await ask('onepass_status', {}, 'looking');
    if (status && wizard) wizard.cli = status.cli;
    paint();
  }

  async function openSettings() {
    await ask('onepass_open_settings', {}, 'opening');
  }

  async function findAccounts() {
    const accounts = await ask('onepass_accounts', {}, 'accounts');
    if (!wizard || !accounts) return paint();
    wizard.accounts = accounts;
    if (accounts.length === 1) wizard.account = accounts[0].id;
    if (!accounts.length) said.textContent = `1Password has no account on ${THIS} that the CLI can use. Sign in to your account in 1Password first.`;
    paint();
  }

  async function connect() {
    if (!wizard?.account) return;
    const result = await ask('onepass_connect', { account: wizard.account, enter: wizard.enter }, 'connecting');
    if (!result) return;
    found = result;
    wizard = null;
    await ctx.readVault();
  }

  function stepOf(n, name, state, ...body) {
    // state: 'done', 'now' or 'later'
    return h(`li.connect__step.connect__step--${state}`, null,
      h('div.connect__head', null,
        h('span.connect__n', { 'aria-hidden': 'true' }, state === 'done' ? icon('check', 14) : String(n)),
        h('span.connect__name', null, name)),
      state === 'now' ? h('div.connect__body', null, body.flat(Infinity)) : null);
  }

  function paintWizard() {
    const still = busy || Boolean(asking);
    const cliDone = wizard.cli === true;
    const accountDone = Boolean(wizard.account && wizard.accounts);
    const button = (label, onclick, primary = false) => h(primary ? 'button.btn.btn--primary' : 'button.btn', { type: 'button', onclick, disabled: still }, label);

    const cli = stepOf(1, 'The 1Password CLI', cliDone ? 'done' : 'now',
      wizard.cli === null
        ? h('p.hint', null, asking === 'looking' ? `Looking whether it is on ${THIS}...` : '')
        : [
          h('p.hint', null, ABOUT_CLI),
          h('div.actions', null, button('Install the 1Password CLI', install, true), button('Check again', checkAgain)),
          asking === 'installing' ? h('p.hint', null, (MAC ? 'Homebrew is installing it, in Terminal. ClaudeDo waits until it is done.' : 'winget is installing it, in a window of its own. ClaudeDo waits until it is done.')) : null,
        ]);

    const toggleSwitched = () => { wizard.switched = true; paint(); };
    const link = stepOf(2, 'Turn on the link in 1Password', !cliDone ? 'later' : wizard.switched ? 'done' : 'now',
      h('p.hint', null, ABOUT_SWITCH),
      h('div.actions', null, button('Open 1Password settings', openSettings), button('It is on', toggleSwitched, true)));

    const choices = (wizard.accounts || []).map((account) => {
      const radio = h('input', { type: 'radio', name: 'onepass-account', value: account.id, checked: wizard.account === account.id, disabled: still });
      radio.addEventListener('change', () => { wizard.account = account.id; paint(); });
      return h('label.choice', null, radio, h('span.choice__name', null, account.email || account.url), h('span.choice__where', null, account.url));
    });
    const account = stepOf(3, 'Choose your account', !cliDone || !wizard.switched ? 'later' : accountDone ? 'done' : 'now',
      h('p.hint', null, ABOUT_HELLO),
      choices.length ? h('div.choices', null, choices) : null,
      h('div.actions', null, button(wizard.accounts ? 'Look again' : 'Find my accounts', findAccounts, !wizard.accounts)),
      asking === 'accounts' ? h('p.hint', null, `Waiting for 1Password. Approve ClaudeDo with ${HELLO} if it asks.`) : null);
    // a chosen account stays open to change while the last step is shown
    if (accountDone) account.append(h('div.connect__body', null, h('div.choices', null, choices)));

    const enter = toggle('Press Enter after the password', wizard.enter, () => { wizard.enter = isOn(enter); });
    enter.disabled = still;
    const rules = stepOf(4, 'How Claude may use them', accountDone && cliDone && wizard.switched ? 'now' : 'later',
      h('p.hint', null, ABOUT_RULES),
      enter,
      h('div.actions', null, button('Connect', connect, true)),
      asking === 'connecting' ? h('p.hint', null, 'Asking 1Password for the logins of this account...') : null);

    fill(heading('Connect 1Password'), h('ol.connect', null, cli, link, account, rules), said,
      h('div.actions', null, h('button.btn', { type: 'button', disabled: Boolean(asking), onclick: () => { wizard = null; said.textContent = ''; paint(); } }, 'Cancel')));
  }

  // ---------------------------------------------------------------- connected

  async function showLogins() {
    const got = await ask('onepass_logins', {}, 'logins');
    if (got) {
      rows = got;
      openId = null;
    }
    paint();
  }

  function rulesOf(row) {
    const local = h('p.hint.hint--bad', { role: 'alert' });
    const allowed = toggle('Claude may use this login', !row.off, () => look());
    const enter = toggle('Press Enter after the password', row.enter, () => look());
    const program = entry('Only in this program', { maxlength: '64', placeholder: 'Any program', value: row.onlyIn });
    const title = entry('Window title holds', { maxlength: '60', placeholder: 'Any window', value: row.titleHas });
    const save = h('button.btn.btn--primary', { type: 'submit' }, 'Save');
    const back = h('button.btn', { type: 'button' }, "Use the account's rules");
    const rest = h('div', null, enter, h('div.form', null, program.el, title.el));

    function look() {
      rest.hidden = !isOn(allowed);
      for (const control of [allowed, enter, program.input, title.input]) control.disabled = busy || Boolean(asking);
      save.disabled = busy || Boolean(asking);
      back.disabled = busy || Boolean(asking) || !row.own;
    }

    async function keep(rule) {
      local.textContent = '';
      if (await change('onepass_rule', { id: row.id, rule })) await showLogins();
      else local.textContent = said.textContent;
    }
    back.addEventListener('click', () => keep(null));
    const form = h('form.login__more', {
      autocomplete: 'off',
      onsubmit: (event) => {
        event.preventDefault();
        keep({ off: !isOn(allowed), onlyIn: program.input.value, titleHas: title.input.value, enter: isOn(enter) });
      },
    }, h('p.hint', null, `In 1Password: ${row.vault}${row.passwordOnly ? ', a password without a user name' : ''}.`), allowed, rest, h('div.actions', null, save, back), local);
    form.addEventListener('input', look);
    lookAtOpen = look;
    look();
    return form;
  }

  function paintRows() {
    if (!rows) return;
    const wanted = search.input.value.trim().toLowerCase();
    const shown = rows.filter((row) => !wanted || row.name.toLowerCase().includes(wanted) || row.vault.toLowerCase().includes(wanted));
    const list = group.querySelector('.onepass-logins');
    if (!list) return;
    lookAtOpen = null;
    list.replaceChildren(...(shown.length
      ? shown.slice(0, 300).map((row) => {
        const folded = openId !== row.id;
        const head = h('button.login', {
          type: 'button',
          'aria-expanded': String(!folded),
          onclick: () => { openId = folded ? row.id : null; paintRows(); },
        }, icon('chevron', 14), h('span.login__name', null, row.name),
        h('span.login__where', null, place(row)));
        return h('li', null, head, folded ? null : rulesOf(row));
      })
      : [h('li.logins__none', null, wanted ? 'No login has that in its name or its vault.' : 'This account has no logins.')]));
    const more = group.querySelector('.onepass-more');
    if (more) more.textContent = shown.length > 300 ? `The first 300 of ${shown.length}. Search to find the others.` : '';
  }

  function paintLinked(link) {
    const still = busy || Boolean(asking);
    const enter = toggle('Press Enter after the password', link.enter, () => look());
    const save = h('button.btn.btn--primary', { type: 'button', onclick: () => change('onepass_defaults', { enter: isOn(enter) }) }, 'Save');
    const look = () => { save.disabled = still || isOn(enter) === link.enter; };
    enter.disabled = still;
    look();
    const disconnect = askTwice({ label: 'Disconnect 1Password', question: 'Disconnect for good?', disabled: still, run: async () => { if (await change('onepass_disconnect', {})) { rows = null; found = null; } } });
    const own = link.own ? `${link.own} ${link.own === 1 ? 'login has' : 'logins have'} rules of its own${link.off ? `, ${link.off} kept from Claude` : ''}.` : '';
    fill(
      heading('1Password'),
      h('p', null, link.email ? `Connected to ${link.email}.` : 'Connected.'),
      found ? h('p.hint', null, `Claude can use ${found.logins} ${found.logins === 1 ? 'login' : 'logins'} from ${found.vaults} ${found.vaults === 1 ? 'vault' : 'vaults'} by their names now.`) : null,
      h('p.hint', null, ABOUT_LINKED),
      h('div.connect__rules', null, h('p.hint', null, 'For every login without rules of its own:'), enter, h('div.actions', null, save)),
      own ? h('p.hint', null, own) : null,
      rows
        ? [search.el, h('ul.logins.onepass-logins'), h('p.hint.onepass-more')]
        : h('div.actions', null, h('button.btn', { type: 'button', disabled: still, onclick: showLogins }, 'Show my 1Password logins')),
      asking === 'logins' ? h('p.hint', null, `Asking 1Password for the logins. Approve ClaudeDo with ${HELLO} if it asks.`) : null,
      said,
      h('div.actions', null, disconnect));
    search.input.disabled = busy;
    paintRows();
  }

  // ---------------------------------------------------------------- the whole group

  function paint() {
    const link = vault?.onePassword;
    // a vault that is locked shows only that 1Password is connected; one that cannot be read shows nothing
    group.hidden = !vault || (!vault.open && !link);
    if (group.hidden) return;
    if (link && !vault.open) {
      wizard = null;
      rows = null;
      fill(heading('1Password'), h('p.hint', null, LOCKED_LINK));
    } else if (link?.broken) {
      const disconnect = askTwice({ label: 'Disconnect 1Password', question: 'Disconnect for good?', disabled: busy || Boolean(asking), run: () => change('onepass_disconnect', {}) });
      fill(heading('1Password'), h('p.hint.hint--bad', null, BROKEN_LINK), said, h('div.actions', null, disconnect));
    } else if (link) {
      wizard = null;
      paintLinked(link);
    } else if (wizard) {
      paintWizard();
    } else {
      rows = null;
      fill(heading('1Password'), h('p.hint', null, ABOUT),
        h('div.actions', null, h('button.btn', { type: 'button', disabled: busy, onclick: start }, 'Connect 1Password')), said);
    }
  }

  return {
    el: group,
    /** The vault as it stands now, and whether Claude is working. */
    update(next, working) {
      const was = JSON.stringify(vault?.onePassword ?? null);
      vault = next;
      const changed = busy !== working || was !== JSON.stringify(vault?.onePassword ?? null);
      busy = working;
      if (changed || !group.childElementCount) paint();
      else lookAtOpen?.();
    },
    /** Open the steps of connecting, when 1Password is not connected yet. */
    connect() {
      if (vault?.open && !vault.onePassword && !wizard && !busy) start();
    },
  };
}
