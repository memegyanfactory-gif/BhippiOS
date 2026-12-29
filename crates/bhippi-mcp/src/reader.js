(() => {
  try {
    const ARGS = __ARGS__;
    const clean = s => (s || '').replace(/[\s\u00a0]+/g, ' ').trim();
    const cut = (s, n) => s.length > n ? s.slice(0, n - 1) + '…' : s;
    const SKIP = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'HEAD', 'META', 'LINK', 'CANVAS', 'OBJECT', 'EMBED', 'DATALIST']);
    const CHROME = 'nav,aside,footer,[role=navigation],[role=complementary],[role=contentinfo],[role=search]';
    const BANNER = /cookie|consent|gdpr|onetrust|cmp-|newsletter-?(popup|modal)/i;
    const view = el => (el.ownerDocument || document).defaultView || window;
    const styles = new Map();
    const styleOf = el => {
      let s = styles.get(el);
      if (!s) { s = view(el).getComputedStyle(el); styles.set(el, s); }
      return s;
    };
    const hidden = el => {
      if (el.hidden && el.getAttribute('hidden') !== 'until-found') return true;
      const s = styleOf(el);
      if (s.display === 'none') return true;
      if (s.display === 'contents') return false;
      if (s.visibility === 'hidden' || s.visibility === 'collapse') return true;
      // Words only a screen reader gets ("Skip to content").
      return s.position === 'absolute' && el.offsetWidth <= 1 && el.offsetHeight <= 1 && el.childElementCount < 3;
    };
    const banner = el => {
      const at = el.id + ' ' + (typeof el.className === 'string' ? el.className : '');
      if (!BANNER.test(at)) return false;
      const p = styleOf(el).position;
      return p === 'fixed' || p === 'sticky';
    };
    const href = (el, attr) => {
      const raw = el.getAttribute(attr || 'href');
      if (!raw || /^(javascript|data|blob):/i.test(raw)) return '';
      try { return new URL(raw, el.baseURI).href; } catch (e) { return ''; }
    };
    // Links within the site are written without its address: they are most of
    // a page's text otherwise.
    const short = url => url.startsWith(location.origin + '/') ? url.slice(location.origin.length) : url;
    const NOISE = '.mw-editsection,.headerlink,.anchorjs-link,.sr-only,.visually-hidden';
    const SEP = '\u0001';
    const joined = s => s.split(SEP).map(clean).filter(Boolean).join(' · ');
    const inner = el => {
      // An iframe of the same site, or a shadow tree, reads as part of the page.
      if (el.tagName === 'IFRAME') { try { return el.contentDocument && el.contentDocument.body; } catch (e) { return null; } }
      return el.shadowRoot || null;
    };
    const kids = el => el.tagName === 'SLOT' && el.assignedNodes().length ? el.assignedNodes() : el.childNodes;

    // ---- Markdown ----
    const INLINE = new Set(['inline', 'inline-block', 'inline-flex', 'inline-grid', 'contents', 'ruby']);
    const isBlock = el => {
      const t = el.tagName;
      if (/^(P|DIV|H[1-6]|UL|OL|LI|TABLE|PRE|BLOCKQUOTE|SECTION|ARTICLE|HR|DL|FIGURE|MAIN|HEADER|FOOTER|FORM|DETAILS|FIELDSET)$/.test(t)) return !INLINE.has(styleOf(el).display);
      return !INLINE.has(styleOf(el).display);
    };
    const wrap = (text, mark) => {
      const t = text.trim();
      if (!t || t.includes('\n') || t.startsWith(mark)) return text;
      return text.match(/^\s*/)[0] + mark + t + mark + text.match(/\s*$/)[0];
    };
    const fence = el => {
      const code = el.querySelector('code') || el;
      const lang = ((code.className || '') + ' ' + (el.className || '') + ' ' + (el.parentElement ? el.parentElement.className : '')).match(/(?:language-|lang-|highlight-source-|brush: ?)([\w+#]+)/);
      let text = (el.innerText || el.textContent || '').replace(/\s+$/, '').replace(/^\n+/, '');
      if (!text) return '';
      // Highlighters that put each line in a box double every line break.
      const lines = text.split('\n');
      if (lines.length > 4 && lines.every((l, i) => i % 2 === 0 || !l.trim())) text = lines.filter((_, i) => i % 2 === 0).join('\n');
      const ticks = text.includes('```') ? '````' : '```';
      return '\n\n' + ticks + (lang ? lang[1] : '') + '\n' + text + '\n' + ticks + '\n\n';
    };
    // A table that holds data, not one that lays a page out.
    const isData = t => {
      const role = t.getAttribute('role');
      if (role === 'presentation' || role === 'none' || t.querySelector('table')) return false;
      if (t.caption || t.tHead || t.querySelector('th')) return true;
      const rows = [...t.rows];
      return rows.length > 1 && rows[0].cells.length > 1 && rows.every(r => r.cells.length === rows[0].cells.length) &&
        !t.querySelector('div,p,ul,form,h1,h2,h3');
    };
    const grid = t => {
      // Cells that span rows or columns are repeated, so columns stay true.
      const out = [];
      [...t.rows].forEach((row, y) => {
        out[y] = out[y] || [];
        let x = 0;
        for (const cell of row.cells) {
          while (out[y][x] !== undefined) x++;
          const w = Math.min(cell.colSpan || 1, 50), h = Math.min(cell.rowSpan || 1, t.rows.length - y);
          const text = clean(md(cell, { flat: true })).replace(/\|/g, '\\|');
          for (let dy = 0; dy < h; dy++) for (let dx = 0; dx < w; dx++) {
            out[y + dy] = out[y + dy] || [];
            out[y + dy][x + dx] = (dx || dy) && (row.cells.length === 1 || w > 6) ? '' : text;
          }
          x += w;
        }
      });
      return out.filter(r => r && r.some(c => c));
    };
    const table = t => {
      const rows = grid(t);
      if (!rows.length) return '';
      const width = Math.max(...rows.map(r => r.length));
      const line = r => '| ' + Array.from({ length: width }, (_, i) => r[i] || '').join(' | ') + ' |';
      const head = t.tHead || (t.rows[0] && [...t.rows[0].cells].every(c => c.tagName === 'TH')) ? rows.shift() : [];
      const caption = t.caption ? '**' + clean(t.caption.innerText) + '**\n\n' : '';
      return '\n\n' + caption + line(head) + '\n|' + ' --- |'.repeat(width) + '\n' + rows.map(line).join('\n') + '\n\n';
    };
    const ctx = { skipped: new Set(), main: null };
    function md(node, o) {
      let out = '';
      const root = node.tagName === 'IFRAME' ? inner(node) : node;
      if (!root) return '';
      for (const child of kids(root)) out += one(child, o);
      return out;
    }
    function one(node, o) {
      if (node.nodeType === 3) {
        const text = node.textContent;
        if (!text) return '';
        const ws = node.parentElement ? styleOf(node.parentElement).whiteSpace : '';
        return ws.startsWith('pre') && !o.flat ? text : text.replace(/[\s\u00a0]+/g, ' ');
      }
      if (node.nodeType !== 1) return '';
      const el = node, tag = el.tagName.toUpperCase();
      if (SKIP.has(tag)) return '';
      if (tag === 'MATH' || el.localName === 'math') {
        const tex = el.querySelector('annotation[encoding*=tex]');
        return tex ? '$' + clean(tex.textContent) + '$' : clean(el.textContent);
      }
      if (tag === 'SVG') return '';
      if (hidden(el) || (el.getAttribute('aria-hidden') === 'true' && !el.querySelector('img,p'))) return '';
      if (el.matches(NOISE)) return '';
      if (tag === 'BUTTON' && o.part && clean(el.innerText).length < 40) return '';
      if (banner(el)) { ctx.skipped.add('a cookie or sign-up banner'); return ''; }
      if (o.part && el !== o.part && el.matches(CHROME)) return '';
      switch (tag) {
        case 'BR': return o.flat ? ' ' : '\n';
        case 'HR': return o.flat ? ' ' : '\n\n---\n\n';
        case 'WBR': return '';
        case 'IMG': {
          const alt = clean(el.alt), src = href(el, el.currentSrc && !el.getAttribute('src') ? 'data-src' : 'src') || el.currentSrc || '';
          if (!alt || /^data:/.test(src) || el.width && el.width < 24) return alt && el.width >= 12 ? alt : '';
          return '![' + cut(alt, 160) + ']' + (o.images ? '(' + short(src) + ')' : '');
        }
        case 'VIDEO': case 'AUDIO': {
          const src = href(el, 'src') || (el.querySelector('source') ? href(el.querySelector('source'), 'src') : '');
          return src ? ' [' + tag.toLowerCase() + '](' + src + ') ' : '';
        }
        case 'IFRAME': {
          if (inner(el)) return '\n\n' + md(el, o) + '\n\n';
          const src = href(el, 'src');
          return src && el.offsetWidth > 100 && el.offsetHeight > 60 ? '\n\n[embedded: ' + clean(el.title || new URL(src).hostname) + '](' + src + ')\n\n' : '';
        }
        case 'INPUT': case 'TEXTAREA': case 'SELECT': {
          if (el.type === 'hidden' || el.type === 'password' || o.part) return '';
          const value = tag === 'SELECT' ? [...el.selectedOptions].map(x => x.text).join(', ') : ['checkbox', 'radio'].includes(el.type) ? (el.checked ? 'x' : ' ') : el.value;
          return ' [' + clean(value || el.placeholder || '') + '] ';
        }
        case 'PRE': return o.flat ? clean(el.innerText) : fence(el);
        case 'CODE': case 'KBD': case 'SAMP': {
          const t = clean(el.textContent);
          return t ? (t.includes('`') ? '`` ' + t + ' ``' : '`' + t + '`') : '';
        }
        case 'A': {
          const url = href(el);
          const text = md(el, { ...o, flat: true, link: true });
          const label = joined(text);
          if (o.head && url && url.split('#')[0] === location.href.split('#')[0] && url.includes('#') && /^(link|permalink|anchor|copy|direct)\b|^\W*$/i.test(label)) return '';
          if (!label) { const n = clean(el.getAttribute('aria-label') || el.title); return n && url && !o.head ? '[' + n + '](' + short(url) + ')' : ''; }
          // "#" beside a heading, a jump within the page, a link in a link.
          if (/^[#¶§🔗]$/u.test(label)) return '';
          if (!url || o.link || o.bare || url.split('#')[0] === location.href.split('#')[0]) return text;
          const block = !o.flat && isBlock(el) ? '\n' : '';
          return block + (text.startsWith(SEP) ? ' ' : '') + text.match(/^\s*/)[0] + '[' + label + '](' + short(url) + ')' + text.match(/\s*$/)[0] + block;
        }
        case 'STRONG': case 'B': return o.head ? md(el, o) : wrap(md(el, o), '**');
        case 'EM': case 'I': return wrap(md(el, o), '*');
        case 'DEL': case 'S': return wrap(md(el, o), '~~');
        case 'SUP': { const t = clean(md(el, o)); return !t ? '' : /^\[?\d+\]?$/.test(t.replace(/\[(.*?)\]\(.*?\)/, '$1')) && el.querySelector('a') ? '' : '^' + t; }
        case 'TABLE': {
          if (o.flat) return ' ' + [...el.rows].map(r => clean(r.innerText)).join('; ') + ' ';
          if (isData(el)) return table(el);
          return '\n' + [...el.rows].filter(r => !hidden(r)).map(r => [...r.cells].map(c => md(c, o).trim()).filter(Boolean).join(' ')).filter(Boolean).join('\n') + '\n';
        }
        case 'UL': case 'OL': case 'MENU': {
          if (o.flat) return ' ' + [...el.children].map(li => clean(md(li, o))).filter(Boolean).join('; ') + ' ';
          let n = parseInt(el.getAttribute('start') || '1', 10);
          let out = '';
          for (const li of el.children) {
            if (SKIP.has(li.tagName) || hidden(li)) continue;
            const body = tidy(li.tagName === 'LI' ? md(li, o) : one(li, o));
            if (!body) continue;
            const mark = tag === 'OL' ? (n++) + '. ' : '- ';
            out += '\n' + mark + body.replace(/\n{2,}(?=\s*(?:[-*]|\d+\.) )/g, '\n').replace(/\n/g, '\n' + ' '.repeat(mark.length));
          }
          return '\n' + out + '\n\n';
        }
        case 'DT': return '\n\n**' + clean(md(el, { ...o, flat: true })) + '**';
        case 'DD': return '\n: ' + tidy(md(el, o)).replace(/\n/g, '\n  ') + '\n';
        case 'BLOCKQUOTE': { const t = tidy(md(el, o)); return t ? '\n\n> ' + t.replace(/\n/g, '\n> ') + '\n\n' : ''; }
        case 'DETAILS': {
          // Folded text is on the page too.
          if (el.open) return '\n\n' + md(el, o) + '\n\n';
          const sum = el.querySelector('summary');
          const rest = clean([...el.childNodes].filter(c => c !== sum).map(c => c.textContent).join(' '));
          return '\n\n**' + clean(sum ? sum.textContent : 'Details') + '**\n' + rest + '\n\n';
        }
        case 'H1': case 'H2': case 'H3': case 'H4': case 'H5': case 'H6': {
          const t = clean(md(el, { ...o, flat: true, head: true, bare: !o.links }));
          return t ? (o.flat ? (o.link || o.item ? SEP + t + SEP : ' ' + t + ' ') : '\n\n' + '#'.repeat(+tag[1]) + ' ' + t + '\n\n') : '';
        }
      }
      const shadow = el.shadowRoot;
      let body = shadow ? md(shadow, o) : md(el, o);
      if (o.flat) return isBlock(el) ? (o.link || o.item ? SEP + body + SEP : ' ' + body + ' ') : styleOf(el).display === 'inline' ? body : ' ' + body + ' ';
      if (tag === 'P') return '\n\n' + body.trim() + '\n\n';
      return isBlock(el) ? '\n' + body.trim() + '\n' : styleOf(el).display === 'inline' ? body : body + ' ';
    }
    function tidy(s) {
      const out = [];
      let fenced = false, blank = 0;
      for (const raw of s.split('\n')) {
        if (/^\s*````?/.test(raw)) fenced = !fenced;
        const line = fenced ? raw : raw.replace(/\s+$/, '').replace(/^ (?! )/, '').replace(/(\S) {2,}/g, '$1 ');
        if (!fenced && !line.trim()) { if (blank++ || !out.length) continue; out.push(''); continue; }
        blank = 0;
        out.push(line);
      }
      return out.join('\n').trim();
    }

    // ---- The part of the page that is its content ----
    const size = el => clean(el.innerText).length;
    const pickMain = () => {
      const body = document.body;
      if (!body) return null;
      const whole = size(body);
      const marked = [...document.querySelectorAll('main,[role=main]')].filter(e => !hidden(e) && size(e) > 200);
      let best = marked.length === 1 ? marked[0] : null;
      const inside = best || body;
      const articles = [...inside.querySelectorAll('article,[itemprop=articleBody]')].filter(e => size(e) > 200);
      if (articles.length) {
        const big = articles.reduce((a, b) => size(b) > size(a) ? b : a);
        if (size(big) > size(inside) * 0.5) return big;
      }
      if (best) return best;
      // No one says what the content is: the block with the most prose.
      const score = new Map();
      for (const p of body.querySelectorAll('p,pre,blockquote,dd,h2,h3')) {
        const n = clean(p.textContent).length;
        if (n < 40 || p.closest(CHROME)) continue;
        const links = [...p.querySelectorAll('a')].reduce((t, a) => t + a.textContent.length, 0);
        const points = (n - links) / 25 + (p.textContent.match(/[,;،、，]/g) || []).length;
        let up = p.parentElement;
        for (let k = 1; up && up !== body && k <= 3; k++, up = up.parentElement) score.set(up, (score.get(up) || 0) + points / k);
      }
      let top = null;
      for (const [el, n] of score) if (!top || n > score.get(top)) top = el;
      if (!top) return body;
      while (top.parentElement && top.parentElement !== body && size(top) < whole * 0.4 && size(top.parentElement) < size(top) * 2) top = top.parentElement;
      return size(top) > Math.max(400, whole * 0.3) ? top : body;
    };

    // ---- Other ways to read ----
    const meta = () => {
      const get = (...names) => { for (const n of names) { const m = document.querySelector('meta[property="' + n + '"],meta[name="' + n + '"],meta[itemprop="' + n + '"]'); if (m && m.content) return clean(m.content); } return ''; };
      const canon = document.querySelector('link[rel=canonical]');
      const time = document.querySelector('time[datetime]');
      const out = {
        title: get('og:title', 'twitter:title') || document.title, description: get('description', 'og:description', 'twitter:description'),
        site: get('og:site_name', 'application-name'), type: get('og:type'), author: get('author', 'article:author', 'parsely-author'),
        published: get('article:published_time', 'datePublished', 'date', 'pubdate') || (time ? time.dateTime : ''), modified: get('article:modified_time', 'dateModified', 'og:updated_time'),
        image: get('og:image', 'twitter:image'), language: document.documentElement.lang, canonical: canon ? canon.href : '',
        feeds: [...document.querySelectorAll('link[type*=rss],link[type*=atom],link[type="application/feed+json"]')].map(l => l.href),
      };
      for (const k of Object.keys(out)) if (!out[k] || !out[k].length) delete out[k];
      return out;
    };
    const jsonLd = () => [...document.querySelectorAll('script[type*="ld+json"]')].map(s => { try { return JSON.parse(s.textContent); } catch (e) { return null; } }).filter(Boolean);
    const linkList = () => {
      const seen = new Map();
      for (const a of document.querySelectorAll('a[href]')) {
        const url = href(a);
        if (!url || hidden(a) || url.split('#')[0] === location.href.split('#')[0]) continue;
        const text = cut(clean(a.innerText || a.getAttribute('aria-label') || a.title || (a.querySelector('img') || {}).alt), 140);
        const old = seen.get(url);
        if (!old || text.length > old.text.length) seen.set(url, { text, url, nav: old ? old.nav && !!a.closest(CHROME + ',header') : !!a.closest(CHROME + ',header') });
      }
      return [...seen.values()];
    };
    const selectorOf = el => {
      const cls = [...el.classList].filter(c => /^[a-z][\w-]*$/i.test(c) && !/\d{3,}|active|selected|first|last|odd|even/i.test(c)).slice(0, 2);
      return el.tagName.toLowerCase() + cls.map(c => '.' + CSS.escape(c)).join('');
    };
    // The list a page is about: the largest group of like siblings with text
    // and links (results, products, posts, comments).
    const items = () => {
      let best = null;
      const groups = new Map();
      for (const el of document.body.querySelectorAll('li,article,tr,div,section,a,dd')) {
        if (!el.parentElement || el.closest(CHROME + ',header,select')) continue;
        const key = selectorOf(el);
        // Alike by class anywhere on the page, else alike within one parent.
        const where = key.includes('.') ? document.body : el.parentElement;
        let mine = groups.get(where);
        if (!mine) groups.set(where, mine = new Map());
        if (!mine.has(key)) mine.set(key, []);
        mine.get(key).push(el);
      }
      for (const [parent, mine] of groups) for (const [key, all] of mine) {
        if (all.length < 3) continue;
        const list = all.filter((e, i) => !hidden(e) && !(all[i + 1] && e.contains(all[i + 1])));
        if (list.length < 3) continue;
        const texts = list.map(e => clean(e.innerText).length);
        const mean = texts.reduce((a, b) => a + b, 0) / list.length;
        const links = list.map(e => e.matches('a[href]') ? 1 : new Set([...e.querySelectorAll('a[href]')].map(a => a.href)).size);
        const linked = links.filter(n => n).length / list.length;
        const many = links.reduce((a, b) => a + b, 0) / list.length;
        if (mean < 15 || linked < 0.5) continue;
        const points = Math.min(mean, 300) * Math.pow(Math.min(list.length, 60), 1.5) * linked / Math.max(1, many / 6) / Math.max(1, mean / 900);
        if (!best || points > best.points) best = { points, list, key, parent };
      }
      return best;
    };
    const parentSelector = (el, key) => el !== document.body && el.id && /^[a-z][\w-]*$/i.test(el.id) ? '#' + el.id + ' > ' + key : key;

    // ---- What was asked for ----
    const page = { url: location.href, title: document.title };
    const body = document.body;
    if (/pdf/.test(document.contentType)) return { ...page, state: 'pdf', text: '' };
    const format = ARGS.format || 'main';
    const words = body ? clean(body.innerText).length : 0;
    // A page that wants a person: say so, never answer it.
    const gate = [...document.querySelectorAll('iframe[src]')].some(f => /challenges\.cloudflare\.com|hcaptcha\.com|recaptcha\/(api2|enterprise)\/bframe|captcha-delivery/.test(f.src) && f.offsetHeight > 60);
    if ((gate && words < 1500) || (words < 600 && /just a moment|attention required|are you (a )?(human|robot)|verify you are human|unusual traffic/i.test(document.title + ' ' + (body ? body.innerText : '')))) {
      page.state = 'person';
    } else if (words < 1200 && document.querySelector('input[type=password]')) {
      page.state = 'signin';
    }
    if (format === 'extract') {
      const rows = [...document.querySelectorAll(ARGS.rows)];
      const read = (row, spec) => {
        const at = spec.match(/^(.*?)(?:@([\w-]+))?$/);
        const el = at[1].trim() ? (row.matches(at[1]) ? row : row.querySelector(at[1])) : row;
        if (!el) return null;
        if (!at[2]) return clean(el.innerText || el.textContent);
        return ['href', 'src', 'action', 'poster'].includes(at[2]) ? href(el, at[2]) || null : el.getAttribute(at[2]);
      };
      const fields = Object.entries(ARGS.fields || {});
      const out = rows.map(r => fields.length ? Object.fromEntries(fields.map(([k, s]) => [k, read(r, String(s))])) : clean(r.innerText));
      const empty = fields.map(([k]) => k).filter(k => out.length && out.every(r => r[k] === null));
      return { ...page, empty, text: out.map(r => JSON.stringify(r)).join('\n'), count: rows.length };
    }
    if (format === 'links') {
      const all = linkList();
      const show = l => '- [' + (l.text || '(no text)') + '](' + short(l.url) + ')';
      const content = all.filter(l => !l.nav), nav = all.filter(l => l.nav);
      return { ...page, count: all.length, text: content.map(show).join('\n') + (nav.length ? '\n\nMenus, header and footer:\n' + nav.map(show).join('\n') : '') };
    }
    if (format === 'tables') {
      const all = [...document.querySelectorAll('table')].filter(t => !hidden(t) && isData(t));
      return { ...page, count: all.length, text: all.map((t, i) => '## Table ' + (i + 1) + table(t)).join('\n').trim() };
    }
    if (format === 'data') {
      const ld = jsonLd();
      return { ...page, count: ld.length, text: JSON.stringify({ meta: meta(), structured: ld }, null, 1) };
    }
    if (format === 'items') {
      const ITEM = { flat: true, links: true, item: true };
      const found = body && items();
      if (!found) return { ...page, count: 0, text: '' };
      const key = parentSelector(found.parent, found.key);
      return { ...page, count: found.list.length, text: 'Selector of these items: ' + key + '\n' + found.list.map((e, i) => (i + 1) + '. ' + cut(joined(e.matches('a[href]') ? one(e, ITEM) : md(e, ITEM)).replace(/^\d+\.? · /, '').replace(/ ·(?: ·)+ /g, ' · '), 700)).join('\n') };
    }
    if (format === 'text') return { ...page, text: body ? body.innerText : '' };
    const main = format === 'page' ? body : pickMain();
    let text = main ? tidy(md(main, { part: format === 'page' || main === body ? null : main, links: true, images: format === 'page' })) : '';
    // The plain text of the page has no frames in it: only where it says more.
    if (text.length < 40 && body && body.innerText.length > text.length) text = body.innerText;
    if (main && main !== body && text) {
      const h1 = document.querySelector('h1');
      if (h1 && !main.contains(h1) && clean(h1.innerText) && !hidden(h1)) text = '# ' + clean(h1.innerText) + '\n\n' + text;
      page.part = true;
    }
    const m = meta();
    const by = [m.author && !/^https?:/.test(m.author) && 'by ' + m.author, m.published && 'published ' + m.published.slice(0, 10)].filter(Boolean);
    if (by.length && format === 'main') page.by = by.join(', ');
    if (ctx.skipped.size) page.skipped = [...ctx.skipped].join(', ');
    return { ...page, text };
  } catch (e) {
    return { error: 'The page could not be read: ' + String(e) };
  }
})()
