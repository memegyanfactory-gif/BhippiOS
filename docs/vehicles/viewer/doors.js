// What moves on a house or a piece of furniture, by its name: one slider for all
// windows, a number for each of them, and a press on the thing itself opens that
// one alone. Fans turn by themselves while it is alive.
'use strict';
(() => {
  const BV = window.BV, { svg } = BV, { h, button, say, press, slider } = BV.dom, P = BV.Ui.prototype;

  // What a press opens: doors, windows, drawers; not what turns by itself. Shut
  // is where it stands in the file; a range may run backwards.
  const opens = (m) => { while (m && (m.by || m.kind === 'spin' || m.hi - m.lo < 1e-6)) m = m.up; return m || null; };
  const rest = (m) => Math.max(m.lo, Math.min(m.hi, 0)), wide = (m) => (Math.abs(m.hi - rest(m)) > Math.abs(m.lo - rest(m)) ? m.hi : m.lo), open = (m) => Math.abs(m.v - rest(m)) > 1e-3;
  const one = (m) => m.title.toLowerCase().replace(/([^s])s$/, '$1');
  Object.assign(BV, { opens, partRest: rest, partWide: wide, partOpen: open, partOne: one });

  const LIVE = ['Live: what turns by itself turns [A]', 'Hold it still [A]'];
  const bar = P.buildBar; P.buildBar = function () { bar.call(this); const a = this.app; this.bLive = button('o_live', LIVE[0], () => a.setEngine(a.lamps.engine > 0.005 ? 0 : 0.6)); this.bLive.hidden = true; this.bParts.after(this.bLive); };
  const fit = P.fitBar; P.fitBar = function () { fit.call(this); const c = this.app.car, some = !!c && c.rooted && c.moves.some((m) => m.by === 'engine'), on = this.app.lamps.engine > 0.005; this.bLive.hidden = !some; press(this.bLive, on); say(this.bLive, LIVE[on ? 1 : 0]); };
  const parts = P.partsPop; P.partsPop = function (b) { const c = this.app.car; if (c && c.rooted && !b.hidden) this.doorsPop(b); else parts.call(this, b); };
  const hear = P.listenAll; P.listenAll = function () {
    hear.call(this); const a = this.app; this.moreKeys.a = () => { if (!this.bLive.hidden) this.bLive.click(); else if (!this.bFlash.hidden) this.bFlash.click(); }; this.elFelt = h('div', { class: 'felt' }); this.root.append(this.elFelt);
    a.listen('tap', (e) => { if (!a.laying) this.tapped(e); }); a.canvas.addEventListener('pointermove', (e) => this.fingers(e)); a.canvas.addEventListener('pointerleave', () => this.fingers(null)); a.listen('press', () => this.fingers(null));
  };

  // A press on a door, a window or a drawer opens it, another one shuts it. It
  // waits a moment: two presses go closer.
  P.tapped = function (e) {
    const a = this.app; clearTimeout(this.tapping); if (a.tools.on || a.pinning) return; if (this.tapAt && performance.now() - this.tapAt < 320) { this.tapAt = 0; return; } this.tapAt = performance.now();
    const x = { clientX: e.clientX, clientY: e.clientY }; this.tapping = setTimeout(() => { const hit = a.hands.pick(x), c = hit && hit.car, m = c && c.rooted ? opens(hit.prim.group.move) : null; if (!m) return; if (c.playing) a.play(c, false); a.swing(c, [m], (q) => (open(q) ? rest(q) : wide(q))); }, 240);
  };
  // Over something that opens the pointer says so.
  P.fingers = function (e) {
    const a = this.app, c = a.slots[0] && a.slots[0].car, on = e && c && c.rooted && c.moves.length && !e.buttons && e.pointerType !== 'touch' && !a.tools.on && !a.pinning && !(a.world && a.world.on); if (!on) { clearTimeout(this.feels); this.feels = 0; if (this.felt) { this.felt = null; a.canvas.style.cursor = ''; this.elFelt.classList.remove('on'); } this.feltAt = null; return; }
    this.feltAt = { clientX: e.clientX, clientY: e.clientY }; this.elFelt.style.transform = `translate(${e.clientX + 14}px,${e.clientY + 18}px)`; if (this.feels) return;
    this.feels = setTimeout(() => { this.feels = 0; if (!this.feltAt || a.goal) return; const hit = a.hands.pick(this.feltAt), m = hit && opens(hit.prim.group.move); this.felt = m; a.canvas.style.cursor = m ? 'pointer' : ''; if (m) this.elFelt.textContent = `${open(m) ? 'Shut' : 'Open'} the ${one(m)}`; this.elFelt.classList.toggle('on', !!m); }, 110);
  };

  // ---- all that opens, by kind: one slider for all windows, a number for each
  const SIDE = /( left| right)$|^(left|right) /i, KIND = [[/window|shutter|screen|awning/i, 'o_window'], [/drawer/i, 'o_drawer'], [/cupboard|wardrobe|locker|fridge|oven/i, 'o_box'], [/garage|barn|gate|roof door/i, 'o_gate'], [/lift/i, 'lift'], [/ladder|stair/i, 'p_climb'], [/fan/i, 'rotor'], [/lid/i, 'o_drawer'], [/door/i, 'open']];
  Object.assign(BV.ICON, { o_window: '<rect x="4.500" y="3.500" width="15" height="17" rx="1.200"/><path d="M12 3.500v17M4.500 12h15"/>', o_box: '<rect x="5" y="3.500" width="14" height="17" rx="1.400"/><path d="M12 3.500v17M9.800 11v2.500M14.200 11v2.500"/>', o_gate: '<path d="M4 20V8.500L12 4l8 4.500V20M7.500 20v-9h9v9M7.500 14h9M7.500 17h9"/>', each: '<rect x="4" y="4" width="6.500" height="6.500" rx="1.300"/><rect x="13.500" y="4" width="6.500" height="6.500" rx="1.300"/><rect x="4" y="13.500" width="6.500" height="6.500" rx="1.300"/><rect x="13.500" y="13.500" width="6.500" height="6.500" rx="1.300"/>', o_live: '<path d="M3 9.500c2.200-1.900 4.300-1.900 6.500 0s4.300 1.900 6.500 0 3.700-1.700 5-.8M3 15c2.200-1.900 4.300-1.900 6.500 0s4.300 1.900 6.500 0 3.700-1.700 5-.8"/>' });
  P.doorsPop = function (b) {
    const a = this.app, c = a.car, box = h('div', { class: 'parts doors' }), apart = (c.apart = c.apart || new Set()), free = c.moves.filter((m) => !m.by && m.hi - m.lo > 1e-6), share = (m) => (m.v - rest(m)) / (wide(m) - rest(m)), put = (m, k) => a.setPart(c, m, rest(m) + (wide(m) - rest(m)) * k), show = (k) => (k < 0.004 ? 'shut' : k > 0.996 ? 'open' : Math.round(k * 100) + '%');
    const lots = new Map(); for (const m of free) { const t = m.title.replace(SIDE, ''), k = t[0].toUpperCase() + t.slice(1); (lots.get(k) || lots.set(k, []).get(k)).push(m); }
    const calm = () => { if (c.playing) { a.play(c, false); fill(); } };
    const fill = () => {
      this.partLines = []; const go = button(c.playing ? 'pause' : 'play', c.playing ? 'Stop here' : 'Move everything slowly', () => { a.play(c, !c.playing); fill(); }); press(go, !!c.playing); const top = h('header', {}, h('h3', {}, c.sort === 'furniture' ? 'Drawers and doors' : 'Doors and more'), h('span', { class: 'grow' }));
      if (free.length) top.append(button('open', 'Open everything', () => { calm(); a.swing(c, free, wide); }), button('shut', 'Shut everything', () => { calm(); a.swing(c, free, rest); }), go); box.replaceChildren(top);
      if (c.moves.some((m) => m.by === 'engine')) { const r = c.moves.find((m) => m.by === 'engine'); box.append(slider({ name: r.title[0].toUpperCase() + r.title.slice(1), icon: 'rotor', value: a.lamps.engine, show: (v) => (v < 0.005 ? 'still' : Math.round(v * 100) + '%'), go: (v) => a.setEngine(v) })); if (free.length) box.append(h('hr')); }
      for (const [k, lot] of lots) {
        const n = lot.length, name = n > 1 && !/s$/.test(k) ? k + 's' : k, first = () => lot.reduce((s, m) => s + share(m), 0) / n, bar = slider({ name, icon: (KIND.find(([r]) => r.test(k)) || [0, 'hinge'])[1], value: first(), show: (v) => { const x = share(lot[0]); return n < 2 || lot.every((m) => Math.abs(share(m) - x) < 0.004) ? show(v) : `${lot.filter(open).length} open`; }, go: (v) => { calm(); for (const m of lot) put(m, v); } });
        if (n > 1) bar.querySelector('.name').append(h('em', { class: 'many' }, String(n)));
        const all = button('open', '', () => { calm(); const some = lot.some(open); a.swing(c, lot, some ? rest : wide); }), word = () => { const on = lot.some(open); if (all.at === on) return; all.at = on; all.innerHTML = svg(on ? 'shut' : 'open'); say(all, on ? (n > 1 ? 'Shut them' : 'Shut it') : n > 1 ? 'Open them all' : 'Open it'); press(all, on); }; word();
        const leaves = n > 1 && apart.has(k) ? h('div', { class: 'leaves' }, lot.map((m, i) => { const e = h('button', { type: 'button', class: 'leaf', onclick: () => { calm(); a.swing(c, [m], open(m) ? rest : wide); } }, String(i + 1)); const at = () => { const on = open(m); if (e.at === on) return; e.at = on; press(e, on); say(e, `${on ? 'Shut' : 'Open'} ${one(m)} ${i + 1}`); }; at(); this.partLines.push([{ set: at }, m]); return e; })) : null;
        const each = n > 1 ? button('each', apart.has(k) ? 'Hide the single ones' : 'Show each by itself', () => { if (!apart.delete(k)) apart.add(k); fill(); }) : null; press(each, apart.has(k)); this.partLines.push([{ set: () => { bar.set(first()); word(); } }, lot[0]]);
        box.append(h('div', { class: 'kind' }, bar, h('span', { class: 'does' }, each, all), leaves));
      }
      if (free.length) box.append(h('p', { class: 'say' }, 'A click on a door or a window in the picture opens it too.'));
    };
    fill(); this.aside(this.pop(b, box, 'partsbox doorsbox'));
  };
})();
