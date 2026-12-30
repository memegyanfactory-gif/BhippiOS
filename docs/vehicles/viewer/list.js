// The list on the left: kinds of vehicle, search, cards. Made for some
// hundreds of them: pictures load when they come into view, cards are kept,
// and the list stays where it was.
'use strict';
(() => {
  const BV = window.BV, { Ui, svg } = BV, { h, button, press, say, tag } = BV.dom;

  // The shelves, in their order (docs/vehicles/FLEET.md, "Categories").
  const CATS = (BV.CATS = [['sports', 'Race and sports cars'], ['cars', 'Sedans and everyday cars'], ['offroad', 'SUVs and off-roaders'], ['trucks', 'Trucks, vans and buses'], ['bikes', 'Bikes and scooters'], ['army', 'Tanks and army'], ['planes', 'Planes'], ['jets', 'Fighter jets'], ['helicopters', 'Helicopters'], ['space', 'Rockets, spaceships and UFOs'], ['flying', 'Flying cars'], ['boats', 'Boats and jet skis'], ['ships', 'Ships and warships'], ['machines', 'Work machines'], ['other', 'Everything else']]);
  const NAMES = Object.fromEntries(CATS), PLACE = Object.fromEntries(CATS.map(([k], i) => [k, i]));
  Object.assign(BV.ICON, {
    k_all: BV.ICON.all, k_cars: BV.ICON.side, k_other: BV.ICON.front34.replace(/<path[^>]*stroke="none"\/>/, ''),
    k_sports: '<path d="M8.700 16h6.500M4 15.900c-.9 0-1.500-.5-1.500-1.300v-1.500c0-.8.500-1.300 1.300-1.500l2.700-.7 2.300-1.500c.6-.4 1.200-.6 1.900-.6h1.700c.8 0 1.500.2 2.200.6l2.900 1.800 3 .7c.8.2 1.300.8 1.300 1.600v1.100c0 .8-.500 1.300-1.300 1.300"/><circle cx="6.500" cy="16.100" r="2.200"/><circle cx="17.500" cy="16.100" r="2.200"/><path d="M1.900 7.700h3.300M3.500 7.700v3.800"/>',
    k_offroad: '<path d="M3.600 15.300V8.200c0-.9.600-1.500 1.500-1.500h7.700c.6 0 1.100.3 1.500.8l2.500 3.500 3 .7c.8.200 1.300.8 1.300 1.500v2.100M9.500 15.700h5M3.600 11.100h13M9.700 6.900v4.100"/><circle cx="6.700" cy="16.300" r="2.600"/><circle cx="17.300" cy="16.300" r="2.600"/>',
    k_trucks: '<path d="M3.700 16c-.7 0-1.200-.5-1.200-1.200V6.700c0-.7.500-1.200 1.200-1.200h9.600c.7 0 1.200.5 1.200 1.200V16M14.500 9.200h3.200c.5 0 1 .3 1.200.7l2.300 3.500c.2.300.3.600.3.900v.6c0 .7-.4 1.100-1.100 1.100M8.900 16h5.800"/><circle cx="6.700" cy="16.500" r="2.100"/><circle cx="17.500" cy="16.500" r="2.100"/>',
    k_bikes: '<circle cx="5.600" cy="15.800" r="3.500"/><circle cx="18.400" cy="15.800" r="3.500"/><path d="M5.600 15.800l3.900-5.300h5.300M12.600 15.800H5.600M12.600 15.800l2.700-4.800M18.400 15.800L14.300 6.700h2.900M6.700 9.300h3.700"/>',
    k_army: '<rect x="2.500" y="11.700" width="19" height="6.600" rx="3.300"/><path d="M6.500 11.700l1.300-3.500c.3-.6.800-1 1.500-1h4.300c.7 0 1.200.4 1.500 1l1.300 3.500M15.300 8.700H22"/><path d="M6.300 15h.01M10.100 15h.01M13.900 15h.01M17.700 15h.01" stroke-width="2.300"/>',
    k_planes: '<path d="M12 2.800c.9 0 1.600 1 1.600 2.600v4l7 4.200v2l-7-2.100v4.200l2.300 1.700V21L12 19.900 8.100 21v-1.600l2.300-1.700v-4.200l-7 2.100v-2l7-4.200v-4c0-1.600.7-2.600 1.600-2.600z"/>',
    k_jets: '<path d="M12 2.500l1.500 4.300.5 3.900 6.700 6v1.900l-5.400-.8-1.100 3.700H9.800l-1.100-3.700-5.400.8v-1.900l6.700-6 .5-3.900z"/><path d="M12 7.500v3"/>',
    k_helicopters: '<path d="M5 4.800h14.500M12.200 4.800v2.600M8.200 10.600l-5-1V7.200M8.200 10.600c.5-2 2.100-3.200 4-3.200 3.900 0 7.100 2.700 7.100 6 0 1.500-1 2.400-2.600 2.400h-4.300c-1.900 0-3.200-1-3.600-2.700zM14 7.700v2.800c0 .6.400 1 1 1h3.800M8.700 19.200h9.500M11.300 15.800v3.400M15.700 15.800v3.400"/>',
    k_space: '<path d="M12 2.700c2.800 2.300 4.200 5.300 4.200 8.900 0 1.700-.3 3.300-.8 4.800H8.600c-.5-1.500-.8-3.100-.8-4.800 0-3.600 1.400-6.600 4.200-8.900zM7.900 12.200l-2.900 3v4l3.300-2M16.100 12.200l2.900 3v4l-3.300-2M10.400 19.300l1.600 2 1.600-2"/><circle cx="12" cy="9.500" r="1.700"/>',
    k_flying: '<path d="M7.300 12.600l1.700-2.700c.4-.6.900-.9 1.600-.9h2.800c.7 0 1.200.3 1.600.9l1.700 2.700"/><rect x="5.800" y="12.600" width="12.400" height="4" rx="2"/><path d="M1.800 10.500h5M17.200 10.500h5M4.300 10.500v4.100h1.500M19.700 10.500v4.100h-1.500M9 20.200h.01M12 20.200h.01M15 20.200h.01"/>',
    k_boats: '<path d="M2.500 12.500h19l-2.500 4.200c-.3.500-.8.800-1.400.8H6.400c-.7 0-1.300-.4-1.600-1zM7 12.500l2-4.200h4.300l3.900 4.200M2.800 20.800c1.500 0 1.500-1 3.100-1s1.500 1 3 1 1.500-1 3.100-1 1.500 1 3 1 1.500-1 3.100-1 1.500 1 3.100 1"/>',
    k_ships: '<path d="M1.800 14h20.400l-2 4.700c-.2.500-.7.800-1.200.8H5.500c-.6 0-1.200-.4-1.400-1zM6 14v-3.200h3.300V7.600h4.200v3.200h3.300V14M11.400 7.600V3.500M9.300 5.200h4.200M16.800 12.200h4"/>',
    k_machines: '<rect x="2.800" y="16.300" width="11.400" height="4.200" rx="2.100"/><path d="M4.800 16.300V11c0-.6.500-1.100 1.100-1.100h3.200c.5 0 .9.200 1.100.7l1.900 3.500v2.200M10.700 11.400L15.500 4.500l4.700 6M20.200 10.500l1.300 3.300c-1.900.8-3.600.4-4.700-1.100z"/>',
    search: '<circle cx="10.800" cy="10.800" r="6.300"/><path d="M15.500 15.500l4.500 4.500"/>', rows: '<rect x="3.800" y="4.500" width="6" height="6" rx="1.500"/><rect x="3.800" y="13.500" width="6" height="6" rx="1.500"/><path d="M13.500 6h6.700M13.500 9h4M13.500 15h6.700M13.500 18h4"/>', tiles_: '<rect x="4" y="4" width="16" height="9.500" rx="2"/><path d="M4 17.200h9M4 20.500h6"/>',
  });
  // Until a file says its shelf: the first fifteen, and the cars Codex made.
  const FIRST = { supercar: 'sports', hypercar: 'sports', 'gt-coupe': 'sports', 'race-gt': 'sports', formula: 'sports', muscle: 'sports', 'hatch-rally': 'sports', 'sedan-lux': 'cars', 'sedan-sport': 'cars', 'suv-lux': 'offroad', 'suv-box': 'offroad', 'offroad-4x4': 'offroad', suv: 'offroad', pickup: 'trucks', semi: 'trucks', 'truck-6x6': 'trucks' };
  BV.catOf = (v) => (v.category in NAMES ? v.category : FIRST[v.id.replace(/^codex-|-test$/g, '')] || 'other');
  BV.catName = (v) => NAMES[BV.catOf(v)];

  const P = Ui.prototype, MAKER = { claude: 'Only made by Claude', codex: 'Only made by Codex', pairs: 'Pairs: the same car by both' };

  // ---- pictures
  P.readThumbs = function () { try { return JSON.parse(localStorage.getItem('bhippi-vehicle-thumbs')) || {}; } catch (e) { return {}; } };
  P.thumbOf = function (v) { const t = this.thumbs[v.id]; return v.thumb || (t && t.b === v.bytes ? t.u : null); };
  P.keepThumb = function (i) {
    const s = this.app.slots[i], v = this.app.entry(s.id), c = s.car; if (!v || !c || c.entry !== v || this.thumbOf(v) || s.place.name !== 'studio' || c.paint || Object.values(c.level).some(Boolean) || c.own.length || c.sway || c.poseN || c.lift || (c.swims && !c.water)) return;
    const u = this.app.thumb(i); if (!u) return; this.thumbs[v.id] = { b: v.bytes, u }; try { localStorage.setItem('bhippi-vehicle-thumbs', JSON.stringify(this.thumbs)); } catch (e) { /* no room: only for now */ }
    for (const im of [...this.root.querySelectorAll(`[data-thumb="${CSS.escape(v.id)}"]`), ...[this.cards.get(v.id)].filter(Boolean).map((e) => e.firstChild)]) this.paintThumb(im, u);
  };
  P.paintThumb = function (e, u) { let im = e.querySelector('img'); if (!im) { im = h('img', { alt: '', decoding: 'async', draggable: false }); im.addEventListener('load', () => e.classList.add('has')); im.addEventListener('error', () => { const of = im.of, n = ++im.n; if (n > 4 || of.startsWith('data:')) im.remove(); else setTimeout(() => { if (im.of === of) im.src = of + '?' + n; }, 200 * n); }); e.append(im); } if (im.of !== u) { im.of = u; im.n = 0; im.src = u; } };
  P.thumb = function (v, cls = '', list = false) {
    const e = h('div', { class: 'thumb ' + cls, 'data-thumb': v.id, html: svg('k_' + BV.catOf(v), 28) });
    if (!this.looks) { const go = (es, o) => { for (const x of es) if (x.isIntersecting) { o.unobserve(x.target); const w = this.app.entry(x.target.dataset.thumb), u = w && this.thumbOf(w); if (u) this.paintThumb(x.target, u); } }; this.looks = [new IntersectionObserver(go), new IntersectionObserver(go, { root: this.elCards, rootMargin: '500px 0px' })]; }
    this.looks[list ? 1 : 0].observe(e); return e;
  };

  // ---- what is shown
  P.fits = function (v, but = '') {
    if (but !== 'cat' && this.cat !== 'all' && BV.catOf(v) !== this.cat) return false; if (this.by === 'pairs' ? !this.inPair.has(v.id) : this.by && v.maker !== this.by) return false; if (!this.words.length) return true;
    let t = this.hay.get(v.id); if (t === undefined) { t = [v.name, v.kind, v.about, BV.catName(v), BV.MAKERS[v.maker], v.id].filter(Boolean).join(' ').toLowerCase(); this.hay.set(v.id, t); } return this.words.every((w) => t.includes(w));
  };
  P.pairsOf = function () { const m = new Map(); for (const v of this.app.list) if (v.pair) { const p = m.get(v.pair) || {}; p[v.maker] = v; m.set(v.pair, p); } return [...m].filter(([, p]) => p.claude && p.codex); };
  // Shelf by shelf, as they stand in the list.
  P.shelves = function () { const m = new Map(); for (const v of this.app.list) if (this.fits(v)) { const k = BV.catOf(v); if (!m.has(k)) m.set(k, []); m.get(k).push(v); } return [...m].sort((a, b) => PLACE[a[0]] - PLACE[b[0]]); };
  P.shown = function () { return this.shelves().flatMap(([, l]) => l); };

  P.buildList = function () {
    this.cat = 'all'; this.by = ''; this.words = []; this.hay = new Map(); this.cards = new Map(); this.spots = new Map(); this.inPair = new Set(this.pairsOf().flatMap(([, p]) => [p.claude.id, p.codex.id])); try { this.dense = localStorage.getItem('bhippi-vehicle-rows') === '1'; } catch (e) { this.dense = false; }
    this.elRail = h('nav', { class: 'rail', 'aria-label': 'Kinds of vehicle' }); this.elCards = h('div', { class: 'cards' });
    this.elRail.append(...[['all', 'All vehicles'], ...CATS.filter(([k]) => this.app.list.some((v) => BV.catOf(v) === k))].map(([k, name]) => h('button', { type: 'button', class: 'cat', tip: name, 'data-cat': k, html: svg('k_' + k, 19) + '<span></span>', onclick: () => this.pickList({ cat: this.cat === k ? 'all' : k }) })));
    this.elBy = h('div', { class: 'by' }, ['claude', 'codex', 'pairs'].map((k) => h('button', { type: 'button', class: 'ib', 'data-by': k, html: k === 'pairs' ? svg('pairs') : `<i class="shape ${k}"></i>`, onclick: () => this.pickList({ by: this.by === k ? '' : k }) })));
    this.elFind = h('input', { type: 'text', placeholder: 'Search', spellcheck: false, autocomplete: 'off', 'aria-label': 'Search by name, kind or words', oninput: () => this.pickList({ words: this.elFind.value }) });
    this.elFind.addEventListener('keydown', (e) => { if (e.key === 'Enter') { const v = this.shown()[0]; if (v) this.open(v.id); } else if (e.key === 'Escape' && this.elFind.value) { e.stopPropagation(); this.pickList({ words: '' }); } });
    this.bWipe = button('close', 'Clear the search', () => { this.pickList({ words: '' }); this.elFind.focus(); }, { size: 13 }); this.bRows = button('rows', '', () => { this.dense = !this.dense; try { localStorage.setItem('bhippi-vehicle-rows', this.dense ? '1' : '0'); } catch (e) { /* only for now */ } this.fillList(true); });
    this.elCount = h('span', { class: 'count' });
    this.elList.append(this.elRail, h('div', { class: 'shelf' }, h('header', {}, h('h1', {}, 'Vehicles'), this.elCount, h('span', { class: 'grow' }), this.elBy), h('div', { class: 'seek' }, h('label', { class: 'find', html: svg('search', 15) }, this.elFind, this.bWipe), this.bRows), this.elCards));
    this.fillList();
  };
  P.listKey = function () { return [this.cat, this.by, this.words.join(' '), this.dense].join('|'); };
  // One of: cat, by, words. The address keeps it.
  P.pickList = function (q) {
    if ('cat' in q) this.cat = q.cat === 'all' || CATS.some(([k]) => k === q.cat) ? q.cat : 'all'; if ('by' in q) this.by = q.by in MAKER ? q.by : ''; if ('words' in q) { if (this.elFind.value !== q.words) this.elFind.value = q.words; this.words = q.words.toLowerCase().split(/\s+/).filter(Boolean); }
    this.fillList(); this.address();
  };
  P.card = function (v) {
    let e = this.cards.get(v.id); if (e) return e;
    e = h('button', { class: 'item', type: 'button', 'data-id': v.id, onclick: () => this.open(v.id) }, this.thumb(v, '', true), h('span', { class: 'mark' }), h('span', { class: 'beside', tip: 'Show beside the one in view', html: svg('compare', 15), onclick: (x) => { x.stopPropagation(); this.beside(v.id); } }), h('span', { class: 'words' }, h('b', {}, v.name), v.kind && v.kind !== v.name ? h('small', {}, v.kind) : null), tag(v.maker, true));
    this.cards.set(v.id, e); return e;
  };
  P.fillList = function (stay) {
    const all = this.app.list, n = {}, by = { claude: 0, codex: 0 }; for (const v of all) { if (this.fits(v, 'cat')) { n.all = (n.all || 0) + 1; const k = BV.catOf(v); n[k] = (n[k] || 0) + 1; } by[v.maker]++; }
    for (const b of this.elRail.children) { const k = b.dataset.cat; press(b, k === this.cat); b.lastChild.textContent = n[k] || 0; b.classList.toggle('nil', !n[k]); }
    for (const b of this.elBy.children) { const k = b.dataset.by; press(b, k === this.by); say(b, `${MAKER[k]} (${k === 'pairs' ? this.inPair.size / 2 : by[k]})`); }
    const shelves = this.shelves(), many = shelves.reduce((s, [, l]) => s + l.length, 0); this.elCount.textContent = many; this.bWipe.hidden = !this.elFind.value; this.elCards.classList.toggle('dense', this.dense); this.bRows.innerHTML = svg(this.dense ? 'tiles_' : 'rows'); say(this.bRows, this.dense ? 'Large pictures' : 'Small pictures, more on one page');
    const head = (text, count, more) => h('h2', { class: 'shelfname' }, h('span', {}, text), more || h('i', {}, String(count))); let out;
    if (this.by === 'pairs') out = this.pairsOf().filter(([, p]) => this.fits(p.claude) || this.fits(p.codex)).flatMap(([k, p]) => [head(BV.pairName(k), 2, button('compare', 'Show both side by side', () => this.app.compare(p.claude.id, p.codex.id), { size: 15 })), this.card(p.claude), this.card(p.codex)]);
    else out = shelves.flatMap(([k, l]) => [head(NAMES[k], l.length), ...l.map((v) => this.card(v))]);
    if (!out.length) out = [h('div', { class: 'nothing', html: svg('search', 22) }, h('b', {}, 'Nothing found'), h('small', {}, this.words.length ? `No vehicle fits “${this.elFind.value.trim()}”${this.cat === 'all' ? '' : ' here'}.` : 'No vehicle fits this choice.'), button('undo', 'Show all vehicles again', () => this.pickList({ cat: 'all', by: '', words: '' }), { label: 'Show all', class: 'words' }))];
    // Every choice keeps the place it was left at.
    if (this.shelf !== undefined) this.spots.set(this.shelf, this.elCards.scrollTop); this.shelf = this.listKey(); this.elCards.replaceChildren(...out); this.syncList(); if (stay) this.reveal(); else this.elCards.scrollTop = this.spots.get(this.shelf) || 0;
  };
  P.syncList = function () {
    if (!this.elCards) return; const slots = this.app.slots, ids = slots.map((s) => s.id);
    for (const [id, e] of this.cards) {
      const i = ids.indexOf(id), s = slots[i], on = i >= 0, busy = on && (s.busy || !!s.bake) && !(s.car && s.car.entry.id === id); if (e.was !== on + '' + busy) { e.was = on + '' + busy; e.classList.toggle('on', on); e.classList.toggle('busy', busy); }
      const q = this.notes.of(id), has = this.notes.has(id), said = has ? q.stars || 'x' : ''; if (e.said !== said) { e.said = said; const m = e.children[1]; m.classList.toggle('on', has); m.innerHTML = q.stars ? svg('star', 11) + q.stars : has ? svg('talk', 11) : ''; }
    }
    const first = ids.join(); if (this.inView !== first) { this.inView = first; this.address(); }
  };
  P.reveal = function (smooth) { const e = this.cards.get(this.app.slots[this.app.active].id); if (e && e.isConnected) { const b = e.getBoundingClientRect(), c = this.elCards.getBoundingClientRect(), top = b.top - c.top - 34, end = b.bottom - c.bottom + 10; if (top < 0 || end > 0) this.elCards.scrollBy({ top: top < 0 ? top : end, behavior: smooth ? 'smooth' : 'instant' }); } };
  P.open = function (id) { if (this.app.comparing) this.app.show(id, this.app.active, true); else this.app.show(id, 0); if (this.small) { this.listOpen = false; this.layout(); } };
  P.beside = function (id) { const s = this.app.slots, now = s[0].id; if (this.app.comparing) this.app.show(id, 1 - this.app.active, true); else if (now === id) this.toast('info', 'This one is in view already.'); else this.app.compare(now, id); };
  P.step = function (by) { let l = this.by === 'pairs' ? this.pairsOf().flatMap(([, q]) => [q.claude, q.codex]) : this.shown(); if (!l.length) l = this.app.list; const id = this.app.slots[this.app.active].id, i = l.findIndex((v) => v.id === id), v = i < 0 ? l[0] : l[(i + by + l.length) % l.length]; if (v) { this.open(v.id); this.reveal(true); } };

  // ---- the address keeps the choice, so that a link opens it again
  P.address = function () {
    if (!this.linked) return; const s = this.app.slots, q = new URLSearchParams(); if (this.cat !== 'all') q.set('cat', this.cat); if (this.by) q.set('by', this.by); if (this.words.length) q.set('find', this.words.join(' ')); if (s[0].id) q.set('id', s[0].id); if (s[1] && s[1].id) q.set('with', s[1].id);
    const t = '#' + q; if (t !== location.hash) { this.wrote = t; const to = location.href.split('#')[0] + t; try { history.replaceState(history.state, '', to); } catch (e) { location.replace(to); } }
  };
  P.fromAddress = async function (get, first) {
    this.linked = false; this.cat = get('cat') in NAMES ? get('cat') : 'all'; this.by = get('by') in MAKER ? get('by') : ''; const words = get('find') || ''; this.elFind.value = words; this.words = words.toLowerCase().split(/\s+/).filter(Boolean); this.fillList();
    const a = this.app, id = a.entry(get('id')) ? get('id') : first ? (this.shown()[0] || a.list[0]).id : a.slots[0].id, other = get('with'), work = a.entry(other) && other !== id ? a.compare(id, other) : a.comparing ? a.single(id) : id !== a.slots[0].id || first ? a.show(id, 0) : null;
    this.syncList(); this.reveal(); this.linked = true; this.address(); await work;
  };
})();
