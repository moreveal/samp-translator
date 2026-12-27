import { mkdir, readFile, writeFile, copyFile, cp, appendFile } from 'node:fs/promises';
import { createReadStream } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { prepare } from './engine/prepare.mjs';
import { en, ru } from './copy.mjs';
import { es, de, fr } from './translations.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const out = resolve(here, '../target/pages');
const locales = { en, ru, es, de, fr };
const read = file => readFile(join(here, file), 'utf8');

await mkdir(out, { recursive: true });
const icons = (await read('icons.svg')).replaceAll('<symbol id="', '<symbol id="icon-');
const template = await read('index.html');
// Reject misaligned source crops before shipping a split comparison.
async function imageSize(path) {
  const data = await readFile(join(here, path));
  const chunk = data.toString('ascii', 12, 16);
  if (chunk === 'VP8L') {
    const size = data.readUInt32LE(21);
    return [1 + (size & 16383), 1 + ((size >> 14) & 16383)];
  }
  if (chunk === 'VP8X') return [1 + data.readUIntLE(24, 3), 1 + data.readUIntLE(27, 3)];
  if (chunk === 'VP8 ') return [data.readUInt16LE(26) & 16383, data.readUInt16LE(28) & 16383];
  throw new Error('Unsupported WebP in ' + path);
}
for (const [, scene] of template.matchAll(/data-chapter="(\w+)"/g)) {
  const [a, b] = await Promise.all(['ru', 'en'].map(lang => imageSize('assets/arizona/' + scene + '-' + lang + '.webp')));
  if (a[0] !== b[0] || a[1] !== b[1]) throw new Error('Unequal dialog sizes for ' + scene);
}
for (const [locale, strings] of Object.entries(locales)) {
  for (const key of Object.keys(en)) {
    if (!strings[key]) throw new Error('Missing translation ' + locale + '.' + key);
  }
}

// Keep the full English page, navigation and downloads available without JS.
const html = template.replace('{{icons}}', icons)
  .replaceAll(/{{icon:([a-z-]+)}}/g, (_, id) => {
    if (!icons.includes('id="icon-' + id + '"')) throw new Error('Missing icon ' + id);
    return '<svg class="icon" aria-hidden="true"><use href="#icon-' + id + '"/></svg>';
  })
  .replaceAll(/{{(\w+)}}/g, (_, key) => {
    if (!en[key]) throw new Error('Missing string ' + key);
    return '<span data-t="' + key + '">' + en[key] + '</span>';
  });

await Promise.all([
  writeFile(join(out, 'index.html'), html),
  writeFile(join(out, 'locales.js'), 'export default ' + JSON.stringify(locales) + ';\n'),
  writeFile(join(out, '.nojekyll'), ''),
  cp(join(here, 'assets'), join(out, 'assets'), { recursive: true }),
  ...['styles.css', 'app.js', 'demo.js', 'pickers.css', 'pickers.js'].map(name => copyFile(join(here, name), join(out, name))),
  ...['models.png', 'connection.png'].map(name => copyFile(join(here, '../docs', name), join(out, name))),
]);
await prepare(out);
await appendFile(join(out, 'engine/NOTICE.txt'), '\n\nRubik and Manrope\n\n' + await read('assets/fonts.txt'));
console.log('Built ' + out);

if (process.argv.includes('--serve')) {
  const base = '/samp-translator/';
  const port = Number(process.env.PORT || 4173);
  const types = {
    '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'application/javascript',
    '.webm': 'video/webm', '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp',
    '.wasm': 'application/wasm', '.woff2': 'font/woff2', '.txt': 'text/plain; charset=utf-8',
  };
  createServer((req, res) => {
    const path = new URL(req.url, 'http://localhost').pathname;
    if (path === '/' || path === base.slice(0, -1)) return res.writeHead(302, { Location: base }).end();
    const file = resolve(out, path.slice(base.length) || 'index.html');
    if (!path.startsWith(base) || relative(out, file).startsWith('..')) return res.writeHead(404).end();
    res.setHeader('Content-Type', types[extname(file)] || 'application/octet-stream');
    res.setHeader('Cache-Control', file.endsWith('.bin') ? 'max-age=31536000, immutable' : 'no-cache');
    createReadStream(file).on('error', () => res.writeHead(404).end()).pipe(res);
  }).listen(port, '127.0.0.1', () => console.log('http://127.0.0.1:' + port + base));
}
