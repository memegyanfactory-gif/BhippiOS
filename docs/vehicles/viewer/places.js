// The places a game can use in a house or on a piece of furniture: loot, seats,
// beds, cover, ways to climb. An icon button shows them as small marks.
'use strict';
(() => {
  const BV = window.BV, { V, M, svg } = BV, { h, button, say, press } = BV.dom, P = BV.Ui.prototype;
  Object.assign(BV.ICON, {
    spots: '<circle cx="5.800" cy="18" r="1.900"/><circle cx="18.200" cy="18" r="1.900"/><path d="M12 15.300s-4.200-3.600-4.200-7a4.200 4.200 0 0 1 8.400 0c0 3.400-4.200 7-4.200 7z"/><circle cx="12" cy="8.300" r="1.200"/>',
    p_loot: '<path d="M12 3.500l7.500 4.200v8.600L12 20.500l-7.500-4.200V7.700z"/><path d="M4.500 7.700L12 12l7.500-4.300M12 12v8.500"/>', p_sit: '<path d="M7.200 4v9.200h9.300M7.200 13.200L6.300 20M16.500 13.200l1 6.800M16.500 13.200v-1.700H7.200"/>',
    p_lie: '<path d="M3.500 19V6.500M3.500 16h17v3M20.500 16v-2.500a2.700 2.700 0 0 0-2.700-2.700h-7.300V16"/><circle cx="6.900" cy="12.600" r="1.700"/>', p_cover: '<path d="M12 3.500l7 2.500v5.500c0 4.300-2.900 7.400-7 9-4.100-1.600-7-4.700-7-9V6z"/>', p_climb: '<path d="M8 3.500v17M16 3.500v17M8 7.500h8M8 12h8M8 16.500h8"/>',
  });
  const NAMES = { loot: ['Loot', 'Loot'], sit: ['Seat', 'Seats'], lie: ['Bed', 'Beds'], cover: ['Cover', 'Cover'], climb: ['Climb', 'Ways to climb'] }, name = (n, many) => (NAMES[n] || [n, n])[many ? 1 : 0], sign = (n) => ('p_' + n in BV.ICON ? 'p_' + n : 'spots');
  const TELL = 'Places a game can use: loot, seats, beds, cover [K]';

  const bar = P.buildBar; P.buildBar = function () { bar.call(this); this.poiEls = []; this.bSpots = button('spots', TELL, () => this.showSpots()); this.bSpots.hidden = true; this.bParts.after(this.bSpots); };
  const fit = P.fitBar; P.fitBar = function () { fit.call(this); const c = this.app.car; if (c) this.bSpots.hidden = !c.places.length; };
  const hear = P.listenAll; P.listenAll = function () { hear.call(this); const a = this.app, on = (still) => () => { if (this.poiOn) this.placeSpots(still); }; a.listen('frame', on(false)); a.listen('rest', on(true)); a.listen('parts', on(true)); this.moreKeys.k = () => { if (!this.bSpots.hidden) this.showSpots(); }; };
  P.showSpots = function (on = !this.poiOn) { this.poiOn = on; press(this.bSpots, on); say(this.bSpots, on ? 'Hide the places [K]' : TELL); this.placeSpots(true); };

  // What lies behind a wall is a faint dot, what is far off has no name.
  P.placeSpots = function (still) {
    const a = this.app, s = a.slots[a.active], c = s && s.car, box = this.elPins; if (!c || !this.poiOn || this.hidden || !s.view.vp || !c.places.length) { for (const e of this.poiEls) e.remove(); this.poiEls = []; this.poiOf = null; return; }
    if (this.poiOf !== c) { for (const e of this.poiEls) e.remove(); this.poiOf = c; this.poiEls = c.places.map((p) => { const e = h('div', { class: 'poi ' + p.n, html: svg(sign(p.n), 13) + '<span></span>' }); e.lastChild.textContent = name(p.n); box.append(e); return e; }); this.poiAt = 0; }
    const W = a.canvas.clientWidth, H = a.canvas.clientHeight, half = a.slots.length > 1 ? W / 2 : W, off = a.active * half, f = a.free(a.active), { vp, eye } = s.view.camera({ ...a.camOf(s), sx: f.sx, sy: f.sy }, null), now = performance.now(), see = still || now - this.poiAt > 140, far = Math.max(9, 3 * c.big); if (see) this.poiAt = now;
    c.places.forEach((p, i) => {
      const e = this.poiEls[i], q = [p.at[0], p.at[1] + 0.03, p.at[2]], k = M.at(vp, q), x = k[0] * 0.5 + 0.5, y = 0.5 - k[1] * 0.5, on = k[3] > 0 && x > 0 && x < 1 && y > 0 && y < 1; e.style.display = on ? '' : 'none'; if (!on) return;
      e.style.transform = `translate(${(off + x * half).toFixed(1)}px,${(y * H).toFixed(1)}px)`; if (see) { const d = V.sub(q, eye), l = V.len(d), t = c.tree ? BV.cast(c.tree, eye, V.mul(d, 1 / l), l - Math.min(0.06, 0.1 * l), false) : null; e.classList.toggle('behind', !!t); e.classList.toggle('far', l > far); }
    });
  };

  // How many of each, among the facts.
  const facts = P.panelFacts; P.panelFacts = function (v, c) {
    facts.call(this, v, c); if (!c || !c.places.length) return; const n = new Map(); for (const p of c.places) n.set(p.n, (n.get(p.n) || 0) + 1);
    this.elBody.append(h('section', { class: 'group' }, h('h3', {}, 'Places for a game'), [...n].map(([k, m]) => h('div', { class: 'kv' }, h('span', { class: 'signed', html: svg(sign(k), 14) }, name(k, m > 1)), h('b', {}, String(m))))));
  };
})();
