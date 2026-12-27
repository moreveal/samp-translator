import { languages, downloadSize, translate, translateIncoming, releaseOutgoing } from './engine/index.js';

// Source messages for each server. Russian lines are public chat excerpts.
// The other conversations, names, slots and timestamps are illustrative.
const samples = {
  ru: ['я даж не знал', 'а я не помню', 'ща найду'],
  en: ['Are you still at the station?', 'Yeah, by the entrance.', 'I can see your car.'],
  es: ['¿Dónde estás?', 'Estoy en el hospital.', 'Voy a salir ahora.'],
  de: ['Wo ist dein Auto?', 'Es steht hinter dem Haus.', 'Ich hole die Schlüssel.'],
  fr: ['Tu es déjà au port ?', 'Je suis sur le pont.', 'J’arrive dans deux minutes.'],
};
const authors = ['Leo_Rivera[37]', 'Zack_Cole[12]', 'Zack_Cole[12]'];
const colors = ['#7cd6ff', '#ffd166', '#8ef393', '#c6a3ff'];
const $ = id => document.getElementById(id);
const input = $('message');
const from = $('from');
const to = $('to');
const result = $('result');
const progress = document.querySelector('.progress');
const power = $('switch');
let t, player, server, request, final, timer, editing, pending;
let enabled = true;
let followLocale = true;
let inView = false;
let inbox;
const histories = new Map(languages.map(lang => [lang, []]));
const ready = new Set();
const sceneStart = performance.now();
const supported = window.isSecureContext && window.Worker && window.WebAssembly &&
  window.DecompressionStream && AbortSignal.any && AbortSignal.timeout;

function appendMessage(name, text, time, index, original, lang, originalLang) {
  const row = document.createElement(original ? 'button' : 'div');
  row.className = index === 3 ? 'message' : 'message excerpt';
  const clock = document.createElement('time');
  clock.textContent = '[' + time + '] ';
  const author = document.createElement('strong');
  author.textContent = name;
  row.style.setProperty('--user', colors[index]);
  const line = document.createElement('span');
  line.lang = lang;
  line.textContent = text;
  row.append(clock, author, ': ', line);
  if (original) {
    row.dataset.original = original;
    row.setAttribute('aria-description', t.original + ' · ' + original);
    const reveal = open => {
      if (open) {
        hideOriginals();
        const tip = $('original');
        tip.lastElementChild.lang = originalLang;
        tip.lastElementChild.textContent = original;
        tip.style.setProperty('--top', row.offsetTop + 'px');
        tip.style.setProperty('--right', $('messages').offsetWidth + 'px');
        tip.hidden = false;
      } else if (row.getAttribute('aria-expanded') === 'true') $('original').hidden = true;
      row.setAttribute('aria-expanded', open);
    };
    reveal(false);
    row.onpointerenter = event => { if (event.pointerType === 'mouse') reveal(true); };
    row.onpointerleave = event => { if (event.pointerType === 'mouse') reveal(false); };
    row.onfocus = () => { if (row.matches(':focus-visible')) reveal(true); };
    row.onblur = () => { if (!row.matches(':hover')) reveal(false); };
    row.onclick = event => {
      if (event.pointerType !== 'mouse') reveal(row.getAttribute('aria-expanded') !== 'true');
    };
  }
  $('messages').append(row);
}

function hideOriginals() {
  $('original').hidden = true;
  for (const row of $('messages').querySelectorAll('[aria-expanded=true]')) row.setAttribute('aria-expanded', 'false');
}
window.addEventListener('resize', hideOriginals);
document.addEventListener('click', event => {
  if (!event.target.closest('.message[data-original]')) hideOriginals();
});
document.addEventListener('keydown', event => { if (event.key === 'Escape') hideOriginals(); });

function showChat() {
  hideOriginals();
  $('messages').replaceChildren();
  const translated = enabled && inbox.lines;
  const history = histories.get(server);
  $('messages').dataset.phase = enabled ? inbox.phase : 'off';
  for (let i = Math.min(history.length, 2); i < authors.length; i++) {
    const original = samples[server][i];
    appendMessage(authors[i], translated ? translated[i] : original, '19:42:0' + (i * 3 + 1),
      i === 2 ? 1 : i, translated && original, translated ? player : server, server);
  }
  for (const { text, time, original, lang, originalLang } of history) appendMessage(t.you, text, time, 3, original, lang, originalLang);
}

