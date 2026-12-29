//! Scripts run in the page for the browser tools. Each returns a plain object
//! (WebView2 hands it back JSON-encoded) and never throws.

/// `{ url, title, tree, count, truncated }`: a simplified accessibility tree.
/// Interactive elements get refs `e0`, `e1`, … kept in `window.__bhippi_refs`
/// for `browser_click` / `browser_type`.
pub const SNAPSHOT: &str = r#"(() => {
  try {
    const MAX = 6000;
    const refs = [];
    const lines = [];
    const clean = s => (s || '').replace(/\s+/g, ' ').trim();
    const cut = (s, n) => s.length > n ? s.slice(0, n - 1) + '…' : s;
    const quote = s => '"' + s.replace(/"/g, "'") + '"';
    const STRUCT = 'a[href],button,input,select,textarea,summary,[role],[contenteditable],h1,h2,h3,h4,h5,h6,img,nav,main,header,footer,aside,form,dialog,ul,ol,table';
    const LANDMARK = { nav: 'navigation', main: 'main', header: 'banner', footer: 'contentinfo',
      aside: 'complementary', form: 'form', dialog: 'dialog', ul: 'list', ol: 'list', table: 'table' };
    const SKIP = new Set(['script', 'style', 'noscript', 'template', 'svg', 'head', 'meta', 'link']);
    const INTERACTIVE = new Set(['link', 'button', 'textbox', 'searchbox', 'combobox', 'checkbox', 'radio',
      'switch', 'slider', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option', 'listbox', 'spinbutton']);
    const hidden = el => {
      if (el.hidden || el.getAttribute('aria-hidden') === 'true') return true;
      const st = getComputedStyle(el);
      return st.display === 'none' || st.visibility === 'hidden';
    };
    const roleOf = el => {
      const explicit = el.getAttribute('role');
      if (explicit) return explicit.split(' ')[0];
      const tag = el.tagName.toLowerCase();
      if (tag === 'a') return el.hasAttribute('href') ? 'link' : null;
      if (tag === 'button' || tag === 'summary') return 'button';
      if (tag === 'select') return 'combobox';
      if (tag === 'textarea') return 'textbox';
      if (tag === 'input') {
        const type = (el.getAttribute('type') || 'text').toLowerCase();
        if (type === 'hidden') return null;
        if (['button', 'submit', 'reset', 'image'].includes(type)) return 'button';
        if (type === 'checkbox' || type === 'radio') return type;
        if (type === 'range') return 'slider';
        return 'textbox';
      }
      if (/^h[1-6]$/.test(tag)) return 'heading';
      if (tag === 'img') return 'img';
      if (el.isContentEditable && el.hasAttribute('contenteditable')) return 'textbox';
      return null;
    };
    const nameOf = el => {
      let n = el.getAttribute('aria-label');
      if (!n) {
        const by = el.getAttribute('aria-labelledby');
        if (by) n = by.split(/\s+/).map(id => (document.getElementById(id) || {}).innerText || '').join(' ');
      }
      if (!n && el.labels && el.labels.length) {
        // A label around a drop-down also holds all its options.
        const l = el.labels[0];
        n = l.contains(el) ? [...l.childNodes].filter(c => !c.contains(el)).map(c => c.textContent).join(' ') : l.innerText;
      }
      if (!n && el.tagName === 'IMG') n = el.getAttribute('alt');
      if (!n && el.tagName === 'INPUT' && ['button', 'submit', 'reset'].includes(el.type)) n = el.value;
      if (!n && el.tagName !== 'INPUT' && el.tagName !== 'TEXTAREA' && el.tagName !== 'SELECT') n = el.innerText;
      if (!n) n = el.getAttribute('title') || el.getAttribute('placeholder') || el.getAttribute('name') || '';
      return cut(clean(n), 80);
    };
    const emit = (depth, text) => { if (lines.length < MAX) lines.push('  '.repeat(depth) + '- ' + text); };
    const walk = (node, depth) => {
      for (const child of node.childNodes) {
        if (lines.length >= MAX) return;
        if (child.nodeType === 3) {
          const text = clean(child.textContent);
          if (text.length > 1) emit(depth, 'text: ' + cut(text, 300));
          continue;
        }
        if (child.nodeType !== 1) continue;
        const el = child;
        const tag = el.tagName.toLowerCase();
        if (SKIP.has(tag) || hidden(el)) continue;
        if (tag === 'iframe') {
          // Another page inside this one: its controls work too when it is
          // of the same site; else only its address can be told.
          let doc = null;
          try { doc = el.contentDocument; } catch (e) { doc = null; }
          if (doc && doc.body) {
            emit(depth, 'frame ' + quote(cut(clean(el.title || el.name), 60)) + ':');
            walk(doc.body, depth + 1);
          } else if (el.src && el.offsetWidth > 60 && el.offsetHeight > 40) {
            emit(depth, 'frame ' + quote(cut(clean(el.title), 60)) + ' of another site -> ' + cut(el.src, 120));
          }
          continue;
        }
        const role = roleOf(el);
        if (role && INTERACTIVE.has(role)) {
          const ix = refs.push(el) - 1;
          let line = role + ' ' + quote(nameOf(el)) + ' [ref=e' + ix + ']';
          if (role === 'textbox' || role === 'searchbox' || role === 'combobox' || role === 'spinbutton') {
            const value = el.isContentEditable ? el.innerText : el.tagName === 'SELECT' ? [...el.selectedOptions].map(o => o.label || o.text).join(', ') : (el.value || '');
            if (value && el.type !== 'password') line += ' value=' + quote(cut(clean(value), 60));
          }
          if ((role === 'checkbox' || role === 'radio' || role === 'switch') &&
              (el.checked || el.getAttribute('aria-checked') === 'true')) line += ' [checked]';
          if (el.getAttribute('aria-expanded')) line += el.getAttribute('aria-expanded') === 'true' ? ' [open]' : ' [closed]';
          if (el.tagName === 'SELECT') line += ' options=' + quote(cut([...el.options].slice(0, 12).map(o => clean(o.text)).join(' | '), 160));
          if (el.disabled || el.getAttribute('aria-disabled') === 'true') line += ' [disabled]';
          if (role === 'link') {
            const href = el.getAttribute('href') || '';
            if (href && !href.startsWith('javascript:')) line += ' -> ' + cut(href, 80);
          }
          emit(depth, line);
          continue;
        }
        if (role === 'heading') {
          emit(depth, 'heading ' + quote(nameOf(el)) + ' [level=' + (tag[1] || el.getAttribute('aria-level') || '') + ']');
          continue;
        }
        if (role === 'img') {
          const name = nameOf(el);
          if (name) emit(depth, 'img ' + quote(name));
          continue;
        }
        const landmark = LANDMARK[tag] || (role && ['navigation', 'main', 'banner', 'contentinfo', 'dialog',
          'form', 'list', 'table', 'search', 'region', 'complementary', 'alert', 'menu', 'tablist'].includes(role) ? role : null);
        if (landmark) {
          const label = el.getAttribute('aria-label');
          emit(depth, landmark + (label ? ' ' + quote(cut(clean(label), 60)) : '') + ':');
          walk(el, depth + 1);
          continue;
        }
        if (el.shadowRoot) walk(el.shadowRoot, depth);
        // A block with nothing structural inside is one line of text.
        if (!el.querySelector(STRUCT)) {
          const text = clean(el.innerText);
          if (text.length > 1) emit(depth, 'text: ' + cut(text, 300));
          continue;
        }
        walk(el, depth);
      }
    };
    if (document.body) walk(document.body, 0);
    window.__bhippi_refs = refs;
    return { url: location.href, title: document.title, tree: lines.join('\n'),
      count: refs.length, truncated: lines.length >= MAX };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// The place on the page a tool acts on, in CSS pixels: the centre of ref
/// `__REF__` (scrolled into view when `__SCROLL__`), or with a null ref the
/// screenshot's pixel `__X__`, `__Y__` (null: the middle of the page).
/// `hit` says whether the mouse reaches it. A drop-down also gives its `ref`
/// and `options`: its own list is a window of the system no tool can read.
pub const LOCATE: &str = r#"(() => {
  try {
    const refs = window.__bhippi_refs = window.__bhippi_refs || [];
    // The element's box in the page's own pixels, out of any frames.
    const AT = e => {
      const b = e.getBoundingClientRect();
      let left = b.left, top = b.top, w = e.ownerDocument.defaultView;
      while (w && w !== window && w.frameElement) {
        const f = w.frameElement.getBoundingClientRect();
        left += f.left + w.frameElement.clientLeft; top += f.top + w.frameElement.clientTop;
        w = w.parent;
      }
      return { left, top, width: b.width, height: b.height };
    };
    const dpr = window.devicePixelRatio || 1;
    const W = window.innerWidth, H = window.innerHeight;
    let ref = __REF__, x = __X__, y = __Y__, el = null, r = null;
    const point = ref === null;
    if (point) {
      x = x === null ? W / 2 : x / dpr;
      y = y === null ? H / 2 : y / dpr;
      if (x < 0 || y < 0 || x >= W || y >= H) {
        return { error: 'That point is outside the page, which is ' + Math.round(W * dpr) + 'x' + Math.round(H * dpr) + ' screenshot pixels.' };
      }
      r = { left: x - 12, top: y - 12, width: 24, height: 24 };
    } else {
      el = refs[ref];
      if (!el || !el.isConnected) return { error: 'Unknown or stale ref. Take a new browser_snapshot first.' };
      if (__SCROLL__) el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
      r = AT(el);
      x = r.left + r.width / 2;
      y = r.top + r.height / 2;
    }
    // What lies at the point, from the page down into frames and shadow roots.
    const path = [];
    for (let root = document, dx = 0, dy = 0; root;) {
      const at = root.elementFromPoint(x - dx, y - dy);
      if (!at || path.includes(at)) break;
      path.push(at);
      root = at.shadowRoot;
      if (root || at.tagName !== 'IFRAME') continue;
      try { root = at.contentDocument; } catch (e) { root = null; }
      const f = at.getBoundingClientRect();
      dx += f.left + at.clientLeft; dy += f.top + at.clientTop;
    }
    if (point) el = path[path.length - 1] || document.documentElement;
    const hit = point || path.some(top => top === el || el.contains(top) || top.contains(el));
    const name = (el.getAttribute('aria-label') || el.innerText || el.value || el.tagName).replace(/\s+/g, ' ').trim().slice(0, 60);
    const place = { x, y, hit, name, left: r.left, top: r.top, width: r.width, height: r.height, dpr, view: H };
    const menu = el.closest('select');
    if (menu) {
      const known = refs.indexOf(menu);
      place.ref = known < 0 ? refs.push(menu) - 1 : known;
      place.options = [...menu.options].slice(0, 100).map(o => (o.label || o.text).replace(/\s+/g, ' ').trim());
    }
    return place;
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Keeps the browser's own context menu shut for the next right click; the
/// page's own menu still opens.
pub const NO_MENU: &str = r#"(() => {
  const stop = e => e.preventDefault();
  window.addEventListener('contextmenu', stop, { once: true });
  setTimeout(() => window.removeEventListener('contextmenu', stop), 3000);
  return { ok: true };
})()"#;

/// Drags the `draggable` element at `__X__`, `__Y__` to `__TX__`, `__TY__`
/// with the page's drag events: a real one would take the user's own mouse.
/// `ok` is false when the page does not drag that way.
pub const DRAG: &str = r#"(() => {
  try {
    const from = document.elementFromPoint(__X__, __Y__);
    const item = from && from.closest('[draggable="true"]');
    if (!item) return { ok: false };
    const data = new DataTransfer();
    const send = (el, type, x, y) => el.dispatchEvent(new DragEvent(type, {
      bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, dataTransfer: data }));
    // A page that refuses the drag follows the mouse itself.
    if (!send(item, 'dragstart', __X__, __Y__)) return { ok: false };
    send(item, 'drag', __TX__, __TY__);
    const to = document.elementFromPoint(__TX__, __TY__) || document.body;
    send(to, 'dragenter', __TX__, __TY__);
    const taken = !send(to, 'dragover', __TX__, __TY__);
    send(to, taken ? 'drop' : 'dragleave', __TX__, __TY__);
    send(item, 'dragend', __TX__, __TY__);
    return { ok: true, taken };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// `{ top, max }`: how far what lies at `__X__`, `__Y__` is scrolled down.
pub const SCROLLED: &str = r#"(() => {
  try {
    const page = document.scrollingElement || document.documentElement;
    let el = document.elementFromPoint(__X__, __Y__);
    while (el && el !== page && !(el.scrollHeight > el.clientHeight + 1 &&
        /auto|scroll/.test(getComputedStyle(el).overflowY))) el = el.parentElement;
    el = el || page;
    return { top: Math.round(el.scrollTop), max: Math.round(el.scrollHeight - el.clientHeight) };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Clicks ref `__REF__` from script (when a real mouse click cannot reach it).
pub const CLICK: &str = r#"(() => {
  try {
    const el = (window.__bhippi_refs || [])[__REF__];
    if (!el || !el.isConnected) return { error: 'Unknown or stale ref. Take a new browser_snapshot first.' };
    if (typeof el.focus === 'function') el.focus();
    el.click();
    return { ok: true };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Focuses ref `__REF__` and, when `__CLEAR__`, selects its content so typing replaces it.
/// `menu` says it is a drop-down, for [`CHOOSE`].
pub const FOCUS: &str = r#"(() => {
  try {
    const el = (window.__bhippi_refs || [])[__REF__];
    if (!el || !el.isConnected) return { error: 'Unknown or stale ref. Take a new browser_snapshot first.' };
    // The element's box in the page's own pixels, out of any frames.
    const AT = e => {
      const b = e.getBoundingClientRect();
      let left = b.left, top = b.top, w = e.ownerDocument.defaultView;
      while (w && w !== window && w.frameElement) {
        const f = w.frameElement.getBoundingClientRect();
        left += f.left + w.frameElement.clientLeft; top += f.top + w.frameElement.clientTop;
        w = w.parent;
      }
      return { left, top, width: b.width, height: b.height };
    };
    el.scrollIntoView({ block: 'center', behavior: 'instant' });
    el.focus();
    if (__CLEAR__) {
      if (typeof el.select === 'function') el.select();
      else if (el.isContentEditable) el.ownerDocument.execCommand('selectAll');
    }
    let active = document.activeElement;
    while (active && active !== el) {
      let doc = null;
      try { doc = active.contentDocument; } catch (e) { doc = null; }
      const next = active.shadowRoot ? active.shadowRoot.activeElement : doc && doc.activeElement;
      if (!next) break;
      active = next;
    }
    const r = AT(el);
    const dpr = window.devicePixelRatio || 1;
    return { ok: active === el || el.contains(active), menu: el.tagName === 'SELECT', left: r.left, top: r.top, width: r.width, height: r.height, dpr };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Types `__TEXT__` (a JSON string) into ref `__REF__` from script.
pub const SET_VALUE: &str = r#"(() => {
  try {
    const el = (window.__bhippi_refs || [])[__REF__];
    if (!el || !el.isConnected) return { error: 'Unknown or stale ref. Take a new browser_snapshot first.' };
    const text = __TEXT__;
    el.focus();
    if (el.isContentEditable) {
      el.ownerDocument.execCommand('insertText', false, text);
    } else {
      const view = el.ownerDocument.defaultView;
      const proto = (el.tagName === 'TEXTAREA' ? view.HTMLTextAreaElement : view.HTMLInputElement).prototype;
      const setter = Object.getOwnPropertyDescriptor(proto, 'value').set;
      setter.call(el, (__CLEAR__ ? '' : el.value) + text);
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    }
    return { ok: true };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Chooses the option of drop-down `__REF__` whose text or value is
/// `__TEXT__` (a JSON string), or the only one containing it. `{ chosen }`,
/// or `{ options }` when none fits.
pub const CHOOSE: &str = r#"(() => {
  try {
    const el = (window.__bhippi_refs || [])[__REF__];
    if (!el || !el.isConnected) return { error: 'Unknown or stale ref. Take a new browser_snapshot first.' };
    if (el.disabled) return { error: 'That drop-down is disabled.' };
    const clean = s => (s || '').replace(/\s+/g, ' ').trim();
    const name = o => clean(o.label || o.text);
    const want = clean(__TEXT__), low = want.toLowerCase();
    const all = [...el.options].filter(o => !o.disabled && !o.parentElement.disabled);
    let pick = all.find(o => name(o) === want || o.value === want)
      || all.find(o => name(o).toLowerCase() === low || o.value.toLowerCase() === low);
    if (!pick && low) {
      const near = all.filter(o => name(o).toLowerCase().includes(low));
      if (near.length === 1) pick = near[0];
    }
    if (!pick) return { options: all.slice(0, 100).map(name) };
    if (el.multiple && __CLEAR__) for (const o of el.options) o.selected = false;
    pick.selected = true;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return { chosen: name(pick).slice(0, 80) };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Submits the form around ref `__REF__`.
pub const SUBMIT: &str = r#"(() => {
  try {
    const el = (window.__bhippi_refs || [])[__REF__];
    const form = el && el.form;
    if (form) { form.requestSubmit ? form.requestSubmit() : form.submit(); return { ok: true }; }
    return { ok: false };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Scrolls the page (or its main scrolling part) to its `__TO__`: "top" or
/// "end". `{ y, height, view }` in CSS pixels after it.
pub const SCROLL: &str = r#"(() => {
  try {
    const page = document.scrollingElement || document.documentElement;
    // An app whose page itself does not scroll has one part that does.
    let el = page;
    if (page.scrollHeight <= page.clientHeight + 4) {
      let best = 0;
      for (const e of document.querySelectorAll('main,div,section,ul,article')) {
        const room = e.scrollHeight - e.clientHeight;
        if (room < 20 || e.clientHeight < 150 || !/auto|scroll/.test(getComputedStyle(e).overflowY)) continue;
        const area = e.clientWidth * e.clientHeight;
        if (area > best) { best = area; el = e; }
      }
    }
    const view = el.clientHeight || window.innerHeight;
    const top = '__TO__' === 'end' ? el.scrollHeight : 0;
    el.scrollTo({ top, behavior: 'instant' });
    return { y: Math.round(el.scrollTop), height: el.scrollHeight, view };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Whether the page shows the words `__TEXT__` (a JSON string).
pub const HAS_TEXT: &str = r#"(() => {
  try {
    const flat = s => (s || '').replace(/\s+/g, ' ').toLowerCase();
    return { found: flat(document.body && document.body.innerText).includes(flat(__TEXT__).trim()) };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// `{ x, y, width, height }` of the whole page, in CSS pixels.
pub const PAGE_SIZE: &str = r#"(() => {
  const d = document.documentElement, b = document.body || d;
  return { x: 0, y: 0, width: Math.max(d.clientWidth, 1), height: Math.max(d.scrollHeight, b.scrollHeight, 1),
    left: window.scrollX, top: window.scrollY };
})()"#;

/// Fills a script template.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    values.iter().fold(template.to_string(), |s, (key, value)| s.replace(key, value))
}
