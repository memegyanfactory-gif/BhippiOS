// The library of materials on the page: every material (data/materials.js) is
// an entry of its own that lies on one of our preview shapes.
'use strict';
(() => {
  const BV = window.BV, LIB = window.MATERIALS || { surfaces: {}, materials: [] }, list = window.VEHICLES || [], wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
  // The shapes are no pieces to look at by themselves.
  const SHAPES = (BV.SHAPES = {}); for (let i = list.length - 1; i >= 0; i--) if (/^shape-/.test(list[i].id)) { SHAPES[list[i].id.slice(6)] = list[i]; list.splice(i, 1); }
  // How big each shape is, across; which ones are laid out in metres round
  // them; which have a net fine enough to be really raised.
  const WIDE = { ball: 0.3, sphere: 0.3, cube: 0.26, panel: 0.5, cloth: 0.3, gem: 0.3, pool: 0.42 }, ROUND = { ball: 1, sphere: 1, cloth: 1 }, FINE = { sphere: 1, ball: 1, pool: 1 };
  // How many metres one step of each shape's own map is, along and up (measured
  // on the shapes): round the middle it closes, and what is square stays square.
  const MAP = { ball: [0.948, 0.661], sphere: [0.948, 0.601], cloth: [1.6, 1.6] };
  // What it stands for: about as wide as one and a half tiles of its base.
  BV.sizeOf = (m) => { const s = m.show || {}, l = (m.layers || [])[0], b = l && LIB.surfaces[l.surface]; return s.size || (b ? Math.min(3, Math.max(0.1, (l.size || b.size) * 1.1)) : 0.3); };
  BV.shapeFor = (m) => { const s = (m.show || {}).shape; return SHAPES[s] ? s : SHAPES.ball ? 'ball' : Object.keys(SHAPES)[0]; };
  // A material as a piece of the list, and the same on another shape.
  BV.entryOf = (m) => { const shape = BV.shapeFor(m), s = SHAPES[shape]; return s ? { id: m.id, section: 'materials', category: m.kind, name: m.name, about: m.about || '', kind: m.family || '', order: m.order || 0, maker: 'claude', holds: s.id, file: s.file, bytes: s.bytes, facts: s.facts, thumb: m.thumb || `data/mat/${m.id}.jpg`, look: m, shape } : null; };
  BV.onShape = (e, k) => { const s = SHAPES[k]; if (s) Object.assign(e, { shape: k, holds: s.id, file: s.file, bytes: s.bytes, facts: s.facts }); };
  for (const m of LIB.materials) { const e = BV.entryOf(m); if (e) list.push(e); }
  // Lays an entry's material on the shape it came with.
  BV.lookOn = async (car, e) => {
    const g = car.g, look = new BV.Look(g, JSON.parse(JSON.stringify((BV.KEPT && BV.KEPT.of(e.id)) || e.look))), shape = e.shape; look.own = !!ROUND[shape]; look.map = MAP[shape]; look.told(); look.warm(); const late = performance.now() + 60000; while (!look.ready() && performance.now() < late) await wait(30);
    car.look = look; car.looks = new Map(car.mats.map((_, i) => [i, look])); car.fine = !!FINE[shape]; car.shown = e.shown || BV.sizeOf(e.look); BV.fitLook(car);
    look.refresh(false); BV.lookTold(car); const free = car.free.bind(car); car.free = () => { look.free(); free(); };
  };
  // How many real metres the shape stands for. Round a ball goes a whole number
  // of tiles, so that the last one meets the first.
  BV.fitLook = (car) => { const shape = car.entry.shape, look = car.look, size = car.shown; car.real = size / (WIDE[shape] || 0.3); if (ROUND[shape] && shape !== 'cloth' && look.size) { const turns = (Math.PI * size) / look.size; car.real *= Math.max(1, Math.round(turns)) / turns; } };
  // Many of them in one picture, by one page: `grid=gold,oak&cols=4&cell=480`,
  // and what else a picture by script can be told.
  BV.sheet = async (q) => {
    const app = BV.app, ids = q.get('grid').split(','), cols = Number(q.get('cols')) || 4, cell = Number(q.get('cell')) || 480, tall = Number(q.get('tall')) || cell, c = document.createElement('canvas'), x = c.getContext('2d'), st = document.getElementById('stage'), took = [];
    c.width = cols * cell; c.height = Math.ceil(ids.length / cols) * tall; Object.assign(st.style, { position: 'fixed', left: 0, top: 0, right: 'auto', bottom: 'auto', width: cell + 'px', height: tall + 'px' }); window.dispatchEvent(new Event('resize')); await wait(60);
    for (let i = 0; i < ids.length; i++) {
      const [id, more = ''] = ids[i].split('!'), p = new URLSearchParams(q); for (const k of ['grid', 'cols', 'cell', 'tall']) p.delete(k); for (const w of more.split(';')) if (w) p.set(w.split(':')[0], w.split(':').slice(1).join(':').replace(/~/g, ',')); p.set('id', id); const t = performance.now(); let u = null;
      app.sheeting = () => {}; try { await BV.go('?' + p); if (document.title === 'busy') { await Promise.race([new Promise((ok) => { app.sheeting = ok; }), wait(40000)]); u = app.picture(); } } catch (e) { console.error(e); }
      if (u) { const im = new Image(); im.src = u; await im.decode(); x.drawImage(im, (i % cols) * cell, Math.floor(i / cols) * tall, cell, tall); } else { x.fillStyle = '#400'; x.fillRect((i % cols) * cell, Math.floor(i / cols) * tall, cell, tall); console.error(id + ': ' + document.title); }
      x.fillStyle = '#fff9'; if (q.get('names') !== '0') { x.font = '13px system-ui'; x.fillText(ids[i], (i % cols) * cell + 10, Math.floor(i / cols) * tall + tall - 10); } { const car = app.slots[0].car, m = car && car.look && car.look.mean(), f = (v) => Math.round(255 * BV.toShown(v)); took.push(`${id} ${((performance.now() - t) / 1000).toFixed(1)} s${m ? ` rgb ${m.col.map(f).join('/')} rough ${m.rough.toFixed(2)} metal ${m.metal.toFixed(2)}` : ''}`); } document.title = 'busy';
    }
    c.style.cssText = 'position:fixed;left:0;top:0;z-index:99999'; document.body.append(c); console.error('took\n' + took.join('\n')); app.sheeting = () => {}; await wait(60); document.title = 'ready';
  };
  // The light a part throws round it is that of the mean colour of what lies on it.
  BV.lookTold = (car) => { const seen = new Map(); for (const [i, l] of car.looks || []) { if (!seen.has(l)) seen.set(l, l.mean()); const m = seen.get(l), u = car.mats[i].u; if (!m) continue; u.set([...m.col, 1], 0); u[4] = m.metal; u[5] = m.rough; } };
})();
