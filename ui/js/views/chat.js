import { h, clock } from '../dom.js';
import { icon } from '../icons.js';
import { composer } from '../composer.js';
import { deleteButton } from '../confirm.js';
import { markdown } from '../markdown.js';
import { expand } from '../pins.js';

const NEAR = 48;        // this close to the end of the chat counts as at the end
const BY_HAND = 1200;   // a scroll this soon after the reader's wheel, key or pointer is the reader's own

/** One conversation: what was said, what Claude did, and the card to answer in. */
export function chatView(ctx, { id = null, title = '', first = '' } = {}) {
  let chatId = id;          // null until a new chat has had its first message
  let shown = 0;            // how many of the chat's lines are on screen
  let ready = id === null;  // false while an earlier chat is still being read
  let sending = false;
  let steps = null;         // the run of steps the next step joins
  const rows = new Map();   // every step on screen, by its place in the chat
  const early = [];         // reports that arrived before they could be placed
  const asked = [];         // what the user wrote in this chat, for pinning it as a task
  let named = title;        // what the chat is called, the name a pinned task gets at first

  // The lines stand in `flow`, and `log` is the window they scroll in: how
  // tall the chat is and how much room it has are measured apart.
  const flow = h('div.log__flow');
  const log = h('div.log', { role: 'log', tabindex: '0', 'aria-label': 'Conversation' }, flow);
  const box = composer(ctx, { placeholder: 'Reply to Claude', send });
  const el = h('section.chat', null, log, box.el);

  // The newest line stays in sight. `follow` says the reader is at the end of
  // the chat and stays there: the chat then goes to its end again whenever a
  // line comes in, a line changes height (a typeface that arrives late) or
  // the room for the chat changes (the card below, the window coming back).
  // It is remembered and not measured anew each time: up to 0.4.1 every new
  // line asked whether the chat stood at its end, and one answer of no, taken
  // while the page was being laid out again or while the window was away,
  // left the chat where it stood for the rest of a task. Only the reader's
  // own hand ends it now, by scrolling away from the end.
  let follow = true;
  let hand = 0;         // when the reader last moved the chat by hand
  let away = false;     // the window is off the screen, as the program says
  let filling = false;  // an earlier chat is being put on screen: to its end once, when all of it stands
  let behind = false;   // the chat got lines while the window was away
  let working = ctx.run.state === 'running';  // Claude is at work, as the last word on it said

  const atEnd = () => log.scrollHeight - log.scrollTop - log.clientHeight < NEAR;
  const toEnd = () => { log.scrollTop = log.scrollHeight; };
  const keep = () => { if (follow && !filling) toEnd(); };
  /** To the end now, and again once the page is laid out and drawn: a window that comes back gets its sizes a moment later. */
  function settle() {
    keep();
    requestAnimationFrame(() => {
      keep();
      requestAnimationFrame(keep);
    });
    for (const ms of [150, 450]) setTimeout(keep, ms);
  }

  const byHand = () => { hand = performance.now(); };
  for (const name of ['wheel', 'touchmove', 'keydown', 'pointerdown']) log.addEventListener(name, byHand, { passive: true });
  // a pull on the scrollbar, or a selection drawn past the edge
  log.addEventListener('pointermove', (event) => { if (event.buttons) byHand(); }, { passive: true });
  log.addEventListener('scroll', () => {
    if (atEnd()) {
      follow = true;
    } else if (performance.now() - hand < BY_HAND) {
      // the reader went up to read: the chat stays where they put it, and a
      // long pull on the scrollbar stays theirs for as long as it moves
      follow = false;
      hand = performance.now();
    }
  }, { passive: true });

  const sized = new ResizeObserver(keep);
  sized.observe(log);
  sized.observe(flow);

  // The page itself can be told it is in sight again, apart from the program's
  // own word for it. Taken off again when the window shows another view (left).
  function seen() {
    if (!document.hidden) settle();
  }
  document.addEventListener('visibilitychange', seen);

  /** A remark from the window itself. It is not part of the chat and is not kept. */
  function say(text) {
    flow.append(h('p.note.note--bad', null, text));
    keep();
  }

  function count(group) {
    group.label.textContent = `${group.count} ${group.count === 1 ? 'step' : 'steps'}`
      + (group.failed ? `, ${group.failed} refused or failed` : '');
  }

  /**
   * How a step ended. A step that was let through says nothing until then;
   * only a refusal or a failure shows. Not named settle: that is the way to
   * the end of the chat, above, and a second function of one name would
   * silently take the place of the first.
   */
  function ended(index, ok) {
    const step = rows.get(index);
    const failed = ok === false;
    if (!step || step.failed === failed) return;
    step.failed = failed;
    step.group.failed += failed ? 1 : -1;
    step.row.classList.toggle('step--failed', failed);
    count(step.group);
  }

  function add(item, live) {
    if (away) behind = true;

    if (item.kind === 'step') {
      if (!steps) {
        steps = { count: 0, failed: 0, label: h('span'), list: h('ol') };
        const summary = h('summary', null, icon('chevron', 14), steps.label);
        const group = h('details.steps', { open: live }, summary, steps.list);
        // Opened or closed by the reader: they are looking at these steps, so
        // the chat does not move under them. Whether they are at the end is
        // taken again once the list has opened or closed.
        let asked = false;
        summary.addEventListener('click', () => {
          asked = true;
          follow = false;
        });
        group.addEventListener('toggle', () => {
          if (!asked) return;
          asked = false;
          follow = atEnd();
        });
        flow.append(group);
      }
      const row = h('li.step', null,
        h('span.step__n', null, item.n),
        h('span.step__tool', null, item.tool),
        h('span.step__detail', { title: item.text }, item.text));
      steps.count += 1;
      steps.list.append(row);
      rows.set(shown, { row, group: steps, failed: false });
      count(steps);
      ended(shown, item.ok);
    } else {
      steps = null;
      if (item.kind === 'note') {
        flow.append(h('p.note', null, item.text));
      } else if (item.kind === 'user') {
        asked.push(item.text);
        // your words in a bubble on the right, exactly as you typed them
        flow.append(h('div.msg.msg--user', { title: clock(item.at) }, item.text));
      } else {
        // Claude's without a bubble, the Claude app's way, and with its markdown shown as such
        flow.append(h('div.msg.msg--claude.md', { title: clock(item.at) }, markdown(item.text)));
      }
    }

    shown += 1;
    keep();
  }

  /** A report from the program: a new line, or how a step ended. Lines already on screen are skipped. */
  function place(event) {
    if (event.chatId !== chatId) return;
    if (event.type === 'step') ended(event.index, event.ok);
    else if (event.index >= shown) add(event.item, true);
  }

  async function read() {
    try {
      const chat = await ctx.call('load_chat', { id: chatId });
      ctx.setTitle(chat.title);
      named = chat.title;
      // Going to the end has the whole chat laid out. Done for every line, a
      // chat of thousands of steps took many seconds to open (up to 0.4.12).
      filling = true;
      try {
        for (const item of chat.items) add(item, false);
      } finally {
        filling = false;
      }
      // a chat opens at its newest line
      follow = true;
      settle();
    } catch (err) {
      say(`This chat could not be opened: ${err}`);
    }
    ready = true;
    for (const event of early.splice(0)) place(event);
  }

  async function send(typed) {
    if (sending || !ready || ctx.run.state !== 'idle') return;
    // "/name": the pinned task of that name
    const wanted = expand(typed, ctx.pins);
    if (wanted.missing) {
      say(`There is no pinned task called /${wanted.missing}.`);
      return;
    }
    const text = wanted.text ?? typed;
    sending = true;
    // who sends a message reads on from there: their words, and what Claude does with them
    follow = true;
    box.set('');
    try {
      const sent = await ctx.call('send_message', { chatId, text });
      if (chatId === null) {
        chatId = sent.chatId;
        ctx.setTitle(sent.title);
        named = sent.title;
        ctx.setActions(actions());
      }
    } catch (err) {
      early.length = 0;
      box.set(text);
      say(`Not sent: ${err}`);
    }
    sending = false;
    for (const event of early.splice(0)) place(event);
  }

  function actions() {
    if (chatId === null) return [];
    const pin = h('button.icon-btn', {
      type: 'button',
      title: 'Pin this task',
      'aria-label': 'Pin this task',
      // what the user asked in this chat becomes the task, to read over and change before it is pinned
      onclick: () => ctx.open('home', { pin: { name: String(named || '').length <= 40 ? named || '' : '', text: asked.join('\n\n') } }),
    }, icon('pin'));
    return [pin, deleteButton({
      title: 'Delete this chat',
      question: 'Delete for good?',
      async run() {
        try {
          await ctx.call('delete_chat', { id: chatId });
          ctx.open('home');
        } catch (err) {
          say(`Not deleted: ${err}`);
        }
      },
    })];
  }

  if (!ready) read();
  else if (first) send(first);

  return {
    el,
    title: title || 'New chat',
    actions: actions(),
    shown() {
      box.focus();
      settle();
    },
    mic: () => box.mic(),
    /** Another view takes the window: nothing on the page holds on to this chat any more. */
    left() {
      document.removeEventListener('visibilitychange', seen);
      sized.disconnect();
    },
    onEvent(event) {
      if (event.type === 'item' || event.type === 'step') {
        if (!ready || sending) early.push(event);
        else place(event);
      } else if (event.type === 'hidden') {
        away = true;
      } else if (event.type === 'shown') {
        away = false;
        box.focus();
        // Claude worked while the window was away: what it did and said last
        // is what the reader comes back to, wherever the chat stood before
        if (behind) follow = true;
        behind = false;
        settle();
      } else if (event.type === 'state') {
        // Claude is done or was stopped: the reader comes back to the end of
        // the chat, where Claude's last words or the note of the stop stand
        if (working && event.state !== 'running') follow = true;
        working = event.state === 'running';
        if (event.state === 'idle') box.focus();
        // the card to answer in comes and goes, and takes room from the chat
        if (event.state !== 'running') settle();
      }
    },
  };
}
