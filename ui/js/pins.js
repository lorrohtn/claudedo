// Pinned tasks: a task the user gives Claude often, kept under a name. One
// click on the first screen starts it, and so does its word in the card:
// "/self-assessments", with more words after it if the task needs them today.
// What is sent is the task's own text, as the user's message.

import { h } from './dom.js';
import { icon } from './icons.js';

const MOST_NAME = 40;       // the program has the same limits
const MOST_TEXT = 20000;

/** The word a task is started by: its name in small letters, with a dash between the words. */
export function wordOf(name) {
  return String(name ?? '').trim().toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, '-')
    .replace(/^-+|-+$/g, '');
}

/**
 * The message a card's text stands for. "/name" is that pinned task; "/name
 * and only the urgent ones" is the task with those words added. Null: the
 * text names no pinned task. `missing` is set when it looks like a task word
 * that is not there.
 */
export function expand(text, pins) {
  const said = String(text ?? '').trim();
  const asked = said.match(/^\/([^\s/]+)(?:\s+([\s\S]*))?$/);
  if (!asked) return { text: null, missing: null };
  const word = wordOf(asked[1]);
  const pin = (pins || []).find((one) => wordOf(one.name) === word);
  if (!pin) return { text: null, missing: asked[1] };
  const more = (asked[2] || '').trim();
  return { text: more ? `${pin.text}\n\n${more}` : pin.text, missing: null, pin };
}

/**
 * A form to pin a task or change one. `pin`: the task as it is (with an id
 * when it is pinned already). `done` is called with the pinned tasks after a
 * save or a delete, and with nothing when the form is closed unchanged.
 */
export function pinForm(ctx, pin, done) {
  const problem = h('p.banner.banner--bad', { role: 'alert' });
  const name = h('input.input', { type: 'text', maxlength: String(MOST_NAME), autocomplete: 'off', spellcheck: 'false', value: pin.name || '', placeholder: 'Self assessments' });
  const text = h('textarea.input.input--area', { maxlength: String(MOST_TEXT), spellcheck: 'false', placeholder: 'What Claude should do, step by step, as you would type it.' });
  text.value = pin.text || '';
  const word = h('span.pinform__word');
  const showWord = () => {
    const w = wordOf(name.value);
    word.textContent = w ? `Start it with /${w}` : '';
  };
  name.addEventListener('input', showWord);
  showWord();

  let busy = false;
  async function save(event) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    problem.textContent = '';
    try {
      const pins = await ctx.call('save_pin', { id: pin.id ?? null, name: name.value, text: text.value });
      done(pins);
    } catch (err) {
      problem.textContent = String(err);
    }
    busy = false;
  }

  let armed = false;
  const remove = h('button.btn', {
    type: 'button',
    hidden: !pin.id,
    onclick: async () => {
      if (!armed) {
        armed = true;
        remove.classList.add('btn--armed');
        remove.textContent = 'Unpin for good?';
        return;
      }
      try {
        done(await ctx.call('delete_pin', { id: pin.id }));
      } catch (err) {
        problem.textContent = String(err);
      }
    },
  }, 'Unpin');

  const form = h('form.pinform', { onsubmit: save },
    h('h2.group__name', null, pin.id ? 'Change the pinned task' : 'Pin a task'),
    problem,
    h('label.entry', null, h('span.entry__name', null, 'Name'), name, word),
    h('label.entry', null, h('span.entry__name', null, 'What Claude does'), text),
    h('div.actions', null,
      h('button.btn.btn--primary', { type: 'submit' }, pin.id ? 'Save' : 'Pin'),
      h('button.btn', { type: 'button', onclick: () => done(null) }, 'Cancel'),
      remove));
  return { el: form, focus: () => (pin.name ? text : name).focus() };
}

/** The pinned tasks on the first screen: one row each, a click starts it. */
export function pinList(ctx, { start, edit, add }) {
  const el = h('section.pins');
  function paint(pins, busy) {
    const rows = (pins || []).map((pin) => h('div.pinrow', null,
      h('button.chatrow.pinrow__run', {
        type: 'button',
        disabled: busy,
        title: pin.text,
        onclick: () => start(pin),
      },
        h('span.pinrow__icon', { 'aria-hidden': 'true' }, icon('pin')),
        h('span.chatrow__title', null, pin.name),
        h('span.chatrow__time', null, `/${wordOf(pin.name)}`)),
      h('button.icon-btn.pinrow__edit', { type: 'button', title: `Change ${pin.name}`, 'aria-label': `Change ${pin.name}`, onclick: () => edit(pin) }, icon('edit'))));
    el.replaceChildren(
      h('div.pins__head', null,
        h('h2.day', null, 'Pinned tasks'),
        h('button.pins__add', { type: 'button', onclick: add }, '+ Pin a task')),
      ...(rows.length ? rows : [h('p.pins__none', null, 'A task you give Claude often can be pinned here, and started again with one click or with its /word.')]));
  }
  return { el, paint };
}
