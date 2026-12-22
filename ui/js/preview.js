// The window without the program behind it: made-up chats, a made-up run, a
// made-up vault, so the design can be judged in a browser. Nothing in here
// touches the pc, and what is typed into the login form goes nowhere: of a
// login only its name and its place are kept, and a vault password only for
// as long as this page is open, to tell a right one from a wrong one.
//
// Other PCs can be looked at through the address:
//   ?setup=missing         parts Claude needs are not installed
//   ?setup=signedout       everything is installed, Claude Code is not signed in
//   ?autostart=elsewhere   Windows starts a ClaudeDo from another folder at sign-in
//   ?autostart=dropped     "Start with Windows" was on and went off outside ClaudeDo
//   ?vault=locked          the vault has a password and is locked
//   ?vault=open            the vault has a password and is open
//                          (in both the made-up vault password is: correct horse)
//   ?vault=empty           no logins and no vault password
//   ?vault=unreadable      the vault file cannot be read
//   ?theme=2fa8ff          the window in another colour (rrggbb, or an old name: violet, blue, aqua, green, gold, rose)
//   ?light=80              how light the window is: 0 dark (the default) to 100 light
//   ?background=clear      another background
//   ?voice=none            there is no microphone
//   ?voice=silent          the microphone hears nothing
//   ?onepassword=none      the 1Password CLI is not on this PC (the default)
//   ?onepassword=off       the CLI is there, its link in 1Password is off
//   ?onepassword=ready     the CLI is there and 1Password answers
//   ?onepassword=linked    a made-up 1Password account is connected
//   ?long=16900            one more chat, with that many made-up lines: weeks of
//                          work in one chat, to judge how fast a very long chat opens
// Nothing of 1Password is asked here: no CLI, no winget, no link is opened.
// Without ?vault the vault has no password yet and holds logins the way
// ClaudeDo 0.3 left them, which is what the first start of 0.4 looks like.
// The microphone button opens no microphone here: it shows a made-up level
// and writes a made-up sentence.

const MIN = 60 * 1000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

const WORKING = 'Claude is working. Wait until it is done, or stop it with Esc.';

// What a made-up run "does" after a message is sent.
const SCRIPT = [
  ['snapshot', 'Read what is on the screen'],
  ['app', 'Switch to Notepad'],
  ['screenshot', 'Look at the screen'],
  ['type', 'The first line, then Enter'],
  ['wait', 'Up to 10 s'],
  ['screenshot', 'Look at the screen'],
  ['clipboard', 'Put text on the clipboard'],
];

// As short as the real thing: a list of what was done and what was not.
const REPORT = '**Done**\n- Seven made-up steps: this was a preview run\n\n'
  + '**Not done**\n- Nothing on this PC was touched';

// What a made-up Claude says to a question: a message that ends in a question
// mark gets words and no steps, the way the real one answers from the chat.
const ANSWER = 'This was a preview answer. A question gets words and no steps: the window stays where it is '
  + 'and nothing is drawn on your screen.\n\n'
  + 'In the real window Claude answers here from what was said and done in this chat. '
  + 'The window only goes away once Claude looks at the screen or does something on the PC.';

// A report the way Claude writes one: in markdown. It is here to judge how a
// title, bold, a list, code, a table and a quote look in this small window.
const WRITTEN = [
  '## /usr on srv-lab-07 is extended',
  '',
  'The volume group had room, so `/usr` went from 4 GB to 6 GB. **Nothing was deleted** and no service was restarted.',
  '',
  '### What I did',
  '1. Logged in on `srv-lab-07` through the console on lab-jump.',
  '2. Read the volume group and the file systems:',
  '   ```',
  '   vgs volgroup00',
  '   df -h /usr',
  '   ```',
  '3. Extended the volume and its file system in one go.',
  '',
  '| File system | Size | Free |',
  '| --- | ---: | ---: |',
  '| /usr | 6.0 GB | 3.3 GB |',
  '| /var | 8.0 GB | 5.1 GB |',
  '',
  '> The kernel update on this server still asks for a reboot. I left that to you.',
  '',
  '*Left over in volgroup00:* 11.4 GB.',
].join('\n');

function titleOf(text) {
  const line = text.trim().split('\n')[0].replace(/\s+/g, ' ');
  return line.length > 60 ? `${line.slice(0, 57)}...` : line;
}

