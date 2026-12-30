import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { Worker, isMainThread, workerData } from 'node:worker_threads';
import { gunzipSync } from 'node:zlib';

// Russian lines are public chat excerpts. The other conversations are illustrative.
export const samples = {
  ru: ['я даж не знал', 'а я не помню', 'ща найду'],
  en: ['Are you still at the station?', 'Yeah, by the entrance.', 'I can see your car.'],
  es: ['¿Dónde estás?', 'Estoy en el hospital.', 'Voy a salir ahora.'],
  de: ['Wo ist dein Auto?', 'Es steht hinter dem Haus.', 'Ich hole die Schlüssel.'],
  fr: ['Tu es déjà au port ?', 'Je suis sur le pont.', 'J’arrive dans deux minutes.'],
};

if (!isMainThread) {
  await import(pathToFileURL(workerData));
  // The upstream Node loader reads URL.pathname, which breaks Windows drive letters.
  self.fetch = async url => new Response(await readFile(url), {
    headers: { 'Content-Type': 'application/wasm' },
  });
}

// Precompute only the fixed incoming lines with the same verified worker and
// language packs used for live drafts. A failed translation stops publication.
export async function examples(dir, languages, packs) {
  const translations = {};
  for (const from of languages) {
    for (const to of languages) {
      if (from === to) continue;
      translations[from + '-' + to] = await translateBatch(dir, packs, from, to);
    }
  }
  return translations;
}

// Keep at most two models in WASM memory, just as in the browser.
async function translateBatch(dir, packs, from, to) {
  const worker = new Worker(new URL(import.meta.url), { workerData: join(dir, 'translator-worker.js') });
  let id = 0;
  async function call(name, ...args) {
    worker.postMessage({ id: ++id, name, args });
    const [reply] = await once(worker, 'message', { signal: AbortSignal.timeout(60_000) });
    if (reply.id !== id || reply.error) throw new Error(reply.error?.message || 'Unexpected worker reply');
    return reply.result;
  }
  async function read(file) {
    const data = gunzipSync(await readFile(join(dir, file.digest + '.bin')));
    return data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength);
  }
  try {
    await call('initialize', {});
    const models = from === 'en' || to === 'en' ? [{ from, to }] : [{ from, to: 'en' }, { from: 'en', to }];
    for (const pair of models) {
      const pack = packs[pair.from + '-' + pair.to];
      await call('loadTranslationModel', pair, {
        model: await read(pack.model), vocabs: [await read(pack.vocab)], shortlist: new ArrayBuffer(0),
      });
    }
    const texts = samples[from].map(text => ({ text, html: false, qualityScores: false }));
    const results = await call('translate', { models, texts });
    if (results.length !== texts.length || results.some(row => !row.target.text.trim())) {
      throw new Error(`Incomplete demo translation: ${from}-${to}`);
    }
    return results.map(row => row.target.text);
  } finally {
    await worker.terminate();
  }
}
