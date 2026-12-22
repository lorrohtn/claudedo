// What cannot be undone takes two clicks: the first one asks, a second one
// within three seconds does it. Used for deleting a chat or a login, for
// emptying the vault and for disconnecting 1Password.
//
// The second click only counts half a second after the first (since 0.5.1):
// a double click asks and does not do. Before, a double click on "Empty the
// vault" emptied it. Esc takes the question back, and so does leaving the
// button with the pointer or with the keyboard.

import { h } from './dom.js';
import { icon } from './icons.js';

/** How long after the question a click is not heard, in milliseconds. */
const HOLD = 500;
/** How long the question stays, in milliseconds. */
const STAYS = 3000;

/**
 * The two clicks, for a button of any look. `ask` shows the question,
 * `calm` shows the button as it was, `run` does it.
 */
function twoClicks(button, { ask, calm, run }) {
  let armed = 0;
  let since = 0;
  let running = false;

  const rest = () => {
    clearTimeout(armed);
    armed = 0;
    calm();
  };

  button.addEventListener('click', async () => {
    if (running) return;
    if (!armed) {
      ask();
      since = performance.now();
      armed = setTimeout(rest, STAYS);
      return;
    }
    // the second click of a double click does not do what the first one asked
    if (performance.now() - since < HOLD) return;
    clearTimeout(armed);
    running = true;
    try {
      await run();
    } finally {
      running = false;
      rest();
    }
  });
  button.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape' || !armed || running) return;
    // this Esc is for the question, not for whatever else listens in the window
    event.preventDefault();
    event.stopPropagation();
    rest();
  });
  const leave = () => {
    // The question changes the size of the button: a pointer that is next to
    // it right after that has not left it.
    if (armed && !running && performance.now() - since >= HOLD) rest();
  };
  button.addEventListener('pointerleave', leave);
  button.addEventListener('blur', leave);

  rest();
}

/**
 * deleteButton({ title: 'Delete this chat', question: 'Delete for good?', run })
 * `run` does the deleting and deals with its own failure.
 */
export function deleteButton({ title, question, run, disabled = false }) {
  const button = h('button.icon-btn', { type: 'button', disabled });
  twoClicks(button, {
    ask: () => {
      button.classList.add('icon-btn--armed');
      button.title = '';
      button.removeAttribute('aria-label');
      button.replaceChildren(question);
    },
    calm: () => {
      button.classList.remove('icon-btn--armed');
      button.title = title;
      button.setAttribute('aria-label', title);
      button.replaceChildren(icon('trash'));
    },
    run,
  });
  return button;
}

/**
 * askTwice({ label: 'Empty the vault', question: 'Delete all 12 logins?', run })
 * The same in words: a button that shows its question on the first click and
 * acts on the second. `run` deals with its own failure.
 */
export function askTwice({ label, question, run, disabled = false }) {
  const button = h('button.btn', { type: 'button', disabled });
  twoClicks(button, {
    ask: () => {
      button.classList.add('btn--armed');
      button.textContent = question;
    },
    calm: () => {
      button.classList.remove('btn--armed');
      button.textContent = label;
    },
    run,
  });
  return button;
}