// Keep the server originals visible during the first download and on errors.
// Changing direction or disabling translation invalidates the entire batch.
async function receive() {
  if (!supported || !enabled || inbox.phase !== 'idle') return;
  const batch = inbox;
  const controller = new AbortController();
  batch.controller = controller;
  batch.phase = 'loading';
  $('messages').dataset.phase = 'loading';
  pairInfo();
  try {
    const lines = await translateIncoming(samples[server], server, player, {
      signal: controller.signal,
      onProgress({ phase, total, loaded }) {
        batch.phase = phase;
        batch.percent = Math.floor(100 * loaded / (total || 1));
        pairInfo();
      },
    });
    if (controller.signal.aborted) return;
    batch.lines = lines;
    batch.phase = 'ready';
    ready.add(server + player);
  } catch {
    if (controller.signal.aborted) return;
    batch.phase = 'error';
  }
  batch.controller = null;
  showChat();
  pairInfo();
}

function syncInbox() {
  const key = server + player;
  if (inbox?.key !== key || (!enabled && !inbox.lines)) {
    inbox?.controller?.abort();
    inbox = { key, phase: 'idle', percent: 0 };
  }
  showChat();
  pairInfo();
  if (inView) receive();
}

new IntersectionObserver(([entry]) => {
  inView = entry.isIntersecting;
  if (inView) receive();
}).observe($('messages'));

$('retry-chat').onclick = () => {
  inbox.phase = 'idle';
  inbox.percent = 0;
  receive();
};

function show(phase, text) {
  $('draft').dataset.phase = phase;
  result.textContent = text;
  $('edit').hidden = phase !== 'ready';
  $('retry').hidden = phase !== 'error';
  $('cancel').hidden = phase !== 'edit';
  progress.hidden = phase !== 'loading';
  $('shortcuts').hidden = !['ready', 'idle', 'edit', 'translating', 'loading'].includes(phase);
  $('send').disabled = !input.value.trim() || pending || phase === 'unsupported';
  $('sample').hidden = !!input.value || !!editing || !enabled || !supported;
}

function shortcuts() {
  const labels = editing ? [['Enter', t.sendEdits], ['Esc', t.cancel]] : [['Enter', t.enter], ['Alt + Enter', t.alt]];
  $('shortcuts').replaceChildren(...labels.map(([key, action]) => {
    const span = document.createElement('span');
    const kbd = document.createElement('kbd');
    kbd.textContent = key;
    span.append(kbd, ' ' + action);
    return span;
  }));
}

function pairInfo() {
  $('retry-chat').hidden = !enabled || inbox.phase !== 'error';
  if (enabled && ['loading', 'translating', 'error'].includes(inbox.phase)) {
    const state = inbox.phase === 'loading' ? t.loading + ' ' + inbox.percent + '%'
      : inbox.phase === 'error' ? t.chatFailed : t.translating;
    $('size').textContent = t.chat + ' · ' + state;
    return;
  }
  const amount = Math.ceil(downloadSize(player, server) / 1e6);
  $('size').textContent = ready.has(player + server) ? 'Firefox Translations' : t.firstRun + ' ' + amount + ' ' + t.units;
}

function update(delay = 280) {
  clearTimeout(timer);
  request?.abort();
  request = null;
  final = null;
  pending = false;
  shortcuts();
  const text = input.value;
  if (!enabled) return show('off', t.off);
  if (editing) return show('edit', t.original + ' · ' + editing);
  if (text.startsWith('/')) return show('command', t.unchanged);
  if (!supported) return show('unsupported', t.unsupported);
  if (!text.trim()) return show('idle', t.start);
  show('translating', t.translating);
  const controller = new AbortController();
  request = controller;
  const signal = controller.signal;
  timer = setTimeout(async () => {
    try {
      const translation = await translate(text, player, server, {
        signal,
        onProgress({ phase, total, loaded }) {
          const pct = Math.floor(100 * loaded / (total || 1));
          const label = phase === 'loading' ? t.loading + ' ' + pct + '%' : t.translating;
          progress.style.width = pct + '%';
          show(phase, pending ? t.pending + ' ' + label : label);
        },
      });
      if (signal.aborted) return;
      if (!translation.trim()) throw new Error('Empty draft');
      ready.add(player + server);
      pairInfo();
      final = translation;
      if (pending) send(false);
      else show('ready', final);
    } catch {
      if (signal.aborted) return;
      pending = false;
      request = null;
      show('error', t.failed);
    }
  }, delay);
}

