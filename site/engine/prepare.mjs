import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile, copyFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync, gunzipSync, zstdDecompressSync } from 'node:zlib';

const root = fileURLToPath(new URL('../../', import.meta.url));
const cache = join(root, 'target/site-engine/cache');
const languages = ['en', 'ru', 'es', 'de', 'fr'];
const runtime = 'https://cdn.jsdelivr.net/npm/@browsermt/bergamot-translator@0.4.9/worker/';
const attachments = 'https://firefox-settings-attachments.cdn.mozilla.net/';
const worker = {
  'translator-worker.js': '90257af9ee0758983501bdce77ca7ec168cd7360d4689298c20a81b0251d6b62',
  'bergamot-translator-worker.js': '748b2418418a2ffc6e70721aeb10098d8e6fb589ea156b91f4ae8bc3490d8f7a',
  'bergamot-translator-worker.wasm': '95a2b58dd6773bf1b3f345d71f9149928b9f75f4ec9c9064c0b3e42c298671b2',
};

function verify(bytes, digest) {
  if (createHash('sha256').update(bytes).digest('hex') !== digest) {
    throw new Error(`Invalid file, expected SHA-256 ${digest}`);
  }
  return bytes;
}

async function download(url, digest, decode = data => data) {
  for (let attempt = 1; ; attempt++) {
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(120_000) });
      if (!response.ok) throw new Error(`HTTP ${response.status} for ${url}`);
      return verify(decode(Buffer.from(await response.arrayBuffer())), digest);
    } catch (error) {
      if (attempt === 3) throw error;
      console.warn(`Retrying ${url} (${error.message})`);
    }
  }
}

async function cached(name, digest, load, compressed = false) {
  const file = join(cache, name);
  try {
    const bytes = await readFile(file);
    verify(compressed ? gunzipSync(bytes) : bytes, digest);
    return bytes;
  } catch {
    const bytes = await load();
    await writeFile(file, bytes);
    return bytes;
  }
}

// Reuse a verified plugin installation on the developer's machine, if present.
// The web files are gzip streams so browsers can unpack them without a Zstd library.
async function model(pair, name, digest, location) {
  return cached(`${digest}.bin`, digest, async () => {
    let bytes;
    try {
      bytes = verify(await readFile(join(root, 'target/models', pair, name)), digest);
    } catch {
      bytes = await download(attachments + location, digest, zstdDecompressSync);
    }
    return gzipSync(bytes, { level: 3 });
  }, true);
}

export async function prepare(outputDir) {
  const out = join(outputDir, 'engine');
  await mkdir(cache, { recursive: true });
  await mkdir(out, { recursive: true });
  await copyFile(new URL('./index.js', import.meta.url), join(out, 'index.js'));

  let runtimeBytes = 0;
  for (const [name, digest] of Object.entries(worker)) {
    const bytes = await cached(name, digest, () => download(runtime + name, digest));
    runtimeBytes += bytes.length;
    await writeFile(join(out, name), bytes);
  }

  // Use exactly the Firefox packs pinned by the game's CPU backend.
  const records = (await readFile(join(root, 'crates/worker/models.txt'), 'utf8'))
    .trim().split(/\r?\n/).map(line => line.split(/\s+/));
  const packs = {};
  const assets = new Map();
  const sources = new Set();
  for (const lang of languages.slice(1)) {
    for (const pair of [`${lang}-en`, `en-${lang}`]) {
      const pack = {};
      for (const [key, name, digest, version, location] of records) {
        if (key !== pair) continue;
        const type = name.split('.')[0];
        if (!['vocab', 'model'].includes(type) || pack[type] || !location.endsWith('.zst')) {
          throw new Error(`Unsupported Firefox pack format for ${pair}`);
        }
        if (!assets.has(digest)) {
          const bytes = await model(pair, name, digest, location);
          await writeFile(join(out, `${digest}.bin`), bytes);
          assets.set(digest, { digest, size: bytes.length });
        }
        pack[type] = assets.get(digest);
        sources.add(`${name} (v${version})\n${attachments}${location}`);
      }
      if (!pack.vocab || !pack.model) throw new Error(`Missing Firefox pack for ${pair}`);
      packs[pair] = pack;
    }
  }
  await writeFile(join(out, 'packs.js'),
    `export default ${JSON.stringify({ languages, runtimeBytes, packs }, null, 2)};\n`);

  const notices = await readFile(join(root, 'THIRD-PARTY.txt'), 'utf8');
  const license = notices.match(/Mozilla Public License Version 2\.0[\s\S]*?(?=\r?\nCTranslate2 )/);
  if (!license) throw new Error('Missing MPL 2.0 text in THIRD-PARTY.txt');
  await writeFile(join(out, 'NOTICE.txt'), `Bergamot Translator and Firefox Translations models (MPL 2.0)

@browsermt/bergamot-translator 0.4.9
Unmodified JS worker and WASM from ${runtime}
Source: https://github.com/browsermt/bergamot-translator/tree/8cc5d0495479c9ec56eafafd6bcd7fb5b929ca98
WASM build: https://github.com/browsermt/bergamot-translator/tree/4917c11

Mozilla Firefox Translations
https://github.com/mozilla/translations
Unmodified model and vocabulary files repackaged with gzip from these sources:

${[...sources].join('\n\n')}

${license[0]}`);
}
