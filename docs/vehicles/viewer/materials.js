// The library of materials on the page: every material (data/materials.js) is
// an entry of its own that lies on one of our preview shapes.
'use strict';
(() => {
  const BV = window.BV, LIB = window.MATERIALS || { surfaces: {}, materials: [] }, list = window.VEHICLES || [], wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
  // The shapes are no pieces to look at by themselves.
  const SHAPES = (BV.SHAPES = {}); for (let i = list.length - 1; i >= 0; i--) if (/^shape-/.test(list[i].id)) { SHAPES[list[i].id.slice(6)] = list[i]; list.splice(i, 1); }
  // How big each shape is, across; which ones are laid out in metres round
  // them; which have a net fine enough to be really raised.
  const WIDE = { ball: 0.3, sphere: 0.3, cube: 0.26, panel: 0.5, cloth: 0.3 }, ROUND = { ball: 1, sphere: 1, cloth: 1 }, FINE = { sphere: 1, ball: 1 };
  // What it stands for: about as wide as one and a half tiles of its base.
  BV.sizeOf = (m) => { const s = m.show || {}, l = (m.layers || [])[0], b = l && LIB.surfaces[l.surface]; return s.size || (b ? Math.min(3, Math.max(0.1, (l.size || b.size) * 1.1)) : 0.3); };
  BV.shapeFor = (m) => { const s = (m.show || {}).shape; return SHAPES[s] ? s : SHAPES.ball ? 'ball' : Object.keys(SHAPES)[0]; };
  for (const m of LIB.materials) {
    const shape = BV.shapeFor(m), s = SHAPES[shape]; if (!s) continue;
    list.push({ id: m.id, section: 'materials', category: m.kind, name: m.name, about: m.about || '', kind: m.family || '', order: m.order || 0, maker: 'claude', holds: s.id, file: s.file, bytes: s.bytes, facts: s.facts, thumb: `data/${m.id}.png`, look: m, shape });
  }
  // Lays an entry's material on the shape it came with.
  BV.lookOn = async (car, e) => {
    const g = car.g, look = new BV.Look(g, JSON.parse(JSON.stringify(e.look))), shape = e.shape; look.own = !!ROUND[shape]; look.told(); look.warm(); const late = performance.now() + 60000; while (!look.ready() && performance.now() < late) await wait(30);
    car.look = look; car.looks = new Map(car.mats.map((_, i) => [i, look])); car.fine = !!FINE[shape]; const size = BV.sizeOf(e.look); car.real = size / (WIDE[shape] || 0.3);
    // Round a ball a whole number of tiles, so that the last one meets the first.
    if (ROUND[shape] && shape !== 'cloth' && look.size) { const turns = (Math.PI * size) / look.size; car.real *= Math.max(1, Math.round(turns)) / turns; }
    look.refresh(false); BV.lookTold(car); const free = car.free.bind(car); car.free = () => { look.free(); free(); };
  };
  // The light it throws round it is that of its mean colour.
  BV.lookTold = (car) => { const m = car.look && car.look.mean(); if (!m) return; for (const [i, l] of car.looks) if (l === car.look) { const u = car.mats[i].u; u.set([...m.col, 1], 0); u[4] = m.metal; u[5] = m.rough; } };
})();
