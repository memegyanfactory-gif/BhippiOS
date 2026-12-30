// Feedback on every piece, kept in this browser.
'use strict';
(() => {
  const BV = window.BV, KEY = 'bhippi-vehicle-feedback';
  BV.TOPICS = { vehicles: { shape: 'Shape', wheels: 'Wheels', paint: 'Paint', interior: 'Interior', details: 'Details', wireframe: 'Wireframe' }, buildings: { shape: 'Shape', walls: 'Walls and roof', openings: 'Windows and doors', interior: 'Rooms', details: 'Details', wireframe: 'Wireframe' }, plants: { shape: 'Shape', leaves: 'Leaves', bark: 'Bark and branches', blossom: 'Flowers and fruit', details: 'Details', wireframe: 'Wireframe' },
    furniture: { shape: 'Shape', surfaces: 'Materials', made: 'How it is made', moving: 'Drawers and doors', details: 'Details', wireframe: 'Wireframe' }, stones: { shape: 'Shape', surface: 'Surface', colour: 'Colour', foot: 'Where it meets the ground', details: 'Details', wireframe: 'Wireframe' }, street: { shape: 'Shape', surface: 'Surface', lamps: 'Lamps and signs', wear: 'Wear', details: 'Details', wireframe: 'Wireframe' }, materials: { colour: 'Colour', surface: 'Surface', light: 'How it takes light', size: 'Size of the pattern', wear: 'Wet and worn', details: 'Close up' } };
  BV.topicsOf = (v) => BV.TOPICS[BV.sectionOf(v)];
  BV.MAKERS = { claude: 'Claude', codex: 'Codex' };
  BV.PAIRS = { race: 'Race car', sedan: 'Sports sedan', suv: 'SUV' };
  BV.pairName = (p) => BV.PAIRS[p] || p.charAt(0).toUpperCase() + p.slice(1).replace(/[-_]/g, ' ');

  class Notes {
    constructor(list) {
      this.list = list; this.data = { v: 1, cars: {}, pairs: {} }; this.on = []; this.saved = null; this.broken = false;
      try { const t = localStorage.getItem(KEY); if (t) { const d = JSON.parse(t); if (d && d.cars) this.data = { v: 1, cars: d.cars, pairs: d.pairs || {} }; } localStorage.setItem(KEY + '-test', '1'); localStorage.removeItem(KEY + '-test'); } catch (e) { this.broken = true; }
      // Another tab with the same page keeps up.
      window.addEventListener('storage', (e) => { if (e.key !== KEY || !e.newValue) return; try { this.data = JSON.parse(e.newValue); this.tell('other'); } catch (x) { /* half written */ } });
      window.addEventListener('pagehide', () => this.write());
    }
    tell(what) { for (const f of this.on) f(what); }
    of(id) { return this.data.cars[id] || { stars: 0, marks: {}, text: '', pins: [] }; }
    has(id) { const n = this.data.cars[id]; return !!n && (n.stars > 0 || Object.keys(n.marks).length > 0 || !!n.text.trim() || n.pins.length > 0); }
    change(id, f) { const n = this.data.cars[id] || (this.data.cars[id] = { stars: 0, marks: {}, text: '', pins: [] }); f(n); n.when = Date.now(); if (!this.has(id)) delete this.data.cars[id]; this.save(); }
    setPair(pair, who) { if (who) this.data.pairs[pair] = who; else delete this.data.pairs[pair]; this.save(); }
    save() { this.dirty = true; this.tell('change'); clearTimeout(this.timer); this.timer = setTimeout(() => this.write(), 250); }
    write() { if (!this.dirty) return; this.dirty = false; clearTimeout(this.timer); try { localStorage.setItem(KEY, JSON.stringify(this.data)); this.broken = false; this.saved = Date.now(); } catch (e) { this.broken = true; } this.tell('saved'); }
    clear() { this.data = { v: 1, cars: {}, pairs: {} }; this.save(); this.write(); }
    get count() { return this.list.filter((v) => this.has(v.id)).length + Object.keys(this.data.pairs).length; }
    // Mean of the stars, by maker.
    mean(maker) { const s = this.list.filter((v) => v.maker === maker).map((v) => this.of(v.id).stars).filter(Boolean); return s.length ? { mean: s.reduce((a, b) => a + b, 0) / s.length, n: s.length } : null; }

    text() {
      const L = [], day = new Date().toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' }), means = ['claude', 'codex'].map((m) => [m, this.mean(m)]).filter(([, q]) => q);
      const told = Object.keys(BV.SECTIONS).filter((s) => this.list.some((v) => BV.sectionOf(v) === s && this.has(v.id))), many = (l) => Object.keys(BV.SECTIONS).map((s) => [l.filter((v) => BV.sectionOf(v) === s).length, BV.SECTIONS[s]]).filter(([n]) => n).map(([n, S]) => `${n} ${n === 1 ? S.one : S.many}`).join(', ');
      L.push(told.length < 2 ? `# ${{ buildings: 'Building', plants: 'Plant', furniture: 'Furniture', stones: 'Stone', street: 'Street', materials: 'Material' }[told[0]] || 'Vehicle'} feedback` : `# Feedback: ${told.map((s) => BV.SECTIONS[s].many).join(', ')}`, '', day, '');
      if (means.length) L.push(...means.map(([m, q]) => `- ${BV.MAKERS[m]}: ${q.mean.toFixed(1)} of 5 on average (${q.n} rated)`), '');
      const pairs = Object.entries(this.data.pairs); if (pairs.length) { L.push('## Side by side', ''); for (const [p, w] of pairs) L.push(`- ${BV.pairName(p)}: ${w === 'same' ? 'both the same' : BV.MAKERS[w] + ' is better'}`); L.push(''); }
      for (const v of this.list) {
        if (!this.has(v.id)) continue; const n = this.of(v.id), T = BV.topicsOf(v), pick = (k) => Object.keys(T).filter((t) => n.marks[t] === k).map((t) => T[t].toLowerCase());
        L.push(`## ${v.name} (${told.length > 1 ? BV.words(v).one + ', ' : ''}${BV.catName(v)}; made by ${BV.MAKERS[v.maker]}, id \`${v.id}\`)`, ''); if (n.stars) L.push(`- Rating: ${n.stars} of 5`);
        const good = pick('good'), fix = pick('fix'); if (good.length) L.push(`- Good: ${good.join(', ')}`); if (fix.length) L.push(`- To fix: ${fix.join(', ')}`);
        if (n.text.trim()) L.push(`- Note: ${n.text.trim().replace(/\s*\n\s*/g, ' / ')}`);
        if (n.pins.length) { L.push('- Pinned:'); n.pins.forEach((p, i) => L.push(`  ${i + 1}. ${(p.text || '').trim().replace(/\s*\n\s*/g, ' / ') || '(no words)'} (${p.part.charAt(0).toLowerCase() + p.part.slice(1)}; x ${p.at[0].toFixed(2)}, y ${p.at[1].toFixed(2)}, z ${p.at[2].toFixed(2)} m; surface "${p.mat || '?'}")`)); }
        L.push('');
      }
      const none = this.list.filter((v) => !this.has(v.id)); if (none.length && none.length < this.list.length) L.push('## Not looked at yet', '', none.length > 40 ? many(none) : none.map((v) => `${v.name} (${BV.MAKERS[v.maker]})`).join(', '), '');
      return L.join('\n').trim() + '\n';
    }
  }
  BV.Notes = Notes;
})();
