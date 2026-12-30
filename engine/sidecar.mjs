// ClaudeDo's link to Claude. ClaudeDo starts one of these per task and ends
// it when the task is over or the user presses Esc. It may start it a little
// ahead of the task, while the user is still typing: then Claude Code and the
// engine are up by the time the task comes, and nothing else has happened.
//
// What it does: it hands the task to Claude through the Claude Agent SDK
// (the user's own Claude sign-in, by way of Claude Code), gives Claude the
// Windows-MCP engine as its eyes and its mouse, passes requests for the
// keyboard, the vault and a wait on to ClaudeDo, and puts every single thing
// Claude wants to do in front of ClaudeDo before it happens. With the user's
// switch on it also lets Claude Code load its web search, and nothing else of
// Claude Code's own.
//
// What it does not do: decide anything. It keeps no files, knows no password
// and opens no connection of its own. It talks to ClaudeDo over its standard
// input and output, one line of JSON per message. ClaudeDo sends two lines:
// "prepare" (which model, which rules, which tools) and "run" (the task).
// Until the second one has come Claude has been told nothing, and whatever
// would ask for a tool, the vault or the keyboard is refused right here.

import { createInterface } from 'node:readline';

// What a task never gets from the environment of this PC (see below, where the
// environment is made).
const LEFT_OUT = [
  'ANTHROPIC_API_KEY', 'ANTHROPIC_AUTH_TOKEN', 'CLAUDE_CODE_OAUTH_TOKEN',
  'ANTHROPIC_BASE_URL', 'ANTHROPIC_BEDROCK_BASE_URL', 'ANTHROPIC_VERTEX_BASE_URL', 'ANTHROPIC_FOUNDRY_BASE_URL',
  'ANTHROPIC_CUSTOM_HEADERS', 'CLAUDE_CODE_USE_BEDROCK', 'CLAUDE_CODE_USE_VERTEX', 'CLAUDE_CODE_USE_FOUNDRY',
];

/** When this helper started, for the log line that says how long a task waited for it. */
const born = Date.now();

const send = (message) => {
  process.stdout.write(`${JSON.stringify(message)}\n`);
};

/** Leave once the last line has reached ClaudeDo. */
const leave = (code) => {
  process.stdout.write('', () => process.exit(code));
};

/** A line for ClaudeDo's log: what the program did, never what was said. */
const note = (text) => {
  const line = String(text).trim();
  if (line) {
    send({ type: 'log', text: line.slice(0, 300) });
  }
};

let heard = 0;
/**
 * What Claude Code writes to its error output goes to the log too, 200
 * pieces at most. It has a count of its own, so a Claude Code that writes a
 * lot never crowds out this helper's own few lines, such as how a task ended.
 */
const fromClaudeCode = (text) => {
  if (heard < 200) {
    heard += 1;
    note(text);
  }
};

// ---------------------------------------------------------------- the line from ClaudeDo

const waiting = new Map();
let asked = 0;
let prepare;
/** What a task will run with. Claude Code and the engine are started on this. */
const prepared = new Promise((resolve) => {
  prepare = resolve;
});
let hand;
/** The task itself. */
const task = new Promise((resolve) => {
  hand = resolve;
});
/** The task has come. Before that nothing is put to ClaudeDo and nothing runs. */
let given = false;

const line = createInterface({ input: process.stdin, crlfDelay: Infinity });
line.on('line', (text) => {
  let message;
  try {
    message = JSON.parse(text);
  } catch {
    return;
  }
  if (message?.type === 'prepare') {
    prepare(message);
  } else if (message?.type === 'run') {
    given = true;
    hand(message);
  } else if (message?.type === 'answer') {
    const resolve = waiting.get(message.id);
    if (resolve) {
      waiting.delete(message.id);
      resolve(message);
    }
  }
});
// ClaudeDo is gone or has hung up: nothing goes on without it
line.on('close', () => process.exit(0));

/** What anything that asks before there is a task gets for an answer: no. */
const NO_TASK = { allow: false, ok: false, message: 'ClaudeDo has not given a task yet.' };

/** Put a question to ClaudeDo and wait for its answer. */
const ask = (question) =>
  new Promise((resolve) => {
    if (!given) {
      resolve(NO_TASK);
      return;
    }
    asked += 1;
    waiting.set(asked, resolve);
    send({ ...question, id: asked });
  });

// ---------------------------------------------------------------- one task

