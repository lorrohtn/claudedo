// Checks ClaudeDo's markdown.js outside a browser: a stand-in for the few DOM
// calls it makes, then a list of texts and what they must become.
// Usage: node md-test.mjs <path to ui/js/markdown.js>
import { pathToFileURL } from 'node:url';

class El {
  constructor(tag) { this.tag = tag; this.kids = []; this.attrs = {}; this.nodeType = 1; this.className = ''; }
  setAttribute(key, value) { this.attrs[key] = value; }
  addEventListener() {}
  append(...kids) { this.kids.push(...kids); }
}
globalThis.document = {
  createElement: (tag) => new El(tag),
  createTextNode: (text) => ({ nodeType: 3, text }),
};

const { markdown } = await import(pathToFileURL(process.argv[2]).href);

function show(node) {
  if (node.nodeType === 3) return node.text;
  const cls = node.className ? `.${node.className.split(' ').join('.')}` : '';
  const attrs = Object.entries(node.attrs).filter(([key]) => key !== 'role' && key !== 'aria-level').map(([key, value]) => ` ${key}=${value}`).join('');
  return `<${node.tag}${cls}${attrs}>${node.kids.map(show).join('')}</${node.tag}>`;
}
const render = (text) => markdown(text).map(show).join('');

let failed = 0;
let count = 0;
function same(name, text, wanted) {
  count += 1;
  const got = render(text);
  if (got !== wanted) {
    failed += 1;
    console.log(`FAIL ${name}\n  text:   ${JSON.stringify(text)}\n  got:    ${got}\n  wanted: ${wanted}`);
  }
}
function holds(name, yes) {
  count += 1;
  if (!yes) {
    failed += 1;
    console.log(`FAIL ${name}`);
  }
}

const P = (inner) => `<p.md__p>${inner}</p>`;

// paragraphs and line breaks
same('plain', 'hello', P('hello'));
same('two lines stay two lines', 'lab-01: up\nlab-02: up', P('lab-01: up<br></br>lab-02: up'));
same('two paragraphs', 'one\n\ntwo', P('one') + P('two'));
same('windows line ends', 'one\r\ntwo', P('one<br></br>two'));

// bold, italic, struck
same('bold', '**Wat jij moet doen:**', P('<strong>Wat jij moet doen:</strong>'));
same('bold in a sentence', 'a **b** c', P('a <strong>b</strong> c'));
same('italic star', 'a *b* c', P('a <em>b</em> c'));
same('italic underscore', '_b_ c', P('<em>b</em> c'));
same('bold underscore', '__b__', P('<strong>b</strong>'));
same('bold and italic', '***b***', P('<strong><em>b</em></strong>'));
same('italic in bold', '**a *b* c**', P('<strong>a <em>b</em> c</strong>'));
same('bold in italic', '*a **b** c*', P('<em>a <strong>b</strong> c</em>'));
same('struck', '~~old~~ new', P('<del>old</del> new'));
same('a lone tilde', '~5 GB and ~/.ssh', P('~5 GB and ~/.ssh'));
same('snake case', 'file_name_here and my_var', P('file_name_here and my_var'));
same('a sum', '5 * 3 * 2', P('5 * 3 * 2'));
same('a glob', '*.log and *.txt', P('*.log and *.txt'));
same('unclosed bold', '**bold', P('**bold'));
same('spaced stars', '** not bold **', P('** not bold **'));
same('escaped star', '\\*not italic\\*', P('*not italic*'));
same('four stars in a sentence', 'a **** b', P('a **** b'));
same('four stars alone are a rule', '****', '<div.md__rule></div>');
same('a path in bold', '**C:/tmp/my_file.txt**', P('<strong>C:/tmp/my_file.txt</strong>'));
same('bold over a line end', '**a\nb**', P('<strong>a<br></br>b</strong>'));
same('title then list', '## T\n- a', '<div.md__h data-level=2>T</div><ul.md__list><li>' + P('a') + '</li></ul>');
same('numbers with a bracket', '1) a\n2) b', '<ol.md__list><li>' + P('a') + '</li><li>' + P('b') + '</li></ol>');
same('a second paragraph in an item', '- a\n\n  more\n- b', '<ul.md__list><li>' + P('a') + P('more') + '</li><li>' + P('b') + '</li></ul>');
same('a list that is indented', '  - a\n  - b', '<ul.md__list><li>' + P('a') + '</li><li>' + P('b') + '</li></ul>');
same('a list, a blank, a paragraph', '1. a\n\nthen', '<ol.md__list><li>' + P('a') + '</li></ol>' + P('then'));
same('a table right under a line', 'Sizes:\n| A | B |\n|---|---|\n| 1 | 2 |', P('Sizes:') + '<div.md__scroll><table.md__table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table></div>');
same('a windows path keeps its backslashes', 'C:\\Users\\name\\file.txt', P('C:\\Users\\name\\file.txt'));
same('an underscore name in a sentence', 'the __init__ file', P('the <strong>init</strong> file'));
same('a quote in a quote', '> a\n> > b', '<blockquote.md__quote>' + P('a') + '<blockquote.md__quote>' + P('b') + '</blockquote></blockquote>');

