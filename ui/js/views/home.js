import { h, clock, dayName } from '../dom.js';
import { icon } from '../icons.js';
import { composer } from '../composer.js';
import { deleteButton } from '../confirm.js';
import { expand, pinForm, pinList } from '../pins.js';

/** The first screen: what ClaudeDo is for, the card a new chat starts in, and every chat there has been. */
export function homeView(ctx, params = {}) {
  let chats = [];
  // The list scrolls as one: the pinned tasks (or their form) on top, the
  // chats under them. Each part is filled apart, so a form being typed in is
  // never taken out of the page and put back, which would lose the cursor.
  const top = h('div');
  const days = h('div');
  const list = h('div.chats', null, top, days);
  // said under the card when a /word names no pinned task
  const miss = h('p.pins__miss', { role: 'alert', hidden: true });
  const box = composer(ctx, {
    placeholder: 'What should Claude do on this computer?',
    send(text) {
      const asked = expand(text, ctx.pins);
      if (asked.missing) {
        miss.textContent = `There is no pinned task called /${asked.missing}.`;
        miss.hidden = false;
        box.set(text);
        return;
      }
      miss.hidden = true;
      ctx.open('chat', { first: asked.text ?? text });
    },
  });

  // The pinned tasks stand above the chats. Their form takes their place
  // while a task is pinned or changed.
  let form = null;
  const pins = pinList(ctx, {
    start: (pin) => {
      if (ctx.run.state === 'idle') ctx.open('chat', { first: pin.text });
    },
    edit: (pin) => openForm(pin),
    add: () => openForm({ name: '', text: '' }),
  });
  function openForm(pin) {
    form = pinForm(ctx, pin, (saved) => {
      if (saved) ctx.applyPins(saved);
      form = null;
      paint();
      box.focus();
    });
    paint();
    list.scrollTop = 0;
    form.focus();
  }
  // Only there while a part Claude needs is missing on this computer.
  const notice = h('button.notice', { type: 'button', hidden: true, onclick: () => ctx.open('settings') },
    h('span.notice__text'),
    h('span.notice__go', null, 'Open settings'));

  // Only there while the vault holds logins and is locked: said before a task
  // is typed, because a task that needs a login would stop halfway.
  const vaultNotice = h('button.notice', { type: 'button', hidden: true, onclick: () => ctx.open('vault') },
    h('span.notice__text', null, 'The vault is locked. Claude cannot use your logins.'),
    h('span.notice__go', null, 'Unlock'));

  // Only there when "Start with Windows" was on and went off without
  // ClaudeDo's doing, as an uninstaller does. ClaudeDo does not switch it back
  // on by itself: the switch is yours, and this is the way to it.
  const startNotice = h('button.notice', {
    type: 'button',
    hidden: !ctx.info.autostartDropped,
    onclick: () => {
      ctx.info.autostartDropped = false;
      ctx.open('settings');
    },
  },
    h('span.notice__text', null, (/Mac/.test(navigator.platform || navigator.userAgent) ? 'Open at login' : 'Start with Windows') + ' was switched off outside ClaudeDo.'),
    h('span.notice__go', null, 'Open settings'));

  // Only there when the settings file was not as ClaudeDo itself last saved
  // it (since 0.5.1): something else changed it, and ClaudeDo put its own
  // back, or ClaudeDo's own record of it is gone and it could not check.
  const outside = ctx.info.settingsOutside;
  const settingsNotice = h('button.notice', {
    type: 'button',
    hidden: outside !== 'restored' && outside !== 'unchecked',
    onclick: () => {
      ctx.info.settingsOutside = 'no';
      ctx.open('settings');
    },
  },
    h('span.notice__text', null, outside === 'unchecked'
      ? 'ClaudeDo could not check whether its settings were changed outside ClaudeDo. Look them over, your own rules too.'
      : 'The settings file was changed outside ClaudeDo. ClaudeDo put its own settings back.'),
    h('span.notice__go', null, 'Open settings'));

  const el = h('section.home', null,
    h('p.lede', null, 'Hand Claude the keys to this computer. Esc takes them back.'),
    h('div', null, notice, vaultNotice, startNotice, settingsNotice, box.el, miss),
    list);

  function paintVault() {
    const vault = ctx.vault;
    vaultNotice.hidden = !(vault?.hasPassword && !vault.open && vault.logins.length);
  }

  function paint() {
    const rows = [];
    let day = '';
    for (const chat of chats) {
      const name = dayName(chat.updatedAt);
      if (name !== day) {
        day = name;
        rows.push(h('h2.day', null, name));
      }
      const live = ctx.run.state === 'running' && ctx.run.chatId === chat.id;
      // a bin beside every chat: the first click asks, a second one deletes it.
      // Not beside the chat Claude works in.
      const bin = deleteButton({
        title: `Delete ${chat.title}`,
        question: 'Delete?',
        disabled: live,
        async run() {
          try {
            await ctx.call('delete_chat', { id: chat.id });
            miss.hidden = true;
          } catch (err) {
            miss.textContent = `Not deleted: ${err}`;
            miss.hidden = false;
          }
        },
      });
      bin.classList.add('chatline__bin');
      rows.push(h('div.chatline', null,
        h('button.chatrow', { type: 'button', onclick: () => ctx.open('chat', { id: chat.id, title: chat.title }) },
          h('span.chatrow__title', null, chat.title),
          h(live ? 'span.chatrow__time.chatrow__time--live' : 'span.chatrow__time', null,
            live ? (ctx.run.acting ? 'Working' : 'Thinking') : clock(chat.updatedAt))),
        bin));
    }
    if (!rows.length) rows.push(h('p.empty', null, 'No chats yet. Every chat you start is kept here.'));
    pins.paint(ctx.pins, ctx.run.state !== 'idle');
    const above = form ? form.el : pins.el;
    if (top.firstChild !== above) top.replaceChildren(above);
    days.replaceChildren(...rows);
  }

  async function read() {
    try {
      chats = await ctx.call('list_chats');
      paint();
    } catch (err) {
      days.replaceChildren(h('p.empty', null, `The chats could not be read: ${err}`));
    }
  }

  /** Is everything a task needs on this computer? If not, say so before a task is typed. */
  async function check() {
    try {
      const engine = await ctx.call('engine_status', { account: false });
      const missing = engine.missing.length;
      notice.hidden = engine.ready;
      notice.firstChild.textContent = `Claude cannot start yet: ${missing} ${missing === 1 ? 'part is' : 'parts are'} missing on this computer.`;
    } catch {
      notice.hidden = true;
    }
  }

  read();
  check();
  paintVault();
  // came here from "Pin this task" in a chat
  if (params.pin) openForm(params.pin);

  return {
    el,
    actions: [h('button.icon-btn', { type: 'button', title: 'Settings', 'aria-label': 'Settings', onclick: () => ctx.open('settings') }, icon('settings'))],
    shown: () => (form ? form.focus() : box.focus()),
    mic: () => box.mic(),
    onEvent(event) {
      if (event.type === 'state') {
        paint();
        if (event.state === 'idle') box.focus();
      } else if (event.type === 'chats') {
        read();
      } else if (event.type === 'pins') {
        paint();
      } else if (event.type === 'engine') {
        check();
      } else if (event.type === 'vault') {
        paintVault();
      } else if (event.type === 'shown') {
        read();
        check();
        box.focus();
      }
    },
  };
}
