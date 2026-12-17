// What ClaudeDo draws over one screen while Claude works: the line around it,
// the note at the top and Claude's own pointer. The program behind this page
// calls the five things in `veil` below. The page itself asks nothing of the
// program and can do nothing on the pc: it only draws.

import { theme, channels } from './themes.js';

const page = document.body;
const note = document.querySelector('.veil__note');
const pointer = document.getElementById('pointer');
const stepLine = document.getElementById('step');
const stepN = document.getElementById('step-n');
const stepClock = document.getElementById('step-clock');
const stepWhat = document.getElementById('step-what');

/** When the task began, on this page's own clock. The program says how long it has run. */
let began = 0;
let ticking = 0;

/** How long the task has run: 0:07, 12:40, 1:02:03. */
function ran() {
  const seconds = Math.max(0, Math.floor((performance.now() - began) / 1000));
  const two = (n) => String(n).padStart(2, '0');
  const minutes = Math.floor(seconds / 60);
  stepClock.textContent = minutes < 60
    ? `${minutes}:${two(seconds % 60)}`
    : `${Math.floor(minutes / 60)}:${two(minutes % 60)}:${two(seconds % 60)}`;
}

// Where this screen begins on the whole desktop, counted in the pixels of the
// screens themselves, and the colour of ClaudeDo's window (since 0.4.11). The
// program fills this in before the page loads.
const origin = window.__veil ?? { x: 0, y: 0 };
// on macOS: the note hangs below the menu bar (and a MacBook's camera notch)
if (origin.top) note.style.top = `${origin.top / devicePixelRatio}px`;

// The line, the note and the pointer in the accent of the chosen theme.
const tint = theme(origin.theme);
document.documentElement.style.setProperty('--accent', tint.tones[5]);
document.documentElement.style.setProperty('--on-accent', tint.on);
document.documentElement.style.setProperty('--glow', channels(tint.tones[5]));

/** A place on the desktop, as a place on this page. */
const here = (X, Y) => ({ x: (X - origin.x) / devicePixelRatio, y: (Y - origin.y) / devicePixelRatio });

/** Where the pointer stands, or is on its way to, on this page. */
let at = null;

function put(place, ms) {
  at = place;
  pointer.style.setProperty('--glide', `${ms}ms`);
  pointer.style.transform = `translate3d(${place.x}px, ${place.y}px, 0)`;
}

/** Where the pointer comes from the first time: from under the note. */
function home() {
  const box = note.getBoundingClientRect();
  return { x: box.left + box.width / 2, y: box.bottom + 6 };
}

const veil = {
  /** This screen is marked: Claude works here. */
  begin() {
    page.classList.add('veil--on');
  },

  /** Claude's pointer goes to a place on the desktop and takes `ms` milliseconds over it. */
  point(X, Y, ms = 0) {
    const to = here(X, Y);
    if (pointer.hidden) {
      // Its first way starts under the note, on the screen where it is going.
      // On the other screens it simply is where it should be: out of view.
      const mine = to.x >= 0 && to.y >= 0 && to.x < innerWidth && to.y < innerHeight;
      put(mine ? home() : to, 0);
      pointer.hidden = false;
      // the browser has to see it stand there before it can travel from there
      pointer.getBoundingClientRect();
    }
    put(to, Math.max(0, Number(ms) || 0));
  },

  /** The mouse button went down where the pointer is, `times` times, `after` milliseconds from now. */
  press(times = 1, after = 0) {
    if (!at) return;
    const wait = Math.max(0, Number(after) || 0);
    pointer.removeAttribute('data-down');
    pointer.getBoundingClientRect();
    pointer.style.setProperty('--after', `${wait}ms`);
    pointer.setAttribute('data-down', '');
    const rings = Math.min(Math.max(Number(times) || 1, 1), 3);
    for (let n = 0; n < rings; n += 1) {
      const ring = document.createElement('span');
      ring.className = 'veil__ring';
      ring.style.left = `${at.x}px`;
      ring.style.top = `${at.y}px`;
      ring.style.animationDelay = `${wait + n * 140}ms`;
      ring.addEventListener('animationend', () => ring.remove(), { once: true });
      page.append(ring);
    }
  },

  /** Claude is typing, or has stopped typing. */
  typing(on) {
    pointer.toggleAttribute('data-typing', Boolean(on));
  },

  /** Claude is at step `n`, which does `what`; the task has run for `ms` milliseconds. */
  step(n, what, ms = 0) {
    began = performance.now() - Math.max(0, Number(ms) || 0);
    stepN.textContent = `Step ${Math.max(0, Math.floor(Number(n)) || 0)}`;
    // as text and nothing else, whatever it holds
    stepWhat.textContent = String(what ?? '');
    ran();
    if (!ticking) ticking = setInterval(ran, 1000);
    stepLine.hidden = false;
  },
};

window.veil = veil;

// Only when the page is opened in a browser to look at it: a made-up desktop
// behind the veil. The program never asks for it.
if (new URLSearchParams(location.search).has('demo')) {
  import('./veil-demo.js').then((demo) => demo.run(veil));
}
