// What cannot be undone takes two clicks: the first one asks, a second one
// within three seconds does it. Used for deleting a chat or a login, and for
// emptying the vault.

import { h } from './dom.js';
import { icon } from './icons.js';

/**
 * deleteButton({ title: 'Delete this chat', question: 'Delete for good?', run })
 * `run` does the deleting and deals with its own failure.
 */
export function deleteButton({ title, question, run, disabled = false }) {
  let armed = 0;
  let deleting = false;
  const button = h('button.icon-btn', { type: 'button', disabled });

  const rest = () => {
    clearTimeout(armed);
    armed = 0;
    button.classList.remove('icon-btn--armed');
    button.title = title;
    button.setAttribute('aria-label', title);
    button.replaceChildren(icon('trash'));
  };

  button.addEventListener('click', async () => {
    if (deleting) return;
    if (!armed) {
      button.classList.add('icon-btn--armed');
      button.title = '';
      button.removeAttribute('aria-label');
      button.replaceChildren(question);
      armed = setTimeout(rest, 3000);
      return;
    }
    clearTimeout(armed);
    deleting = true;
    try {
      await run();
    } finally {
      deleting = false;
      rest();
    }
  });

  rest();
  return button;
}

/**
 * askTwice({ label: 'Empty the vault', question: 'Delete all 12 logins?', run })
 * The same in words: a button that shows its question on the first click and
 * acts on the second. `run` deals with its own failure.
 */
export function askTwice({ label, question, run, disabled = false }) {
  let armed = 0;
  let running = false;
  const button = h('button.btn', { type: 'button', disabled });

  const rest = () => {
    clearTimeout(armed);
    armed = 0;
    button.classList.remove('btn--armed');
    button.textContent = label;
  };

  button.addEventListener('click', async () => {
    if (running) return;
    if (!armed) {
      button.classList.add('btn--armed');
      button.textContent = question;
      armed = setTimeout(rest, 3000);
      return;
    }
    clearTimeout(armed);
    running = true;
    try {
      await run();
    } finally {
      running = false;
      rest();
    }
  });

  rest();
  return button;
}
