// Tiny static file server for looking at the ClaudeDo window in a normal browser.
// The real app is served by Tauri; this only exists so the window can be
// checked without building the exe. In a browser the window runs on made-up
// data (ui/js/preview.js) and touches nothing on the pc.
//   node tools/serve.mjs [port]      default port 4320, bound to 127.0.0.1
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'ui');
const port = Number(process.argv[2] || process.env.PORT || 4320);
const TYPES = {
  '.html': 'text/html; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8', '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.ico': 'image/x-icon', '.woff2': 'font/woff2',
};

// The app serves its page with a content policy. The preview sends the same
// one, so what the app would refuse is refused here as well.
let policy = '';
try { policy = JSON.parse(fs.readFileSync(path.join(root, '..', 'src-tauri', 'tauri.conf.json'), 'utf8')).app.security.csp || ''; } catch (e) { /* no policy to copy */ }

http.createServer((req, res) => {
  let rel;
  // an address with a broken %-escape would otherwise throw and end the server
  try { rel = decodeURIComponent((req.url || '/').split('?')[0]); } catch { res.writeHead(400).end('bad address'); return; }
  if (rel.endsWith('/')) rel += 'index.html';
  const file = path.normalize(path.join(root, rel));
  // inside ui itself: a folder next to it whose name starts with "ui" is not
  if (!file.startsWith(root + path.sep)) { res.writeHead(403).end('forbidden'); return; }
  fs.readFile(file, (err, buf) => {
    if (err) { res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' }).end('not found: ' + rel); return; }
    const ext = path.extname(file).toLowerCase();
    const head = { 'content-type': TYPES[ext] || 'application/octet-stream', 'cache-control': 'no-store' };
    if (ext === '.html' && policy) head['content-security-policy'] = policy;
    res.writeHead(200, head);
    res.end(buf);
  });
}).listen(port, '127.0.0.1', () => {
  console.log('ClaudeDo preview on http://localhost:' + port + '/');
});
