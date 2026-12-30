import registry from './packs.js';

export const languages = Object.freeze(registry.languages);
const asset = name => new URL(name, import.meta.url);

function route(from, to) {
  if (!languages.includes(from) || !languages.includes(to)) throw new RangeError('Unsupported language');
  if (from === to) return [];
  return from === 'en' || to === 'en' ? [{ from, to }] : [{ from, to: 'en' }, { from: 'en', to }];
}

const packFor = ({ from, to }) => registry.packs[`${from}-${to}`];
const packSize = pairs => pairs.reduce((sum, pair) => {
  const { model, vocab } = packFor(pair);
  return sum + model.size + vocab.size;
}, 0);

export function downloadSize(from, to) {
  const pairs = route(from, to);
  return pairs.length ? registry.runtimeBytes + packSize(pairs) : 0;
}

// Some browsers skip the HTTP cache for files this large. Cache only verified
// model assets, never input or translations. Private windows may deny storage.
async function openCache() {
  try {
    const cache = await caches.open(`samp-translator:${asset('.')}`);
    const files = Object.values(registry.packs).flatMap(pack => [pack.model, pack.vocab]);
    const keep = new Set(files.map(file => asset(`${file.digest}.bin`).href));
    for (const key of await cache.keys()) {
      if (!keep.has(key.url)) await cache.delete(key);
    }
    return cache;
  } catch {
    return null;
  }
}

let storage;

// Bypass a damaged cache entry once, then let the player retry explicitly.
async function unpack({ digest, size }, signal, progress) {
  const url = asset(`${digest}.bin`);
  const store = await (storage ??= openCache());
  for (const cache of ['force-cache', 'reload']) {
    let received = 0;
    // Slow connections can take minutes per pack. Only time out a stalled transfer.
    const stalled = new AbortController();
    let timer;
    const resetTimeout = () => {
      clearTimeout(timer);
      timer = setTimeout(() => stalled.abort(), 120_000);
    };
    try {
      const saved = cache === 'force-cache' && await store?.match(url);
      if (!saved) resetTimeout();
      const response = saved || await fetch(url, {
        signal: AbortSignal.any([signal, stalled.signal]),
        cache,
      });
      if (!response.ok) throw new Error(`Model download failed (HTTP ${response.status})`);
      const copy = store && !saved && response.clone();
      const stream = response.body.pipeThrough(new TransformStream({
        transform(chunk, controller) {
          signal.throwIfAborted();
          if (!saved && chunk.length) resetTimeout();
          received += chunk.length;
          if (received > size) throw new Error('Model file exceeds expected size');
          progress(chunk.length);
          controller.enqueue(chunk);
        },
      })).pipeThrough(new DecompressionStream('gzip'));
      const buffer = await new Response(stream).arrayBuffer();
      const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', buffer));
      if (Array.from(hash, byte => byte.toString(16).padStart(2, '0')).join('') !== digest) {
        throw new Error('Damaged language pack');
      }
      if (copy) await store.put(url, copy).catch(() => {});
      return buffer;
    } catch (error) {
      if (cache === 'reload' || signal.aborted) throw error;
      progress(-received);
    } finally {
      clearTimeout(timer);
    }
  }
}

// Keep the draft model warm while typing. The reverse route exists only
// while a batch of incoming chat lines is being translated.
let outgoing;
let incoming;

class Session {
  controller = new AbortController();
  worker = new Worker(asset('translator-worker.js'));
  pending = new Map();
  listeners = new Set();
  nextId = 1;
  loaded = 0;

  constructor(key, pairs) {
    this.key = key;
    this.pairs = pairs;
    this.total = packSize(pairs);
    this.worker.onmessage = ({ data: { id, result, error } }) => {
      const call = this.pending.get(id);
      if (!call) return;
      if (error) return this.stop(new Error('Bergamot could not process this request'));
      clearTimeout(call.timer);
      this.pending.delete(id);
      call.resolve(result);
    };
    this.worker.onerror = () => this.stop(new Error('Bergamot worker failed to load'));
    this.ready = this.load().catch(error => {
      this.stop(error);
      throw error;
    });
  }

