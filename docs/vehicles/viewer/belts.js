// Belts that run (CONTRACT.md, "Belts that run"): the links of a track go round
// with the way driven. All links of a belt are one mesh, drawn at once; a small
// picture says for every link how far it has turned and gone from where it lies
// at rest. Corners, light and painted wear stay those of the link.
'use strict';
(() => {
  const BV = window.BV, { V, M } = BV, RAD = Math.PI / 180, less = (a) => a - 360 * Math.round(a / 360), round = (x) => x - Math.floor(x);

  class Belt {
    // `m`: where its node stands at rest, `up`: the part it hangs on, if that moves.
    constructor(name, told, m, up, links) {
      Object.assign(this, { name, up, n: links, m, back: M.inv(m), way: told.path, long: told.length, pitch: told.length / links, axis: V.unit(M.dir(m, [1, 0, 0])), side: 0, x: m[12], d: 0, was: null, row: 0 });
      const r = Array.isArray(told.range) ? told.range : []; this.top = r[1] > 0 ? r[1] : 13;
    }
    // The place after `u` rounds: y, z and the turn in degrees, seen from the node.
    at(u) {
      const P = this.way, f = round(u) * P.length, i = Math.min(P.length - 1, Math.floor(f)), t = f - i, a = P[i], b = P[(i + 1) % P.length];
      return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + less(b[2] - a[2]) * t];
    }
    // What carries link `k` from its rest to where it is after `d` metres: a turn
    // (x, y, z, w) and a way, in the vehicle's space.
    carry(k, d = this.d) {
      const u = k / this.n, a = this.at(u), b = this.at(u + d / this.long), h = less(b[2] - a[2]) * RAD * 0.5, s = Math.sin(h), q = [this.axis[0] * s, this.axis[1] * s, this.axis[2] * s, Math.cos(h)];
      const from = M.at(this.m, [0, a[0], a[1]]), to = M.at(this.m, [0, b[0], b[1]]); return { q, t: V.sub(to, spin(q, from)) };
    }
    matrix(k) { const { q, t } = this.carry(k), c = [[1, 0, 0], [0, 1, 0], [0, 0, 1]].map((e) => spin(q, e)); return new Float32Array([...c[0], 0, ...c[1], 0, ...c[2], 0, ...t, 1]); }
    // Into its line of the picture. False when nothing is new.
    write(out, wide) {
      if (this.was === this.d) return false; this.was = this.d;
      for (let k = 0, o = this.row * wide * 4; k < this.n; k++, o += 8) { const { q, t } = this.carry(k); out.set(q, o); out.set(t, o + 4); }
      return true;
    }
    // Which light the links have now: by how many places they have moved on.
    get shift() { return round(this.d / this.long) * this.n; }

    // The corners in the order of the links; null when they are already.
    static order(link) { let ok = true; for (let i = 1; i < link.length && ok; i++) ok = link[i] >= link[i - 1]; return ok ? null : Uint32Array.from(link, (_, i) => i).sort((a, b) => link[a] - link[b] || a - b); }
    // How many corners a link has when all are made alike, corner by corner; 0
    // when they are not: then every link keeps the light it was made in.
    alike(pos, v0, link) {
      const n = link.length, s = n / this.n; if (s !== Math.floor(s) || !s) return 0;
      const own = (v) => { const a = this.at(link[v] / this.n), p = M.at(this.back, [pos[(v0 + v) * 3], pos[(v0 + v) * 3 + 1], pos[(v0 + v) * 3 + 2]]), y = p[1] - a[0], z = p[2] - a[1], c = Math.cos(a[2] * RAD), r = Math.sin(a[2] * RAD); return [p[0], y * c + z * r, z * c - y * r]; }, first = [];
      for (let v = 0; v < n; v++) { if (link[v] !== Math.floor(v / s)) return 0; const p = own(v); if (v < s) first.push(p); else if (V.len(V.sub(p, first[v % s])) > 0.004) return 0; }
      return s;
    }

    // Does a wheel run in this belt? Then: how far from its axle the belt goes
    // where it is laid round it. 0: it only rolls on it. null: it is not in it.
    hold(at) {
      const c = M.at(this.back, at), P = this.way, n = P.length; let in_ = false, least = 1e9;
      const d = P.map(([y, z], i) => { const [y2, z2] = P[(i + 1) % n], a = y - c[1], b = y2 - c[1]; if (a > 0 !== b > 0 && z + ((z2 - z) * a) / (a - b) > c[2]) in_ = !in_; const l = Math.hypot(a, z - c[2]); least = Math.min(least, l); return l; });
      if (!in_) return null; let turn = 0, sum = 0, k = 0;
      for (let i = 0; i < n; i++) { const j = (i + 1) % n; if (d[i] > least * 1.02 + 0.003 || d[j] > least * 1.02 + 0.003) continue; turn += Math.abs(less(P[j][2] - P[i][2])); sum += d[i]; k++; }
      return turn > 50 ? sum / k : 0;
    }
    // The part of it that lies on the ground: how long that is.
    get lies() { const low = Math.min(...this.way.map((p) => p[0])), z = this.way.filter((p) => p[0] < low + 0.006).map((p) => p[1]); return Math.max(this.pitch, Math.max(...z) - Math.min(...z)); }
  }
  function spin(q, v) { const c = V.add(V.cross(q, v), V.mul(v, q[3])); return V.add(v, V.mul(V.cross(q, c), 2)); }

  // What belongs to a vehicle with belts: the picture of its links, the wheels
  // inside, and how it steers.
  Belt.harness = (car, idx, pos) => {
    const gs = car.groups.filter((q) => q.belt); car.belts = gs.map((q) => q.belt); if (!gs.length) return; const g = car.g, reach = (q) => { let a = 1e9, b = -1e9; for (const p of q.prims) for (let i = p.first; i < p.first + p.count; i += 3) { const x = pos[idx[i] * 3]; if (x < a) a = x; if (x > b) b = x; } return [a, b]; };
    gs.forEach((q, i) => { const b = q.belt, [lo, hi] = reach(q); b.row = i; b.x = (lo + hi) / 2; b.half = (hi - lo) / 2; });
    const xs = car.belts.map((b) => b.x), mid = (Math.min(...xs) + Math.max(...xs)) / 2; for (const b of car.belts) b.side = Math.abs(b.x - mid) < 0.02 ? 0 : b.x > mid ? -1 : 1;
    // A wheel goes by the belt it is in, as the file says it: once round while the belt goes `around` metres.
    for (const m of car.moves) { const b = m.inside && car.belts.find((q) => q.name === m.inside.node); if (b) { m.belt = b; m.reach = m.inside.around / (2 * Math.PI); } }
    // Where it says nothing the place tells; one that is as wide as the vehicle goes by both.
    for (const q of car.groups) {
      const m = q.move; if (!m || m.by !== 'wheel' || m.belt || !q.prims.length) continue; const [lo, hi] = reach(q), x = (lo + hi) / 2, near = car.belts.map((b) => [b, b.hold(m.at)]).filter((e) => e[1] !== null).sort((a, b) => Math.abs(a[0].x - x) - Math.abs(b[0].x - x))[0];
      if (!near) continue; m.belt = near[0]; m.both = lo < near[0].x - near[0].half && hi > near[0].x + near[0].half && lo < mid && hi > mid; if (near[1]) m.reach = near[1];
    }
    const wide = 2 * Math.max(...car.belts.map((b) => b.n)); car.links = new Float32Array(wide * gs.length * 4); car.tBelt = g.texture({ w: wide, h: gs.length, format: 'RGBA32F', nearest: true });
    // One belt may go only so far from picture to picture that the eye sees
    // which way it runs: faster, its links would seem to go backwards.
    car.pitch = Math.min(...car.belts.map((b) => b.pitch)); car.most = Math.min(13, ...car.belts.map((b) => b.top)); car.top = Belt.pace(car, 60);
    const two = car.belts.some((b) => b.side < 0) && car.belts.some((b) => b.side > 0), steered = car.groups.some((q) => q.wheel && q.front) || car.moves.some((m) => m.by === 'steer');
    // `bend`: how much faster and slower the two sides are in a bend; `spins`: it turns on the spot.
    car.tracks = { two, spins: two && !steered, wide: Math.max(...xs) - Math.min(...xs), bend: two ? Math.min(1, (Math.max(...xs) - Math.min(...xs)) / 2 / Math.max(...car.belts.map((b) => b.lies)) * (steered ? 0.4 : 1)) : 0 };
  };
  // A quarter of a link from picture to picture shows best which way it runs.
  Belt.pace = (car, hz) => Math.min(car.most, (hz / 4) * car.pitch);
  // All of them to where the way driven has brought them.
  Belt.pull = (car) => {
    let any = false; for (const b of car.belts) { b.d = car.spin + b.side * car.twist; any = b.write(car.links, car.tBelt.w) || any; } if (!any) return;
    const gl = car.g.gl; gl.activeTexture(car.g.spare); gl.bindTexture(gl.TEXTURE_2D, car.tBelt); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, car.tBelt.w, car.tBelt.h, gl.RGBA, gl.FLOAT, car.links);
  };
  // What the card has to know of a piece: its line in the picture (0: no belt),
  // how many links, how many corners a link has, and how far they have moved on.
  const NONE = [0, 0, 0, 0]; Belt.told = (q) => { const b = q.group.belt; return b ? [b.row + 1, b.n, q.stride || 0, b.shift] : NONE; };

  BV.Belt = Belt;
})();
