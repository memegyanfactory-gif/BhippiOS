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
            const value = el.isContentEditable ? el.innerText : el.tagName === 'SELECT' ? [...el.selectedOptions].map(o => o.text).join(', ') : (el.value || '');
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

/// Scrolls ref `__REF__` into view; `{ x, y, hit, name }` of its centre, in CSS pixels.
pub const LOCATE: &str = r#"(() => {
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
    el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
    const r = AT(el);
    const x = r.left + r.width / 2, y = r.top + r.height / 2;
    // Down through frames and shadow trees to what is really at the point.
    let root = document, dx = 0, dy = 0, top = null;
    for (let k = 0; k < 12; k++) {
      const next = root.elementFromPoint(x - dx, y - dy);
      if (!next || next === top) break;
      top = next;
      if (next === el) break;
      if (next.shadowRoot) { root = next.shadowRoot; continue; }
      let doc = null;
      try { doc = next.tagName === 'IFRAME' && next.contentDocument; } catch (e) { doc = null; }
      if (!doc) break;
      const f = next.getBoundingClientRect();
      dx += f.left + next.clientLeft; dy += f.top + next.clientTop;
      root = doc;
    }
    const hit = !!top && (top === el || el.contains(top) || top.contains(el));
    const name = (el.getAttribute('aria-label') || el.innerText || el.value || el.tagName).replace(/\s+/g, ' ').trim().slice(0, 60);
    const dpr = window.devicePixelRatio || 1;
    return { x, y, hit, name, left: r.left, top: r.top, width: r.width, height: r.height, dpr };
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
    return { ok: active === el || el.contains(active), left: r.left, top: r.top, width: r.width, height: r.height, dpr };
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

/// Chooses the option of a select (ref `__REF__`) by its text or value
/// `__TEXT__`; `{ ok, name }` of what is chosen now.
pub const SELECT: &str = r#"(() => {
  try {
    const el = (window.__bhippi_refs || [])[__REF__];
    if (!el || !el.isConnected) return { error: 'Unknown or stale ref. Take a new browser_snapshot first.' };
    if (el.tagName !== 'SELECT') return { error: 'That is not a plain drop-down. Click it, take a snapshot and click the option.' };
    const want = String(__TEXT__).trim().toLowerCase();
    const all = [...el.options];
    const text = o => o.text.replace(/\s+/g, ' ').trim();
    const found = all.find(o => text(o).toLowerCase() === want) || all.find(o => o.value.toLowerCase() === want) ||
      all.find(o => text(o).toLowerCase().includes(want));
    if (!found) return { missing: true };
    const setter = Object.getOwnPropertyDescriptor(el.ownerDocument.defaultView.HTMLSelectElement.prototype, 'value').set;
    setter.call(el, found.value);
    found.selected = true;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return { ok: true };
  } catch (e) {
    return { error: String(e) };
  }
})()"#;

/// Scrolls the page (or its main scrolling part): `__TO__` is "up", "down",
/// "top" or "end". `{ y, height, view }` in CSS pixels after it.
pub const SCROLL: &str = r#"(() => {
  try {
    const to = '__TO__';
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
    const top = to === 'top' ? 0 : to === 'end' ? el.scrollHeight : el.scrollTop + (to === 'up' ? -1 : 1) * view * 0.85;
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

/// One step back (`-1`) or forward (`1`) in the tab's history.
pub const HISTORY: &str = "(() => { history.go(__STEP__); return { ok: true }; })()";

/// Loads the page again.
pub const RELOAD: &str = "(() => { location.reload(); return { ok: true }; })()";

/// Fills a script template.
pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    values.iter().fold(template.to_string(), |s, (key, value)| s.replace(key, value))
}
