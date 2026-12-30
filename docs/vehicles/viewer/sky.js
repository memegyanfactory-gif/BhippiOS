// The open air: how the sky takes its colour from air, haze and ozone, and what
// stands round the place where the vehicles are looked at.
'use strict';
(() => {
  const BV = window.BV, { V, S } = BV;

  // Lengths in metres; how much of red, green and blue a metre of air at the
  // ground scatters, and what ozone swallows high up.
  const LAND = 6.36e6, EDGE = 6.46e6, AIR = [5.802e-6, 13.558e-6, 33.1e-6], OZONE = [0.65e-6, 1.881e-6, 0.085e-6];
  const COLS = 32, ROWS = 64;

  // The sky for a sun that stands `up` degrees high, as one picture: across,
  // how far one looks away from the sun; down, how high (finer near the
  // horizon). The upper half is what air sends, the lower half what haze sends
  // before its own way to scatter is counted in.
  const skies = new Map();
  BV.air = (up, haze) => { const k = up + ' ' + haze; if (!skies.has(k)) skies.set(k, make(up, haze)); return skies.get(k); };
  // The same worked out beside the page, for a place that is wanted soon.
  BV.airSoon = async (up, haze) => { const k = up + ' ' + haze; if (skies.has(k)) return; const p = BV.hand('air', { up, haze }); if (p) try { const a = await p; if (!skies.has(k)) skies.set(k, a); } catch (e) { /* then it is made when it is needed */ } };
  const make = (up, haze, ground = 0.22) => {
    const HZ = 3.996e-6 * haze, HA = 0.444e-6 * haze, sinUp = Math.sin((up * Math.PI) / 180), cosUp = Math.cos((up * Math.PI) / 180);
    const thick = (h) => [Math.exp(-h / 8000), Math.exp(-h / 1200), Math.max(0, 1 - Math.abs(h - 25000) / 15000)];
    const lost = (t, c) => AIR[c] * t[0] + (HZ + HA) * t[1] + OZONE[c] * t[2];
    const out = (r, m) => -r * m + Math.sqrt(Math.max(0, r * r * (m * m - 1) + EDGE * EDGE)), hits = (r, m) => m < 0 && r * r * (m * m - 1) + LAND * LAND > 0;
    // How much light comes through from the edge of the air to a height.
    const H = 22, U = 72, tab = new Float32Array(H * U * 3);
    for (let i = 0; i < H; i++) for (let j = 0; j < U; j++) {
      const r = LAND + 1e5 * Math.pow(i / (H - 1), 3) + 1, m = -0.2 + 1.2 * Math.pow(j / (U - 1), 1.8), o = (i * U + j) * 3;
      if (hits(r, m)) continue;
      const long = out(r, m), sum = [0, 0, 0], N = 40;
      for (let k = 0; k < N; k++) { const a = ((k + 0.5) / N) ** 2 * long, d = (((k + 1) / N) ** 2 - (k / N) ** 2) * long, t = thick(Math.sqrt(r * r + a * a + 2 * r * a * m) - LAND); for (let c = 0; c < 3; c++) sum[c] += lost(t, c) * d; }
      for (let c = 0; c < 3; c++) tab[o + c] = Math.exp(-sum[c]);
    }
    const through = (h, m) => {
      const y = Math.cbrt(Math.max(0, Math.min(1, h / 1e5))) * (H - 1), x = Math.pow(Math.max(0, Math.min(1, (m + 0.2) / 1.2)), 1 / 1.8) * (U - 1), i = Math.min(H - 2, y | 0), j = Math.min(U - 2, x | 0), a = y - i, b = x - j, o = (i * U + j) * 3;
      return [0, 1, 2].map((c) => (tab[o + c] * (1 - b) + tab[o + 3 + c] * b) * (1 - a) + (tab[o + U * 3 + c] * (1 - b) + tab[o + U * 3 + 3 + c] * b) * a);
    };
    // Light that was scattered more than once, by height.
    const many = Array.from({ length: 10 }, (_, i) => {
      const r = LAND + 100 + 4e4 * (i / 9) ** 2, two = [0, 0, 0], more = [0, 0, 0], K = 64;
      for (let k = 0; k < K; k++) {
        const y = 1 - (2 * (k + 0.5)) / K, a = k * 2.39996323, q = Math.sqrt(1 - y * y), d = [q * Math.cos(a), y, q * Math.sin(a)], down = hits(r, y), long = down ? -r * y - Math.sqrt(Math.max(0, r * r * (y * y - 1) + LAND * LAND)) : out(r, y), T = [1, 1, 1], N = 20;
        for (let n = 0; n < N; n++) {
          const s = ((n + 0.5) / N) ** 2 * long, ds = (((n + 1) / N) ** 2 - (n / N) ** 2) * long, p = [d[0] * s, r + d[1] * s, d[2] * s], R = V.len(p), h = R - LAND, t = thick(h), sun = through(h, (p[0] * cosUp + p[1] * sinUp) / R);
          for (let c = 0; c < 3; c++) { const sc = AIR[c] * t[0] + HZ * t[1], e = lost(t, c), k1 = Math.exp(-e * ds), f = (T[c] * sc * (1 - k1)) / Math.max(e, 1e-12); two[c] += (f * sun[c]) / (4 * Math.PI) / K; more[c] += f / K; T[c] *= k1; }
        }
        if (down) { const sun = through(0, sinUp); for (let c = 0; c < 3; c++) two[c] += (T[c] * sun[c] * Math.max(0, sinUp) * ground) / Math.PI / K; }
      }
      return two.map((x, c) => x / (1 - more[c]));
    });
    const again = (h) => { const y = Math.min(8.999, Math.sqrt(Math.max(0, h - 100) / 4e4) * 9), i = y | 0, a = y - i; return many[i].map((x, c) => x * (1 - a) + many[i + 1][c] * a); };
    const data = new Float32Array(COLS * ROWS * 2 * 4);
    for (let y = 0; y < ROWS; y++) for (let x = 0; x < COLS; x++) {
      const e = 0.5 * Math.PI * (y / (ROWS - 1)) ** 2, a = (Math.PI * x) / (COLS - 1), d = [Math.cos(e) * Math.cos(a), Math.sin(e), Math.cos(e) * Math.sin(a)], r = LAND + 60, long = out(r, d[1]), T = [1, 1, 1], L = [0, 0, 0], M = [0, 0, 0], N = 32, cs = d[0] * cosUp + d[1] * sinUp, ray = (3 / (16 * Math.PI)) * (1 + cs * cs);
      for (let n = 0; n < N; n++) {
        const s = ((n + 0.5) / N) ** 2 * long, ds = (((n + 1) / N) ** 2 - (n / N) ** 2) * long, p = [d[0] * s, r + d[1] * s, d[2] * s], R = V.len(p), h = R - LAND, t = thick(h), sun = through(h, (p[0] * cosUp + p[1] * sinUp) / R), g = again(h);
        for (let c = 0; c < 3; c++) { const e1 = lost(t, c), k1 = Math.exp(-e1 * ds), f = (T[c] * (1 - k1)) / Math.max(e1, 1e-12); L[c] += f * (AIR[c] * t[0] * ray * sun[c] + (AIR[c] * t[0] + HZ * t[1]) * g[c]); M[c] += f * HZ * t[1] * sun[c]; T[c] *= k1; }
      }
      for (let c = 0; c < 3; c++) { data[(y * COLS + x) * 4 + c] = L[c]; data[((y + ROWS) * COLS + x) * 4 + c] = M[c]; }
    }
    return { data, w: COLS, h: ROWS * 2, sun: through(0, sinUp) };
  };

  // The sky half an hour after the sun has gone, in the same measure: warm where
  // it went down, blue overhead and on the other side.
  BV.dusk = () => {
    const data = new Float32Array(COLS * ROWS * 2 * 4), soft = (x) => { x = Math.max(0, Math.min(1, x)); return x * x * (3 - 2 * x); }, far = [[0.150, 0.170, 0.260], [0.118, 0.160, 0.285], [0.052, 0.098, 0.215], [0.020, 0.046, 0.120]], near = [[1.250, 0.500, 0.165], [0.660, 0.390, 0.260], [0.118, 0.162, 0.275], [0.022, 0.050, 0.126]], ways = [0, 7, 24, 78];
    for (let y = 0; y < ROWS; y++) for (let x = 0; x < COLS; x++) {
      const e = 90 * (y / (ROWS - 1)) ** 2, side = 0.5 + 0.5 * Math.cos((Math.PI * x) / (COLS - 1)), k = Math.max(0, ways.findIndex((w) => w > e) - 1), i = e >= ways[3] ? 2 : k, t = soft((e - ways[i]) / (ways[i + 1] - ways[i]));
      const at = (j) => far[j].map((f, c) => f + (near[j][c] - f) * Math.pow(side, [3.2, 2.2, 1.5, 1][j])), a = at(i), b = at(i + 1); for (let c = 0; c < 3; c++) data[(y * COLS + x) * 4 + c] = a[c] + (b[c] - a[c]) * t;
    }
    return { data, w: COLS, h: ROWS * 2, sun: [0, 0, 0] };
  };

  // What stands round the place. Trees: where, how high and wide, of which
  // kind; halls: where, how big, how turned. Metres; the middle is empty.
  // `far`: how many times farther off; `bare`: no halls and no lamp posts.
  BV.plan = (sunAt, far_ = 1, bare = far_ > 1) => {
    const r = BV.chance(23), trees = [], wave = (a) => 0.5 + 0.28 * Math.sin(a * 3 + 1.1) + 0.22 * Math.sin(a * 7 + 0.4), gap = (a) => { let d = Math.abs(((a - sunAt + 9 * Math.PI) % (2 * Math.PI)) - Math.PI); return Math.min(1, Math.max(0, (d - 0.10) / 0.35)); };
    const hall = (a) => bare ? false : [2.30, 4.05, 5.50].some((h) => Math.abs(((a - h + 9 * Math.PI) % (2 * Math.PI)) - Math.PI) < 0.235);
    const put = (a, far, high, wide, kind) => trees.push(Math.sin(a) * far, Math.cos(a) * far, high, wide, kind, trees.length * 7 + 3, kind === 2 ? 0 : high * (0.10 + 0.14 * r()), r());
    // A wood farther back closes most of the gaps.
    for (let i = 0; i < 560; i++) { const a = r() * 2 * Math.PI; if (Math.sin(a * 2 + 0.6) + 0.6 * Math.sin(a * 5 + 2.2) < -0.55 + 0.5 * r()) continue; const far = 150 + 70 * r(), pine = r() < 0.3, high = (9 + 8 * r()) * (0.45 + 0.55 * gap(a)); put(a, far * far_, high, high * (pine ? 0.19 : 0.30 + 0.16 * r()), pine ? 1 : 0); }
    const wood = trees.length / 8;
    for (let i = 0; i < 270; i++) {
      const a = r() * 2 * Math.PI, w = wave(a), g = gap(a); if (r() > 0.25 + 0.9 * w) continue;
      const back = hall(a), far = back ? 132 + 20 * r() : 84 + 48 * Math.pow(r(), 1.3), pine = r() < 0.22, high = (pine ? 9 + 7 * r() : 6.5 + 8 * r()) * (0.35 + 0.65 * g) * (back ? 1.25 : 1);
      put(a, far * far_, high, pine ? high * 0.17 : high * (0.27 + 0.16 * r()), pine ? 1 : 0);
    }
    const near = trees.length / 8;
    for (let i = 0; i < 620; i++) { const a = r() * 2 * Math.PI, back = hall(a); if (back && r() < 0.75) continue; const far = back ? 90 + 4 * r() : 80 + 50 * r(), high = 0.7 + 2.9 * r() * r() + 1.1 * wave(a); put(a, far * far_, high, 1.4 + 2.2 * r(), 2); }
    const box = [], one = (a, far, w, h, d, kind, turn = 0) => box.push(Math.sin(a) * far, h / 2, Math.cos(a) * far, kind, w / 2, h / 2, d / 2, a + turn);
    if (!bare) {
      one(2.30, 112, 46, 8.6, 26, 0, 0.05); one(4.05, 116, 34, 7.2, 22, 1, -0.06); one(4.19, 104, 12, 4.4, 9, 1, -0.06); one(5.50, 118, 40, 9.4, 24, 0, 0.10);
      for (const a of [0.62, 1.35, 2.78, 3.62, 4.60, 5.02, 5.95]) { one(a, 72, 0.17, 9.2, 0.17, 2); one(a, 72, 1.5, 0.16, 0.34, 3); box[box.length - 7] = 9.2; }
    }
    return { trees: new Float32Array(trees), wood, near, boxes: new Float32Array(box) };
  };

  // Small lumps in three measures and soft waves, a block of 64 steps each way
  // that repeats: clouds are cut out of it.
  BV.foam = (g) => {
    const gl = g.gl, N = 64, t = gl.createTexture(), f = gl.createFramebuffer();
    gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_3D, t); gl.texStorage3D(gl.TEXTURE_3D, 1, gl.RGBA8, N, N, N);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR); gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    g.into(f, N, N); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); const p = g.use(g.program(S.fill, S.foamF));
    for (let z = 0; z < N; z++) { gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, t, 0, z); g.put(p, { uZ: (z + 0.5) / N }); g.fill(); }
    gl.deleteFramebuffer(f); g.forget(); return t;
  };

  // The way each side of the cube looks, for things that are drawn into it.
  const SIDES = [[[1, 0, 0], [0, 0, -1], [0, -1, 0]], [[-1, 0, 0], [0, 0, 1], [0, -1, 0]], [[0, 1, 0], [1, 0, 0], [0, 0, 1]], [[0, -1, 0], [1, 0, 0], [0, 0, -1]], [[0, 0, 1], [1, 0, 0], [0, -1, 0]], [[0, 0, -1], [-1, 0, 0], [0, -1, 0]]];
  BV.side = (i, eye) => {
    const [f, r, u] = SIDES[i], n = 0.4, far = 4000, a = (far + n) / (far - n), b = (-2 * far * n) / (far - n), z = V.mul(f, a);
    return new Float32Array([r[0], u[0], z[0], f[0], r[1], u[1], z[1], f[1], r[2], u[2], z[2], f[2], -V.dot(r, eye), -V.dot(u, eye), -V.dot(z, eye) + b, -V.dot(f, eye)]);
  };
})();
