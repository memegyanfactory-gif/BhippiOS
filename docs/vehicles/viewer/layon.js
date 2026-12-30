// A material of the library on any part of any piece: taken in hand, laid on by
// a click in its true size, made bigger or turned, taken off again. What lies
// where is kept in this browser; the pieces' own files stay as they are.
'use strict';
(() => {
  const BV = window.BV, { Ui, svg } = BV, { h, button, press, slider, group } = BV.dom, P = Ui.prototype, KEPT = BV.KEPT, twin = (o) => JSON.parse(JSON.stringify(o)), size = (k) => (k < 0.995 || k > 1.005 ? (k < 10 ? k.toFixed(2) : k.toFixed(0)) + ' times' : 'true size');

  // ---- on the model
  // Bigger or smaller than it is in the real world, and turned.
  const fitted = (w) => { const s = twin(w.spec), lib = BV.Look.lib().surfaces, k = w.scale || 1; for (const l of s.layers) { const b = lib[l.surface]; if (!b) continue; if (k !== 1) l.size = (l.size || b.size) * k; if (w.turn && l === s.layers[0]) l.turn = (l.turn || 0) + w.turn; if (l.mask && k !== 1 && l.mask.noise_size) l.mask.noise_size *= k; } return s; };
  const same = (a, b) => a && b && a.id === b.id && (a.scale || 1) === (b.scale || 1) && (a.turn || 0) === (b.turn || 0) && JSON.stringify(a.spec) === JSON.stringify(b.spec);
  // Once it can be drawn the picture is drawn anew, with its light.
  const heard = (car, look) => { const a = BV.app, since = performance.now(), look_ = () => { if (car.gone || ![...car.looks.values()].includes(look)) return; if (!look.ready()) { if (performance.now() - since < 90000) setTimeout(look_, 50); return; } look.refresh(look.quick); BV.lookTold(car); car.coatN++; a.tell('laid', car); a.soon(car); a.redraw(); }; look_(); };
  const drop = (car, look) => { if (look && look !== car.look && ![...car.looks.values()].includes(look)) look.free(); };
  // `what`: { id, name, spec, scale, turn }. Parts that wear the same share it.
  BV.layOn = (car, i, what) => {
    const looks = (car.looks = car.looks || new Map()), was = looks.get(i), plain = (car.plain = car.plain || new Map()); if (!plain.has(i)) plain.set(i, car.mats[i].u.slice(0, 8)); let look = [...looks.values()].find((l) => l.what && same(l.what, what));
    if (!look) { look = new BV.Look(car.g, fitted(what)); look.foreign = true; look.told(); look.what = { ...what, spec: twin(what.spec) }; look.warm(); } looks.set(i, look); if (was !== look) drop(car, was);
    if (!car.freeing) { car.freeing = true; const free = car.free.bind(car); car.free = () => { for (const l of new Set(car.looks.values())) l.free(); free(); }; } heard(car, look); return look;
  };
  BV.layOff = (car, i) => { const looks = car.looks, l = looks && looks.get(i); if (!l) return; looks.delete(i); drop(car, l); car.mats[i].u.set(car.plain.get(i), 0); car.coatN++; const a = BV.app; a.soon(car); a.redraw(); a.tell('laid', car); };
  // The same on all parts it lies on, a little changed.
  BV.layAgain = (car, look, d, quick) => { Object.assign(look.what, d); look.quick = !!quick; look.change(fitted(look.what)); if (!quick) heard(car, look); BV.app.redraw(); };
  // ---- a part by its name: what a maker calls `paint_2` is "Paint 2"
  const called = (m) => { const t = String(m.name || 'part').replace(/^tone(\d+)(_in)?$/, (_, n, inside) => `part ${n - 18}${inside ? ', inside' : ''}`).replace(/[_\-.]+/g, ' ').replace(/\s+/g, ' ').trim(); return t[0].toUpperCase() + t.slice(1); }, partsOf = (car, i) => car.list.filter((q) => q.mat === i).length;
  const tie = (car, i) => i + ' ' + (car.mats[i].name || '');
  const keep = (car) => { const all = KEPT.read(), l = [...(car.looks || [])].filter(([, k]) => k.what).map(([i, k]) => { const lib = BV.app.entry(k.what.id), own = lib && JSON.stringify(lib.look) === JSON.stringify(k.what.spec); return { on: tie(car, i), id: k.what.id, name: k.what.name, scale: k.what.scale, turn: k.what.turn, ...(own ? {} : { spec: k.what.spec }) }; }); if (l.length) all.laid[car.entry.id] = l; else delete all.laid[car.entry.id]; KEPT.write(); };
  // What was laid on it before comes back with it.
  const again = (car) => { if (!car || car.relaid || car.entry.look) return; car.relaid = true; for (const q of KEPT.read().laid[car.entry.id] || []) { const i = car.mats.findIndex((_, k) => tie(car, k) === q.on), e = BV.app.entry(q.id), spec = q.spec || (e && e.look); if (i >= 0 && spec) BV.layOn(car, i, { id: q.id, name: q.name, spec, scale: q.scale, turn: q.turn }); } };

  // ---- in hand
  P.carry = function (entry, spec) {
    const a = this.app, now = a.entry(a.slots[a.active].id); this.closePop(); if (a.pinning) this.pinning(false); if (a.tools.on) a.tools.pick(a.tools.on); this.hand = { id: entry.id, name: entry.name, entry, spec: twin(spec || entry.look), scale: 1, turn: 0 }; this.handDid = []; a.laying = true; document.body.classList.add('aiming');
    // A material lies on nothing of its own: on to a piece that takes it.
    if (!now || now.look) { const to = (this.lastPiece && a.entry(this.lastPiece)) || a.entry('sedan-sport') || a.list.find((v) => !v.look); if (to) this.open(to.id); }
    if (this.small) { this.panelOpen = false; this.layout(); } this.handCard();
  };
  P.putDown = function () { const a = this.app; a.laying = false; this.hand = null; document.body.classList.toggle('aiming', !!a.tools.on || !!a.pinning); this.ring(null); if (this.elHand) this.elHand.classList.remove('on'); this.stack(); };
  P.handCard = function () {
    const w = this.hand; if (!w) return; if (!this.elHand) { this.elHand = h('div', { class: 'pill hand' }); this.root.append(this.elHand); } this.handWord = h('small', {}, 'Click the part it belongs on'); this.handBack = button('undo', 'Take the last one off again', () => { const d = this.handDid.pop(); if (d && !d.car.gone) { if (d.was) BV.layOn(d.car, d.i, d.was); else BV.layOff(d.car, d.i); keep(d.car); this.laidNow(); } this.handBack.disabled = !this.handDid.length; }, { disabled: !this.handDid.length });
    this.elHand.replaceChildren(this.matDab(w.entry), h('div', { class: 'words' }, h('b', {}, w.name), this.handWord), h('span', { class: 'sep' }), button('swap', 'Another material', (e) => this.matPop(e.currentTarget, { title: 'Take in hand', go: (m) => this.carry(m, null) })), this.handBack, button('close', 'Put it down [Esc]', () => this.putDown())); this.elHand.classList.add('on'); this.stack();
  };
  P.laidNow = function () { if (this.live && this.live.laid) this.renderPanel(); };
  P.layHere = function (e) {
    const x = this.app.hands ? this.app.hands.pick(e) : null, w = this.hand; if (!x || !w) return; if (x.car.entry.look) { this.toast('info', 'That is a preview shape. Open a car, a building or another piece.'); return; } const i = x.prim.mat, was = x.car.looks && x.car.looks.get(i); this.handDid.push({ car: x.car, i, was: was && was.what ? { ...was.what } : null }); this.handBack.disabled = false;
    BV.layOn(x.car, i, { id: w.id, name: w.name, spec: w.spec, scale: w.scale, turn: w.turn }); keep(x.car); this.handWord.textContent = `Laid on: ${called(x.car.mats[i])}`; this.laidNow();
  };

  // ---- in the panel of a piece: what lies on it
  P.panelLaid = function (c) {
    if (c.entry.look) return; this.live.laid = true; const by = new Map(); for (const [i, l] of c.looks || []) if (l.what) (by.get(l) || by.set(l, []).get(l)).push(i); const open = this.laidOpen && by.has(this.laidOpen) ? this.laidOpen : by.size === 1 ? by.keys().next().value : null;
    const lines = [...by].flatMap(([l, on]) => {
      const e = this.app.entry(l.what.id), one = l === open, row = h('div', { class: 'layer' + (one ? ' on' : '') }, h('button', { type: 'button', class: 'pick_', onclick: () => { this.laidOpen = one ? null : l; this.renderPanel(); } }, e ? this.matDab(e) : h('i', { class: 'dab', style: `--c:${BV.MIXER.wholeOf(l.what.spec)}` }), h('span', { class: 'words' }, h('b', {}, l.what.name), h('small', {}, on.map((i) => called(c.mats[i])).join(', ')))), button('trash', 'Take it off', () => { for (const i of on) BV.layOff(c, i); keep(c); this.renderPanel(); }, { size: 15 }));
      if (!one) return [row]; const put = (d, quick) => { BV.layAgain(c, l, d, quick); if (!quick) keep(c); };
      return [row, h('div', { class: 'under' }, slider({ name: 'Size', icon: 'size', min: -3, max: 3, step: 0.05, value: Math.log2(l.what.scale || 1), show: (v) => size(2 ** v), tip: 'Bigger or smaller than it is in the real world', go: (v) => put({ scale: 2 ** v }, true), done: (v) => put({ scale: 2 ** v }) }), slider({ name: 'Turn', icon: 'turn', min: -90, max: 90, step: 5, value: l.what.turn || 0, show: (v) => Math.round(v) + '°', go: (v) => put({ turn: v }, true), done: (v) => put({ turn: v }) }), h('div', { class: 'line' }, e ? button('layers', 'Open it in the mixer', () => this.open(e.id), { label: 'Mixer', class: 'words small_', size: 14 }) : null, e ? button('roller', 'Lay it on another part too', () => this.carry(e, l.what.spec), { label: 'More parts', class: 'words small_', size: 14 }) : null))];
    });
    // What lies under a material is not seen: the colours of the paint wait below it.
    const cover = c.looks && c.looks.has(c.main) && c.looks.get(c.main).what; if (cover) for (const e of this.elBody.children) { e.classList.add('covered'); e.setAttribute('inert', ''); } this.elBody[cover ? 'prepend' : 'append'](group('Materials from the library', ...(lines.length ? [h('div', { class: 'layers' }, lines)] : []), h('p', { class: 'hint', html: svg('info', 14) + `<span>${lines.length ? 'Only to look at, on this page' : 'Try any material on any part of it, in its true size. Only to look at'}: its own files stay as they are.</span>` }), h('div', { class: 'line' }, button('roller', 'Choose a material, then click a part', (e) => this.matPop(e.currentTarget, { title: 'Take in hand', go: (m) => this.carry(m, null) }), { label: 'Choose a material', class: 'words' }), by.size > 1 ? button('undo', 'Take all of them off', () => { for (const i of [...c.looks.keys()]) BV.layOff(c, i); keep(c); this.renderPanel(); }, { label: 'All off', class: 'words' }) : null)));
  };

  // ---- the page tells
  const was = P.listenAll; P.listenAll = function () {
    was.call(this); const a = this.app; a.listen('state', () => { const v = a.entry(a.slots[a.active].id); if (v && !v.look) this.lastPiece = v.id; }); a.listen('car', (i) => again(a.slots[i].car)); a.listen('tap', (e) => { if (a.laying) this.layHere(e); }); a.listen('laid', () => { if (this.live && this.live.busy) this.live.busy.hidden = true; });
    a.listen('hover', (x) => { if (a.laying && this.handWord) this.handWord.textContent = x && !x.car.entry.look ? `${called(x.car.mats[x.prim.mat])}${partsOf(x.car, x.prim.mat) > 1 ? ', all of it' : ''}` : 'Click the part it belongs on'; });
  };
})();
