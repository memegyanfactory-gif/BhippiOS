// Numbers, matrices and small WebGL2 helpers. No libraries.
'use strict';
(() => {
  const BV = (window.BV = window.BV || {});

  const V = (BV.V = {
    add: (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]],
    sub: (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]],
    mul: (a, k) => [a[0] * k, a[1] * k, a[2] * k],
    dot: (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2],
    cross: (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]],
    len: (a) => Math.hypot(a[0], a[1], a[2]),
    unit: (a) => { const l = Math.hypot(a[0], a[1], a[2]) || 1; return [a[0] / l, a[1] / l, a[2] / l]; },
    mix: (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t],
  });

  // Four by four, column after column, as WebGL takes them.
  const M = (BV.M = {
    id: () => new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
    move: (p) => new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, p[0], p[1], p[2], 1]),
    // Lines and rows changed over: a turn the other way round.
    flip: (m) => new Float32Array([m[0], m[4], m[8], 0, m[1], m[5], m[9], 0, m[2], m[6], m[10], 0, 0, 0, 0, 1]),
    turnX: (a) => { const s = Math.sin(a), c = Math.cos(a); return new Float32Array([1, 0, 0, 0, 0, c, s, 0, 0, -s, c, 0, 0, 0, 0, 1]); },
    turnY: (a) => { const s = Math.sin(a), c = Math.cos(a); return new Float32Array([c, 0, -s, 0, 0, 1, 0, 0, s, 0, c, 0, 0, 0, 0, 1]); },
    // Turned by an angle about a way through a point.
    about(p, d, a) {
      const [x, y, z] = d, s = Math.sin(a), c = Math.cos(a), t = 1 - c, r = [t * x * x + c, t * x * y + s * z, t * x * z - s * y, t * x * y - s * z, t * y * y + c, t * y * z + s * x, t * x * z + s * y, t * y * z - s * x, t * z * z + c];
      return new Float32Array([r[0], r[1], r[2], 0, r[3], r[4], r[5], 0, r[6], r[7], r[8], 0, p[0] - r[0] * p[0] - r[3] * p[1] - r[6] * p[2], p[1] - r[1] * p[0] - r[4] * p[1] - r[7] * p[2], p[2] - r[2] * p[0] - r[5] * p[1] - r[8] * p[2], 1]);
    },
    mul(a, b) {
      const o = new Float32Array(16);
      for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
      return o;
    },
    // `sx`, `sy` shift the picture (in half screens), as a view camera does.
    persp(fov, aspect, n, f, sx = 0, sy = 0) {
      const t = 1 / Math.tan(fov / 2);
      return new Float32Array([t / aspect, 0, 0, 0, 0, t, 0, 0, -sx, -sy, (f + n) / (n - f), -1, 0, 0, (2 * f * n) / (n - f), 0]);
    },
    look(eye, at, up) {
      const z = V.unit(V.sub(eye, at)), x = V.unit(V.cross(up, z)), y = V.cross(z, x);
      return new Float32Array([x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0, -V.dot(x, eye), -V.dot(y, eye), -V.dot(z, eye), 1]);
    },
    inv(m) {
      const a = m, o = new Float32Array(16);
      const b0 = a[0] * a[5] - a[1] * a[4], b1 = a[0] * a[6] - a[2] * a[4], b2 = a[0] * a[7] - a[3] * a[4], b3 = a[1] * a[6] - a[2] * a[5];
      const b4 = a[1] * a[7] - a[3] * a[5], b5 = a[2] * a[7] - a[3] * a[6], b6 = a[8] * a[13] - a[9] * a[12], b7 = a[8] * a[14] - a[10] * a[12];
      const b8 = a[8] * a[15] - a[11] * a[12], b9 = a[9] * a[14] - a[10] * a[13], b10 = a[9] * a[15] - a[11] * a[13], b11 = a[10] * a[15] - a[11] * a[14];
      const d = 1 / (b0 * b11 - b1 * b10 + b2 * b9 + b3 * b8 - b4 * b7 + b5 * b6);
      o[0] = (a[5] * b11 - a[6] * b10 + a[7] * b9) * d; o[1] = (a[2] * b10 - a[1] * b11 - a[3] * b9) * d;
      o[2] = (a[13] * b5 - a[14] * b4 + a[15] * b3) * d; o[3] = (a[10] * b4 - a[9] * b5 - a[11] * b3) * d;
      o[4] = (a[6] * b8 - a[4] * b11 - a[7] * b7) * d; o[5] = (a[0] * b11 - a[2] * b8 + a[3] * b7) * d;
      o[6] = (a[14] * b2 - a[12] * b5 - a[15] * b1) * d; o[7] = (a[8] * b5 - a[10] * b2 + a[11] * b1) * d;
      o[8] = (a[4] * b10 - a[5] * b8 + a[7] * b6) * d; o[9] = (a[1] * b8 - a[0] * b10 - a[3] * b6) * d;
      o[10] = (a[12] * b4 - a[13] * b2 + a[15] * b0) * d; o[11] = (a[9] * b2 - a[8] * b4 - a[11] * b0) * d;
      o[12] = (a[5] * b7 - a[4] * b9 - a[6] * b6) * d; o[13] = (a[0] * b9 - a[1] * b7 + a[2] * b6) * d;
      o[14] = (a[13] * b1 - a[12] * b3 - a[14] * b0) * d; o[15] = (a[8] * b3 - a[9] * b1 + a[10] * b0) * d;
      return o;
    },
    at: (m, p) => {
      const w = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15];
      return [(m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12]) / w, (m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13]) / w, (m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14]) / w, w];
    },
    dir: (m, p) => [m[0] * p[0] + m[4] * p[1] + m[8] * p[2], m[1] * p[0] + m[5] * p[1] + m[9] * p[2], m[2] * p[0] + m[6] * p[1] + m[10] * p[2]],
  });

  BV.halton = (i, b) => { let f = 1, r = 0; while (i > 0) { f /= b; r += f * (i % b); i = Math.floor(i / b); } return r; };
  // The same row of chances for the same seed.
  BV.chance = (seed) => { let s = seed >>> 0 || 1; return () => { s = (s + 0x6d2b79f5) >>> 0; let t = s; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; }; };
  BV.toLinear = (c) => (c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4));
  BV.toShown = (c) => (c <= 0.0031308 ? c * 12.92 : 1.055 * Math.pow(c, 1 / 2.4) - 0.055);
  BV.hex = (s) => { const n = parseInt(s.replace('#', ''), 16); return [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((c) => BV.toLinear(c / 255)); };
  BV.hexOf = (c) => '#' + c.slice(0, 3).map((x) => Math.max(0, Math.min(255, Math.round(BV.toShown(x) * 255))).toString(16).padStart(2, '0')).join('');

  // ---- WebGL
  const HEAD = '#version 300 es\nprecision highp float;precision highp int;precision highp sampler2D;precision highp samplerCube;precision highp sampler3D;precision highp sampler2DShadow;precision highp usampler2D;\n';

  // Every picture has its own fixed unit, so nothing has to be told twice.
  const UNITS = { tBase: 0, tMR: 1, tNor: 2, tGuide: 3, tEmi: 4, tEnv: 5, tShade: 6, tShadeZ: 7, tFloorE: 8, tBake: 9, tWear: 10, tDetail: 11, tSlope: 12, tDents: 13, tPeel: 14, tMirror: 15, tA: 0, tB: 1, tC: 2, tPicA: 0, tPicB: 1, tPicC: 2, tCube: 2, tIdx: 1, tPos: 2, tDir: 3, tTree: 16, tSkinA: 17, tSkinB: 18, tLean: 19, tRoom: 20, tAlb: 21, tE0: 22, tE1: 23, tX0: 24, tR0: 25, tR1: 26, tM0: 27, tM1: 28, tPts: 30, tShineF: 16, tShineG: 17, tHull: 28, tWaves: 27, tL0: 22, tL1: 23, tL2: 24, tL3: 25, tL4: 26, tL5: 27, tAir: 0, tFoam: 1, tBelt: 18, tRound: 21, tPlan: 3, tStones: 22, tMacro: 23, tTurf: 24, tVol: 29, tStart: 29, tProbe: 12, tG0: 20, tG1: 21, tG2: 22, tG3: 23, tG4: 24, tG5: 25, tG6: 26, tOpen: 27, tVis: 0, tInst: 1, tParts: 2, tMats: 3, tTileC: 8, tTileR: 9, tTileN: 10, tPool: 11, tNearPool: 12, tHill: 13, tPaint: 14, tLamps: 0, tFall: 28, tWetA: 4, tWetB: 7, tMatA: 0, tMatB: 1, tMatC: 2, tMatN: 29, tDirG: 13 };

  class Gpu {
    constructor(canvas) {
      const gl = (this.gl = canvas.getContext('webgl2', { antialias: false, alpha: false, depth: false, stencil: false, powerPreference: 'high-performance' }));
      if (!gl) throw new Error('This browser has no WebGL 2.');
      if (!gl.getExtension('EXT_color_buffer_float')) throw new Error('This graphics card cannot draw into floating point pictures.');
      gl.getExtension('OES_texture_float_linear'); this.adds = !!gl.getExtension('EXT_float_blend');
      this.aniso = gl.getExtension('EXT_texture_filter_anisotropic'); this.flattest = this.aniso ? gl.getParameter(this.aniso.MAX_TEXTURE_MAX_ANISOTROPY_EXT) : 1;
      this.programs = new Map(); this.started = new Map(); gl.getExtension('KHR_parallel_shader_compile');
      this.empty = gl.createVertexArray(); this.queue = []; this.soon = []; this.flags = [];
      this.units = [];
      // Uploads have a unit of their own, so they never push out a picture in use.
      this.spare = gl.TEXTURE0 + gl.getParameter(gl.MAX_COMBINED_TEXTURE_IMAGE_UNITS) - 1;
      const s = (f, wrap, cmp) => {
        const o = gl.createSampler();
        gl.samplerParameteri(o, gl.TEXTURE_MIN_FILTER, f); gl.samplerParameteri(o, gl.TEXTURE_MAG_FILTER, f);
        gl.samplerParameteri(o, gl.TEXTURE_WRAP_S, wrap); gl.samplerParameteri(o, gl.TEXTURE_WRAP_T, wrap);
        if (cmp) { gl.samplerParameteri(o, gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE); gl.samplerParameteri(o, gl.TEXTURE_COMPARE_FUNC, gl.LEQUAL); }
        return o;
      };
      this.shadow = s(gl.LINEAR, gl.CLAMP_TO_EDGE, true);
      this.nearest = s(gl.NEAREST, gl.CLAMP_TO_EDGE, false);
      this.white = this.texture({ w: 1, h: 1, data: new Uint8Array([255, 255, 255, 255]) });
      this.black = this.texture({ w: 1, h: 1, data: new Uint8Array([0, 0, 0, 0]) });
      this.samples = Math.min(4, gl.getParameter(gl.MAX_SAMPLES)); this.later = gl.getExtension('KHR_parallel_shader_compile');
    }

    // Compiled once for each pair of sources and set of switches. `warm` only
    // starts it, for one that will be wanted soon: the card compiles meanwhile.
    warm(vs, fs, defs = {}) {
      const key = vs + '\u0001' + fs + '\u0001' + JSON.stringify(defs); if (this.programs.has(key) || this.started.has(key)) return;
      this.started.set(key, this.begin(vs, fs, defs));
    }
    begin(vs, fs, defs) {
      const gl = this.gl, top = HEAD + Object.entries(defs).map(([k, v]) => `#define ${k} ${v}\n`).join('');
      const make = (type, text) => { const s = gl.createShader(type); gl.shaderSource(s, top + text); gl.compileShader(s); return s; };
      const a = make(gl.VERTEX_SHADER, vs), b = make(gl.FRAGMENT_SHADER, fs), id = gl.createProgram();
      gl.attachShader(id, a); gl.attachShader(id, b); gl.linkProgram(id);
      return { a, b, id, top };
    }
    // Whether it is there without waiting; if not, it is on its way from now on.
    ready(vs, fs, defs = {}) {
      const key = vs + '\u0001' + fs + '\u0001' + JSON.stringify(defs); if (this.programs.has(key)) return true;
      if (!this.started.has(key)) this.started.set(key, this.begin(vs, fs, defs)); return !this.later || !!this.gl.getProgramParameter(this.started.get(key).id, this.later.COMPLETION_STATUS_KHR);
    }
    program(vs, fs, defs = {}) {
      const key = vs + '\u0001' + fs + '\u0001' + JSON.stringify(defs);
      let p = this.programs.get(key);
      if (p) return p;
      const gl = this.gl, { a, b, id, top } = this.started.get(key) || this.begin(vs, fs, defs); this.started.delete(key);
      if (!gl.getProgramParameter(id, gl.LINK_STATUS)) {
        for (const [s, text] of [[a, vs], [b, fs]]) {
          const log = gl.getShaderInfoLog(s);
          if (log && log.includes('ERROR')) {
            const lines = (top + text).split('\n');
            const near = [...log.matchAll(/ERROR: \d+:(\d+)/g)].slice(0, 6).map((m) => `${m[1]}: ${lines[m[1] - 1]}`).join('\n');
            throw new Error('Shader: ' + log + '\n' + near);
          }
        }
        throw new Error('Shader link: ' + gl.getProgramInfoLog(id));
      }
      gl.deleteShader(a); gl.deleteShader(b);
      p = { id, set: {} };
      gl.useProgram(id);
      const n = gl.getProgramParameter(id, gl.ACTIVE_UNIFORMS);
      for (let i = 0; i < n; i++) {
        const u = gl.getActiveUniform(id, i), name = u.name.replace('[0]', ''), at = gl.getUniformLocation(id, u.name);
        const many = u.size > 1;
        const f = {
          [gl.FLOAT]: many ? (v) => gl.uniform1fv(at, v) : (v) => gl.uniform1f(at, v),
          [gl.INT]: (v) => gl.uniform1i(at, v),
          [gl.BOOL]: (v) => gl.uniform1i(at, v ? 1 : 0),
          [gl.FLOAT_VEC2]: (v) => gl.uniform2fv(at, v),
          [gl.FLOAT_VEC3]: (v) => gl.uniform3fv(at, v),
          [gl.FLOAT_VEC4]: (v) => gl.uniform4fv(at, v),
          [gl.INT_VEC2]: (v) => gl.uniform2iv(at, v),
          [gl.FLOAT_MAT4]: (v) => gl.uniformMatrix4fv(at, false, v),
          [gl.FLOAT_MAT3]: (v) => gl.uniformMatrix3fv(at, false, v),
        }[u.type];
        if (f) p.set[name] = f;
        else { if (!(name in UNITS)) throw new Error('No unit for ' + name); gl.uniform1i(at, UNITS[name]); }
      }
      this.programs.set(key, p);
      return p;
    }
    use(p, values) {
      if (this.now !== p) { this.gl.useProgram(p.id); this.now = p; }
      if (values) this.put(p, values);
      return p;
    }
    put(p, values) { for (const k in values) { const f = p.set[k]; if (f) f(values[k]); } }

    bind(name, tex, cube = false, sampler = null) {
      const gl = this.gl, u = UNITS[name], was = this.units[u];
      if (was && was[0] === tex && was[1] === sampler) return;
      gl.activeTexture(gl.TEXTURE0 + u);
      gl.bindTexture(cube === 3 ? gl.TEXTURE_3D : cube === 2 ? gl.TEXTURE_2D_ARRAY : cube ? gl.TEXTURE_CUBE_MAP : gl.TEXTURE_2D, tex);
      gl.bindSampler(u, sampler);
      this.units[u] = [tex, sampler];
    }
    // After anything that touches textures by itself.
    forget() { this.units.length = 0; }

    // `flat`: how sharp it stays where one looks along it, 1 to 16.
    texture({ w, h, data = null, format = 'RGBA8', mips = false, wrap = false, nearest = false, levels = 0, flat = 8 }) {
      const gl = this.gl, t = gl.createTexture();
      const [inner, fmt, type] = {
        RGBA8: [gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE], SRGB: [gl.SRGB8_ALPHA8, gl.RGBA, gl.UNSIGNED_BYTE], R8: [gl.R8, gl.RED, gl.UNSIGNED_BYTE], RG8: [gl.RG8, gl.RG, gl.UNSIGNED_BYTE],
        RGBA16F: [gl.RGBA16F, gl.RGBA, gl.HALF_FLOAT], RGBA32F: [gl.RGBA32F, gl.RGBA, gl.FLOAT], R11: [gl.R11F_G11F_B10F, gl.RGB, gl.HALF_FLOAT], R16F: [gl.R16F, gl.RED, gl.HALF_FLOAT],
        R32UI: [gl.R32UI, gl.RED_INTEGER, gl.UNSIGNED_INT], R8UI: [gl.R8UI, gl.RED_INTEGER, gl.UNSIGNED_BYTE], DEPTH: [gl.DEPTH_COMPONENT24, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT],
      }[format];
      gl.activeTexture(this.spare); gl.bindTexture(gl.TEXTURE_2D, t);
      const n = levels || (mips ? Math.floor(Math.log2(Math.max(w, h))) + 1 : 1);
      gl.texStorage2D(gl.TEXTURE_2D, n, inner, w, h);
      if (data) {
        gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
        if (data.width !== undefined && !ArrayBuffer.isView(data)) gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, fmt, type, data);
        else gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w, h, fmt, data instanceof Float32Array ? gl.FLOAT : type, data);
        if (mips) gl.generateMipmap(gl.TEXTURE_2D);
      }
      const hard = nearest || format === 'R32UI' || format === 'R8UI' || format === 'DEPTH';
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, hard ? gl.NEAREST : gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, hard ? gl.NEAREST : n > 1 ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap ? gl.REPEAT : gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap ? gl.REPEAT : gl.CLAMP_TO_EDGE);
      if (mips && this.aniso && !hard) gl.texParameterf(gl.TEXTURE_2D, this.aniso.TEXTURE_MAX_ANISOTROPY_EXT, Math.min(flat, this.flattest));
      t.w = w; t.h = h; t.levels = n;
      return t;
    }
    // A picture that may come a little later: its place is there, the rest goes to
    // the card in strips, so that a heavy piece does not stop the page.
    post(im, srgb, flat) {
      const t = this.texture({ w: im.width, h: im.height, format: srgb ? 'SRGB' : 'RGBA8', mips: true, wrap: true, flat }); t.fed = t.sharp = false;
      if (im.tex) im.tex.push(t); else { im.uses = (im.uses || 0) + 1; this.soon.push({ t, im, level: 0, y: 0 }); } return t;
    }
    // One from the worker: at a quarter of its size at first, whole a little later.
    sketch(im) { for (const t of im.tex) this.soon.push({ t, px: im.first.px, level: im.first.level, y: 0 }); im.first = null; }
    sharpen(im, px) { im.px = px; im.left = im.tex.length; for (const t of im.tex) this.queue.push({ t, im, px, level: 0, y: 0 }); }
    // Sends of them what it can within so many milliseconds; true while there is
    // more. `all`: the whole ones too, not only the small ones.
    feed(most = Infinity, all = true) {
      const gl = this.gl, T = gl.TEXTURE_2D; if (!this.soon.length && !(all && this.queue.length)) return false; const from = performance.now(); gl.activeTexture(this.spare); gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
      for (const Q of all ? [this.soon, this.queue] : [this.soon]) while (Q.length && performance.now() - from < most) {
        const q = Q[0], { t, im, px, level } = q, w = t.w >> level, h = t.h >> level;
        if (!t.gone) {
          const n = most === Infinity ? h : Math.min(h - q.y, Math.max(16, Math.ceil(3e6 / (w * 4)))); gl.bindTexture(T, t);
          if (px) gl.texSubImage2D(T, level, 0, q.y, w, n, gl.RGBA, gl.UNSIGNED_BYTE, px, q.y * w * 4); else if (n === h) gl.texSubImage2D(T, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, im); else { gl.pixelStorei(gl.UNPACK_SKIP_ROWS, q.y); gl.texSubImage2D(T, 0, 0, q.y, w, n, gl.RGBA, gl.UNSIGNED_BYTE, im); gl.pixelStorei(gl.UNPACK_SKIP_ROWS, 0); }
          q.y += n; if (q.y < h) continue; gl.texParameteri(T, gl.TEXTURE_BASE_LEVEL, level); gl.generateMipmap(T); t.fed = true; if (!level) t.sharp = this.sharper = true;
        }
        Q.shift(); if (px) { if (im && !--im.left) { im.px = null; im.taken(); } } else if (!--im.uses) im.close();
      }
      return this.soon.length + (all ? this.queue.length : 0) > 0;
    }
    // The card works behind the page. A flag after each lot of work, and how many
    // of them it has not reached: more than two and the page would wait for it.
    flag() { const gl = this.gl; this.flags.push(gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)); gl.flush(); }
    behind() { const gl = this.gl, F = this.flags; while (F.length && gl.getSyncParameter(F[0], gl.SYNC_STATUS) === gl.SIGNALED) gl.deleteSync(F.shift()); return F.length; }
    // What some pictures hold, for the page, without waiting: `ready` once it is
    // there, `take` then gives it. `at`: which outputs of the frame, null for none.
    ask(f, w, h, at) {
      const gl = this.gl, size = w * h * 16, some = at.filter((k) => k !== null), b = gl.createBuffer(); gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.bindBuffer(gl.PIXEL_PACK_BUFFER, b); gl.bufferData(gl.PIXEL_PACK_BUFFER, size * some.length, gl.STREAM_READ);
      some.forEach((k, i) => { gl.readBuffer(gl.COLOR_ATTACHMENT0 + k); gl.readPixels(0, 0, w, h, gl.RGBA, gl.FLOAT, i * size); }); gl.readBuffer(gl.COLOR_ATTACHMENT0); gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null); const s = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0); gl.flush();
      return {
        get ready() { return gl.getSyncParameter(s, gl.SYNC_STATUS) === gl.SIGNALED; },
        take() { const all = new Float32Array((size / 4) * some.length); gl.bindBuffer(gl.PIXEL_PACK_BUFFER, b); gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, all); gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null); this.free(); let i = 0; return at.map((k) => (k === null ? null : all.subarray((size / 4) * i, (size / 4) * ++i))); },
        free() { gl.deleteBuffer(b); gl.deleteSync(s); },
      };
    }
    mips(t, cube = false) {
      const gl = this.gl, to = cube ? gl.TEXTURE_CUBE_MAP : gl.TEXTURE_2D;
      gl.activeTexture(this.spare); gl.bindTexture(to, t); gl.generateMipmap(to);
    }
    target(colors, depth = null, level = 0) {
      const gl = this.gl, f = gl.createFramebuffer();
      gl.bindFramebuffer(gl.FRAMEBUFFER, f);
      colors.forEach((c, i) => gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + i, gl.TEXTURE_2D, c, level));
      if (depth) {
        if (depth.isBuffer) gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depth);
        else gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, depth, 0);
      }
      gl.drawBuffers(colors.length ? colors.map((_, i) => gl.COLOR_ATTACHMENT0 + i) : [gl.NONE]);
      const ok = gl.checkFramebufferStatus(gl.FRAMEBUFFER);
      if (ok !== gl.FRAMEBUFFER_COMPLETE) throw new Error('A drawing target is not complete: ' + ok.toString(16));
      return f;
    }
    renderbuffer(w, h, format, samples) {
      const gl = this.gl, b = gl.createRenderbuffer();
      gl.bindRenderbuffer(gl.RENDERBUFFER, b);
      gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, format, w, h);
      b.isBuffer = true;
      return b;
    }
    // One triangle over the whole target.
    fill() { const gl = this.gl; gl.bindVertexArray(this.empty); gl.drawArrays(gl.TRIANGLES, 0, 3); }
    into(f, w, h, x = 0, y = 0) { const gl = this.gl; gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.viewport(x, y, w, h); }
  }
  BV.Gpu = Gpu;
})();