// code
same('code span', 'run `df -h` now', P('run <code.md__code>df -h</code> now'));
same('stars in code', '`a * b * c`', P('<code.md__code>a * b * c</code>'));
same('double ticks', '`` a`b ``', P('<code.md__code>a`b</code>'));
same('unclosed tick', 'a ` b', P('a ` b'));
same('bold around code', '**`x`**', P('<strong><code.md__code>x</code></strong>'));
same('fence', '```\nvgs\ndf -h\n```', '<pre.md__pre><code>vgs\ndf -h</code></pre>');
same('fence with a language', '```bash\nls\n```\nafter', '<pre.md__pre><code>ls</code></pre>' + P('after'));
same('fence never closed', '```\nls', '<pre.md__pre><code>ls</code></pre>');
same('fence keeps markdown as text', '```\n**x** <b>\n```', '<pre.md__pre><code>**x** <b></code></pre>');
same('tilde fence', '~~~\na\n~~~', '<pre.md__pre><code>a</code></pre>');
same('ticks on one line are no fence', '```a``` b', P('<code.md__code>a</code> b'));

// titles
same('title 1', '# Title', '<div.md__h data-level=1>Title</div>');
same('title 3 with bold', '### A **b**', '<div.md__h data-level=3>A <strong>b</strong></div>');
same('closed title', '## Title ##', '<div.md__h data-level=2>Title</div>');
same('a hashtag is no title', '#tag', P('#tag'));
same('title ends a paragraph', 'text\n# T', P('text') + '<div.md__h data-level=1>T</div>');

// lists
same('bullets', '- a\n- b', '<ul.md__list><li>' + P('a') + '</li><li>' + P('b') + '</li></ul>');
same('numbers', '1. a\n2. b', '<ol.md__list><li>' + P('a') + '</li><li>' + P('b') + '</li></ol>');
same('numbers from 3', '3. a\n4. b', '<ol.md__list start=3><li>' + P('a') + '</li><li>' + P('b') + '</li></ol>');
same('list after a paragraph', 'Steps:\n1. a\n2. b', P('Steps:') + '<ol.md__list><li>' + P('a') + '</li><li>' + P('b') + '</li></ol>');
same('a year is no list in a paragraph', 'In\n2026. Done', P('In<br></br>2026. Done'));
same('nested', '- a\n  - b\n  - c\n- d', '<ul.md__list><li>' + P('a') + '<ul.md__list><li>' + P('b') + '</li><li>' + P('c') + '</li></ul></li><li>' + P('d') + '</li></ul>');
same('nested under a number', '1. a\n   - b\n2. c', '<ol.md__list><li>' + P('a') + '<ul.md__list><li>' + P('b') + '</li></ul></li><li>' + P('c') + '</li></ol>');
same('loose list is one list', '1. a\n\n2. b', '<ol.md__list><li>' + P('a') + '</li><li>' + P('b') + '</li></ol>');
same('code in an item', '1. Run:\n   ```\n   df -h\n     x\n   ```\n2. b', '<ol.md__list><li>' + P('Run:') + '<pre.md__pre><code>df -h\n  x</code></pre></li><li>' + P('b') + '</li></ol>');
same('a list ends at plain text', '- a\ntext', '<ul.md__list><li>' + P('a') + '</li></ul>' + P('text'));
same('star bullets', '* a\n* b', '<ul.md__list><li>' + P('a') + '</li><li>' + P('b') + '</li></ul>');
same('bold line is no bullet', '**a**\n**b**', P('<strong>a</strong><br></br><strong>b</strong>'));
same('two kinds are two lists', '- a\n1. b', '<ul.md__list><li>' + P('a') + '</li></ul><ol.md__list><li>' + P('b') + '</li></ol>');

// rules, quotes, tables
same('rule', 'a\n\n---\n\nb', P('a') + '<div.md__rule></div>' + P('b'));
same('star rule', '* * *', '<div.md__rule></div>');
same('quote', '> a\n> b\n\nc', '<blockquote.md__quote>' + P('a<br></br>b') + '</blockquote>' + P('c'));
same('table', '| A | B |\n| --- | ---: |\n| 1 | 2 |\n| 3 |', '<div.md__scroll><table.md__table><thead><tr><th>A</th><th data-align=right>B</th></tr></thead><tbody><tr><td>1</td><td data-align=right>2</td></tr><tr><td>3</td><td data-align=right></td></tr></tbody></table></div>');
same('table without edges', 'A | B\n--- | :---:\n`x` | **y**', '<div.md__scroll><table.md__table><thead><tr><th>A</th><th data-align=center>B</th></tr></thead><tbody><tr><td><code.md__code>x</code></td><td data-align=center><strong>y</strong></td></tr></tbody></table></div>');
same('a pipe is no table', 'a | b', P('a | b'));
same('a pipe over a rule is no table', 'a | b\n---', P('a | b') + '<div.md__rule></div>');

