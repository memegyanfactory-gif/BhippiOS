// The surroundings, a vehicle on the graphics card, its light, its wear, and
// the picture of it.
'use strict';
(() => {
  const BV = window.BV, { M, V, S, SURFACE } = BV;
  const RAD = Math.PI / 180, SUN_NONE = [0, 1, 0], SAME = M.id();
  const aim = (turn, up) => [Math.sin(turn * RAD) * Math.cos(up * RAD), Math.sin(up * RAD), Math.cos(turn * RAD) * Math.cos(up * RAD)];

  // Rooms are in metres. `gloss`: how sharp the floor mirrors, how much, how
  // fast its light falls off to the sides, and what is left of it there.
  BV.PLACES = {
    studio: { inn: 7, lamp: [0.8, 0.30], beam: [3.2, 0, 0.8], pool: 140, spill: 2.2, n: 0, name: 'Dark studio', room: [[-7.6, 0, -10], [7.6, 5.4, 10]], floor: [0.066, 0.068, 0.073], exp: 1.30, flat: 15, gloss: [0.4, 1.1, 0.026, 0.11], back: [[0.0165, 0.0172, 0.0190], [0.0030, 0.0032, 0.0038], [0.0165, 0.0172, 0.0190]], glow: 2.1, tone: 0, sat: 1.26, swatch: ['#2b2f35', '#0d0e10', '#ffffff'] },
    light: { inn: 7, lamp: [0.6, 0.10], beam: [0.5, 0, 0.35], pool: 18, spill: 1.2, n: 1, name: 'Light studio', room: [[-7, 0, -9.5], [7, 5, 9.5]], floor: [0.60, 0.60, 0.606], exp: 0.86, flat: 13, gloss: [2.0, 0.42, 0.007, 0.70], back: [[0.86, 0.866, 0.878], [0.60, 0.61, 0.632], [0.86, 0.865, 0.875]], glow: 0.10, tone: 1, sat: 1.22, swatch: ['#f2f3f5', '#c9ccd1', '#ffffff'] },
    sunset: { inn: 7, lamp: [0.8, 0.22], beam: [1.6, 0, 0.7], pool: 40, spill: 2.0, n: 2, name: 'Low sun', floor: [0.140, 0.137, 0.132], exp: 2.05, flat: 95, gloss: [0, 0, 0, 1], sun: { size: 0.9 }, open: { turn: 208, up: 11, haze: 2.4, light: 15, white: [0.90, 1, 1.14], cloud: [0.42, 1500, 900, 0.028], veil: [0.8, 0.46, 0.74], hills: [0.84, 0.5, 700] }, sat: 1.25, swatch: ['#f0a35a', '#5a5f8c', '#ffcf8a'] },
    sunny: { lamp: [0.7, 0.14], beam: [0.7, 0, 0.4], pool: 26, spill: 1.6, n: 2, name: 'Sunny day', floor: [0.165, 0.160, 0.152], exp: 0.74, flat: 95, gloss: [0, 0, 0, 1], sun: { size: 0.7 }, open: { turn: 42, up: 47, haze: 1.2, light: 14, white: [1, 1, 1], cloud: [0.55, 1400, 1300, 0.022], veil: [0.35, 0.5, 0.8], hills: [0.80, 0.35, 3000] }, sat: 1.2, swatch: ['#7fb4ea', '#8f948f', '#ffffff'] },
    cloudy: { inn: 8, lamp: [0.7, 0.16], beam: [0.9, 0, 0.5], pool: 30, spill: 1.7, n: 3, name: 'After the rain', floor: [0.125, 0.125, 0.124], exp: 1.72, flat: 90, wet: 0.8, gloss: [0.3, 1, 0, 1], sun: { size: 11 }, open: { turn: 38, up: 46, haze: 2, light: 14, white: [1, 1, 1], sunny: 0.045, grey: 1, cloud: [0, 1, 1, 0], veil: [0, 0, 1], hills: [0.86, 0.5, 900] }, sat: 1.25, swatch: ['#dfe6ee', '#8c979f', '#ffffff'] },
    night: { inn: 3, lamp: [0.7, 0.42], beam: [1.1, 0.08, 0.8], pool: 60, spill: 2.2, n: 4, name: 'Night street', room: [[-11, 0, -20], [11, 7, 20]], floor: [0.085, 0.088, 0.095], exp: 2.1, flat: 60, wet: 0.9, gloss: [0.3, 1, 0.0, 1], sun: { dir: aim(52, 50), color: [1.05, 0.72, 0.42], size: 2.2 }, sat: 1.2, swatch: ['#1b2340', '#07090f', '#ffb46a'] },
  };

  // What is rooted, a building or a tree, stands on land of its own: grass, paving
  // or asphalt at its true size and a wood far off all round. At night there is an
  // evening sky in place of the street (`dark`: its lamps light the place).
  const LAND = {
    night: { n: 2, dark: true, name: 'Evening', room: null, sun: null, floor: [0.140, 0.137, 0.132], exp: 2.5, wet: 0.55, gloss: [0.3, 1, 0, 1], open: { turn: 236, up: 2, dusk: true, light: 1, white: [1, 1, 1], cloud: [0, 1500, 900, 0.028], veil: [0, 0.46, 0.74], hills: [0.80, 0.42, 900] }, sat: 1.2 },
  };
  // Water in place of a floor: what comes back out of it, and how much light
  // it swallows on each metre.
  // Half the width of the lens, as a share of how far off the sharp place is.
  const LENS_WIDE = 0.00115;
  const SEA = [0.030, 0.046, 0.050], SWALLOW = [0.62, 0.24, 0.21], HAZE = 2.0;

  // ---- pictures every vehicle shares
  class Shared {
    // Small waves, made once there is some water.
    get waves() { if (!this.sea) { const g = this.g, gl = g.gl, t = g.texture({ w: 512, h: 512, format: 'RGBA16F', mips: true, wrap: true }), f = g.target([t]); g.into(f, 512, 512); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); g.use(g.program(S.fill, S.waves)); g.fill(); g.mips(t); gl.deleteFramebuffer(f); this.sea = t; } return this.sea; }
    // An old runway: its stones, and what lies over them. Made once wanted.
    get road() {
      if (!this.stones) {
        const g = this.g, gl = g.gl, make = (size, fs, from) => { const t = g.texture({ w: size, h: size, mips: true, wrap: true }), f = g.target([t]); g.into(f, size, size); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); if (from) g.bind('tA', from); g.use(g.program(S.fill, fs)); g.fill(); g.mips(t); gl.deleteFramebuffer(f); return t; };
        const raw = make(1024, S.stonesA); this.stones = make(1024, S.stonesB, raw); gl.deleteTexture(raw); this.macro = make(2048, S.macroF); g.forget(); this.make = make;
      }
      return this;
    }
    // Grass from above, once something stands on it.
    get turf() { if (!this.blades) { const { g, make } = this.road, raw = make(1024, S.turfF); this.blades = make(1024, S.stonesB, raw); g.gl.deleteTexture(raw); g.forget(); } return this.blades; }
    constructor(g) {
      this.g = g; const make = (size) => g.texture({ w: size, h: size, mips: true, wrap: true }); this.detail = make(1024); this.slope = make(1024); this.peel = make(512); this.full = false;
      const p = BV.hand && BV.hand('scratches'); if (p) p.catch(() => BV.scratches()).then((px) => this.fill(px)); else this.fill(BV.scratches());
    }
    // Scratches, drops and the skin of paint, once they are worked out.
    fill(px) {
      const g = this.g, gl = g.gl, N = 1024;
      const seed = g.texture({ w: N, h: N, data: px, format: 'RGBA8', wrap: true });
      const draw = (size, fs, values, from, t, t2) => {
        const f = g.target(t2 ? [t, t2] : [t]);
        g.into(f, size, size); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND);
        g.bind('tA', from[0] || null); g.bind('tB', from[1] || null);
        g.use(g.program(S.fill, fs), values); g.fill(); g.mips(t); if (t2) g.mips(t2); gl.deleteFramebuffer(f);
      };
      const drops = g.texture({ w: N, h: N, mips: true, wrap: true }); draw(N, S.detail, {}, [seed], this.detail, drops);
      draw(N, S.slope, { uSize: N }, [this.detail, drops], this.slope); draw(512, S.peel, {}, [], this.peel);
      gl.deleteTexture(seed); gl.deleteTexture(drops); g.forget(); this.full = true; if (this.heard) this.heard();
    }
  }

  // ---- surroundings
  class Place {
    // What a place is, and which programs it is made and seen with.
    static told(key, where) { return where === '~' ? { ...BV.PLACES[key], floor: SEA, water: true } : where[0] === '^' && LAND[key] ? { ...BV.PLACES[key], ...LAND[key] } : BV.PLACES[key]; }
    static needs(key, where) { const p = Place.told(key, where), land = where[0] === '^' && p.open, defs = land ? { ENV: p.n, LAND: 1 } : { ENV: p.n }; return [[S.fill, S.cube, defs], [S.fill, S.blurCube], [S.skyV, S.skyF, defs], ...(where === '~' ? [] : [[S.floorV, S.floorF, defs]]), ...(p.open ? [[S.fill, S.foamF], [S.fill, S.sameCube], [S.landV, S.landF, land ? { LAND: 1 } : undefined], [S.treeV, S.treeF]] : [])]; }
    // `where`: '' on the runway, '~' on water, '^' on land, '^^' the same with
    // its wood farther off, for what is very large.
    // `own`: a place that is not in the list, and how far off its wood stands.
    constructor(g, key, where = '', own = null) {
      const water = where === '~', land = where[0] === '^', gl = g.gl, p = (this.p = own ? own.p : Place.told(key, where)), SIZE = (own && own.size) || 1024, LEVELS = Math.round(Math.log2(SIZE)) - 3, WIDE = SIZE / 2, READ = Math.log2(WIDE / 64);
      this.key = key + where; this.name = key; this.g = g; this.land = land;
      const room = p.room || [[-1, 0, -1], [1, 1, 1]];
      this.lo = [...room[0], 0]; this.hi = [...room[1], p.room ? (p.n === 4 ? 2 : 1) : 0];
      this.sun = p.open ? aim(p.open.turn, p.open.up) : p.sun ? V.unit(p.sun.dir) : SUN_NONE; this.sunC = p.sun ? p.sun.color || [0, 0, 0] : [0, 0, 0];
      this.defs = land && p.open ? { ENV: p.n, LAND: 1 } : { ENV: p.n }; this.shore = own ? own.shore : !p.open ? 1 : water ? 5 : where === '^^' ? 4 : 1;
      const make = (size, levels, inner) => {
        const t = gl.createTexture();
        gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_CUBE_MAP, t);
        gl.texStorage2D(gl.TEXTURE_CUBE_MAP, levels, inner, size, size);
        gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, levels > 1 ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR); gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
        return t;
      };
      const rough = make(WIDE, Math.log2(WIDE) + 1, gl.R11F_G11F_B10F), cube = (this.cube = make(SIZE, LEVELS, gl.RGBA16F)), f = gl.createFramebuffer();
      gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND);
      const faces = (tex, level, size, prog, values) => {
        g.use(prog, values); g.into(f, size, size);
        for (let i = 0; i < 6; i++) { gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_CUBE_MAP_POSITIVE_X + i, tex, level); g.put(prog, { uFace: i }); g.fill(); }
      };
      const draw = g.program(S.fill, S.cube, this.defs), base = { uRoomLo: this.lo, uRoomHi: this.hi, uSunDir: this.sun, uBehind: 0 };
      this.floorL = [0, 0, 0];
      const R = 64, px = new Float32Array(R * R * 4), dirs = [];
      const read = () => {
        dirs.length = 0; g.mips(rough, true); gl.bindFramebuffer(gl.FRAMEBUFFER, f);
        for (let i = 0; i < 6; i++) {
          gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_CUBE_MAP_POSITIVE_X + i, rough, READ);
          gl.readPixels(0, 0, R, R, gl.RGBA, gl.FLOAT, px);
          for (let y = 0; y < R; y++) for (let x = 0; x < R; x++) {
            const u = ((x + 0.5) / R) * 2 - 1, v = ((y + 0.5) / R) * 2 - 1, k = 1 / (1 + u * u + v * v), o = (y * R + x) * 4;
            const d = [[1, -v, -u], [-1, -v, u], [u, 1, v], [u, -1, -v], [u, -v, 1], [-u, -v, -1]][i], l = Math.sqrt(k);
            dirs.push({ d: [d[0] * l, d[1] * l, d[2] * l], w: (4 / (R * R)) * k * l, c: [px[o], px[o + 1], px[o + 2]] });
          }
        }
      };
      const level = () => {
        this.floorE0 = [0, 1, 2].map((c) => dirs.reduce((s, t) => s + (t.d[1] > 0 ? t.c[c] * t.w * t.d[1] : 0), 0));
        this.floorL = this.floorE0.map((e, c) => (p.floor[c] / Math.PI) * (e * (p.n < 2 ? 0.7 : 1) + this.sunC[c] * Math.max(0, this.sun[1])));
      };
      if (p.open) {
        // The sky first, on its own; then with hills, trees and halls in its light.
        const o = p.open, sky = o.dusk ? BV.dusk() : BV.air(o.up, o.haze), k = o.white.map((x) => x * o.light); this.sunC = sky.sun.map((x, c) => x * k[c] * (o.sunny ?? 1)); 
        const air = g.texture({ w: sky.w, h: sky.h, data: sky.data.map((x, i) => (i % 4 < 3 ? x * k[i % 4] : 0)), format: 'RGBA16F' }), foam = g.foam || (g.foam = BV.foam(g)), same = g.program(S.fill, S.sameCube);
        const all = { ...base, uSunDir: this.sun, uSunC: this.sunC, uSkyE: this.sunC.map((x) => x * 0.2 + 0.4 * (o.grey || 0)), uHaze: o.hills, uCloud: o.cloud, uVeil: [...o.veil, 0], uGrey: o.grey || 0, uFloorL: this.floorL, uFloorA: p.floor, uShore: this.shore }, lay = () => { g.bind('tAir', air); g.bind('tFoam', foam, 3); };
        lay(); faces(rough, 0, WIDE, draw, all); read(); level(); Object.assign(all, { uSkyE: this.floorE0, uFloorL: this.floorL });
        this.back = make(SIZE, 1, gl.R11F_G11F_B10F); lay(); faces(this.back, 0, SIZE, draw, all); this.plant(f, SIZE, all);
        gl.disable(gl.DEPTH_TEST); g.bind('tCube', this.back, true); faces(rough, 0, WIDE, same, {}); read(); level(); g.bind('tCube', this.back, true); faces(cube, 0, SIZE, same, {}); gl.deleteTexture(air);
      } else {
        // Twice: the floor can only be told once the light on it is known.
        faces(rough, 0, WIDE, draw, { ...base, uFloorL: this.floorL }); read(); level();
        faces(rough, 0, WIDE, draw, { ...base, uFloorL: this.floorL }); read();
        faces(cube, 0, SIZE, draw, { ...base, uFloorL: this.floorL });
      }
      g.bind('tCube', rough, true);
      const blur = g.program(S.fill, S.blurCube);
      for (let l = 1; l < LEVELS; l++) faces(cube, l, SIZE >> l, blur, { uRough: (1.7 - Math.sqrt(2.89 - (2.8 * l) / (LEVELS - 1))) / 1.4, uSize: WIDE });
      this.lods = LEVELS - 1;
      // Outdoors: what is seen behind the car, before the lens blurs it.
      if (p.n > 3) { this.back = make(SIZE, 1, gl.R11F_G11F_B10F); faces(this.back, 0, SIZE, draw, { ...base, uBehind: 1, uFloorL: this.floorL }); }
      gl.deleteFramebuffer(f); gl.deleteTexture(rough); g.forget();
      // Even light in nine numbers for each colour.
      const Y = (d) => [1, d[1], d[2], d[0], d[0] * d[1], d[1] * d[2], 3 * d[2] * d[2] - 1, d[0] * d[2], d[0] * d[0] - d[1] * d[1]];
      const K = [Math.PI * 0.282095 ** 2, ...Array(3).fill(((2 * Math.PI) / 3) * 0.488603 ** 2), (Math.PI / 4) * 1.092548 ** 2, (Math.PI / 4) * 1.092548 ** 2, (Math.PI / 4) * 0.315392 ** 2, (Math.PI / 4) * 1.092548 ** 2, (Math.PI / 4) * 0.546274 ** 2];
      const sh = Array.from({ length: 9 }, () => [0, 0, 0]);
      for (const t of dirs) { const y = Y(t.d); for (let i = 0; i < 9; i++) for (let c = 0; c < 3; c++) sh[i][c] += t.c[c] * t.w * y[i]; }
      const soft = [1, 0.92, 0.92, 0.92, 0.72, 0.72, 0.72, 0.72, 0.72];
      this.sh = new Float32Array(sh.flatMap((v, i) => v.map((x) => x * K[i] * soft[i])));
      // At sea under the sun: haze and the lit water throw much light into the
      // shade, and it is nearly white. `rim`: how bright the sky is low down,
      // which the water mirrors to what stands in it.
      this.rim = [0, 0, 0]; if (p.water && p.open && !p.open.grey) {
        const L = (c) => c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722, pale = (c, k) => { const l = L(c); return c.map((x) => (l + (x - l) * 0.42) * k); }; let w = 0;
        for (const t of dirs) if (t.d[1] > 0 && t.d[1] < 0.26) { w += t.w; for (let c = 0; c < 3; c++) this.rim[c] += t.c[c] * t.w; } this.rim = pale(this.rim.map((x) => x / w), 1);
        for (const t of dirs) if (t.d[1] > 0) t.c = pale(t.c, HAZE); for (let i = 0; i < 9; i++) this.sh.set(pale(this.sh.subarray(i * 3, i * 3 + 3), HAZE), i * 3);
      }
      this.lamps = this.gather(dirs.filter((t) => t.d[1] > 0.012), 132);
      this.below = Array.from({ length: 44 }, (_, i) => { const y = (i + 0.5) / 44, a = i * 2.39996323, r = Math.sqrt(1 - y * y); return { d: [r * Math.cos(a), -y, r * Math.sin(a)], w: (2 * Math.PI) / 44, c: [0, 0, 0] }; });
    }
    // Ground, halls and trees into the picture of the surroundings.
    plant(f, size, all) {
      const g = this.g, gl = g.gl, o = this.p.open, plan = BV.plan(o.turn * RAD, this.shore, this.land || this.shore > 1), n = plan.trees.length / 8, eye = [0, 1.2, 0];
      const depth = gl.createRenderbuffer(); gl.bindRenderbuffer(gl.RENDERBUFFER, depth); gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, size, size); g.into(f, size, size); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depth);
      const map = g.texture({ w: 2, h: n, data: plan.trees, format: 'RGBA32F', nearest: true }), boxes = new Float32Array(160); boxes.set(plan.boxes); g.bind('tPlan', map); gl.bindVertexArray(g.empty); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE);
      const land = g.program(S.landV, S.landF, this.land ? { LAND: 1 } : undefined), tree = g.program(S.treeV, S.treeF);
      for (const i of [0, 1, 4, 5, 3]) {
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_CUBE_MAP_POSITIVE_X + i, this.back, 0); gl.clear(gl.DEPTH_BUFFER_BIT); const uSide = BV.side(i, eye);
        g.use(land, { ...all, uSide, uKind: 0, uBox: boxes }); gl.drawArrays(gl.TRIANGLES, 0, 6); if (i === 3) break;
        if (plan.boxes.length) { g.put(land, { uKind: 1 }); gl.drawArraysInstanced(gl.TRIANGLES, 0, 36, plan.boxes.length / 8); }
        g.use(tree, { ...all, uSide }); for (const [from, to, uCards, uBulk] of [[0, plan.wood, 280, 1.75], [plan.wood, plan.near, 900, 1], [plan.near, n, 170, 1]]) { g.put(tree, { uFrom: from, uCards, uBulk }); gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, (to - from) * uCards); }
      }
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, null); gl.deleteRenderbuffer(depth); g.bind('tPlan', null); gl.deleteTexture(map);
    }
    // The whole sky as a small number of lamps, none of its light lost.
    gather(texels, count) {
      const lum = (t) => (t.c[0] * 0.3 + t.c[1] * 0.6 + t.c[2] * 0.1) * t.w, all = texels.reduce((s, t) => s + lum(t), 0) || 1, wide = texels.reduce((s, t) => s + t.w, 0);
      const picks = []; let sum = 0, next = 0.5 / count;
      for (const t of texels) { sum += (0.6 * lum(t)) / all + (0.4 * t.w) / wide; while (sum > next && picks.length < count) { picks.push([...t.d]); next += 1 / count; } }
      let out = [];
      for (let turn = 0; turn < 2; turn++) {
        out = picks.map(() => ({ d: [0, 0, 0], c: [0, 0, 0], w: 0 }));
        for (const t of texels) {
          let best = -2, k = 0;
          for (let i = 0; i < picks.length; i++) { const p = picks[i], q = p[0] * t.d[0] + p[1] * t.d[1] + p[2] * t.d[2]; if (q > best) { best = q; k = i; } }
          const o = out[k], l = lum(t) + t.w * 1e-4;
          o.w += t.w; for (let c = 0; c < 3; c++) { o.c[c] += t.c[c] * t.w; o.d[c] += t.d[c] * l; }
        }
        out.forEach((o, i) => { if (o.w) { o.d = V.unit(o.d); picks[i] = o.d; } });
      }
      return out.filter((o) => o.w > 0);
    }
    values() {
      const p = this.p, b = p.back || [[0, 0, 0], [0, 0, 0], [0, 0, 0]];
      return { uRoomLo: this.lo, uRoomHi: this.hi, uSH: this.sh, uSun: this.sun, uSunC: this.sunC, uSunDir: this.sun, uFloorA: p.floor, uFloorE0: this.floorE0, uFloorL: this.floorL, uLods: this.lods, uBackA: b[0], uBackB: b[1], uBackC: b[2], uGloss: p.gloss, uFlat: p.flat, uWet: p.wet || 0, uShore: this.shore, uNearTo: 0.01 / this.shore };
    }
    free() { this.g.gl.deleteTexture(this.cube); if (this.back) this.g.gl.deleteTexture(this.back); this.g.forget(); }
  }

  // ---- a vehicle
  const WEAR = 2048;
  class Car {
    // How far off the wood stands round what is rooted.
    static landOf(big) { return big > 13 ? '^^' : '^'; }
    static bigOf(s) { const wide = Math.max(s[0], s[2]); return Math.max(wide < 3.6 ? wide / 3.6 : Math.max(1, wide / 6), s[1] / 3.4); }
    constructor(g, glb, entry) {
      const gl = g.gl;
      Object.assign(this, { g, entry, lo: glb.lo, hi: glb.hi, count: glb.count, groups: glb.groups, moves: glb.moves, glb });
      this.mid = V.mix(glb.lo, glb.hi, 0.5); this.size = V.sub(glb.hi, glb.lo);
      // How big it is beside a car (1): rooms, distances and shadows follow it.
      const wide = Math.max(this.size[0], this.size[2]), cat = BV.catOf ? BV.catOf(entry) : '', told = (entry.facts || {}).waterline ?? glb.waterline;
      this.big = Car.bigOf(this.size);
      // Buildings and plants are rooted: no wheels, no water, a ground of their own.
      this.sort = BV.sectionOf ? BV.sectionOf(entry) : 'vehicles'; this.rooted = this.sort !== 'vehicles'; this.airy = this.rooted && (this.sort !== 'furniture' || /out|garden|terrace/.test(BV.catOf(entry))); this.land = Car.landOf(this.big);
      // Roads have their top at 0 and reach into the ground: it lies at their foot.
      // Stones and posts are sunk in it on purpose.
      this.under = this.rooted && ['roads', 'ground'].includes(cat) ? Math.min(0, this.lo[1]) : 0;
      // Boats float (`water`), up to their water line; what flies may leave the ground.
      this.swims = !this.rooted && (cat === 'boats' || cat === 'ships' || (told !== undefined && this.lo[1] < told - 0.02)); this.flies = !this.rooted && ['planes', 'jets', 'helicopters', 'space', 'flying'].includes(cat); this.line = told ?? this.lo[1] + 0.085 * Math.pow(wide, 0.85); this.water = false; this.lift = 0;
      const buffer = (data, to = gl.ARRAY_BUFFER) => { const b = gl.createBuffer(); gl.bindBuffer(to, b); gl.bufferData(to, data, gl.STATIC_DRAW); return b; };
      gl.bindVertexArray(null);
      const P = buffer(glb.pos), N = buffer(glb.nor), U = buffer(glb.uv);
      this.buffers = [P, N, U];
      const vao = (index) => {
        const v = gl.createVertexArray(); gl.bindVertexArray(v);
        gl.bindBuffer(gl.ARRAY_BUFFER, P); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
        gl.bindBuffer(gl.ARRAY_BUFFER, N); gl.enableVertexAttribArray(1); gl.vertexAttribPointer(1, 4, gl.SHORT, true, 0, 0);
        gl.bindBuffer(gl.ARRAY_BUFFER, U); gl.enableVertexAttribArray(2); gl.vertexAttribPointer(2, 4, gl.FLOAT, false, 0, 0);
        if (index) this.buffers.push(buffer(index, gl.ELEMENT_ARRAY_BUFFER));
        gl.bindVertexArray(null); return v;
      };
      this.all = vao(glb.idx);
      // Pictures, each once for colours and once for plain numbers.
      const made = new Map();
      const pic = (t, srgb) => { if (!t) return null; const k = t.image + (srgb ? 's' : ''); if (!made.has(k)) { made.set(k, g.post(glb.images[t.image], srgb, t.set ? 16 : 8)); } return made.get(k); };
      this.mats = glb.mats.map((m) => {
        const f0 = ((m.ior - 1) / (m.ior + 1)) ** 2, on = (t) => (t ? t.set + 1 : 0), lit = m.emit[0] + m.emit[1] + m.emit[2] > 0, name = m.name.toLowerCase();
        const amber = lit && m.emit[0] > m.emit[2] * 4 && m.emit[1] > m.emit[0] * 0.08 && m.emit[1] < m.emit[0] * 0.75, screen = /screen|lcd|display|gauge|readout/.test(name);
        const u = new Float32Array(52), leaf = m.plant && (m.plant.kind === 'leaf' || m.plant.kind === 'petal'), three = (v, d) => (Array.isArray(v) && v.length > 2 ? v.slice(0, 3).map(Number) : d); u.set([m.cut, ...three(leaf && m.plant.under, [1, 1, 1]), ...three(leaf && m.plant.through, [0, 0, 0]), leaf ? 1 : 0], 44);
        u.set([...m.base], 0); u.set([m.metal, m.rough, m.coat, m.coatRough], 4); const beam = lit && !amber && !screen && /beam|projector|bulb/.test(name), most = Math.max(...m.emit), glow = beam ? Math.max(1, 3.5 / most) : 1;
        u.set([...m.emit.map((x) => x * glow), !lit ? 0 : amber ? 2 : screen ? 3 : beam ? 5 : 1], 8);
        u.set([m.surface, m.flakes, m.flake, m.wearUv], 12); u.set([f0, m.trans, m.normalScale, m.tGuide ? m.occ : 0], 16);
        u.set([on(m.tBase), on(m.tMR), on(m.tNor), on(m.tGuide)], 20); if (m.tEmi && m.tStain) console.warn(m.name + ': glows by a picture, so its stain is left out.'); const also = m.tEmi || m.tStain; u.set([m.tEmi || !also ? on(m.tEmi) : -on(also), m.blend ? 1 : 0, 0, m.tBase ? m.tBase.scale : 1], 24);
        // How often each picture lies on it, whether one of them holds the lacquer too, and the clean paint.
        const size = (t) => (t ? t.scale : 1); u.set([size(m.tMR), size(m.tNor), size(also), m.tCoat && m.tMR && m.tCoat.image === m.tMR.image ? 1 : 0, ...(m.paint || [0, 0, 0]), 0], 32);
        return { turned: /disc|rotor/.test(name) && m.surface === SURFACE.metal, ...m, u, lit, red: lit && m.emit[0] > (m.emit[1] + m.emit[2]) * 2 && !amber, amber, screen, tex: { tBase: pic(m.tBase, true), tMR: pic(m.tMR), tNor: pic(m.tNor), tGuide: pic(m.tGuide), tEmi: pic(also, true) } };
      });
      // Places and directions as pictures: the light is worked out point by point.
      this.rows = Math.ceil(glb.count / 1024); this.lay(glb.pos, glb.nor);
      this.pics = [...made.values()];
      // Points of the cabin are lit through the windows.
      let from = glb.count, upto = 0; const inLo = [1e9, 1e9, 1e9], inHi = [-1e9, -1e9, -1e9]; for (const q of glb.groups) for (const p of q.prims) if (this.isInside({ ...p, group: q }, glb)) for (let i = p.first; i < p.first + p.count; i++) { const v = glb.idx[i]; if (v < from) from = v; if (v > upto) upto = v; for (let k = 0; k < 3; k++) { const x = glb.pos[v * 3 + k]; if (x < inLo[k]) inLo[k] = x; if (x > inHi[k]) inHi[k] = x; } }
      this.inBox = from <= upto ? { lo: inLo, hi: inHi } : null;
      this.inRows = from <= upto ? [from >> 10, (upto >> 10) - (from >> 10) + 1] : null;
      // Everything solid in one list, for shadows.
      const solid = [], list = []; let at = 0;
      for (const q of this.groups) {
        q.solid = { first: at, count: 0 };
        for (const p of q.prims) { p.id = list.length; p.group = q; p.inside = this.isInside(p, glb); list.push(p); if (this.mats[p.mat].cut) (q.cut || (q.cut = [])).push(p); else if (!this.mats[p.mat].clear) { solid.push(glb.idx.subarray(p.first, p.first + p.count)); at += p.count; q.solid.count += p.count; } }
        q.anim = M.id();
      }
      // How far each part that moves reaches, as it was made.
      this.rest = { lo: [...glb.lo], hi: [...glb.hi] }; if (this.moves.length) { const none = () => ({ lo: [1e9, 1e9, 1e9], hi: [-1e9, -1e9, -1e9] }), add = (b, q) => { for (const p of q.prims) for (let i = p.first; i < p.first + p.count; i++) { const v = glb.idx[i] * 3; for (let k = 0; k < 3; k++) { const x = glb.pos[v + k]; if (x < b.lo[k]) b.lo[k] = x; if (x > b.hi[k]) b.hi[k] = x; } } return b; }; this.rest = none(); for (const q of this.groups) if (q.move) q.box = add(none(), q); else add(this.rest, q); }
      this.poseN = 0; this.litPose = 0; this.coatN = 0;
      // How far a wheel reaches from its axle: how fast it turns.
      for (const q of this.groups) if (q.move && q.move.by === 'wheel') { const m = q.move, a = m.axis; let r = m.reach || 0; for (const p of q.prims) for (let i = p.first; i < p.first + p.count; i += 3) { const v = glb.idx[i] * 3, d = [glb.pos[v] - m.at[0], glb.pos[v + 1] - m.at[1], glb.pos[v + 2] - m.at[2]], k = V.dot(d, a); r = Math.max(r, Math.sqrt(Math.max(0, V.dot(d, d) - k * k))); } m.reach = r; }
      this.list = list; this.solidCount = at; this.matIn = this.mats.map((m, i) => list.some((p) => p.inside && p.mat === i)); this.learn();
      // Wheels that lie on the same place of the map as another one.
      const laid = new Set(); for (const q of this.groups) if (q.wheel && q.prims.length) { const k = Array.from({ length: 12 }, (_, i) => { const v = glb.idx[q.prims[0].first + i * 3] * 4; return glb.uv[v].toFixed(3) + ' ' + glb.uv[v + 1].toFixed(3); }).join(); q.twin = laid.has(k); laid.add(k); }
      const s = new Uint32Array(at); let o = 0; for (const p of solid) { s.set(p, o); o += p.length; }
      this.solid = vao(s);
      this.areas(glb); this.sources(glb);
      // Pieces in and round the lamps mirror each other: they are drawn with rays.
      for (const p of list) {
        const m = this.mats[p.mat]; if (p.inside || p.group.wheel || p.group.belt || m.surface === SURFACE.paint || m.surface === SURFACE.rubber) continue; let n = 0, all = 0;
        for (let i = p.first; i < p.first + p.count; i += 7) { const v = glb.idx[i] * 3; all++; for (const b of this.near) if (b[3] && (glb.pos[v] - b[0]) ** 2 + (glb.pos[v + 1] - b[1]) ** 2 + (glb.pos[v + 2] - b[2]) ** 2 < b[3] ** 2) { n++; break; } }
        p.lamp = n / all > (m.clear ? 0.6 : 0.03);
        if (m.clear) for (let i = p.first; i < p.first + p.count && !p.dome; i += 3) { const v = glb.idx[i] * 3; p.dome = this.beams.some((b) => b.dome && Math.hypot(glb.pos[v] - b.p[0], glb.pos[v + 1] - b.p[1], glb.pos[v + 2] - b.p[2]) < b.r * 0.9); }
      }
      // Light and wear.
      this.bake = null; this.floorE = null;
      this.wearRaw = g.texture({ w: WEAR, h: WEAR }); this.wear = g.texture({ w: WEAR, h: WEAR, mips: true });
      this.cover = g.texture({ w: WEAR, h: WEAR, format: 'R8' });
      this.fRaw = g.target([this.wearRaw]); this.fWear = g.target([this.wear]);
      const c = g.target([this.cover]); g.into(c, WEAR, WEAR); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
      const cover = g.use(g.program(S.coverV, S.coverF)); gl.bindVertexArray(this.all);
      for (const p of list) { const m = this.mats[p.mat]; if (m.surface) { g.put(cover, { uWear: m.wearUv }); gl.drawElements(gl.TRIANGLES, p.count, gl.UNSIGNED_INT, p.first * 4); } }
      gl.deleteFramebuffer(c);
      this.level = { mud: 0, dust: 0, scratches: 0, dents: 0, water: 0 }; this.wet = 0; this.lane = [0, 0]; this.heading = 0; this.run = 0;
      { const w = this.groups.find((q) => q.wheel && !q.hub && q.front && q.left); if (w) { let a = 1e9, b = -1e9, r = 0; for (const p of w.prims) for (let i = p.first; i < p.first + p.count; i++) { const o = glb.idx[i] * 3, x = glb.pos[o] - w.at[0]; if (x < a) a = x; if (x > b) b = x; r = Math.max(r, Math.hypot(glb.pos[o + 1] - w.at[1], glb.pos[o + 2] - w.at[2])); } this.house = { at: w.at, r: r + 0.004, a: a - 0.004, b: b + 0.004 }; } }
      if (this.house) {
        // Does the cabin stand in the way of a turned wheel?
        const h = this.house, lock = 34 * RAD, c = Math.cos(lock); let in_ = false;
        for (const p of list) { if (!p.inside || in_) continue; for (let i = p.first; i < p.first + p.count; i += 3) { const o = glb.idx[i] * 3, dx = Math.abs(glb.pos[o]) - h.at[0], dy = glb.pos[o + 1] - h.at[1], dz = Math.abs(glb.pos[o + 2] - h.at[2]), a = dx * c + dz * Math.sin(lock), b = dz * c - dx * Math.sin(lock); if (dy * dy + b * b < h.r * h.r && a > h.a && a < h.b + 0.15) { in_ = true; break; } } }
        this.tight = in_;
      }
      // The tyres: where they stand, how wide they are.
      this.tyres = []; for (const q of this.groups) {
        const by = q.move && q.move.by === 'wheel' ? q.move : null; if (!(q.wheel && !q.hub) && !by) continue; const at = by ? by.at : q.at, ax = by ? by.axis : [1, 0, 0]; let a = 1e9, b = -1e9, r = 0;
        for (const p of q.prims) if (this.mats[p.mat].surface === SURFACE.rubber) for (let i = p.first; i < p.first + p.count; i += 2) { const o = glb.idx[i] * 3, d = [glb.pos[o] - at[0], glb.pos[o + 1] - at[1], glb.pos[o + 2] - at[2]], x = V.dot(d, ax); if (x < a) a = x; if (x > b) b = x; r = Math.max(r, Math.sqrt(Math.max(0, V.dot(d, d) - x * x))); }
        if (r > 0.02) this.tyres.push({ q, ax, at: V.add(at, V.mul(ax, (a + b) / 2)), half: (b - a) / 2, r });
      }
      // All that turns with the road, for the light on it.
      this.rounds = this.groups.filter((q) => q.prims.length && ((q.move && q.move.by === 'wheel') || (q.wheel && !q.hub))); for (const q of this.rounds) {
        const m = q.move && q.move.by === 'wheel' ? q.move : null, at = m ? m.at : q.at, ax = m ? m.axis : [1, 0, 0]; let r = 0; for (const p of q.prims) for (let i = p.first; i < p.first + p.count; i++) { const o = glb.idx[i] * 3, d = [glb.pos[o] - at[0], glb.pos[o + 1] - at[1], glb.pos[o + 2] - at[2]], x = V.dot(d, ax); r = Math.max(r, V.dot(d, d) - x * x); }
        q.round = { m, hub: [...at, this.rounds.indexOf(q) + 1], axle: [...ax, Math.max(0.01, Math.sqrt(r))] };
      }
      this.places = glb.places || []; this.roams = [];
      this.steer = 0; this.spin = 0; this.far = 0; this.top = 13; this.sway = null; this.own = []; this.dentTex = g.texture({ w: 64, h: 2, format: 'RGBA32F', nearest: true }); this.dentN = 0;
      // `twist`: how much further the right belt has run than the middle, and the left one less.
      this.twist = 0; this.turning = 0; this.bent = 0; BV.Belt.harness(this, glb.idx, glb.pos); BV.Belt.pull(this);
      this.paint = null; this.clearWear();
    }

    // Places and directions of all points, for the light.
    lay(pos, nor) {
      const { g, glb } = this, n = this.rows * 4096, at4 = new Float32Array(n), to4 = new Float32Array(n);
      for (let i = 0; i < glb.count; i++) for (let k = 0; k < 3; k++) { at4[i * 4 + k] = pos[i * 3 + k]; to4[i * 4 + k] = nor[i * 4 + k] / 32767; }
      // The fourth: is it in the cabin; how far along its strip a point of an indicator lies.
      for (const q of glb.groups) for (const p of q.prims) { const l = this.mats[p.mat].lamp, in_ = this.isInside({ ...p, group: q }, glb); if (in_ || (l && (l.turn || l.flash))) for (let i = p.first; i < p.first + p.count; i++) { const v = glb.idx[i] * 4; if (in_) at4[v + 3] = 1; if (l && (l.turn || l.flash)) to4[v + 3] = glb.uv[v]; } }
      this.spread(at4, to4);
      if (this.tPos) { const gl = g.gl; for (const [t, a] of [[this.tPos, at4], [this.tDir, to4]]) { gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, t); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1024, this.rows, gl.RGBA, gl.FLOAT, a); } return; }
      this.tPos = g.texture({ w: 1024, h: this.rows, data: at4, format: 'RGBA32F', nearest: true }); this.tDir = g.texture({ w: 1024, h: this.rows, data: to4, format: 'RGBA16F', nearest: true });
    }
    // Points of large plates gather their light all over the quarters of the plates
    // round them, from eight places: else a window ring or a lamp that happens to
    // stand on a point would darken four plates.
    spread(at, to) {
      const { idx } = this.glb, N = this.count, WIDE = 0.36, K = 8, wide = [], d2 = (a, b) => { const x = at[a * 4] - at[b * 4], y = at[a * 4 + 1] - at[b * 4 + 1], z = at[a * 4 + 2] - at[b * 4 + 2]; return x * x + y * y + z * z; };
      if (this.tStart) { this.g.gl.deleteTexture(this.tStart); this.tStart = null; } this.starts = null;
      for (const w of this.glb.groups) for (const q of w.prims) { if (this.isInside({ ...q, group: w }, this.glb) || Car.leafy(this.glb.mats[q.mat])) continue; for (let i = q.first; i < q.first + q.count; ) { const a = idx[i], b = idx[i + 1], c = idx[i + 2], four = i + 5 < q.first + q.count && idx[i + 3] === a && idx[i + 4] === c, d = four ? idx[i + 5] : c; if (Math.max(d2(a, c), d2(b, d)) > WIDE) wide.push(a, b, c, d); i += four ? 6 : 3; } }
      if (!wide.length) return;
      // The same place with the same direction is one point, however often the file has it.
      const rep = new Int32Array(N).fill(-1), size = 1 << Math.ceil(Math.log2(wide.length * 1.5 + 16)), table = new Int32Array(size).fill(-1), r = (x) => Math.round(x * 2000);
      for (const v of wide) {
        if (rep[v] >= 0) continue; const o = v * 4; let h = (Math.imul(r(at[o]), 73856093) ^ Math.imul(r(at[o + 1]), 19349663) ^ Math.imul(r(at[o + 2]), 83492791)) & (size - 1);
        for (;;) { const w = table[h]; if (w < 0) { table[h] = rep[v] = v; break; } if (d2(v, w) < 1e-7 && to[o] * to[w * 4] + to[o + 1] * to[w * 4 + 1] + to[o + 2] * to[w * 4 + 2] > 0.995) { rep[v] = w; break; } h = (h + 1) & (size - 1); }
      }
      const num = new Int32Array(N + 1); for (const v of wide) num[rep[v]]++; const from = new Int32Array(N + 1), at_ = new Int32Array(N); let sum = 0, n = 0; for (let v = 0; v < N; v++) { from[v] = sum; sum += num[v]; }
      const face = new Int32Array(sum); for (let i = 0; i < wide.length; i++) { const v = rep[wide[i]]; face[from[v] + at_[v]++] = i; }
      const no = new Int32Array(N).fill(-1); for (let v = 0; v < N; v++) if (num[v]) no[v] = n++; const rows = Math.ceil((n * K) / 1024), out = new Float32Array(rows * 4096), f = (x) => x - Math.floor(x), P = (v, k) => at[v * 4 + k];
      for (let v = 0; v < N; v++) {
        const m = num[v]; if (!m) continue;
        for (let j = 0; j < K; j++) {
          const w = j % m, turn = Math.floor(j / m) + 1, i = face[from[v] + w], b = i & ~3, c = i & 3, tri = wide[b + 2] === wide[b + 3], e = wide[b + ((c + 1) & 3)], g = wide[b + ((c + 3) & 3)], z = wide[b + ((c + 2) & 3)], k = tri ? 0.31 : 0.47, s = 0.03 + k * f(0.5 + turn * 0.7548776662 + w * 0.31), t = 0.03 + k * f(0.5 + turn * 0.5698402910 + w * 0.57), o = (no[v] * K + j) * 4, p = [0, 0, 0], x = [0, 0, 0], y = [0, 0, 0], q = [0, 0, 0];
          const E = tri && c === 2 ? wide[b] : e, G = tri && c === 0 ? wide[b + 2] : g; for (let u = 0; u < 3; u++) { const a = P(v, u); x[u] = P(E, u) - a; y[u] = P(G, u) - a; q[u] = tri ? 0 : P(z, u) - a - x[u] - y[u]; p[u] = a + s * x[u] + t * y[u] + s * t * q[u]; }
          const l = V.cross(x, y), len = V.len(l) || 1, up = V.dot(l, [to[v * 4], to[v * 4 + 1], to[v * 4 + 2]]) < 0 ? -1 / len : 1 / len, lift = 0.003 + 0.25 * Math.abs(V.dot(l, q)) / len; for (let u = 0; u < 3; u++) out[o + u] = p[u] + l[u] * up * lift; out[o + 3] = v;
        }
      }
      for (let v = 0; v < N; v++) if (rep[v] >= 0) at[v * 4 + 3] = -1 - no[rep[v]]; this.starts = { data: out, rows };
    }
    // The free ones of these places, once the tree is there.
    startsReady() {
      const s = this.starts, g = this.g, gl = g.gl; if (!s) return; this.starts = null; const T = (data) => g.texture({ w: 1024, h: s.rows, data, format: 'RGBA32F', nearest: true }), a = T(s.data), b = T(), t = (this.tStart = T()), fb = g.target([b]), ft = g.target([t]); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND);
      g.bind('tTree', this.tTree); g.bind('tDir', this.tDir); g.bind('tA', a); g.into(fb, 1024, s.rows); g.use(g.program(S.fill, S.startA), { uTree: this.treeAt }); g.fill();
      g.bind('tA', b); g.bind('tB', a); g.bind('tPos', this.tPos); g.into(ft, 1024, s.rows); g.use(g.program(S.fill, S.startB)); g.fill(); gl.deleteFramebuffer(fb); gl.deleteFramebuffer(ft); gl.deleteTexture(a); gl.deleteTexture(b); g.forget();
    }
    // Parts have come to rest in another place: a new tree with them there,
    // and all light starts from it. False when they moved on meanwhile.
    async rearrange() {
      const { pos, nor, idx } = this.glb, n = this.poseN, P = pos.slice(), N = nor.slice(), done = new Uint8Array(this.count);
      for (const q of this.groups) { const m = q.move && q.move.still; if (!m) continue; for (const p of q.prims) for (let i = p.first; i < p.first + p.count; i++) { const v = idx[i]; if (done[v]) continue; done[v] = 1; const a = M.at(m, [pos[v * 3], pos[v * 3 + 1], pos[v * 3 + 2]]), b = M.dir(m, [nor[v * 4], nor[v * 4 + 1], nor[v * 4 + 2]]); for (let k = 0; k < 3; k++) { P[v * 3 + k] = a[k]; N[v * 4 + k] = b[k]; } } }
      const tree = await BV.growTree(P, idx, Car.runs(this.glb)); if (this.gone || n !== this.poseN) return false;
      this.g.gl.deleteTexture(this.tTree); this.g.forget(); this.lay(P, N); this.posed = P; for (const q of this.groups) q.stood = q.move && q.move.still ? M.flip(q.move.still) : null; this.inAt = null; this.setTree(tree); this.litPose = n; this.litBy = null; this.shineG = null; return true;
    }

    // How high the ground or the water lies, seen from the vehicle; as shown
    // now, or as it will be in a place.
    // A ship is drawn with its water line at zero: on a floor it stands on its keel.
    // What its programs are told: afloat, or out in the rain.
    get defs() { return this.water ? { WATER: 1 } : this.rains ? { WET: 1 } : {}; }
    // The programs for rain, on their way while one still sees the dry ones.
    rainy(g, place) { const d = { WET: 1 }; return [[S.carV, S.carF, d], [S.carV, S.mirrorF, d], [S.floorV, S.floorF, { ...place.defs, ...d }], ...(this.inRows ? [[S.carV, S.carF, { HALL: 1, ...d }]] : [])].map((k) => g.ready(...k)).every(Boolean); }
    get ground() { if (this.rooted) return this.under; return this.water ? this.line : (this.swims ? this.lo[1] : 0) - this.lift; }
    groundIn(place) { return place.p.water ? this.line : (this.swims ? this.lo[1] : 0) - this.lift; }
    litKey(place) { return place.key + '@' + this.groundIn(place).toFixed(3) + '/' + this.litPose + '#' + this.coatN; }
    // The lowest part one sees: a floating hull begins at the water.
    // What a building has under the ground does not count.
    get base() { return this.water ? this.line : this.rooted ? (this.under < 0 ? this.under : Math.max(0, this.lo[1])) : this.lo[1]; }
    // What it stands on, and how far that reaches: its middle and half its size;
    // 0 grass, 1 slabs, 2 asphalt, 3 gravel; how round the corners are; the slabs.
    yard() {
      if (this.yard_) return this.yard_; const w = String(this.entry.ground || '').toLowerCase(), kind = w === 'none' ? 4 : /pav|slab|plaza|square|stone|concrete/.test(w) ? 1 : /asphalt|tar|road|street|park/.test(w) ? 2 : /gravel|sand|dirt|earth/.test(w) ? 3 : 0;
      const lo = this.rest.lo, hi = this.rest.hi, m = Math.max(2.5, Math.min(26, 0.16 * Math.max(hi[0] - lo[0], hi[2] - lo[2]) + 0.05 * hi[1] + 1.5)), large = this.big > 7;
      const e = kind === 4 ? 0 : m; return (this.yard_ = { uYard: [(lo[0] + hi[0]) / 2, (lo[2] + hi[2]) / 2, (hi[0] - lo[0]) / 2 + e, (hi[2] - lo[2]) / 2 + e], uYardK: [kind, kind === 4 ? 0 : Math.min(1.5, m * 0.4), large ? 1.2 : 0.6, large ? 0.8 : 0.4] });
    }

    // Does a piece belong to the cabin? Files that have a `cabin` say so
    // themselves; in the others it is what no wear reaches, lamps aside.
    isInside(p, glb) {
      if (p.group && p.group.wheel) return false; if (this.hasCabin === undefined) this.hasCabin = glb.groups.some((g) => g.prims.some((q) => q.node === 'cabin'));
      if (this.hasCabin || this.entry.maker === 'claude') return p.node === 'cabin' || /_in$/.test(this.mats[p.mat].name); const m = this.mats[p.mat]; return !m.surface && (!m.lit || m.screen);
    }

    // The colour its picture has at each point, and the number of its material;
    // and how rough and how much metal each material is where it is clean.
    // Of tiles that is their mean, with what weather left at the place.
    tones(glb) {
      const px = new Uint8Array(this.rows * 4096).fill(255), of = new Map(), lin = Float32Array.from({ length: 256 }, (_, i) => BV.toLinear(i / 255)), back = Uint8Array.from({ length: 1025 }, (_, i) => Math.round(BV.toShown(i / 1024) * 255)), means = new Map();
      const look = (t) => { if (glb.looks) return glb.looks[t.image]; if (!of.has(t.image)) { const c = new OffscreenCanvas(256, 256), x = c.getContext('2d', { willReadFrequently: true }); x.drawImage(glb.images[t.image], 0, 0, 256, 256); of.set(t.image, x.getImageData(0, 0, 256, 256).data); } return of.get(t.image); };
      const mean = (t) => { if (!means.has(t.image)) { const d = look(t), c = [0, 0, 0]; for (let i = 0; i < d.length; i += 4) for (let k = 0; k < 3; k++) c[k] += lin[d[i + k]]; means.set(t.image, c.map((x) => (x * 4) / d.length)); } return means.get(t.image); };
      for (const q of this.groups) for (const p of q.prims) {
        const m = glb.mats[p.mat], tiles = m.tBase && m.tBase.set === 1, s = m.tEmi ? null : m.tStain;
        if (tiles || s) {
          const c = m.tBase ? mean(m.tBase) : [1, 1, 1], d = s ? look(s) : null, k = s && s.set ? 2 : 0;
          for (let i = p.first; i < p.first + p.count; i++) { const o = glb.idx[i] * 4; let j = 0; if (d) { const a = glb.uv[o + k] * s.scale, b = glb.uv[o + k + 1] * s.scale; j = ((Math.floor((b - Math.floor(b)) * 256) & 255) * 256 + (Math.floor((a - Math.floor(a)) * 256) & 255)) * 4; } px[o + 3] = p.mat; for (let e = 0; e < 3; e++) px[o + e] = back[Math.round(Math.min(1, d ? c[e] * lin[d[j + e]] * 1.25 : c[e]) * 1024)]; }
          continue;
        }
        const d = m.tBase ? look(m.tBase) : null, k = m.tBase && m.tBase.set ? 2 : 0, z = d ? m.tBase.scale : 1;
        for (let i = p.first; i < p.first + p.count; i++) { const v = glb.idx[i], o = v * 4; px[o + 3] = p.mat; if (d) { const a = glb.uv[o + k] * z, b = glb.uv[o + k + 1] * z, x = Math.floor((a - Math.floor(a)) * 256) & 255, y = Math.floor((b - Math.floor(b)) * 256) & 255, j = (y * 256 + x) * 4; px[o] = d[j]; px[o + 1] = d[j + 1]; px[o + 2] = d[j + 2]; } }
      }
      for (const m of this.mats) m.clean = { metal: m.metal, rough: m.rough };
      const some = new Map(); for (const q of this.groups) for (const p of q.prims) { const m = glb.mats[p.mat]; if (!m.tMR) continue; if (!some.has(p.mat)) some.set(p.mat, [[], []]); const d = look(m.tMR), k = m.tMR.set ? 2 : 0, z = m.tMR.scale, [g, b] = some.get(p.mat); for (let i = p.first; i < p.first + p.count; i += 3 * Math.max(1, Math.round(p.count / 6000))) { const o = glb.idx[i] * 4, x = glb.uv[o + k] * z, y = glb.uv[o + k + 1] * z, j = ((Math.floor((y - Math.floor(y)) * 256) & 255) * 256 + (Math.floor((x - Math.floor(x)) * 256) & 255)) * 4; g.push(d[j + 1]); b.push(d[j + 2]); } }
      const mid = (l) => l.sort((a, b) => a - b)[l.length >> 1] / 255; for (const [i, [g, b]] of some) { const m = this.mats[i]; if (g.length) m.clean = { metal: m.metal * mid(b), rough: m.rough * mid(g) }; m.u.set([m.clean.rough, m.clean.metal, m.rough, m.metal], 40); }
      this.tint = px; this.tAlb = this.g.texture({ w: 1024, h: this.rows, data: px, format: 'SRGB', nearest: true });
    }
    // What light meets on its way through a clear material, once.
    static through(m) {
      if (!m.clear) return [0, 0, 0]; const [r, g, b, a] = m.base; if (!m.blend) return [r, g, b].map((c) => c * m.trans * 0.95);
      const x = Math.max(r, g, b), t = Math.max(0, Math.min(1, (x - 0.06) / 0.24)), body = t * t * (3 - 2 * t);
      return [r, g, b].map((c) => Math.pow(Math.max(c / Math.max(x, 1e-3), 0.004), a * (0.70 + 1.5 * body)) * (1 - a * (1 - Math.pow(x, 0.4545) * body)) * 0.95);
    }
    // The tree for rays, with a short table of the materials at its end.
    setTree(tree) {
      const g = this.g, gl = g.gl, rows = tree.data.length / 8192; tree.most = this.mats.length; if (this.seats) this.freeRooms(); this.tree = tree; this.treeAt = [tree.tris, tree.mats];
      this.tTree = g.texture({ w: 2048, h: rows, format: 'RGBA32F', nearest: true }); this.table();
      gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, this.tTree); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 2048, rows, gl.RGBA, gl.FLOAT, tree.data);
      if (!this.seats) { this.findSeats(); this.lampsIn(); } this.windows();
    }
    // Places all over the windows, each standing for a piece of glass: through
    // them the light comes in. A cabin without a roof takes it from the sky.
    windows() {
      const t = this.tree, g = { idx: this.glb.idx, pos: this.posed || this.glb.pos }, eye = V.add(this.seats[0].eye, [0, -0.05, 0]); let shut = 0; for (let i = 0; i < 40; i++) { const y = 1 - (i + 0.5) / 40 * 1.1, r = Math.sqrt(1 - y * y), a = i * 2.39996; if (BV.cast(t, eye, [r * Math.cos(a), y, r * Math.sin(a)], Math.max(4, this.size[0] * 0.8), true)) shut++; }
      this.panes = []; if (shut < 35 || !this.inRows) return; const tris = []; let all = 0; const lo = this.cabin.lo, hi = this.cabin.hi;
      for (const q of this.list) { const m = this.mats[q.mat]; if (!m.clear || q.inside || q.group.wheel || /lens|lamp|optic|light/i.test(m.name)) continue; for (let i = q.first; i < q.first + q.count; i += 3) { const p = [0, 1, 2].map((k) => { const v = g.idx[i + k] * 3; return [g.pos[v], g.pos[v + 1], g.pos[v + 2]]; }), n = V.cross(V.sub(p[1], p[0]), V.sub(p[2], p[0])), s = V.len(n) / 2; if (s < 1e-8 || p[0][1] < Math.min(0.5, this.size[1] * 0.3) || [0, 1, 2].some((c) => p[0][c] < this.inBox.lo[c] - 0.8 || p[0][c] > this.inBox.hi[c] + 0.8)) continue; all += s; tris.push({ p, n: V.mul(n, 0.5 / s), s, m }); } }
      const N = Math.round(Math.max(260, Math.min(420, all * 25))), r = BV.chance(11); let sum = 0, k = 0; const some = [];
      for (const q of tris) { sum += q.s; while (k < N && sum >= ((k + 0.5) / N) * all) { k++; let u = r(), v = r(); if (u + v > 1) { u = 1 - u; v = 1 - v; } const p = V.add(q.p[0], V.add(V.mul(V.sub(q.p[1], q.p[0]), u), V.mul(V.sub(q.p[2], q.p[0]), v)));
        // Which way is in, and is there a second sheet?
        const to = V.sub(eye, p), n = V.dot(q.n, to) > 0 ? q.n : V.mul(q.n, -1); let sheets = 1; for (const s of [1, -1]) { const h = BV.cast(t, V.add(p, V.mul(n, 0.0006 * s)), V.mul(n, s), 0.02, true); if (h && this.mats[h.mat].clear) sheets++; }
        some.push({ p, n, w: all / N / sheets, T: Car.through(q.m).map((c) => Math.pow(c, sheets)) }); } }
      this.panes = some;
    }
    table() {
      const t = this.tree, at = t.mats * 4;
      this.mats.forEach((m, i) => { const u = m.u; const c = this.paint && this.coats.has(i) && !this.tiled(m) ? { metal: u[4], rough: u[5] } : m.clean; t.data.set([u[0], u[1], u[2], c.metal, u[8], u[9], u[10], u[11], ...(Car.leafy(m) ? (m.cut ? [0.50, 0.55, 0.46] : [0.20, 0.27, 0.15]) : Car.through(m)), m.clear ? 1 : 0, c.rough, u[16], u[6], u[7]], at + i * 16); });
      const area = [0, 0, 0, 0]; this.mats.forEach((m) => { if (m.clear && !/lens|lamp|optic|light/i.test(m.name)) { const c = Car.through(m); for (let k = 0; k < 3; k++) area[k] += c[k] * m.area; area[3] += m.area; } }); this.pane = area[3] ? area.slice(0, 3).map((c) => Math.pow(c / area[3], 1.5)) : [0.8, 0.82, 0.8];
    }
    static runs(glb) { const r = []; for (const q of glb.groups) for (const p of q.prims) r.push(p.first, p.count, p.mat, glb.mats[p.mat].clear || Car.leafy(glb.mats[p.mat]) ? 1 : 0); return new Uint32Array(r); }
    // Leaves do not shut the light off: each one before a place dims it, so that
    // a crown gets darker towards its middle, but never black.
    static leafy(m) { return m.cut > 0 || !!(m.plant && m.plant.kind !== 'wood'); }

    // Where eyes are, for the view from each seat: as the file's own views say,
    // the same ones a game engine reads; for older files as the card says, or
    // found from the head rests.
    findSeats() {
      const f = this.entry.facts || {}, t = this.tree; let list = (f.seats || []).map((p) => p.slice(0, 3)); this.seats = []; this.dome = null; this.sitsIn = !!(f.eye || list.length || this.inRows);
      // The card may name more places to look from: a bridge, a deck.
      const more = (f.views && f.views.length ? f.views : this.glb.views || []).filter((v) => v.at).map((v) => ({ eye: v.at.slice(0, 3), name: v.n || v.name || 'Lookout', view: true, to: v.to ? V.sub(v.to, v.at) : null }));
      const box = this.inBox && (this.size[2] > 6.5 || this.size[0] > 2.8 || this.size[1] > 2.3) ? { lo: this.inBox.lo.map((x) => x + 0.02), hi: this.inBox.hi.map((x) => x - 0.02) } : null;
      const told = more.filter((v) => /^(Driver|Passenger|Rear seat|Third row|Row \d+)$/.test(v.name));
      if (told.length) {
        const z = told.map((s) => s.eye[2]); this.sitsIn = true; this.seats = [...told.map((s) => ({ ...s, view: false })), ...more.filter((v) => !told.includes(v))];
        this.cabin = box || { lo: [-this.size[0] / 2 + 0.16, 0.35, Math.min(...z) - 0.42], hi: [this.size[0] / 2 - 0.16, this.hi[1] - 0.02, Math.max(...z) + 0.85] }; this.roofLamp(told[0].eye); return;
      }
      if (more.length && !f.eye && !list.length) { this.sitsIn = true; this.seats = more; const e = more[0].eye; this.cabin = box || { lo: e.map((x) => x - 1), hi: e.map((x) => x + 1) }; if (box) this.roofLamp(e); return; }
      if (!this.sitsIn) { this.seats = [{ eye: [0, this.hi[1], this.mid[2]], name: 'On top' }]; this.cabin = { lo: [0, 0, 0], hi: [0, 0, 0] }; return; }
      if (f.eye) {
        // The card may give the seats themselves: then every eye is as far above its seat as the driver's.
        const near = list.reduce((b, p, i) => { const d = Math.hypot(p[0] - f.eye[0], p[2] - f.eye[2]); return d < b[0] ? [d, i] : b; }, [0.35, -1])[1];
        if (near >= 0) { const up = V.sub(f.eye, list[near]); list.splice(near, 1); if (up[1] > 0.3) list = list.map((p) => [p[0], Math.min(p[1] + up[1], this.hi[1] - 0.2), p[2] + up[2]]); }
        list.unshift(f.eye.slice(0, 3));
      }
      if (!list.length) {
        const height = (x, z) => { let y = this.hi[1] + 0.3; const roof = BV.cast(t, [x, y, z], [0, -1, 0], 9, true); if (!roof) return 0; y -= roof.t; if (y < this.hi[1] * 0.68) return y; const next = BV.cast(t, [x, y - 0.06, z], [0, -1, 0], 9, true); return next ? y - 0.06 - next.t : 0; };
        for (const x of [0.36, -0.36]) { let low = 9, peak = 0, pz = 0; for (let z = 0.7; z > this.lo[2] + 0.6; z -= 0.04) { const y = height(x, z), over = peak && (y < peak - 0.3 || pz - z > 0.2); if (!peak) { if (z < 0.45 && y > low + 0.42 && y < this.hi[1] - 0.12) { peak = y; pz = z; } else if (y > 0.2) low = Math.min(low, y); } else if (y > peak) { peak = y; pz = z; } else if (over) { if (!list.some((p) => p[0] === x && p[2] - pz < 0.8)) list.push([x, peak - 0.09, pz + 0.17]); low = Math.max(0.3, y); peak = 0; if (low > 0.8) break; } } }
        list.sort((a, b) => (Math.abs(b[2] - a[2]) > 0.25 ? b[2] - a[2] : b[0] - a[0]));
      }
      if (!list.length) list = [[0.36, Math.max(0.75, this.hi[1] - 0.30), -0.25]];
      const front = Math.max(...list.map((p) => p[2])); const first = list[0];
      this.seats = list.map((p, i) => ({ eye: p, name: i === 0 ? 'Driver' : (p[2] > front - 0.35 ? (Math.abs(p[0]) < 0.14 ? 'Middle seat' : 'Passenger') : Math.abs(p[0]) < 0.14 ? 'Back, middle' : p[0] > 0 ? 'Back, left' : 'Back, right') }));
      const back = Math.min(...list.map((p) => p[2])); this.cabin = box || { lo: [-this.size[0] / 2 + 0.16, 0.35, back - 0.42], hi: [this.size[0] / 2 - 0.16, this.hi[1] - 0.02, front + 0.85] };
      this.seats.push(...more);
      this.roofLamp(first);
    }
    // The lamp in the roof: over the front seats, where there is a roof.
    roofLamp(first) {
      const t = this.tree, z = first[2] + 0.06; for (const dz of [0, -0.15, 0.12, 0.3, 0.45, 0.6, -0.3, -0.5]) { const up = BV.cast(t, [0.02, first[1] - 0.05, z + dz], [0, 1, 0], 1.2); if (up && up.t > 0.08) { this.dome = [0, first[1] - 0.05 + up.t - 0.022, z + dz]; break; } }
      if (this.domeOn === undefined) this.domeOn = true;
    }
    // Lamps in the ceiling of a large room (an airliner's cabin, a bridge, a
    // crew's quarters): what shines white in there and looks down lights it.
    lampsIn() {
      this.ceil = []; if (!this.inBox || !(this.size[2] > 6.5 || this.size[0] > 2.8 || this.size[1] > 2.3)) return; const { idx, pos } = this.glb, some = []; let all = 0;
      for (const q of this.list) { const m = this.mats[q.mat], most = Math.max(...m.emit); if (!q.inside || !m.lit || m.screen || Math.min(...m.emit) < most * 0.3) continue;
        for (let i = q.first; i < q.first + q.count; i += 3) { const p = [0, 1, 2].map((k) => { const v = idx[i + k] * 3; return [pos[v], pos[v + 1], pos[v + 2]]; }), n = V.cross(V.sub(p[1], p[0]), V.sub(p[2], p[0])), s = V.len(n) / 2; if (s < 1e-7 || n[1] > -1.2 * s) continue; all += s; some.push({ p, s, c: m.emit.map((x) => x / most) }); } }
      const N = Math.min(120, Math.ceil(all * 60) + 12), r = BV.chance(5); let sum = 0, k = 0; if (all < 0.004) return;
      for (const q of some) { sum += q.s; while (k < N && sum >= ((k + 0.5) / N) * all) { k++; let u = r(), v = r(); if (u + v > 1) { u = 1 - u; v = 1 - v; } const p = V.add(q.p[0], V.add(V.mul(V.sub(q.p[1], q.p[0]), u), V.mul(V.sub(q.p[2], q.p[0]), v))); p[1] -= 0.006; this.ceil.push({ p, c: q.c.map((x) => x * Math.min(0.25, (4 * all) / N)) }); } }
      // As soft as they stand apart: no spots on what is close to one of them.
      for (const a of this.ceil) { let d = 1; for (const b of this.ceil) if (a !== b) d = Math.min(d, V.len(V.sub(a.p, b.p))); a.near = Math.max(0.012, Math.min(0.16, d * d * 0.5)); }
      if (this.domeOn === undefined) this.domeOn = true;
    }
    // How deep inside the cabin the eye is, 0 to 1.
    within(eye) {
      { const r = this.roomAt(eye); if (r) return r.deep(eye); }
      if (!this.inRows) return 0; const b = this.cabin; let d = 1e9; for (let k = 0; k < 3; k++) d = Math.min(d, eye[k] - b.lo[k] + (k ? 0.3 : 0.1), b.hi[k] - eye[k] + (k === 2 ? 0.5 : 0.1)); if (d <= 0) return 0; if (this.inAt && V.len(V.sub(this.inAt, eye)) < 1e-6) return this.in_;
      // Nothing but the vehicle all round: then this is its inside. Close to a window it fades.
      if (this.panes.length) { let miss = 0; d = 1; for (let i = 0; i < 26; i++) { const y = 1 - (2 * i + 1) / 26, r = Math.sqrt(1 - y * y), a = i * 2.39996, h = BV.cast(this.tree, eye, [r * Math.cos(a), y, r * Math.sin(a)], Math.max(3.5, 1.3 * Math.max(...V.sub(b.hi, b.lo))), true); if (!h) { if (++miss > 1) break; } else if (!this.matIn[h.mat]) d = Math.min(d, h.t); } d = miss > 1 ? 0 : Math.min(1, d / 0.09); } else d = Math.max(0, Math.min(1, d / 0.16));
      this.inAt = [...eye]; return (this.in_ = d * d * (3 - 2 * d));
    }
    // How light it is in front of each seat; `f` holds the finished light.
    get reads() { return this.flies || this.swims || this.size[1] > 1.9 ? [0, 1, 2] : [0, null, 2]; }
    meter(all) {
      const [a, c, b] = all, { idx, pos, nor } = this.glb; if (c) this.mend(all);
      if (!this.some) { const all = this.list.filter((q) => q.inside), n = all.reduce((s, q) => s + q.count, 0), step = Math.max(1, Math.floor(n / 9000)), out = []; let k = 0; for (const q of all) for (let i = 0; i < q.count; i++) if (k++ % step === 0) out.push(idx[q.first + i]); this.some = out; }
      for (const s of this.seats) {
        const sky = [0, 0, 0], room = [0, 0, 0]; let all = 1e-9;
        for (const v of this.some) { const d = [s.eye[0] - pos[v * 3], s.eye[1] - pos[v * 3 + 1], s.eye[2] - pos[v * 3 + 2]], l = Math.hypot(...d) + 1e-6, c = (d[0] * nor[v * 4] + d[1] * nor[v * 4 + 1] + d[2] * nor[v * 4 + 2]) / l / 32767; if (c < 0.05 || l > 1.9 || l < 0.25 || d[2] > 0.1) continue; const w = c / (l * l); all += w; for (let k = 0; k < 3; k++) { sky[k] += Math.min(a[v * 4 + k], 8) * w; room[k] += Math.min(b[v * 4 + k], 40) * w; } }
        s.sky = sky.map((x) => x / all); s.room = room.map((x) => x / all);
      }
    }

    // Where one part runs into another, its points inside there are black, and
    // the black would spread in patches over the faces that come out: they take
    // the light of the open points next to them. Shut lines stay as they are.
    mend(all) {
      const { idx, pos } = this.glb, sunk = all[1], far = 0.02 * Math.sqrt(this.big), some = new Map(), g = this.g, gl = g.gl;
      const long = (v, w) => Math.hypot(pos[v * 3] - pos[w * 3], pos[v * 3 + 1] - pos[w * 3 + 1], pos[v * 3 + 2] - pos[w * 3 + 2]);
      const see = (v, w, d) => {
        if (d < far || !(sunk[v * 4 + 3] > 0.4) || sunk[w * 4 + 3] > 0.25) return;
        let s = some.get(v); if (!s) some.set(v, (s = new Float64Array(13))); s[12] += 1 / d; for (let k = 0; k < 12; k++) s[k] += all[k >> 2][w * 4 + (k & 3)] / d;
      };
      for (const q of this.list) if (!q.inside) for (let i = q.first; i < q.first + q.count; i += 3) {
        const x = idx[i], y = idx[i + 1], z = idx[i + 2]; if (!(sunk[x * 4 + 3] > 0.4 || sunk[y * 4 + 3] > 0.4 || sunk[z * 4 + 3] > 0.4)) continue;
        // The longest side is the one across a quad.
        const a = long(x, y), b = long(y, z), c = long(z, x), most = Math.max(a, b, c);
        if (a < most) { see(x, y, a); see(y, x, a); } if (b < most) { see(y, z, b); see(z, y, b); } if (c < most) { see(z, x, c); see(x, z, c); }
      }
      if (!some.size) return;
      for (const [v, s] of some) for (let k = 0; k < 12; k++) all[k >> 2][v * 4 + (k & 3)] = (0.94 * s[k]) / s[12];
      gl.activeTexture(g.spare); [this.bake, this.lean, this.room].forEach((t, k) => { gl.bindTexture(gl.TEXTURE_2D, t); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1024, this.rows, gl.RGBA, gl.FLOAT, all[k]); });
    }

    // How much there is of each material, and which paint is the car's own.
    areas(glb) {
      const area = new Float64Array(this.mats.length), p = glb.pos, x = glb.idx;
      for (const q of this.list) for (let i = q.first; i < q.first + q.count; i += 3) {
        const a = x[i] * 3, b = x[i + 1] * 3, c = x[i + 2] * 3, ux = p[b] - p[a], uy = p[b + 1] - p[a + 1], uz = p[b + 2] - p[a + 2], vx = p[c] - p[a], vy = p[c + 1] - p[a + 1], vz = p[c + 2] - p[a + 2];
        area[q.mat] += Math.hypot(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx) / 2;
      }
      let best = -1; this.mats.forEach((m, i) => { m.area = area[i]; if (m.surface === SURFACE.paint && (best < 0 || area[i] > area[best])) best = i; });
      this.main = best;
      const m = this.mats[best], own = (q) => (q.paint ? q.paint.map((x, k) => x * q.base[k]) : q.base.slice(0, 3));
      // The same paint may be there several times, laid on with other scales.
      this.coats = new Set(m ? this.mats.map((q, i) => i).filter((i) => { const q = this.mats[i]; return i === best || (q.surface === SURFACE.paint && q.name === m.name && own(q).every((x, k) => Math.abs(x - own(m)[k]) < 2e-3)); }) : []);
      this.ownPaint = null; this.owns = () => { this.ownPaint = m ? { color: BV.hexOf(own(m)), flakes: m.flakes, flake: m.flake * 1000, rough: m.clean.rough, metal: m.clean.metal, coat: m.coat, coatRough: m.coatRough, pearl: 0 } : null; };
    }
    // Tiles are drawn in one colour and take another one wholly: they stay what
    // they are, joints and all, and no finish of a car goes on them.
    tiled(m) { return !!m.tBase && m.tBase.set === 1 && !!m.paint; }
    // The paint as chosen in the panel, or its own again (null).
    setPaint(p) {
      this.paint = p; if (!this.mats[this.main]) return; const bare = !!p && p.color !== this.ownPaint.color, c = p ? BV.hex(p.color) : null;
      for (const i of this.coats) {
        const m = this.mats[i], u = m.u; if (this.tiled(m)) { u.set(p ? [...c.map((x, k) => x / Math.max(m.paint[k], 0.002)), m.base[3]] : m.base, 0); continue; } const dirt = !!p && !!m.paint && !!m.tBase; u[39] = dirt ? 1 : 0;
        if (!p) { u.set(m.base, 0); u.set([m.metal, m.rough, m.coat, m.coatRough], 4); u[13] = m.flakes; u[14] = m.flake; u[20] = m.tBase ? m.tBase.set + 1 : 0; u[21] = m.tMR ? m.tMR.set + 1 : 0; continue; }
        u.set([...c, 1], 0); u.set([p.metal, p.rough, p.coat, p.coatRough], 4); u[13] = p.flakes; u[14] = p.flake / 1000; u[20] = (dirt || !bare) && m.tBase ? m.tBase.set + 1 : 0; u[21] = dirt && m.tMR ? m.tMR.set + 1 : 0;
      }
      const m = this.mats[this.main]; this.recoat(p && m.paint && m.tBase ? 2 : bare ? 1 : 0); if (!p) { this.pearl = [0, 0, 0, 0]; return; }
      // A pearl leans to the next colour round the wheel.
      const [r, g, b] = c; this.pearl = [Math.min(1, b * 0.7 + 0.25 + r * 0.2), Math.min(1, r * 0.35 + 0.12 + g * 0.2), Math.min(1, g * 0.6 + 0.35 + b * 0.3), this.tiled(m) ? 0 : p.pearl || 0];
    }

    // Rays and the light that goes from part to part learn of new paint too.
    // `how`: 0 its own picture, 1 none, 2 the dirt of it over another paint.
    recoat(how) {
      const g = this.g, gl = g.gl; if (how !== (this.how || 0)) { this.how = how; let px = this.tint; if (how) { px = px.slice(); const lin = Array.from({ length: 256 }, (_, i) => BV.toLinear(i / 255)), back = Uint8Array.from({ length: 1025 }, (_, i) => Math.round(BV.toShown(i / 1024) * 255)), was = this.mats.map((m) => (m.paint || [1, 1, 1]).map((x) => Math.max(x, 0.002))); for (let o = 0; o < px.length; o += 4) { const i = px[o + 3]; if (!this.coats.has(i)) continue; if (this.tiled(this.mats[i])) continue; const w = was[i]; px[o] = px[o + 1] = px[o + 2] = how === 1 ? 255 : back[Math.round(Math.min(1, lin[px[o]] / w[0], lin[px[o + 1]] / w[1], lin[px[o + 2]] / w[2]) * 1024)]; } } gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, this.tAlb); gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1024, this.rows, gl.RGBA, gl.UNSIGNED_BYTE, px); }
      this.coatN++; if (!this.tTree) return; this.table(); const t = this.tree, at = t.mats * 4; gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, this.tTree); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, t.mats / 2048, 2048, 1, gl.RGBA, gl.FLOAT, t.data.subarray(at, at + 8192)); this.stillOld = true;
    }

    // The tyres that stand on the ground now, for the dark line where they do.
    stands() {
      const a = new Float32Array(48), b = new Float32Array(48); let n = 0;
      for (const t of this.tyres) { if (n > 11) break; const c = M.at(t.q.anim, t.at), x = M.dir(t.q.anim, t.ax), l = Math.hypot(x[0], x[2]); if (c[1] - t.r - this.ground > 0.03 || l < 0.5) continue; const lip = Math.min(0.016, t.half * 0.45); a.set([c[0], c[2], t.half - lip, Math.sqrt(2 * t.r * 0.006)], n * 4); b.set([-x[2] / l, x[0] / l, t.r, lip], n * 4); n++; }
      return { uTyre: a, uTyreD: b };
    }

    // ---- wheels, and all else that moves
    pose() {
      // Twice when some point at others: those have to stand where they should first.
      for (let round = this.moves.some((m) => m.by === 'aim') ? 0 : 1; round < 2; round++) for (const m of this.moves) {
        if (m.by === 'aim') { this.point(m); continue; }
        if (m.lead) { const t = m.lead.table, v = m.lead.move.v; let k = t.findIndex((p) => p[0] >= v); if (k < 0) k = t.length; m.v = k === 0 ? t[0][1] : k === t.length ? t[k - 1][1] : t[k - 1][1] + (t[k][1] - t[k - 1][1]) * (v - t[k - 1][0]) / (t[k][0] - t[k - 1][0]); }
        if (m.by === 'steer') { const k = this.steer / (34 * RAD); m.v = k >= 0 ? k * m.hi : k * -m.lo; } else if (m.by === 'wheel') m.turns = (this.spin + (m.belt && !m.both ? m.belt.side * this.twist : 0)) / (2 * Math.PI * Math.max(0.01, m.reach));
        const v = m.kind === 'spin' ? m.turns * 2 * Math.PI : m.kind === 'turn' ? m.v * RAD : m.v, own = m.kind === 'slide' ? M.move(V.mul(m.axis, v)) : M.about(m.at, m.axis, v), up = m.up;
        m.anim = up ? M.mul(up.anim, own) : own; m.still = m.kind === 'spin' || m.by === 'steer' || !m.v ? (up ? up.still : null) : up && up.still ? M.mul(up.still, own) : own;
      }
      // The body rides on its springs: a little up and down, a little lean.
      const b = this.sway; if (b || this.swayed) { this.swayed = !!b; const m = b ? M.mul(M.move([0, b[0] + 0.35, 0]), M.mul(M.turnX(b[1]), M.move([0, -0.35, 0]))) : M.id(); this.tilt = b ? m : null; for (const q of this.groups) if (!q.wheel && !q.belt) q.anim = m; }
      if (this.moves.length) for (const q of this.groups) if (q.move && !q.wheel) q.anim = this.tilt && !q.belt ? M.mul(this.tilt, q.move.anim) : q.move.anim;
      for (const q of this.groups) if (q.wheel) q.anim = M.mul(M.move(q.at), M.mul(M.turnY(q.front ? this.steer : 0), M.mul(M.turnX(q.hub || (q.move && q.move.by === 'wheel') ? 0 : this.spin / Math.max(0.1, q.at[1])), M.move(V.mul(q.at, -1)))));
      if (this.moves.length) {
        for (const q of this.groups) if (q.wheel && q.move) q.anim = M.mul(q.move.anim, q.anim);
        const lo = [...this.rest.lo], hi = [...this.rest.hi]; for (const q of this.groups) if (q.box && q.box.lo[0] <= q.box.hi[0]) for (let i = 0; i < 8; i++) { const p = M.at(q.anim, [0, 1, 2].map((k) => (i >> k & 1 ? q.box.hi[k] : q.box.lo[k]))); for (let k = 0; k < 3; k++) { if (p[k] < lo[k]) lo[k] = p[k]; if (p[k] > hi[k]) hi[k] = p[k]; } } this.now = { lo, hi };
      }
      BV.Belt.pull(this);
    }
    // How far a wheel has turned from where its light was made, in rounds; null when it has not.
    turned(q) { const o = q.round; if (!o || !this.tRound) return null; const t = o.m ? o.m.turns : this.spin / Math.max(0.1, q.at[1]) / (2 * Math.PI), f = t - Math.floor(t); return f < 1e-4 || f > 0.9999 ? null : f; }
    // What light lies where round the axles, from the light of the corners.
    lightRounds() {
      if (!this.rounds.length) return; const g = this.g, gl = g.gl, h = 20 * this.rounds.length; if (!this.tRound) this.tRound = g.texture({ w: 48, h, format: 'RGBA16F', nearest: true });
      const sum = g.texture({ w: 48, h, format: g.adds ? 'RGBA32F' : 'RGBA16F', nearest: true }), f = g.target([sum]), to = g.target([this.tRound]); g.bind('tRound', null); g.into(f, 48, h); gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); g.bind('tBake', this.bake); const p = g.use(g.program(S.roundV, S.roundF), { uSize: [48, h] }); gl.bindVertexArray(this.all);
      for (const q of this.rounds) for (let k = 0; k < 2; k++) { g.put(p, { uHub: q.round.hub, uHubA: q.round.axle, uHubT: k }); for (const e of q.prims) gl.drawElements(gl.POINTS, e.count, gl.UNSIGNED_INT, e.first * 4); }
      gl.disable(gl.BLEND); g.into(to, 48, h); g.bind('tA', sum); g.use(g.program(S.fill, S.roundSoftF)); g.fill(); gl.deleteFramebuffer(f); gl.deleteFramebuffer(to); gl.deleteTexture(sum);
    }
    // One part to a new place: degrees or metres.
    // Turned about its own place until it points at where its end has gone.
    point(m) {
      const up = m.up; m.anim = up ? up.anim : M.id(); m.still = up ? up.still : null; if (!m.end) return;
      const end = m.to ? M.at(m.to.anim, m.end) : m.end, here = up ? M.at(M.inv(up.anim), end) : end, a = V.unit(V.sub(m.end, m.at)), b = V.unit(V.sub(here, m.at)), x = V.cross(a, b), l = V.len(x);
      if (l < 1e-6) return; const own = M.about(m.at, V.unit(x), Math.atan2(l, V.dot(a, b))); m.anim = M.mul(m.anim, own); m.still = up && up.still ? M.mul(up.still, own) : own;
    }
    // Where something that lies on a part is now; of a belt, on one of its links.
    stand(q, link) { return q.belt && link !== undefined ? M.mul(q.anim, q.belt.matrix(Math.min(q.belt.n - 1, link))) : q.anim; }
    set(m, v) { v = Math.max(m.lo, Math.min(m.hi, v)); if (v === m.v) return; m.v = v; this.poseN++; this.pose(); }
    // What the engine turns gathers speed and runs down. True while it turns.
    whirl(dt) {
      const e = this.wants.engine; let any = false; for (const m of this.moves) if (m.by === 'engine') { const to = e > 0.004 ? m.lo + (m.hi - m.lo) * e : 0; if (m.rate === to && !to) continue; m.rate += (to - m.rate) * (1 - Math.exp(-dt * (to ? 1.1 : 0.9))); if (Math.abs(to - m.rate) < 0.004 * Math.max(1, Math.abs(m.hi))) m.rate = to; m.turns = (m.turns + m.rate * dt) % 1; any = true; }
      if (any) { this.pose(); this.moved = true; } return any;
    }
    // The same for a photograph: where it is at one moment while the shutter is open.
    blur(k) { const e = this.wants.engine; let any = false; for (const m of this.moves) if (m.by === 'engine' && e > 0.004) { m.turns = (m.lo + (m.hi - m.lo) * e) * k / 50; any = true; } if (any) { this.pose(); this.moved = true; } }

    // ---- wear
    clearWear() {
      const g = this.g, gl = g.gl; g.into(this.fRaw, WEAR, WEAR); gl.colorMask(true, true, true, true); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
      this.own = []; this.dents(); this.dirty = true;
    }
    // `list`: {a, b, r, k, n, seed}; places as they stand now.
    mark(kind, list) {
      const g = this.g, gl = g.gl, n = { mud: 0, dust: 1, scratch: 2, dent: 3, wash: 4 }[kind];
      for (let from = 0; from < list.length; from += 16) {
        const some = list.slice(from, from + 16), A = new Float32Array(64), B = new Float32Array(64), N = new Float32Array(64);
        some.forEach((m, i) => { const b = m.b || m.a; A.set([...m.a, m.r], i * 4); B.set([...b, m.k], i * 4); N.set([...m.n, m.seed || 0], i * 4); });
        g.into(this.fRaw, WEAR, WEAR); gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.enable(gl.BLEND);
        gl.colorMask(n === 0 || n === 4, n === 1 || n === 4, n === 2, n === 3);
        gl.blendEquation(n === 4 ? gl.FUNC_REVERSE_SUBTRACT : n === 2 || n === 3 ? gl.MAX : gl.FUNC_ADD); gl.blendFunc(gl.ONE, gl.ONE);
        const p = g.use(g.program(S.markV, S.markF), { uCount: some.length, uKind: n, uA: A, uB: B, uN: N });
        gl.bindVertexArray(this.all); g.bind('tBelt', this.tBelt || g.black);
        for (const q of this.list) { const m = this.mats[q.mat]; if (!m.surface) continue; if (n > 1 && n < 4 && m.surface !== SURFACE.paint && (n === 3 || (m.surface !== SURFACE.metal && m.surface !== SURFACE.plastic))) continue; g.put(p, { uWear: m.wearUv, uBack: q.group.anim, uBelt: BV.Belt.told(q) }); gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4); }
        gl.colorMask(true, true, true, true); gl.blendEquation(gl.FUNC_ADD); gl.disable(gl.BLEND);
      }
      this.dirty = true;
    }
    // Mud and dust of the sliders become marks like any other.
    settle() {
      const l = this.level; if (l.mud < 0.002 && l.dust < 0.002) return;
      const g = this.g, gl = g.gl; g.into(this.fRaw, WEAR, WEAR); gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.enable(gl.BLEND); gl.blendEquation(gl.FUNC_ADD); gl.blendFunc(gl.ONE, gl.ONE); gl.colorMask(true, true, false, false);
      const p = g.use(g.program(S.settleV, S.settleF), { uLv: [l.mud, l.dust] }); gl.bindVertexArray(this.all);
      for (const q of this.list) { const m = this.mats[q.mat]; if (!m.surface || q.group.twin) continue; if (m.tex.tGuide) g.bind('tGuide', m.tex.tGuide); g.put(p, { uWear: m.wearUv, uM: m.u }); gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4); }
      gl.colorMask(true, true, true, true); gl.disable(gl.BLEND); l.mud = l.dust = 0; this.dirty = true;
    }
    // Hammer blows, and those the slider asks for, always at the same spots.
    dents() {
      const list = [...this.own], much = this.level.dents;
      if (much > 0) {
        if (!this.spots) {
          const r = BV.chance(23), glb = this.glb, m = this.main, size = this.big < 1 ? this.big : Math.sqrt(this.big); this.spots = [];
          const prims = this.list.filter((q) => q.mat === m && !q.group.wheel && !q.group.belt), all = prims.reduce((s, q) => s + q.count, 0);
          for (let i = 0; i < 400 && this.spots.length < 34 && all; i++) {
            let k = Math.floor(r() * all), q = prims[0]; for (q of prims) { if (k < q.count) break; k -= q.count; }
            const v = glb.idx[q.first + k], p = [0, 1, 2].map((c) => glb.pos[v * 3 + c]), n = V.unit([0, 1, 2].map((c) => glb.nor[v * 4 + c]));
            if (p[1] < 0.25 * size || n[1] < -0.3 || this.spots.some((s) => V.len(V.sub(s.p, p)) < 0.24 * size)) continue;
            const flat = Math.max(0, n[1]), big = size * (flat > 0.7 ? 0.035 + 0.04 * r() : 0.06 + 0.16 * r() * r());
            this.spots.push({ p, n: V.mul(n, -1), r: big, d: big * (0.10 + 0.09 * r()) });
          }
        }
        this.spots.forEach((s, i) => { const k = Math.min(1, Math.max(0, much * 1.6 - (i / this.spots.length) * 0.6)); if (k > 0) list.push({ ...s, d: s.d * k }); });
      }
      const use = list.slice(-64), t = new Float32Array(64 * 8);
      use.forEach((s, i) => { t.set([...s.p, s.r], i * 4); t.set([...s.n, s.d], 256 + i * 4); });
      const gl = this.g.gl; gl.activeTexture(this.g.spare); gl.bindTexture(gl.TEXTURE_2D, this.dentTex); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 64, 2, gl.RGBA, gl.FLOAT, t);
      this.dentN = use.length;
      // The map keeps them too, as the game does.
      this.g.into(this.fRaw, WEAR, WEAR); gl.colorMask(false, false, false, true); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT); gl.colorMask(true, true, true, true);
      if (use.length) this.mark('dent', use.map((s) => ({ a: s.p, r: s.r, k: Math.min(1, s.d / 0.06), n: V.mul(s.n, -1) })));
      this.dirty = true; this.moved = true;
    }
    refresh() {
      if (!this.dirty) return; this.dirty = false;
      const g = this.g, gl = g.gl; g.into(this.fWear, WEAR, WEAR); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND);
      g.bind('tWear', null); g.bind('tA', this.wearRaw); g.bind('tB', this.cover); g.use(g.program(S.fill, S.spreadF)); g.fill(); g.mips(this.wear);
    }

    // The lines of the wireframe, made when first asked for.
    wires() {
      if (this.wire) return this.wire;
      const g = this.g, { idx } = this.glb, { flags, quads } = BV.quadEdges(idx, this.list), rows = Math.ceil(idx.length / 2048), I = new Uint32Array(rows * 2048);
      for (let i = 0; i < idx.length; i++) I[i] = (idx[i] | (flags[(i / 3) | 0] << 29)) >>> 0;
      // Of a belt's corners also the number of their link.
      for (const p of this.list) if (p.group.belt) for (let i = p.first; i < p.first + p.count; i++) I[i] = (I[i] | (this.glb.nor[idx[i] * 4 + 3] << 21)) >>> 0;
      return (this.wire = { quads, idx: g.texture({ w: 2048, h: rows, data: I, format: 'R32UI' }) });
    }
    // Where every corner was made, also after parts have come to rest elsewhere.
    restPos() {
      if (!this.posed) return this.tPos; if (this.tRest) return this.tRest; const { pos } = this.glb, a = new Float32Array(this.rows * 4096); for (let i = 0; i < this.count; i++) for (let k = 0; k < 3; k++) a[i * 4 + k] = pos[i * 3 + k];
      return (this.tRest = this.g.texture({ w: 1024, h: this.rows, data: a, format: 'RGBA32F', nearest: true }));
    }
    // Its pictures have come: the first of it goes to the card, and what they tell.
    dress(glb) { this.tones(glb); this.owns(); for (const im of glb.images) if (im.tex) { if (im.first) this.g.sketch(im); } else if (!im.uses) im.close(); }
    // Are all its pictures on the card?
    get fed() { return this.pics.every((t) => t.fed); }
    // And as sharp as they get?
    get sharp() { return this.pics.every((t) => t.sharp); }
    free() {
      const gl = this.g.gl; this.gone = true; if (this.stop) this.stop(); for (const t of this.pics) t.gone = true; this.freeRooms();
      this.freeLamps(); for (const t of [...this.pics, this.tTree, this.tAlb, this.lean, this.room, this.wearRaw, this.wear, this.cover, this.dentTex, this.bake, this.floorE, this.hull, this.sun, this.wire && this.wire.idx, this.tBelt, this.tRound, this.tRest, this.tPos, this.tDir, this.tStart]) if (t) gl.deleteTexture(t); for (const f of [this.fSun, this.fFall]) if (f) gl.deleteFramebuffer(f); if (this.fall) gl.deleteTexture(this.fall); this.sun = this.fSun = this.fall = this.fFall = null;
      for (const b of this.buffers) gl.deleteBuffer(b); for (const v of [this.all, this.solid]) gl.deleteVertexArray(v);
      gl.deleteFramebuffer(this.fRaw); gl.deleteFramebuffer(this.fWear); this.g.forget();
    }
  }

  // ---- light on a vehicle, by rays (tree.js): from every side of the sky, from
  // the sun, off the floor, from the lamp in its roof, and off itself, twice.
  const TO_CLIP = new Float32Array([2, 0, 0, 0, 0, 2, 0, 0, 0, 0, 2, 0, -1, -1, -1, 1]);
  class Bake {
    // `quick`: with a part of the rays, for a first picture; the whole of it follows.
    constructor(g, car, place, quick = false) {
      Object.assign(this, { g, car, place, quick, key: car.litKey(place) + (quick ? '~' : ''), ground: car.groundIn(place) }); car.startsReady();
      const F = 512, gl = g.gl, T = (this.t = {}); this.size = F;
      for (const k of ['tE0', 'tM0', 'tX0', 'tR0', 'tE1', 'tM1', 'tR1', 'tSkinA', 'tSkinB']) T[k] = g.texture({ w: 1024, h: car.rows, format: 'RGBA16F', nearest: true });
      this.floor = g.texture({ w: F, h: F, format: 'RGBA16F', mips: true });
      this.f = { first: g.target([T.tE0, T.tM0, T.tX0]), room: g.target([T.tR0]), more: g.target([T.tE1, T.tM1, T.tR1]), skin: g.target([T.tSkinA, T.tSkinB]), floor: g.target([this.floor]) };
      gl.clearColor(0, 0, 0, 0); for (const k in this.f) { gl.bindFramebuffer(gl.FRAMEBUFFER, this.f[k]); gl.clear(gl.COLOR_BUFFER_BIT); }
      const more = 3.2 * car.big + 0.7 * (place.p.water ? 0 : car.lift), half = [car.size[0] / 2 + more, car.size[2] / 2 + more]; this.rect = [car.mid[0], car.mid[2], half[0], half[1]];
      const w = (this.work = place.lamps.map((l) => ({ ...l, kind: 0 })));
      if (place.p.sun) { const s = place.sun, u = V.unit(V.cross(s, [0, 1, 0])), v = V.cross(u, s), wide = Math.tan((place.p.sun.size * Math.PI) / 180); for (let i = 0; i < 12; i++) { const r = Math.sqrt((i + 0.5) / 12) * wide, a = i * 2.39996; w.push({ kind: 1, d: V.unit(V.add(s, V.add(V.mul(u, r * Math.cos(a)), V.mul(v, r * Math.sin(a))))), c: [1 / 12, 0, 0], w: 0 }); } }
      w.push({ kind: 3 }, ...place.below.map((l) => ({ ...l, kind: 2 }))); for (const q of car.panes) w.push({ kind: 4, ...q });
      if (car.dome) for (let i = 0; i < 48; i++) w.push({ kind: 5, d: V.add(car.dome, [(BV.halton(i + 1, 2) - 0.5) * 0.46, 0, (BV.halton(i + 1, 3) - 0.5) * 0.24]), c: [1 / 48, 0.80 / 48, 0.60 / 48] });
      for (const l of car.ceil || []) w.push({ kind: 5, d: l.p, c: l.c, near: l.near });
      // Off itself: every round sees what the one before has lit.
      for (const [n, turn, in_] of car.airy ? [[30, 0.3], [70, 1.7]] : [[40, 0.3], [150, 1.7], [130, 2.9, true]]) { if (!in_) w.push({ kind: 6 }); else if (!car.inRows) break; for (let i = 0; i < n; i++) { const y = 1 - (2 * i + 1) / n, r = Math.sqrt(1 - y * y), a = i * 2.39996323 + turn; w.push({ kind: 7, d: [r * Math.cos(a), y, r * Math.sin(a)], w: (4 * Math.PI) / n, in_ }); } }
      // On water: which places of its surface lie inside the hull.
      if (place.p.water) {
        const long = Math.max(car.size[0], car.size[2]), W = Math.max(64, Math.round((1024 * car.size[0]) / long)), H = Math.max(64, Math.round((1024 * car.size[2]) / long)); this.hullR = [car.mid[0], car.mid[2], car.size[0] / 2 + long * 0.004, car.size[2] / 2 + long * 0.004]; this.hull = g.texture({ w: W, h: H, format: 'R8' }); this.f.hull = g.target([this.hull]); gl.clear(gl.COLOR_BUFFER_BIT);
        for (let i = 0; i < 16; i++) { const a = ((i + 0.37) / 16) * 2 * Math.PI; w.unshift({ kind: 8, d: [Math.cos(a), 0, Math.sin(a)] }); }
      }
      if (quick) this.work = this.thin(w); this.at = 0; this.total = this.work.length;
    }
    // Every third ray of each kind, all of them together as bright as all were.
    thin(w) {
      const out = []; for (let i = 0; i < w.length; ) {
        let n = i; while (n < w.length && w[n].kind === w[i].kind && !w[n].in_ === !w[i].in_) n++; const all = w.slice(i, n); i = n; if (all.length < 9 || all[0].kind === 8) { out.push(...all); continue; }
        const some = all.filter((q, k) => k % 3 === 1), sum = (l, f) => l.reduce((s, q) => s + f(q), 0), by = (f) => { const a = sum(some, f); return a > 0 ? sum(all, f) / a : 1; }, k = [0, 1, 2].map((c) => (all[0].c ? by((q) => q.c[c]) : 1)), W = all[0].w ? by((q) => q.w) : 1;
        for (const q of some) out.push({ ...q, c: q.c && q.c.map((x, c) => x * k[c]), w: q.w && q.w * W });
      } return out;
    }
    // A smaller square of the same: middle and width, as the sun sees them.
    static square(m, q) { const kx = m.wide / q.wide, ky = m.high / q.wide, u = M.mul(new Float32Array([kx, 0, 0, 0, 0, ky, 0, 0, 0, 0, 1, 0, 0.5 - ((q.x - m.lo[0]) / m.wide) * kx, 0.5 - ((q.y - m.lo[1]) / m.high) * ky, 0, 1]), m.unit); return { unit: u, clip: M.mul(TO_CLIP, u), wide: q.wide }; }
    // From the light's side: a box round the car, zero to one.
    static matrix(d, lo, hi, more = 0, rim = 0.03) {
      const z = d, x = V.unit(V.cross(Math.abs(z[1]) < 0.95 ? [0, 1, 0] : [0, 0, 1], z)), y = V.cross(z, x), a = [1e9, 1e9, 1e9], b = [-1e9, -1e9, -1e9];
      for (let i = 0; i < 8; i++) { const p = [i & 1 ? hi[0] : lo[0], i & 2 ? hi[1] : lo[1], i & 4 ? hi[2] : lo[2]]; [x, y, z].forEach((e, k) => { const v = V.dot(e, p); a[k] = Math.min(a[k], v); b[k] = Math.max(b[k], v); }); }
      for (let k = 0; k < 3; k++) { a[k] -= rim; b[k] += rim; } a[2] -= more;
      const s = [1 / (b[0] - a[0]), 1 / (b[1] - a[1]), 1 / (b[2] - a[2])];
      const m = new Float32Array([x[0] * s[0], y[0] * s[1], -z[0] * s[2], 0, x[1] * s[0], y[1] * s[1], -z[1] * s[2], 0, x[2] * s[0], y[2] * s[1], -z[2] * s[2], 0, -a[0] * s[0], -a[1] * s[1], b[2] * s[2], 1]);
      return { unit: m, clip: M.mul(TO_CLIP, m), wide: b[0] - a[0], high: b[1] - a[1], deep: b[2] - a[2], lo: a, axes: [x, y, z] };
    }
    soften() { const g = this.g, gl = g.gl, was = this.floor, F = this.size, t = g.texture({ w: F, h: F, format: 'RGBA16F', mips: true }), fb = g.target([t]); gl.disable(gl.BLEND); g.bind('tA', was); g.into(fb, F, F); g.use(g.program(S.fill, S.softF)); g.fill(); gl.deleteFramebuffer(this.f.floor); gl.deleteTexture(was); g.forget(); this.floor = t; this.f.floor = fb; g.bind('tTree', this.car.tTree); }
    // `wait`: the page may stand still for it, for pictures without anyone looking.
    step(n, wait = false) {
      const { g, car, place, t, f } = this, gl = g.gl, F = this.size, p = place.p, h = car.rows;
      gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.blendFunc(gl.ONE, gl.ONE); g.bind('tTree', car.tTree);
      const at = { uTree: car.treeAt, uFloorR: this.rect, uGround: this.ground, uBig: car.big }, points = () => { g.bind('tPos', car.tPos); g.bind('tDir', car.tDir); g.bind('tStart', car.tStart || g.black); };
      const skin = () => { gl.disable(gl.BLEND); for (const k of ['tE0', 'tE1', 'tX0', 'tR0', 'tR1']) g.bind(k, t[k]); g.bind('tAlb', car.tAlb); g.into(f.skin, 1024, h); g.use(g.program(S.fill, S.skinF), { ...at, uSunC: place.sunC }); g.fill(); g.into(f.more, 1024, h); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT); };
      for (let i = 0; i < n && this.at < this.work.length; i++, this.at++) {
        const l = this.work[this.at];
        if (l.kind === 3) { if (car.flies) this.soften(); g.mips(this.floor); continue; } if (l.kind === 6) { skin(); continue; }
        gl.enable(gl.BLEND);
        if (l.kind === 8) { g.into(f.hull, this.hull.w, this.hull.h); g.use(g.program(S.fill, S.hullF), { ...at, uHullR: this.hullR, uD: l.d }); g.fill(); continue; }
        if (l.kind < 2) { g.into(f.floor, F, F); g.use(g.program(S.fill, S.bakeFloorF), { ...at, uD: l.d, uC: l.c, uOnlySun: l.kind, uLoose: car.flies && !l.kind ? Math.sqrt((l.w || 0) / Math.PI) : 0, uNth: this.at }); g.fill(); }
        points(); at.uTurn = (this.at * 5 + (this.at >> 3) * 3) & 7;
        if (l.kind < 3) { g.bind('tFloorE', l.kind === 2 ? this.floor : g.black); g.into(f.first, 1024, h); g.use(g.program(S.fill, S.bakeF), { ...at, uD: l.d, uC: l.c, uW: l.w, uKind: l.kind, uFloorA2: [...p.floor, p.n < 2 ? 0.45 : 1], uFloorE0: place.floorE0, uRim: place.rim, uSunC: place.sunC, uSunY: Math.max(0, place.sun[1]), uShut: !car.panes.length ? 0 : car.posed || car.seats.some((s) => s.view) ? 1 : 2 }); g.fill(); }
        else if (l.kind === 4) { g.bind('tEnv', place.cube, true); g.into(f.first, 1024, h); this.only(); g.use(g.program(S.fill, S.bakePaneF), { ...at, uD: l.p, uN: l.n, uC: l.T, uW: l.w, uFloorL: place.floorL }); g.fill(); gl.disable(gl.SCISSOR_TEST); }
        else if (l.kind === 5) { g.into(f.room, 1024, h); this.only(); g.use(g.program(S.fill, S.bakeRoomF), { ...at, uD: l.d, uC: l.c, uNear: l.near || 0.012 }); g.fill(); gl.disable(gl.SCISSOR_TEST); }
        else { g.bind('tSkinA', t.tSkinA); g.bind('tSkinB', t.tSkinB); g.into(f.more, 1024, h); if (l.in_) this.only(); g.use(g.program(S.fill, S.bounceF), { ...at, uD: l.d, uW: l.w * (l.in_ ? 0.46 : 1), uOnly: l.in_ ? 1 : 0, uMost: place.floorE0.map((c) => c * 0.12) }); g.fill(); if (l.in_) gl.disable(gl.SCISSOR_TEST); }
      }
      gl.disable(gl.BLEND);
      if (this.at < this.work.length) return false;
      if (this.sum) return this.end(wait);
      this.g.mips(this.floor);
      // All of it together, in the pictures the vehicle is drawn with.
      const T = () => g.texture({ w: 1024, h, format: 'RGBA16F', nearest: true }), out = [T(), T(), T()], fo = g.target(out);
      for (const k of ['tE0', 'tE1', 'tM0', 'tM1', 'tR0', 'tR1', 'tX0']) g.bind(k, t[k]); g.into(fo, 1024, h); g.use(g.program(S.fill, S.sumF)); g.fill();
      this.sum = { out, fo, asked: g.ask(fo, 1024, h, car.reads) }; return this.end(wait);
    }
    // The light goes to the vehicle once the page knows it too.
    end(wait) {
      const { car, place } = this, gl = this.g.gl, { out, fo, asked } = this.sum; if (!wait && !asked.ready) return false;
      for (const q of [car.bake, car.lean, car.room, car.floorE, this.hull && car.hull]) if (q) gl.deleteTexture(q);
      [car.bake, car.lean, car.room] = out; car.floorE = this.floor; car.floorR = this.rect; if (this.hull) { car.hull = this.hull; car.hullR = this.hullR; } car.litBy = this.key; for (const q of car.groups) q.was = q.stood; car.litGround = this.ground; car.meter(asked.take()); gl.deleteFramebuffer(fo); this.sum = null; car.lightRounds(); if (car.shineG !== this.ground) car.shineOn(this.rect, this.ground); car.points(place);
      this.free(true); return true;
    }
    // Only the rows that hold points of the cabin.
    only() { const gl = this.g.gl, r = this.car.inRows; if (r) { gl.enable(gl.SCISSOR_TEST); gl.scissor(0, r[0], 1024, r[1]); } }
    free(keep) { const gl = this.g.gl; if (this.sum) { for (const t of this.sum.out) gl.deleteTexture(t); gl.deleteFramebuffer(this.sum.fo); this.sum.asked.free(); this.sum = null; } for (const k in this.f) gl.deleteFramebuffer(this.f[k]); for (const k in this.t) gl.deleteTexture(this.t[k]); if (!keep) { gl.deleteTexture(this.floor); if (this.hull) gl.deleteTexture(this.hull); } this.g.forget(); }
  }

  // ---- one picture of one vehicle
  // BRIGHT: how much more open the picture is in a room with its lamps on.
  const NONE = new Float32Array(36), NOWHERE = [0, 0, 0, 0], BRIGHT = 11;
  const MODES = (BV.MODES = { full: 0, clay: 1, wire: 0, claywire: 1, normals: 4, uv: 5, sky: 6, edges: 7, mud: 8, wear: 9, zebra: 10 });
  BV.eyeOf = (cam) => V.add(cam.at, V.mul([Math.sin(cam.yaw) * Math.cos(cam.pitch), Math.sin(cam.pitch), Math.cos(cam.yaw) * Math.cos(cam.pitch)], cam.dist));
  class View {
    constructor(g, shared) { this.g = g; this.shared = shared; this.w = this.h = 0; this.n = this.m = 0; this.fm = [0, 0, 0, 0]; this.scale = 1; this.part = 0; this.blinks = false; this.near = []; this.most = 32; }
    fit(w, h) {
      if (w === this.w && h === this.h) return;
      const g = this.g, gl = g.gl; this.drop(); this.w = w; this.h = h;
      this.tex = []; this.fbo = []; this.rb = [];
      const T = (o) => { const t = g.texture(o); this.tex.push(t); return t; }, F = (...a) => { const f = g.target(...a); this.fbo.push(f); return f; };
      const c = g.renderbuffer(w, h, gl.RGBA16F, g.samples), d = g.renderbuffer(w, h, gl.DEPTH_COMPONENT24, g.samples); this.rb.push(c, d);
      this.ms = gl.createFramebuffer(); this.fbo.push(this.ms); gl.bindFramebuffer(gl.FRAMEBUFFER, this.ms); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, c); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, d);
      this.hdr = T({ w, h, format: 'RGBA16F' }); this.fHdr = F([this.hdr]); this.acc = T({ w, h, format: 'RGBA16F' }); this.fAcc = F([this.acc]);
      const mw = Math.max(2, w >> 1), mh = Math.max(2, h >> 1); this.mir = T({ w: mw, h: mh, format: 'RGBA16F', levels: Math.floor(Math.log2(Math.max(mw, mh))) + 1 });
      const md = T({ w: mw, h: mh, format: 'DEPTH' }); this.fMir = F([this.mir], md);
      this.depth = T({ w, h, format: 'DEPTH' }); this.fDepth = F([], this.depth);
      this.blooms = []; for (let i = 0, x = w >> 1, y = h >> 1; i < 6 && x > 7 && y > 7; i++, x >>= 1, y >>= 1) { const t = T({ w: x, h: y, format: 'R11' }); this.blooms.push({ t, f: F([t]), w: x, h: y }); }
      this.n = this.m = 0; this.fm = [0, 0, 0, 0]; this.accS = this.accW = this.accM = null; for (let i = 0; i < 4; i++) this['accF' + i] = null;
    }
    drop() { const gl = this.g.gl; if (!this.tex) return; for (const t of this.tex) gl.deleteTexture(t); for (const f of this.fbo) gl.deleteFramebuffer(f); for (const b of this.rb) gl.deleteRenderbuffer(b); this.tex = null; this.w = this.h = 0; this.g.forget(); }

    // `lens`: where on the lens this sample goes through (-1 to 1). What is as far
    // off as the middle of the vehicle's near side stays sharp.
    camera(cam, jitter, big = this.big || 1, lens = null) {
      let eye = BV.eyeOf(cam);
      const near = Math.max(0.012 * Math.min(1, big), Math.min(0.5 * big, cam.dist * 0.05)), far = cam.dist + 900 * big, a = this.w / this.h, k = this.scale;
      const j = jitter ? [(2 * jitter[0]) / (this.w * k), (2 * jitter[1]) / (this.h * k)] : [0, 0];
      const P = M.persp(cam.fov, a, near, far, (cam.sx || 0) + j[0], (cam.sy || 0) + j[1]); let at = cam.at;
      if (lens) { const to = V.unit(V.sub(cam.at, eye)), x = V.unit(V.cross(to, [0, 1, 0])), y = V.cross(x, to), sharp = cam.dist * 0.94, r = sharp * LENS_WIDE; at = V.add(eye, V.mul(to, sharp)); eye = V.add(eye, V.add(V.mul(x, lens[0] * r), V.mul(y, lens[1] * r))); }
      const L = M.look(eye, at, [0, 1, 0]);
      return { eye, vp: M.mul(P, L) };
    }

    // What one sees from close by gets maps of its own: rays from the eye tell how
    // far off things are, and where they lie as the sun sees them (`z` towards
    // it). Gives back squares, the smallest last: middle, width.
    closeUps(car, place, cam, whole) {
      const N = 14, R = 8, { eye, vp } = this.camera(cam, null), inv = M.inv(vp), [ax, ay, az] = whole.axes, B = car.big, h = this.h * this.scale, px = (2 * Math.tan(cam.fov / 2)) / h, low = car.ground, hits = [], b = car.now || car;
      for (let j = 0; j < R; j++) for (let i = 0; i < N; i++) {
        const p = M.at(inv, [((i + 0.5) / N) * 2 - 1, ((j + 0.5) / R) * 2 - 1, 0.5]), d = V.unit(V.sub(p, eye)), c = BV.cast(car.tree, eye, d); let t = c ? c.t : 0;
        // The ground counts where a shadow of the vehicle may fall.
        if (!c && d[1] < -1e-3 && eye[1] > low) { const g = (low - eye[1]) / d[1], q = V.add(eye, V.mul(d, g)); if (q[0] > b.lo[0] - 0.6 * B && q[0] < b.hi[0] + 0.6 * B && q[2] > b.lo[2] - 0.6 * B && q[2] < b.hi[2] + 0.6 * B) t = g; }
        if (t > 0) { const q = V.add(eye, V.mul(d, t)); hits.push({ t, x: V.dot(ax, q), y: V.dot(ay, q) }); }
      }
      const out = []; if (hits.length < 4) return out; hits.sort((p, q) => p.t - q.t); const near = hits[Math.floor(hits.length * 0.04)].t, far = hits[hits.length - 1].t, span = far / near, cell = 1.3 * Math.tan(cam.fov / 2) * (2 / R);
      let was = Math.max(whole.wide, whole.high);
      for (const part of span > 5 ? [0.72, 0.4] : [1]) {
        if (was / 2048 < 1.25 * near * px) break; const upto = near * Math.pow(span, part), lo = [1e9, 1e9], hi = [-1e9, -1e9]; let n = 0;
        for (const q of hits) { if (q.t > upto * 1.0001) break; const m = cell * q.t; lo[0] = Math.min(lo[0], q.x - m); hi[0] = Math.max(hi[0], q.x + m); lo[1] = Math.min(lo[1], q.y - m); hi[1] = Math.max(hi[1], q.y + m); n++; }
        const wide = Math.max(hi[0] - lo[0], hi[1] - lo[1], 0.4 * Math.min(B, 1)) * 1.22; if (n < 3 || wide > 0.66 * was) continue;
        out.push({ x: (lo[0] + hi[0]) / 2, y: (lo[1] + hi[1]) / 2, wide }); was = wide;
      }
      return out;
    }
    // The sun's shadow, when there is one and something has moved.
    sunMap(car, place, cam) {
      if (!place.p.sun) return { m: new Float32Array(48), s: new Float32Array(12), t: [1, 1, 1] };
      const b = car.now || car, lo = [...b.lo], hi = [...b.hi], B = car.big, SIZE = 2048; if (car.steer) { lo[0] -= 0.12; hi[0] += 0.12; }
      const m = Bake.matrix(place.sun, lo, hi, 16 * B + (1.5 * car.lift) / Math.max(0.1, place.sun[1]), 0.03 * B), g = this.g, gl = g.gl;
      // Looked for again when the eye has moved, but not at every step; kept
      // while it still fits.
      {
        const now = performance.now(), at = [cam.yaw, cam.pitch, cam.dist, cam.fov, ...cam.at, cam.sx || 0, cam.sy || 0, this.w, this.h, car.ground].join() + car.entry.id + place.key;
        if (this.nearAt !== at && (!this.moving || !(now - this.nearWhen < 90))) {
          this.nearAt = at; this.nearWhen = now; const want = this.closeUps(car, place, cam, m), old = this.nearOf === car && this.nearBy === place.key ? this.near : [];
          const fits = want.length === old.length && want.every((q, i) => { const o = old[i], room = (o.wide - q.wide) / 2; return q.wide > 0.6 * o.wide && Math.abs(q.x - o.x) <= room && Math.abs(q.y - o.y) <= room; });
          if (!fits) this.near = want.map((q) => { const wide = Math.pow(1.25, Math.ceil(Math.log(q.wide * 1.06) / Math.log(1.25))), k = wide / SIZE; return { x: Math.round(q.x / k) * k, y: Math.round(q.y / k) * k, wide }; }); this.nearOf = car; this.nearBy = place.key;
        }
      }
      const near = this.nearOf === car && this.nearBy === place.key ? this.near : [], rows = near.length ? 3 : car.sunRows || 1, key = car.entry.id + place.key + place.sun[0].toFixed(3) + car.steer + '/' + car.spin + '/' + car.twist + '/' + car.dentN + '/' + car.poseN + '/' + car.ground, fresh = car.sunKey !== key || car.moved || rows !== car.sunRows;
      if (rows !== car.sunRows) { if (car.sun) { gl.deleteTexture(car.sun); gl.deleteFramebuffer(car.fSun); g.forget(); } car.sun = g.texture({ w: SIZE, h: SIZE * rows, format: 'DEPTH' }); car.sun.shadow = true; car.fSun = g.target([], car.sun); car.sunRows = rows; }
      const maps = [m, ...near.map((q) => Bake.square(m, q))], nearKey = near.map((q) => [q.x, q.y, q.wide].join()).join('|'), todo = fresh ? maps.map((q, i) => i) : car.nearKey !== nearKey ? maps.map((q, i) => i).slice(1) : [];
      if (todo.length) {
        g.bind('tShade', null); g.bind('tShadeZ', null); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.disable(gl.CULL_FACE); gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(1.5, 2); gl.enable(gl.SCISSOR_TEST);
        g.bind('tDents', car.dentTex); g.bind('tBelt', car.tBelt || g.black); const p = g.use(g.program(S.depthV, S.none), { uSoft: car.dentN ? 1 : 0, uDentN: car.dentN }); gl.bindVertexArray(car.solid);
        for (const i of todo) { g.into(car.fSun, SIZE, SIZE, 0, SIZE * i); gl.scissor(0, SIZE * i, SIZE, SIZE); gl.clear(gl.DEPTH_BUFFER_BIT); g.put(p, { uVP: maps[i].clip }); for (const q of car.groups) { g.put(p, { uAnim: q.anim, uBelt: BV.Belt.told({ group: q }) }); gl.drawElements(gl.TRIANGLES, q.solid.count, gl.UNSIGNED_INT, q.solid.first * 4); } }
        // What is cut out of pictures throws the shadow of its leaves.
        if (car.groups.some((q) => q.cut)) { const c = g.use(g.program(S.depthCutV, S.depthCutF), { uSoft: 0, uDentN: 0 }); gl.bindVertexArray(car.all); for (const i of todo) { g.into(car.fSun, SIZE, SIZE, 0, SIZE * i); gl.scissor(0, SIZE * i, SIZE, SIZE); g.put(c, { uVP: maps[i].clip }); for (const q of car.groups) for (const r of q.cut || []) { const n = car.mats[r.mat]; g.bind('tBase', n.tex.tBase || g.white); g.put(c, { uAnim: q.anim, uBelt: BV.Belt.told({ group: q }), uCut: [n.cut, n.tBase ? n.tBase.set + 1 : 0, n.tBase ? n.tBase.scale : 1] }); gl.drawElements(gl.TRIANGLES, r.count, gl.UNSIGNED_INT, r.first * 4); } } }
        gl.disable(gl.SCISSOR_TEST); gl.disable(gl.POLYGON_OFFSET_FILL); car.sunKey = key; car.nearKey = nearKey; car.moved = false;
      }
      const all = new Float32Array(48), how = new Float32Array(12), tan = Math.tan(place.p.sun.size * RAD);
      maps.forEach((q, i) => { all.set(q.unit, i * 16); const t = q.wide / SIZE; how.set(i ? [(1.8 * t) / m.deep, Math.min(0.42 * B, 0.07 * q.wide) / q.wide, (m.deep * tan) / q.wide, 2.6 * t] : [(0.006 * B) / m.deep, (0.42 * B) / m.wide, (m.deep * tan) / m.wide, 0.010 * B], i * 4); });
      return { m: all, s: how, t: [maps.length, 1 / rows, m.wide / m.high] };
    }

    // Draws the car's pieces; `pass` 0 solid, 1 what glass lets through, 2 what it gives back.
    pieces(car, prog, pass, mode, roomy) {
      const g = this.g, gl = g.gl, room = roomy && car.tight && car.steer ? roomy() : null; gl.bindVertexArray(car.all); let group = null, now = prog, laid = null;
      for (const q of car.list) {
        const m = car.mats[q.mat], lies = this.looked && car.looks ? car.looks.get(q.mat) : null, look = lies && lies.on ? lies : null, clear = !look && m.clear && mode !== 1; if (clear !== pass > 0 || (m.clear && !clear && !look && this.sits)) continue;
        const by = look ? (look.glass ? this.lookedGlass : this.looked) : room && q.inside ? room : prog; if (by !== now) { now = by; group = null; laid = null; g.use(now); }
        if (look && look !== laid) { laid = look; look.bind(); if (look.glass) { g.bind('tTree', car.tTree); g.bind('tDirG', car.tDir); g.put(now, { uTree: car.treeAt }); } g.put(now, look.values(car.real || 1, car.hi[1] - car.lo[1], car.fine)); }
        if (q.group !== group) { group = q.group; const t = car.turned(group); g.put(now, { uAnim: group.anim, uWas: group.was || SAME, uHub: t === null ? NOWHERE : group.round.hub, uHubT: t || 0 }); if (t !== null) g.put(now, { uHubA: group.round.axle }); }
        for (const k in m.tex) if (m.tex[k] && (!look || k === 'tGuide')) g.bind(k, m.tex[k]);
        g.put(now, { uM: m.u, uSoft: car.dentN && (m.surface === 1 || m.surface === 2 || m.surface === 3) && !group.wheel && !group.belt ? 1 : 0, uBelt: BV.Belt.told(q), uPearl: car.pearl && car.coats.has(q.mat) ? car.pearl : [0, 0, 0, 0], uIn: q.inside ? 1 : 0, uTraced: q.lamp && mode === 0 && !this.low ? 1 : 0, uShineK: clear ? 0.1 : 1, uAxle: m.turned && (group.wheel || group.move) ? [...group.at, 1] : NOWHERE });
        if (clear) { gl.enable(gl.CULL_FACE); for (const side of [gl.FRONT, gl.BACK]) { gl.cullFace(side); gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4); } gl.cullFace(gl.BACK); } else {
          if (m.twoSided) gl.disable(gl.CULL_FACE); else { gl.enable(gl.CULL_FACE); gl.cullFace(gl.BACK); }
          gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4);
        }
      }
      if (now !== prog) g.use(prog);
      gl.disable(gl.CULL_FACE);
    }

    // Materials of the library that lie on some of its parts (matlook.js).
    looksNow(car, values, fs) {
      this.looked = this.lookedGlass = null; this.calm = car.sort === 'materials'; this.own = this.calm ? -0.72 : 0; if (!car.looks || !BV.Look) return; const g = this.g, all = [...new Set(car.looks.values())].filter((l) => (l.on = l.ready())); if (!all.length) return; for (const l of all) l.refresh(l.quick);
      BV.FRAMES.into(car); this.looked = null; this.lookedGlass = null; for (const l of all) { const k = l.glass ? 'lookedGlass' : 'looked'; if (!this[k]) this[k] = g.use(g.program(S.lookV, fs, l.defs()), values); } this.looked = this.looked || this.lookedGlass;
    }

    // One more sample of the picture. The first is shown at once; the rest
    // smooth its edges and shadows while nothing moves.
    // `part`: 0 all of it, 1 without the indicators' light, 2 that light alone,
    // 3 the same while it runs outwards, 4 to 7 the flashing lights of one beat
    // alone. Kept apart the picture stands still while they blink, and what they
    // light is drawn once, not at every flash.
    draw(car, place, cam, look, part = 0) {
      const blink = part > 1, beat = part - 4, count = part === 3 ? 0 : beat >= 0 ? this.fm[beat] : blink ? this.m : this.n, q = this.setting(car, place, cam, look, part, count), { g, gl, w, h, uv, sea, vp, eye, room, all, mode, wire, flat, values, shade, sky, above } = q;
      if (room && !blink && this.sits) { shade(); this.lookRound(car, place, room, values, g.program(S.carV, S.carF, all), sky); }
      const mirror = above && !flat && mode === 0 && place.p.gloss[1] > 0; if (mirror) this.mirrored(car, q);
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.ms); gl.viewport(0, 0, w, h); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); shade();
      // Water: the sky and the deep come first, then what stands in it, seen
      // through the surface that is laid over it.
      if (car.water && !flat) { gl.depthMask(false); sky(); if (above) this.under(q); gl.depthMask(true); }
      this.looksNow(car, values, S.lookF); const p = g.use(g.program(S.carV, S.carF, all), values); this.pieces(car, p, 0, mode, () => { const r = this.houses(car, all, values); g.use(p); return r; }); if (mode === 0) this.sparks(car, values, false);
      if (car.tight) g.warm(S.carV, S.carF, { ROOM: 1, ...sea });
      gl.depthMask(false);
      if (flat) {
        g.use(g.program(S.fill, 'out vec4 o;uniform vec3 uC;void main(){o=vec4(uC,1.);}'), { uC: look.mode === 'zebra' ? [0.10, 0.10, 0.105] : [0.0118, 0.0118, 0.0122] }); g.fill();
      } else { if (!car.water) sky(); if (above) this.ground(car, place, q, {}, mirror ? this.mir : g.black, mirror); }
      if (mode !== 1) {
        gl.enable(gl.BLEND); g.use(p, values);
        if (flat) { gl.disable(gl.BLEND); gl.depthMask(true); this.pieces(car, p, 1, mode); gl.depthMask(false); } else {
          for (const pass of [1, 2]) { g.put(p, { uPass: pass }); if (pass === 1) gl.blendFunc(gl.ZERO, gl.SRC_COLOR); else gl.blendFunc(gl.ONE, gl.ONE); this.pieces(car, p, pass, mode); }
          if (mode === 0) this.sparks(car, values, true);
        }
        gl.disable(gl.BLEND);
      }
      if (car.rains && !blink && !flat && mode === 0 && values.uRain[1] > 0.01) { const f = V.unit(V.sub(cam.at, eye)), r = V.unit(V.cross(f, [0, 1, 0])); BV.rainfall(g, values, { uAhead: f, uRight: r, uUp: V.cross(r, f), uLook: [w / h, Math.tan(cam.fov / 2), Math.max(9, Math.min(170, 1.2 * V.len(V.sub(cam.at, eye)))), h], uSH0: values.uSH.slice(0, 3) }); }
      if (wire && !blink) this.wire(car, vp, mode, w);
      gl.depthMask(true);
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.ms); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, this.fHdr); gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.COLOR_BUFFER_BIT, gl.NEAREST);
      if (mode === 0) this.air(car, place, vp, eye, w, h, part, count);
      // Into the running mean.
      const own = beat >= 0 ? 'accF' + beat : blink ? (part === 3 ? 'accW' : 'accS') : 'acc', fOwn = 'f' + own[0].toUpperCase() + own.slice(1); if (!this[own]) { this[own] = g.texture({ w: this.w, h: this.h, format: 'RGBA16F' }); this[fOwn] = g.target([this[own]]); this.tex.push(this[own]); this.fbo.push(this[fOwn]); }
      gl.disable(gl.DEPTH_TEST); g.into(this[fOwn], w, h); gl.enable(gl.BLEND); gl.blendColor(0, 0, 0, 1 / (count + 1)); gl.blendFunc(gl.CONSTANT_ALPHA, gl.ONE_MINUS_CONSTANT_ALPHA); if (!count) gl.disable(gl.BLEND);
      g.bind('tA', this.hdr); g.use(g.program(S.fill, S.accF), { uUv: uv }); g.fill(); gl.disable(gl.BLEND);
      if (part === 3) this.swept = true; else if (beat >= 0) this.fm[beat]++; else if (blink) this.m++; else this.n++; this.flat = flat; this.used = [w, h]; this.placeNow = place;
    }

    // All that a picture has to know before anything of it is drawn.
    setting(car, place, cam, look, part, count) {
      const g = this.g, gl = g.gl, k = this.scale, w = Math.round(this.w * k), h = Math.round(this.h * k), uv = [w / this.w, h / this.h], blink = part > 1, beat = part - 4;
      this.big = car.big; const sea = car.defs, W = this.shared.weather, wet = car.rains && W ? W.wet : 0; car.refresh(); car.burn(part); if (wet > 0) BV.fallMap(g, car, Bake.matrix);
      const sun = this.sunMap(car, place, cam), j = count ? [BV.halton(count, 2) - 0.5, BV.halton(count, 3) - 0.5] : null, way = count * 2.39996323, out = Math.sqrt((count % 32) / 32), { eye, vp } = this.camera(cam, j, undefined, count && look.mode === 'full' && !car.rooted ? [Math.cos(way) * out, Math.sin(way) * out] : null);
      this.vp = vp; this.eye = eye; const room = this.roomNow(car, eye, place), inn = this.inside(car, eye, place, room), all = room ? { HALL: 1, ...sea } : sea; this.most = room && inn.uInner[3] > 0 ? 96 : 32; this.sits = inn.uInner[3] > 0.5; // clay windows would shut out the view
      const mode = MODES[look.mode] || 0, wire = look.mode === 'wire' || look.mode === 'claywire', flat = mode >= 4;
      const pv = place.values(), l = car.level, to = V.sub(car.mid, eye); to[1] = Math.max(to[1] * 0.4, -0.02 * V.len(to));
      pv.uGlow = [...V.unit(to), place.p.glow || 0]; pv.uOff = count; Object.assign(pv, { uOutW: inn.uOutW, uBig: car.big, uGround: car.ground, uWater: car.water ? 1 : 0, uSea: SWALLOW, uUvM: uv, uFloorLod: Math.log2(1 + (car.water ? 0 : car.lift) * 30 / car.floorR[3]), uDrift: Math.min(1, Math.abs(car.ground - car.litGround) / (0.25 * (car.hi[1] - car.lo[1]))) }); if (car.water) Object.assign(pv, { uHullR: car.hullR, uBoxLo: [(car.now || car).lo[0], car.line, (car.now || car).lo[2]], uBoxHi: (car.now || car).hi, uTide: car.tide || 0, uPix: (h * 0.25) / Math.tan(cam.fov / 2) });
      const values = { ...pv, uVP: vp, uEye: eye, uSunM: sun.m, uSunS: sun.s, uSunT: sun.t, uFloorR: car.floorR, uSeed: count, uDentN: car.dentN, uMode: mode, uMirror: 1, uCheap: 0, uPass: 0, uLevel: [l.mud, l.dust, l.scratches, l.water], uMore: [car.wet, car.on.beam + 0.5 * car.on.high, 0, car.run], uDeep: count ? 5 : 3, uAll: [blink ? 0 : 1, part === 1 ? 0 : 1], ...car.lampValues(place, part), ...inn, ...(car.rains ? BV.rainValues(car, wet, W ? W.fall : 0, W ? W.t : 0) : null) };
      if (blink) { const near = values.uNear.slice(); for (let i = 0; i < 4; i++) if (beat >= 0 || car.sigNow[(i & 1) * 2] <= 0) near[i * 4 + 3] = 0; Object.assign(values, { uSH: NONE, uSunC: NONE.subarray(0, 3), uSunS: NONE.subarray(0, 12), uFloorE0: NONE.subarray(0, 3), uFill: NONE.subarray(0, 6), uShow: 0, uLampK: 0, uVolL: NOWHERE, uDome: [...inn.uDome.slice(0, 3), 0], uInner: [0, 0, 0, inn.uInner[3]], uMore: [car.wet, 0, 0, car.run], uNear: near }); }
      const common = () => {
        g.bind('tEnv', place.cube, true); g.bind('tShade', car.sun || g.white, false, car.sun ? g.shadow : null); g.bind('tShadeZ', car.sun || g.white, false, g.nearest); g.bind('tFloorE', blink ? g.black : car.floorE); g.bind('tBake', car.bake); g.bind('tLean', car.lean); g.bind('tRoom', car.room); g.bind('tTree', car.tTree); g.bind('tPts', car.tPts); g.bind('tBelt', car.tBelt || g.black); g.bind('tRound', car.tRound || g.black);
        g.bind('tWear', car.wear); g.bind('tDetail', this.shared.detail); g.bind('tSlope', this.shared.slope); g.bind('tDents', car.dentTex); g.bind('tPeel', this.shared.peel); if (car.water) g.bind('tHull', car.hull); if (car.rains) g.bind('tFall', car.fall || g.noShade, false, g.shadow); if (room) { g.bind('tVol', room.vol); if (room.seen) g.bind('tProbe', room.seen, true); }
      };
      if (!car.sun || car.rains) { if (!g.noShade) { g.noShade = g.texture({ w: 1, h: 1, format: 'DEPTH' }); const f = g.target([], g.noShade); g.into(f, 1, 1); gl.depthMask(true); gl.clear(gl.DEPTH_BUFFER_BIT); gl.deleteFramebuffer(f); } }
      const shade = () => { common(); if (!car.sun) { g.bind('tShade', g.noShade, false, g.shadow); g.bind('tShadeZ', g.noShade, false, g.nearest); } };
      gl.depthFunc(gl.LEQUAL); gl.disable(gl.BLEND); gl.clearColor(0, 0, 0, 0);
      const sky = (at = eye, how = vp) => { if (place.back) g.bind('tCube', place.back, true); if (!blink) { g.use(g.program(S.skyV, S.skyF, place.defs), { ...pv, uEye: at, uInv: M.inv(how) }); g.fill(); } };
      return { g, gl, w, h, uv, sea, blink, eye, vp, room, all, mode, wire, flat, values, shade, sky, above: eye[1] > car.ground + 0.001 };
    }
    // The vehicle upside down, for a floor or water that mirrors it.
    mirrored(car, { g, gl, w, h, sea, values, shade }) {
      g.bind('tMirror', null); g.into(this.fMir, Math.max(1, w >> 1), Math.max(1, h >> 1)); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); shade();
      const low = { ...values, uMirror: -1, uCheap: 1, uMode: 0 }; this.looksNow(car, low, S.lookMirrorF); const p = g.use(g.program(S.carV, S.mirrorF, sea), low); gl.frontFace(gl.CW); this.low = true; this.pieces(car, p, 0, 0); this.low = false; gl.frontFace(gl.CCW); g.mips(this.mir);
    }
    // Deep water, before anything stands in it.
    under({ g, gl, sea, values }) { g.use(g.program(S.floorV, S.deepF, sea), values); gl.bindVertexArray(g.empty); gl.drawArrays(gl.TRIANGLES, 0, 6); }
    // The program for a cabin whose tub gives way to a turned wheel.
    houses(car, all, values) { const g = this.g, h = car.house; return g.use(g.program(S.carV, S.carF, { ROOM: 1, ...all }), { ...values, uLock: [Math.sin(car.steer), Math.cos(car.steer), h.a, h.b], uHouse: [...h.at, h.r] }); }
    // The floor, the road or the water. `turned`: the vehicle upside down.
    ground(car, place, { g, gl, sea, blink, values }, defs, turned, mirror = turned !== g.black) {
      const road = place.p.n > 1 && !car.water ? this.shared.road : null; if (car.water) { g.bind('tWaves', this.shared.waves); gl.enable(gl.BLEND); gl.blendFuncSeparate(gl.ONE, gl.SRC_ALPHA, gl.ZERO, gl.ONE); gl.depthMask(true); }
      g.bind('tMirror', turned); g.bind('tShineF', car.floorS[0]); g.bind('tShineG', car.floorS[1]); if (road) { g.bind('tStones', road.stones); g.bind('tMacro', road.macro); if (place.defs.LAND) g.bind('tTurf', this.shared.turf); }
      // Floors and paving at the height of the ground lie on it.
      if (car.rooted) { gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(1, 6); }
      g.use(g.program(S.floorV, S.floorF, { ...defs, ...place.defs, ...sea }), { ...values, uView: [1 / this.w, 1 / this.h], ...car.thrown(place), ...(blink ? { uHead: NONE.subarray(0, 16) } : null), uMirrorOn: mirror ? 1 : 0, ...car.stands(), uRide: [...car.lane, car.pace || 0, car.heading], ...(place.defs.LAND ? car.yard() : null) }); gl.bindVertexArray(g.empty); gl.drawArrays(gl.TRIANGLES, 0, 6); if (car.rooted) gl.disable(gl.POLYGON_OFFSET_FILL); if (car.water) { gl.depthMask(false); gl.disable(gl.BLEND); }
    }

    wire(car, vp, mode, w) {
      const g = this.g, gl = g.gl, t = car.wires();
      if (mode !== 1) {
        // Only the outside: what lies behind the glass keeps its lines to itself.
        gl.colorMask(false, false, false, false); gl.depthMask(true); gl.disable(gl.BLEND); gl.enable(gl.CULL_FACE); gl.cullFace(gl.BACK); const q0 = g.use(g.program(S.depthV, S.none), { uVP: vp, uSoft: 0, uDentN: car.dentN }); gl.bindVertexArray(car.all);
        for (const q of car.list) if (car.mats[q.mat].clear) { g.put(q0, { uAnim: q.group.anim, uBelt: BV.Belt.told(q) }); gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4); }
        gl.colorMask(true, true, true, true); gl.depthMask(false);
      }
      gl.enable(gl.BLEND); gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ZERO, gl.ONE_MINUS_SRC_ALPHA); gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(-0.6, -2);
      g.bind('tIdx', t.idx); g.bind('tPos', car.restPos()); g.bind('tDents', car.dentTex); g.bind('tBelt', car.tBelt || g.black);
      const p = g.use(g.program(S.wireV, S.wireF), { uVP: vp, uLine: mode === 1 ? [0.010, 0.012, 0.015, 0.90] : [0.20, 0.92, 0.44, 0.80], uWide: Math.max(0.72, w / 2600), uDentN: car.dentN }); gl.bindVertexArray(g.empty);
      for (const q of car.list) { const m = car.mats[q.mat]; if (m.clear && mode === 1 && this.sits) continue; if (m.clear && mode !== 1) gl.enable(gl.CULL_FACE); else gl.disable(gl.CULL_FACE); g.put(p, { uAnim: q.group.anim, uSoft: car.dentN && m.surface > 0 && m.surface < 4 && !q.group.wheel && !q.group.belt ? 1 : 0, uBelt: BV.Belt.told(q) }); gl.drawArrays(gl.TRIANGLES, q.first, q.count); }
      gl.disable(gl.CULL_FACE); gl.disable(gl.POLYGON_OFFSET_FILL); gl.disable(gl.BLEND);
    }

    // From inside: the lamp in the roof is on, and the picture is exposed for
    // the cabin, not for what is outside.
    // While its light is not there yet, that of the room one comes from does.
    roomNow(car, eye, place) { const r = car.roomAt(eye) || (car.inRows && car.openHall()) || null, ok = (q) => q && q.ready && q.place === place && q.vol && this.halls(car); if (ok(r)) { this.hall = r; return r; } const was = this.hall; return r && was && was.car === car && ok(was) ? was : null; }
    // The programs for rooms, made while one still looks at the picture before.
    halls(car) { const d = { HALL: 1, ...car.defs }; return [...[d, ...(car.tight ? [{ ROOM: 1, ...d }] : [])].map((k) => [S.carV, S.carF, k]), [S.fill, S.roomLinkF], [S.fill, S.roomLampF], [S.fill, S.roomPaneF], [S.fill, S.roomF]].map((k) => this.g.ready(...k)).every(Boolean); }
    inside(car, eye, place, room) {
      const p = place.p, k = car.within(eye); this.exp = p.exp; const near = car.seats.reduce((a, b) => (V.len(V.sub(b.eye, eye)) < V.len(V.sub(a.eye, eye)) ? b : a)), uFill = [...near.sky.map((x) => x * 0.17), ...near.room.map((x) => x * 0.22)], off = { uDome: [...(car.dome || car.cabin.lo), 0], uInner: [0, 0, 0, 0], uPane: car.pane, uShow: 1, uLampK: car.domeOn ? 1 : 0, uWhite: [1, 1, 1], uOutW: [1, 1, 1], uFill, uCabLo: car.cabin.lo, uCabHi: car.cabin.hi }; if (!k) this.exp *= this.shaded(car, eye, place); if (!k) return room ? { ...off, ...this.through(car, place, room) } : off;
      const lum = (c) => c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722, s = near, sky = lum(s.sky), own = lum(s.room);
      if (room) return this.stand(car, eye, place, room, k, off);
      // Under a ceiling with lamps they are the light, however small the windows are.
      const over = (car.ceil || []).reduce((a, l) => { const d = V.len(V.sub(l.p, eye)); return l.p[1] > eye[1] && d < a[0] ? [d, l.p] : a; }, [3, null])[1], from = over || car.dome;
      const dome = car.domeOn && from && own > 1e-7 ? Math.max((p.dome || 0.55) * sky, over ? 0.4 / p.exp : 0) / own : 0, E = [0, 1, 2].map((c) => s.sky[c] + dome * s.room[c]);
      const seen = this.sights(car, s, place), open = (Math.PI * 1.3) / Math.max(lum(E), 1e-5) / p.exp, want = p.exp * Math.max(0.6, Math.min(30, open > 1 ? Math.pow(open, 1 - 0.9 * seen.lit) : open)); this.exp = p.exp * Math.pow(want / p.exp, k); this.dim = p.exp / this.exp;
      return { uWhite: this.balance(E, (E[0] < E[2] ? 0.7 : 0.3) * k), uLampK: car.domeOn ? this.dim : 0, uOutW: this.beyond([1, 1, 1], 0), uDome: [...(from || s.eye), dome], uInner: [...E.map((x) => (x * 0.10) / Math.PI), k], uPane: car.pane, uShow: this.dim, uFill, uCabLo: car.cabin.lo, uCabHi: car.cabin.hi };
    }

    // The eye takes what is outside darker than what is round it: a window is
    // bright, but one still sees what is behind it.
    beyond(E, much) { const f = Math.min(1, Math.pow(5 * Math.max(this.dim, 1e-4), 0.55)); return this.balance(E, much).map((x) => x * f); }
    // What one sees from a seat: how much of it is inside and lies in the sun.
    sights(car, s, place) {
      const as = place.key + car.litPose; if (s.sightAs === as) return s.sight; s.sightAs = as; const sun = place.p.sun ? place.sun : null, f = V.unit(s.to || [0, 0, 1]), r = V.unit(V.cross(f, [0, 1, 0])), u = V.cross(r, f), N = 220; let lit = 0, out = 0;
      for (let i = 1; i <= N; i++) { const d = V.unit(V.add(f, V.add(V.mul(r, 1.5 * (BV.halton(i, 2) - 0.5)), V.mul(u, 0.9 * (BV.halton(i, 3) - 0.5))))), h = BV.cast(car.tree, s.eye, d, 1e9, false); if (!h) out++; else if (sun && !BV.cast(car.tree, V.add(s.eye, V.mul(d, h.t * 0.9995)), sun, 1e9, false)) lit++; }
      return (s.sight = { lit: lit / N, out: out / N });
    }
    // A camera takes the colour of the light out of the picture: `much` 1 all of it.
    balance(E, much) { const w = [0.2126, 0.7152, 0.0722], l = Math.max(1e-9, E.reduce((a, x, c) => a + x * w[c], 0)); if (l < 1e-7) return [1, 1, 1]; const g = E.map((x) => Math.pow(Math.max(x / l, 0.05), -much)), even = E.reduce((a, x, c) => a + x * g[c] * w[c], 0) / l; return g.map((x) => x / Math.max(even, 1e-6)); }
    // At a seat in the open on something large the picture is taken as bright as
    // what one sees from there asks for: more of it shaded, up to 2.6 times.
    shaded(car, eye, place) {
      const s = car.seats.find((q) => V.len(V.sub(q.eye, eye)) < 0.6), as = place.key + car.litPose; if (!s || !place.p.open || !car.inRows || !car.roomy()) return 1;
      if (s.shadeAt !== as) {
        s.shadeAt = as; const t = car.tree, f = V.unit(s.to || [0, 0, 1]), r = V.unit(V.cross(f, [0, 1, 0])), u = V.cross(r, f), sun = place.p.open.grey ? null : place.sun; let sum = 0;
        for (let i = 0; i < 160; i++) { const d = V.unit(V.add(f, V.add(V.mul(r, 1.5 * (BV.halton(i + 1, 2) - 0.5)), V.mul(u, 0.9 * (BV.halton(i + 1, 3) - 0.5))))), h = BV.cast(t, s.eye, d, 1e9, true); let l = d[1] > 0 ? 1 : 0.7; if (h) { const p = V.add(s.eye, V.mul(d, h.t * 0.9995)); l = car.matIn[h.mat] ? 0.35 : sun && !BV.cast(t, p, sun) ? 0.8 : sun ? 0.10 : 0.45; } sum += Math.log(l); }
        s.shade = Math.max(1, Math.min(2.6, Math.pow(0.45 / Math.exp(sum / 160), 0.85)));
      }
      return s.shade;
    }
    // Seen from outside through its door: by day a dim hall, at night it glows.
    through(car, place, room) {
      const lum = (c) => c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722, p = place.p, dark = p.n === 4 || p.dark, lamps = room.isLit() ? (Math.PI * (dark ? 1.5 : 0.42)) / (this.exp * room.lamp) : 0, tone = room.colour.map((x) => Math.pow(x, dark ? 0.9 : 0.6));
      return { ...room.values, uVolL: [...tone.map((x) => (x * lamps) / lum(tone)), 1], uVolD: [1, 1, 1], uOutW: [1, 1, 1], uReach: Math.max(0.5, 1.9 * Math.max(...room.c)), uTree: car.treeAt, uProbe: [...room.eye, 0], uLampK: Math.min(lamps, 7 / p.exp) };
    }
    // In a room to stand in: its lamps burn as bright as it takes for a picture
    // that shows the room and still something of what is outside.
    stand(car, eye, place, room, k, off) {
      const lum = (c) => c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722, p = place.p, day = room.day, D = lum(day), grey = Math.PI * 1.08 * Math.max(0.85, Math.min(1.4, Math.pow(0.40 / Math.max(room.tint, 0.02), 0.45))), lamps = room.isLit() ? Math.max(0.5 * D, grey / ((p.inn || BRIGHT) * p.exp) - D) / room.lamp : 0, tone = room.colour.map((x) => Math.pow(x, 0.45)), L = tone.map((x) => (x * lamps) / lum(tone)), white = this.balance(day, 0.78), E = day.map((x, c) => x * white[c] + L[c] * room.lamp);
      const want = Math.max(p.exp * 0.6, Math.min(p.exp * (p.n === 4 || p.dark ? 9 : 36), grey / Math.max(lum(E), 1e-6))); this.exp = p.exp * Math.pow(want / p.exp, k); this.dim = p.exp / this.exp;
      return { ...off, ...room.values, uVolL: [...L, 1], uVolD: white, uOutW: this.beyond(day, 0.45 * k), uReach: Math.max(0.5, 1.9 * Math.max(...room.c)), uTree: car.treeAt, uProbe: [...room.eye, 6], uLampK: Math.min(lamps, 9 / this.exp), uShow: 1.3 / this.exp, uInner: [...E.map((x) => (x * 0.10) / Math.PI), k], uDome: [...eye, 0] };
    }

    // Indicators and flashing lights that burn now, in one picture.
    merge(turns, level, lit, uv) {
      const g = this.g, T = ['tB', 'tC', 'tE0', 'tE1'], k = [turns ? level : 0, 0, 0, 0, 0]; if (!this.accM) { this.accM = g.texture({ w: this.w, h: this.h, format: 'RGBA16F' }); this.fAccM = g.target([this.accM]); this.tex.push(this.accM); this.fbo.push(this.fAccM); }
      this.g.gl.disable(this.g.gl.DEPTH_TEST); this.g.gl.disable(this.g.gl.BLEND); g.into(this.fAccM, ...this.used); g.bind('tA', turns || g.black); T.forEach((n, i) => { const on = lit.includes(i); g.bind(n, on ? this['accF' + i] : g.black); k[i + 1] = on ? 1 : 0; });
      g.use(g.program(S.fill, S.mergeF), { uUv: uv, uK: k }); g.fill(); return this.accM;
    }
    // Glow, tone and grain, into `target` at a place.
    show(target, x, y, w, h) {
      const g = this.g, gl = g.gl, over = this.over, from = over ? over.t : this.acc, W = over ? over.w : this.w, H = over ? over.h : this.h, uv = over ? [1, 1] : [this.used[0] / W, this.used[1] / H], place = this.placeNow, turns = over || this.flat || !this.blinks ? null : this.swept ? this.accW : this.m ? this.accS : null, level = this.swept ? 1 : this.level ?? 1, lit = over || this.flat || !this.part ? [] : [0, 1, 2, 3].filter((i) => this.flashes >> i & 1 && this.fm[i]), also = lit.length ? this.merge(turns, level, lit, uv) : turns || g.black, uAlso = lit.length ? 1 : level; gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND);
      if (!this.flat) {
        let src = from, sw = W, sh = H;
        this.blooms.forEach((b, i) => { g.into(b.f, Math.ceil(b.w * uv[0]), Math.ceil(b.h * uv[1])); g.bind('tA', src); g.bind('tC', also); g.use(g.program(S.fill, S.downF), { uPx: [1 / sw, 1 / sh], uUv: uv, uFirst: i ? 0 : 1, uAlso }); g.fill(); src = b.t; sw = b.w; sh = b.h; });
        gl.enable(gl.BLEND); gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
        for (let i = this.blooms.length - 1; i > 0; i--) { const a = this.blooms[i], b = this.blooms[i - 1]; g.into(b.f, Math.ceil(b.w * uv[0]), Math.ceil(b.h * uv[1])); g.bind('tA', a.t); g.use(g.program(S.fill, S.upF), { uPx: [1 / a.w, 1 / a.h], uUv: uv, uK: 0.62 }); g.fill(); }
        gl.disable(gl.BLEND);
      }
      gl.bindFramebuffer(gl.FRAMEBUFFER, target); gl.viewport(x, y, w, h);
      g.bind('tA', from); g.bind('tB', this.blooms[0].t); g.bind('tC', also);
      g.use(g.program(S.fill, S.postF), { uUv: uv, uUvB: uv, uPx: [1 / W, 1 / H], uExp: this.exp * Math.pow(2, (this.ev || 0) + (this.own || 0)), uAlso, uLamp: place.p.lamp || [0.8, 0.3], uFlat: this.flat ? 1 : 0, uSharp: this.n > 6 ? 0.11 : 0, uSat: this.calm ? Math.min(place.p.sat, 1.05) : place.p.sat, uTone: BV.tone !== undefined ? BV.tone : place.p.tone || (this.calm ? -1.2 : 0), uAspect: [Math.min(1.6, w / h), 1] }); g.fill();
    }

    // What lies under a place on the screen (-1 to 1): in the car's space.
    pick(car, x, y) {
      const g = this.g, gl = g.gl; if (!this.vp) return null;
      if (!g.pick) { const a = g.texture({ w: 1, h: 1, format: 'RGBA32F', nearest: true }), b = g.texture({ w: 1, h: 1, format: 'RGBA32F', nearest: true }), d = g.texture({ w: 1, h: 1, format: 'DEPTH' }); g.pick = g.target([a, b], d); }
      const W = this.w * 0.5, H = this.h * 0.5, m = M.mul(new Float32Array([W, 0, 0, 0, 0, H, 0, 0, 0, 0, 1, 0, -x * W, -y * H, 0, 1]), this.vp);
      g.into(g.pick, 1, 1); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.disable(gl.BLEND); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); gl.disable(gl.CULL_FACE);
      g.bind('tBake', car.bake); g.bind('tDents', car.dentTex); g.bind('tBelt', car.tBelt || g.black); const p = g.use(g.program(S.pickV, S.pickF), { uVP: m, uMirror: 1, uDentN: car.dentN, uSoft: car.dentN ? 1 : 0 }); gl.bindVertexArray(car.all);
      for (const q of car.list) { g.put(p, { uAnim: q.group.anim, uId: q.id, uBelt: BV.Belt.told(q) }); gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4); }
      const a = new Float32Array(4), b = new Float32Array(4); gl.readBuffer(gl.COLOR_ATTACHMENT0); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, a); gl.readBuffer(gl.COLOR_ATTACHMENT1); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.FLOAT, b); gl.readBuffer(gl.COLOR_ATTACHMENT0);
      if (!a[3]) return null;
      const prim = car.list[Math.round(a[3]) - 1], rest = [a[0], a[1], a[2]], n = V.unit([b[0], b[1], b[2]]), link = prim.group.belt ? Math.round(b[3]) : undefined, to = car.stand(prim.group, link), w = M.at(to, rest);
      return { rest, p: w.slice(0, 3), n: V.unit(M.dir(to, n)), restN: n, prim, link, mat: car.mats[prim.mat] };
    }
  }
  Object.assign(BV, { Shared, Place, Car, Bake, View });
})();
