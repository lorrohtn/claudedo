// Markdown, as far as a chat needs it, turned into elements.
//
// Claude writes its reports in markdown: a title, bold, a list, a command
// between backticks. This file builds the elements for that, node by node.
// Nothing is ever read as HTML: every character of the text ends up in a text
// node. So whatever Claude writes, or copies from a page it read, can never
// become a script, a picture or a link that goes somewhere.
//
// What it knows: titles (#), bold, italic, struck through, code between
// backticks, code blocks between fences, lists with and without numbers and
// lists inside lists, quotes (>), rules (---), tables, and links, which are
// shown with their address and cannot be clicked. A single line break stays a
// line break. Anything else is shown as it was written.

import { h } from './dom.js';

/** A text longer than this is shown as written. */
const LONGEST = 60000;
/** How far ahead the end of bold, of code or of a link is looked for, in characters. */
const REACH = 2000;
/** Lists in lists and quotes in quotes are followed this deep. Below that the text is shown as written. */
const DEEPEST = 8;
/**
 * A line longer than this is no title, no rule and no line of dashes under
 * the head of a table: it is text. The patterns for those three are only
 * tried on lines up to this length, so what they cost stays small whatever a
 * line holds (since 0.5.1; before, one long line of spaces in an answer could
 * keep the window busy for minutes, each time that chat was opened).
 */
const WIDEST = 1000;
/** A table has this many columns at the most. A wider one is shown as written. */
const MOST_COLUMNS = 40;
/** And this many cells. The rows after that are shown as written. */
const MOST_CELLS = 6000;