// links: shown, never followed
same('link', '[docs](https://example.com/a)', P('<span.md__link>docs</span> <span.md__url>(https://example.com/a)</span>'));
same('link that is its own address', '[https://example.com](https://example.com)', P('<span.md__link>https://example.com</span>'));
same('picture', '![shot](a.png)', P('<span.md__link>shot</span> <span.md__url>(a.png)</span>'));
same('pointed address', '<https://example.com>', P('https://example.com'));
same('brackets alone', '[x] and [y]', P('[x] and [y]'));
same('task boxes', '- [ ] todo\n- [x] done', '<ul.md__list><li>' + P('[ ] todo') + '</li><li>' + P('[x] done') + '</li></ul>');

// nothing becomes HTML
same('a script stays text', '<script>alert(1)</script>', P('<script>alert(1)</script>'));
same('a picture tag stays text', '<img src=x onerror=alert(1)>', P('<img src=x onerror=alert(1)>'));
same('a javascript link is only shown', '[x](javascript:alert(1))', P('<span.md__link>x</span> <span.md__url>(javascript:alert(1))</span>'));
same('entities', 'a &amp; b &lt;c&gt; &nbsp;', P('a & b <c>  '));
same('a line break tag', 'a<br>b', P('a<br></br>b'));

// the report of the real case
same('the real case',
  'Dit is een sessie op volledig scherm.\n\n**Wat jij moet doen:**\n1. Druk op `Ctrl+Alt+Break`\n2. Stuur de taak opnieuw',
  P('Dit is een sessie op volledig scherm.') + P('<strong>Wat jij moet doen:</strong>')
    + '<ol.md__list><li>' + P('Druk op <code.md__code>Ctrl+Alt+Break</code>') + '</li><li>' + P('Stuur de taak opnieuw') + '</li></ol>');

// odd input never breaks it, and never takes long
same('empty', '', '<p.md__plain></p>');
same('only blanks', '  \n \n', '<p.md__plain>  \n \n</p>');
holds('null is shown as nothing', render(null) === '<p.md__plain></p>');
for (const [name, text] of [
  ['many open stars', '*a '.repeat(15000)],
  ['many open ticks', '`a ``b '.repeat(7000)],
  ['many open brackets', '[a '.repeat(15000)],
  ['deep quotes', '>'.repeat(3000) + ' x'],
  ['deep lists', Array.from({ length: 60 }, (_, n) => `${' '.repeat(n * 2)}- x`).join('\n')],
  ['many stars in a row', '*'.repeat(50000)],
  ['a long table', `| a | b |\n| - | - |\n${'| 1 | 2 |\n'.repeat(4000)}`],
  // what kept the window busy for minutes up to 0.5.0
  ['a title of spaces and a line separator', `#${' '.repeat(20000)}\u2028x`],
  ['a title of spaces and a paragraph separator', `# a${' '.repeat(20000)}\u2029${' '.repeat(20000)}#`],
  ['a long line of dashes and spaces', `a | b\n---${' '.repeat(40000)}x`],
  ['a long rule that is none', `- - -${' '.repeat(40000)}x`],
  ['a table of very many columns', `${'|a'.repeat(14000)}\n${'|-'.repeat(14000)}`],
  ['many long titles', `#${' '.repeat(900)}x\n`.repeat(60)],
]) {
  const since = Date.now();
  const got = render(text);
  const took = Date.now() - since;
  holds(`${name}: gives something`, got.length > 0);
  holds(`${name}: took ${took} ms`, took < 1500);
  console.log(`  ${name}: ${took} ms`);
}
holds('a text that is too long is shown as written', render('**a** '.repeat(20000)).startsWith('<p.md__plain>**a**'));

// the signs of Unicode that end a line end one here too
same('a line separator ends a line', '# Title\u2028text\u2029more', '<div.md__h data-level=1>Title</div>' + P('text<br></br>more'));
// a line that is too long for a title, a rule or the dashes of a table is text
holds('a very long title is text', render(`# ${'a'.repeat(1200)}`).startsWith('<p.md__p># aaa'));
holds('a title of a thousand characters is a title', render(`# ${'a'.repeat(998)}`).startsWith('<div.md__h'));
holds('a very long rule is text', render(`${'- '.repeat(600)}`).startsWith('<ul.md__list>') || render(`${'- '.repeat(600)}`).startsWith('<p.md__p>'));
// a table keeps to forty columns and six thousand cells
const wide = (n) => `${'| a '.repeat(n)}|\n${'| - '.repeat(n)}|\n${'| 1 '.repeat(n)}|`;
holds('a table of forty columns is a table', render(wide(40)).startsWith('<div.md__scroll><table.md__table>'));
holds('a table of forty-one columns is text', !render(wide(41)).includes('<table'));
const tall = render(`| a | b |\n| - | - |\n${'| 1 | 2 |\n'.repeat(4000)}`);
holds('a table ends at six thousand cells', tall.split('<tr>').length - 1 === 3001);
holds('and its other rows follow as text', tall.includes('</table></div><p.md__p>| 1 | 2 |'));

console.log(`${count - failed} of ${count} hold`);
process.exitCode = failed ? 1 : 0;