const words = (error) => String(error?.message ?? error ?? '').slice(0, 300);

/** How long Windows-MCP gets to come up before the task is given up, in milliseconds. */
const ENGINE_WAIT = 120_000;

/** The engine's name in the log: Windows-MCP on Windows, ClaudeDo's own mac-mcp on a Mac. */
const ENGINE_NAME = process.platform === 'win32' ? 'windows-mcp' : 'mac-mcp';

/** The system whose text recognition reads the screen, as Claude is told of it. */
const SYSTEM = process.platform === 'darwin' ? 'macOS' : 'Windows';

/** What press_keys says it takes. A Mac holds cmd like any other key, and cmd on its own is Spotlight. */
const PRESS_KEYS =
  process.platform === 'darwin'
    ? 'Have ClaudeDo press one key, or one key while others are held down. Keys: enter, tab, esc, space, backspace, delete, home, end, pageup, pagedown, up, down, left, right, f1 to f16, plus, minus, or a single character. Put cmd, ctrl, alt (option) and shift in front, joined by +: cmd+c, cmd+tab, cmd+shift+4, alt+left, shift+tab. cmd on its own opens Spotlight.'
    : 'Have ClaudeDo press one key, or one key while others are held down. Keys: enter, tab, esc, space, backspace, delete, insert, home, end, pageup, pagedown, up, down, left, right, f1 to f16, plus, minus, or a single character. Put ctrl, alt and shift in front, joined by +: ctrl+c, alt+f4, shift+tab, ctrl+shift+esc. win on its own opens the Start menu; the Windows key cannot be held together with another key.';

/**
 * The tools of Claude Code itself that ClaudeDo may ask for: the web search
 * and no other. The search is run on Anthropic's side and touches nothing on
 * this PC. Whatever else a job names is left out right here: no shell, no
 * files, no fetching of pages.
 */
const BUILT_IN = ['WebSearch'];

