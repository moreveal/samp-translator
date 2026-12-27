// Keep the site's selects as the source of truth. Their labels, options and
// values can all change when switching locales or swapping the language pair.
export function setupPickers() {
  const list = document.createElement('div');
  list.id = 'language-options';
  list.className = 'language-options';
  list.setAttribute('role', 'listbox');
  list.hidden = true;
  document.body.append(list);

  let anchor, select, active;
  function close() {
    if (!anchor) return;
    anchor.setAttribute('aria-expanded', 'false');
    anchor.removeAttribute('aria-activedescendant');
    list.hidden = true;
    anchor = null;
  }

  function highlight(index) {
    active?.classList.remove('focused');
    active = list.children[index];
    active.classList.add('focused');
    anchor.setAttribute('aria-activedescendant', active.id);
    const top = active.offsetTop - list.scrollTop;
    if (top < 0) list.scrollTop += top;
    else if (top + active.offsetHeight > list.clientHeight) {
      list.scrollTop += top + active.offsetHeight - list.clientHeight;
    }
  }

  function position() {
    if (!anchor) return;
    const box = anchor.getBoundingClientRect();
    const viewport = window.visualViewport;
    const x = viewport?.offsetLeft || 0;
    const y = viewport?.offsetTop || 0;
    const right = x + (viewport?.width || document.documentElement.clientWidth);
    const bottom = y + (viewport?.height || innerHeight);
    if (box.bottom < y || box.top > bottom) return close();
    const minWidth = select.id === 'locale' ? 184 : 172;
    list.style.width = Math.min(right - x - 16, Math.max(box.width, minWidth)) + 'px';
    const left = select.id === 'from' ? box.left : box.right - list.offsetWidth;
    list.style.left = Math.max(x + 8, Math.min(left, right - list.offsetWidth - 8)) + 'px';
    const below = bottom - box.bottom - 16;
    const above = box.top - y - 16;
    const flip = below < list.scrollHeight + 2 && above > below;
    list.style.maxHeight = Math.max(0, flip ? above : below) + 'px';
    list.style.top = (flip ? box.top - list.offsetHeight - 8 : box.bottom + 8) + 'px';
    list.style.transformOrigin = flip ? 'bottom' : 'top';
  }

  function open(control, field) {
    close();
    anchor = control;
    select = field;
    list.dataset.kind = select.id === 'locale' ? 'site' : 'demo';
    list.replaceChildren(...Array.from(select.options, option => {
      const item = document.createElement('div');
      item.id = 'language-' + option.value;
      item.setAttribute('role', 'option');
      item.setAttribute('aria-selected', option.selected);
      if (option.lang) item.lang = option.lang;
      const marker = document.createElement('span');
      marker.setAttribute('aria-hidden', 'true');
      if (select.id === 'locale') {
        marker.className = 'language-code';
        marker.textContent = option.value.toUpperCase();
      } else {
        marker.className = 'flag ' + option.value;
      }
      item.append(marker, option.text);
      item.onclick = () => choose(option.index);
      return item;
    }));
    list.setAttribute('aria-label', select.getAttribute('aria-label'));
    anchor.setAttribute('aria-expanded', 'true');
    list.hidden = false;
    position();
    if (anchor) highlight(select.selectedIndex);
  }

  function choose(index) {
    anchor.focus({ preventScroll: true });
    close();
    if (select.selectedIndex === index) return;
    select.selectedIndex = index;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  }

  for (const field of document.querySelectorAll('.locale select, .picker select')) {
    const label = field.parentElement;
    const control = document.createElement('div');
    control.className = label.className;
    control.tabIndex = 0;
    control.dataset.label = field.dataset.label;
    control.setAttribute('aria-label', field.getAttribute('aria-label'));
    control.setAttribute('role', 'combobox');
    control.setAttribute('aria-controls', list.id);
    control.setAttribute('aria-expanded', 'false');
    field.hidden = true;
    control.append(...label.childNodes);
    label.replaceWith(control);
    control.onclick = () => anchor === control ? close() : open(control, field);
    control.onkeydown = event => {
      if (event.key === 'Escape' || event.key === 'Tab') return close();
      if (event.ctrlKey || event.metaKey) return;
      const key = event.key;
      const match = key.length === 1 && key !== ' ' &&
        Array.from(field.options).find(option => option.text.toLowerCase().startsWith(key.toLowerCase()));
      if (!match && !['Enter', ' ', 'ArrowDown', 'ArrowUp', 'Home', 'End'].includes(key)) return;
      event.preventDefault();
      const expanded = anchor === control;
      if (!expanded) open(control, field);
      if (!anchor) return;
      const last = field.options.length - 1;
      const index = Array.prototype.indexOf.call(list.children, active);
      if (match) highlight(match.index);
      else if (key === 'Home') highlight(0);
      else if (key === 'End') highlight(last);
      else if (expanded && key === 'ArrowDown') highlight(Math.min(last, index + 1));
      else if (expanded && key === 'ArrowUp') highlight(Math.max(0, index - 1));
      else if (expanded && !event.repeat) choose(index);
    };
  }

  function outside(event) {
    if (anchor && !anchor.contains(event.target) && !list.contains(event.target)) close();
  }
  list.onmousedown = event => event.preventDefault();
  document.addEventListener('pointerdown', outside);
  document.addEventListener('focusin', outside);
  window.addEventListener('blur', close);
  window.addEventListener('scroll', position, { passive: true });
  window.addEventListener('resize', position);
  window.visualViewport?.addEventListener('resize', position);
  window.visualViewport?.addEventListener('scroll', position);
}
