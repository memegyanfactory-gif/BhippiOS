// Light versions of a piece for the world: only what is seen from outside, in
// four steps of detail, each drawn at once. Made once by far.py and kept as
// data/<id>.far.js (steps 1 to 3) and data/<id>.near.js (step 0).
'use strict';
(() => {
  const BV = window.BV, { V, M } = BV, S = BV.S;
  // How far a step may seem to lie off the real surface, in metres (that decides
  // from where on it is drawn), how far a point may really move for it (the bend
  // of a panel shows long before its place does) and how many triangles it may have.
  const ERR = [0.005, 0.028, 0.12, 0.45], MOVE = [0.0012, 0.0055, 0.026, 0.12], MOST = [150000, 48000, 11000, 1800], STRIDE = 20;
  BV.FAR = { ERR, STRIDE, FUNCS: { none: 0, day: 1, beam: 2, tail: 3, brake: 4, left: 5, right: 6, flash: 7, always: 8, window: 9 } };

  S.farIdV = `layout(location=0)in vec3 aP;uniform mat4 uVP;flat out int vI;void main(){vI=gl_VertexID/3+1;gl_Position=uVP*vec4(aP,1.);}`;
  S.farIdF = `flat in int vI;out vec4 o;void main(){o=vec4(vI&255,(vI>>8)&255,(vI>>16)&255,255)/255.;}`;
  // Every point asks whether light from one side reaches it.
  S.farSkyV = `layout(location=0)in vec3 aP;layout(location=1)in vec4 aN;uniform mat4 uVP;uniform vec3 uD;uniform vec2 uSize;uniform float uK;flat out vec3 vQ;flat out float vC;
void main(){vec3 n=normalize(aN.xyz);vec4 q=uVP*vec4(aP+n*uK,1.);vQ=q.xyz*.5+.5;vC=max(dot(n,uD),0.);vec2 t=(vec2(gl_VertexID&1023,gl_VertexID>>10)+.5)/uSize;gl_Position=vec4(t*2.-1.,0.,1.);gl_PointSize=1.;}`;
  S.farSkyF = `flat in vec3 vQ;flat in float vC;out vec4 o;uniform sampler2D tA;uniform float uW,uBias;void main(){float z=textureLod(tA,vQ.xy,0.).r;o=vec4(vC*uW*step(vQ.z-uBias,z),vC*uW,0.,0.);}`;

  const LENS = /lens|optic|headlight_glass|lamp_glass|cover_clear/i, LEAF = /leaf|leaves|needle|blade|petal|frond|foliage|blossom|grass/i;
  const srgb = (c) => Math.max(0, Math.min(255, Math.round(BV.toShown(Math.max(0, c)) * 255)));

  // What is seen of it, and how much sky every point sees.
  function look(g, glb, tv, tn, clear, flies) {
    const gl = g.gl, T = tn, lo = glb.lo, hi = glb.hi, mid = V.mix(lo, hi, 0.5), size = V.sub(hi, lo), R0 = V.len(size) / 2 + 1e-3, R = R0 > 14 ? 2048 : 1024, N = R0 > 14 ? 220 : 150;
    const order = []; for (const want of [0, 1]) for (let t = 0; t < T; t++) if (clear[t] === want) order.push(t); let solid = 0; for (let t = 0; t < T; t++) if (!clear[t]) solid++;
    const P = new Float32Array(T * 9); for (let i = 0; i < T; i++) { const t = order[i]; for (let k = 0; k < 3; k++) { const v = tv[t * 3 + k] * 3; P[i * 9 + k * 3] = glb.pos[v]; P[i * 9 + k * 3 + 1] = glb.pos[v + 1]; P[i * 9 + k * 3 + 2] = glb.pos[v + 2]; } }
    const buf = (d) => { const b = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, d, gl.STATIC_DRAW); return b; }, bP = buf(P), NP = glb.count, all = NP + T, posA = new Float32Array(all * 3), norA = new Int16Array(all * 4); posA.set(glb.pos.subarray(0, NP * 3)); norA.set(glb.nor.subarray(0, NP * 4)); for (let t = 0; t < T; t++) { const a = tv[t * 3], b = tv[t * 3 + 1], c = tv[t * 3 + 2], o = NP + t; for (let i = 0; i < 3; i++) { posA[o * 3 + i] = (glb.pos[a * 3 + i] + glb.pos[b * 3 + i] + glb.pos[c * 3 + i]) / 3; norA[o * 4 + i] = (glb.nor[a * 4 + i] + glb.nor[b * 4 + i] + glb.nor[c * 4 + i]) / 3; } } const bQ = buf(posA), bN = buf(norA);
    const vT = gl.createVertexArray(); gl.bindVertexArray(vT); gl.bindBuffer(gl.ARRAY_BUFFER, bP); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    const vV = gl.createVertexArray(); gl.bindVertexArray(vV); gl.bindBuffer(gl.ARRAY_BUFFER, bQ); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0); gl.bindBuffer(gl.ARRAY_BUFFER, bN); gl.enableVertexAttribArray(1); gl.vertexAttribPointer(1, 4, gl.SHORT, true, 0, 0); gl.bindVertexArray(null);
    const rows = Math.ceil(all / 1024), ids = g.texture({ w: R, h: R, nearest: true }), z = g.texture({ w: R, h: R, format: 'DEPTH' }), sum = g.texture({ w: 1024, h: rows, format: 'RGBA16F', nearest: true }), fI = g.target([ids], z), fS = g.target([sum]);
    const px = new Uint8Array(R * R * 4), px32 = new Uint32Array(px.buffer), hits = [new Uint32Array(T), new Uint32Array(T)], pI = g.program(S.farIdV, S.farIdF), pS = g.program(S.farSkyV, S.farSkyF);
    g.into(fS, 1024, rows); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
    let looks = 0; const read = (to) => { gl.readPixels(0, 0, R, R, gl.RGBA, gl.UNSIGNED_BYTE, px); for (let i = 0; i < px32.length; i++) { const v = px32[i]; if (v) to[order[(v & 0xffffff) - 1]]++; } };
    for (let i = 0; i < N; i++) {
      const y = 1 - (2 * (i + 0.5)) / N, r = Math.sqrt(1 - y * y), a = i * 2.39996323, d = [r * Math.cos(a), y, r * Math.sin(a)], x = V.unit(V.cross(Math.abs(y) > 0.98 ? [1, 0, 0] : [0, 1, 0], d)), u = V.cross(d, x), k = 1 / R0;
      const vp = new Float32Array([x[0] * k, u[0] * k, -d[0] * k, 0, x[1] * k, u[1] * k, -d[1] * k, 0, x[2] * k, u[2] * k, -d[2] * k, 0, -V.dot(x, mid) * k, -V.dot(u, mid) * k, V.dot(d, mid) * k, 1]);
      const count = flies || y > -0.12; g.into(fI, R, R); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.depthFunc(gl.LEQUAL); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); g.use(pI, { uVP: vp }); gl.bindVertexArray(vT); gl.drawArrays(gl.TRIANGLES, 0, solid * 3); if (count) { looks++; read(hits[0]); }
      // Light from below comes off the ground: there is less of it.
      g.into(fS, 1024, rows); gl.disable(gl.DEPTH_TEST); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); g.bind('tA', z); g.use(pS, { uVP: vp, uD: d, uSize: [1024, rows], uK: Math.max(0.002, (2.2 * R0) / R), uW: y > 0 ? 1 : 0.3, uBias: 2.5 / R }); gl.bindVertexArray(vV); gl.drawArrays(gl.POINTS, 0, all); gl.disable(gl.BLEND);
      if (count && solid < T) { g.bind('tA', null); g.into(fI, R, R); gl.enable(gl.DEPTH_TEST); g.use(pI, { uVP: vp }); gl.bindVertexArray(vT); gl.drawArrays(gl.TRIANGLES, solid * 3, (T - solid) * 3); }
      if (count) read(hits[1]);
    }
    const out = new Float32Array(1024 * rows * 4), ao = new Uint8Array(all); g.into(fS, 1024, rows); gl.readPixels(0, 0, 1024, rows, gl.RGBA, gl.FLOAT, out); for (let i = 0; i < all; i++) ao[i] = Math.round(255 * Math.min(1, out[i * 4 + 1] > 1e-3 ? out[i * 4] / out[i * 4 + 1] : 1));
    for (const t of [ids, z, sum]) gl.deleteTexture(t); for (const f of [fI, fS]) gl.deleteFramebuffer(f); for (const b of [bP, bQ, bN]) gl.deleteBuffer(b); gl.deleteVertexArray(vT); gl.deleteVertexArray(vV); gl.bindVertexArray(null); gl.enable(gl.DEPTH_TEST); g.forget();
    // A face behind a gap shows a pixel here and there: it stays out, else it
    // would come through the skin before it as soon as that one gets simpler.
    const seen = [0, 1].map((s) => { const on = new Uint8Array(T), k = (R * R) / (4 * R0 * R0) * 0.25 * looks * (s ? 0.03 : 0.006); for (let t = 0; t < T; t++) { if (!hits[s][t]) continue; const a = tv[t * 3] * 3, b = tv[t * 3 + 1] * 3, c = tv[t * 3 + 2] * 3, p = glb.pos, area = V.len(V.cross([p[b] - p[a], p[b + 1] - p[a + 1], p[b + 2] - p[a + 2]], [p[c] - p[a], p[c + 1] - p[a + 1], p[c + 2] - p[a + 2]])) / 2; on[t] = hits[s][t] >= area * k ? 1 : 0; } return on; });
    for (let t = 0; t < T; t++) if (hits[0][t] && clear[t]) seen[1][t] = 1; return { seen, ao: ao.subarray(0, NP), aoT: ao.subarray(NP) };
  }

  // Corners at the same place are one point, for each part by itself.
  function weld(glb, tv, tp) {
    const n = tv.length, size = 1 << Math.ceil(Math.log2(n * 1.4 + 16)), table = new Int32Array(size).fill(-1), node = new Int32Array(glb.count * 1).fill(-1), at = [], part = [], out = new Int32Array(n), pos = glb.pos, r = (x) => Math.round(x * 4000);
    const known = new Map(); let m = 0; const P = new Float32Array(n * 3 > glb.count * 3 ? glb.count * 3 : n * 3), W = new Uint8Array(P.length / 3);
    for (let i = 0; i < n; i++) {
      const v = tv[i]; if (node[v] >= 0) { out[i] = node[v]; continue; } const p = tp[(i / 3) | 0], x = pos[v * 3], y = pos[v * 3 + 1], z = pos[v * 3 + 2], a = r(x), b = r(y), c = r(z); let h = (Math.imul(a, 73856093) ^ Math.imul(b, 19349663) ^ Math.imul(c, 83492791) ^ Math.imul(p, 2654435761)) & (size - 1);
      for (;;) { const w = table[h]; if (w < 0) { table[h] = m; P[m * 3] = x; P[m * 3 + 1] = y; P[m * 3 + 2] = z; W[m] = p; node[v] = m; out[i] = m++; break; } if (W[w] === p && r(P[w * 3]) === a && r(P[w * 3 + 1]) === b && r(P[w * 3 + 2]) === c) { node[v] = w; out[i] = w; break; } h = (h + 1) & (size - 1); }
    }
    return { P: P.slice(0, m * 3), n: m, tri: out };
  }

  // A mesh as triangles with their own corners: `tri` points, `nor` 3, `uv` 2 and
  // `src` 1 for each corner, `mat` and `part` for each triangle.
  const pick = (m, keep) => { let n = 0; for (let t = 0; t < m.mat.length; t++) if (keep(t)) n++; const o = { P: m.P, n: m.n, go: m.go, tri: new Int32Array(n * 3), nor: new Float32Array(n * 9), uv: new Float32Array(n * 6), src: new Uint32Array(n * 3), mat: new Uint16Array(n), part: new Uint8Array(n) }; let j = 0; for (let t = 0; t < m.mat.length; t++) { if (!keep(t)) continue; o.tri.set(m.tri.subarray(t * 3, t * 3 + 3), j * 3); o.nor.set(m.nor.subarray(t * 9, t * 9 + 9), j * 9); o.uv.set(m.uv.subarray(t * 6, t * 6 + 6), j * 6); o.src.set(m.src.subarray(t * 3, t * 3 + 3), j * 3); o.mat[j] = m.mat[t]; o.part[j] = m.part[t]; j++; } return o; };

  // Pieces that hang together, with their size.
  function pieces(m) {
    const up = new Int32Array(m.n); for (let i = 0; i < m.n; i++) up[i] = i; const root = (i) => { while (up[i] !== i) i = up[i] = up[up[i]]; return i; }, T = m.mat.length, tri = m.tri;
    for (let t = 0; t < T; t++) { const a = root(tri[t * 3]), b = root(tri[t * 3 + 1]); if (a !== b) up[b] = a; const c = root(tri[t * 3 + 2]), d = root(a); if (c !== d) up[c] = d; }
    const id = new Int32Array(m.n).fill(-1), box = []; let k = 0; const of = new Int32Array(T);
    for (let t = 0; t < T; t++) { const r = root(tri[t * 3]); let i = id[r]; if (i < 0) { i = id[r] = k++; box.push([1e9, 1e9, 1e9, -1e9, -1e9, -1e9, 0]); } of[t] = i; const b = box[i]; b[6]++; for (let q = 0; q < 3; q++) for (let c = 0; c < 3; c++) { const x = m.P[tri[t * 3 + q] * 3 + c]; if (x < b[c]) b[c] = x; if (x > b[c + 3]) b[c + 3] = x; } }
    return { of, size: box.map((b) => Math.hypot(b[3] - b[0], b[4] - b[1], b[5] - b[2])), box };
  }

  // Fewer triangles: points move onto a neighbour where that changes the shape least.
  function simplify(m, err, most, tiled, loose) {
    const { P, n } = m, go = m.go ? m.go.slice() : Int32Array.from({ length: n }, (_, i) => i); let T = m.mat.length, { tri, nor, uv, src, mat, part } = m; const Q = new Float64Array(n * 11), limit = err * err;
    const plane = (q, a, b, c, d, w) => { const o = q * 11; Q[o] += a * a * w; Q[o + 1] += b * b * w; Q[o + 2] += c * c * w; Q[o + 3] += a * b * w; Q[o + 4] += a * c * w; Q[o + 5] += b * c * w; Q[o + 6] += a * d * w; Q[o + 7] += b * d * w; Q[o + 8] += c * d * w; Q[o + 9] += d * d * w; Q[o + 10] += w; };
    const cost = (a, b) => { const o = a * 11, x = P[b * 3], y = P[b * 3 + 1], z = P[b * 3 + 2]; return Math.abs(Q[o] * x * x + Q[o + 1] * y * y + Q[o + 2] * z * z + 2 * (Q[o + 3] * x * y + Q[o + 4] * x * z + Q[o + 5] * y * z + Q[o + 6] * x + Q[o + 7] * y + Q[o + 8] * z) + Q[o + 9]) / (Q[o + 10] || 1); };
    let from, list; const ring = () => { from = new Uint32Array(n + 1); for (let i = 0; i < T * 3; i++) from[tri[i] + 1]++; for (let i = 0; i < n; i++) from[i + 1] += from[i]; const at = from.slice(0, n); list = new Uint32Array(T * 3); for (let i = 0; i < T * 3; i++) list[at[tri[i]]++] = i; };
    // The triangle on the other side of the edge a, b: it runs from b to a.
    const other = (a, b) => { let r = -1; for (let i = from[b]; i < from[b + 1]; i++) { const c = list[i], t = (c / 3) | 0, k = c % 3; if (tri[t * 3 + ((k + 1) % 3)] === a) { if (r >= 0) return -2; r = t; } } return r; };
    ring(); const kind = new Uint8Array(n);
    for (let t = 0; t < T; t++) {
      const [a, b, c] = [tri[t * 3], tri[t * 3 + 1], tri[t * 3 + 2]], ux = P[b * 3] - P[a * 3], uy = P[b * 3 + 1] - P[a * 3 + 1], uz = P[b * 3 + 2] - P[a * 3 + 2], vx = P[c * 3] - P[a * 3], vy = P[c * 3 + 1] - P[a * 3 + 1], vz = P[c * 3 + 2] - P[a * 3 + 2]; let x = uy * vz - uz * vy, y = uz * vx - ux * vz, z = ux * vy - uy * vx; const l = Math.hypot(x, y, z); if (l < 1e-14) continue; x /= l; y /= l; z /= l; const d = -(x * P[a * 3] + y * P[a * 3 + 1] + z * P[a * 3 + 2]), w = l / 2; plane(a, x, y, z, d, w); plane(b, x, y, z, d, w); plane(c, x, y, z, d, w);
      for (let k = 0; k < 3; k++) { const p = tri[t * 3 + k], q = tri[t * 3 + ((k + 1) % 3)], o = other(p, q), open = o === -1; if (open || (o >= 0 && mat[o] !== mat[t])) { let ex = P[q * 3] - P[p * 3], ey = P[q * 3 + 1] - P[p * 3 + 1], ez = P[q * 3 + 2] - P[p * 3 + 2]; const el = Math.hypot(ex, ey, ez); if (el < 1e-9) continue; ex /= el; ey /= el; ez /= el; const nx = ey * z - ez * y, ny = ez * x - ex * z, nz = ex * y - ey * x, dd = -(nx * P[p * 3] + ny * P[p * 3 + 1] + nz * P[p * 3 + 2]), ww = el * el * (open ? 4 : loose ? 0.25 : 1); plane(p, nx, ny, nz, dd, ww); plane(q, nx, ny, nz, dd, ww); if (open) { kind[p] |= 1; kind[q] |= 1; } } }
    }
    const to = new Int32Array(n), locked = new Uint8Array(n);
    const flips = (a, b) => { const bx = P[b * 3], by = P[b * 3 + 1], bz = P[b * 3 + 2], ax = P[a * 3], ay = P[a * 3 + 1], az = P[a * 3 + 2]; for (let i = from[a]; i < from[a + 1]; i++) { const c = list[i], t = (c / 3) | 0, k = c % 3, p = to[tri[t * 3 + ((k + 1) % 3)]], q = to[tri[t * 3 + ((k + 2) % 3)]]; if (p === b || q === b || p === q) continue; const px = P[p * 3], py = P[p * 3 + 1], pz = P[p * 3 + 2], ex = P[q * 3] - px, ey = P[q * 3 + 1] - py, ez = P[q * 3 + 2] - pz, x0 = ey * (az - pz) - ez * (ay - py), y0 = ez * (ax - px) - ex * (az - pz), z0 = ex * (ay - py) - ey * (ax - px), x1 = ey * (bz - pz) - ez * (by - py), y1 = ez * (bx - px) - ex * (bz - pz), z1 = ex * (by - py) - ey * (bx - px); if (x0 * x1 + y0 * y1 + z0 * z1 < 0.25 * Math.hypot(x0, y0, z0) * Math.hypot(x1, y1, z1)) return true; } return false; };
    const fits = (a, b) => { if (loose) return true; for (let i = from[a]; i < from[a + 1]; i++) { const t = (list[i] / 3) | 0; if (tri[t * 3] === b || tri[t * 3 + 1] === b || tri[t * 3 + 2] === b) continue; let ok = false; for (let j = from[b]; j < from[b + 1] && !ok; j++) ok = mat[(list[j] / 3) | 0] === mat[t]; if (!ok) return false; } return true; };
    let worst = 0;
    for (let pass = 0; pass < 60; pass++) {
      if (pass) ring(); const over = T > most, cap = over ? limit * 16 : limit; let E = 0; const ea = new Int32Array(T * 3), eb = new Int32Array(T * 3), ec = new Float32Array(T * 3);
      if (!over && T <= 12) break;
      for (let t = 0; t < T; t++) for (let k = 0; k < 3; k++) { const a = tri[t * 3 + k], b = tri[t * 3 + ((k + 1) % 3)], o = other(a, b); if (o >= 0 && a > b) continue; if (o === -2) continue; const open = o === -1; const ab = (kind[a] & 1) && !open ? 1e30 : cost(a, b), ba = (kind[b] & 1) && !open ? 1e30 : cost(b, a), c = Math.min(ab, ba); if (c > cap) continue; ea[E] = ab <= ba ? a : b; eb[E] = ab <= ba ? b : a; ec[E++] = c; }
      if (!E) break;
      // In the order of what they cost, sorted by the upper bits of that number.
      const bits = new Uint32Array(ec.buffer, 0, E), heads = new Uint32Array(131073); for (let i = 0; i < E; i++) heads[(bits[i] >>> 15) + 1]++; for (let i = 0; i < 131072; i++) heads[i + 1] += heads[i]; const by = new Uint32Array(E); for (let i = 0; i < E; i++) by[heads[bits[i] >>> 15]++] = i;
      for (let i = 0; i < n; i++) to[i] = i; locked.fill(0); let gone = 0, moved = 0; const want = over ? T - most : T, most_ = ec[by[Math.min(E - 1, Math.max(Math.floor(E * 0.35), 24))]] * 1.5;
      for (let i = 0; i < E; i++) { const e = by[i], a = ea[e], b = eb[e], c = ec[e]; if (c > most_ && moved > E * 0.02) break; if (over && gone >= want && c > limit) break; if (locked[a] || locked[b]) continue; if (!fits(a, b) || flips(a, b)) continue; to[a] = b; locked[a] = locked[b] = 1; for (let q = 0; q < 11; q++) Q[b * 11 + q] += Q[a * 11 + q]; if (kind[a]) kind[b] |= kind[a]; gone += 2; moved++; if (c > worst) worst = c; }
      if (!moved) break; for (let i = 0; i < go.length; i++) go[i] = to[go[i]];
      // What each corner carries goes along: the direction of the nearest corner
      // there, and the place on the tiles as this triangle has it.
      let j = 0; const tri2 = tri, nor2 = nor.slice(), uv2 = uv, src2 = src.slice(), mat2 = mat.slice();
      for (let t = 0; t < T; t++) {
        const o = [tri2[t * 3], tri2[t * 3 + 1], tri2[t * 3 + 2]], w = [to[o[0]], to[o[1]], to[o[2]]]; if (w[0] === w[1] || w[1] === w[2] || w[0] === w[2]) continue; let U = null;
        if (tiled[mat2[t]] && (w[0] !== o[0] || w[1] !== o[1] || w[2] !== o[2])) {
          const A = o[0] * 3, B = o[1] * 3, C = o[2] * 3, ux = P[B] - P[A], uy = P[B + 1] - P[A + 1], uz = P[B + 2] - P[A + 2], vx = P[C] - P[A], vy = P[C + 1] - P[A + 1], vz = P[C + 2] - P[A + 2], uu = ux * ux + uy * uy + uz * uz, vv = vx * vx + vy * vy + vz * vz, uvv = ux * vx + uy * vy + uz * vz, det = uu * vv - uvv * uvv; if (det > 1e-6 * uu * vv && det > 1e-16) { U = new Float32Array(6); for (let k = 0; k < 3; k++) { const q = w[k] * 3, x = P[q] - P[A], y = P[q + 1] - P[A + 1], z = P[q + 2] - P[A + 2], xu = x * ux + y * uy + z * uz, xv = x * vx + y * vy + z * vz, r = (xu * vv - xv * uvv) / det, s = (xv * uu - xu * uvv) / det; for (let c = 0; c < 2; c++) U[k * 2 + c] = uv2[t * 6 + c] + r * (uv2[t * 6 + 2 + c] - uv2[t * 6 + c]) + s * (uv2[t * 6 + 4 + c] - uv2[t * 6 + c]); } }
        }
        for (let k = 0; k < 3; k++) {
          const s = t * 3 + k, d = j * 3 + k; let nx = nor2[s * 3], ny = nor2[s * 3 + 1], nz = nor2[s * 3 + 2], sr = src2[s];
          if (w[k] !== o[k]) { let best = -2, at = -1; for (let i = from[w[k]]; i < from[w[k] + 1]; i++) { const c = list[i], q = nor2[c * 3] * nx + nor2[c * 3 + 1] * ny + nor2[c * 3 + 2] * nz + (mat2[(c / 3) | 0] === mat2[t] ? 0.05 : 0); if (q > best) { best = q; at = c; } } if (at >= 0) { if (best > 0.6) { nx = nor2[at * 3]; ny = nor2[at * 3 + 1]; nz = nor2[at * 3 + 2]; } sr = src2[at]; } }
          nor[d * 3] = nx; nor[d * 3 + 1] = ny; nor[d * 3 + 2] = nz; src[d] = sr;
        }
        const u0 = U || uv2.subarray(t * 6, t * 6 + 6); const keep = [u0[0], u0[1], u0[2], u0[3], u0[4], u0[5]]; for (let c = 0; c < 6; c++) uv[j * 6 + c] = keep[c]; for (let k = 0; k < 3; k++) tri[j * 3 + k] = w[k]; mat[j] = mat2[t]; part[j] = part[t]; j++;
      }
      T = j; tri = tri.subarray(0, T * 3); nor = nor.subarray(0, T * 9); uv = uv.subarray(0, T * 6); src = src.subarray(0, T * 3); mat = mat.subarray(0, T); part = part.subarray(0, T); if (!over && moved < E * 0.004 + 2) break;
    }
    return { mesh: { P, n, go, tri, nor, uv, src, mat, part }, worst: Math.sqrt(worst) };
  }

  // Directions from the shape as it now is: what a rounded edge had would lie in
  // streaks over the whole panel once the points beside it are gone.
  function smooth(m) {
    const { P, tri, nor } = m, T = m.mat.length, N = new Float64Array(T * 3), U = new Float64Array(T * 3), from = new Uint32Array(m.n + 1);
    for (let t = 0; t < T; t++) { const a = tri[t * 3] * 3, b = tri[t * 3 + 1] * 3, c = tri[t * 3 + 2] * 3, ux = P[b] - P[a], uy = P[b + 1] - P[a + 1], uz = P[b + 2] - P[a + 2], vx = P[c] - P[a], vy = P[c + 1] - P[a + 1], vz = P[c + 2] - P[a + 2], x = uy * vz - uz * vy, y = uz * vx - ux * vz, z = ux * vy - uy * vx, l = Math.hypot(x, y, z) || 1; N[t * 3] = x; N[t * 3 + 1] = y; N[t * 3 + 2] = z; U[t * 3] = x / l; U[t * 3 + 1] = y / l; U[t * 3 + 2] = z / l; }
    for (let i = 0; i < T * 3; i++) from[tri[i] + 1]++; for (let i = 0; i < m.n; i++) from[i + 1] += from[i]; const at = from.slice(0, m.n), list = new Uint32Array(T * 3); for (let i = 0; i < T * 3; i++) list[at[tri[i]]++] = (i / 3) | 0;
    for (let i = 0; i < T * 3; i++) { const t = ((i / 3) | 0) * 3, p = tri[i]; let x = 0, y = 0, z = 0; for (let j = from[p]; j < from[p + 1]; j++) { const o = list[j] * 3; if (U[t] * U[o] + U[t + 1] * U[o + 1] + U[t + 2] * U[o + 2] > 0.62) { x += N[o]; y += N[o + 1]; z += N[o + 2]; } } const l = Math.hypot(x, y, z); if (l < 1e-14) continue; nor[i * 3] = x / l; nor[i * 3 + 1] = y / l; nor[i * 3 + 2] = z / l; }
  }

  // Leaves stand by themselves: farther off there are fewer, and larger ones.
  function thin(m, isLeaf, share) {
    const { of, box } = pieces(m), k = 1 / Math.sqrt(share), P = m.P.slice(), done = new Uint8Array(m.n), keep = box.map((_, i) => ((Math.imul(i + 1, 2654435761) >>> 0) / 4294967296) < share);
    for (let t = 0; t < m.mat.length; t++) { if (!isLeaf[m.mat[t]]) continue; const b = box[of[t]]; for (let q = 0; q < 3; q++) { const v = m.tri[t * 3 + q]; if (done[v]) continue; done[v] = 1; for (let c = 0; c < 3; c++) { const mid = (b[c] + b[c + 3]) / 2; P[v * 3 + c] = mid + (P[v * 3 + c] - mid) * k; } } }
    const o = pick(m, (t) => !isLeaf[m.mat[t]] || keep[of[t]]); o.P = P; return o;
  }

  // What each lamp of it gives: where it is, which way it shines, how much.
  function lampsOf(glb, tv, tp, mat, table) {
    const out = [];
    for (let i = 0; i < table.length; i++) {
      const q = table[i]; if (![1, 2, 3, 4, 5, 6, 7].includes(q.func)) continue; const got = [];
      for (let t = 0; t < mat.length; t++) {
        if (mat[t] !== i) continue; const [a, b, c] = [0, 1, 2].map((k) => { const v = tv[t * 3 + k] * 3; return [glb.pos[v], glb.pos[v + 1], glb.pos[v + 2]]; }), n = V.mul(V.cross(V.sub(b, a), V.sub(c, a)), 0.5), s = V.len(n); if (s < 1e-10) continue; const p = V.mul(V.add(V.add(a, b), c), 1 / 3);
        let to = got.find((g) => V.len(V.sub(V.mul(g.p, 1 / g.s), p)) < 0.35); if (!to) { if (got.length > 60) continue; got.push((to = { p: [0, 0, 0], n: [0, 0, 0], s: 0 })); } to.p = V.add(to.p, V.mul(p, s)); to.n = V.add(to.n, n); to.s += s;
      }
      for (const g of got) out.push({ p: V.mul(g.p, 1 / g.s).map((x) => +x.toFixed(3)), d: V.len(g.n) > 0.2 * g.s ? V.unit(g.n).map((x) => +x.toFixed(3)) : [0, 0, 0], area: g.s, c: q.emit, func: q.func });
    }
    return out.map((l) => ({ ...l, w: l.area * Math.max(...l.c) })).sort((a, b) => b.w - a.w).slice(0, 24).map(({ p, d, area, c, func }) => ({ p, d, c: c.map((x) => +(x * area).toPrecision(3)), f: func }));
  }

  // Tiles as files of their own: many pieces share them.
  const hash = async (bytes) => [...new Uint8Array(await crypto.subtle.digest('SHA-1', bytes))].slice(0, 8).map((x) => x.toString(16).padStart(2, '0')).join('');
  const base64 = (bytes) => { let s = ''; for (let i = 0; i < bytes.length; i += 32768) s += String.fromCharCode(...bytes.subarray(i, i + 32768)); return btoa(s); };
  const pack = async (bytes) => base64(new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(new CompressionStream('gzip'))).arrayBuffer()));

  // A plant comes with versions of its own for a distance: strong boughs with
  // sprays of leaves, and two crossed pictures. Both together as one piece.
  BV.joined = (a, b) => {
    const cat = (T, x, y, nx, ny) => { const o = new T(nx + ny); o.set(x.subarray(0, nx)); o.set(y.subarray(0, ny), nx); return o; }, nA = a.count, nB = b.count, mA = a.mats.length, iA = a.images.length, idx = new Uint32Array(a.idx.length + b.idx.length); idx.set(a.idx); for (let i = 0; i < b.idx.length; i++) idx[a.idx.length + i] = b.idx[i] + nA;
    const moved = (m) => { const o = { ...m }; for (const [k, v] of Object.entries(o)) if (v && typeof v === 'object' && Number.isInteger(v.image)) o[k] = { ...v, image: v.image + iA }; return o; };
    return { ...a, count: nA + nB, pos: cat(Float32Array, a.pos, b.pos, nA * 3, nB * 3), nor: cat(Int16Array, a.nor, b.nor, nA * 4, nB * 4), uv: cat(Float32Array, a.uv, b.uv, nA * 4, nB * 4), idx, mats: [...a.mats, ...b.mats.map(moved)], images: [...a.images, ...b.images], lo: a.lo.map((x, i) => Math.min(x, b.lo[i])), hi: a.hi.map((x, i) => Math.max(x, b.hi[i])), groups: [...a.groups, ...b.groups.map((q) => ({ ...q, prims: q.prims.map((p) => ({ ...p, first: p.first + a.idx.length, mat: p.mat + mA })) }))], cardFrom: mA };
  };

  BV.makeFar = async (g, glb, entry, buf) => {
    const t0 = performance.now(), F = BV.FAR.FUNCS, rooted = BV.sectionOf(entry) !== 'vehicles', cat = BV.catOf(entry), street = ['street', 'roads', 'stones', 'ground'].includes(cat), houses = BV.sectionOf(entry) === 'buildings' && !street, flies = ['planes', 'jets', 'helicopters', 'space', 'flying'].includes(cat), say = {};
    // Parts that turn: wheels by the way, rotors and sails by themselves.
    const parts = [{ kind: 0, at: [0, 0, 0], axis: [1, 0, 0], r: 1 }], partOf = new Map(), reach = (q, at, ax) => { let r = 0; for (const p of q.prims) for (let i = p.first; i < p.first + p.count; i += 3) { const v = glb.idx[i] * 3, d = [glb.pos[v] - at[0], glb.pos[v + 1] - at[1], glb.pos[v + 2] - at[2]], x = V.dot(d, ax); r = Math.max(r, V.dot(d, d) - x * x); } return Math.sqrt(r); };
    for (const q of glb.groups) {
      const m = q.move; let p = 0; if (parts.length < 62) { if (m && m.kind === 'spin' && !q.belt) { parts.push({ kind: m.by === 'wheel' ? 1 : 2, at: m.at, axis: m.axis, r: m.reach || reach(q, m.at, m.axis), rate: m.hi || 1, steer: 0 }); p = parts.length - 1; } else if (q.wheel && !q.hub && !q.belt) { parts.push({ kind: 1, at: q.at, axis: [1, 0, 0], r: reach(q, q.at, [1, 0, 0]), steer: q.front ? 1 : 0 }); p = parts.length - 1; } } partOf.set(q, p);
    }
    // Materials in one short table; what is a lens in front of a lamp is left out.
    const lampOf = (m, in_) => { const l = m.lamp, top = (c) => Math.max(...c), own = m.emit; if (l) { for (const k of ['beam', 'tail', 'brake', 'turn', 'flash', 'day']) if (l[k]) return [k === 'turn' ? (l.side === 'left' ? F.left : l.side === 'right' ? F.right : F.left) : k === 'day' && houses && /window/.test(m.name) ? F.window : F[k], street && k === 'day' && l[k][1] < l[k][0] * 1.4 && l[k][0] < l[k][1] * 3 ? l[k].map((x) => x * 12) : l[k]]; return null; } if (top(own) <= 0) return null; const n = m.name.toLowerCase(); if (/screen|lcd|display|gauge|readout/.test(n)) return [F.always, own]; if (rooted) return [houses && /window/.test(n) ? F.window : F.day, own]; if (in_) return [F.always, own]; if (own[0] > own[2] * 4 && own[1] > own[0] * 0.08 && own[1] < own[0] * 0.75) return [F.left, own]; if (own[0] > (own[1] + own[2]) * 2) return [F.tail, own]; return [/beam|projector|bulb/.test(n) ? F.beam : F.day, own]; };
    const views = {}, picture = (i) => { if (!views[i]) { const im = glb.images[i], w = Math.min(1024, im.width), h = Math.min(1024, im.height), c = new OffscreenCanvas(w, h), x = c.getContext('2d', { willReadFrequently: true }); x.drawImage(im, 0, 0, w, h); views[i] = { d: x.getImageData(0, 0, w, h).data, w, h }; } return views[i]; };
    const at = (t, u, v) => { const p = picture(t.image), f = (x) => x - Math.floor(x), i = (Math.min(p.h - 1, Math.floor(f(v * t.scale) * p.h)) * p.w + Math.min(p.w - 1, Math.floor(f(u * t.scale) * p.w))) * 4; return [p.d[i] / 255, p.d[i + 1] / 255, p.d[i + 2] / 255, p.d[i + 3] / 255]; };
    const mean = (t) => { const p = picture(t.image); let a = 0, b = 0, n = 0; for (let i = 0; i < p.d.length; i += 4 * 97) { a += p.d[i + 1]; b += p.d[i + 2]; n++; } return [a / n / 255, b / n / 255]; };
    const insideMat = glb.mats.map((_, i) => glb.groups.some((q) => q.prims.some((p) => p.mat === i && p.node === 'cabin'))), pics = {}, tiles = [], tileOf = new Map();
    const table = []; for (const [i, m] of glb.mats.entries()) {
      const lens = m.clear && LENS.test(m.name), glass = m.clear && !lens, l = lampOf(m, insideMat[i]) || (houses && glass ? [F.window, [2.1, 1.38, 0.70]] : null), leaf = LEAF.test(m.name) && !m.clear, mask = m.tBase && m.cut > 0, set1 = m.tBase && (m.tBase.set === 1 || mask); let tile = -1;
      if (set1) { const key = [m.tBase, m.tMR, m.tNor].map((t) => (t ? t.image : -1)).join(); if (!tileOf.has(key)) { tileOf.set(key, tiles.length); tiles.push([m.tBase, m.tMR, m.tNor].map((t) => (t ? t.image : -1))); } tile = tileOf.get(key); }
      const mr = m.tMR && !(set1 && m.tMR.set === 1) ? mean(m.tMR) : [1, 1], rough = m.rough * mr[0];
      table.push({ rough: +Math.max(0.03, rough).toFixed(3), metal: +(m.metal * mr[1]).toFixed(3), coat: m.coat || 0, glass: glass ? 1 : 0, lens, leaf: leaf ? 1 : 0, paint: m.surface === 1 && m.flakes > 0 ? +m.flakes.toFixed(2) : 0, func: l ? l[0] : 0, emit: l ? l[1].map((x) => +x.toFixed(3)) : [0, 0, 0], tile, scale: set1 ? m.tBase.scale : 1, bump: m.normalScale, two: m.twoSided ? 1 : 0, cut: mask ? m.cut : 0, set0: mask ? 1 : 0, base: m.base, trans: m.trans });
    }
    // The paint: what an instance may have in another colour.
    { const area = new Float64Array(table.length); for (const q of glb.groups) for (const p of q.prims) if (glb.mats[p.mat].surface === 1) area[p.mat] += p.count; let top = -1; area.forEach((a, i) => { if (a > 0 && (top < 0 || a > area[top])) top = i; }); table.forEach((q, i) => { q.paint = top >= 0 && glb.mats[i].surface === 1 && q.base.slice(0, 3).join() === table[top].base.slice(0, 3).join() ? 1 : 0; }); }
    for (const t of tiles) for (let k = 0; k < 3; k++) { if (t[k] < 0) { t[k] = null; continue; } const im = glb.images[t[k]], c = new OffscreenCanvas(512, 512), x = c.getContext('2d'); x.imageSmoothingQuality = 'high'; x.drawImage(im, 0, 0, 512, 512); const raw = x.getImageData(0, 0, 512, 512).data, key = await hash(raw); if (!pics[key]) pics[key] = base64(new Uint8Array(await (await c.convertToBlob({ type: 'image/webp', quality: k === 2 ? 0.92 : 0.86 })).arrayBuffer())); t[k] = key; }
    // All triangles but the lenses.
    let n = 0; for (const q of glb.groups) for (const p of q.prims) if (!table[p.mat].lens) n += p.count / 3; const tv = new Uint32Array(n * 3), tm = new Uint16Array(n), tp = new Uint8Array(n), clear = new Uint8Array(n); let j = 0;
    for (const q of glb.groups) for (const p of q.prims) { if (table[p.mat].lens) continue; for (let i = p.first; i < p.first + p.count; i += 3) { const a = glb.idx[i], b = glb.idx[i + 1], c = glb.idx[i + 2]; if (a === b || b === c || a === c) continue; tv[j * 3] = a; tv[j * 3 + 1] = b; tv[j * 3 + 2] = c; tm[j] = p.mat; tp[j] = partOf.get(q); clear[j] = table[p.mat].glass; j++; } } n = j;
    const { seen, ao, aoT } = look(g, glb, tv, n, clear, flies), t1 = performance.now(); say.look = Math.round(t1 - t0);
    const w = weld(glb, tv.subarray(0, n * 3), tp), all = { P: w.P, n: w.n, tri: w.tri.slice(), nor: new Float32Array(n * 9), uv: new Float32Array(n * 6), src: tv.slice(0, n * 3), mat: tm.slice(0, n), part: tp.slice(0, n) };
    for (let i = 0; i < n * 3; i++) { const v = tv[i], z = table[tm[(i / 3) | 0]].set0 ? 0 : 2; for (let k = 0; k < 3; k++) all.nor[i * 3 + k] = glb.nor[v * 4 + k] / 32767; all.uv[i * 2] = glb.uv[v * 4 + z]; all.uv[i * 2 + 1] = glb.uv[v * 4 + z + 1]; }
    // Every triangle runs round the way its corners look; from here on that alone says where it faces.
    for (let t = 0; t < n; t++) { const a = all.tri[t * 3] * 3, b = all.tri[t * 3 + 1] * 3, c = all.tri[t * 3 + 2] * 3, P = all.P, N = all.nor, o = t * 9, f = V.cross([P[b] - P[a], P[b + 1] - P[a + 1], P[b + 2] - P[a + 2]], [P[c] - P[a], P[c + 1] - P[a + 1], P[c + 2] - P[a + 2]]); if (f[0] * (N[o] + N[o + 3] + N[o + 6]) + f[1] * (N[o + 1] + N[o + 4] + N[o + 7]) + f[2] * (N[o + 2] + N[o + 5] + N[o + 8]) >= 0) continue; for (const [A, k] of [[all.tri, 1], [all.nor, 3], [all.uv, 2], [all.src, 1]]) for (let q = 0; q < k; q++) { const i = (t * 3 + 1) * k + q, j_ = i + k, x = A[i]; A[i] = A[j_]; A[j_] = x; } }
    // What touches something seen counts as seen: thin triangles slip through between two points of a picture.
    const near = [0, 1].map((s) => { const on = new Uint8Array(w.n); for (let t = 0; t < n; t++) if (seen[s][t]) { on[w.tri[t * 3]] = on[w.tri[t * 3 + 1]] = on[w.tri[t * 3 + 2]] = 1; } return (t) => seen[s][t] || (!clear[t] && on[w.tri[t * 3]] && on[w.tri[t * 3 + 1]] && on[w.tri[t * 3 + 2]]); });
    const tiled = table.map((m) => m.tile >= 0), isLeaf = table.map((m) => m.leaf), leafy = isLeaf.some(Boolean), glassy = table.map((m) => m.glass || m.func === F.window), levels = []; let m = null, off = 0;
    for (let l = 0; l < ERR.length; l++) {
      const err = ERR[l]; if (glb.cardFrom !== undefined) { const card = l === 3, own = pick(all, (t) => all.mat[t] >= glb.cardFrom === card); off = err; levels.push({ mesh: l === 2 ? { ...thin(own, isLeaf, 0.6), go: null } : own, err }); say['l' + l] = own.mat.length; continue; }
      if (l === 0) m = pick(all, near[0]); else if (l === 1) m = pick(all, near[1]);
      let leaves = null; if (leafy) { let base = pick(l < 2 ? all : m, (t) => isLeaf[(l < 2 ? all : m).mat[t]]), T = base.mat.length; const cap = [60000, 14000, 3000, 520][l]; if (T > cap) base = thin(base, isLeaf, cap / T); leaves = base; m = pick(m, (t) => !isLeaf[m.mat[t]]); }
      const q = pieces(m), small = err * 0.7; m = pick(m, (t) => q.size[q.of[t]] > small || (glassy[m.mat[t]] && q.size[q.of[t]] > err * 0.3)); let got = { mesh: m, worst: 0 };
      if (m.mat.length) got = simplify(m, MOVE[l], MOST[l] * (houses ? 1.5 : 1), tiled, l > 1 && !houses); m = got.mesh; if (m.mat.length) smooth(m); off = Math.max(off, got.worst > MOVE[l] * 4 ? got.worst : 0, err);
      let whole = m; if (leaves) { const a = m.mat.length, b = leaves.mat.length, P = new Float32Array(m.P.length + leaves.P.length); P.set(m.P); P.set(leaves.P, m.P.length); const cat_ = (T, x, y, add = 0) => { const o = new T(x.length + y.length); o.set(x); o.set(add ? y.map((v) => v + add) : y, x.length); return o; }; whole = { P, n: m.n + leaves.n, go: m.go, tri: cat_(Int32Array, m.tri, leaves.tri, m.n), nor: cat_(Float32Array, m.nor, leaves.nor), uv: cat_(Float32Array, m.uv, leaves.uv), src: cat_(Uint32Array, m.src, leaves.src), mat: cat_(Uint16Array, m.mat, leaves.mat), part: cat_(Uint8Array, m.part, leaves.part) }; if (l > 0) m = whole; }
      levels.push({ mesh: whole, err: off }); say['l' + l] = whole.mat.length;
    }
    say.cut = Math.round(performance.now() - t1);
    // Colours, corner by corner: the material's own, times its picture.
    const colour = new Map(), colourOf = (v, mt) => { const k = v * 1024 + mt; let c = colour.get(k); if (c !== undefined) return c; const q = glb.mats[mt], u = glb.uv[v * 4], w_ = glb.uv[v * 4 + 1]; let b = q.base.slice(0, 3); if (q.tBase && q.tBase.set === 0 && !table[mt].set0) { const p = at(q.tBase, u, w_); b = b.map((x, i) => x * BV.toLinear(p[i])); } if (q.tStain) { const p = at(q.tStain, u, w_); b = b.map((x, i) => (x * BV.toLinear(p[i])) / 0.8); } c = srgb(b[0]) | (srgb(b[1]) << 8) | (srgb(b[2]) << 16); colour.set(k, c); return c; };
    const lo = glb.lo, span = Math.max(...V.sub(glb.hi, glb.lo)) * 1.02 + 0.02, box0 = lo.map((x) => x - 0.01); let u0 = [1e9, 1e9], u1 = [-1e9, -1e9]; for (const { mesh } of levels) for (let i = 0; i < mesh.uv.length; i += 2) if (tiled[mesh.mat[(i / 6) | 0]]) for (let c = 0; c < 2; c++) { u0[c] = Math.min(u0[c], mesh.uv[i + c]); u1[c] = Math.max(u1[c], mesh.uv[i + c]); } if (u0[0] > 1e8) { u0 = [0, 0]; u1 = [1, 1]; } u0 = u0.map(Math.floor); const uSpan = Math.max(u1[0] - u0[0], u1[1] - u0[1], 1);
    // Farther off a point stands for all that went into it: the mean colour and
    // the mean sky light of the surface round it, not what one spot of it has.
    const share = new Float32Array(n * 3 * 5), mid_ = new Float32Array(w.n), midA = new Float32Array(w.n), midN = new Uint16Array(w.n); for (let t = 0; t < n; t++) {
      if (!near[1](t)) continue; const mt = tm[t], q = glb.mats[mt], v = [tv[t * 3], tv[t * 3 + 1], tv[t * 3 + 2]], p = v.map((i) => [glb.pos[i * 3], glb.pos[i * 3 + 1], glb.pos[i * 3 + 2]]), area = V.len(V.cross(V.sub(p[1], p[0]), V.sub(p[2], p[0]))) / 2 + 1e-9, drawn = (q.tBase && q.tBase.set === 0 && !table[mt].set0) || q.tStain, m_ = drawn ? Math.max(1, Math.min(8, Math.ceil(Math.sqrt(area) / 0.05))) : 1, own = q.base.slice(0, 3), w_ = area / (m_ * m_); for (let k = 0; k < 3; k++) { const o = w.tri[t * 3 + k]; mid_[o] += aoT[t] * area; midA[o] += area; if (midN[o] < 60000) midN[o]++; }
      for (let a = 0; a < m_; a++) for (let b = 0; b < 2 * (m_ - a) - 1; b++) { const j = b >> 1, up = b & 1, x = (a + (up ? 2 : 1) / 3) / m_, y = (j + (up ? 2 : 1) / 3) / m_, k = [1 - x - y, x, y], u = k[0] * glb.uv[v[0] * 4] + x * glb.uv[v[1] * 4] + y * glb.uv[v[2] * 4], s = k[0] * glb.uv[v[0] * 4 + 1] + x * glb.uv[v[1] * 4 + 1] + y * glb.uv[v[2] * 4 + 1]; let c = own; if (q.tBase && q.tBase.set === 0 && !table[mt].set0) { const g_ = at(q.tBase, u, s); c = c.map((z, i) => z * BV.toLinear(g_[i])); } if (q.tStain) { const g_ = at(q.tStain, u, s); c = c.map((z, i) => (z * BV.toLinear(g_[i])) / 0.8); } for (let i = 0; i < 3; i++) { const o = (t * 3 + i) * 5, z = w_ * k[i]; share[o] += c[0] * z; share[o + 1] += c[1] * z; share[o + 2] += c[2] * z; share[o + 3] += (ao[v[i]] * 0.3 + aoT[t] * 0.7) * z; share[o + 4] += z; } }
    }
    const store = ({ mesh: q, err }, level) => {
      const mean_ = new Map(); if (q.go || !level) for (let c = 0; c < n * 3; c++) { const o = c * 5; if (!share[o + 4]) continue; const k = (q.go ? q.go[w.tri[c]] : w.tri[c]) * 1024 + tm[(c / 3) | 0]; let s = mean_.get(k); if (!s) mean_.set(k, (s = [0, 0, 0, 0, 0])); for (let i = 0; i < 5; i++) s[i] += share[o + i]; } for (const s of mean_.values()) { s[5] = srgb(s[0] / s[4]) | (srgb(s[1] / s[4]) << 8) | (srgb(s[2] / s[4]) << 16); s[6] = Math.round(s[3] / s[4]); }
      const T = q.mat.length, order = []; for (const want of [0, 1]) for (let t = 0; t < T; t++) if ((table[q.mat[t]].glass ? 1 : 0) === want) order.push(t); let solid = 0; for (let t = 0; t < T; t++) if (!table[q.mat[t]].glass) solid++;
      const size = 1 << Math.ceil(Math.log2(T * 3 * 1.5 + 16)), tab = new Int32Array(size).fill(-1), out = new DataView(new ArrayBuffer(T * 3 * STRIDE)), u32 = new Uint32Array(out.buffer), idx = new Uint32Array(T * 3); let m_ = 0; const row = new Uint32Array(5), r16 = new Uint16Array(row.buffer), r8 = new Uint8Array(row.buffer), i8 = new Int8Array(row.buffer), q16 = (x) => Math.max(0, Math.min(65535, Math.round(x * 65535)));
      for (let i = 0; i < T * 3; i++) {
        const t = order[(i / 3) | 0], c = t * 3 + (i % 3), p = q.tri[c] * 3, v = q.src[c], mt = q.mat[t]; r16[0] = q16((q.P[p] - box0[0]) / span); r16[1] = q16((q.P[p + 1] - box0[1]) / span); r16[2] = q16((q.P[p + 2] - box0[2]) / span); r16[3] = q.part[t];
        i8[8] = Math.round(q.nor[c * 3] * 127); i8[9] = Math.round(q.nor[c * 3 + 1] * 127); i8[10] = Math.round(q.nor[c * 3 + 2] * 127); const told = mean_.get(q.tri[c] * 1024 + mt), all_ = level ? told : null; { let a_ = ao[v]; if (all_) a_ = all_[6]; else if (!level) { const o = q.tri[c]; if (o < w.n && midA[o] > 0) { const k = Math.min(0.85, Math.sqrt(midA[o] / midN[o]) / 0.3); a_ = a_ * (1 - k) + (mid_[o] / midA[o]) * k; } } r8[11] = Math.round(a_); } row[3] = told ? told[5] : colourOf(v, mt); r8[15] = mt; if (tiled[mt]) { r16[8] = q16((q.uv[c * 2] - u0[0]) / uSpan); r16[9] = q16((q.uv[c * 2 + 1] - u0[1]) / uSpan); } else row[4] = 0;
        let h = (Math.imul(row[0], 73856093) ^ Math.imul(row[1], 19349663) ^ Math.imul(row[2], 83492791) ^ Math.imul(row[3], 2654435761) ^ Math.imul(row[4], 1597334677)); h = (h ^ (h >>> 15)) & (size - 1);
        for (;;) { const s = tab[h]; if (s < 0) { tab[h] = m_; u32.set(row, m_ * 5); idx[i] = m_++; break; } const o = s * 5; if (u32[o] === row[0] && u32[o + 1] === row[1] && u32[o + 2] === row[2] && u32[o + 3] === row[3] && u32[o + 4] === row[4]) { idx[i] = s; break; } h = (h + 1) & (size - 1); }
      }
      const wide = m_ > 65535, I = wide ? idx : Uint16Array.from(idx); return { v: new Uint8Array(out.buffer, 0, m_ * STRIDE), i: new Uint8Array(I.buffer), head: { verts: m_, count: T * 3, solid: solid * 3, wide: wide ? 1 : 0, err: +err.toFixed(4) } };
    };
    const done = levels.map(store), lamps = lampsOf(glb, tv.subarray(0, n * 3), tp, tm.subarray(0, n), table);
    const head = { v: 1, id: entry.id, lo: glb.lo.map((x) => +x.toFixed(4)), hi: glb.hi.map((x) => +x.toFixed(4)), box: [...box0, span], uv: [...u0, uSpan], parts: parts.map((p) => ({ kind: p.kind, at: p.at.map((x) => +x.toFixed(4)), axis: p.axis.map((x) => +x.toFixed(4)), r: +p.r.toFixed(4), steer: p.steer || 0, rate: p.rate || 1 })), mats: table.map(({ lens, base, trans, set0, ...q }) => q), tiles, lamps, water: glb.waterline ?? null, flies: flies ? 1 : 0 };
    const file = async (which) => { const list = which.map((i) => done[i]), j_ = new TextEncoder().encode(JSON.stringify({ ...head, first: which[0], levels: list.map((x) => x.head) })), pad = (k) => (4 - (k % 4)) % 4; let size = 8 + j_.length + pad(j_.length); for (const x of list) size += x.v.length + x.i.length + pad(x.i.length); const o = new Uint8Array(size), d = new DataView(o.buffer); d.setUint32(0, 0x31524146, true); d.setUint32(4, j_.length, true); o.set(j_, 8); let p = 8 + j_.length + pad(j_.length); for (const x of list) { o.set(x.v, p); p += x.v.length; o.set(x.i, p); p += x.i.length + pad(x.i.length); } return pack(o); };
    const res = { far: await file([1, 2, 3]), near: await file([0]), pics, say }; say.all = Math.round(performance.now() - t0); say.err = done.map((x) => x.head.err).join(' '); say.kb = [res.far.length >> 10, res.near.length >> 10].join(' ');
    return res;
  };
  BV.farBits = { look, weld, pick, pieces, simplify, LENS, LEAF, MOST, srgb };
})();
