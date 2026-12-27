import { setupPickers } from './pickers.js';
import strings from './locales.js';
import { localizeDemo } from './demo.js';

const $ = id => document.getElementById(id);
const motion = matchMedia('(prefers-reduced-motion: reduce)');
function pageLanguage() {
  const explicit = new URL(location.href).searchParams.get('lang');
  const locale = explicit || navigator.language || navigator.languages?.[0] || 'en';
  return locale.split(/[-_]/, 1)[0].toLowerCase();
}

function localize(language) {
  const lang = Object.hasOwn(strings, language) ? language : 'en';
  const t = strings[lang];
  document.documentElement.lang = lang;
  document.querySelector('meta[name=description]').content = t.tagline;
  $('locale').value = lang;
  $('lang').textContent = lang.toUpperCase();
  document.querySelectorAll('[data-t]').forEach(node => node.textContent = t[node.dataset.t]);
  document.querySelectorAll('[data-label]').forEach(node => {
    node.setAttribute('aria-label', t[node.dataset.label]);
    if (!node.matches('#compare, [role=combobox]')) node.title = t[node.dataset.label];
  });
  localizeDemo(lang, t);
}

localize(pageLanguage());
window.addEventListener('languagechange', () => localize(pageLanguage()));
setupPickers();
$('locale').onchange = event => {
  const lang = event.target.value;
  localize(lang);
  const next = new URL(location.href);
  next.searchParams.set('lang', lang);
  history.replaceState(null, '', next);
};

const menu = $('menu');
$('features').querySelector('a').onclick = () => { $('compatibility').open = true; };
if (location.hash === '#compatibility') $('compatibility').open = true;
function toggle(open) {
  menu.setAttribute('aria-expanded', open);
  $('nav').classList.toggle('open', open);
}
menu.onclick = () => toggle(menu.getAttribute('aria-expanded') !== 'true');
document.addEventListener('click', event => { if (!menu.contains(event.target)) toggle(false); });
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
    toggle(false);
    menu.focus();
  }
});

const chat = $('chat');
let visible = false;
let current = chat;
function playback() {
  if (visible && !motion.matches && current === chat) {
    chat.play().catch(() => { chat.controls = true; });
  } else {
    chat.pause();
    chat.controls = motion.matches;
  }
}
new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting;
  if (visible && motion.matches) chat.preload = 'metadata';
  playback();
}).observe($('preview'));
motion.addEventListener('change', playback);

const choices = document.querySelectorAll('[data-preview]');
for (const choice of choices) {
  choice.onclick = () => {
    const expand = choice.getAttribute('aria-expanded') !== 'true';
    for (const other of choices) {
      other.setAttribute('aria-expanded', expand && other === choice);
      $(other.getAttribute('aria-controls')).hidden = !expand || other !== choice;
    }
    if (!expand) return;
    current.hidden = true;
    current = $(choice.dataset.preview);
    current.hidden = false;
    playback();
  };
}

const zoom = $('zoom');
document.querySelector('.expand').onclick = () => {
  const preview = current.cloneNode();
  preview.removeAttribute('id');
  if (current === chat) {
    chat.pause();
    preview.controls = true;
    preview.muted = true;
    preview.currentTime = chat.currentTime;
    preview.autoplay = !motion.matches;
  }
  zoom.append(preview);
  zoom.showModal();
};
zoom.onclick = event => { if (event.target === zoom || event.target.closest('.close')) zoom.close(); };
zoom.onclose = () => {
  zoom.lastElementChild.remove();
  playback();
};

const slider = $('compare');
const frame = slider.parentElement;
// Start on the separator between two rows in the source image, at any scale.
let untouched = true;
function divide() {
  frame.style.setProperty('--pos', slider.value + '%');
  const percent = Math.round(slider.valueAsNumber);
  slider.setAttribute('aria-valuetext', 'RU ' + percent + '%, EN ' + (100 - percent) + '%');
}
function centerDivider() {
  if (!untouched || !$('before').naturalHeight) return;
  const row = frame.dataset.scene === 'elevator' ? 143 : 185;
  const bounds = frame.getBoundingClientRect();
  const img = $('before').getBoundingClientRect();
  slider.value = 100 * (img.top - bounds.top + img.height * row / $('before').naturalHeight) / bounds.height;
  divide();
}
slider.oninput = () => { untouched = false; divide(); };
$('before').onload = centerDivider;
new ResizeObserver(centerDivider).observe(frame);
centerDivider();
let sceneId = 0;
const chapters = document.querySelectorAll('[data-chapter]');
for (const chapter of chapters) {
  chapter.onclick = async () => {
    const id = ++sceneId;
    const key = chapter.dataset.chapter;
    $('scenario').hidden = true;
    if (frame.dataset.scene === key) return;
    const pair = ['ru', 'en'].map(lang => {
      const img = new Image();
      img.src = 'assets/arizona/' + key + '-' + lang + '.webp';
      img.alt = '';
      return img;
    });
    try { await Promise.all(pair.map(img => img.decode())); }
    catch {
      if (sceneId === id) $('scenario').hidden = false;
      return;
    }
    if (sceneId !== id) return;
    for (const other of chapters) other.setAttribute('aria-pressed', other === chapter);
    frame.dataset.scene = key;
    // Replace both decoded images in the same frame.
    for (const [i, name] of ['before', 'after'].entries()) {
      pair[i].id = name;
      $(name).replaceWith(pair[i]);
    }
    untouched = true;
    centerDivider();
    if (!motion.matches) frame.animate([{ opacity: .7 }, { opacity: 1 }], { duration: 230 });
  };
}

const cover = document.querySelector('.hero');
const art = document.querySelector('.mural');
cover.addEventListener('pointermove', event => {
  if (motion.matches || event.pointerType !== 'mouse') return;
  const offset = (event.clientX / cover.clientWidth - .5) * 12;
  art.style.transform = 'translateX(' + offset + 'px)';
});
cover.addEventListener('pointerleave', () => { art.style.transform = ''; });
