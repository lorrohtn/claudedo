// For looking at the veil in a browser: a made-up desktop behind it and, when
// asked for, a made-up task that moves the pointer. ClaudeDo itself never
// loads this file: veil.js only asks for it when the address says ?demo.
//
//   veil.html?demo=dark         a dark desktop
//   veil.html?demo=light        a light one
//   veil.html?demo=light&tour   the same, with the pointer at work

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function desk(kind) {
  const sheet = document.createElement('link');
  sheet.rel = 'stylesheet';
  sheet.href = 'css/veil-demo.css';
  document.head.append(sheet);

  const el = document.createElement('div');
  el.className = `desk desk--${kind}`;
  const win = document.createElement('div');
  win.className = 'desk__window';
  const bar = document.createElement('div');
  bar.className = 'desk__bar';
  bar.textContent = 'File   Edit   View';
  const text = document.createElement('div');
  text.className = 'desk__text';
  for (let n = 0; n < 9; n += 1) {
    text.append(document.createElement('span'));
  }
  win.append(bar, text);
  el.append(win);
  document.body.prepend(el);
}

/** The pointer goes about a task, over and over. Places are counted on the page, as in a browser the page is the desktop. */
async function tour(veil) {
  const scale = devicePixelRatio;
  const go = async (x, y, ms) => {
    veil.point(x * scale, y * scale, ms);
    await wait(ms + 60);
  };
  const since = performance.now();
  let n = 0;
  // the note says each step as the program would: its number, how long the task has run, what it does
  const step = (what) => {
    n += 1;
    veil.step(n, what, performance.now() - since);
  };
  for (;;) {
    step('Look at the screen');
    await wait(900);
    step(`Click at ${Math.round(innerWidth * 0.2)}, ${Math.round(innerHeight * 0.26)}`);
    await go(innerWidth * 0.2, innerHeight * 0.26, 420);
    veil.press(1);
    await wait(900);
    step(`Double click at ${Math.round(innerWidth * 0.62)}, ${Math.round(innerHeight * 0.55)}`);
    await go(innerWidth * 0.62, innerHeight * 0.55, 380);
    veil.press(2);
    await wait(500);
    step('Type Get-Service -Name Spooler | Format-List -Property Name, Status, StartType, then Enter');
    veil.typing(true);
    await wait(2200);
    veil.typing(false);
    step('Wait up to 10 s');
    await wait(1600);
    step(`Click at ${Math.round(innerWidth * 0.84)}, ${Math.round(innerHeight * 0.8)}`);
    await go(innerWidth * 0.84, innerHeight * 0.8, 300);
    veil.press(1);
    await wait(1400);
  }
}

export function run(veil) {
  const asked = new URLSearchParams(location.search);
  desk(asked.get('demo') === 'light' ? 'light' : 'dark');
  veil.begin();
  if (asked.has('tour')) {
    tour(veil);
  } else if (asked.has('step')) {
    // veil.html?demo=dark&step: the note with a step in it, standing still. A long one with &step=long
    veil.step(7, asked.get('step') === 'long' ? 'Type Get-Service -Name Spooler | Format-List -Property Name, Status, StartType, then Enter' : 'Click at 512, 300', 84000);
  }
}
