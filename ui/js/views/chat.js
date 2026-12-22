import { h, clock } from '../dom.js';
import { icon } from '../icons.js';
import { composer } from '../composer.js';
import { deleteButton } from '../confirm.js';
import { markdown } from '../markdown.js';
import { expand } from '../pins.js';

const NEAR = 48;        // this close to the end of the chat counts as at the end
const BY_HAND = 1200;   // a scroll this soon after the reader's wheel, key or pointer is the reader's own

// A chat that was read from disk is not put in the window whole. Up to 0.5.0
// every line was made at once and the page was measured again after each one:
// a chat of 16,900 lines (weeks of work kept in one chat) held the window for
// minutes before a word could be typed. Now the newest lines come first, and
// what came before them is made when the reader scrolls up to it.
const NEWEST = 80;      // about this many lines stand in the window when a chat opens
const EARLIER = 160;    // about this many more come in each time the reader nears the top
const REACH = 600;      // how near that is: this many pixels above what is in sight

/** One conversation: what was said, what Claude did, and the card to answer in. */
export function chatView(ctx, { id = null, title = '', first = '' } = {}) {
  let chatId = id;          // null until a new chat has had its first message
  let shown = 0;            // how many of the chat's lines the window knows of
  let ready = id === null;  // false while an earlier chat is still being read
  let sending = false;
  let steps = null;         // the run of steps the next step joins
  const rows = new Map();   // every step in the window, by its place in the chat
  const early = [];         // reports that arrived before they could be placed
  const asked = [];         // what the user wrote in this chat, for pinning it as a task
  let named = title;        // what the chat is called, the name a pinned task gets at first
  let lines = [];           // an earlier chat, as it was read
  let oldest = 0;           // the place in it of the oldest line that stands in the window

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
  let behind = false;   // the chat got lines while the window was away
  let working = ctx.run.state === 'running';  // Claude is at work, as the last word on it said

  const atEnd = () => log.scrollHeight - log.scrollTop - log.clientHeight < NEAR;
  const toEnd = () => { log.scrollTop = log.scrollHeight; };
  const keep = () => { if (follow) toEnd(); };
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

  /** The row of one step, as the list under a run shows it. */
  function rowOf(step) {
    const { item } = step;
    step.row = h(step.failed ? 'li.step.step--failed' : 'li.step', null,
      h('span.step__n', null, item.n),
      h('span.step__tool', null, item.tool),
      h('span.step__detail', { title: item.text }, item.text));
    return step.row;
  }

  /** The rows of a run are made when the run is first opened: most runs of an old chat never are. */
  function unfold(group) {
    if (group.made) return;
    group.made = true;
    group.list.append(...group.steps.map(rowOf));
  }

  /** A run of steps, folded away under one line. `open`: Claude is taking these steps now. */
  function run(open) {
    const group = { count: 0, failed: 0, label: h('span'), list: h('ol'), steps: [], made: open, el: null };
    const summary = h('summary', null, icon('chevron', 14), group.label);
    group.el = h('details.steps', { open }, summary, group.list);
    // Opened or closed by the reader: they are looking at these steps, so
    // the chat does not move under them. Whether they are at the end is
    // taken again once the list has opened or closed.
    let asked = false;
    summary.addEventListener('click', () => {
      asked = true;
      follow = false;
      // about to open: its rows are there before the list shows
      if (!group.el.open) unfold(group);
    });
    group.el.addEventListener('toggle', () => {
      // opened in a way that was not a click on its line
      if (group.el.open) unfold(group);
      if (!asked) return;
      asked = false;
      follow = atEnd();
    });
    return group;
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
    if (!step) {
      // a step from before what stands in the window: it is made later, with its end known
      if (index < oldest && lines[index]?.kind === 'step') lines[index].ok = ok;
      return;
    }
    if (step.failed === failed) return;
    step.failed = failed;
    step.group.failed += failed ? 1 : -1;
    step.row?.classList.toggle('step--failed', failed);
    count(step.group);
  }

  /**
   * One line of the chat as what stands in the window: a message, a remark,
   * or a step in the run of steps before it. `into` takes what is new, `last`
   * is the run the line may join, `index` its place in the chat. Gives back
   * the run that the next line may join.
   */
  function put(into, last, item, index, live) {
    if (item.kind === 'step') {
      const group = last ?? run(live);
      if (!last) into.append(group.el);
      const step = { item, group, failed: item.ok === false, row: null };
      group.steps.push(step);
      group.count += 1;
      if (step.failed) group.failed += 1;
      if (group.made) group.list.append(rowOf(step));
      rows.set(index, step);
      count(group);
      return group;
    }
    if (item.kind === 'note') {
      into.append(h('p.note', null, item.text));
    } else if (item.kind === 'user') {
      // your words in a bubble on the right, exactly as you typed them
      into.append(h('div.msg.msg--user', { title: clock(item.at) }, item.text));
    } else {
      // Claude's without a bubble, the Claude app's way, and with its markdown shown as such
      into.append(h('div.msg.msg--claude.md', { title: clock(item.at) }, markdown(item.text)));
    }
    return null;
  }

  /** A line that comes in now, at the end of the chat. */
  function add(item) {
    if (away) behind = true;
    if (item.kind === 'user') asked.push(item.text);
    steps = put(flow, steps, item, shown, true);
    shown += 1;
    keep();
  }

  // What came before the lines in the window. It stands above them for as
  // long as there is more, and is the button for whoever does not scroll.
  const more = h('button.earlier', { type: 'button', onclick: () => earlier(EARLIER) }, 'Show earlier messages');
  const near = new IntersectionObserver((seen) => {
    if (seen.some((one) => one.isIntersecting)) earlier(EARLIER);
  }, { root: log, rootMargin: `${REACH}px 0px 0px 0px` });

  /**
   * Put about `many` of the lines before the oldest one in the window above
   * it. A run of steps is never cut in two. What the reader is looking at
   * stays where it is: the chat grows upwards, out of sight.
   */
  function earlier(many) {
    if (!oldest) return;
    let from = Math.max(0, oldest - many);
    while (from > 0 && lines[from].kind === 'step' && lines[from - 1].kind === 'step') from -= 1;
    const part = document.createDocumentFragment();
    let last = null;
    for (let i = from; i < oldest; i += 1) last = put(part, last, lines[i], i, false);
    // the newest lines of all: a step that comes in now joins the run they end in
    if (oldest === lines.length) steps = last;

    // the line that stood oldest in the window is held where it is
    const held = more.isConnected ? more.nextElementSibling : flow.firstElementChild;
    const was = held ? held.getBoundingClientRect().top : 0;
    oldest = from;
    near.unobserve(more);
    if (held) held.before(part);
    else flow.append(part);
    if (oldest) {
      if (!more.isConnected) flow.prepend(more);
      // looked at afresh: when the top is still near, the next lines follow on the next frame
      near.observe(more);
    } else {
      more.remove();
    }
    if (follow) {
      toEnd();
    } else if (held) {
      const moved = held.getBoundingClientRect().top - was;
      if (moved) log.scrollTop += moved;
    }
  }

  /** A report from the program: a new line, or how a step ended. Lines the window knows of are skipped. */
  function place(event) {
    if (event.chatId !== chatId) return;
    if (event.type === 'step') ended(event.index, event.ok);
    else if (event.index >= shown) add(event.item);
  }

  async function read() {
    try {
      const chat = await ctx.call('load_chat', { id: chatId });
      ctx.setTitle(chat.title);
      named = chat.title;
      lines = chat.items;
      shown = lines.length;
      oldest = shown;
      // all of it, also what does not stand in the window yet: pinning takes the whole chat
      asked.push(...lines.filter((item) => item.kind === 'user').map((item) => item.text));
      // a chat opens at its newest line, and with its newest lines only
      follow = true;
      earlier(NEWEST);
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
      near.disconnect();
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