function seed(now) {
  let serial = 0;
  // A step row is ['step', tool, text, end]: no end is a step that went well,
  // false one that was refused or failed, null one whose end is not known.
  const chat = (ago, title, rows) => {
    const start = now - ago;
    let n = 0;
    const items = rows.map(([kind, a, b, end], i) => {
      if (kind !== 'step') return { kind, at: start + i * 5000, text: a };
      const step = { kind, at: start + i * 5000, n: ++n, tool: a, text: b };
      if (end !== null) step.ok = end !== false;
      return step;
    });
    return { id: `demo-${++serial}`, title, createdAt: start, updatedAt: start + rows.length * 5000, items };
  };

  const servers = ['lab-01', 'lab-02', 'lab-03', 'lab-04', 'lab-05'];

  return [
    chat(12 * MIN, 'Extend /usr on srv-lab-07', [
      ['user', 'Log in on srv-lab-07 through the console on lab-jump, with the login "lab servers" from the vault. Check the free space in volgroup00 and extend /usr by 2 GB.'],
      ['step', 'screenshot', 'Look at the screen'],
      ['step', 'app', 'Switch to lab-jump - Remote Desktop Connection'],
      ['note', 'ClaudeDo took Remote Desktop out of full screen with Ctrl+Alt+Break: in full screen the Esc key cannot stop Claude. When the task ends by itself, ClaudeDo puts it back.'],
      ['step', 'screenshot', 'Look at the screen'],
      ['step', 'click', 'Click at 640, 412'],
      ['step', 'login', 'The password of "lab servers", not shown here'],
      ['step', 'type', 'vgs volgroup00, then Enter'],
      ['step', 'screenshot', 'Look at the screen'],
      ['step', 'type', 'lvextend -r -L +2G /dev/volgroup00/usr, then Enter'],
      ['step', 'screenshot', 'Look at the screen'],
      ['claude', WRITTEN],
    ]),
    chat(35 * MIN, 'Run uptime on every server in servers.txt', [
      ['user', 'Open the remote desktop session to lab-jump. servers.txt on its desktop has five server names. Log in on each one with the login "lab servers" from the vault, run uptime, and give me the list.'],
      ['step', 'snapshot', 'Read what is on the screen'],
      ['step', 'app', 'Switch to lab-jump - Remote Desktop Connection'],
      ['step', 'screenshot', 'Look at the screen'],
      ['step', 'click', 'Double click at 84, 212'],
      ['step', 'screenshot', 'Look at the screen'],
      ['step', 'logins', 'The names in the vault'],
      ...servers.flatMap((name) => [
        ['step', 'type', `ssh ops@${name}, then Enter`],
        ['step', 'login', 'The password of "lab servers", not shown here'],
        ['step', 'type', 'uptime, then Enter'],
        ['step', 'screenshot', 'Look at the screen'],
        ['step', 'type', 'exit, then Enter'],
      ]),
      ['claude', 'All five servers answered.\n\nlab-01: up 41 days\nlab-02: up 41 days\nlab-03: up 3 days\nlab-04: up 41 days\nlab-05: up 12 days\n\nlab-03 was restarted three days ago. The other four have been up since the last patch round.'],
    ]),
    chat(2 * HOUR, 'What does error 0x80070005 mean', [
      ['user', 'What does Windows Update error 0x80070005 mean?'],
      ['step', 'search', 'windows update error 0x80070005 meaning'],
      ['claude', 'Access denied: the update could not write a file or a registry key it needs.\n\nSources:\n- [Windows Update error reference](https://learn.microsoft.com/windows/deployment/update/windows-update-error-reference)'],
    ]),
    chat(3 * HOUR, 'Sort the downloads folder by file type', [
      ['user', 'Sort everything in my downloads folder into folders by file type. Do not delete anything.'],
      ['step', 'app', 'Start explorer', false],
      ['step', 'shortcut', 'win+e'],
      ['step', 'click', 'Click at element 12'],
      ['step', 'snapshot', 'Read what is on the screen'],
      ['step', 'click', 'Click at element 31', false],
      ['step', 'click', 'Click, right button at 640, 420'],
      ['step', 'snapshot', 'Read what is on the screen'],
      ['step', 'shortcut', 'ctrl+x'],
      ['step', 'shortcut', 'ctrl+shift+n'],
      ['step', 'type', 'Documents, then Enter'],
      ['step', 'shortcut', 'ctrl+v'],
      ['claude', 'Done. The 214 files are now in six folders: Documents, Images, Installers, Archives, Scripts and Other. Nothing was deleted.\n\nTwo steps did not go through. Starting File Explorer directly is switched off in your settings, so I opened it with Win+E. And one click missed its button, so I used the right-click menu instead.'],
    ]),
    chat(DAY + 2 * HOUR, 'Export the weekly report as PDF', [
      ['user', 'Open weekly-report.docx from my documents and export it as a PDF next to it.'],
      ['step', 'app', 'Switch to weekly-report.docx - Word'],
      ['step', 'shortcut', 'f12'],
      ['step', 'click', 'Click at element 44'],
      ['step', 'click', 'Click at element 7'],
      ['claude', 'weekly-report.pdf is saved next to the document. 6 pages.'],
    ]),
    chat(DAY + 7 * HOUR, 'Which window uses the most memory', [
      ['user', 'Which window uses the most memory right now?'],
      ['step', 'shortcut', 'ctrl+shift+esc'],
      ['step', 'click', 'Click at element 18'],
      ['step', 'screenshot', 'Look at the screen'],
      ['claude', 'The browser, with 3.1 GB over 41 tabs. After that the mail program with 0.9 GB. I left Task Manager open.'],
    ]),
    chat(3 * DAY + 4 * HOUR, 'Book room 2.14 for Thursday 10:00', [
      ['user', 'Book room 2.14 for Thursday 10:00 to 11:00 in the calendar, title "Planning".'],
      ['step', 'app', 'Switch to Calendar'],
      ['step', 'click', 'Double click at 512, 300'],
      ['step', 'type', 'Planning'],
      ['step', 'click', 'Click at element 9'],
      ['step', 'click', 'Click at element 3'],
      ['claude', 'Booked. Room 2.14 was free, the meeting is in your calendar for Thursday 10:00 to 11:00.'],
    ]),
    chat(6 * DAY + 1 * HOUR, 'Check which lab servers need a reboot', [
      ['user', 'Log in on lab-01 to lab-05 and tell me which ones are waiting for a reboot.'],
      ['step', 'snapshot', 'Read what is on the screen'],
      ['step', 'app', 'Switch to lab-jump - Remote Desktop Connection'],
      ['step', 'type', 'ssh ops@lab-01, then Enter'],
      ['step', 'login', 'The password of "lab servers", not shown here'],
      ['step', 'type', 'cat /var/run/reboot-required, then Enter'],
      ['step', 'screenshot', 'Look at the screen', null],
      ['note', 'Stopped after step 6.'],
    ]),
  ];
}