  stop(error = new DOMException('Language pair changed', 'AbortError')) {
    if (this.controller.signal.aborted) return;
    if (this === outgoing) outgoing = null;
    if (this === incoming?.session) incoming = null;
    this.controller.abort(error);
    this.worker.terminate();
    for (const { reject, timer } of this.pending.values()) {
      clearTimeout(timer);
      reject(error);
    }
    this.pending.clear();
  }

  // The unmodified browsermt worker accepts numbered RPCs. Transfer the
  // buffers instead of retaining a second copy of every model in the UI.
  call(name, args, transfer = []) {
    this.controller.signal.throwIfAborted();
    return new Promise((resolve, reject) => {
      const id = this.nextId++;
      // Initialization downloads the WASM runtime alongside the first pack.
      const timeout = name === 'initialize' ? 120_000 : 60_000;
      const timer = setTimeout(() => this.stop(new Error('Translation timed out')), timeout);
      this.pending.set(id, { resolve, reject, timer });
      this.worker.postMessage({ id, name, args }, transfer);
    });
  }

  async load() {
    const report = delta => {
      this.loaded += delta;
      for (const listener of this.listeners) listener(this.progress());
    };
    const read = file => unpack(file, this.controller.signal, report);
    const initialized = this.call('initialize', [{}]);
    for (const pair of this.pairs) {
      const pack = packFor(pair);
      const [model, vocab] = await Promise.all([read(pack.model), read(pack.vocab), initialized]);
      // Firefox 3.x ships a shared vocabulary and no lexical shortlist.
      const data = { model, vocabs: [vocab], shortlist: new ArrayBuffer(0) };
      await this.call('loadTranslationModel', [pair, data], [model, vocab]);
    }
    this.initialized = true;
  }

  progress() {
    return { phase: this.initialized ? 'translating' : 'loading', loaded: this.loaded, total: this.total };
  }
}

async function run(session, lines, { signal: caller, onProgress } = {}) {
  const signal = caller
    ? AbortSignal.any([caller, session.controller.signal])
    : session.controller.signal;
  const notify = status => { if (!signal.aborted) onProgress?.(status); };
  let cancel;
  const cancelled = new Promise((_, reject) => {
    cancel = () => reject(signal.reason);
    signal.addEventListener('abort', cancel, { once: true });
  });
  session.listeners.add(notify);
  try {
    if (!session.initialized) notify(session.progress());
    await Promise.race([session.ready, cancelled]);
    signal.throwIfAborted();
    notify(session.progress());
    const texts = lines.filter(text => text.trim()).map(text => ({ text, html: false, qualityScores: false }));
    const response = session.call('translate', [{ models: session.pairs, texts }]);
    const results = await Promise.race([response, cancelled]);
    signal.throwIfAborted();
    if (results.length !== texts.length || results.some(result => !result.target.text.trim())) {
      throw new Error('Incomplete translation');
    }
    let i = 0;
    return lines.map(line => line.trim() ? results[i++].target.text : line);
  } finally {
    signal.removeEventListener('abort', cancel);
    session.listeners.delete(notify);
  }
}

export function releaseOutgoing() {
  outgoing?.stop();
}

// Cancelling a draft must not restart a large transfer on every keystroke.
export async function translate(text, from, to, options = {}) {
  options.signal?.throwIfAborted();
  const pairs = route(from, to);
  if (!pairs.length || !text.trim()) return text;
  const key = `${from}-${to}`;
  if (outgoing?.key !== key) {
    releaseOutgoing();
    outgoing = new Session(key, pairs);
  }
  const [result] = await run(outgoing, [text], options);
  return result;
}

// A late cleanup from the previous request must not stop its replacement.
export function releaseIncoming(signal) {
  if (!signal || signal === incoming?.signal) incoming?.session.stop();
}

export async function translateIncoming(texts, from, to, options = {}) {
  const { signal } = options;
  signal?.throwIfAborted();
  const pairs = route(from, to);
  releaseIncoming();
  if (!pairs.length || !texts.some(text => text.trim())) return texts.slice();
  const session = new Session(`${from}-${to}`, pairs);
  incoming = { session, signal };
  try {
    return await run(session, texts, options);
  } finally {
    // Terminating the worker also frees both WASM models for a pivot route.
    session.stop();
  }
}
