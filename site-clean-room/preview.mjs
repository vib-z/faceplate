// Serves dist on this computer only, the way a normal web server would (with gzip).
import http from 'node:http';
import { createReadStream, statSync } from 'node:fs';
import path from 'node:path';
import { createGzip } from 'node:zlib';

const types = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp', '.woff2': 'font/woff2', '.txt': 'text/plain; charset=utf-8', '.md': 'text/markdown; charset=utf-8', '.json': 'application/json; charset=utf-8' };

export function serve(port = 4720, last = 4739, folder = 'dist') {
  const root = path.resolve(import.meta.dirname, folder);
  return new Promise((ok, fail) => {
    const server = http.createServer((req, res) => {
      let file = path.join(root, decodeURIComponent(new URL(req.url, 'http://x').pathname));
      try {
        if (!file.startsWith(root)) throw 0;
        if (statSync(file).isDirectory()) file = path.join(file, 'index.html');
        statSync(file);
      } catch { res.writeHead(404, { 'content-type': 'text/plain' }); return res.end('Not found'); }
      const type = types[path.extname(file)] || 'application/octet-stream';
      const zip = /text|svg|json/.test(type) && /gzip/.test(req.headers['accept-encoding'] || '');
      res.writeHead(200, { 'content-type': type, 'cache-control': 'no-cache', ...(zip && { 'content-encoding': 'gzip', vary: 'accept-encoding' }) });
      const body = createReadStream(file);
      (zip ? body.pipe(createGzip()) : body).pipe(res);
    });
    server.on('error', e => e.code === 'EADDRINUSE' && port < last ? server.listen(++port, '127.0.0.1') : fail(e));
    server.on('listening', () => ok({ server, url: `http://127.0.0.1:${port}/` }));
    server.listen(port, '127.0.0.1');
  });
}

if (process.argv[1] === import.meta.filename) console.log(`Faceplate is on ${(await serve(+process.env.PORT || 4720)).url}`);