/**
 * A made-up chat of `lines` lines, shaped like weeks of work kept in one chat:
 * a task every few runs, four to sixteen steps a run, a short report after
 * each, now and then a long one or a stop.
 */
function longChat(now, lines) {
  const items = [];
  const start = now - 8 * DAY;
  let at = start;
  let task = 0;
  while (items.length < lines) {
    task += 1;
    if (task % 6 === 1) items.push({ kind: 'user', at: (at += 5000), text: `Made-up task ${task}: check the next five lab servers and tell me what you found.` });
    const steps = 4 + ((task * 7) % 13);
    for (let n = 1; n <= steps && items.length < lines; n += 1) {
      const [tool, text] = SCRIPT[(task + n) % SCRIPT.length];
      items.push({ kind: 'step', at: (at += 2000), n, tool, text, ok: !(task % 41 === 0 && n === 2) });
    }
    if (items.length >= lines) break;
    if (task % 20 === 0) {
      items.push({ kind: 'note', at: (at += 1000), text: `Stopped after step ${steps}.` });
    } else {
      const text = task % 9 === 0
        ? WRITTEN
        : `Made-up report ${task}. lab-0${1 + (task % 5)} is done: **/usr** has room again and \`df -h\` shows it.\n\n- nothing was deleted\n- no service was restarted`;
      items.push({ kind: 'claude', at: (at += 3000), text });
    }
  }
  return { id: 'demo-long', title: `A very long chat, ${items.length} made-up lines`, createdAt: start, updatedAt: at, items };
}

const later = (value, ms) => new Promise((resolve) => { setTimeout(() => resolve(value), ms); });

