// Tools that leave marks on the car: mud that lands and runs down, dust,
// scratches, a hammer, a hose. And driving, which throws up mud by itself.
'use strict';
(() => {
  const BV = window.BV, { V, M } = BV, clamp = (x, a, b) => Math.max(a, Math.min(b, x));

  // The outside of the car for the processor: the nearest place on it.
  class Skin {
    constructor(car) {
      const { pos, idx } = car.glb, cell = (this.cell = 0.06), size = (this.size = 1 << 17), hash = this.hash;
      const parts = car.list.filter((p) => !p.group.wheel && !p.group.belt && car.mats[p.mat].surface > 0 && car.mats[p.mat].surface !== 5);
      this.car = car; this.start = new Uint32Array(size + 1); this.mark = null;
      const each = (f) => {
        for (const q of parts) for (let i = q.first; i < q.first + q.count; i += 3) {
          const a = idx[i] * 3, b = idx[i + 1] * 3, c = idx[i + 2] * 3;
          const x0 = Math.floor(Math.min(pos[a], pos[b], pos[c]) / cell), x1 = Math.floor(Math.max(pos[a], pos[b], pos[c]) / cell), y0 = Math.floor(Math.min(pos[a + 1], pos[b + 1], pos[c + 1]) / cell), y1 = Math.floor(Math.max(pos[a + 1], pos[b + 1], pos[c + 1]) / cell), z0 = Math.floor(Math.min(pos[a + 2], pos[b + 2], pos[c + 2]) / cell), z1 = Math.floor(Math.max(pos[a + 2], pos[b + 2], pos[c + 2]) / cell);
          for (let x = x0; x <= x1; x++) for (let y = y0; y <= y1; y++) for (let z = z0; z <= z1; z++) f(hash(x, y, z), i);
        }
      };
      each((h) => this.start[h + 1]++); for (let i = 0; i < size; i++) this.start[i + 1] += this.start[i];
      const at = this.start.slice(0, size); this.items = new Uint32Array(this.start[size]); each((h, i) => { this.items[at[h]++] = i; });
    }
    hash(x, y, z) { return ((Math.imul(x, 73856093) ^ Math.imul(y, 19349663) ^ Math.imul(z, 83492791)) >>> 0) & ((1 << 17) - 1); }
    // The nearest place within `max` metres that faces about the same way.
    near(p, max, n) {
      const { pos, idx, nor } = this.car.glb, c = this.cell; let best = max * max, out = null;
      for (let x = Math.floor((p[0] - max) / c); x <= Math.floor((p[0] + max) / c); x++) for (let y = Math.floor((p[1] - max) / c); y <= Math.floor((p[1] + max) / c); y++) for (let z = Math.floor((p[2] - max) / c); z <= Math.floor((p[2] + max) / c); z++) {
        const h = this.hash(x, y, z);
        for (let k = this.start[h]; k < this.start[h + 1]; k++) {
          const i = this.items[k], a = idx[i], b = idx[i + 1], d = idx[i + 2];
          if (n && nor[a * 4] * n[0] + nor[a * 4 + 1] * n[1] + nor[a * 4 + 2] * n[2] < 6000) continue;
          const [u, v] = close(p, pos, a * 3, b * 3, d * 3), w = 1 - u - v;
          const qx = pos[a * 3] * w + pos[b * 3] * u + pos[d * 3] * v, qy = pos[a * 3 + 1] * w + pos[b * 3 + 1] * u + pos[d * 3 + 1] * v, qz = pos[a * 3 + 2] * w + pos[b * 3 + 2] * u + pos[d * 3 + 2] * v;
          const e = (qx - p[0]) ** 2 + (qy - p[1]) ** 2 + (qz - p[2]) ** 2; if (e < best) { best = e; out = { p: [qx, qy, qz], i, u, v }; }
        }
      }
      if (out) { const a = idx[out.i] * 4, b = idx[out.i + 1] * 4, d = idx[out.i + 2] * 4, w = 1 - out.u - out.v; out.n = V.unit([0, 1, 2].map((k) => nor[a + k] * w + nor[b + k] * out.u + nor[d + k] * out.v)); }
      return out;
    }
  }
  // The place of a triangle that is nearest to a point, as two shares.
  function close(p, P, a, b, c) {
    const ax = P[a], ay = P[a + 1], az = P[a + 2], ux = P[b] - ax, uy = P[b + 1] - ay, uz = P[b + 2] - az, vx = P[c] - ax, vy = P[c + 1] - ay, vz = P[c + 2] - az, wx = p[0] - ax, wy = p[1] - ay, wz = p[2] - az;
    const uu = ux * ux + uy * uy + uz * uz, uv = ux * vx + uy * vy + uz * vz, vv = vx * vx + vy * vy + vz * vz, uw = ux * wx + uy * wy + uz * wz, vw = vx * wx + vy * wy + vz * wz, d = uu * vv - uv * uv;
    if (d > 1e-16) { const s = (vv * uw - uv * vw) / d, t = (uu * vw - uv * uw) / d; if (s >= 0 && t >= 0 && s + t <= 1) return [s, t]; }
    const s1 = clamp(uw / (uu || 1), 0, 1), t1 = clamp(vw / (vv || 1), 0, 1), ex = vx - ux, ey = vy - uy, ez = vz - uz, r = clamp(((wx - ux) * ex + (wy - uy) * ey + (wz - uz) * ez) / (ex * ex + ey * ey + ez * ez || 1), 0, 1);
    const far = (s, t) => (wx - ux * s - vx * t) ** 2 + (wy - uy * s - vy * t) ** 2 + (wz - uz * s - vz * t) ** 2, A = far(s1, 0), B = far(0, t1), C = far(1 - r, r);
    return A <= B && A <= C ? [s1, 0] : B <= C ? [0, t1] : [1 - r, r];
  }

  BV.TOOLS = {
    mud: { name: 'Throw mud', hint: 'Click or drag on the car. Wet mud runs down.', size: [0.05, 0.12, 0.26], strength: 0.85 },
    dust: { name: 'Dust brush', hint: 'Drag on the car to lay dust on it.', size: [0.08, 0.20, 0.45], strength: 0.45 },
    scratch: { name: 'Scratch', hint: 'Drag on paint. Strong goes down to bare steel.', size: [0.004, 0.009, 0.035], strength: 0.75 },
    dent: { name: 'Dent hammer', hint: 'Click on the body to hit it.', size: [0.05, 0.11, 0.24], strength: 0.6 },
    wash: { name: 'Hose', hint: 'Drag over the dirt to rinse it off.', size: [0.08, 0.18, 0.40], strength: 0.7 },
  };

  class Tools {
    constructor(app) { this.app = app; this.on = null; this.size = {}; this.force = {}; for (const k in BV.TOOLS) { this.size[k] = 0.45; this.force[k] = BV.TOOLS[k].strength; } this.runs = []; this.r = BV.chance(Date.now() & 0xffff); this.last = null; this.seed = 1; this.step = this.step.bind(this); this.dry = this.dry.bind(this); }
    pick(name) { this.on = this.on === name ? null : name; this.app.tell('tool'); }
    // The radius of a tool in metres, from its slider.
    radius(kind = this.on) { const [a, b, c] = BV.TOOLS[kind].size, t = this.size[kind]; return t < 0.45 ? a * Math.pow(b / a, t / 0.45) : b * Math.pow(c / b, (t - 0.45) / 0.55); }
    skin(car) { return car.skin || (car.skin = new Skin(car)); }

    begin(car, hit) { this.car = car; this.last = null; this.since = 0; if (this.on === 'wash' && (car.level.mud > 0.002 || car.level.dust > 0.002)) { car.settle(); this.app.tell('levels'); } this.move(car, hit); }
    move(car, hit) {
      const kind = this.on, r = this.radius(), k = this.force[kind], was = this.last, rnd = this.r; if (!hit) { this.last = null; return; }
      const surf = hit.mat.surface; if (!surf) { this.last = null; return; }
      const gap = was ? V.len(V.sub(hit.p, was.p)) : 0, joined = was && gap < Math.max(0.3, r * 4) && V.dot(was.n, hit.n) > 0.1;
      if (kind === 'dent') {
        if (was) return; this.last = hit;
        if (hit.prim.group.wheel || hit.prim.group.belt || surf < 1 || surf > 3) { this.app.tell('hint', 'The hammer only bends the body.'); return; }
        // A blow lands a little off, and the sheet around it gives.
        car.own.push({ p: hit.rest, n: V.mul(hit.restN, -1), r: r * (0.85 + 0.3 * rnd()), d: Math.min(0.06, r * (0.10 + 0.22 * k) * (0.8 + 0.4 * rnd())) });
        if (car.own.length > 60) car.own.shift(); car.dents(); this.chips(car, hit, r, k); this.app.redraw(); return;
      }
      if (kind === 'scratch') {
        if (surf > 3) { this.app.tell('hint', surf === 4 ? 'Glass does not scratch.' : 'Rubber does not scratch.'); this.last = null; return; }
        if (joined && gap > 0.0015) { car.mark('scratch', [{ a: was.p, b: hit.p, r, k: 0.42 + 0.58 * k, n: hit.n, seed: this.seed }]); this.last = hit; } else if (!joined) { this.seed = 1 + Math.floor(rnd() * 900); this.last = hit; }
        this.app.redraw(); return;
      }
      const every = kind === 'mud' ? r * 0.75 : r * 0.35; if (joined && gap < every) return;
      const n = joined ? Math.min(12, Math.max(1, Math.round(gap / every))) : 1, list = [];
      for (let i = 1; i <= n; i++) {
        const p = joined ? V.mix(was.p, hit.p, i / n) : hit.p, off = kind === 'mud' ? 0.35 * r : 0.1 * r, a = rnd() * 6.283, u = V.unit(V.cross(hit.n, Math.abs(hit.n[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0])), w = V.cross(hit.n, u), q = V.add(p, V.add(V.mul(u, Math.cos(a) * off * rnd()), V.mul(w, Math.sin(a) * off * rnd())));
        if (kind === 'mud') { const big = r * (0.65 + 0.7 * rnd()); list.push({ a: q, r: big, k: 0.55 + 0.45 * k, n: hit.n, seed: Math.floor(rnd() * 900) }); if (!hit.prim.group.wheel && !hit.prim.group.belt) this.drip(car, q, hit.n, big, 'mud', k); }
        else if (kind === 'dust') list.push({ a: q, r, k: 0.05 + 0.20 * k, n: hit.n, seed: rnd() * 40 });
        else { list.push({ a: q, r, k: 0.10 + 0.45 * k, n: hit.n, seed: rnd() * 40 }); if (!hit.prim.group.wheel && !hit.prim.group.belt && rnd() < 0.75) this.drip(car, q, hit.n, r, 'wash', k); }
      }
      car.mark(kind, list); this.last = hit;
      if (kind === 'mud') { car.wet = 1; this.wait = 2.5; this.app.live.add(this.dry); }
      if (kind === 'wash') { car.shower = Math.min(0.62, Math.max(car.shower || 0, 0.25) + 0.05); car.stand = car.stand === undefined ? car.level.water : car.stand; car.level.water = Math.max(car.stand, car.shower); this.rain = 1.2; this.app.live.add(this.dry); }
      this.app.redraw();
    }
    end() { this.last = null; }
    // Paint cracks off where the hammer lands.
    chips(car, hit, r, k) { if (hit.mat.surface !== 1 || k < 0.35) return; const u = V.unit(V.cross(hit.n, Math.abs(hit.n[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0])), w = V.cross(hit.n, u), list = []; for (let i = 0; i < 2 + 4 * k; i++) { const a = this.r() * 6.283, b = a + (this.r() - 0.5) * 1.2, e = r * (0.05 + 0.10 * this.r()), f = r * (0.12 + 0.30 * this.r()); list.push({ a: V.add(hit.p, V.add(V.mul(u, Math.cos(a) * e), V.mul(w, Math.sin(a) * e))), b: V.add(hit.p, V.add(V.mul(u, Math.cos(b) * f), V.mul(w, Math.sin(b) * f))), r: 0.0055 + 0.004 * this.r(), k: 0.35 + 0.55 * k * this.r(), n: hit.n, seed: this.r() * 90 }); } car.mark('scratch', list); }

    // Something wet that runs down the surface until it is used up.
    drip(car, p, n, r, kind, k) {
      if (this.runs.length > 60) return; const rnd = this.r, many = kind === 'mud' ? 1 + (rnd() < 0.5 ? 1 : 0) + (r > 0.12 ? 1 : 0) : 1;
      for (let i = 0; i < many; i++) {
        const a = -Math.PI / 2 + (rnd() - 0.5) * 2.2, side = V.unit(V.cross([0, 1, 0], n)), at = V.add(p, V.add(V.mul(V.len(side) > 0.1 ? side : [1, 0, 0], Math.cos(a) * r * 0.42), [0, Math.sin(a) * r * 0.30, 0]));
        this.runs.push(kind === 'mud' ? { car, kind, p: at, n, r: 0.007 + 0.010 * rnd() * (0.5 + k), left: (0.05 + 0.26 * rnd() * rnd()) * (0.6 + r * 5), long: 0, v: 0.10 + 0.22 * rnd(), wait: rnd() * 0.35, seed: rnd() * 90 } : { car, kind, p: at, n, r: 0.012 + 0.022 * rnd(), left: 0.25 + 0.9 * rnd(), long: 0, v: 0.55 + 0.6 * rnd(), wait: rnd() * 0.12, seed: rnd() * 90 });
      }
      this.app.live.add(this.step); this.app.wake();
    }
    step(dt) {
      const marks = new Map(), keep = []; let budget = 26;
      for (const d of this.runs) {
        if (d.wait > 0) { d.wait -= dt; keep.push(d); continue; }
        if (budget <= 0) { keep.push(d); continue; }
        const skin = this.skin(d.car); let go = d.v * dt, alive = true; const from = d.p;
        while (go > 1e-5 && alive) {
          const down = V.sub([0, -1, 0], V.mul(d.n, -d.n[1])), steep = V.len(down); if (steep < 0.30) { alive = false; break; }
          const s = Math.min(0.010, go), wob = d.kind === 'mud' ? 0.10 : 0.16, way = V.unit(V.add(V.mul(down, 1 / steep), V.mul(V.cross(d.n, V.mul(down, 1 / steep)), Math.sin(d.long * 60 + d.seed) * wob)));
          const hit = skin.near(V.add(d.p, V.mul(way, s)), 0.022, d.n); budget--;
          if (!hit || hit.n[1] < -0.45) { alive = false; break; }
          d.p = hit.p; d.n = hit.n; d.long += s; go -= s; if (d.long > d.left) alive = false;
        }
        const t = Math.min(1, d.long / d.left), list = marks.get(d.car) || marks.set(d.car, []).get(d.car), far = V.len(V.sub(d.p, from));
        // It gets thinner and slower, and ends in a drop.
        if (far > 1e-4) list.push(d.kind === 'mud' ? { kind: 'mud', a: from, b: d.p, r: (d.r * (1.25 - 0.55 * t)) / 0.6, k: 0.62 * Math.min(1, far / 0.004) + 0.12, n: d.n, seed: d.seed } : { kind: 'wash', a: from, b: d.p, r: d.r * (1.1 - 0.4 * t), k: 0.20, n: d.n, seed: d.seed });
        if (d.kind === 'mud') d.v *= Math.pow(0.35, dt); if (d.kind === 'mud' && d.v < 0.02) alive = false;
        if (alive) keep.push(d); else if (d.kind === 'mud' && far > 1e-4) list.push({ kind: 'mud', a: d.p, r: d.r * 2.1, k: 0.8, n: d.n, seed: d.seed + 7 });
      }
      this.runs = keep;
      for (const [car, list] of marks) for (const kind of ['mud', 'wash']) { const some = list.filter((m) => m.kind === kind); if (some.length) car.mark(kind, some); }
      return keep.length ? true : false;
    }
    // Mud dries and drops of water go, a while after the last splash.
    dry(dt) {
      let more = false; this.wait = Math.max(0, (this.wait || 0) - dt); this.rain = Math.max(0, (this.rain || 0) - dt);
      for (const s of this.app.slots) {
        const c = s.car; if (!c) continue;
        if (c.wet > 0 && !this.app.driving) { more = true; if (!this.wait) c.wet = Math.max(0, c.wet - dt / 14); }
        if (c.shower > 0) { more = true; if (!this.rain) { c.shower = Math.max(0, c.shower - dt / 11); c.run += dt * 0.012; c.level.water = Math.max(c.stand || 0, c.shower); if (!c.shower) { c.level.water = c.stand || 0; c.stand = undefined; } } }
      }
      if (this.app.driving) more = true; this.beat = (this.beat || 0) + dt; if (this.beat > 0.12 || !more) { this.beat = 0; this.app.tell('levels'); }
      return more;
    }
    clean(car) { this.runs = this.runs.filter((d) => d.car !== car); Object.assign(car.level, { mud: 0, dust: 0, scratches: 0, dents: 0, water: 0 }); car.wet = 0; car.shower = 0; car.stand = undefined; car.clearWear(); this.app.tell('levels'); this.app.redraw(); }
  }

  // Driving on the spot: wheels and tracks turn, the ground runs by, mud flies.
  // `v`: how fast a car goes; what has belts goes as much of its own speed.
  class Drive {
    constructor(app) { this.app = app; this.v = 0; this.t = 0; this.hz = 60; this.steps = []; this.go = this.go.bind(this); }
    toggle() { const a = this.app; a.driving = !a.driving; a.brake('drive', !a.driving && a.auto && this.v > 1); if (a.driving) { for (const s of a.slots) if (s.car) s.car.wet = Math.max(s.car.wet, 0.4); a.live.add(a.tools.dry); } a.live.add(this.go); a.tell('state'); a.wake(); }
    go(dt) {
      const a = this.app, want = a.driving ? 13 : 0; this.v += (want - this.v) * (1 - Math.exp(-dt * (a.driving ? 0.9 : 1.6))); if (!a.driving && this.v < 0.15) this.v = 0;
      this.t += dt; if (this.steps.push(dt) >= 24) { const hz = 1.05 / this.steps.sort((p, q) => p - q)[20]; this.hz = [240, 165, 144, 120, 90, 75].find((x) => x <= hz) || 60; this.steps = []; }
      const t = this.t, full = this.v / 13, wave = (f, p) => Math.sin(t * f + p); let turning = false;
      for (const s of a.slots) {
        const c = s.car; if (!c) continue; if (c.pitch) c.top += (BV.Belt.pace(c, this.hz) - c.top) * (1 - Math.exp(-dt * 1.5)); const l = c.level, soft = clamp(c.size[1] / 1.5, 0.7, 1.6) * (c.tracks ? Math.min(1, c.big) : 1), v = full * c.top, h = Math.min(1, v / 13), most = c.pitch ? 0.4 * c.pitch : 1e9, step = Math.min(v * dt, most);
        c.spin += step; c.far += step; c.pace = v * 0.016; c.lane = [(c.lane[0] + step * Math.sin(c.heading)) % 1000, (c.lane[1] + step * Math.cos(c.heading)) % 1000];
        // In a bend the belt outside runs faster, on the spot they run against each other.
        const T = c.tracks; if (T && T.two) {
          const want = T.spins && !a.driving && full < 0.05 ? (0.5 * c.top * c.steer) / (34 * Math.PI / 180) : 0; c.turning += (want - c.turning) * (1 - Math.exp(-dt * 4)); if (!want && Math.abs(c.turning) < 0.01 * c.top) c.turning = 0;
          const b = v * T.bend * Math.tan(c.steer) + c.turning; const by = clamp(b * dt, -most, most); c.twist += by; c.heading = (c.heading + (2 * by) / T.wide) % (2 * Math.PI); c.bent = b * 0.016; if (want || c.turning) turning = true;
        }
        c.sway = h > 0.004 ? [h * soft * (0.0045 * wave(9.1, 0) * wave(2.3, 1) + 0.0035 * wave(14.7, 2)), h * soft * (0.0022 * wave(6.3, 0.5) + 0.0014 * wave(11.9, 1.7)) + (a.driving ? -0.004 : 0.007) * h * (1 - h) * 4] : null;
        if (a.driving) { l.mud = Math.min(0.92, l.mud + dt * full * 0.045 * (1.05 - l.mud)); l.dust = Math.min(0.55, l.dust + dt * full * 0.006); c.wet = Math.min(1, c.wet + dt * 0.5); }
        c.pose();
      }
      a.tell('drive'); if (this.v === 0 && !a.driving && !turning) { for (const s of a.slots) if (s.car) { s.car.sway = null; s.car.pace = s.car.bent = 0; s.car.pose(); } a.brake('drive', false); a.tell('drive'); return false; }
      return true;
    }
  }
  Object.assign(BV, { Skin, Tools, Drive });
})();