const FENCE = /^( {0,3})(`{3,}|~{3,})(.*)$/;
const TITLE = /^ {0,3}(#{1,6})[ \t]+(.*?)(?:[ \t]+#+)?[ \t]*$/;
const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const QUOTE = /^ {0,3}>[ \t]?(.*)$/;
const ITEM = /^( *)([-*+]|\d{1,9}[.)])(?:[ \t]+(.*))?$/;
const DIVIDER = /^ {0,3}\|?[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;

const PUNCTUATION = /[!-/:-@[-`{-~]/;
const LETTER = /[\p{L}\p{N}]/u;
const SPACE = /\s/;
const ENTITIES = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", '#39': "'", nbsp: ' ' };

const indentOf = (line) => line.length - line.trimStart().length;
const blank = (line) => !line.trim();
/** The title on this line, when it is one. */
const titleOf = (line) => (line.length <= WIDEST ? TITLE.exec(line) : null);
/** Is this line a rule? */
const isRule = (line) => line.length <= WIDEST && RULE.test(line);

/**
 * The text as lines, with a tab at the start of a line counted as four
 * spaces. Every sign that ends a line counts, the two of Unicode among them
 * (U+2028 and U+2029): left inside a line, those two made the pattern for a
 * title try every way to split that line.
 */
function linesOf(text) {
  return text.replace(/\r\n?|[\u2028\u2029]/g, '\n').split('\n').map((line) => line.replace(/^[ \t]+/, (lead) => lead.replace(/\t/g, '    ')));
}

/** Lines shown as they were written. */
const asWritten = (lines) => [h('p.md__plain', null, lines.join('\n'))];

// ---------------------------------------------------------------- within a line

/** Where the run of `count` backticks is that closes a piece of code opened before `from`. -1: nowhere. */
function closingTicks(text, from, count) {
  const end = Math.min(text.length, from + REACH);
  let i = from;
  while (i < end) {
    if (text[i] !== '`') { i += 1; continue; }
    let run = 1;
    while (text[i + run] === '`') run += 1;
    if (run === count) return i;
    i += run;
  }
  return -1;
}

/**
 * Bold, italic or struck through that opens at `at` with `count` marks.
 * Gives back the element and where the text goes on, or null when these marks
 * are just characters.
 */
function emphasis(text, at, count, mark, depth) {
  if (mark === '~' ? count !== 2 : count > 3) return null;
  const after = text[at + count];
  if (after === undefined || SPACE.test(after)) return null;
  // an underscore inside a word is part of the word: snake_case_name
  if (mark === '_' && at > 0 && LETTER.test(text[at - 1])) return null;

  const end = Math.min(text.length, at + count + REACH);
  let i = at + count;
  while (i < end) {
    const c = text[i];
    if (c === '\\') { i += 2; continue; }
    if (c === '`') {
      let run = 1;
      while (text[i + run] === '`') run += 1;
      const close = closingTicks(text, i + run, run);
      i = close < 0 ? i + run : close + run;
      continue;
    }
    if (c !== mark) { i += 1; continue; }
    let run = 1;
    while (text[i + run] === mark) run += 1;
    const closes = run === count
      && !SPACE.test(text[i - 1])
      && !(mark === '_' && text[i + run] !== undefined && LETTER.test(text[i + run]));
    if (closes && i > at + count) {
      const inner = inline(text.slice(at + count, i), depth + 1);
      let node;
      if (mark === '~') node = h('del', null, inner);
      else if (count === 1) node = h('em', null, inner);
      else if (count === 2) node = h('strong', null, inner);
      else node = h('strong', null, h('em', null, inner));
      return { node, next: i + run };
    }
    i += run;
  }
  return null;
}

/**
 * A link that opens with the [ at `at`: [words](address). It is shown as the
 * words and, after them, the address. It cannot be clicked: a window that
 * steers this PC does not follow addresses out of a text.
 */
function link(text, at, depth) {
  const end = Math.min(text.length, at + REACH);
  let nested = 0;
  let close = -1;
  for (let i = at + 1; i < end; i += 1) {
    const c = text[i];
    if (c === '\\') i += 1;
    else if (c === '[') nested += 1;
    else if (c === ']') {
      if (nested === 0) { close = i; break; }
      nested -= 1;
    }
  }
  if (close < 0 || text[close + 1] !== '(') return null;
  let round = 0;
  let last = -1;
  for (let i = close + 2; i < Math.min(text.length, close + 2 + REACH); i += 1) {
    const c = text[i];
    if (c === '\n') break;
    if (c === '\\') i += 1;
    else if (c === '(') round += 1;
    else if (c === ')') {
      if (round === 0) { last = i; break; }
      round -= 1;
    }
  }
  if (last < 0) return null;
  const words = text.slice(at + 1, close);
  // the address ends at the first blank: what follows is a title for a tooltip
  const address = text.slice(close + 2, last).trim().split(/\s/)[0].replace(/^<|>$/g, '');
  const nodes = [];
  if (words.trim()) nodes.push(h('span.md__link', null, inline(words, depth + 1)));
  if (address && address !== words.trim()) {
    if (nodes.length) nodes.push(' ');
    nodes.push(h('span.md__url', null, nodes.length ? `(${address})` : address));
  }
  return nodes.length ? { nodes, next: last + 1 } : null;
}

/** One paragraph's worth of text as nodes: what is bold, what is code, where a line ends. */
function inline(text, depth = 0) {
  if (depth > DEEPEST) return [text];
  const out = [];
  let plain = '';
  const flush = () => {
    if (plain) out.push(plain);
    plain = '';
  };
  let i = 0;
  while (i < text.length) {
    const c = text[i];

    if (c === '\\' && text[i + 1] === '\n') {
      flush();
      out.push(h('br'));
      i += 2;
      continue;
    }
    if (c === '\\' && i + 1 < text.length && PUNCTUATION.test(text[i + 1])) {
      plain += text[i + 1];
      i += 2;
      continue;
    }
    if (c === '\n') {
      flush();
      out.push(h('br'));
      i += 1;
      continue;
    }

    if (c === '`') {
      let run = 1;
      while (text[i + run] === '`') run += 1;
      const close = closingTicks(text, i + run, run);
      if (close >= 0) {
        let code = text.slice(i + run, close).replace(/\n/g, ' ');
        // a blank on both sides is only there to keep a backtick off the edge
        if (code.length > 2 && code.startsWith(' ') && code.endsWith(' ') && code.trim()) code = code.slice(1, -1);
        flush();
        out.push(h('code.md__code', null, code));
        i = close + run;
      } else {
        plain += text.slice(i, i + run);
        i += run;
      }
      continue;
    }

    if (c === '*' || c === '_' || c === '~') {
      let run = 1;
      while (text[i + run] === c) run += 1;
      const made = emphasis(text, i, run, c, depth);
      if (made) {
        flush();
        out.push(made.node);
        i = made.next;
      } else {
        plain += text.slice(i, i + run);
        i += run;
      }
      continue;
    }

    if (c === '[' || (c === '!' && text[i + 1] === '[')) {
      const made = link(text, c === '!' ? i + 1 : i, depth);
      if (made) {
        flush();
        out.push(...made.nodes);
        i = made.next;
        continue;
      }
    }

    if (c === '<') {
      const rest = text.slice(i, i + REACH);
      const address = /^<(https?:\/\/[^\s<>]+|[^\s<>@]+@[^\s<>]+\.[^\s<>]+)>/.exec(rest);
      if (address) {
        plain += address[1];
        i += address[0].length;
        continue;
      }
      const breaks = /^<br\s*\/?>/i.exec(rest);
      if (breaks) {
        flush();
        out.push(h('br'));
        i += breaks[0].length;
        continue;
      }
    }

    if (c === '&') {
      const named = /^&(amp|lt|gt|quot|apos|nbsp|#39);/.exec(text.slice(i, i + 8));
      if (named) {
        plain += ENTITIES[named[1]];
        i += named[0].length;
        continue;
      }
    }

    plain += c;
    i += 1;
  }
  flush();
  return out;
}

// ---------------------------------------------------------------- lines together

/** Does this line open a code block? Gives back its indent and its fence, or null. */
function fenceOf(line) {
  const found = FENCE.exec(line);
  // a backtick in what follows the fence makes it a piece of code within a line
  if (!found || (found[2][0] === '`' && found[3].includes('`'))) return null;
  return { indent: found[1].length, marks: found[2] };
}

function closesFence(line, marks) {
  const text = line.trim();
  return text.length >= marks.length && indentOf(line) <= 3 && text === marks[0].repeat(text.length);
}

/** The cells of one row of a table. */
function cellsOf(line) {
  let text = line.trim();
  if (text.startsWith('|')) text = text.slice(1);
  if (text.endsWith('|') && !text.endsWith('\\|')) text = text.slice(0, -1);
  const cells = [];
  let cell = '';
  for (let i = 0; i < text.length; i += 1) {
    if (text[i] === '\\' && text[i + 1] === '|') {
      cell += '|';
      i += 1;
    } else if (text[i] === '|') {
      cells.push(cell.trim());
      cell = '';
    } else {
      cell += text[i];
    }
  }
  cells.push(cell.trim());
  return cells;
}

/** Is this line the head of a table: cells, and under it a line of dashes with as many cells? */
function headsTable(line, next) {
  if (!line.includes('|') || next === undefined || !next.includes('-') || next.length > WIDEST || !DIVIDER.test(next)) return false;
  const columns = cellsOf(line).length;
  return columns <= MOST_COLUMNS && columns === cellsOf(next).length;
}

/** A numbered item and a bulleted one are different lists, and so are - and *. */
const kindOf = (marker) => (/\d/.test(marker) ? marker.slice(-1) : marker);

/** Does this line end the paragraph above it by starting something else? */
function startsBlock(line, next) {
  if (fenceOf(line) || isRule(line) || QUOTE.test(line) || headsTable(line, next)) return true;
  const title = titleOf(line);
  if (title && title[2]) return true;
  const item = ITEM.exec(line);
  // in the middle of a paragraph a number only starts a list when it is 1:
  // "2026. That year" on a line of its own is a sentence
  return Boolean(item && item[3] && (!/\d/.test(item[2]) || parseInt(item[2], 10) === 1));
}

/** The list that starts on line `at`. Gives back its element and the line after it. */
function listAt(lines, at, depth) {
  const first = ITEM.exec(lines[at]);
  const base = first[1].length;
  const kind = kindOf(first[2]);
  const numbered = /\d/.test(first[2]);
  const items = [];
  let i = at;
  while (i < lines.length) {
    // an empty line between two items of the same list does not end the list
    let j = i;
    while (j < lines.length && blank(lines[j])) j += 1;
    const item = j < lines.length ? ITEM.exec(lines[j]) : null;
    if (!item || item[1].length !== base || kindOf(item[2]) !== kind || isRule(lines[j])) break;
    // the item: its own line, and everything that is indented under it
    const text = base + item[2].length + 1;
    const body = [item[3] || ''];
    i = j + 1;
    while (i < lines.length) {
      if (blank(lines[i])) {
        let k = i;
        while (k < lines.length && blank(lines[k])) k += 1;
        if (k === lines.length || indentOf(lines[k]) <= base) break;
        body.push('');
        i += 1;
      } else if (indentOf(lines[i]) > base) {
        body.push(lines[i].slice(Math.min(indentOf(lines[i]), text)));
        i += 1;
      } else {
        break;
      }
    }
    items.push(h('li', null, depth < DEEPEST ? blocks(body, depth + 1) : asWritten(body)));
  }
  const start = numbered ? parseInt(first[2], 10) : 1;
  return [h(numbered ? 'ol.md__list' : 'ul.md__list', start !== 1 ? { start } : null, items), i];
}

/** The table whose head is line `at`. Gives back its element and the line after it. */
function tableAt(lines, at) {
  const head = cellsOf(lines[at]);
  const sides = cellsOf(lines[at + 1]).map((mark) => {
    if (mark.startsWith(':') && mark.endsWith(':')) return 'center';
    return mark.endsWith(':') ? 'right' : null;
  });
  const cell = (tag) => (text, n) => h(tag, { 'data-align': sides[n] }, inline(text));
  const rows = [];
  let i = at + 2;
  // a table of more cells than any report has ends here: its other rows follow as text
  const most = Math.max(1, Math.floor(MOST_CELLS / head.length));
  while (i < lines.length && rows.length < most && !blank(lines[i]) && lines[i].includes('|')) {
    const cells = cellsOf(lines[i]).slice(0, head.length);
    while (cells.length < head.length) cells.push('');
    rows.push(h('tr', null, cells.map(cell('td'))));
    i += 1;
  }
  const table = h('table.md__table', null, h('thead', null, h('tr', null, head.map(cell('th')))), h('tbody', null, rows));
  return [h('div.md__scroll', null, table), i];
}

/** Lines as the blocks they make: titles, lists, code, tables, quotes, paragraphs. */
function blocks(lines, depth) {
  const out = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (blank(line)) {
      i += 1;
      continue;
    }

    const fence = fenceOf(line);
    if (fence) {
      const code = [];
      i += 1;
      while (i < lines.length && !closesFence(lines[i], fence.marks)) {
        code.push(lines[i].slice(Math.min(indentOf(lines[i]), fence.indent)));
        i += 1;
      }
      // past the closing fence, or past the end when it was never closed
      i += 1;
      out.push(h('pre.md__pre', null, h('code', null, code.join('\n'))));
      continue;
    }

    const title = titleOf(line);
    if (title && title[2]) {
      const level = title[1].length;
      out.push(h('div.md__h', { role: 'heading', 'aria-level': level, 'data-level': level }, inline(title[2])));
      i += 1;
      continue;
    }

    if (isRule(line)) {
      out.push(h('div.md__rule', { role: 'separator' }));
      i += 1;
      continue;
    }

    if (QUOTE.test(line)) {
      const quoted = [];
      for (let found = QUOTE.exec(lines[i]); found; found = i < lines.length ? QUOTE.exec(lines[i]) : null) {
        quoted.push(found[1]);
        i += 1;
      }
      out.push(h('blockquote.md__quote', null, depth < DEEPEST ? blocks(quoted, depth + 1) : asWritten(quoted)));
      continue;
    }

    if (headsTable(line, lines[i + 1])) {
      const [table, next] = tableAt(lines, i);
      out.push(table);
      i = next;
      continue;
    }

    if (ITEM.test(line)) {
      const [list, next] = listAt(lines, i, depth);
      out.push(list);
      i = next;
      continue;
    }

    const said = [line.trim()];
    i += 1;
    while (i < lines.length && !blank(lines[i]) && !startsBlock(lines[i], lines[i + 1])) {
      said.push(lines[i].trim());
      i += 1;
    }
    out.push(h('p.md__p', null, inline(said.join('\n'))));
  }
  return out;
}

/**
 * What Claude wrote, as elements. Should anything go wrong on the way, the
 * text is shown as it was written: a report is never lost to its looks.
 */
export function markdown(text) {
  const written = String(text ?? '');
  if (written.length <= LONGEST) {
    try {
      const made = blocks(linesOf(written), 0);
      if (made.length) return made;
    } catch {
      // shown as written, below
    }
  }
  return asWritten([written]);
}