export function createPreview() {
  const chats = seed(Date.now());
  // one pinned task, as a user would have it
  const pins = [{ id: '1', name: 'Self assessments', text: 'Open the Claude app, open the chat "Self assessments" and follow what it says: open the dashboards from CtrlTab, log in, and take a screenshot of each.', createdAt: Date.now() }];
  // ?long=16900: one more chat, of that many made-up lines
  const long = Math.floor(Number(new URLSearchParams(window.location.search).get('long'))) || 0;
  if (long > 0) chats.push(longChat(Date.now(), Math.min(long, 200000)));
  const settings = {
    hotkey: 'Home',
    mic_key: 'End',
    model: 'claude-opus-5-6',
    effort: '',
    ahead: true,
    background: new URLSearchParams(window.location.search).get('background') || 'sky',
    theme: (new URLSearchParams(window.location.search).get('theme') || 'violet').replace(/^(?=[0-9a-f]{6}$)/, '#'),
    light: Number(new URLSearchParams(window.location.search).get('light')) || 0,
    font: 'dyslexic',
    tools: { powershell: false, files: false, system: false, web: true },
    watch: true,
    turbo: false,
    rules: '',
    voice: '',
    auto_send: false,
  };
  // The made-up microphone. `since`: when it was "opened", 0 while it is
  // closed. `take`: every start and every stop has a number, so one that was
  // stopped knows it.
  const voiceMode = new URLSearchParams(window.location.search).get('voice');
  const ear = { since: 0, writing: false, take: 0 };
  const SAID = 'Open Notepad and write down what I still have to do today.';
  const setup = new URLSearchParams(window.location.search).get('setup');
  // The made-up accounts: switching goes from one to the next.
  const ACCOUNTS = [
    { email: 'you@example.com', org: 'you@example.com\'s Organization', plan: 'max' },
    { email: 'you@work.example', org: 'Example Works BV', plan: 'team' },
  ];
  const engine = {
    link: setup !== 'missing',
    windowsMcp: setup !== 'missing',
    signedIn: setup !== 'missing' && setup !== 'signedout',
    who: 0,
  };
  // The made-up vault. Of a login it keeps the name and the place, never a
  // user name or a password.
  const vaultMode = new URLSearchParams(window.location.search).get('vault') || 'old';
  const startedAt = Date.now();
  const login = (id, name, onlyIn, titleHas, enter, used = null) => ({ id, name, onlyIn, titleHas, enter, broken: false, used });
  const vault = {
    password: vaultMode === 'locked' || vaultMode === 'open' ? 'correct horse' : null,
    open: vaultMode !== 'locked',
    unreadable: vaultMode === 'unreadable',
    logins: vaultMode === 'empty' || vaultMode === 'unreadable' ? [] : vaultMode === 'old'
      // what ClaudeDo 0.3 left: no Enter, and logins that may be typed anywhere
      ? [
        login('1', 'lab servers', 'mstsc.exe', '', false, { times: 14, last: startedAt - 22 * MIN, program: 'mstsc.exe' }),
        login('2', 'jump host', '', '', false, { times: 3, last: startedAt - DAY - 2 * HOUR, program: 'mstsc.exe' }),
        login('3', 'vcenter', '', '', false),
      ]
      : [
        login('1', 'lab servers', 'mstsc.exe', 'lab-jump', true, { times: 14, last: startedAt - 22 * MIN, program: 'mstsc.exe' }),
        login('2', 'jump host', 'mstsc.exe', '', false, { times: 3, last: startedAt - DAY - 2 * HOUR, program: 'mstsc.exe' }),
        login('3', 'vcenter', 'chrome.exe', '', true, { times: 1, last: startedAt - 4 * DAY, program: 'chrome.exe' }),
        login('4', 'topnotes', '', '', true),
        { ...login('5', 'old backup host', '', '', false), broken: vaultMode === 'open' },
      ],
  };
  // The made-up 1Password: accounts, and logins by number, title and vault. No user name, no password.
  const onepassMode = new URLSearchParams(window.location.search).get('onepassword') || 'none';
  const onepass = {
    cli: onepassMode !== 'none',
    answers: onepassMode === 'ready' || onepassMode === 'linked',
    accounts: [{ id: 'WORKACCOUNT1', email: 'you@work.example', url: 'example.1password.eu' }],
    items: [
      ['a1', 'vCenter', 'Infra'], ['a2', 'vCenter', 'Lab'], ['a3', 'TopNotes', 'Service desk'], ['a4', 'lab-jump RDP', 'Infra'],
      ['a5', 'Log search', 'Monitoring'], ['a6', 'Antivirus console', 'Security'], ['a7', 'Firewall fw-01', 'Network'],
      ['a8', 'Backup server', 'Backup'], ['a9', 'Inventory', 'Network'], ['a10', 'Dashboards', 'Monitoring'],
      // since 0.4.8 a password on its own and a server count as logins too
      ['a11', 'Hosting portal', 'xyhosting', true], ['a12', 'srv4242', 'xyhosting'],
    ].map(([id, title, vaultName, passwordOnly = false]) => ({ id, title, vault: vaultName, passwordOnly })),
    link: onepassMode === 'linked'
      ? { account: 'WORKACCOUNT1', email: 'you@work.example', enter: true, rules: { a4: { off: false, onlyIn: 'mstsc.exe', titleHas: 'lab-jump', enter: false } } }
      : null,
  };
  /** The link as the window gets to see it. */
  function tieHead() {
    const link = onepass.link;
    if (!link) return undefined;
    if (vault.password !== null && !vault.open) return { open: false, broken: false, email: '', enter: false, own: 0, off: 0 };
    const rules = Object.values(link.rules);
    return { open: true, broken: false, email: link.email, enter: link.enter, own: rules.length, off: rules.filter((rule) => rule.off).length };
  }
  /** The names Claude would get, the way the program makes them. */
  function onepassRows() {
    const link = onepass.link;
    const times = {};
    for (const item of onepass.items) times[item.title.toLowerCase()] = (times[item.title.toLowerCase()] || 0) + 1;
    return onepass.items.map((item) => {
      const rule = link.rules[item.id];
      const name = times[item.title.toLowerCase()] > 1 ? `${item.title} (${item.vault})` : item.title;
      return {
        id: item.id,
        name: vault.logins.some((own) => own.name.toLowerCase() === name.toLowerCase()) ? `${name} (1Password)` : name,
        vault: item.vault,
        onlyIn: rule?.onlyIn || '',
        titleHas: rule?.titleHas || '',
        enter: rule ? rule.enter : link.enter,
        off: Boolean(rule?.off),
        own: Boolean(rule),
        passwordOnly: item.passwordOnly,
      };
    }).sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
  }
  /** What 1Password answers, after it has had the user approve with Windows Hello. */
  function onepassAnswers() {
    if (!onepass.cli) throw new Error('The 1Password CLI is not on this PC. Install it in step 1.');
    if (!onepass.answers) {
      // the user turns the link on, and the next time 1Password answers
      onepass.answers = true;
      throw new Error('1Password did not let ClaudeDo in. Open 1Password, turn on Settings > Developer > Integrate with 1Password CLI, and try again.');
    }
  }
  const vaultState = () => (vault.unreadable
    ? { hasPassword: false, open: false, logins: [], problem: 'The vault file cannot be read, so ClaudeDo leaves it as it is.' }
    : { hasPassword: vault.password !== null, open: vault.password === null || vault.open, logins: vault.logins, onePassword: tieHead() });
  const LOCKED = 'The vault is locked. Unlock it with the vault password first.';
  /** What the program checks before the vault is changed. */
  function vaultIsYours(open = true) {
    if (run.state === 'running') throw new Error(WORKING);
    if (vault.unreadable) throw new Error('The vault file cannot be read, so ClaudeDo leaves it as it is.');
    if (open && vault.password !== null && !vault.open) throw new Error(LOCKED);
  }
  function fitPassword(password) {
    if ([...password].length < 8) throw new Error('Make the vault password at least 8 characters.');
  }
  /** A program as the vault keeps it: a file name in small letters. */
  function program(text) {
    const name = text.trim().toLowerCase();
    if (!name) return '';
    const full = name.endsWith('.exe') ? name : `${name}.exe`;
    if (!/^[a-z0-9._ -]+$/.test(full)) throw new Error('Write the program as its file name, like mstsc.exe.');
    return full;
  }
  // ?autostart=elsewhere: Windows starts a ClaudeDo from another folder
  let autostart = new URLSearchParams(window.location.search).get('autostart') === 'elsewhere'
    ? { on: false, elsewhere: '"C:\\Users\\you\\Downloads\\claudedo\\claudedo.exe" --hidden' }
    : { on: false, elsewhere: null };
  // acting: the made-up Claude has taken its first step. In the app that is
  // the moment the window goes away and the screen is marked.
  const run = { state: 'idle', step: 0, chatId: null, acting: false };
  const handlers = [];
  let serial = 0;
  let timer = 0;
  let settling = 0;
  let heard = null;   // set while the Esc test listens

  // Reports arrive a moment later, like they do from the real program.
  const emit = (event) => {
    const copy = structuredClone(event);
    setTimeout(() => handlers.forEach((handler) => handler(copy)), 0);
  };
  const emitState = () => emit({ type: 'state', ...run });

  function find(id) {
    const chat = chats.find((one) => one.id === id);
    if (!chat) throw new Error('This chat no longer exists.');
    return chat;
  }

  /** Add a line to a chat. Gives back where it landed. */
  function push(chat, item) {
    const full = { at: Date.now(), ...item };
    chat.items.push(full);
    chat.updatedAt = full.at;
    emit({ type: 'item', chatId: chat.id, index: chat.items.length - 1, item: full });
    return chat.items.length - 1;
  }

  function rest() {
    clearTimeout(timer);
    clearTimeout(settling);
    Object.assign(run, { step: 0, chatId: null, acting: false });
  }

  function done(chat, text) {
    const acted = run.acting;
    push(chat, { kind: 'claude', text });
    rest();
    run.state = 'idle';
    emitState();
    // the program says the window is back, as it does after Claude acted
    if (acted) emit({ type: 'shown' });
    emit({ type: 'chats' });
  }

  function play(chat, asked) {
    Object.assign(run, { state: 'running', step: 0, chatId: chat.id, acting: false });
    emitState();
    // a question: Claude thinks, answers, and takes no step at all
    if (/\?\s*$/.test(asked)) {
      timer = setTimeout(() => done(chat, ANSWER), 2600);
      return;
    }
    const next = () => {
      if (run.step < SCRIPT.length) {
        const [tool, text] = SCRIPT[run.step];
        run.step += 1;
        // the first step: from here on Claude is at work on the screen, and
        // the program says the window is away (here it stays, to look at)
        if (!run.acting) emit({ type: 'hidden' });
        run.acting = true;
        // a step is let through first; how it ended is reported after it
        const index = push(chat, { kind: 'step', n: run.step, tool, text });
        emitState();
        settling = setTimeout(() => {
          chat.items[index].ok = true;
          emit({ type: 'step', chatId: chat.id, index, ok: true });
        }, 500);
        timer = setTimeout(next, 900);
        return;
      }
      done(chat, REPORT);
    };
    // it thinks for a moment before its first step, with the window still up
    timer = setTimeout(next, 1800);
  }

  /** The emergency stop. In the app this is the program hearing the Esc key, anywhere on the pc. */
  function stop() {
    if (run.state !== 'running') return;
    const chat = find(run.chatId);
    const step = run.step;
    const acted = run.acting;
    rest();
    run.state = 'locked';
    push(chat, { kind: 'note', text: step ? `Stopped after step ${step}.` : 'Stopped before the first step.' });
    emitState();
    if (acted) emit({ type: 'shown' });
    emit({ type: 'chats' });
  }

  // Here the page stands in for the program's own ear for the microphone
  // key, when that is one key on its own: the real program hears it everywhere.
  document.addEventListener('keydown', (event) => {
    const key = settings.mic_key;
    if (!key || key.includes('+') || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    if (event.key !== key && event.code !== key) return;
    if (event.target.closest?.('.keys')) return;
    event.preventDefault();
    if (run.state === 'idle') emit({ type: 'mic' });
  });

  // Here the page stands in for the program's own ear for Esc.
  document.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape' || !(heard || run.state === 'running')) return;
    event.preventDefault();
    if (heard) heard();
    else stop();
  });

  const commands = {
    list_pins: () => pins.map((pin) => ({ ...pin })),

    save_pin({ id, name, text }) {
      const tidy = String(name ?? '').split(/\s+/).filter(Boolean).join(' ');
      const word = tidy.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-+|-+$/g, '');
      if (!word) throw new Error('Give the task a name, with at least one letter or digit.');
      if (!String(text ?? '').trim()) throw new Error('Write what Claude should do.');
      const same = (one) => one.name.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-+|-+$/g, '') === word;
      if (pins.some((one) => one.id !== id && same(one))) throw new Error(`There already is a task called /${word}. Pick another name.`);
      if (id) Object.assign(pins.find((one) => one.id === id) ?? {}, { name: tidy, text: text.trim() });
      else pins.push({ id: String(Date.now()), name: tidy, text: text.trim(), createdAt: Date.now() });
      emit({ type: 'pins' });
      return pins.map((pin) => ({ ...pin }));
    },

    delete_pin({ id }) {
      const at = pins.findIndex((one) => one.id === id);
      if (at < 0) throw new Error('That task is no longer pinned.');
      pins.splice(at, 1);
      emit({ type: 'pins' });
      return pins.map((pin) => ({ ...pin }));
    },

    list_chats: () => chats
      .map(({ id, title, createdAt, updatedAt }) => ({ id, title, createdAt, updatedAt }))
      .sort((a, b) => b.updatedAt - a.updatedAt),

    load_chat: ({ id }) => find(id),

    send_message({ chatId, text }) {
      if (run.state === 'locked') throw new Error('Claude is stopped. Unlock first.');
      if (run.state === 'running') throw new Error('Claude is still working.');
      // the microphone is never open while Claude works
      commands.voice_cancel();
      let chat;
      if (chatId) {
        chat = find(chatId);
      } else {
        serial += 1;
        chat = { id: `new-${serial}`, title: titleOf(text), createdAt: Date.now(), updatedAt: Date.now(), items: [] };
        chats.push(chat);
      }
      push(chat, { kind: 'user', text });
      emit({ type: 'chats' });
      const missing = commands.engine_status({ account: false }).missing;
      if (missing.length) {
        // like the program: the message is kept, and the chat says why nothing happens
        push(chat, { kind: 'note', text: `Claude cannot start yet. ${missing.join(' ')} The settings show what to do.` });
      } else {
        play(chat, text);
      }
      return { chatId: chat.id, title: chat.title };
    },

    // the real program may start Claude's side here; the preview has none
    warm: () => null,

    // Talking instead of typing. The real program opens the microphone and
    // writes down what it hears; here a level and a sentence are made up.
    voice_start() {
      if (run.state !== 'idle') throw new Error('ClaudeDo listens only while it waits for a task.');
      if (ear.since) throw new Error('ClaudeDo is listening already.');
      if (ear.writing) throw new Error('ClaudeDo is still writing down what you said.');
      if (voiceMode === 'none') throw new Error('No microphone was found.');
      ear.take += 1;
      const mine = ear.take;
      // opening a microphone takes a moment
      ear.since = Date.now() + 250;
      return new Promise((resolve) => { setTimeout(() => resolve(ear.take === mine), 250); });
    },

    voice_level() {
      if (!ear.since) return null;
      const seconds = Math.max(0, (Date.now() - ear.since) / 1000);
      // a voice: words that rise and fall, and now and then a breath
      const breath = Math.sin(seconds * 0.9) > 0.85 ? 0.55 : 0;
      const level = Math.max(0, Math.min(1, 0.5 + 0.28 * Math.sin(seconds * 5.1) + 0.18 * Math.sin(seconds * 13.7) - breath));
      // what is written down while you talk: a word every 0.4 s as a grey
      // draft, and every six words a part written down for good
      const words = voiceMode === 'silent' ? [] : SAID.split(' ');
      const heard = Math.min(words.length, Math.floor(seconds / 0.4));
      const done = Math.floor(heard / 6) * 6;
      return {
        level: voiceMode === 'silent' ? 0 : level,
        seconds,
        full: seconds >= 120,
        text: words.slice(0, done).join(' '),
        draft: words.slice(done, heard).join(' ').toLowerCase().replace(/[.,]$/, ''),
      };
    },

    voice_stop() {
      if (!ear.since) throw new Error('ClaudeDo was not listening.');
      ear.since = 0;
      ear.writing = true;
      ear.take += 1;
      const mine = ear.take;
      // since 0.4.9 only what was said after the last pause is left: a second or two
      return new Promise((resolve, reject) => {
        setTimeout(() => {
          if (ear.take !== mine) {
            resolve(null);
            return;
          }
          ear.writing = false;
          if (voiceMode === 'silent') {
            reject(new Error('Nothing was heard. Check that the microphone is not muted, and that Windows lets desktop apps use it (Settings, Privacy & security, Microphone).'));
          } else {
            resolve(SAID);
          }
        }, 900);
      });
    },

    voice_cancel() {
      ear.take += 1;
      ear.since = 0;
      ear.writing = false;
    },

    delete_chat({ id }) {
      if (run.chatId === id) throw new Error('Claude is working in this chat.');
      chats.splice(chats.indexOf(find(id)), 1);
      emit({ type: 'chats' });
    },

    get_settings: () => settings,

    get_autostart: () => autostart,

    set_autostart({ on }) {
      if (run.state === 'running') throw new Error('Settings are locked while Claude is working.');
      // the real switch writes one line to Windows' start-up list; this one only remembers
      autostart = { on, elsewhere: null };
      return later(autostart, 150);
    },

    save_settings({ settings: next }) {
      if (run.state === 'running') throw new Error('Settings are locked while Claude is working.');
      if (next.mic_key && next.mic_key.toLowerCase() === next.hotkey.toLowerCase()) throw new Error('The microphone key and the hotkey cannot be the same keys.');
      Object.assign(settings, {
        hotkey: next.hotkey,
        mic_key: typeof next.mic_key === 'string' ? next.mic_key.trim() : settings.mic_key,
        model: next.model,
        effort: ['low', 'medium', 'high'].includes(next.effort) ? next.effort : '',
        ahead: next.ahead !== false,
        background: next.background,
        // a colour as the program takes it, or violet
        theme: /^(#[0-9a-f]{6}|violet|blue|aqua|green|gold|rose)$/.test(next.theme) ? next.theme : 'violet',
        light: Number.isInteger(next.light) && next.light >= 0 && next.light <= 100 ? next.light : 0,
        font: ['dyslexic', 'inter', 'system'].includes(next.font) ? next.font : 'dyslexic',
        tools: { ...settings.tools, ...next.tools },
        watch: next.watch !== false,
        turbo: next.turbo === true,
        // as the program keeps them: line ends of one kind, nothing around the text, 4000 characters at most
        rules: String(next.rules ?? '').replace(/\r\n?/g, '\n').trim().slice(0, 4000),
        // a short code, "auto", or nothing: the language Windows is shown in
        voice: /^([a-z]{2,3}|auto)$/.test(next.voice) ? next.voice : '',
        auto_send: next.auto_send === true,
      });
      return settings;
    },

    engine_status({ account }) {
      const missing = [];
      if (!engine.link) missing.push('The Claude Agent SDK is not installed in ClaudeDo\'s engine folder.');
      if (!engine.windowsMcp) missing.push('Windows-MCP, the part that sees the screen and uses the mouse, is not installed.');
      const status = {
        node: true,
        link: engine.link,
        claude: true,
        windowsMcp: engine.windowsMcp,
        keys: true,
        folder: 'C:\\Users\\you\\AppData\\Local\\ClaudeDo\\engine',
        folderFound: true,
        signedIn: account ? engine.signedIn : null,
        method: account && engine.signedIn ? 'claude.ai' : null,
        ...(account && engine.signedIn ? ACCOUNTS[engine.who] : { email: null, org: null, plan: null }),
        ready: missing.length === 0,
        missing,
      };
      // asking Claude Code about its sign-in takes a moment
      return account ? later(status, 700) : status;
    },

    sign_in({ again } = {}) {
      if (run.state === 'running') throw new Error(WORKING);
      // the real sign-in happens in a console window and a browser; this one
      // just succeeds, and to switch it signs out first and in as the other account
      if (again) engine.signedIn = false;
      setTimeout(() => {
        if (again) engine.who = (engine.who + 1) % ACCOUNTS.length;
        engine.signedIn = true;
        emit({ type: 'engine' });
      }, 2500);
    },

    // Every answer about the vault is the vault as it stands after it: names
    // and places, never what is behind them.
    vault_state: () => vaultState(),

    vault_set_password({ password }) {
      vaultIsYours();
      if (vault.password !== null) throw new Error('The vault has a password already. Change it instead.');
      fitPassword(password);
      vault.password = password;
      vault.open = true;
      // working out the key of a password takes the program a moment
      return later(vaultState(), 350);
    },

    vault_unlock({ password }) {
      vaultIsYours(false);
      if (vault.password === null) throw new Error('The vault has no password.');
      if (password !== vault.password) {
        // a wrong one costs a second, like in the program
        return new Promise((resolve, reject) => { setTimeout(() => reject(new Error('That is not the vault password.')), 1300); });
      }
      vault.open = true;
      return later(vaultState(), 350);
    },

    // locking only ever closes: it also goes while Claude works
    vault_lock() {
      vault.open = false;
      return vaultState();
    },

    vault_change_password({ current, next }) {
      vaultIsYours(false);
      if (vault.password === null) throw new Error('The vault has no password yet.');
      fitPassword(next);
      if (current !== vault.password) {
        return new Promise((resolve, reject) => { setTimeout(() => reject(new Error('That is not the current vault password.')), 1300); });
      }
      vault.password = next;
      vault.open = true;
      return later(vaultState(), 500);
    },

    vault_empty() {
      if (run.state === 'running') throw new Error(WORKING);
      Object.assign(vault, { password: null, open: true, unreadable: false });
      vault.logins.length = 0;
      onepass.link = null;
      return vaultState();
    },

    // 1Password: nothing is started here, every answer is made up
    onepass_status: () => ({ cli: onepass.cli }),

    onepass_install() {
      vaultIsYours(false);
      // winget works in a window of its own for a while
      onepass.cli = true;
      return later(true, 2500);
    },

    onepass_open_settings: () => null,

    onepass_accounts() {
      vaultIsYours();
      onepassAnswers();
      // the Windows Hello prompt takes the user a moment
      return later(onepass.accounts, 1500);
    },

    onepass_connect({ account, enter }) {
      vaultIsYours();
      onepassAnswers();
      const chosen = onepass.accounts.find((one) => one.id === account);
      if (!chosen) throw new Error('1Password does not have that account on this PC any more.');
      onepass.link = { account, email: chosen.email, enter, rules: onepass.link?.account === account ? onepass.link.rules : {} };
      return later({ logins: onepass.items.length, vaults: new Set(onepass.items.map((item) => item.vault)).size }, 900);
    },

    onepass_logins() {
      vaultIsYours();
      if (!onepass.link) throw new Error('1Password is not connected.');
      return later(onepassRows(), 600);
    },

    onepass_rule({ id, rule }) {
      vaultIsYours();
      if (!onepass.link) throw new Error('1Password is not connected.');
      if (rule) onepass.link.rules[id] = { ...rule, onlyIn: program(rule.onlyIn), titleHas: rule.titleHas.trim().replace(/\s+/g, ' ') };
      else delete onepass.link.rules[id];
      return vaultState();
    },

    onepass_defaults({ enter }) {
      vaultIsYours();
      if (!onepass.link) throw new Error('1Password is not connected.');
      Object.assign(onepass.link, { enter });
      return vaultState();
    },

    onepass_disconnect() {
      vaultIsYours();
      onepass.link = null;
      return vaultState();
    },

    save_login({ name, user, secret, onlyIn, titleHas, enter }) {
      vaultIsYours();
      const tidy = name.trim().replace(/\s+/g, ' ');
      if (!tidy) throw new Error('Give the login a name.');
      if (!user) throw new Error('The user name is empty, too long, or holds something that is not a character.');
      if (!secret) throw new Error('The password is empty, too long, or holds something that is not a character.');
      const where = program(onlyIn);
      if (vault.logins.some((one) => one.name.toLowerCase() === tidy.toLowerCase())) {
        throw new Error(`There already is a login named "${tidy}". Delete that one first.`);
      }
      // only the name and the place are kept: this page has no vault
      vault.logins.push(login(String(Date.now()), tidy, where, titleHas.trim().replace(/\s+/g, ' '), enter));
      return vaultState();
    },

    update_login({ id, onlyIn, titleHas, enter }) {
      vaultIsYours();
      const one = vault.logins.find((each) => each.id === id);
      if (!one) throw new Error('That login is no longer in the vault.');
      const where = program(onlyIn);
      // a new password is taken and forgotten: this page keeps none
      Object.assign(one, { onlyIn: where, titleHas: titleHas.trim().replace(/\s+/g, ' '), enter });
      return vaultState();
    },

    delete_login({ id }) {
      vaultIsYours();
      const at = vault.logins.findIndex((one) => one.id === id);
      if (at < 0) throw new Error('That login is no longer in the vault.');
      vault.logins.splice(at, 1);
      return vaultState();
    },

    test_stop() {
      if (run.state === 'running') throw new Error('Claude is working. Test the Esc key when it is done.');
      if (heard) throw new Error('The Esc key is being tested. Try again in a moment.');
      return new Promise((resolve) => {
        const end = (answer) => {
          clearTimeout(clock);
          heard = null;
          resolve(answer);
        };
        const clock = setTimeout(() => end(false), 10000);
        heard = () => end(true);
      });
    },

    get_state: () => run,

    unlock() {
      if (run.state !== 'locked') return;
      run.state = 'idle';
      emitState();
    },

    hide_window() {},
    quit_app() {},

    app_info: () => ({
      version: '0.5.2',
      dataDir: 'C:\\Users\\you\\AppData\\Roaming\\com.claudedo.app',
      hotkeyTaken: false,
      micKeyTaken: false,
      // ?autostart=dropped: "Start with Windows" was on and went off outside ClaudeDo
      autostartDropped: new URLSearchParams(window.location.search).get('autostart') === 'dropped',
      // ?settings=restored or ?settings=unchecked shows what the home view says then
      settingsOutside: new URLSearchParams(window.location.search).get('settings') || 'no',
    }),
  };

  return {
    // The command runs at once; its answer comes back a little later than the
    // reports it caused, which is the awkward order the window has to cope with.
    call: (name, args = {}) => new Promise((resolve, reject) => {
      let answer;
      try {
        answer = Promise.resolve(commands[name](args));
      } catch (err) {
        answer = Promise.reject(err);
      }
      answer.then(
        (value) => setTimeout(() => resolve(structuredClone(value)), 30),
        (err) => setTimeout(() => reject(err?.message || String(err)), 30),
      );
    }),
    on: (handler) => { handlers.push(handler); },
  };
}
