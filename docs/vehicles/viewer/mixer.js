// The mixer: a material of the library taken apart into its layers. Each can be
// hidden, moved, doubled or taken away; its colours, its pattern, where it lies
// and how it shines have a slider each. What changes is seen on the shape at
// once and kept in this browser; the library's own files stay as they are. A
// material can be saved as a file, as pictures for other programs (matmaps.js),
// or laid on any part of any piece (layon.js).
'use strict';
(() => {
  const BV = window.BV, { Ui, svg, ICON } = BV, { h, button, press, say, slider, group, pct, far } = BV.dom, P = Ui.prototype;
  const lib = () => BV.Look.lib(), twin = (o) => JSON.parse(JSON.stringify(o)), clamp = (v, a, b) => Math.min(b, Math.max(a, v)), tidy = (v) => +(+v).toFixed(4);
  const dot = (x, y, r = 1.15) => `<circle cx="${x}" cy="${y}" r="${r}" fill="currentColor" stroke="none"/>`, ball = (inside) => `<circle cx="12" cy="12" r="8.500"/><g fill="currentColor" fill-opacity=".55" stroke="none">${inside}</g>`;
  Object.assign(ICON, {
    plus: '<path d="M12 5v14M5 12h14"/>', redo: '<path d="M15.500 5l4 4-4 4"/><path d="M19.500 9h-9a5.500 5.500 0 0 0 0 11H15"/>', reset: '<path d="M4.300 13.500A8 8 0 1 0 6.600 6.300L4.300 8.600"/><path d="M4.200 4.300v4.500h4.500"/>', down: '<path d="M5.500 9.500L12 16l6.500-6.500"/>',
    grip: dot(9, 6.500) + dot(15, 6.500) + dot(9, 12) + dot(15, 12) + dot(9, 17.500) + dot(15, 17.500), dice: '<rect x="4.200" y="4.200" width="15.600" height="15.600" rx="3.600"/>' + dot(8.700, 8.700, 1.300) + dot(15.300, 8.700, 1.300) + dot(12, 12, 1.300) + dot(8.700, 15.300, 1.300) + dot(15.300, 15.300, 1.300),
    roller: '<rect x="3.800" y="3.800" width="13.700" height="5.800" rx="1.700"/><path d="M17.500 6.700h1.700a1.200 1.200 0 0 1 1.200 1.200v2a1.700 1.700 0 0 1-1.400 1.700l-6 1.100a1.300 1.300 0 0 0-1.100 1.300v1"/><rect x="10.200" y="15" width="3.400" height="5.700" rx="1.200"/>',
    maps: '<rect x="3.500" y="3.500" width="11" height="11" rx="2.200"/><path d="M17.500 8.500h.8a2.200 2.200 0 0 1 2.200 2.200v7.600a2.200 2.200 0 0 1-2.200 2.200h-7.600a2.200 2.200 0 0 1-2.200-2.200v-.8"/><path d="M5.500 12l2.700-3.200 2.200 2.300 1.100-1.100 1.600 1.700"/>', swap: '<path d="M7 4.500L3.500 8 7 11.500M3.500 8h13M17 12.500l3.500 3.500-3.500 3.500M20.500 16h-13"/>', file: '<path d="M13.500 3.500H7.200A1.700 1.700 0 0 0 5.500 5.200v13.600a1.700 1.700 0 0 0 1.700 1.700h9.600a1.700 1.700 0 0 0 1.700-1.700V8.500zM13.500 3.500v5h5"/>',
    pattern: '<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M4 12c2.700-2.600 5.300 2.600 8 0s5.300 2.600 8 0M4 7.500c2.700-2.600 5.300 2.600 8 0s5.300 2.600 8 0M4 16.500c2.700-2.600 5.300 2.600 8 0s5.300 2.600 8 0"/>', where: '<circle cx="12" cy="12" r="8.500"/><path d="M12 3.500a8.500 8.500 0 0 1 0 17z" fill="currentColor" fill-opacity=".45" stroke="none"/><path d="M12 3.500v17"/>', shine: '<path d="M12 3.500l1.900 6.600 6.600 1.900-6.600 1.900L12 20.500l-1.900-6.600L3.500 12l6.600-1.900z"/>',
    // where a layer lies
    at_all: ball('<circle cx="12" cy="12" r="8.500"/>'), at_edges: '<path d="M5 9.500L10 5h9v9.500L14 19H5z"/><path d="M5 9.500h9V19M14 9.500L19 5" stroke-width="3"/>', at_hollows: '<path d="M3.500 7.500h3.700c.8 5.300 2 8 4.800 8s4-2.700 4.800-8h3.700"/><path d="M8.300 12.300c.8 2.200 1.900 3.200 3.700 3.200s2.900-1 3.700-3.200z" fill="currentColor" fill-opacity=".6" stroke="none"/>',
    at_top: ball('<path d="M3.900 9.700A8.500 8.500 0 0 1 20.100 9.700c-1.700.9-2.600-.4-4.200.4s-2.300 1.500-4 .6-2.400-.7-3.900 0-2.500.300-4.100-1z"/>'), at_foot: ball('<path d="M3.900 14.300A8.500 8.500 0 0 0 20.100 14.300c-1.700-.9-2.600.4-4.200-.4s-2.300-1.500-4-.6-2.400.7-3.900 0-2.500-.3-4.100 1z"/>'), at_patches: ball('<path d="M6.500 8.500c1.500-2.200 4.300-2.300 4.600-.3s1.200 3-1 3.500-4.800-1-3.600-3.200zM13.500 13c1.800-1.500 4.600-1 4.400 1.200s-2.400 4-4.200 3-1.600-3-.2-4.200zM15 6.500c1.200-.4 2.700.8 2.300 1.900s-2.100.9-2.600.2-.5-1.800.3-2.100zM8 15.200c1-.3 2 .5 1.700 1.500s-1.700.9-2.100.3-.4-1.600.4-1.800z"/>'),
    at_streaks: '<path d="M4.500 4.500h15"/><path d="M7 4.500v8.300M10.300 4.500v14.500M13.700 4.500v6M17 4.500v11.300" stroke-width="2.200"/>',
    m_moss: '<path d="M3.500 17.500c0-2.300 1.500-3.700 3.300-3.700.5-2.700 2.500-4.300 5-4.300s4.700 1.700 5.100 4.300c2 0 3.600 1.500 3.600 3.700z"/><path d="M8.500 14.200c.2-1.200.8-2 1.700-2.500M13.300 14.300c.5-.9 1.200-1.300 2-1.400M12 9.500V5.700M9 10.300L7.700 7.500M15.200 10.400l1.500-2.600"/>',
    // the shapes
    is_ball: '<circle cx="12" cy="10.500" r="7"/><path d="M6.500 20.500h11M9 17l-1 3.500M15 17l1 3.500"/>', is_sphere: '<circle cx="12" cy="12" r="8.500"/><path d="M8 9.300A5 5 0 0 1 11.300 7"/>', is_cube: '<path d="M12 3.500l7.500 4.200v8.600L12 20.500l-7.500-4.200V7.700z"/><path d="M4.500 7.700L12 12l7.500-4.300M12 12v8.500"/>', is_panel: '<path d="M6 5.500l12-2v17l-12-2z"/>', is_cloth: '<path d="M5 5h14l1.300 13.500c-1.800 1.600-2.900 0-4.200 0s-1.900 1.500-4.100 1.500-2.800-1.500-4.100-1.500-2.400 1.600-4.200 0z"/><path d="M9 5.500c.7 4 .300 8-1 12.500M15 5.500c-.7 4-.3 8 1 12.500"/>', is_gem: '<path d="M7.500 4.500h9l4 5L12 20 3.500 9.500zM3.500 9.500h17M9 9.500L12 20l3-10.500M7.500 4.500L9 9.500l3-5 3 5 1.500-5"/>', is_pool: '<ellipse cx="12" cy="9" rx="8.500" ry="3.800"/><path d="M3.500 9v5.500c0 2.100 3.800 3.800 8.500 3.800s8.500-1.700 8.500-3.800V9M7.500 9.500c1.500-1 3 .8 4.500 0s3-.8 4.500 0"/>'
  });

  // ---- what one changed, and what one made: kept in this browser
  const KEY = 'bhippi-materials';
  const KEPT = (BV.KEPT = {
    all: null,
    read() { if (!this.all) { try { this.all = JSON.parse(localStorage.getItem(KEY)) || {}; } catch (e) { this.all = {}; } for (const [k, v] of [['changed', {}], ['own', []], ['laid', {}]]) this.all[k] = this.all[k] || v; } return this.all; },
    write() { try { localStorage.setItem(KEY, JSON.stringify(this.read())); return true; } catch (e) { return false; } },
    of(id) { const a = this.read(); return a.changed[id] || null; },
    put(id, spec) { const a = this.read(), mine = a.own.find((m) => m.id === id); if (mine) { if (spec) Object.assign(mine, twin(spec), { id }); } else if (spec) a.changed[id] = twin(spec); else delete a.changed[id]; return this.write(); }
  });
  for (const m of KEPT.read().own) { const e = BV.entryOf(m); if (e) (window.VEHICLES = window.VEHICLES || []).push(e); }

  // ---- the words and ranges of every setting
  const plus = (v) => (Math.abs(v) < 0.005 ? '0' : (v > 0 ? '+' : '−') + Math.round(Math.abs(v) * 100) + '%'), much = (v) => (Math.abs(v) < 0.005 ? 'no' : v < 0 ? 'not there, ' + Math.round(-v * 100) + '%' : pct(v)), two = (v) => v.toFixed(2), nm = (v) => (v < 1 ? 'none' : Math.round(v) + ' nm');
  const size = (m) => (m < 0.0995 ? (m * 1000).toFixed(m < 0.01 ? 1 : 0) + ' mm' : m < 0.995 ? Math.round(m * 100) + ' cm' : m.toFixed(m < 10 ? 2 : 1) + ' m');
  // key, name, icon, low, high, the usual value, how it is shown, what it does
  const WHERE = [
    ['amount', 'Everywhere', 'at_all', -1, 1, 1, much, 'How much of it lies anywhere, before the shape has its say'], ['edges', 'On edges', 'at_edges', -1.5, 1.5, 0, much, 'More of it on edges and corners, or less: worn paint has less'], ['hollows', 'In hollows', 'at_hollows', -1.5, 1.5, 0, much, 'More of it where little light comes: joints, corners, folds'], ['up', 'On top', 'at_top', -1, 1.5, 0, much, 'More of it on what looks up: dust, snow, moss'], ['foot', 'From below', 'at_foot', -1, 1.5, 0, much, 'More of it near the ground: splashed mud'], ['under', 'Underneath', 'at_foot', -1, 1.5, 0, much, 'More of it on what looks down'],
    ['noise', 'In patches', 'at_patches', 0, 1, 0, pct, 'Breaks it up into clouds and spots'], ['streaks', 'Run down', 'at_streaks', 0, 1, 0, pct, 'The patches run down the sides like water'], ['contrast', 'Soft border', 'where', 0.02, 1.5, 0.35, two, 'Sharp like chipped paint, or soft like dust']
  ];
  const LIES = [['fill', 'Fills what is low', 'at_hollows', 0, 1, 0, pct, 'Goes into the joints of the layers under it first'], ['own', 'By its own relief', 'pattern', -1, 1, 0, plus, 'Its high places come first, or its low ones'], ['lift', 'Thickness', 'layers', 0, 2, 0, (v) => (v < 0.005 ? 'none' : v.toFixed(2) + ' mm'), 'The step one sees at its border']];
  const SHINE = [
    ['coat', 'Clear coat', 'gloss', 0, 1, 0, pct, 'A layer of clear lacquer over it'], ['coat_rough', 'Coat is dull', 'gloss', 0, 0.8, 0.04, pct, 'From polished to satin'], ['coat_bump', 'Coat follows', 'pattern', 0, 1, 0.35, pct, 'How much the clear coat follows the relief under it'],
    ['ior', 'Bends light', 'shine', 1.2, 2.7, 1.5, two, 'Refractive index: water 1.33, glass 1.5, diamond 2.42'], ['sheen', 'Fine hairs', 'pattern', 0, 1, 0, pct, 'Hairs and dust that catch light from the side: cloth, velvet'], ['aniso', 'Brushed', 'k_streak', 0, 1, 0, pct, 'Light is drawn out across the grain, as on brushed steel'],
    ['scatter', 'Light goes in', 'shine', 0, 1, 0, pct, 'Light spreads under the surface: skin, wax, marble, leaves'], ['film', 'Thin film', 'shine', 0, 900, 0, nm, 'Oil on water, tempered steel, soap: the colour comes from its thickness'], ['film_vary', 'Film varies', 'at_patches', 0, 1, 0, pct, 'How much that thickness changes'], ['film_ior', 'Film bends light', 'shine', 1.2, 2.6, 1.4, two, 'Refractive index of the film'], ['glow', 'Glows', 'sun', 0, 4, 0, two, 'Gives light of its own where its pattern says so']
  ];
  const CLEAR = [['glass', 'See-through', 'shine', 0, 1, 0, pct, 'How much light goes through'], ['disperse', 'Splits colours', 'shine', 0, 0.06, 0, (v) => v.toFixed(3), 'Fire: how much further blue bends than red. Diamond 0.044'], ['cloudy', 'Cloudy', 'at_patches', 0, 60, 0, (v) => Math.round(v) + ' per m', 'Milk in it that spreads the light'], ['veil', 'Veils', 'at_patches', 0, 1, 0, pct, 'Clouds, feathers and bubbles inside'], ['bounces', 'Bounces', 'shine', 1, 12, 6, (v) => String(Math.round(v)), 'How often light may be thrown back inside']];
  const SPOTS = [['all', 'Everywhere', { amount: 1 }], ['edges', 'Worn edges', { amount: -0.35, edges: 1.15, noise: 0.6, noise_size: 0.12, contrast: 0.3 }], ['hollows', 'In hollows', { amount: 0.02, hollows: 0.9, noise: 0.7, noise_size: 0.35, contrast: 0.7 }], ['top', 'On top', { amount: -0.25, up: 0.95, noise: 0.6, noise_size: 0.3, contrast: 0.6 }], ['foot', 'From below', { amount: -0.1, foot: 0.8, noise: 0.8, noise_size: 0.3, contrast: 0.4 }], ['patches', 'Patches', { amount: 0.45, noise: 1, noise_size: 0.5, contrast: 0.25 }], ['streaks', 'Run down', { amount: 0.35, hollows: 0.3, noise: 0.95, noise_size: 0.6, contrast: 0.5, streaks: 0.85 }]];
  // Ready-made layers: what happens to things.
  const EXTRAS = [
    ['Dust', 'dust', { surface: 'dust', mask: { amount: -0.05, up: 0.6, hollows: 0.35, noise: 0.8, noise_size: 0.25, contrast: 0.9 } }], ['Grime', 'at_hollows', { surface: 'grime', mask: { amount: 0.1, hollows: 0.75, noise: 0.7, noise_size: 0.5, contrast: 0.7 } }], ['Mud', 'mud', { surface: 'dirt', mask: { amount: -0.05, foot: 0.85, noise: 0.85, noise_size: 0.3, contrast: 0.3 }, blend: { lift: 0.5 } }], ['Rust', 'at_patches', { surface: 'rust', mask: { amount: 0.3, edges: 0.4, hollows: 0.4, noise: 0.95, noise_size: 0.4, contrast: 0.35, streaks: 0.4 } }],
    ['Scratches', 'scratch', { surface: 'scratches', set: { much: 0.5 }, colors: { main: '#b9bbbd' }, mask: { amount: 0.75 } }], ['Bare edges', 'at_edges', { surface: 'metal_plain', mask: { amount: -0.35, edges: 1.2, noise: 0.7, noise_size: 0.1, contrast: 0.12 } }], ['Paint', 'paint', { surface: 'paint', colors: { main: '#28598a' }, set: { shine: 0.6 }, mask: { amount: 1, edges: -0.9, noise: 0.9, noise_size: 0.35, contrast: 0.05 }, blend: { lift: 0.2 } }], ['Water stains', 'at_streaks', { surface: 'stains', mask: { amount: 0.55, noise: 0.6, noise_size: 0.9, contrast: 0.8, streaks: 0.6 } }],
    ['Moss', 'm_moss', { surface: 'moss', mask: { amount: -0.12, up: 0.7, hollows: 0.6, noise: 0.95, noise_size: 0.35, contrast: 0.35 }, blend: { fill: 0.4 } }], ['Lichen', 'at_patches', { surface: 'lichen', mask: { amount: 0.55, noise: 0.8, noise_size: 0.5, contrast: 0.4 } }], ['Snow', 'at_top', { surface: 'snow', mask: { amount: -0.4, up: 1.25, noise: 0.45, noise_size: 0.4, contrast: 0.3 } }], ['Frost', 'shine', { surface: 'frost', mask: { amount: 0.35, up: 0.4, edges: 0.5, noise: 0.7, noise_size: 0.3, contrast: 0.7 } }]
  ].filter(([, , l]) => lib().surfaces[l.surface]);
  BV.MIXER = { WHERE, LIES, SHINE, CLEAR, SPOTS, EXTRAS };

  // A setting that counts, and one that chooses between things with names:
  // "0 waves, 1 square ribs, 2 slats" or "Plain, twill, satin".
  const whole = (k) => Number.isInteger(k.low) && Number.isInteger(k.high) && Number.isInteger(k.value) && k.high - k.low >= 2;
  const namesOf = (k) => { if (!whole(k)) return null; const n = k.about.split(',').map((t) => t.trim().replace(/^\d+\s+/, '')); return n.length === k.high - k.low + 1 ? n.map((t) => t[0].toUpperCase() + t.slice(1)) : null; }, KIND = { shape: 'Kind', pattern: 'Weave', plan: 'Colours', print_: 'Print', pattern_: 'Pattern' };

  // ---- one material in the mixer
  class Mix {
    constructor(ui, car) { this.ui = ui; this.car = car; this.id = car.entry.id; this.spec = car.look.spec; this.first = twin(car.entry.look); this.said = JSON.stringify(this.spec); const o = ui.mixLast; Object.assign(this, o && o.id === this.id && o.said === this.said ? { was: o.was, next: o.next, at: o.at } : { was: [], next: [], at: 0 }); ui.mixLast = this; }
    get layers() { return this.spec.layers; }
    get layer() { return this.layers[this.at]; }
    surface(l = this.layer) { return lib().surfaces[l.surface] || { sets: [], colors: [], look: {} }; }
    get changed() { return this.said !== JSON.stringify(this.first); }
    // Seen at once. `quick` while a slider still moves; `news` when another
    // surface came in, whose program has to be ready first.
    show(quick, news) {
      const l = this.car.look, a = this.ui.app, go = () => { if (this.car.gone) return; l.quick = !!quick; l.change(this.spec); BV.fitLook(this.car); a.redraw(); }; if (!quick) this.settle(); if (!news) { go(); return; }
      const t = new BV.Look(l.g, twin(this.spec)); t.own = l.own; t.told(); t.warm(); const turn = (this.turn = (this.turn || 0) + 1), since = performance.now(), look = () => { if (turn !== this.turn || this.car.gone) return; if (t.ready() || performance.now() - since > 60000) { this.ui.mixBusy(false); go(); } else { this.ui.mixBusy(true); setTimeout(look, 40); } }; look();
    }
    // A change that stands: one step back leads to what was before it.
    settle() { const now = JSON.stringify(this.spec); if (now !== this.said) { this.was.push(this.said); if (this.was.length > 80) this.was.shift(); this.next.length = 0; this.said = now; this.keep(); } this.ui.mixTold(this); }
    keep() { if (!KEPT.put(this.id, this.changed ? this.spec : null) && !this.warned) { this.warned = true; this.ui.toast('warn', 'This browser does not let the page keep it. Save it as a file.', true); } }
    to(text) { this.spec = JSON.parse(text); this.said = text; this.at = clamp(this.at, 0, this.layers.length - 1); this.keep(); this.show(false, true); this.ui.renderPanel(); }
    back() { if (this.was.length) { this.next.push(this.said); this.to(this.was.pop()); } }
    again() { if (this.next.length) { this.was.push(this.said); this.to(this.next.pop()); } }
    reset() { if (!this.changed) return; this.was.push(this.said); this.next.length = 0; this.to(JSON.stringify(this.first)); }
    // Another one like it: every value a little different.
    dice() {
      const bell = () => (Math.random() + Math.random() + Math.random()) * 0.667 - 1; for (const l of this.layers) { const s = this.surface(l); l.set = l.set || {}; l.colors = l.colors || {}; for (const k of s.sets) { if (namesOf(k)) continue; const v = clamp((l.set[k.key] ?? k.value) * (whole(k) ? 1 + bell() * 0.3 : 1) + (whole(k) ? 0 : bell() * 0.32 * (k.high - k.low)), k.low, k.high); l.set[k.key] = whole(k) ? Math.round(v) : tidy(v); }
        if (!l.metal) for (const c of s.colors) { const [H, S, L] = toHsl(hexOf(l.colors[c.key] || c.value)); l.colors[c.key] = fromHsl(H + bell() * 0.035, clamp(S * (1 + bell() * 0.3), 0, 1), clamp(L * (1 + bell() * 0.22), 0.01, 0.98)); }
        if (l.mask) for (const k of ['amount', 'edges', 'hollows', 'up']) if (l.mask[k]) l.mask[k] = tidy(l.mask[k] + bell() * 0.2); l.turn = Math.round(((l.turn || 0) + bell() * 6) * 10) / 10; } this.show(false); this.ui.renderPanel();
    }
  }

  // ---- colours
  const hexOf = (c) => (typeof c === 'string' ? (/^#[0-9a-f]{6}$/i.test(c) ? c.toLowerCase() : /^#[0-9a-f]{3}$/i.test(c) ? '#' + [...c.slice(1)].map((x) => x + x).join('') : '#808080') : typeof c === 'number' ? BV.hexOf([c, c, c]) : Array.isArray(c) ? BV.hexOf(c) : '#808080');
  const toHsl = (x) => { const [r, g, b] = [1, 3, 5].map((i) => parseInt(x.slice(i, i + 2), 16) / 255), a = Math.max(r, g, b), i = Math.min(r, g, b), L = (a + i) / 2, d = a - i; if (!d) return [0, 0, L]; const S = d / (1 - Math.abs(2 * L - 1)), H = a === r ? ((g - b) / d + 6) % 6 : a === g ? (b - r) / d + 2 : (r - g) / d + 4; return [H / 6, S, L]; };
  const fromHsl = (H, S, L) => { H = ((H % 1) + 1) % 1; const f = (n) => { const k = (n + H * 12) % 12; return Math.round(255 * (L - S * Math.min(L, 1 - L) * Math.max(-1, Math.min(k - 3, 9 - k, 1)))).toString(16).padStart(2, '0'); }; return '#' + f(0) + f(8) + f(4); };
  // What a layer looks like from far off, for its dab in the list.
  const dabOf = (l) => { const s = lib().surfaces[l.surface] || { colors: [] }, c = s.colors.find((x) => x.key === 'main') || s.colors[0]; return c ? hexOf((l.colors || {})[c.key] || c.value) : '#9a9a9a'; };
  // And the whole of it: the last layer that covers most of what is under it.
  const wholeOf = (spec) => { let c = dabOf(spec.layers[0]); for (const l of spec.layers.slice(1)) { const s = lib().surfaces[l.surface]; if (!l.off && s && s.kind !== 'wear' && ((l.mask || {}).amount ?? 1) > 0.6) c = dabOf(l); } return c; };
  // Where a layer lies, in a few words.
  const spotOf = (l) => { const m = l.mask || {}, w = [['edges', 'edges'], ['hollows', 'hollows'], ['up', 'on top'], ['foot', 'from below'], ['under', 'underneath']].filter(([k]) => (m[k] || 0) > 0.12).sort((a, b) => m[b[0]] - m[a[0]]).slice(0, 2).map(([, n]) => n), a = m.amount ?? 1; if ((m.edges || 0) < -0.2) w.push('worn at edges'); if ((m.streaks || 0) > 0.3) w.push('runs down'); if (!w.length) w.push(a > 0.95 && !(m.noise > 0) ? 'all over' : (m.noise || 0) > 0 ? 'in patches' : pct(Math.max(0, a))); const t = w.join(', '); return t[0].toUpperCase() + t.slice(1); };
  // A layer's own name, or that of its surface; a measured metal says which.
  const nameOf = (l) => l.name || (l.metal && lib().metals[l.metal] ? lib().metals[l.metal].name : (lib().surfaces[l.surface] || { name: l.surface }).name);
  Object.assign(BV.MIXER, { hexOf, dabOf, wholeOf, nameOf, spotOf });

  // ---- the panel
  P.mixOf = function (c) { if (!c || !c.look) return null; if (!c.mix || c.mix.car !== c) c.mix = new Mix(this, c); return c.mix; };
  P.mixBusy = function (on) { if (this.live && this.live.busy) this.live.busy.hidden = !on; };
  P.mixTold = function (x) { const L = this.live; if (!L || L.mix !== x) return; L.back.disabled = !x.was.length; L.again.disabled = !x.next.length; L.reset.disabled = !x.changed; if (L.rows) L.rows(); };
  P.panelMix = function (c, head) {
    const x = this.mixOf(c), L = this.live; if (!x) { this.elBody.append(h('p', { class: 'none', html: svg('info') + '<span>This one has no layers.</span>' })); return; } L.mix = x;
    L.busy = h('i', { class: 'spin small', hidden: true }); L.back = button('undo', 'One step back', () => x.back(), { disabled: !x.was.length }); L.again = button('redo', 'Once more', () => x.again(), { disabled: !x.next.length }); L.reset = button('reset', 'As it is in the library', () => x.reset(), { disabled: !x.changed });
    head.append(L.busy, L.back, L.again, L.reset, button('dice', 'Another one like it: every value a little different', () => x.dice()), button('save', 'Save or load it', (e) => this.mixSave(e.currentTarget, x)));
    const list = h('div', { class: 'layers' }), own = h('div', { class: 'stack_' }), rows = () => { for (const r of list.children) { const l = x.layers[+r.dataset.i]; if (!l) continue; r.dab.style.setProperty('--c', dabOf(l)); r.name.textContent = nameOf(l); r.spot.textContent = +r.dataset.i ? spotOf(l) : 'Base'; } }; L.rows = rows;
    const fill = () => {
      list.replaceChildren(...x.layers.map((l, i) => this.mixRow(x, l, i, fill)).reverse()); rows(); own.replaceChildren(...this.mixLayer(x, fill));
    };
    this.elBody.append(h('div', { class: 'line pair_' }, button('roller', 'Take it in hand and click the parts of any piece', () => this.carry(c.entry, x.spec), { label: 'Lay on a piece', class: 'words main' }), button('maps', 'Colour, normals, roughness, metal and height for other programs', (e) => this.mapsPop(e.currentTarget, x), { label: 'Save maps', class: 'words' })),
      h('section', { class: 'group' }, h('div', { class: 'line between' }, h('h3', {}, 'Layers'), button('plus', 'Lay another layer over it', (e) => this.addPop(e.currentTarget, x, fill), { label: 'Add', class: 'words small_', size: 14, disabled: x.layers.length >= 8 })), list), own, this.mixShape(c, x)); fill();
  };
  // One layer in the list.
  P.mixRow = function (x, l, i, fill) {
    const on = i === x.at, r = h('div', { class: 'layer' + (on ? ' on' : '') + (l.off ? ' off' : ''), 'data-i': i }); r.dab = h('i', { class: 'dab' }); r.name = h('b'); r.spot = h('small');
    const grip = i ? h('button', { type: 'button', class: 'grip', tip: 'Drag it up or down', html: svg('grip', 14), onpointerdown: (e) => this.dragRow(e, x, r, fill) }) : h('span', { class: 'grip' }), eye = button(l.off ? 'eyeoff' : 'eye', l.off ? 'Show it again' : 'Hide it', () => { if (l.off) delete l.off; else l.off = true; x.show(false, true); fill(); }, { size: 15 });
    r.append(grip, h('button', { type: 'button', class: 'pick_', onclick: () => { x.at = i; fill(); } }, r.dab, h('span', { class: 'words' }, r.name, r.spot)), i ? eye : h('span', { class: 'grip' })); return r;
  };
  // Dragged by its grip: it changes places with its neighbours on the way.
  // They are what moves in the page: a row that is moved itself loses the pointer.
  P.dragRow = function (e, x, r, fill) {
    e.preventDefault(); const g = e.currentTarget; g.setPointerCapture(e.pointerId); let i = +r.dataset.i, y = e.clientY, moved = false; const tall = r.offsetHeight + 3, L = x.layers; r.classList.add('held');
    const move = (q) => { let dy = q.clientY - y; while (dy < -tall * 0.55 && i < L.length - 1) { [L[i], L[i + 1]] = [L[i + 1], L[i]]; const p = r.previousElementSibling; r.after(p); p.dataset.i = i; r.dataset.i = ++i; y -= tall; dy += tall; moved = true; } while (dy > tall * 0.55 && i > 1) { [L[i], L[i - 1]] = [L[i - 1], L[i]]; const n = r.nextElementSibling; r.before(n); n.dataset.i = i; r.dataset.i = --i; y += tall; dy -= tall; moved = true; } r.style.transform = `translateY(${dy}px)`; if (moved) { x.at = i; x.show(true); } };
    const end = () => { g.removeEventListener('pointermove', move); r.classList.remove('held'); r.style.transform = ''; if (moved) x.show(false); fill(); }; g.addEventListener('pointermove', move); g.addEventListener('pointerup', end, { once: true }); g.addEventListener('pointercancel', end, { once: true });
  };

  // ---- the chosen layer: what it is, where it lies, how it shines
  P.mixLayer = function (x, fill) {
    const l = x.layer, i = x.at, s = x.surface(), kinds = [['what', 'Surface', 'pattern'], ['where', 'Where', 'where'], ['shine', 'Shine', 'shine']]; if (!l) return []; this.mixTab = this.mixTab || 'what';
    const act = (f, news) => () => { f(); x.show(false, news); fill(); }, tools = h('div', { class: 'acts' }, button('swap', 'Another surface in its place', (e) => this.matPop(e.currentTarget, { title: 'Another surface', go: (m) => { const b = m.look.layers[0], q = twin(b); if (i) { q.mask = l.mask; q.blend = l.blend; } if (l.off) q.off = true; x.layers[i] = q; x.show(false, true); fill(); } }), { size: 15 }),
      i ? button('up', 'One up', act(() => { [x.layers[i], x.layers[i + 1]] = [x.layers[i + 1], x.layers[i]]; x.at++; }), { size: 15, disabled: i >= x.layers.length - 1 }) : null, i ? button('down', 'One down', act(() => { [x.layers[i], x.layers[i - 1]] = [x.layers[i - 1], x.layers[i]]; x.at--; }), { size: 15, disabled: i < 2 }) : null,
      button('copy', 'The same once more', act(() => { const q = twin(l); if (!i) q.mask = { amount: 0.5, noise: 1, noise_size: 0.5, contrast: 0.3 }; x.layers.splice(i + 1, 0, q); x.at++; }, true), { size: 15, disabled: x.layers.length >= 8 }), i ? button('trash', 'Take it away', act(() => { x.layers.splice(i, 1); x.at = Math.min(i, x.layers.length - 1); }, true), { size: 15 }) : null);
    const seg = h('div', { class: 'seg' }, kinds.map(([k, name, ic]) => { const b = h('button', { type: 'button', html: svg(ic, 14) + `<span>${name}</span>`, onclick: () => { this.mixTab = k; fill(); } }); press(b, this.mixTab === k); return b; }));
    const name = h('div', { class: 'whois' }, h('div', { class: 'words' }, h('b', {}, nameOf(l)), h('small', { tip: s.about }, s.name === nameOf(l) ? BV.catName({ section: 'materials', category: s.kind }) : s.name)), tools);
    return [h('section', { class: 'group mixed' }, name, seg, ...(this.mixTab === 'what' ? this.mixWhat(x, l, s, fill) : this.mixTab === 'where' ? this.mixWhere(x, l, i, fill) : this.mixShine(x, l, s, i, fill)))];
  };
  // A slider for one value of a layer; what is as usual is not written down.
  const field = (x, o, k, [key, name, icon, lo, hi, usual, show, tip], bare) => { const box = () => (o[k] = o[k] || {}), now = k ? (o[k] || {})[key] : o[key], put = (v, quick) => { const t = k ? box() : o; if (bare && Math.abs(v - usual) < 1e-6) delete t[key]; else t[key] = tidy(v); x.show(quick); }; return slider({ name, icon, min: lo, max: hi, step: (hi - lo) / 200, value: clamp(now ?? usual, lo, hi), show, tip, go: (v) => put(v, true), done: (v) => put(v, false) }); };
  const swatch = (x, name, tip, value, put) => { const hex = hexOf(value), code = h('span', { class: 'code' }, hex.toUpperCase()), sw = h('label', { class: 'sw1 one', style: `--c:${hex}`, tip }), input = h('input', { type: 'color', value: hex, 'aria-label': name }); input.addEventListener('input', () => { put(input.value); sw.style.setProperty('--c', input.value); code.textContent = input.value.toUpperCase(); x.show(true); }); input.addEventListener('change', () => { put(input.value); x.show(false); }); sw.append(input); return h('div', { class: 'tone' }, sw, h('span', { class: 'words' }, h('b', {}, name), code)); };

  P.mixWhat = function (x, l, s, fill) {
    const out = [], tones = []; for (const c of s.colors) { if (l.metal && c.key === 'main') continue; const short = c.about.split(/[:,.(]/)[0]; tones.push(swatch(x, short, c.about, (l.colors || {})[c.key] || c.value, (v) => { (l.colors = l.colors || {})[c.key] = v; })); }
    // A measured metal brings its colour, straight on and near the rim.
    if (l.metal || s.kind === 'metals') { const m = lib().metals[l.metal]; out.push(h('div', { class: 'kv mid_' }, h('span', {}, 'Measured metal'), button('down', 'Colour from its measured n and k', (e) => this.metalPop(e.currentTarget, x, l, fill), { label: m ? m.name : 'none', class: 'words small_', size: 12 }))); }
    if (tones.length) out.push(h('div', { class: 'tones' }, tones));
    for (const k of s.sets) { const names = namesOf(k); if (names) { const now = Math.round((l.set || {})[k.key] ?? k.value) - k.low; out.push(h('div', { class: 'kv mid_' }, h('span', {}, KIND[k.key] || 'Kind'), button('down', 'Choose another', (e) => this.pickPop(e.currentTarget, names, now, (i) => { (l.set = l.set || {})[k.key] = k.low + i; x.show(false); fill(); }), { label: names[now] || names[0], class: 'words small_', size: 12 }))); continue; }
      const whole_ = whole(k), [a, ...more] = k.about.split(/[:(]/), e = field(x, l, 'set', [k.key, a.trim(), null, k.low, k.high, k.value, (v) => (whole_ ? String(Math.round(v)) : k.high <= 1.0001 && k.low >= 0 ? pct(v) : Math.abs(k.high) >= 10 ? String(Math.round(v)) : two(v)), more.length ? k.about : null]); if (whole_) e.querySelector('input').step = 1; out.push(e); }
    const usual = l.size || s.size, base = s.size, log = (v) => Math.log2(v / base), put = (q) => (v, quick) => { q(v); x.show(quick); }, sl = (o, f) => slider({ ...o, go: (v) => put(f)(v, true), done: (v) => put(f)(v, false) });
    out.push(h('hr'), sl({ name: 'Size', icon: 'size', min: -3.5, max: 3.5, step: 0.05, value: clamp(log(usual), -3.5, 3.5), show: (v) => size(base * 2 ** v), tip: 'How wide one tile of it is in the real world' }, (v) => { l.size = tidy(base * 2 ** v); }), sl({ name: 'Turn', icon: 'turn', min: -180, max: 180, step: 5, value: l.turn || 0, show: (v) => Math.round(v) + '°' }, (v) => { if (v) l.turn = v; else delete l.turn; }),
      sl({ name: 'Relief', icon: 'at_hollows', min: 0, max: 3, step: 0.02, value: l.bump ?? 1, show: pct, tip: 'How strongly its bumps and joints catch the light' }, (v) => { if (Math.abs(v - 1) < 0.011) delete l.bump; else l.bump = v; }),
      typeof l.rough === 'number' ? sl({ name: 'Roughness', icon: 'gloss', min: 0, max: 1, step: 0.01, value: l.rough, show: pct }, (v) => { l.rough = v; }) : sl({ name: 'Rougher', icon: 'gloss', min: -0.6, max: 0.6, step: 0.01, value: Array.isArray(l.rough) ? l.rough[0] : 0, show: plus, tip: 'Duller or shinier than it is by itself' }, (v) => { const k = Array.isArray(l.rough) ? l.rough[1] : 1; if (Math.abs(v) < 0.006 && k === 1) delete l.rough; else l.rough = [tidy(v), k]; }),
      sl({ name: 'Colour changes', icon: 'at_patches', min: 0, max: 1, step: 0.01, value: l.vary || 0, show: pct, tip: 'Slow changes of its tone, so that no one sees it repeat' }, (v) => { if (v < 0.006) delete l.vary; else l.vary = v; }));
    if (s.made) out.push(h('p', { class: 'hint', html: svg('photo', 14) + `<span></span>` })), (out[out.length - 1].lastChild.textContent = `Its picture was made with ${s.made}.`); return out;
  };
  P.mixWhere = function (x, l, i, fill) {
    if (!i) return [h('p', { class: 'hint', html: svg('info', 14) + '<span>The base covers everything. Layers over it can lie on edges, in hollows, on top or in patches.</span>' })]; const m = (l.mask = l.mask || { amount: 1 });
    const spots = h('div', { class: 'tools seven' }, SPOTS.map(([k, name, q]) => h('button', { type: 'button', class: 'tile', tip: name, html: svg('at_' + k, 19), onclick: () => { l.mask = { ...q }; x.show(false); fill(); } })));
    const sized = slider({ name: 'Size of patches', icon: 'size', min: Math.log2(0.01), max: Math.log2(4), step: 0.05, value: Math.log2(clamp(m.noise_size || 0.6, 0.01, 4)), show: (v) => size(2 ** v), go: (v) => { m.noise_size = tidy(2 ** v); x.show(true); }, done: (v) => { m.noise_size = tidy(2 ** v); x.show(false); } }), out = [spots]; for (const f of WHERE) { out.push(field(x, l, 'mask', f, f[0] !== 'amount' && f[0] !== 'contrast')); if (f[0] === 'noise') out.push(sized); }
    return [...out, h('hr'), ...LIES.map((f) => field(x, l, 'blend', f, true))];
  };
  P.mixShine = function (x, l, s, i, fill) {
    const usual = s.look || {}, has = (k) => (l.look || {})[k] !== undefined || usual[k] !== undefined, clear = !i && ((l.look || {}).glass ?? usual.glass ?? 0) > 0, metal = !!l.metal || s.kind === 'metals', all = [...(clear || (!i && this.mixAll) ? CLEAR : []), ...SHINE.filter(([k]) => !(metal && k === 'ior'))].map((f) => (usual[f[0]] !== undefined ? [...f.slice(0, 5), usual[f[0]], ...f.slice(6)] : f)), first = ['coat', 'sheen', 'scatter', ...(metal ? ['aniso'] : ['ior']), ...(clear ? CLEAR.map((f) => f[0]) : [])], shown = all.filter(([k]) => this.mixAll || has(k) || first.includes(k)), out = [];
    // Light that has a colour of its own.
    const toned = (k, name, of) => { if ((l.look || {})[of] ?? usual[of]) out.push(h('div', { class: 'tones' }, swatch(x, name, name, (l.look || {})[k] ?? usual[k] ?? (k === 'sheen_color' ? '#ffffff' : k === 'scatter_color' ? '#ff9a68' : '#e0e2e6'), (v) => { (l.look = l.look || {})[k] = v; }))); };
    for (const f of shown) { out.push(field(x, l, 'look', f)); if (f[0] === 'sheen') toned('sheen_color', 'Colour of the hairs', 'sheen'); if (f[0] === 'scatter') toned('scatter_color', 'Colour inside', 'scatter'); if (f[0] === 'cloudy') toned('cloud_color', 'Colour of the cloud', 'cloudy'); if (f[0] === 'veil') toned('veil_color', 'Colour of the veils', 'veil'); if (f[0] === 'glass' && clear) { const d = (l.look || {}).glass_depth ?? usual.glass_depth ?? 0.05, put = (v, quick) => { (l.look = l.look || {}).glass_depth = tidy(2 ** v); x.show(quick); }; out.push(slider({ name: 'Colour depth', icon: 'size', min: Math.log2(0.002), max: Math.log2(8), step: 0.05, value: clamp(Math.log2(d), -9, 3), show: (v) => size(2 ** v), tip: 'After so much of it light has its colour (Beer’s law)', go: (v) => put(v, true), done: (v) => put(v, false) })); } }
    out.push(h('div', { class: 'line' }, button(this.mixAll ? 'up' : 'down', this.mixAll ? 'Only what matters here' : 'Every way to shine', () => { this.mixAll = !this.mixAll; fill(); }, { label: this.mixAll ? 'Fewer' : 'More ways to shine', class: 'words', size: 14 }))); return out;
  };
  P.pickPop = function (b, names, now, go) { this.pop(b, h('div', { class: 'picks tall' }, names.map((n, i) => { const t = h('button', { type: 'button', class: 'pick' + (i === now ? ' on' : ''), html: svg(i === now ? 'check' : 'pattern', 13) + '<span></span>', onclick: () => { this.closePop(); go(i); } }); t.lastChild.textContent = n; return t; })), 'seats'); };
  P.metalPop = function (b, x, l, fill) {
    const M = lib().metals, set = (k) => { this.closePop(); if (k) { const q = M[k]; l.metal = k; (l.colors = l.colors || {}).main = BV.hexOf(q.f0); (l.look = l.look || {}).f82 = q.f82; } else { delete l.metal; if (l.look) delete l.look.f82; } x.show(false); fill(); };
    this.pop(b, h('div', { class: 'picks tall' }, [['', { name: 'None: any colour', f0: null }], ...Object.entries(M)].map(([k, q]) => { const t = h('button', { type: 'button', class: 'pick' + ((l.metal || '') === k ? ' on' : ''), tip: q.from || null, html: (q.f0 ? `<i class="dab metal" style="--c:${BV.hexOf(q.f0)}"></i>` : svg('close', 13)) + '<span></span>', onclick: () => set(k) }); t.lastChild.textContent = q.name; return t; })), 'seats');
  };

  // ---- the shape it is shown on, and how big it is
  const SHAPE = [['ball', 'Ball on a stand', 'is_ball'], ['sphere', 'Ball', 'is_sphere'], ['cube', 'Cube', 'is_cube'], ['panel', 'Panel', 'is_panel'], ['cloth', 'Cloth', 'is_cloth'], ['gem', 'Cut stone', 'is_gem'], ['pool', 'Pool', 'is_pool']];
  P.mixShape = function (c, x) {
    const e = c.entry, a = this.app, seg = h('div', { class: 'seg' }, SHAPE.filter(([k]) => BV.SHAPES[k]).map(([k, name, ic]) => { const b = h('button', { type: 'button', tip: name, html: svg(ic, 16), onclick: () => { if (e.shape === k) return; BV.onShape(e, k); const i = a.slots.findIndex((s) => s.car === c); a.again(e.id, i); } }); press(b, e.shape === k); return b; }));
    const now = c.shown || BV.sizeOf(e.look); return group('Shown on', seg, slider({ name: 'It is this big', icon: 'size', min: Math.log2(0.03), max: Math.log2(12), step: 0.05, value: clamp(Math.log2(now), -5, 3.6), show: (v) => size(2 ** v), tip: 'As if the shape were this wide in the real world', go: (v) => { c.shown = e.shown = 2 ** v; BV.fitLook(c); a.redraw(); } }));
  };

  // ---- one more layer
  P.addPop = function (b, x, fill) {
    const put = (l) => { this.closePop(); x.layers.push(twin(l)); x.at = x.layers.length - 1; this.mixTab = 'where'; x.show(false, true); fill(); };
    this.matPop(b, { title: 'Any material as a layer', before: [h('h3', {}, 'What happens to things'), h('div', { class: 'tiles extras' }, EXTRAS.map(([name, ic, l]) => h('button', { type: 'button', class: 'tile', html: svg(ic, 20) + `<span>${name}</span>`, onclick: () => put(l) })))], go: (m) => { const l = twin(m.look.layers[0]); l.mask = { ...SPOTS[5][2] }; put(l); } });
  };
  // Choosing one material out of the library: by shelf, by words, by its picture.
  P.matPop = function (b, o) {
    const all = this.app.list.filter((v) => v.look), kinds = this.catsOf('materials').filter((k) => all.some((v) => BV.catOf(v) === k)), at = (v) => kinds.indexOf(BV.catOf(v)); all.sort((p, q) => at(p) - at(q)); const find = h('input', { type: 'text', placeholder: 'Search', spellcheck: false, autocomplete: 'off', 'aria-label': 'Search the materials' }), chips = h('div', { class: 'chips_' }), grid = h('div', { class: 'matgrid' }), said = h('span', { class: 'count' }); let cat = this.matCat && kinds.includes(this.matCat) ? this.matCat : '';
    const fill = () => { const w = find.value.toLowerCase().split(/\s+/).filter(Boolean), l = all.filter((v) => (!cat || BV.catOf(v) === cat) && w.every((q) => `${v.name} ${v.kind} ${v.about} ${v.category} ${v.id}`.toLowerCase().includes(q))); said.textContent = l.length; for (const c of chips.children) press(c, c.dataset.k === cat); grid.replaceChildren(...l.map((v) => h('button', { type: 'button', class: 'mat', tip: v.name, onclick: () => { this.closePop(); o.go(v); } }, this.matDab(v), h('span', {}, v.name)))); if (!l.length) grid.append(h('p', { class: 'none' }, 'Nothing found.')); grid.scrollTop = 0; };
    chips.append(...kinds.map((k) => h('button', { type: 'button', class: 'ib', 'data-k': k, tip: BV.catName({ section: 'materials', category: k }), html: svg(BV.catSign({ section: 'materials', category: k }), 16), onclick: () => { cat = this.matCat = cat === k ? '' : k; fill(); } }))); find.addEventListener('input', fill); find.addEventListener('keydown', (e) => { if (e.key === 'Enter') { const f = grid.querySelector('.mat'); if (f) f.click(); } });
    const p = this.pop(b, h('div', { class: 'matpick' }, ...(o.before || []), h('div', { class: 'line between' }, h('h3', {}, o.title || 'Materials'), said), h('label', { class: 'find', html: svg('search', 15) }, find), chips, grid), 'mats'); if (p) { this.aside(p); fill(); if (!matchMedia('(pointer:coarse)').matches) find.focus(); } return p;
  };
  // Its picture; without one a ball in its colour.
  P.matDab = function (v) { const e = h('span', { class: 'thumb', style: `--c:${wholeOf(v.look)}` }, h('i', { class: 'dab big' })), im = h('img', { alt: '', loading: 'lazy', decoding: 'async', draggable: false }); im.addEventListener('load', () => e.classList.add('has')); im.addEventListener('error', () => im.remove()); im.src = v.thumb; e.append(im); return e; };

  // ---- save, load, make one's own
  P.mixSave = function (b, x) {
    const e = x.car.entry, clean = () => { const s = twin(x.spec); delete s.id; delete s.thumb; delete s.order; return JSON.stringify({ format: 0, version: 0, ...s, ...{ format: 'layered-material', version: 2 } }, null, 1) + '\n'; }, file = (name) => `${name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'material'}.material.json`, mine = KEPT.read().own.some((m) => m.id === e.id);
    const name = h('input', { type: 'text', class: 'word', value: mine ? e.name : `${e.name}, mine`, spellcheck: false, 'aria-label': 'Its name' }), keep = () => { const n = name.value.trim(); if (!n) { name.focus(); return; } this.closePop(); this.makeOwn(x, n); }; name.addEventListener('keydown', (q) => { if (q.key === 'Enter') keep(); });
    const load = h('input', { type: 'file', accept: '.json,application/json', hidden: true, onchange: async () => { const f = load.files[0]; if (!f) return; try { const s = JSON.parse(await f.text()); if (!Array.isArray(s.layers) || !s.layers.length || s.layers.some((l) => !lib().surfaces[l.surface])) throw new Error(); this.closePop(); x.was.push(x.said); x.next.length = 0; x.to(JSON.stringify({ ...x.spec, layers: s.layers.slice(0, 8), show: s.show || x.spec.show })); this.toast('check', 'Loaded.'); } catch (err) { this.toast('warn', 'That file is no material of ours.', true); } } });
    this.pop(b, h('div', { class: 'stack' }, h('div', { class: 'group' }, h('h3', {}, 'Keep it on a shelf of your own'), h('div', { class: 'line one_' }, name, button('check', 'Keep it', keep, { label: 'Keep', class: 'words main' }))), h('div', { class: 'group' }, h('h3', {}, 'Its settings'), h('div', { class: 'line' }, button('file', 'Save its settings as a file', () => { this.closePop(); saveAs(new Blob([clean()], { type: 'application/json' }), file(e.name)); this.toast('check', 'The file is in your downloads.'); }, { label: 'Save file', class: 'words' }), button('open', 'Load settings from a file', () => load.click(), { label: 'Load file', class: 'words' }), button('copy', 'Copy its settings as text, for any AI', async () => { this.closePop(); try { await navigator.clipboard.writeText(clean()); this.toast('copy', 'Copied. Paste it into a chat with any AI.'); } catch (err) { this.toast('warn', 'Copying was refused. Save it as a file.', true); } }, { label: 'Copy', class: 'words' }), load))), 'saver');
  };
  const saveAs = (BV.saveAs = (blob, name) => { const u = URL.createObjectURL(blob), l = h('a', { href: u, download: name }); document.body.append(l); l.click(); l.remove(); setTimeout(() => URL.revokeObjectURL(u), 4000); });
  // One's own stands on the shelf "Your own", with its picture as it is now.
  P.makeOwn = async function (x, name) {
    const a = this.app, own = KEPT.read().own, id = 'mine-' + Date.now().toString(36), m = { ...twin(x.spec), id, name, kind: 'mine', family: x.spec.family || '', about: x.spec.about || '', order: 9000 + own.length, show: { ...(x.spec.show || {}), shape: x.car.entry.shape, size: x.car.shown } };
    try { m.thumb = await this.smallPicture(x.car); } catch (e) { console.error(e); } own.push(m); if (!KEPT.write()) { own.pop(); this.toast('warn', 'There is no room left in this browser. Save it as a file.', true); return; }
    const e = BV.entryOf(m); a.list.push({ ...e, maker: 'claude', section: 'materials' }); if (x.changed && !x.id.startsWith('mine-')) x.reset(); this.turnTo('materials', { cat: 'mine' }); this.open(id); this.toast('check', `“${name}” is on your own shelf.`);
  };
  P.dropOwn = function (id) { const a = this.app, all = KEPT.read(), i = all.own.findIndex((m) => m.id === id), at = a.list.findIndex((v) => v.id === id); if (i < 0) return; all.own.splice(i, 1); KEPT.write(); if (at >= 0) a.list.splice(at, 1); this.cards.delete(id); const cats = this.catsOf('materials'); this.turnTo('materials', { cat: cats.includes('mine') ? 'mine' : 'all' }); const next = this.shown()[0]; if (next) this.open(next.id); this.toast('trash', 'Taken off your shelf.'); };
  // As much of the picture as the shape fills, with a little air around it.
  P.smallPicture = async function (car) {
    const a = this.app, s = a.slots.find((q) => q.car === car), u = s && a.picture(); if (!u) return null; const im = new Image(); im.src = u; await im.decode();
    const at = a.area(a.slots.indexOf(s)), m = s.view.vp, half = car.size.map((v) => v / 2); let x0 = 1e9, x1 = -1e9, y0 = 1e9, y1 = -1e9;
    for (let i = 0; i < 27; i++) { const d = [i % 3, Math.floor(i / 3) % 3, Math.floor(i / 9)].map((v) => v - 1), n = Math.hypot(...d) || 1, p = car.mid.map((v, k) => v + (d[k] / n) * half[k] * 1.08), q = [0, 1, 3].map((r) => m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]), x = at.x + (q[0] / q[2] * 0.5 + 0.5) * at.w, y = im.height - at.y - (q[1] / q[2] * 0.5 + 0.5) * at.h; x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
    const W = 320, H = 180, tall = Math.max(y1 - y0, (x1 - x0) * H / W) * 1.06, wide = tall * W / H, c = document.createElement('canvas'), g = c.getContext('2d'); c.width = W; c.height = H; g.fillStyle = '#1b1c1f'; g.fillRect(0, 0, W, H);
    g.drawImage(im, (x0 + x1 - wide) / 2, (y0 + y1 - tall) / 2, wide, tall, 0, 0, W, H); return c.toDataURL('image/jpeg', 0.82);
  };

  // ---- the facts of a material
  P.matFacts = function (v, c) {
    const L = c && c.look ? c.look.spec.layers.filter((l) => !l.off) : v.look.layers, S = lib().surfaces, b = L[0], s = S[b.surface] || {}, { row, tag } = BV.dom, k = { ...s.look, ...b.look }, m = b.metal && lib().metals[b.metal], deep = (b.deep ?? s.deep) * ((b.size || s.size) / s.size), f0 = m ? m.f0 : k.f0 ? [k.f0, k.f0, k.f0] : Array(3).fill((((k.ior || 1.5) - 1) / ((k.ior || 1.5) + 1)) ** 2), made = [...new Set(L.map((l) => (S[l.surface] || {}).made).filter(Boolean))], mean = c && c.look && c.look.mean();
    return [group(null, h('div', { class: 'whois' }, h('div', {}, h('b', {}, v.name), h('small', {}, v.kind)), tag(v.maker)), v.about ? h('p', { class: 'about' }, v.about) : null, v.id.startsWith('mine-') ? h('div', { class: 'line' }, button('trash', 'Take it off your shelf', () => this.dropOwn(v.id), { label: 'Take away', class: 'words' })) : null),
      group('Layers', ...L.map((l, i) => row(nameOf(l), i ? spotOf(l) : 'Base'))),
      group('True values', m ? row('Measured metal', m.name, m.from) : row('Refractive index', (k.ior || 1.5).toFixed(2)), row('Reflects, straight on', f0[0] === f0[1] && f0[1] === f0[2] ? (f0[0] * 100).toFixed(1) + '%' : f0.map((q) => Math.round(q * 100)).join(' / ') + '%', 'Of red, green and blue light'), mean ? row('Mean colour', h('span', { class: 'withdot' }, h('i', { style: `background:${BV.hexOf(mean.col)}` }), BV.hexOf(mean.col).toUpperCase())) : null, mean ? row('Mean roughness', pct(mean.rough)) : null, row('One tile', size(b.size || s.size)), row('Depth of the relief', deep < 0.00095 ? Math.round(deep * 1e6) + ' µm' : (deep * 1000).toFixed(deep < 0.01 ? 1 : 0) + ' mm')),
      group('How it is made', row('Drawn', made.length ? 'by formulas, from a picture' : 'by formulas alone'), ...made.map((q) => row('Pictures by', q)), row('Repeats', 'without a seam'), row('Laid on', { up: 'upright', grain: 'along the grain', own: 'as the shape is cut', top: 'from above' }[b.lay || s.lay] || 'from three sides'))].filter(Boolean);
  };
})();
