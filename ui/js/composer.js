import { h, keysName } from './dom.js';
import { icon } from './icons.js';
import { MODELS, modelName } from './models.js';
import { spoken } from './voice.js';

const TALLEST = 126;   // six lines, then the text scrolls
const READY_EVERY = 5000;   // while you type, Claude's side is asked to get ready this often at the most
const LEVEL_EVERY = 100;    // while you talk, the program is asked this often how loud it hears you
const SEND_AFTER = 400;     // with "Send after talking" on: the words turn white first, then they go
// How hard Claude thinks before each step.
const EFFORT = [['', 'Default'], ['low', 'Low'], ['medium', 'Medium'], ['high', 'High']];
// What the microphone button says it does, by what ClaudeDo is doing with the microphone.
const MIC = { idle: 'Talk instead of typing', opening: 'Stop', listening: 'Stop and write it down', writing: 'Writing down what you said' };
const EAR = { opening: 'Opening the microphone', listening: 'Listening', writing: 'Writing down what you said' };

/** The model that will answer, and its effort when that is not left to the model. */
function answers(settings) {
  const model = modelName(settings.model);
  return settings.effort ? `${model}, ${settings.effort} effort` : model;
}

/** 0:07 */
function minutes(seconds) {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, '0')}`;
}

/** The card you type in: the text, the model that will answer, the microphone and the send button. */
export function composer(ctx, { placeholder, send }) {
  const input = h('textarea', { rows: '1', spellcheck: 'false', placeholder, 'aria-label': 'Message for Claude' });
  // While you talk, what is written down stands in the text in grey: a copy
  // of the text lies over it, word for word in the same place, and colours
  // what was said. The text itself is see-through then, and cannot be typed in.
  const ghost = h('div.ghost', { 'aria-hidden': 'true' });
  const field = h('div.composer__text', null, input, ghost);
  const button = h('button.send', { type: 'submit', disabled: true, title: 'Send', 'aria-label': 'Send' }, icon('send'));
  // The model and its effort are picked right here, for the next message on.
  const named = h('span');
  const model = h('button.composer__model', { type: 'button', 'aria-expanded': 'false', title: 'Pick the model and its effort' }, named, icon('chevron', 12));
  const picker = h('div.picker', { hidden: true, role: 'group', 'aria-label': 'Model and effort' });
  // Talking instead of typing. The program opens the microphone and writes
  // down what it hears, on this PC; this page gets the words and never the
  // sound. They land in the text, and are sent only when you send them.
  const mic = h('button.mic', { type: 'button', 'aria-pressed': 'false', title: MIC.idle, 'aria-label': MIC.idle }, icon('mic'));
  const loud = h('span.meter__fill');
  const meter = h('span.meter', { 'aria-hidden': 'true' }, loud);
  const doing = h('span', { role: 'status' });
  const time = h('span.ear__time', { 'aria-hidden': 'true' });
  const ear = h('div.ear', { hidden: true }, meter, doing, time);
  const trouble = h('p.hint.hint--bad', { role: 'alert' });
  const el = h('form.composer', null,
    field,
    h('div.composer__row', null, model, ear, h('div.composer__do', null, mic, button)),
    trouble,
    picker);
  let asked = 0;   // when Claude's side was last asked to get ready
  let saving = false;   // a pick is on its way to the program
  let stage = 'idle';   // the microphone: idle, opening, listening or writing
  let take = 0;         // every recording has a number, so an answer that comes late is known as late
  let watch = 0;        // the clock that looks at the microphone while it is not idle
  let looking = false;  // the program is being asked how loud it hears
  let shown = 0;        // the level the meter shows, which falls slower than it rises
  let begun = 0;        // when the microphone button was last clicked to start
  let spot = null;      // while you talk: the text as it was, and where the caret stood in it
  let settling = 0;     // the clock that turns the grey words white
  let settled = '';     // the words it turns white

  /**
   * A message is being typed or spoken, so a task is likely to come: the
   * program may start Claude's side now, and then it is up by the time the
   * message is sent. It gets no task from this. The program decides whether
   * it starts anything: not while Claude works or is stopped, and not when
   * the switch in the settings is off.
   */
  function getReady() {
    if (ctx.settings.ahead === false || ctx.run.state !== 'idle' || !(input.value.trim() || stage === 'listening')) return;
    const now = Date.now();
    if (now - asked < READY_EVERY) return;
    asked = now;
    Promise.resolve(ctx.call('warm')).catch(() => {});
  }

  /** One of a few, as the settings show it. */
  function choice(name, options, value, pick) {
    // more than four go in rows, or their names would not fit
    return h(options.length > 4 ? 'div.seg.seg--grid' : 'div.seg', { role: 'group', 'aria-label': name }, options.map(([id, label]) => h('button', {
      type: 'button',
      disabled: saving,
      'aria-pressed': String(id === value),
      'data-key': `${name}:${id}`,
      onclick: () => { if (id !== value) pick(id); },
    }, label)));
  }

  /** Show what will answer, and when the picker is open what there is to pick. */
  function paint(problem = '') {
    const settings = ctx.settings;
    named.textContent = answers(settings);
    if (picker.hidden) return;
    const key = picker.contains(document.activeElement) ? document.activeElement.dataset.key : null;
    picker.replaceChildren(...[
      h('span.picker__name', null, 'Model'),
      choice('Model', MODELS, settings.model, (id) => pick({ model: id })),
      h('span.picker__name', null, 'Effort'),
      choice('Effort', EFFORT, settings.effort || '', (id) => pick({ effort: id })),
      problem ? h('p.hint.hint--bad', { role: 'alert' }, problem) : null,
    ].filter(Boolean));
    if (key) picker.querySelector(`[data-key="${key}"]`)?.focus();
  }

  /** Save one pick. Claude's side that stood ready was told the old one: it is asked for anew. */
  async function pick(change) {
    if (saving) return;
    saving = true;
    let problem = '';
    try {
      const saved = await ctx.call('save_settings', { settings: { ...ctx.settings, ...change } });
      ctx.applySettings(saved);
      asked = 0;
    } catch (err) {
      problem = String(err);
    }
    saving = false;
    paint(problem);
    getReady();
  }

  /** A click anywhere else puts the picker away. */
  function outside(event) {
    if (!el.isConnected || !el.contains(event.target)) open(false);
  }

  function open(on) {
    if (picker.hidden === !on) return;
    picker.hidden = !on;
    model.setAttribute('aria-expanded', String(on));
    if (on) document.addEventListener('mousedown', outside);
    else document.removeEventListener('mousedown', outside);
    paint();
  }

  /**
   * As tall as what is typed, up to six lines. A card that is not on screen
   * (not in the page yet, or put away while Claude works) has no size to
   * measure: it then keeps the one line its stylesheet gives it, never a
   * height of nothing, and is measured again when it is next looked at.
   */
  function fit() {
    input.style.height = 'auto';
    const tall = input.scrollHeight;
    input.style.height = tall ? `${Math.min(tall, TALLEST)}px` : '';
    button.disabled = stage !== 'idle' || !input.value.trim();
  }

  /** The meter: up at once, down slowly. One that follows every syllable is restless to look at. */
  function hear(level) {
    shown = Math.max(level, shown - 0.06);
    loud.style.transform = `scaleX(${shown.toFixed(3)})`;
  }

  /** The button and the row, as the microphone stands. */
  function paintEar() {
    const idle = stage === 'idle';
    const live = stage === 'opening' || stage === 'listening';
    // the microphone key does what the button does
    const key = ctx.settings.mic_key;
    mic.title = key && (idle || live) ? `${MIC[stage]} (${keysName(key)})` : MIC[stage];
    mic.setAttribute('aria-label', MIC[stage]);
    mic.setAttribute('aria-pressed', String(live));
    mic.disabled = stage === 'writing';
    mic.replaceChildren(icon(live ? 'stop' : 'mic'));
    // what ClaudeDo does with the microphone stands where the model stood
    model.hidden = !idle;
    ear.hidden = idle;
    doing.textContent = idle ? '' : EAR[stage];
    meter.hidden = stage !== 'listening';
    if (stage !== 'listening') {
      time.textContent = '';
      shown = 0;
      hear(0);
    }
    button.disabled = !idle || !input.value.trim();
  }

  /** Back to typing: the microphone is no longer this card's concern. */
  function rest() {
    take += 1;
    stage = 'idle';
    clearInterval(watch);
    watch = 0;
    looking = false;
    document.removeEventListener('keydown', onEsc, true);
    paintEar();
  }

  /** Stop and keep nothing: Esc, a click while the microphone is still being opened, or this card left the page. */
  function drop() {
    if (stage === 'idle') return;
    rest();
    unlive(null);
    Promise.resolve(ctx.call('voice_cancel')).catch(() => {});
    if (el.isConnected) input.focus();
  }

  /** Esc, wherever the keyboard is: stop and keep nothing. */
  function onEsc(event) {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    drop();
  }

  /** Where what you say will land: the text as it stands, and the caret in it. Taken when the microphone opens. */
  function hold() {
    flush();
    const from = input.selectionStart ?? input.value.length;
    const to = Math.max(from, input.selectionEnd ?? from);
    spot = { value: input.value, from, to };
  }

  /** The text before and after what is said, with a space where words would touch. */
  function around(said) {
    const before = spot.value.slice(0, spot.from);
    const after = spot.value.slice(spot.to);
    const lead = said && before && !/\s$/.test(before) ? ' ' : '';
    const tail = said && after && !/^\s/.test(after) ? ' ' : '';
    return { head: before + lead, foot: tail + after };
  }

  /**
   * What is said so far, in grey where it will land: what is written down
   * for good, and after it the draft of what was said since, which changes as
   * you talk. The newest words stay in sight.
   */
  function showLive(text, draft) {
    if (!spot) return;
    const said = [text, draft].filter(Boolean).join(' ');
    const { head, foot } = around(said);
    const end = h('span');
    el.classList.add('composer--live');
    input.readOnly = true;
    input.value = head + said + foot;
    ghost.replaceChildren(head,
      h('span.ghost__said', null, text && draft ? `${text} ` : text),
      h('span.ghost__draft', null, draft),
      end,
      foot);
    fit();
    const bottom = end.offsetTop + 21;
    if (bottom > input.scrollTop + input.clientHeight) input.scrollTop = bottom - input.clientHeight;
    ghost.scrollTop = input.scrollTop;
  }

  /** Done with the microphone: the text is the text again, with `said` in it, or as it was before. */
  function unlive(said) {
    clearTimeout(settling);
    settling = 0;
    if (!spot) return;
    const { head, foot } = around(said || '');
    const was = spot;
    spot = null;
    el.classList.remove('composer--live', 'composer--settled');
    input.readOnly = false;
    ghost.replaceChildren();
    input.value = said ? head + said + foot : was.value;
    const at = said ? head.length + said.length : was.from;
    fit();
    if (el.isConnected) {
      input.focus();
      input.setSelectionRange(at, said ? at : was.to);
    }
    if (said) getReady();
  }

  /** The words are written down: the grey turns white where they stand, and then they are the text. */
  function settle(text) {
    showLive(text, '');
    el.classList.add('composer--settled');
    settling = setTimeout(() => unlive(text), 260);
    settled = text;
  }

  /** Words that are still turning white are the text at once. */
  function flush() {
    if (settling) unlive(settled);
  }

  /** The microphone button, while nothing is recorded: the program opens the microphone and listens. */
  async function listen() {
    if (stage !== 'idle' || ctx.run.state !== 'idle') return;
    open(false);
    trouble.textContent = '';
    take += 1;
    const mine = take;
    stage = 'opening';
    begun = performance.now();
    hold();
    document.addEventListener('keydown', onEsc, true);
    watch = setInterval(look, LEVEL_EVERY);
    paintEar();
    let on = false;
    let problem = '';
    try {
      on = await ctx.call('voice_start', { language: spoken(ctx.settings) });
    } catch (err) {
      problem = String(err);
    }
    if (mine !== take) {
      // Stopped while the microphone was being opened. Should the program
      // have heard the stop before the start, it is told once more.
      if (on && stage === 'idle') Promise.resolve(ctx.call('voice_cancel')).catch(() => {});
      return;
    }
    if (!on) {
      // no microphone, or the window was put away meanwhile, which is nothing to report
      rest();
      unlive(null);
      trouble.textContent = problem;
      return;
    }
    stage = 'listening';
    paintEar();
    // a task is likely to follow what is said
    getReady();
  }

  /**
   * Done talking: the program closes the microphone and writes down what it
   * heard. `byUser`: the user ended it, with the button, the key or Enter;
   * then, with the switch in the settings on, the message goes out at once.
   */
  async function finish(byUser = false) {
    if (stage !== 'listening') return;
    const mine = take;
    stage = 'writing';
    paintEar();
    let text = null;
    let problem = '';
    try {
      text = await ctx.call('voice_stop');
    } catch (err) {
      problem = String(err);
    }
    // stopped with Esc while it was being written down
    if (mine !== take) return;
    rest();
    // rest() moved the count on: from here, a new start or an Esc moves it again
    const done = take;
    trouble.textContent = problem;
    // the grey words turn white where they stand; nothing written down leaves the text as it was
    if (text) {
      settle(text);
      // sent once the words have turned white, unless something else happened in between
      if (byUser && ctx.settings.auto_send) {
        setTimeout(() => {
          if (done === take && stage === 'idle' && ctx.run.state === 'idle' && el.isConnected) submit();
        }, SEND_AFTER);
      }
    } else {
      unlive(null);
    }
  }

  /** The microphone key: start talking, or be done. */
  function toggleMic() {
    if (stage === 'idle') listen();
    else if (stage === 'listening') finish(true);
    else if (stage === 'opening') drop();
  }

  /** Ten times a second while the microphone is this card's concern. */
  async function look() {
    // the card left the page, or Claude started to work: nobody is here to talk
    if (!el.isConnected || ctx.run.state !== 'idle') {
      drop();
      return;
    }
    if (stage !== 'listening' || looking) return;
    const mine = take;
    looking = true;
    let now;
    try {
      now = await ctx.call('voice_level');
    } catch {
      now = undefined;
    }
    if (mine !== take) return;
    looking = false;
    if (stage !== 'listening') return;
    if (now === undefined) {
      drop();
    } else if (!now) {
      // the program stopped listening by itself: the window was put away, and nothing was kept
      rest();
      unlive(null);
    } else {
      time.textContent = minutes(now.seconds);
      hear(now.level);
      showLive(now.text || '', now.draft || '');
      // as long as a recording gets
      if (now.full) finish();
    }
  }

  function submit() {
    // Enter while ClaudeDo listens says: done talking. Nothing is sent before the words stand in the text.
    if (stage !== 'idle') {
      finish(true);
      return;
    }
    flush();
    const text = input.value.trim();
    asked = 0;
    if (text) {
      open(false);
      trouble.textContent = '';
      send(text);
    }
  }

  model.addEventListener('click', () => open(picker.hidden));
  mic.addEventListener('click', () => {
    if (stage === 'idle') {
      listen();
      return;
    }
    // the second click of a double click does not end what the first began
    if (performance.now() - begun < 500) return;
    if (stage === 'listening') finish(true);
    else if (stage === 'opening') drop();
  });
  input.addEventListener('input', () => {
    trouble.textContent = '';
    fit();
    getReady();
  });
  // the grey copy scrolls with the text it lies over
  input.addEventListener('scroll', () => { ghost.scrollTop = input.scrollTop; });
  input.addEventListener('keydown', (event) => {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && event.keyCode !== 229) {
      event.preventDefault();
      submit();
    }
  });
  // Esc puts the picker away, and the keyboard back where it came from.
  el.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape' || picker.hidden) return;
    event.preventDefault();
    const inside = picker.contains(document.activeElement);
    open(false);
    if (inside) model.focus();
  });
  el.addEventListener('submit', (event) => {
    event.preventDefault();
    submit();
  });
  // The whole card is the place to type: a click beside the text lands in it.
  el.addEventListener('mousedown', (event) => {
    if (event.target === input || event.target.closest('button')) return;
    event.preventDefault();
    input.focus();
  });

  paint();

  return {
    el,
    /** Puts the keyboard in the card. The card may have been away: its size is taken again first. */
    focus() {
      fit();
      // the settings may have been changed elsewhere since this card was made
      paint();
      input.focus();
      // the window came up or Claude is done: what stands typed here may be sent any moment
      asked = 0;
      getReady();
    },
    /** Replaces what is typed. The one who takes a message empties the card with this. */
    set(text) {
      flush();
      input.value = text;
      fit();
    },
    /** The microphone key was pressed (0.4.9): start talking into this card, or be done. */
    mic: toggleMic,
  };
}
