import { setupPickers } from './pickers.js';
import strings from './locales.js';
import { localizeDemo } from './demo.js';

const $ = id => document.getElementById(id);
const motion = matchMedia('(prefers-reduced-motion: reduce)');
function pageLanguage() {
  const url = new URL(location.href);
  const page = Object.keys(strings).find(lang => url.pathname.endsWith('/' + lang + '.html'));
  if (page) return page;
  const locale = url.searchParams.get('lang') || navigator.language || 'en';
  return locale.split(/[-_]/, 1)[0].toLowerCase();
}

function localize(language) {
  const lang = Object.hasOwn(strings, language) ? language : 'en';
  const t = strings[lang];
  const software = $('software');
  if (software && document.documentElement.lang !== lang) {
    const data = JSON.parse(software.textContent);
    software.textContent = JSON.stringify({ ...data, inLanguage: lang, url: t.url, description: t.tagline });
  }
  document.documentElement.lang = lang;
  document.title = t.title;
  document.querySelector('meta[name=description]').content = t.tagline;
  document.querySelector('link[rel=canonical]').href = t.url;
  document.querySelector('meta[property="og:url"]').content = t.url;
  document.querySelector('meta[property="og:title"]').content = t.title;
  document.querySelector('meta[property="og:description"]').content = t.tagline;
  document.querySelector('meta[property="og:image:alt"]').content = t.previewAlt;
  document.querySelector('[data-guide=install]').href = t.installUrl;
  document.querySelector('[data-guide=readme]').href = t.readme;
  for (const link of document.querySelectorAll('[data-locale]')) {
    if (link.dataset.locale === lang) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  }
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
function selectLanguage(lang) {
  const next = new URL(location.href);
  next.pathname = new URL(strings[lang].url).pathname;
  next.searchParams.delete('lang');
  history.replaceState(null, '', next);
  localize(lang);
}
$('locale').onchange = event => selectLanguage(event.target.value);
for (const link of document.querySelectorAll('[data-locale]')) {
  link.onclick = event => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || event.button) return;
    event.preventDefault();
    selectLanguage(link.dataset.locale);
  };
}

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

// Start small preview downloads just ahead of scrolling, including hidden tabs.
function nearby(element, load) {
  const observer = new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) return;
    observer.disconnect();
    load();
  }, { rootMargin: '500px' });
  observer.observe(element);
}

const chat = $('chat');
const poster = new Image();
const expandPreview = document.querySelector('.expand');
let visible = false;
let current = chat;
function previewStatus() {
  const image = current === chat ? poster : current;
  const ready = image.naturalWidth > 0 || (current === chat && chat.readyState >= 2);
  const failed = image.src && image.complete && !ready;
  $('media-status').hidden = ready;
  $('media-loading').hidden = !!failed;
  $('media-failed').hidden = $('media-retry').hidden = !failed;
  expandPreview.hidden = !ready;
}
function loadPreview(element, retry = false) {
  const image = element === chat ? poster : element;
  if (image.src && !retry) return;
  image.onload = image.onerror = previewStatus;
  image.src = (element.dataset.poster || element.dataset.src) + (retry ? '?retry=' + Date.now() : '');
  if (element === chat) chat.poster = image.src;
  previewStatus();
}
nearby($('preview'), () => [chat, $('models'), $('connection')].forEach(item => loadPreview(item)));
chat.onloadeddata = chat.onerror = previewStatus;
$('media-retry').onclick = () => {
  loadPreview(current, true);
  if (current === chat && chat.error) {
    chat.load();
    playback();
  }
};
previewStatus();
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
    loadPreview(current);
    previewStatus();
    playback();
  };
}

const zoom = $('zoom');
expandPreview.onclick = () => {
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
new ResizeObserver(centerDivider).observe(frame);
let sceneId = 0;
const chapters = document.querySelectorAll('[data-chapter]');
for (const chapter of chapters) {
  chapter.onclick = async () => {
    const id = ++sceneId;
    const key = chapter.dataset.chapter;
    $('scenario').hidden = true;
    if (frame.dataset.scene === key && $('before').naturalWidth) return;
    $('pair-loading').hidden = !!$('before').naturalWidth;
    const pair = ['ru', 'en'].map(lang => {
      const img = new Image();
      img.src = 'assets/arizona/' + key + '-' + lang + '.webp';
      img.alt = '';
      return img;
    });
    try { await Promise.all(pair.map(img => img.decode())); }
    catch {
      if (sceneId === id) {
        $('pair-loading').hidden = true;
        $('scenario').hidden = false;
      }
      return;
    }
    if (sceneId !== id) return;
    $('pair-loading').hidden = true;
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
nearby(frame, () => { if (!sceneId) chapters[0].onclick(); });

const cover = document.querySelector('.hero');
const art = document.querySelector('.mural');
cover.addEventListener('pointermove', event => {
  if (motion.matches || event.pointerType !== 'mouse') return;
  const offset = (event.clientX / cover.clientWidth - .5) * 12;
  art.style.transform = 'translateX(' + offset + 'px)';
});
cover.addEventListener('pointerleave', () => { art.style.transform = ''; });
