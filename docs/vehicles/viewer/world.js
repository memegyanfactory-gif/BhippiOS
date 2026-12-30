// The world: many pieces in one scene, from one file (data/world.js; its form
// is written down in docs/vehicles/CONTRACT.md, "World"). Each piece is loaded
// once in light versions made beforehand (far.py) and drawn as often as it
// stands there; what is far off gets a coarser one, what is not seen nothing.
'use strict';
(() => {
  const BV = window.BV, { V, M, S } = BV, RAD = Math.PI / 180, STRIDE = 20;
  const KINDS = ['lawn', 'meadow', 'earth', 'sand', 'rock', 'paving', 'asphalt', 'gravel', 'field', 'concrete', 'forest', 'none'], SAME = { grass: 'lawn', slabs: 'paving', stone: 'paving', dirt: 'earth', beach: 'sand', road: 'asphalt', hole: 'none', wood: 'forest', woods: 'forest' };
  const RADII = [13, 46, 170, 820], ATLAS = 4096, HALF = ATLAS / 2, MOST = 16;
  // A step is good enough where its error stays below this many pixels.
  const PIXELS = 1.3, EYE = 1.7;
  // So many different walls, roofs and leaves fit on the card at once.
  const PICTURES = 480;
  // Materials stand in columns of 8192: a world of all pieces has more than twenty thousand.
  const COLUMNS = 4;
  const clamp = (x, a, b) => Math.max(a, Math.min(b, x)), mix = (a, b, t) => a + (b - a) * t, soft = (x) => { x = clamp(x, 0, 1); return x * x * (3 - 2 * x); };
  const quat = (yaw, pitch = 0, roll = 0) => { const [a, b, c] = [yaw / 2, pitch / 2, roll / 2].map((x) => [Math.sin(x), Math.cos(x)]); return [a[1] * b[0] * c[1] + a[0] * b[1] * c[0], a[0] * b[1] * c[1] - a[1] * b[0] * c[0], a[1] * b[1] * c[0] - a[0] * b[0] * c[1], a[1] * b[1] * c[1] + a[0] * b[0] * c[0]]; };

  // ---- the file
  // `world=name` in the address opens data/world-<name>.js instead.
  const OTHER = new URLSearchParams(location.search).get('world') || '';
  let told = null; window.worldData = (w) => { told = w; };
  const readWorld = (n = 0) => new Promise((ok, no) => {
    const s = document.createElement('script'); told = null; s.src = `data/world${/^[a-z0-9-]+$/.test(OTHER) ? '-' + OTHER : ''}.js` + (n ? '?' + n : '');
    s.onload = () => { s.remove(); if (told) ok(told); else no(new Error('data/world.js holds no world.')); }; s.onerror = () => { s.remove(); if (n < 3) setTimeout(() => readWorld(n + 1).then(ok, no), 300 * (n + 1)); else no(new Error('There is no data/world.js yet.')); };
    document.head.append(s);
  });

  // Walls, roofs and leaves: pictures that repeat, each once for all pieces.
  class Tiles {
    constructor(g) { this.g = g; this.n = 0; this.cap = 0; this.of = new Map(); this.raw = new Map(); this.tex = [null, null, null]; this.grow(12); }
    grow(cap) {
      const g = this.g, gl = g.gl, old = this.tex, SIZE = 512, L = 10; g.forget();
      this.tex = [gl.SRGB8_ALPHA8, gl.RGBA8, gl.RGBA8].map((f, i) => {
        const t = gl.createTexture(); gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D_ARRAY, t); gl.texStorage3D(gl.TEXTURE_2D_ARRAY, L, f, SIZE, SIZE, cap);
        gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); if (g.aniso) gl.texParameterf(gl.TEXTURE_2D_ARRAY, g.aniso.TEXTURE_MAX_ANISOTROPY_EXT, Math.min(8, g.flattest));
        if (old[i]) { const fb = gl.createFramebuffer(); gl.bindFramebuffer(gl.READ_FRAMEBUFFER, fb); for (let k = 0; k < this.n; k++) { gl.framebufferTextureLayer(gl.READ_FRAMEBUFFER, gl.COLOR_ATTACHMENT0, old[i], 0, k); gl.copyTexSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, k, 0, 0, SIZE, SIZE); } gl.bindFramebuffer(gl.READ_FRAMEBUFFER, null); gl.deleteFramebuffer(fb); gl.deleteTexture(old[i]); gl.generateMipmap(gl.TEXTURE_2D_ARRAY); }
        return t;
      }); this.cap = cap; this.stale = false;
    }
    async picture(key, i) {
      if (!key) { const c = new OffscreenCanvas(512, 512), x = c.getContext('2d'); x.fillStyle = i === 2 ? 'rgb(128,128,255)' : '#fff'; x.fillRect(0, 0, 512, 512); return createImageBitmap(c); }
      // Two pieces may ask for the same picture at the same time.
      if (!this.raw.has(key)) this.raw.set(key, BV.fetchPiece({ id: 'tile.' + key, file: `data/tiles/${key}.js` }).then((text) => new Blob([Uint8Array.from(atob(text), (c) => c.charCodeAt(0))], { type: 'image/webp' })));
      return createImageBitmap(await this.raw.get(key), { premultiplyAlpha: 'none', colorSpaceConversion: 'none' });
    }
    // Water gathers in the low places of a relief: its height goes into the
    // fourth channel, worked out from a small picture of it.
    high(p) {
      const N = 512, n = 256, draw = (s) => { const c = new OffscreenCanvas(s, s), x = c.getContext('2d', { willReadFrequently: true }); x.drawImage(p, 0, 0, s, s); return x.getImageData(0, 0, s, s).data; }, low = BV.heightOf(draw(n), n), all = draw(N); p.close();
      for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) { const u = (x >> 1) + ((x & 1) << 0), v = (y >> 1) + (y & 1), a = low[(y >> 1) * n + (x >> 1)], b = low[(y >> 1) * n + (u % n)], c = low[(v % n) * n + (x >> 1)], d = low[(v % n) * n + (u % n)]; all[(y * N + x) * 4 + 3] = (a + b + c + d) >> 2; } return new Uint8Array(all.buffer);
    }
    // The number of the layer that holds these three.
    layer(keys) {
      const k = keys.join(); if (!this.of.has(k)) this.of.set(k, (async () => {
        const pics = await Promise.all(keys.map((x, i) => this.picture(x, i))); if (this.gone) return 0; const gl = this.g.gl; if (this.n === this.cap) { if (this.cap >= PICTURES) { console.warn('no room for another picture'); return -1; } this.grow(Math.min(PICTURES, Math.ceil(this.cap * 1.4))); } const at = this.n++;
        if (keys[2]) pics[2] = this.high(pics[2]);
        gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1); pics.forEach((p, i) => { gl.activeTexture(this.g.spare); gl.bindTexture(gl.TEXTURE_2D_ARRAY, this.tex[i]); gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, at, 512, 512, 1, gl.RGBA, gl.UNSIGNED_BYTE, p); if (p.close) p.close(); }); this.stale = true; return at;
      })()); return this.of.get(k);
    }
    fresh() { if (!this.stale) return; const gl = this.g.gl; for (const t of this.tex) { gl.activeTexture(this.g.spare); gl.bindTexture(gl.TEXTURE_2D_ARRAY, t); gl.generateMipmap(gl.TEXTURE_2D_ARRAY); } this.stale = false; }
    free() { this.gone = true; for (const t of this.tex) this.g.gl.deleteTexture(t); }
  }

  // One light version of a piece: its steps on the card.
  const readLight = (g, bytes) => {
    const raw = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes), d = new DataView(raw.buffer, raw.byteOffset, raw.byteLength); if (d.getUint32(0, true) !== 0x31524146) throw new Error('This is no light version.');
    const n = d.getUint32(4, true), head = JSON.parse(new TextDecoder().decode(raw.subarray(8, 8 + n))), pad = (k) => (4 - (k % 4)) % 4, gl = g.gl; let p = 8 + n + pad(n);
    const steps = head.levels.map((l) => {
      const v = raw.subarray(p, p + l.verts * STRIDE); p += v.length; const i = raw.subarray(p, p + l.count * (l.wide ? 4 : 2)); p += i.length + pad(i.length);
      const vao = gl.createVertexArray(), vb = gl.createBuffer(), ib = gl.createBuffer(); gl.bindVertexArray(vao); gl.bindBuffer(gl.ARRAY_BUFFER, vb); gl.bufferData(gl.ARRAY_BUFFER, v, gl.STATIC_DRAW); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, i, gl.STATIC_DRAW);
      for (const [k, size, type, at] of [[0, 4, gl.UNSIGNED_SHORT, 0], [1, 3, gl.BYTE, 8], [2, 1, gl.UNSIGNED_BYTE, 11], [3, 4, gl.UNSIGNED_BYTE, 12], [4, 2, gl.UNSIGNED_SHORT, 16]]) { gl.enableVertexAttribArray(k); gl.vertexAttribPointer(k, size, type, true, STRIDE, at); }
      gl.bindVertexArray(null); return { ...l, vao, vb, ib, type: l.wide ? gl.UNSIGNED_INT : gl.UNSIGNED_SHORT, bytes: v.length + i.length };
    });
    return { head, steps };
  };

  // How the day goes: the sun rises in the east (+x) at six, stands in the south
  // (+z) at one and sets at eight.
  const sunAt = (t) => { const a = (t - 6) / 14; return { a, up: a >= 0 && a <= 1 ? 56 * Math.sin(Math.PI * a) : a > 1 ? -Math.min(30, (a - 1) * 14 * 9) : -Math.min(30, -a * 14 * 9), turn: 90 - 180 * a }; };
  const heaven = (t, rain) => {
    const s = sunAt(t), low = 1 - soft((s.up - 9) / 24), base = { n: 2, room: null, sun: null, floor: [0.115, 0.125, 0.085], sat: 1.2, exp: 1, name: '' };
    if (s.up < 1.5) { const deep = soft((1.5 - s.up) / 13); return { ...base, sun: { size: 1.5 }, night: 0.25 + 0.75 * deep, lamps: 1, open: { turn: s.turn, up: 2, dusk: true, light: mix(1.25, 0.10, deep) * (rain ? 0.7 : 1), white: [mix(1, 0.62, deep), mix(1, 0.80, deep), mix(1, 1.25, deep)], cloud: [0, 1500, 900, 0.028], veil: [0, 0.46, 0.74], hills: [0.80, 0.42, 1500] } }; }
    if (rain) return { ...base, sun: { size: 11 }, night: 0, lamps: s.up < 14 ? 1 : 0, open: { turn: s.turn, up: Math.max(24, s.up), haze: 2, light: 14 * mix(0.35, 1, soft(s.up / 26)), white: [1, 1, 1], sunny: 0.03, grey: 1, cloud: [0, 1, 1, 0], veil: [0, 0, 1], hills: [0.86, 0.5, 700] } };
    return { ...base, sun: { size: 0.8 }, night: 0, lamps: s.up < 7 ? 1 : 0, open: { turn: s.turn, up: Math.max(3.5, s.up), haze: mix(1.2, 2.4, low), light: 14.5, white: [mix(1, 0.92, low), 1, mix(1, 1.12, low)], cloud: [mix(0.55, 0.44, low), 1450, mix(1300, 900, low), 0.025], veil: [mix(0.35, 0.8, low), 0.48, 0.78], hills: [0.82, 0.42, mix(3200, 1300, low)] } };
  };

  class World {
    constructor(app) {
      Object.assign(this, { app, g: app.g, on: false, ready: false, cam: { at: [0, 4, 20], yaw: Math.PI, pitch: -0.1, fov: 55 * RAD }, walk: false, time: 10, rain: false, wet: 0, fall: 0, alive: true, clock: 0, n: 0, pieces: new Map(), keys: new Set(), speed: 14, asked: 0, busy: 0, raf: 0, last: 0, fps: 0, heard: {}, inset: { l: 0, r: 0 } });
      const gl = this.g.gl; this.clip = gl.getExtension('EXT_clip_control'); this.zero = !!this.clip;
    }
    tell(what, ...a) { for (const f of this.heard[what] || []) f(...a); } listen(what, f) { (this.heard[what] = this.heard[what] || []).push(f); }

    // ---- opening and closing
    async open() {
      this.on = true; this.last = 0; this.fault = ''; if (this.ready) { this.changed(); return; } this.moved0 = false; this.clock = 0; this.keys.clear(); this.tell('state');
      let w; try { w = this.data = await readWorld(); } catch (e) { this.fault = e.message; this.tell('state'); throw e; } if (!this.on) return; this.name = w.name || 'World'; this.lay(w); this.stand(w); this.start(w); this.views = (w.views || []).map((v, i) => ({ ...v, i })); this.ready = true;
      const v = this.views[0]; if (v) this.to(v, true); else this.look([0, 30, this.size[1] * 0.4], [0, 0, 0]); this.tell('state'); this.changed();
    }
    // Everything on the card is let go; the file stays read.
    close() {
      this.on = false; cancelAnimationFrame(this.raf); this.raf = 0; const gl = this.g.gl; for (const p of this.pieces.values()) this.drop(p); this.pieces.clear(); if (this.tiles) this.tiles.free(); for (const k of ['tHill', 'tPaint', 'tInst', 'tVis', 'tParts', 'tMats', 'tLamps', 'pool', 'near', 'shade']) if (this[k]) { gl.deleteTexture(this[k]); this[k] = null; } for (const k of ['fPool', 'fNear', 'fShade']) if (this[k]) { gl.deleteFramebuffer(this[k]); this[k] = null; }
      if (this.place) { this.place.free(); this.place = null; } this.targets(0, 0); this.tiles = null; this.ready = false; this.g.forget(); this.tell('state');
    }
    drop(p) { const gl = this.g.gl; for (const s of [...(p.steps || [])]) if (s) { gl.deleteVertexArray(s.vao); gl.deleteBuffer(s.vb); gl.deleteBuffer(s.ib); } p.steps = null; }

    // ---- the land
    lay(w) {
      const g = this.g, G = w.ground || {}, step = (this.step = G.step || 10), [W, D] = (this.size = w.size || [400, 400]), nx = (this.nx = Math.round(W / step) + 1), nz = (this.nz = Math.round(D / step) + 1), H = (this.heights = new Float32Array(nx * nz)); (G.heights || []).flat().forEach((h, i) => { if (i < H.length) H[i] = h; });
      const px = new Float32Array(nx * nz * 4), at = (x, z) => H[clamp(z, 0, nz - 1) * nx + clamp(x, 0, nx - 1)]; for (let z = 0; z < nz; z++) for (let x = 0; x < nx; x++) px.set([at(x, z), (at(x + 1, z) - at(x - 1, z)) / (2 * step), (at(x, z + 1) - at(x, z - 1)) / (2 * step), 0], (z * nx + x) * 4);
      this.tHill = g.texture({ w: nx, h: nz, data: px, format: 'RGBA32F' }); this.uHill = [-W / 2, -D / 2, step, Math.max(2500, W * 2)]; this.uHillN = [nx, nz, 0, 0]; this.water = w.water ?? null;
      // What the ground is made of, cell by cell: shapes one over the other.
      const c = G.cell || Math.max(0.5, Math.max(W, D) / 2048), cw = Math.ceil(W / c), ch = Math.ceil(D / c), cells = new Uint8Array(cw * ch), list = Array.isArray(G.paint) ? G.paint : [{ kind: G.paint || 'lawn' }], num = (k) => { const i = KINDS.indexOf(SAME[k] || k); return i < 0 ? 0 : i; };
      const poly = (pts, k) => { let z0 = 1e9, z1 = -1e9; const P = pts.map(([x, z]) => [(x + W / 2) / c, (z + D / 2) / c]); for (const p of P) { z0 = Math.min(z0, p[1]); z1 = Math.max(z1, p[1]); } for (let z = Math.max(0, Math.floor(z0)); z < Math.min(ch, Math.ceil(z1)); z++) { const y = z + 0.5, xs = []; for (let i = 0; i < P.length; i++) { const a = P[i], b = P[(i + 1) % P.length]; if (a[1] <= y !== b[1] <= y) xs.push(a[0] + ((y - a[1]) / (b[1] - a[1])) * (b[0] - a[0])); } xs.sort((a, b) => a - b); for (let i = 0; i + 1 < xs.length; i += 2) cells.fill(k, z * cw + clamp(Math.round(xs[i]), 0, cw), z * cw + clamp(Math.round(xs[i + 1]), 0, cw)); } };
      const round = (x, z, r, k) => poly(Array.from({ length: 28 }, (_, i) => [x + r * Math.cos((i / 28) * 2 * Math.PI), z + r * Math.sin((i / 28) * 2 * Math.PI)]), k);
      for (const s of list) { const k = num(s.kind); if (s.poly) poly(s.poly, k); else if (s.rect) { const [x0, z0, x1, z1] = s.rect; poly([[x0, z0], [x1, z0], [x1, z1], [x0, z1]], k); } else if (s.circle) round(...s.circle, k); else if (s.line) { const r = (s.wide || 4) / 2; s.line.forEach(([x, z], i) => { if (i) round(x, z, r, k); const n = s.line[i + 1]; if (!n) return; const d = [n[0] - x, n[1] - z], l = Math.hypot(...d) || 1, a = [(-d[1] / l) * r, (d[0] / l) * r]; poly([[x + a[0], z + a[1]], [n[0] + a[0], n[1] + a[1]], [n[0] - a[0], n[1] - a[1]], [x - a[0], z - a[1]]], k); }); } else cells.fill(k); }
      this.cells = cells; this.cell = c; this.cw = cw; this.tPaint = g.texture({ w: cw, h: ch, data: cells, format: 'R8UI' }); this.uPaintR = [-W / 2, -D / 2, c, 0];
    }
    // The height of the ground: two triangles for each square, cut from its
    // corner at the least x and z to the opposite one.
    ground(x, z) {
      const s = this.step, a = clamp((x + this.size[0] / 2) / s, 0, this.nx - 1.0001), b = clamp((z + this.size[1] / 2) / s, 0, this.nz - 1.0001), i = Math.floor(a), j = Math.floor(b), u = a - i, v = b - j, H = this.heights, n = this.nx, o = j * n + i, h00 = H[o], h10 = H[o + 1] ?? h00, h01 = H[o + n] ?? h00, h11 = H[o + n + 1] ?? h00; return u >= v ? h00 + u * (h10 - h00) + v * (h11 - h10) : h00 + v * (h01 - h00) + u * (h11 - h01);
    }

    // ---- what stands on it
    stand(w) {
      const list = this.app.list, sets = (w.sets || []).filter((s) => s.at && s.at.length), moving = w.moving || [], n = sets.reduce((s, q) => s + q.at.length, 0); this.fixed = n; this.count = n + moving.length; const N = Math.ceil((this.count * 4) / 1024) * 256 || 256, I = (this.inst = new Float32Array(N * 16)), r = BV.chance(77); this.pieces.clear(); let k = 0;
      const piece = (id) => { if (!this.pieces.has(id)) { const e = list.find((v) => v.id === id) || (w.cards && w.cards[id] ? { id, section: 'buildings', ...w.cards[id] } : null); this.pieces.set(id, { id, entry: e, insts: [], state: e ? 'none' : 'missing', steps: null, near: 'none' }); } return this.pieces.get(id); }, tint = (o, c) => { if (typeof c === 'string') { const t = BV.hex(c); I.set([...t, 1], o + 12); } };
      for (const s of sets) { const p = piece(s.id); for (const a of s.at) { const [x, y, z, yaw = 0, scale = 1, color] = a, o = k * 16; I.set([x, y ?? this.ground(x, z), z, scale, ...quat(yaw * RAD), 0, 0, r(), 0], o); tint(o, color); p.insts.push(k++); } }
      this.movers = moving.map((m) => { const p = piece(m.id), o = k * 16; I.set([0, 0, 0, m.scale || 1, 0, 0, 0, 1, 0, 0, r(), 1], o); tint(o, m.color); p.insts.push(k); return this.path(m, p, k++); });
      const g = this.g; this.tInst = g.texture({ w: 1024, h: Math.ceil((this.count * 4) / 1024) || 1, data: I.subarray(0, (Math.ceil((this.count * 4) / 1024) || 1) * 4096), format: 'RGBA32F', nearest: true }); this.vis = new Uint32Array(1024 * 64); this.tVis = g.texture({ w: 1024, h: 64, format: 'R32UI' });
      this.partRows = 1; this.matRows = 0; this.tParts = g.texture({ w: 4, h: 8192, format: 'RGBA32F', nearest: true }); this.tMats = g.texture({ w: 4 * COLUMNS, h: 8192, format: 'RGBA32F', nearest: true }); this.tiles = new Tiles(g); this.todo = [...this.pieces.values()].filter((p) => p.state === 'none').length; this.done = 0; this.missing = [...this.pieces.values()].filter((p) => !p.entry).map((p) => p.id); this.tell('load');
    }
    // A way through points, its corners rounded, measured along.
    path(m, piece, k) {
      let P = m.p.map((p) => (p.length === 2 ? [p[0], null, p[1]] : p.slice())); const loop = !!m.loop, on = m.p.some((p) => p.length === 2) || m.on === 'ground'; for (const p of P) if (p[1] === null) p[1] = this.ground(p[0], p[2]);
      if (loop && V.len(V.sub(P[0], P[P.length - 1])) < 0.01) P.pop(); for (let i = 0; i < (m.sharp ? 0 : 4); i++) { const o = []; if (!loop) o.push(P[0]); for (let j = 0; j < P.length - (loop ? 0 : 1); j++) { const a = P[j], b = P[(j + 1) % P.length]; o.push(V.mix(a, b, 0.25), V.mix(a, b, 0.75)); } if (!loop) o.push(P[P.length - 1]); P = o; }
      if (loop) P.push(P[0]); const len = [0]; for (let i = 1; i < P.length; i++) len.push(len[i - 1] + V.len(V.sub(P[i], P[i - 1]))); const cat = piece.entry ? BV.catOf(piece.entry) : '';
      return { m, piece, k, P, len, long: len[len.length - 1], loop, on, s: m.start || 0, speed: m.speed ?? 9, flies: ['planes', 'jets', 'helicopters', 'space', 'flying'].includes(cat), swims: ['boats', 'ships'].includes(cat), back: false };
    }
    along(w, s) { if (w.loop) s = ((s % w.long) + w.long) % w.long; else s = clamp(s, 0, w.long); let a = 0, b = w.len.length - 1; while (b - a > 1) { const c = (a + b) >> 1; if (w.len[c] <= s) a = c; else b = c; } const t = (s - w.len[a]) / Math.max(1e-6, w.len[b] - w.len[a]), p = V.mix(w.P[a], w.P[b], t); if (w.on) p[1] = this.ground(p[0], p[2]); return p; }
    move(dt) {
      const I = this.inst; if (!this.movers.length) return;
      for (const w of this.movers) {
        w.s += w.speed * dt; if (!w.loop && w.s > w.long) w.s -= w.long; const e = w.piece.axles || [1.3, -1.3], o = w.k * 16, half = (e[0] - e[1]) / 2, mid = (e[0] + e[1]) / 2, a = this.along(w, w.s + half), b = this.along(w, w.s - half), d = V.sub(a, b), yaw = Math.atan2(d[0], d[2]), flat = Math.hypot(d[0], d[2]) || 1, pitch = -Math.atan2(d[1], flat), c = V.mix(a, b, 0.5), f = V.sub(this.along(w, w.s + half + 0.6), a), way = Math.atan2(f[0], f[2]); let steer = way - yaw; steer = Math.atan2(Math.sin(steer), Math.cos(steer)); let roll = 0;
        if (w.flies) { const q = this.along(w, w.s + 12), h = V.sub(q, a), t = Math.atan2(h[0], h[2]) - yaw, turn = Math.atan2(Math.sin(t), Math.cos(t)) / (12 + half); roll = clamp(-Math.atan((w.speed * w.speed * turn) / 9.81), -0.75, 0.75); } if (w.swims) { roll = 0.012 * Math.sin(this.clock * 0.9 + w.k); c[1] += 0.03 * Math.sin(this.clock * 1.1 + w.k * 2.1); }
        const q = quat(yaw, pitch, roll), s = I[o + 3]; I.set([c[0] - Math.sin(yaw) * mid * s, c[1], c[2] - Math.cos(yaw) * mid * s, s, ...q, (w.s % (w.long || 1)) / s, clamp(steer * 1.1, -0.6, 0.6)], o); I[o + 11] = 1; w.at = c; w.way = [Math.sin(yaw), Math.cos(yaw)];
      }
      const g = this.g, gl = g.gl, y0 = (this.fixed * 4) >> 10, y1 = (this.count * 4 - 1) >> 10; gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, this.tInst); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, y0, 1024, y1 - y0 + 1, gl.RGBA, gl.FLOAT, I, y0 * 4096);
    }

    // ---- loading: the nearest first, some at a time
    reach(p) { let d = 1e9; const I = this.inst, e = this.cam.at; for (const k of p.insts) { const o = k * 16, x = I[o] - e[0], y = I[o + 1] - e[1], z = I[o + 2] - e[2]; d = Math.min(d, x * x + y * y + z * z); } return Math.sqrt(d); }
    feed() {
      if (!this.on || !this.ready || this.busy >= 4) return; const now = performance.now(); let best = null, least = 1e9;
      for (const p of this.pieces.values()) { p.way = this.reach(p); const big = p.size || 6; if (p.state === 'none' && p.way / big < least) { least = p.way / big; best = [p, 'far']; } }
      if (!best) for (const p of this.pieces.values()) if (p.state === 'here' && p.near === 'none' && p.way < p.steps[1].err / (PIXELS * this.pixel || 1e-3) + p.size && p.way < least) { least = p.way; best = [p, 'near']; }
      // What nobody stands near any more loses its finest step.
      for (const p of this.pieces.values()) if (p.near === 'here') { const close = p.way < 3 * (p.steps[1].err / (PIXELS * this.pixel || 1e-3) + p.size); if (close) p.seen = now; else if (now - p.seen > 15000) { const s = p.steps[0], gl = this.g.gl; gl.deleteVertexArray(s.vao); gl.deleteBuffer(s.vb); gl.deleteBuffer(s.ib); p.steps[0] = null; p.near = 'none'; } }
      if (!best) return; const [p, what] = best; this.busy++; if (what === 'far') p.state = 'loading'; else p.near = 'loading';
      this.load(p, what).catch((e) => { if (what === 'far') { p.state = 'missing'; this.missing.push(p.id); this.done++; } else p.near = 'missing'; console.warn(p.id + ': ' + e.message); }).then(() => { this.busy--; if (this.on) { this.tell('load'); this.changed(); this.feed(); } }); this.feed();
    }
    async load(p, what) {
      const text = await BV.fetchPiece({ id: p.id + '.' + what, file: `data/light/${p.id}${what === 'near' ? '.near' : ''}.js` }), bytes = await BV.unpack(text); if (!this.on || !this.tiles) return; const { head, steps } = readLight(this.g, bytes);
      if (what === 'near') { p.steps[0] = steps[0]; p.near = 'here'; p.seen = performance.now(); return; }
      const layers = await Promise.all(head.tiles.map((t) => this.tiles.layer(t))); if (!this.on || !this.tiles) return; const g = this.g, gl = g.gl;
      const mats = new Float32Array(head.mats.length * 16); head.mats.forEach((m, i) => mats.set([m.rough, m.metal, m.coat, m.glass, ...m.emit, m.func, m.tile >= 0 ? layers[m.tile] : -1, m.scale, m.bump, m.two, m.leaf, m.paint ? 1 : 0, m.cut || 0, 0], i * 16)); const parts = new Float32Array(head.parts.length * 16); head.parts.forEach((q, i) => parts.set([...q.at, q.kind, ...q.axis, q.kind === 2 ? q.rate : q.r, q.steer, 0, 0, 0], i * 16));
      if ((this.matRows & 8191) + head.mats.length > 8192) this.matRows = (this.matRows | 8191) + 1; if (this.matRows + head.mats.length > 8192 * COLUMNS) throw new Error('no room for its materials'); p.mat0 = this.matRows; p.part0 = this.partRows; this.matRows += head.mats.length; this.partRows += head.parts.length; for (const [t, d, y, n] of [[this.tMats, mats, p.mat0, head.mats.length], [this.tParts, parts, p.part0, head.parts.length]]) { const x = t === this.tMats ? (y >> 13) * 4 : 0; gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, t); gl.texSubImage2D(gl.TEXTURE_2D, 0, x, t === this.tMats ? y & 8191 : y, 4, n, gl.RGBA, gl.FLOAT, d); }
      p.head = head; p.steps = [null, ...steps]; p.lo = head.lo; p.hi = head.hi; p.mid = V.mix(p.lo, p.hi, 0.5); p.size = V.len(V.sub(p.hi, p.lo)) / 2; p.plant = head.mats.some((m) => m.leaf); p.foot = [p.mid[0], p.mid[2], (p.hi[0] - p.lo[0]) / 2, (p.hi[2] - p.lo[2]) / 2]; p.low = p.lo[1]; const zs = head.parts.filter((q) => q.kind === 1).map((q) => q.at[2]); if (zs.length) p.axles = [Math.max(...zs), Math.min(...zs)]; if (p.axles && p.axles[0] - p.axles[1] < 0.3) p.axles = [p.axles[0] + 0.8, p.axles[1] - 0.8]; if (!p.axles) p.axles = [p.size * 0.4, -p.size * 0.4];
      p.state = 'here'; this.done++; this.lampsOld = true; this.shadeOld = true;
    }

    // ---- light: the sky of an hour
    start() { this.shade = this.g.texture({ w: ATLAS, h: ATLAS, format: 'DEPTH' }); this.fShade = this.g.target([], this.shade); this.pool = this.g.texture({ w: 1024, h: 1024, format: 'R11' }); this.fPool = this.g.target([this.pool]); this.near = this.g.texture({ w: 512, h: 512, format: 'R11' }); this.fNear = this.g.target([this.near]); this.casc = [null, null, null, null]; this.lampsOld = true; }
    setTime(t, wait = 0) { this.time = ((t % 24) + 24) % 24; this.tell('time'); clearTimeout(this.later); const go = () => { this.skyOld = true; this.changed(); }; if (wait) this.later = setTimeout(go, wait); else go(); }
    setRain(on) { this.rain = on; this.skyOld = true; this.tell('time'); this.changed(); }
    // `quick`: a small sky, while the hand is on the slider.
    daylight(quick) {
      const t0 = performance.now(), p = heaven(this.time, this.rain), was = this.place; this.place = new BV.Place(this.g, 'world', '^', { p, shore: 9, size: quick ? 256 : 1024 }); this.rough = !!quick; if (was) was.free(); const q = this.place; this.night = p.night; this.lit = p.lamps; this.skyOld = false; this.shadeOld = true;
      const s = sunAt(this.time), moon = V.unit([0.45, 0.62, 0.50]); this.moon = moon; if (p.night) { this.sun = moon; this.sunC = [0.10, 0.135, 0.20].map((x) => x * (this.rain ? 0.2 : 1) * p.night); } else { this.sun = q.sun; this.sunC = q.sunC; } const E = q.floorE0.map((e, c) => e + this.sunC[c] * Math.max(0.12, this.sun[1])), lum = E[0] * 0.3 + E[1] * 0.6 + E[2] * 0.1; this.E = lum; this.exp = clamp(3.05 * Math.pow(lum, -0.80), 0.1, 4.6) ; this.cost = performance.now() - t0; void s;
    }
    // Rain wets within some seconds; when it stops all dries slowly, the shine
    // first. For a picture, or held still, it is at once as it will be.
    weathers(dt) {
      const to = this.rain ? 1 : 0, was = this.wet + this.fall * 2; if (this.shot || !this.alive) { this.fall = to; this.wet = this.wetAs ?? to; } else { this.fall = to > this.fall ? Math.min(to, this.fall + dt / 1.6) : Math.max(to, this.fall - dt / 1.6); if (to > this.wet) this.wet = Math.min(to, this.wet + dt / 8); else if (this.fall < 0.3) this.wet = Math.max(to, this.wet - dt / 70); }
      return this.wet + this.fall * 2 !== was;
    }
    // The shaders of what is wet are made while the first drops fall.
    get soaks() { if (!(this.wet > 0)) return false; if (!this.wetReady) this.wetReady = this.shot || [[S.manyV, S.manyF, { WET: 1 }], [S.manyV, S.manyF, { PLANT: 1, WET: 1 }], [S.landscapeV, S.landscapeF, { WET: 1 }]].map((p) => this.g.ready(...p)).every(Boolean); return this.wetReady; }
    // Pools of light under the street lamps, once for all; those of driving
    // vehicles and near ones again and again.
    pools(all) {
      const g = this.g, gl = g.gl, I = this.inst, rows = [], add = (x, z, h, reach, c, kind, k = [0, 0]) => rows.push(x, z, h, reach, ...c, kind, ...k, 0, 0, 0, 0, 0, 0);
      if (all) for (const p of this.pieces.values()) { if (p.state !== 'here' || BV.catOf(p.entry) !== 'street') continue; const L = p.head.lamps.filter((l) => l.f === 1 || l.f === 2 || l.f === 8); if (!L.length) continue; for (const k of p.insts) { const o = k * 16, s = I[o + 3], q = [I[o + 4], I[o + 5], I[o + 6], I[o + 7]]; for (const l of L.slice(0, 4)) { const at = this.turned(q, V.mul(l.p, s)), x = I[o] + at[0], z = I[o + 2] + at[2], h = Math.max(0.8, I[o + 1] + at[1] - this.ground(x, z)), top = Math.max(...l.c, 1e-6), c = l.c.map((v) => (v / top) * 0.95 * h * h * Math.min(1, h / 3)); add(x, z, h, h * 4.2, c, 0); } } }
      else for (const w of this.movers) { if (!w.at || w.flies || w.piece.state !== 'here') continue; const L = w.piece.head.lamps.some((l) => l.f === 2 || l.f === 1), d = Math.hypot(w.at[0] - this.cam.at[0], w.at[2] - this.cam.at[2]); if (!L || d > 90) continue; const z = w.piece.hi[2]; add(w.at[0] + w.way[0] * z, w.at[2] + w.way[1] * z, 0.6, 24, [0.95, 0.90, 0.78], 1, w.way); add(w.at[0] - w.way[0] * -w.piece.lo[2], w.at[2] - w.way[1] * -w.piece.lo[2], 0.7, 3, [0.10, 0.004, 0.002], 0); }
      const n = rows.length / 16, R = all ? [0, 0, this.size[0], this.size[1]] : [this.cam.at[0], this.cam.at[2], 128, 128]; if (all) this.uPoolR = R; else this.uNearR = R; g.into(all ? this.fPool : this.fNear, all ? 1024 : 512, all ? 1024 : 512); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT); if (!n) return;
      const t = g.texture({ w: 4, h: n, data: new Float32Array(rows), format: 'RGBA32F', nearest: true }); g.bind('tLamps', t); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); gl.bindVertexArray(g.empty); g.use(g.program(S.splatV, S.splatF), { uR: R, uFrom: 0 }); gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, n); gl.disable(gl.BLEND); g.bind('tLamps', null); gl.deleteTexture(t);
    }
    turned(q, v) { const t = V.mul(V.cross(q, v), 2); return V.add(V.add(v, V.mul(t, q[3])), V.cross(q, t)); }

    // ---- the camera
    get dir() { const c = this.cam, p = Math.cos(c.pitch); return [Math.sin(c.yaw) * p, Math.sin(c.pitch), Math.cos(c.yaw) * p]; }
    look(at, to) { const d = V.sub(to, at); Object.assign(this.cam, { at: at.slice(), yaw: Math.atan2(d[0], d[2]), pitch: Math.atan2(d[1], Math.hypot(d[0], d[2])) }); this.changed(); }
    to(v, now) {
      const at = v.at.slice(); if (at[1] === null) at[1] = this.ground(at[0], at[2]) + EYE; const d = V.sub(v.to, at), goal = { at, yaw: Math.atan2(d[0], d[2]), pitch: Math.atan2(d[1], Math.hypot(d[0], d[2])), fov: (v.lens || 55) * RAD }; this.view = v.i ?? null; this.walk = false; const light = () => { let old = false; if (v.time !== undefined && Math.abs(v.time - this.time) > 0.01) { this.time = v.time; old = true; } if (!!v.rain !== this.rain) { this.rain = !!v.rain; old = true; } if (old) { this.skyOld = true; this.tell('time'); } };
      if (now) { Object.assign(this.cam, goal); this.goal = null; light(); } else { const from = { ...this.cam }, far = V.len(V.sub(at, from.at)); goal.yaw = from.yaw + Math.atan2(Math.sin(goal.yaw - from.yaw), Math.cos(goal.yaw - from.yaw)); this.goal = { from, to: goal, t: 0, long: clamp(0.9 + far / 260, 1.1, 3.2), rise: Math.min(60, far * 0.12), light, then: () => { this.view = v.i ?? null; this.tell('state'); } }; } this.going = false; this.tell('state'); this.changed();
    }
    // Glides there from where one is.
    fly(to, then, long) { const from = { ...this.cam }, goal = { ...from, ...to }; goal.yaw = from.yaw + Math.atan2(Math.sin(goal.yaw - from.yaw), Math.cos(goal.yaw - from.yaw)); this.goal = { from, to: goal, t: 0, long: long || clamp(0.5 + V.len(V.sub(goal.at, from.at)) / 90, 0.6, 2.6), rise: 0, light: null, then }; this.view = null; this.changed(); }
    // Down onto one's feet, or up again.
    setWalk(on, now) {
      const c = this.cam, [x, , z] = c.at, f = this.floor(x, z), end = () => { this.walk = on; this.tell('state'); }; this.going = on; this.view = null; if (now) { this.goal = null; if (on) c.at[1] = f + EYE; end(); this.changed(); return; }
      if (on) this.fly({ at: [x, f + EYE, z], pitch: clamp(c.pitch, -0.1, 0.12), fov: 62 * RAD }, end); else { this.walk = false; this.fly({ at: [x, Math.max(c.at[1], f + 7), z], pitch: Math.min(c.pitch, -0.12), fov: 55 * RAD }, end); } this.tell('state');
    }
    // From a point of the picture (-1 to 1) into the scene: which way it lies.
    ray(sx, sy) { const c = this.cam, d = this.dir, r = V.unit(V.cross(d, [0, 1, 0])), u = V.cross(r, d), t = Math.tan(c.fov / 2), a = this.app.canvas.width / this.app.canvas.height; return V.unit(V.add(d, V.add(V.mul(r, sx * t * a), V.mul(u, sy * t)))); }
    // Where that way meets the ground or the water.
    land(d, most = 3000) { const e = this.cam.at, h = (s) => e[1] + d[1] * s - Math.max(this.ground(e[0] + d[0] * s, e[2] + d[2] * s), this.water ?? -1e9); let a = 0, s = 0.3; while (s < most) { if (h(s) < 0) { for (let i = 0; i < 18; i++) { const m = (a + s) / 2; if (h(m) < 0) s = m; else a = m; } return s; } a = s; s = s * 1.03 + 0.25; } return Infinity; }
    // Which piece lies there: the box round each, turned as it stands.
    piece(d) {
      let best = null, least = this.land(d) + 0.5; const I = this.inst, e = this.cam.at; for (const p of this.pieces.values()) { if (p.state !== 'here' || p.hi[1] - p.lo[1] < 0.35) continue; for (const k of p.insts) { const o = k * 16, s = I[o + 3], q = [-I[o + 4], -I[o + 5], -I[o + 6], I[o + 7]], w = [e[0] - I[o], e[1] - I[o + 1], e[2] - I[o + 2]], b = V.dot(w, d), r = (p.size + V.len(p.mid)) * s; if (V.dot(w, w) - b * b > r * r) continue; const a = this.turned(q, w), c = this.turned(q, d); let n = 0.01, f = least; for (let i = 0; i < 3 && n < f; i++) { const x0 = (p.lo[i] * s - a[i]) / c[i], x1 = (p.hi[i] * s - a[i]) / c[i]; n = Math.max(n, Math.min(x0, x1)); f = Math.min(f, Math.max(x0, x1)); } if (n < f && n > 0.011) { least = n; best = { p, k, s: n }; } } } return best;
    }
    floor(x, z) { const h = this.ground(x, z); return this.water === null ? h : Math.max(h, this.water - 0.9); }
    // Whether something moved the eye.
    steer(dt) {
      const c = this.cam, q = this.goal;
      if (q) { q.t = Math.min(1, q.t + dt / q.long); const e = soft(q.t), rise = Math.sin(Math.PI * e) * q.rise; Object.assign(c, { at: V.mix(q.from.at, q.to.at, e), yaw: mix(q.from.yaw, q.to.yaw, e), pitch: mix(q.from.pitch, q.to.pitch, e), fov: mix(q.from.fov, q.to.fov, e) }); c.at[1] += rise; if (q.t > 0.5 && q.light) { q.light(); q.light = null; } if (q.t >= 1) { this.goal = null; if (q.then) q.then(); } return true; }
      let pushed = false; if (Math.abs(this.push || 0) > 0.002) { const s = this.push * (1 - Math.exp(-dt * 11)); this.push -= s; if (this.walk) c.fov = clamp(c.fov * Math.exp(-s * 0.22), 16 * RAD, 80 * RAD); else this.dolly(s); pushed = true; }
      const K = this.keys, on = (...k) => k.some((x) => K.has(x)), f = (on('w', 'arrowup') ? 1 : 0) - (on('s', 'arrowdown') ? 1 : 0), r = (on('d', 'arrowright') ? 1 : 0) - (on('a', 'arrowleft') ? 1 : 0), u = (on('e', ' ') ? 1 : 0) - (on('q') ? 1 : 0); const was = this.go || [0, 0, 0], fast = on('shift') ? 3.2 : 1, v = this.walk ? 1.9 * (on('shift') ? 2.6 : 1) : clamp(5 + 0.5 * (c.at[1] - this.floor(c.at[0], c.at[2])), 5, 70) * fast; let d = this.walk ? [Math.sin(c.yaw), 0, Math.cos(c.yaw)] : this.dir; const side = [-Math.cos(c.yaw), 0, Math.sin(c.yaw)]; let want = V.add(V.mul(d, f * v), V.mul(side, r * v)); if (!this.walk) want[1] += u * v * 0.7;
      const k = 1 - Math.exp(-dt * 9), go = (this.go = V.mix(was, want, k)); if (V.len(go) < 0.01 && !f && !r && !u) { this.go = [0, 0, 0]; return this.swung(dt) || pushed; } if (this.view !== null) { this.view = null; this.tell('state'); } c.at = V.add(c.at, V.mul(go, dt)); this.hold(); this.swung(dt); return true;
    }
    swung() { const s = this.turning; this.turning = false; return !!s; }
    hold() { const c = this.cam, W = this.size[0] / 2 + 150, D = this.size[1] / 2 + 150; c.at[0] = clamp(c.at[0], -W, W); c.at[2] = clamp(c.at[2], -D, D); const f = this.floor(c.at[0], c.at[2]); if (this.walk) c.at[1] = f + EYE; else c.at[1] = clamp(c.at[1], Math.max(f, this.water ?? -1e9) + 0.4, 900); }
    turn(dx, dy) { const c = this.cam; this.goal = null; if (this.view !== null) { this.view = null; this.tell('state'); } c.yaw += dx; c.pitch = clamp(c.pitch + dy, -1.5, 1.5); this.turning = true; this.changed(); }
    slide(dx, dy) { const c = this.cam, k = clamp((c.at[1] - this.floor(c.at[0], c.at[2])) * 0.0026, 0.006, 0.4); this.goal = null; if (this.view !== null) { this.view = null; this.tell('state'); } c.at = V.add(c.at, V.add([Math.cos(c.yaw) * dx * k, 0, -Math.sin(c.yaw) * dx * k], [0, dy * k, 0])); this.hold(); this.changed(); }
    // Somebody is there. After some minutes without a hand on it the world
    // stands still, so that a page left open costs nothing.
    touched() { this.hand = performance.now(); if (this.sleeping) { this.sleeping = false; this.tell('sleep'); this.changed(); } }
    // The picture of just now once more, to be copied from the canvas.
    again() { const c = this.app.canvas; if (this.hdr) this.show(this.lively ? this.hdr : this.acc, c.width, c.height, this.lively); }
    // Ahead along what one looks at; the wheel of the mouse.
    dolly(k) { const c = this.cam, h = Math.max(2, c.at[1] - this.floor(c.at[0], c.at[2])); this.goal = null; if (this.view !== null) { this.view = null; this.tell('state'); } c.at = V.add(c.at, V.mul(this.dir, k * clamp(h * 0.5 + 3, 3, 70))); this.hold(); }

    // ---- when to draw
    changed() { this.n = 0; this.wake(); }
    wake() { if (this.on && !this.raf && !this.held) this.raf = requestAnimationFrame((t) => { try { this.frame(t); } catch (e) { console.error(e); this.error = e.message; if (this.shot) document.title = 'error: ' + e.message; this.tell('error', e.message); } }); }
    // Moves by itself: vehicles, water, leaves, rain; not while nobody looks.
    get lively() { return this.alive && !this.shot && !document.hidden && !this.sleeping; }
    frame(now) {
      this.raf = 0; if (!this.on || !this.ready) return; const dt0 = this.last ? now - this.last : 16.7; if (this.last && dt0 < 15.2 && !this.shot) { this.wake(); return; } const dt = Math.min(0.05, dt0 / 1000); this.last = now;
      if (this.hand && now - this.hand > 180000 && !this.sleeping && this.alive) { this.sleeping = true; this.tell('sleep'); } const lively = this.lively, moved = this.steer(dt) || this.weathers(dt); if (lively) { this.clock += dt; this.move(dt); } else if (!this.moved0) { this.move(0); } this.moved0 = true; if (moved || lively) this.n = 0; if (this.skyOld || !this.place) this.daylight(this.sliding && !!this.place); else if (this.rough && !this.sliding) { this.n = 0; this.daylight(); }
      if ((this.feeds = (this.feeds || 0) + 1) % 12 === 1) this.feed();
      if (this.n < MOST) { if (!this.n) this.rested = false; this.draw(lively || moved); this.n++; }
      this.tick(dt0); if (lively || moved || this.n < MOST || this.casOld) this.wake(); else { this.last = 0; if (this.n >= MOST && !this.rested) { this.rested = true; this.tell('rest'); } }
    }
    tick(dt) { this.times = this.times || []; this.times.push(dt); if (this.times.length >= 30) { this.fps = 1000 / (this.times.reduce((a, b) => a + b) / this.times.length); this.times.length = 0; this.tell('fps'); } }

    // ---- targets
    targets(w, h) {
      if (this.w === w && this.h === h) return; const g = this.g, gl = g.gl; for (const t of this.tex || []) gl.deleteTexture(t); for (const f of this.fbo || []) gl.deleteFramebuffer(f); for (const r of this.rbs || []) gl.deleteRenderbuffer(r); this.tex = []; this.fbo = []; this.rbs = []; this.w = w; this.h = h; g.forget(); if (!w) return;
      const T = (o) => { const t = g.texture(o); this.tex.push(t); return t; }, F = (...a) => { const f = g.target(...a); this.fbo.push(f); return f; }, c = g.renderbuffer(w, h, gl.RGBA16F, g.samples), d = g.renderbuffer(w, h, this.zero ? gl.DEPTH_COMPONENT32F : gl.DEPTH_COMPONENT24, g.samples); this.rbs.push(c, d);
      this.ms = gl.createFramebuffer(); this.fbo.push(this.ms); gl.bindFramebuffer(gl.FRAMEBUFFER, this.ms); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, c); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, d);
      this.hdr = T({ w, h, format: 'RGBA16F' }); this.fHdr = F([this.hdr]); this.acc = T({ w, h, format: 'RGBA16F' }); this.fAcc = F([this.acc]); this.blooms = []; for (let i = 0, x = w >> 1, y = h >> 1; i < 6 && x > 7 && y > 7; i++, x >>= 1, y >>= 1) { const t = T({ w: x, h: y, format: 'R11' }); this.blooms.push({ t, f: F([t]), w: x, h: y }); }
    }

    // ---- what is seen, and in which step
    pick(vp, shades) {
      const I = this.inst, e = this.cam.at, P = [0, 1, 2, 3].map((k) => { const i = k >> 1, s = k & 1 ? -1 : 1, a = [vp[3] + s * vp[i], vp[7] + s * vp[4 + i], vp[11] + s * vp[8 + i], vp[15] + s * vp[12 + i]], l = Math.hypot(a[0], a[1], a[2]); return a.map((x) => x / l); }), px = this.pixel, draws = [], vis = this.vis; let n = 0; this.tris = 0; this.shown = 0;
      const lists = [[], [], [], []], shade = shades.map(() => []), sl = shades.map(() => [[], [], []]);
      for (const p of this.pieces.values()) {
        if (p.state !== 'here') continue; for (const l of lists) l.length = 0; for (const a of sl) for (const l of a) l.length = 0; const errs = p.steps.map((s, i) => (i ? s.err : 0)), mid = p.mid, plain = Math.abs(mid[0]) + Math.abs(mid[2]) < 0.02 * p.size;
        for (const k of p.insts) {
          const o = k * 16, s = I[o + 3], r = p.size * s; let cx = I[o], cy = I[o + 1] + mid[1] * s, cz = I[o + 2]; if (!plain) { const c = this.turned([I[o + 4], I[o + 5], I[o + 6], I[o + 7]], mid); cx = I[o] + c[0] * s; cy = I[o + 1] + c[1] * s; cz = I[o + 2] + c[2] * s; }
          for (let i = 0; i < shades.length; i++) { const S_ = shades[i], q = S_.m, x = q[0] * cx + q[4] * cy + q[8] * cz + q[12], y = q[1] * cx + q[5] * cy + q[9] * cz + q[13], m = r * S_.k; if (x > -m && x < 1 + m && y > -m && y < 1 + m && r > S_.texel * 1.5) sl[i][S_.texel < 0.03 * s ? 0 : S_.texel < 0.16 * s ? 1 : 2].push(k); }
          const dx = cx - e[0], dy = cy - e[1], dz = cz - e[2], d = Math.max(0.05, Math.sqrt(dx * dx + dy * dy + dz * dz) - r * 0.85); if (r / (d + r) < px * 1.1) continue; let seen = true; for (const a of P) if (a[0] * cx + a[1] * cy + a[2] * cz + a[3] < -r) { seen = false; break; } if (!seen) continue;
          const most = (d * px * PIXELS) / s; let l = 3; while (l > 1 && errs[l] > most) l--; if (l === 1 && errs[1] > most && p.steps[0]) l = 0; lists[l].push(k);
        }
        lists.forEach((l, i) => { if (!l.length) return; draws.push({ p, step: p.steps[i], i, from: n, n: l.length }); for (const k of l) vis[n++] = k; this.tris += (p.steps[i].count / 3) * l.length; this.shown += l.length; });
        sl.forEach((a, i) => a.forEach((l, j) => { if (!l.length) return; shade[i].push({ p, step: p.steps[j + 1], from: n, n: l.length }); for (const k of l) vis[n++] = k; }));
        if (n > vis.length - 20000) { const more = new Uint32Array(vis.length * 2); more.set(vis); this.vis = more; this.g.gl.deleteTexture(this.tVis); this.g.forget(); this.tVis = this.g.texture({ w: 1024, h: more.length / 1024, format: 'R32UI' }); return this.pick(vp, shades); }
      }
      const g = this.g, gl = g.gl, rows = Math.ceil(n / 1024); if (rows) { gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, this.tVis); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1024, rows, gl.RED_INTEGER, gl.UNSIGNED_INT, vis, 0); } return { draws, shade };
    }

    // One map of the sun's shadows after the other: small and sharp near by, wide
    // and seldom drawn far off.
    cascades() {
      const s = this.sun, z = s, x = V.unit(V.cross(Math.abs(s[1]) > 0.99 ? [0, 0, 1] : [0, 1, 0], z)), y = V.cross(z, x), d = this.dir, flat = V.unit([d[0], 0, d[2]]), e = this.cam.at, high = Math.max(0, e[1] - this.floor(e[0], e[2])), list = [];
      RADII.forEach((R0, i) => {
        const R = R0 * (1 + high / (i < 2 ? 30 : 90)), texel = (2 * R) / HALF, was = this.casc[i], c = V.add(e, V.mul(flat, R * 0.72)); c[1] = this.floor(e[0], e[2]) + (i < 2 ? 1 : 4); const u = V.dot(x, c), v = V.dot(y, c), w = V.dot(z, c), keep = was && !this.shadeOld && Math.abs(was.R - R) < 0.12 * R && Math.hypot(was.u - u, was.v - v) < R * 0.12;
        const turn = i < 2 ? this.stirs : (this.feeds + i * 5) % 40 === 0 && this.stirs; if (keep && !turn) return; const q = keep ? was : { R, u: Math.round(u / texel) * texel, v: Math.round(v / texel) * texel, w }, deep = q.R + 420, k = 0.5 / q.R, kz = 0.5 / deep;
        // From the world to 0..1 in all three ways; the sun side first.
        q.m = new Float32Array([x[0] * k, y[0] * k, -z[0] * kz, 0, x[1] * k, y[1] * k, -z[1] * kz, 0, x[2] * k, y[2] * k, -z[2] * kz, 0, 0.5 - q.u * k, 0.5 - q.v * k, 0.5 + q.w * kz, 1]); q.k = k; q.texel = (2 * q.R) / HALF; q.deep = deep; q.i = i; q.on = true; this.casc[i] = q; list.push(q);
      }); this.shadeOld = false; return list;
    }
    shades(list, lots) {
      if (!list.length) return; const g = this.g, gl = g.gl; gl.bindFramebuffer(gl.FRAMEBUFFER, this.fShade); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.depthFunc(gl.LEQUAL); gl.clearDepth(1); gl.enable(gl.SCISSOR_TEST); gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(1.4, 2);
      list.forEach((q, j) => {
        const X = (q.i & 1) * HALF, Y = (q.i >> 1) * HALF; gl.viewport(X, Y, HALF, HALF); gl.scissor(X, Y, HALF, HALF); gl.clear(gl.DEPTH_BUFFER_BIT);
        const uVP = M.mul(new Float32Array([2, 0, 0, 0, 0, 2, 0, 0, 0, 0, this.zero ? 1 : 2, 0, -1, -1, this.zero ? 0 : -1, 1]), q.m); if (q.i > 1) { g.bind('tHill', this.tHill); g.use(g.program(S.landscapeV, S.nothingF), { uVP, uHill: this.uHill, uHillN: this.uHillN }); gl.bindVertexArray(g.empty); gl.drawArrays(gl.TRIANGLES, 0, 6 * (this.nx + 1) * (this.nz + 1)); }
        for (const plant of [0, 1]) { const pr = g.program(S.manyDepthV, S.nothingF, plant ? { PLANT: 1 } : {}); let first = true; for (const d of lots[j]) { if (!!d.p.plant !== !!plant) continue; if (first) { g.use(pr, { uVP, uClock: this.clock, uWind: this.wind() }); first = false; } this.one(pr, d); } }
      }); gl.disable(gl.SCISSOR_TEST); gl.disable(gl.POLYGON_OFFSET_FILL);
    }
    wind() { return [0.8, 0, 0.6, this.alive ? (this.rain ? 1.5 : 0.8) : 0.5]; }
    // The draw call for one piece in one step.
    one(pr, d, from = 0, count = d.step.count) { const gl = this.g.gl, p = d.p, h = p.head; this.g.put(pr, { uBase: d.from, uPart0: p.part0, uMat0: p.mat0, uBox: h.box, uUvBox: [h.uv[0], h.uv[1], h.uv[2], 0] }); gl.bindVertexArray(d.step.vao); gl.drawElementsInstanced(gl.TRIANGLES, count, d.step.type, from * (d.step.wide ? 4 : 2), d.n); this.calls++; }

    draw(stirs) {
      const g = this.g, gl = g.gl, W = this.app.canvas.width, H = this.app.canvas.height; this.targets(W, H); this.tiles.fresh(); this.stirs = stirs; this.calls = 0; if (this.lampsOld && this.lit) { this.pools(true); this.lampsOld = false; }
      const c = this.cam, aspect = W / H, t = Math.tan(c.fov / 2), jx = this.n ? BV.halton(this.n, 2) - 0.5 : 0, jy = this.n ? BV.halton(this.n, 3) - 0.5 : 0, near = this.zero ? 0.08 : clamp((c.at[1] - this.floor(c.at[0], c.at[2])) * 0.12, 0.12, 3); this.pixel = (2 * t) / H;
      const f = 1 / t, proj = this.zero ? new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, (2 * jx) / W, (2 * jy) / H, 0, -1, 0, 0, near, 0]) : M.persp(c.fov, aspect, near, 9000, (-2 * jx) / W, (-2 * jy) / H), dir = this.dir, view = M.look(c.at, V.add(c.at, dir), [0, 1, 0]), vp = M.mul(proj, view); if (this.zero) this.clip.clipControlEXT(this.clip.LOWER_LEFT_EXT, this.clip.ZERO_TO_ONE_EXT);
      if (this.lit) this.pools(false); const list = this.cascades(), { draws, shade } = this.pick(vp, list); g.forget(); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE); g.bind('tVis', this.tVis); g.bind('tInst', this.tInst); g.bind('tParts', this.tParts); this.shades(list, shade);
      // Everything the shaders share.
      const pl = this.place, C = this.casc, casc = new Float32Array(64), ck = new Float32Array(16); C.forEach((q, i) => { casc.set(q.m, i * 16); ck.set([q.texel, (1.7 / HALF) * (i ? 1 : 1.6), 2 / HALF, (q.texel * 0.8) / (2 * q.deep)], i * 4); });
      const all = { uVP: vp, uEye: c.at, uSun: this.sun, uSunC: this.sunC, uSH: pl.sh, uLods: pl.lods, uSeed: this.n % 64, uWet: this.wet, uRain: [this.wet, this.fall, this.clock, 1], uTime: this.clock, uClock: this.clock, uLamp: this.lit ? 1 : 0, uCasc: casc, uCascK: ck, uPoolR: this.uPoolR || [0, 0, 1, 1], uNearR: this.uNearR || [0, 0, 1, 1], uHaze: [this.rain ? 0.0011 : this.night ? 0.00030 : 0.00022, 1 / 260, 0, 0], uWind: this.wind(), uHill: this.uHill, uHillN: this.uHillN, uPaintR: this.uPaintR, uWater: this.water ?? -1e4, uGround: 0 };
      const lay = () => { g.bind('tEnv', pl.cube, true); g.bind('tShade', this.shade, false, g.shadow); g.bind('tPool', this.pool); g.bind('tNearPool', this.near); g.bind('tVis', this.tVis); g.bind('tInst', this.tInst); g.bind('tParts', this.tParts); g.bind('tMats', this.tMats); g.bind('tHill', this.tHill); g.bind('tPaint', this.tPaint); if (damp.WET) { g.bind('tWetA', this.app.shared.detail); g.bind('tWetB', this.app.shared.slope); } }, damp = this.soaks ? { WET: 1 } : {}; lay();
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.ms); gl.viewport(0, 0, W, H); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.clearDepth(this.zero ? 0 : 1); gl.depthFunc(this.zero ? gl.GEQUAL : gl.LEQUAL); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      // Pieces first: what they hide of the ground costs nothing.
      g.bind('tTileC', this.tiles.tex[0], 2); g.bind('tTileR', this.tiles.tex[1], 2); g.bind('tTileN', this.tiles.tex[2], 2); draws.sort((a, b) => a.p.way - b.p.way);
      for (const plant of [0, 1]) { const pr = g.program(S.manyV, S.manyF, { ...(plant ? { PLANT: 1 } : {}), ...damp }); let first = true; for (const d of draws) { if (!!d.p.plant !== !!plant) continue; if (first) { g.use(pr, { ...all, uClear: 0 }); first = false; } this.one(pr, d, 0, d.i === 0 ? d.step.solid : d.step.count); } }
      // The ground gives way a little to what lies on it.
      const road = this.app.shared.road; g.bind('tStones', road.stones); g.bind('tMacro', road.macro); g.bind('tTurf', this.app.shared.turf); lay(); g.bind('tPaint', this.tPaint); gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(this.zero ? -1.5 : 1.5, this.zero ? -40 : 4); g.use(g.program(S.landscapeV, S.landscapeF, damp), all); gl.bindVertexArray(g.empty); gl.drawArrays(gl.TRIANGLES, 0, 6 * (this.nx + 1) * (this.nz + 1)); gl.disable(gl.POLYGON_OFFSET_FILL);
      // Less sky right beside what stands there.
      gl.enable(gl.BLEND); gl.blendFuncSeparate(gl.ZERO, gl.ONE_MINUS_SRC_ALPHA, gl.ZERO, gl.ONE); gl.depthMask(false); { const pr = g.use(g.program(S.footV, S.footF), { uVP: vp, uK: 0.42 }); gl.bindVertexArray(g.empty); for (const d of draws) { if (d.p.low > 0.5 || d.p.flat || d.i > 2) continue; g.put(pr, { uBase: d.from, uFoot: d.p.foot }); gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, d.n); } } gl.disable(gl.BLEND);
      // The sky where nothing stands before it.
      const right = V.unit(V.cross(dir, [0, 1, 0])), up = V.cross(right, dir); g.bind('tCube', pl.back, true); g.use(g.program(S.heavenV, S.heavenF, { ENV: 2, LAND: 1 }), { ...pl.values(), ...all, uRight: V.mul(right, t * aspect), uUp: V.mul(up, t), uDir: dir, uZ: this.zero ? 0 : 1, uSunC: this.night ? [0, 0, 0] : this.sunC, uShore: 400, uBig: 1, uOff: this.n, uOutW: [1, 1, 1], uStars: this.night && !this.rain ? this.night : 0, uMoon: this.moon }); g.fill();
      if (this.water !== null) { gl.enable(gl.BLEND); gl.blendFuncSeparate(gl.ONE, gl.ONE_MINUS_SRC_ALPHA, gl.ZERO, gl.ONE); g.bind('tWaves', this.app.shared.waves); lay(); g.use(g.program(S.seaV, S.seaF), { ...all, uSeaR: [c.at[0], c.at[2], 6000, this.water], uRough: [this.rain ? 1.5 : 1, 0, 0, 0] }); gl.bindVertexArray(g.empty); gl.drawArrays(gl.TRIANGLES, 0, 6); }
      // Panes of what is near, over all the rest.
      gl.enable(gl.BLEND); gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ZERO, gl.ONE); { const pr = g.program(S.manyV, S.manyF, damp); let first = true; for (let i = draws.length - 1; i >= 0; i--) { const d = draws[i]; if (d.i !== 0 || d.step.solid === d.step.count) continue; if (first) { g.bind('tTileC', this.tiles.tex[0], 2); g.bind('tTileR', this.tiles.tex[1], 2); g.bind('tTileN', this.tiles.tex[2], 2); lay(); g.use(pr, { ...all, uClear: 1 }); first = false; } this.one(pr, d, d.step.solid, d.step.count - d.step.solid); } }
      if (this.fall > 0) { g.use(g.program(S.rainV, S.rainF), { ...all, uPix: this.pixel, uSH0: [pl.sh[0], pl.sh[1], pl.sh[2]] }); gl.bindVertexArray(g.empty); gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, 9000); }
      gl.disable(gl.BLEND); gl.depthMask(true); gl.depthFunc(gl.LEQUAL); gl.clearDepth(1); if (this.zero) this.clip.clipControlEXT(this.clip.LOWER_LEFT_EXT, this.clip.NEGATIVE_ONE_TO_ONE_EXT);
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.ms); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, this.fHdr); gl.blitFramebuffer(0, 0, W, H, 0, 0, W, H, gl.COLOR_BUFFER_BIT, gl.NEAREST); gl.disable(gl.DEPTH_TEST);
      // Standing still, picture after picture is laid over the last ones.
      let from = this.hdr; if (!stirs) { g.into(this.fAcc, W, H); if (this.n) { gl.enable(gl.BLEND); gl.blendColor(0, 0, 0, 1 / (this.n + 1)); gl.blendFunc(gl.CONSTANT_ALPHA, gl.ONE_MINUS_CONSTANT_ALPHA); } g.bind('tA', this.hdr); g.use(g.program(S.fill, S.copyF), { uUv: [1, 1] }); g.fill(); gl.disable(gl.BLEND); from = this.acc; } this.show(from, W, H, stirs);
    }
    show(from, W, H, stirs) {
      const g = this.g, gl = g.gl, one = [1, 1]; let src = from, sw = W, sh = H; g.bind('tC', g.black); this.blooms.forEach((b, i) => { g.into(b.f, b.w, b.h); g.bind('tA', src); g.bind('tC', g.black); g.use(g.program(S.fill, S.downF), { uPx: [1 / sw, 1 / sh], uUv: one, uFirst: i ? 0 : 1, uAlso: 0 }); g.fill(); src = b.t; sw = b.w; sh = b.h; });
      gl.enable(gl.BLEND); gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA); for (let i = this.blooms.length - 1; i > 0; i--) { const a = this.blooms[i], b = this.blooms[i - 1]; g.into(b.f, b.w, b.h); g.bind('tA', a.t); g.use(g.program(S.fill, S.upF), { uPx: [1 / a.w, 1 / a.h], uUv: one, uK: 0.62 }); g.fill(); } gl.disable(gl.BLEND);
      g.into(null, W, H); g.bind('tA', from); g.bind('tB', this.blooms[0].t); g.bind('tC', g.black); g.use(g.program(S.fill, S.postF), { uUv: one, uUvB: one, uPx: [1 / W, 1 / H], uExp: this.exp, uAlso: 0, uLamp: this.night ? [0.85, 0.34] : [0.7, 0.16], uFlat: 0, uSharp: stirs ? 0.05 : 0.10, uSat: 1.24, uTone: -1.10, uAspect: [Math.min(1.6, W / H), 1] }); g.fill();
    }
  }
  BV.World = World;
  BV.WORLD_KINDS = KINDS;

  // A picture by script: sec=world&view=2 (or a name, or at=..&to=..)&time=21&rain=1&lens=40
  BV.goWorld = async (q) => {
    const app = BV.app, w = (app.world = app.world || new World(app)); document.title = 'busy'; w.shot = true; w.alive = false; await w.open(); const nums = (k) => q.get(k).split(',').map(Number), n = q.get('view');
    const v = n === null ? null : w.views.find((x, i) => String(i) === n || x.n === n); if (n !== null && !v) { document.title = 'error: no view called ' + n; return; } if (v) w.to(v, true); if (q.has('at')) w.to({ at: nums('at'), to: nums('to'), time: q.has('time') ? undefined : w.time, rain: w.rain }, true); if (q.has('time')) w.time = Number(q.get('time')); if (q.has('rain')) w.rain = Number(q.get('rain')) > 0; w.wetAs = q.has('wet') ? clamp(Number(q.get('wet')) || 0, 0, 1) : null; if (q.has('lens')) w.cam.fov = Number(q.get('lens')) * RAD; w.clock = Number(q.get('clock')) || 3; for (const m of w.movers) m.s = (m.m.start || 0) + m.speed * w.clock; w.moved0 = false; w.skyOld = true; w.changed();
    // Until all pieces are there and the picture has come to rest.
    await new Promise((ok) => { let calm = 0; const look = () => { const loads = w.busy || [...w.pieces.values()].some((p) => p.state === 'none' || p.state === 'loading' || p.near === 'loading'); w.feed(); calm = loads ? 0 : calm + 1; if (calm > 4 && w.n >= MOST) ok(); else { if (loads) w.n = 0; w.wake(); setTimeout(look, 40); } }; look(); }); document.title = 'ready';
  };
})();
