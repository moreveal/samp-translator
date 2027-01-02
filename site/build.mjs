import { mkdir, readFile, writeFile, copyFile, cp, appendFile } from 'node:fs/promises';
import { createReadStream } from 'node:fs';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { extname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { prepare } from './engine/prepare.mjs';
import { en, ru } from './copy.mjs';
import { es, de, fr } from './translations.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const out = resolve(here, '../target/pages');
const locales = { en, ru, es, de, fr };
const labels = { en: 'English', ru: 'Русский', es: 'Español', de: 'Deutsch', fr: 'Français' };
const base = '/samp-translator/';
const origin = 'https://moreveal.github.io' + base;
const repo = 'https://github.com/moreveal/samp-translator/blob/main/';
const read = file => readFile(join(here, file), 'utf8');

// Pages refreshes this preview snapshot from the published ZIP before building.
const release = JSON.parse(await read('release.json'));
if (!/^\d+\.\d+\.\d+$/.test(release.version)
    || !/^\d{4}-\d{2}-\d{2}$/.test(release.dateModified)
    || release.downloadUrl !== `https://github.com/moreveal/samp-translator/releases/download/v${release.version}/SAMPTranslator.zip`) {
  throw new Error('Invalid SAMPTranslator.zip release metadata');
}

await mkdir(out, { recursive: true });
const icons = (await read('icons.svg')).replaceAll('<symbol id="', '<symbol id="icon-');
if (!Number.isSafeInteger(release.zipBytes) || release.zipBytes <= 0) throw new Error('Missing ZIP size');
const display = release.version.split('.').slice(0, 2).join('.');
const template = (await read('index.html'))
  .replaceAll('{{releaseVersion}}', display)
  .replaceAll('{{releaseZip}}', release.downloadUrl);
for (const [lang, text] of Object.entries(locales)) {
  const size = (release.zipBytes / 1e6).toLocaleString(lang, { maximumFractionDigits: 1 });
  text.size = text.size.replace('{size}', size);
  for (const key of ['download', 'title']) text[key] = text[key].replace('{version}', display);
  if (!text.download.includes(display) || !text.title.includes(display) || !text.size.includes(size))
    throw new Error('Release label missing in ' + lang);
}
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

// Flat files share the same relative URLs for the demo, model cache and media.
const languages = Object.keys(locales);
for (const lang of languages) {
  const suffix = lang === 'ru' ? '.ru.md' : '.md';
  Object.assign(locales[lang], {
    url: origin + lang + '.html',
    readme: repo + 'README' + suffix + (lang === 'ru' ? '#что-меняет-контекст' : '#how-context-works'),
    installUrl: repo + 'INSTALL' + suffix,
  });
}
// Version the small modules together so cached scripts cannot replace current
// copy or pair a new demo with an old pack manifest. Model URLs stay stable.
const registry = await prepare(out);
const modules = {
  'app.js': await read('app.js'),
  'demo.js': await read('demo.js'),
  'pickers.js': await read('pickers.js'),
  'engine/index.js': await read('engine/index.js'),
  'engine/packs.js': `export default ${JSON.stringify(registry)};\n`,
  'locales.js': `export default ${JSON.stringify(locales)};\n`,
};
const css = await read('styles.css') + '\n' + await read('pickers.css');
const revision = createHash('sha256').update([...Object.values(modules), css].join('\n')
  .replaceAll('\r\n', '\n')).digest('hex').slice(0, 12);
const links = languages.map(lang => [lang, locales[lang].url]);
const alternates = [...links, ['x-default', origin]]
  .map(([lang, url]) => `<link rel="alternate" hreflang="${lang}" href="${url}">`).join('\n  ');
const sitemap = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${links.map(([, url]) => `  <url><loc>${url}</loc></url>`).join('\n')}
</urlset>
`;

const shell = template.replace('{{icons}}', icons)
  .replace('{{alternates}}', alternates)
  .replace('{{languages}}', languages.map(lang =>
    `<a data-locale="${lang}" lang="${lang}" hreflang="${lang}" href="${lang}.html">${labels[lang]}</a>`
  ).join('\n      '))
  .replaceAll(/{{icon:([a-z-]+)}}/g, (_, id) => {
    if (!icons.includes('id="icon-' + id + '"')) throw new Error('Missing icon ' + id);
    return '<svg class="icon" aria-hidden="true"><use href="#icon-' + id + '"/></svg>';
  });

function page(lang) {
  const values = { ...locales[lang], lang, revision, code: lang.toUpperCase(), image: origin + 'assets/chat.webp' };
  const software = {
    '@context': 'https://schema.org',
    '@type': 'SoftwareApplication',
    '@id': origin + '#software',
    name: 'SAMP Translator',
    softwareVersion: release.version,
    operatingSystem: 'Windows',
    applicationCategory: 'UtilitiesApplication',
    inLanguage: lang,
    url: values.url,
    description: values.tagline,
    image: values.image,
    dateModified: release.dateModified,
    downloadUrl: release.downloadUrl,
    isAccessibleForFree: true,
  };
  function value(key) {
    if (!Object.hasOwn(values, key) || !values[key]) throw new Error('Missing string ' + lang + '.' + key);
    return values[key].replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('"', '&quot;');
  }
  const html = shell
    .replace('{{localeFonts}}', lang === 'ru' ? ['manrope', 'rubik'].map(font =>
      `<link rel="preload" href="assets/${font}-cyrillic.woff2" as="font" type="font/woff2" crossorigin>`
    ).join('\n  ') : '')
    .replace('{{options}}', languages.map(code =>
      `<option value="${code}" lang="${code}"${lang === code ? ' selected' : ''}>${labels[code]}</option>`
    ).join('\n            '))
    .replaceAll(/{{meta:(\w+)}}/g, (_, key) => value(key))
    .replaceAll(/{{(\w+)}}/g, (_, key) => `<span data-t="${key}">${value(key)}</span>`)
    .replaceAll(/data-label="(\w+)"/g, (attr, key) => `${attr} aria-label="${value(key)}"`)
    .replace('{{json:software}}', () => JSON.stringify(software).replaceAll('<', '\\u003c'));
  if (html.includes('{{')) throw new Error('Unresolved placeholder in ' + lang);
  return html;
}

await Promise.all([
  // The language-neutral entry point retains browser selection and legacy ?lang= links.
  writeFile(join(out, 'index.html'), page('en')),
  ...languages.map(lang => writeFile(join(out, lang + '.html'), page(lang))),
  writeFile(join(out, 'sitemap.xml'), sitemap),
  ...Object.entries(modules).map(([name, source]) => writeFile(join(out, name),
    source.replaceAll(/^(import .+ from '\.\/.+\.js)'/gm, `$1?v=${revision}'`))),
  writeFile(join(out, 'styles.css'), css),
  writeFile(join(out, '.nojekyll'), ''),
  cp(join(here, 'assets'), join(out, 'assets'), { recursive: true }),
  ...['models.png', 'connection.png'].map(name => copyFile(join(here, '../docs', name), join(out, name))),
]);
await appendFile(join(out, 'engine/NOTICE.txt'), '\n\nRubik and Manrope\n\n' + await read('assets/fonts.txt'));
console.log('Built ' + out);

if (process.argv.includes('--serve')) {
  const port = Number(process.env.PORT || 4173);
  const types = {
    '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'application/javascript', '.xml': 'application/xml',
    '.webm': 'video/webm', '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp',
    '.wasm': 'application/wasm', '.woff2': 'font/woff2', '.txt': 'text/plain; charset=utf-8', '.ico': 'image/x-icon',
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