async function run(job) {
  let sdk;
  let z;
  try {
    sdk = await import('@anthropic-ai/claude-agent-sdk');
    ({ z } = await import('zod'));
  } catch (error) {
    send({ type: 'error', code: 'sdk_missing', message: words(error) });
    return;
  }
  const { query, tool, createSdkMcpServer } = sdk;

  // ClaudeDo's own tools: the vault, the keyboard, the wait and reading the
  // text on the screen. All six only pass a request on. The logins are in ClaudeDo, and so are the pressing of
  // keys and the waiting; what comes back here is a sentence, never a login.
  const said = (reply) => ({ content: [{ type: 'text', text: String(reply?.message ?? '') }], isError: reply?.ok !== true });
  const own = createSdkMcpServer({
    name: 'claudedo',
    version: String(job.version ?? '0'),
    alwaysLoad: true,
    tools: [
      tool(
        'list_logins',
        "List the names of the logins in ClaudeDo's vault, and of the user's 1Password logins when 1Password is connected. Names only: a user name or a password never comes back. With search: the logins that match its words best, in their name, user name, 1Password vault, web address or tags, the best first; a user name itself is never shown, only that it matched.",
        {
          search: z.string().max(60).optional().describe('One or more words, such as the name of a server, a site, a web address, a domain or user name, a program or a 1Password vault'),
        },
        async (args) => said(await ask({ type: 'vault', action: 'list', search: typeof args?.search === 'string' ? args.search : '' })),
        { annotations: { readOnlyHint: true, openWorldHint: false } },
      ),
      tool(
        'type_login',
        'Have ClaudeDo type the user name or the password of one login from its vault into the field that has the keyboard right now. You are not shown what is typed. Put the keyboard in the right field first.',
        {
          login: z.string().describe('The name of the login, as list_logins gives it'),
          field: z.enum(['user', 'password']).describe('Which part of the login to type'),
          press_enter: z.boolean().optional().describe('Press Enter after typing'),
        },
        async (args) => said(await ask({ type: 'vault', action: 'type', login: args.login, field: args.field, press_enter: args.press_enter === true })),
        { annotations: { readOnlyHint: false, destructiveHint: false, openWorldHint: false } },
      ),
      tool(
        'type_text',
        'Have ClaudeDo type text into whatever has the keyboard right now, one key at a time, the way a person types. The text is never pasted, so it also arrives in a Remote Desktop window and in a terminal. Click the field first. A line break in the text is the Enter key and a tab is the Tab key. For a login from the vault use type_login, never this tool.',
        {
          text: z.string().describe('The text to type, 2000 characters at most'),
          press_enter: z.boolean().optional().describe('Press Enter after the text'),
        },
        async (args) => said(await ask({ type: 'keys', action: 'text', text: args.text, press_enter: args.press_enter === true })),
        { annotations: { readOnlyHint: false, destructiveHint: false, openWorldHint: false } },
      ),
      tool(
        'press_keys',
        PRESS_KEYS,
        {
          keys: z.string().describe('The key or the combination, such as enter or ctrl+c'),
          times: z.number().int().min(1).max(50).optional().describe('How many times to press it; once when left out'),
        },
        async (args) => said(await ask({ type: 'keys', action: 'press', keys: args.keys, times: args.times ?? 1 })),
        { annotations: { readOnlyHint: false, destructiveHint: false, openWorldHint: false } },
      ),
      // The waiting itself is done by ClaudeDo, at the gate below, before this
      // tool runs: here it only comes for the sentence that says how the wait
      // ended. It is not marked as read-only on purpose: Claude Code then runs
      // it by itself and in the order Claude gave, so a look that comes in the
      // same message is taken after the wait.
      // A text to wait for only with the user's switch on: with it off,
      // ClaudeDo does not watch the screen during a wait (engine.rs, `wait`).
      tool(
        'wait',
        job.watch === false
          ? 'Wait for something that takes long: a logon, a program that starts, a page that loads, a command that runs on. ClaudeDo does the waiting, for exactly the seconds you give.'
          : 'Wait for something that takes long: a logon, a program that starts, a page that loads, a command that runs on. ClaudeDo does the waiting and tells you how long it took and how it ended. With until_text the wait ends the moment that text is on the screen, read by ' + SYSTEM + ' itself.',
        {
          seconds: z.number().min(0.5).max(job.watch === false ? 60 : 240).describe('The longest the wait may take, in seconds: from 0.5 to ' + (job.watch === false ? 60 : 240)),
          ...(job.watch === false
            ? {}
            : {
                until_text: z
                  .string()
                  .max(80)
                  .nullish()
                  .describe('A short text that shows the thing is done, such as Done, Completed, Ready or the prompt that comes back: one that is not on the screen yet, and never one you typed yourself. Where a word can also be the end of a longer one, give the word before it too, such as Status: Connected. The wait ends as soon as it is on the screen once more than before your last action.'),
              }),
        },
        async (args) => said(await ask({ type: 'wait', seconds: args.seconds })),
        { annotations: { readOnlyHint: false, destructiveHint: false, openWorldHint: false } },
      ),
      // Read the text on the screen with the text recognition of Windows, on
      // this PC (since 0.5.0). The reading is done by ClaudeDo; what comes
      // back here is the text.
      tool(
        'read_text',
        'Read the text in the window in front, or in one part of the screen, with the text recognition of ' + SYSTEM + ' on this computer. Quicker than a Screenshot for reading what a command printed, a message, a status or an error. It does not show where things are or which field has the keyboard: for that, take a Screenshot.',
        {
          region: z
            .array(z.number())
            .length(4)
            .nullish()
            .describe('Only this part of the screen: [left, top, right, bottom], in the coordinates a click uses. Left out: the window in front.'),
        },
        async (args) => said(await ask({ type: 'read', region: Array.isArray(args?.region) ? args.region : null })),
        { annotations: { readOnlyHint: true, openWorldHint: false } },
      ),
    ],
  });

  // Which message of Claude a call came in: the id of that message, by the
  // id of the call. ClaudeDo skips the steps that act on the PC after a step
  // of a message that failed or was refused (since 0.5.0), and types a login
  // only in a message after the look. The message itself comes in below, in
  // the same breath as the first of its calls: the gate waits for it, up to
  // two seconds, and no longer than it takes to arrive. A call whose message
  // is not known goes without, and the log says so. Where that happens three
  // times in a row, the next calls wait only a moment, so a task does not
  // slow down when the messages stop coming in; a login always waits the two
  // seconds, and ClaudeDo itself is stricter with a login it cannot place: it
  // is told how long this waited, and counts from the moment this began.
  const batchOf = new Map();
  let unplaced = 0;
  const messageOf = async (use, login) => {
    const until = Date.now() + (login || unplaced < 3 ? 2000 : 50);
    for (let turn = 0; !batchOf.has(use) && Date.now() < until; turn += 1) {
      await new Promise((resolve) => setTimeout(resolve, turn === 0 ? 0 : 5));
    }
    const batch = batchOf.get(use) ?? null;
    unplaced = batch === null ? unplaced + 1 : 0;
    return batch;
  };

  // Every call Claude makes comes here first. ClaudeDo says yes or no; a
  // call it does not answer for does not happen.
  const gate = async (input, toolUseId) => {
    const use = toolUseId ?? input.tool_use_id ?? '';
    const login = input.tool_name === 'mcp__claudedo__type_login';
    const began = Date.now();
    const batch = await messageOf(use, login);
    if (batch === null) {
      note(login ? 'the message a login came in was not known in time' : 'the message a call came in was not known in time');
    }
    const reply = await ask({ type: 'gate', tool: input.tool_name, input: input.tool_input ?? {}, use, batch, waited: Math.max(0, Date.now() - began) });
    if (reply.allow === true) {
      return {};
    }
    return {
      hookSpecificOutput: {
        hookEventName: 'PreToolUse',
        permissionDecision: 'deny',
        permissionDecisionReason: String(reply.message ?? 'ClaudeDo refused this.'),
      },
    };
  };
  const failed = (response) => typeof response === 'object' && response !== null && (response.isError === true || response.is_error === true);
  const after = (worked) => async (input, toolUseId) => {
    send({ type: 'after', use: toolUseId ?? input.tool_use_id ?? '', ok: worked && !failed(input.tool_response) });
    return {};
  };

  const env = {
    ...process.env,
    // nineteen tools at most: Claude gets them all at once instead of looking them up
    ENABLE_TOOL_SEARCH: 'false',
    // the engine may take a while to start; Claude does not begin before it is there
    MCP_TIMEOUT: '120000',
    MCP_CONNECTION_NONBLOCKING: '0',
    MCP_CONNECT_TIMEOUT_MS: '90000',
    // a task leaves nothing behind in Claude Code's own memory
    CLAUDE_CODE_DISABLE_AUTO_MEMORY: '1',
    // no updates, usage figures or error reports from here
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
    // the connectors of the user's claude.ai account stay out of a task:
    // Claude gets the two servers named below and nothing else
    ENABLE_CLAUDEAI_MCP_SERVERS: 'false',
    // the engine does not get to see sign-in secrets that happen to be in the environment
    CLAUDE_CODE_SUBPROCESS_ENV_SCRUB: '1',
    CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS: '1',
    CLAUDE_AGENT_SDK_CLIENT_APP: `claudedo/${job.version ?? '0'}`,
  };
  // The user chose their Claude subscription. A key that happens to be set on
  // this PC would be used, and billed, in its place, and a sign-in token would
  // stand in for the account the settings show. An address or a provider set
  // by some other program would send the task, and the sign-in with it, to
  // another server. A proxy stays: a network may need it. The same list as
  // KEYS_LEFT_OUT in engine.rs.
  for (const key of LEFT_OUT) delete env[key];
  // ClaudeDo's own sign-in, in ClaudeDo's data folder: the account the user
  // picked in ClaudeDo's settings, and not the one Claude Code shares with a
  // terminal and the Claude app
  if (typeof job.config === 'string' && job.config) {
    env.CLAUDE_CONFIG_DIR = job.config;
  } else {
    delete env.CLAUDE_CONFIG_DIR;
  }

  const options = {
    model: job.model,
    cwd: job.cwd,
    // ClaudeDo's own rules, in place of the ones Claude Code has for writing software
    systemPrompt: job.system,
    // Of Claude Code's own tools none but the web search, and that one only
    // when ClaudeDo asks for it (the user's switch): no shell, no files, no
    // fetching of pages
    tools: (Array.isArray(job.builtin) ? job.builtin : []).filter((name) => BUILT_IN.includes(name)),
    mcpServers: {
      windows: { type: 'stdio', command: job.windows.command, args: job.windows.args, env: job.windows.env },
      claudedo: own,
    },
    // only these two servers, and none of the settings files on this PC
    strictMcpConfig: true,
    settingSources: [],
    // what may run, and everything else is refused without asking
    allowedTools: job.allowed,
    // what the engine loads without being asked: taken out of what Claude sees
    disallowedTools: Array.isArray(job.hidden) ? job.hidden : [],
    permissionMode: 'dontAsk',
    hooks: {
      // The gate answers within seconds, but for ClaudeDo's own wait: that is
      // done at the gate itself and takes four minutes at the most, so the
      // gate gets twice that.
      PreToolUse: [{ hooks: [gate], onFailure: 'block', timeout: 480 }],
      PostToolUse: [{ hooks: [after(true)] }],
      PostToolUseFailure: [{ hooks: [after(false)] }],
    },
    // nothing of the conversation is written to disk on Claude Code's side
    persistSession: false,
    // The task goes to Claude as it is written (since 0.5.1): an @ with a
    // path in it is not turned into the contents of that file, and a first
    // line that starts with / is not taken for a command of Claude Code. The
    // task holds what was said earlier in the chat, and Claude may have
    // quoted that from the screen: it is not all typed by the user.
    verbatimPrompts: true,
    maxTurns: 500,
    env,
    stderr: fromClaudeCode,
  };
  if (job.claude) {
    options.pathToClaudeCodeExecutable = job.claude;
  }
  // How much Claude thinks per step. Left out: the model's own measure.
  if (['low', 'medium', 'high'].includes(job.effort)) {
    options.effort = job.effort;
  }
  // Turbo, the user's switch (since 0.5.0, off unless switched on): the same
  // model answers faster, in Claude Code's fast mode. It is paid from the
  // extra usage of the user's Claude account, not from the subscription, and
  // only works where that account allows it. Whether it is on shows in the log.
  if (job.turbo === true) {
    options.settings = { fastMode: true };
    // A second guard. ClaudeDo turns off Claude Code's nonessential traffic
    // (above), and with it the check whether the account allows fast mode.
    // The Claude Code that comes with the SDK takes fast mode from these
    // settings without that check; a version that does make it would take
    // the missing answer as no without this. Where the account does not
    // allow fast mode, the server still says so, and the log shows the reason.
    env.CLAUDE_CODE_SKIP_FAST_MODE_NETWORK_ERRORS = '1';
  }
  const fast = (message) => (message.fast_mode_state ? `, fast mode ${message.fast_mode_state}${message.fast_mode_disabled_reason ? ` (${message.fast_mode_disabled_reason})` : ''}` : '');

  let failure = null;
  let ended = false;
  let over = false;
  /** Claude's answers in this task (one per message id) and the tool calls in them: numbers for the log. */
  const answers = new Set();
  let calls = 0;

  // Claude gets the task only once the engine is there. Claude Code starts its
  // servers on the side, and a task that is handed over before Windows-MCP is
  // up would find Claude without eyes and hands. And it gets the task only
  // once ClaudeDo has sent it: started ahead of a task, this waits here.
  let handOver;
  const engineUp = new Promise((resolve) => {
    handOver = resolve;
  });
  async function* talk() {
    if (!(await engineUp)) {
      return;
    }
    const order = await task;
    note(`the task is handed to claude ${Math.round((Date.now() - born) / 100) / 10} s after this helper started`);
    yield { type: 'user', message: { role: 'user', content: String(order.prompt ?? '') }, parent_tool_use_id: null };
  }
  const claude = query({ prompt: talk(), options });

  const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  /** Wait until Windows-MCP is connected. Gives back what is wrong, or null when it is there. */
  const engineTrouble = async () => {
    const since = Date.now();
    while (!over) {
      let windows;
      try {
        windows = (await claude.mcpServerStatus()).find((server) => server.name === 'windows');
      } catch {
        // Claude Code does not answer yet, or it is gone; the loop below hears the second
      }
      if (windows?.status === 'connected') {
        note(`${ENGINE_NAME} is up after ${Math.round((Date.now() - since) / 100) / 10} s`);
        return null;
      }
      if (windows && windows.status !== 'pending') {
        return `${ENGINE_NAME} is ${windows.status}${windows.error ? `: ${windows.error}` : ''}`;
      }
      if (Date.now() - since > ENGINE_WAIT) {
        return `${ENGINE_NAME} was not up in time`;
      }
      await pause(300);
    }
    return 'the run is over';
  };
  engineTrouble()
    .then((trouble) => {
      if (over) {
        handOver(false);
      } else if (trouble === null) {
        handOver(true);
      } else {
        note(trouble);
        failure = { code: 'engine_failed', message: trouble };
        handOver(false);
        claude.close();
      }
    })
    .catch(() => handOver(false));

  try {
    for await (const message of claude) {
      if (message.type === 'system' && message.subtype === 'init') {
        const servers = message.mcp_servers ?? [];
        const tools = message.tools ?? [];
        // Which of Claude Code's own tools it says Claude has: none, or the
        // web search. Anything else here was not asked for, and the log says so.
        const builtIn = tools.filter((name) => typeof name === 'string' && !name.startsWith('mcp__'));
        note(
          `claude code ${message.claude_code_version ?? '?'}, model ${message.model ?? '?'}, key source ${message.apiKeySource ?? '?'}, mode ${message.permissionMode ?? '?'}, ` +
            `${tools.length} tools, of claude code's own ${builtIn.length ? builtIn.slice(0, 8).join(' ') : 'none'}, ` +
            `servers ${servers.map((server) => `${server.name}=${server.status}`).join(' ')}${fast(message)}`,
        );
        const windows = servers.find((server) => server.name === 'windows');
        if (windows?.status === 'failed') {
          // without eyes and hands there is no task to do
          failure = { code: 'engine_failed', message: `${ENGINE_NAME} did not start` };
          break;
        }
      } else if (message.type === 'assistant' && !message.parent_tool_use_id) {
        if (message.error) {
          // Claude Code's own words about it, such as when a limit resets:
          // ClaudeDo puts them in the sentence the chat shows
          const said = (message.message?.content ?? [])
            .filter((block) => block.type === 'text' && block.text?.trim())
            .map((block) => block.text.trim())
            .join(' ');
          failure = { code: String(message.error), message: said };
          continue;
        }
        if (message.message?.id) {
          answers.add(message.message.id);
        }
        for (const block of message.message?.content ?? []) {
          if (block.type === 'text' && block.text?.trim()) {
            send({ type: 'text', text: block.text });
          } else if (block.type === 'tool_use') {
            calls += 1;
            if (block.id && message.message?.id) {
              batchOf.set(block.id, message.message.id);
            }
          }
        }
      } else if (message.type === 'result') {
        ended = true;
        const refused = (message.permission_denials ?? []).length;
        note(`result ${message.subtype}, ${message.num_turns ?? '?'} turns, ${refused} refused${fast(message)}`);
        // How often Claude was asked for an answer, and how many steps it put
        // in each: since 0.5.0 it may put steps it can predict in one message.
        const per = answers.size ? Math.round((calls / answers.size) * 10) / 10 : 0;
        note(`rounds: ${answers.size} answers from claude, ${calls} tool calls, ${per} per answer`);
        // Where the time went and how much was read and written, in numbers
        // only: nothing of what was said.
        const seconds = (ms) => (Number.isFinite(ms) ? `${Math.round(ms / 100) / 10} s` : '?');
        const first = Number.isFinite(message.ttft_ms) ? `, first word after ${seconds(message.ttft_ms)}` : '';
        note(`time: ${seconds(message.duration_ms)} in all, ${seconds(message.duration_api_ms)} of it waiting for claude's answers${first}`);
        const used = Object.values(message.modelUsage ?? {});
        const sum = (key) => used.reduce((total, one) => total + (Number(one?.[key]) || 0), 0);
        note(
          `tokens: ${sum('inputTokens')} in, ${sum('cacheReadInputTokens')} read from cache, ${sum('cacheCreationInputTokens')} written to cache, ` +
            `${sum('outputTokens')} out, ${sum('thinkingTokens')} of those thinking`,
        );
        if (failure) {
          send({ type: 'error', ...failure });
        } else if (message.subtype === 'success' && message.is_error !== true) {
          send({ type: 'done', ok: true, reason: 'success' });
        } else {
          send({ type: 'error', code: message.subtype === 'success' ? 'failed' : String(message.subtype), message: words(message.result ?? (message.errors ?? []).join(' ')) });
        }
      }
    }
  } catch (error) {
    // after an error result the SDK also throws; that one has been reported already
    if (!ended) {
      ended = true;
      send({ type: 'error', code: failure?.code ?? 'crash', message: failure?.message || words(error) });
    }
  }
  over = true;
  if (!ended) {
    send(failure ? { type: 'error', ...failure } : { type: 'error', code: 'crash', message: 'Claude Code ended without a result.' });
  }
}

const crashed = (error) => {
  send({ type: 'error', code: 'crash', message: words(error) });
  leave(1);
};
process.on('uncaughtException', crashed);
process.on('unhandledRejection', crashed);

prepared.then(run).then(
  () => leave(0),
  (error) => crashed(error),
);