function send(unchanged) {
  if (!input.value.trim()) return;
  const raw = unchanged || !enabled || editing || input.value.startsWith('/');
  if (!raw && !final) {
    if (!supported || pending) return;
    if (!request) update(0);
    pending = true;
    if ($('draft').dataset.phase === 'loading') show('loading', t.pending + ' ' + result.textContent);
    else show('translating', t.pending);
    return;
  }
  const text = raw ? input.value : final;
  const original = editing || (!raw ? input.value : null);
  const time = new Date(Date.UTC(2000, 0, 1, 19, 42, 8) + performance.now() - sceneStart).toISOString().slice(11, 19);
  const history = histories.get(server);
  history.push({ text, time, original, lang: original ? server : player, originalLang: player });
  if (history.length > 3) history.shift();
  showChat();
  editing = null;
  input.value = '';
  update();
  input.focus({ preventScroll: true });
}

function syncPair() {
  from.value = player;
  to.value = server;
  for (const picker of [from, to]) {
    const label = picker.parentElement;
    label.querySelector('.flag').className = 'flag ' + picker.value;
    label.querySelector('.lang-name').textContent = picker.selectedOptions[0].text;
  }
  input.lang = player;
  syncInbox();
}

function changePair(a, b) {
  followLocale = false;
  releaseOutgoing();
  if (editing) input.value = editing;
  else if (a === server && b === player && final) input.value = final;
  editing = null;
  player = a;
  server = b;
  syncPair();
  update();
}

export function localizeDemo(lang, copy) {
  t = copy;
  // The defaults follow the page until the player picks a pair or starts a draft.
  if (!player || (followLocale && !input.value && !editing && player !== lang)) {
    releaseOutgoing();
    player = lang;
    server = lang === 'ru' ? 'en' : 'ru';
  }
  const names = new Intl.DisplayNames(lang, { type: 'language' });
  for (const picker of [from, to]) {
    picker.replaceChildren(...languages.map(code => {
      const label = names.of(code);
      return new Option(label[0].toLocaleUpperCase(lang) + label.slice(1), code);
    }));
  }
  syncPair();
  input.placeholder = t.input;
  input.setAttribute('aria-label', t.input);
  const phase = $('draft').dataset.phase;
  if (phase === 'error') show('error', t.failed);
  else if (phase === 'loading') show('loading', (pending ? t.pending + ' ' : '') + t.loading + ' ' + progress.style.width);
  else if (phase === 'translating') show('translating', pending ? t.pending : t.translating);
  else if (phase !== 'ready') update();
  shortcuts();
}

from.onchange = () => changePair(from.value, from.value === server ? player : server);
to.onchange = () => changePair(to.value === player ? server : player, to.value);
$('swap').onclick = () => {
  $('swap').classList.toggle('flipped');
  changePair(server, player);
};
power.onclick = () => {
  enabled = !enabled;
  if (!enabled) releaseOutgoing();
  power.setAttribute('aria-checked', enabled);
  if (editing) input.value = editing;
  editing = null;
  syncInbox();
  update();
};
let nextSample = 0;
$('sample').onclick = () => {
  if (input.value || editing) return;
  input.value = samples[player][nextSample++ % samples[player].length];
  input.focus({ preventScroll: true });
  update(0);
};
$('retry').onclick = () => update(0);
$('edit').onclick = () => {
  if (!final) return;
  editing = input.value;
  input.value = final;
  input.focus({ preventScroll: true });
  update();
};
$('cancel').onclick = () => {
  if (!editing) return;
  input.value = editing;
  editing = null;
  input.focus({ preventScroll: true });
  update(0);
};
input.oninput = () => update();
input.onkeydown = event => {
  if (event.isComposing) return;
  if (event.key === 'Enter') {
    event.preventDefault();
    if (!event.repeat) send(event.altKey);
  }
  if (event.key === 'Escape' && editing) $('cancel').click();
};
$('composer').onsubmit = event => {
  event.preventDefault();
  send(false);
};
