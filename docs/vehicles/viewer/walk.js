// On foot through a building: W A S D walk, doors open at a press, one sits down
// where the file has a seat.
'use strict';
(() => {
  const BV = window.BV, { V } = BV, { h, button, say, press } = BV.dom, P = BV.Ui.prototype, { opens, partRest: rest, partWide: wide, partOpen: open, partOne: one } = BV;
  const EYE = 1.65, WIDE = 0.23, STEP = 0.30, HEIGHTS = [0.36, 0.85, 1.30, 1.62], TIGHT = 0.95;
  const KEYS = { w: [0, 1], arrowup: [0, 1], s: [0, -1], arrowdown: [0, -1], a: [-1, 0], arrowleft: [-1, 0], d: [1, 0], arrowright: [1, 0] };

  class Walk {
    constructor(app) {
      this.app = app; this.on = false; this.keys = new Set(); this.go = this.go.bind(this); this.seat = { name: 'On foot', eye: [0, EYE, 0], to: null }; this.near = null;
      const words = (t) => t && t.matches && t.matches('textarea,input[type=text],input[type=color]');
      window.addEventListener('keydown', (e) => { if (!this.on || e.ctrlKey || e.metaKey || e.altKey || words(e.target)) return; const k = e.key.toLowerCase(); if (k === 'shift') { this.keys.add(k); return; } if (k in KEYS) this.keys.add(k); else if (k === 'e') { if (!e.repeat) this.use(); } else return; e.preventDefault(); e.stopImmediatePropagation(); this.stir(); }, true);
      window.addEventListener('keyup', (e) => this.keys.delete(e.key.toLowerCase()), true); window.addEventListener('blur', () => this.keys.clear());
    }
    stir() { this.app.live.add(this.go); this.app.wake(); }

    // Where one stands now, if that is inside; else before the front door.
    start() {
      const a = this.app, c = a.car; if (!c || !c.rooted || !c.tree || a.comparing) return false; this.car = c; this.parts = null; this.keys.clear(); this.v = [0, 0]; this.vy = 0; this.sits = this.slide = null; let yaw = 0, pitch = 0;
      if (a.seat !== null) { const e = a.cam.at; this.p = [e[0], this.floor([e[0], e[1] - 0.2, e[2]]), e[2]]; yaw = a.cam.yaw; pitch = a.cam.pitch; } else {
        const doors = c.moves.filter((m) => /door|gate/i.test(m.title) && !/roof|garage/i.test(m.title)).map((m) => { const q = c.groups.find((g) => g.move === m && g.box), at = q ? V.mul(V.add(q.box.lo, q.box.hi), 0.5) : m.at; return { at, w: (/front|main/i.test(m.title) ? 100 : 0) + at[2] - Math.abs(at[1] - 1.5) * 3 }; }).sort((x, y) => y.w - x.w), x = doors.length ? doors[0].at[0] : c.mid[0];
        this.p = [x, c.ground, Math.max(c.hi[2], doors.length ? doors[0].at[2] : 0) + (c.sort === 'plants' ? 3 : 3.6)]; this.p[1] = this.floor([x, c.ground + 3, this.p[2]]);
      }
      this.tall = EYE; this.on = true; a.viewName = 'cabin'; a.seat = a.seat === null ? 0 : a.seat; a.head = [0, 0, 0]; this.look(); a.fly({ yaw, pitch, at: [...this.seat.eye], fov: 1.1, dist: 0.03 }); a.tell('view'); a.tell('walk'); this.stir(); return true;
    }
    stop() { if (!this.on) return; this.on = false; this.keys.clear(); this.app.live.delete(this.go); this.near = null; this.app.tell('walk'); this.app.tell('near'); }
    look() { this.seat.eye = this.sits ? this.seat.eye : [this.p[0], this.p[1] + this.tall, this.p[2]]; }

    // ---- what stands in the way
    // The moving part a triangle belongs to: points of a part lie together.
    partOf(tri) {
      const c = this.car; if (!this.parts) { this.parts = []; for (const q of c.groups) { const m = opens(q.move); if (!m) continue; for (const p of q.prims) { let a = 1e9, b = -1; for (let i = p.first; i < p.first + p.count; i++) { const v = c.glb.idx[i]; if (v < a) a = v; if (v > b) b = v; } this.parts.push({ a, b, m }); } } this.parts.sort((x, y) => x.a - y.a); }
      const v = BV.corners(c.tree, tri)[0], L = this.parts; let lo = 0, hi = L.length - 1; while (lo <= hi) { const k = (lo + hi) >> 1; if (v < L[k].a) hi = k - 1; else if (v > L[k].b) lo = k + 1; else return L[k].m; } return null;
    }
    // Doors that stand open, or are on their way, let one through.
    cast(o, d, far) { let from = 0; for (let i = 0; i < 7; i++) { const x = BV.cast(this.car.tree, from ? V.add(o, V.mul(d, from)) : o, d, far - from, true); if (!x) return null; const m = this.partOf(x.tri); if (m && open(m)) { from += x.t + 1e-3; continue; } x.t += from; return x; } return null; }
    // The height one stands at: what is not much higher than the feet.
    floor(from) { let y = this.car.ground; for (const [x, z] of [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1]]) { const q = this.cast([from[0] + x * WIDE * 0.55, from[1], from[2] + z * WIDE * 0.55], [0, -1, 0], 60); if (q) y = Math.max(y, from[1] - q.t); } return y; }
    wall(d) {
      const l = Math.hypot(...d), w = [d[0] / l, 0, d[1] / l], p = this.p; let best = null;
      for (const y of HEIGHTS) { if (y > this.tall + 0.02) break; for (const s of [0, -0.85, 0.85]) { const x = this.cast([p[0] - w[2] * s * WIDE, p[1] + y, p[2] + w[0] * s * WIDE], w, l + WIDE * (s ? 0.62 : 1)); if (x && (!best || x.t < best.t)) best = x; } } if (!best) return null;
      const D = this.car.tree.data, t = best.tri, n = V.cross([D[t + 4], D[t + 5], D[t + 6]], [D[t + 8], D[t + 9], D[t + 10]]), k = Math.hypot(n[0], n[2]); return k < 1e-9 ? [-w[0], -w[2]] : [n[0] / k, n[2] / k];
    }
    // A step; along the wall where it stands in the way.
    push(d) { if (Math.hypot(...d) < 1e-7) return; const n = this.wall(d); if (!n) { this.p[0] += d[0]; this.p[2] += d[1]; return; } const k = d[0] * n[0] + d[1] * n[1], s = [d[0] - n[0] * k, d[1] - n[1] * k]; if (Math.hypot(...s) > 1e-6 && !this.wall(s)) { this.p[0] += s[0]; this.p[2] += s[1]; } }

    go(dt) {
      const a = this.app, c = this.car, p = this.p; if (!this.on || a.car !== c || c.gone || a.seat === null) { this.stop(); return false; }
      const y = a.cam.yaw; let x = 0, z = 0; for (const k of this.keys) if (KEYS[k]) { x += KEYS[k][0]; z += KEYS[k][1]; } const goes = x !== 0 || z !== 0;
      if (goes && this.sits && !this.slide) this.rise();
      if (this.slide) {
        const s = this.slide; s.t = Math.min(1, s.t + dt / 0.55); const k = s.t * s.t * (3 - 2 * s.t), turn = Math.atan2(Math.sin(s.yaw - s.yaw0), Math.cos(s.yaw - s.yaw0)); this.seat.eye = V.mix(s.a, s.b, k); if (s.yaw !== null) { a.cam.yaw = s.yaw0 + turn * k; a.cam.pitch = s.pitch0 + (s.pitch - s.pitch0) * k; } a.cam.at = [...this.seat.eye]; if (s.t >= 1) { this.slide = null; if (s.up) this.sits = null; } return true;
      }
      if (this.sits) return false;
      const v = goes ? (this.keys.has('shift') ? 3.9 : 1.8) / Math.hypot(x, z) : 0, k = 1 - Math.exp(-dt * 11), to = [(Math.cos(y) * x - Math.sin(y) * z) * v, (-Math.sin(y) * x - Math.cos(y) * z) * v]; for (const i of [0, 1]) this.v[i] += (to[i] - this.v[i]) * k; const was = [...p], tall = this.tall;
      this.push([this.v[0] * dt, this.v[1] * dt]); const g = this.floor([p[0], p[1] + STEP + 0.02, p[2]]);
      if (g > p[1] + 1e-4) { p[1] = Math.min(g, p[1] + dt * 3); this.vy = 0; } else if (g < p[1] - 1e-4) { if (p[1] - g < 0.36 && !this.vy) p[1] = Math.max(g, p[1] - dt * 3); else { this.vy -= 9.81 * dt; p[1] = Math.max(g, p[1] + this.vy * dt); if (p[1] === g) this.vy = 0; } }
      // Under a slope or a beam one bends down.
      const over = this.cast([p[0], p[1] + 0.85, p[2]], [0, 1, 0], 1.0), high = Math.max(TIGHT, Math.min(EYE, over ? 0.85 + over.t - 0.13 : EYE)); this.tall += (high - this.tall) * (1 - Math.exp(-dt * 9)); if (Math.abs(high - this.tall) < 1e-3) this.tall = high;
      this.look(); a.cam.at = V.add(this.seat.eye, a.head); this.lit(dt);
      return goes || V.len(V.sub(p, was)) > 1e-5 || tall !== this.tall || Math.hypot(...this.v) > 0.02;
    }
    // Where no view of the file looks into a room it gets its light from here.
    lit(dt) {
      this.wait = (this.wait || 0) - dt; if (this.wait > 0) return; this.wait = 0.25; const c = this.car, e = this.seat.eye; if (!c.inRows || c.roomAt(e)) return; const L = (c.roams = c.roams || []); if (L.some((q) => V.len(V.sub(q.eye, e)) < 1.1)) return;
      const up = BV.cast(c.tree, e, [0, 1, 0], 12, true), low = BV.cast(c.tree, e, [0, -1, 0], 3, true); if (up && low && c.matIn[up.mat] && c.matIn[low.mat]) { L.push({ eye: [...e], to: null }); if (L.length > 6) { const old = L.shift(); if (old.hall) old.hall.free(); } }
    }

    // ---- to open, to sit down
    // What one looks at from close by, a door first, then a seat.
    ahead() {
      const a = this.app, c = this.car, e = this.seat.eye, y = a.cam.yaw, t = a.cam.pitch, d = [-Math.sin(y) * Math.cos(t), -Math.sin(t), -Math.cos(y) * Math.cos(t)], r = [Math.cos(y), 0, -Math.sin(y)], u = V.cross(r, d); if (this.sits) return { up: true, say: 'Stand up' };
      for (const [i, j] of [[0, 0], [0.07, 0], [-0.07, 0], [0, 0.08], [0, -0.08], [0.15, 0], [-0.15, 0], [0, -0.2]]) { const q = V.unit(V.add(d, V.add(V.mul(r, i), V.mul(u, j)))), x = BV.cast(c.tree, e, q, 2.4, true), m = x && this.partOf(x.tri); if (m) return { m, say: `${open(m) ? 'Shut' : 'Open'} the ${one(m)}` }; }
      let best = null, far = 2.1; for (const s of c.places) { if (s.n !== 'sit' && s.n !== 'lie') continue; const w = V.sub(s.at, e), l = Math.hypot(w[0], w[2]); if (Math.abs(w[1] + 1.1) > 0.8 || l > far || (l > 0.5 && (w[0] * d[0] + w[2] * d[2]) / l / Math.cos(t) < 0.6)) continue; best = s; far = l; } return best ? { spot: best, say: best.n === 'sit' ? 'Sit down' : 'Lie down' } : null;
    }
    use() { const n = this.ahead(); if (!n) return; if (n.up) this.rise(); else if (n.m) this.app.swing(this.car, [n.m], (m) => (open(m) ? rest(m) : wide(m))); else this.take(n.spot); this.app.tell('near'); }
    take(s) {
      const a = this.app, lies = s.n === 'lie', y = ((s.yaw || 0) * Math.PI) / 180 + Math.PI; if (!this.sits) this.from = [...this.p]; this.sits = s; this.v = [0, 0];
      this.slide = { t: 0, a: [...this.seat.eye], b: V.add(s.at, [0, lies ? 0.20 : 0.74, 0]), yaw0: a.cam.yaw, yaw: y, pitch0: a.cam.pitch, pitch: lies ? -0.7 : 0.02 }; this.stir();
    }
    rise() { const a = this.app; if (!this.sits || !this.from) return; this.p = [...this.from]; this.slide = { t: 0, up: true, a: [...this.seat.eye], b: [this.p[0], this.p[1] + this.tall, this.p[2]], yaw0: a.cam.yaw, yaw: a.cam.yaw, pitch0: a.cam.pitch, pitch: a.cam.pitch * 0.4 }; this.stir(); }
  }
  BV.Walk = Walk;

  // ---- the controls for it
  const TELL = ['Walk through it: W A S D [F]', 'Leave: look at it from outside [F]'];
  const bar = P.buildBar; P.buildBar = function () { bar.call(this); this.bWalker = button('w_walk', TELL[0], () => this.walkOn()); this.bWalker.hidden = true; this.bTurn.after(this.bWalker); };
  const fit = P.fitBar; P.fitBar = function () { fit.call(this); const a = this.app, w = a.walk; this.bWalker.hidden = a.comparing || !(a.car && a.car.rooted && a.car.inRows); if (w) press(this.bWalker, w.on); };
  const hear = P.listenAll; P.listenAll = function () {
    hear.call(this); const a = this.app, w = (a.walk = new Walk(a)); this.elUse = h('button', { class: 'use', type: 'button', onclick: () => w.use() }, h('kbd', {}, 'E'), h('span')); this.root.append(this.elUse); this.moreKeys.f = () => { if (!this.bWalker.hidden) this.walkOn(); else if (!this.bFloat.hidden) this.bFloat.click(); else this.toast('info', 'Only boats and ships float.'); };
    const near = () => { const n = w.on ? w.ahead() : null, t = n ? n.say : ''; if (this.useSays !== t) { this.useSays = t; this.elUse.classList.toggle('on', !!t); if (t) this.elUse.lastChild.textContent = t; } };
    let last = 0; a.listen('frame', () => { const now = performance.now(); if (w.on && now - last > 90) { last = now; near(); } }); for (const e of ['rest', 'near', 'parts']) a.listen(e, near);
    a.listen('walk', () => { near(); press(this.bWalker, w.on); say(this.bWalker, TELL[w.on ? 1 : 0]); this.seats(); }); a.listen('state', () => { if (w.on && (a.car !== w.car || a.comparing)) w.stop(); });
  };
  const seats = P.seats; P.seats = function () { seats.call(this); const w = this.app.walk; if (!w || !w.on) return; this.seatName.disabled = true; for (const b of [this.elSeat.firstChild, this.elSeat.children[2]]) b.hidden = true; for (const k in this.bViews) press(this.bViews[k], false); };
  P.walkOn = function () { const a = this.app, w = a.walk; if (w.on) { a.view('street'); return; } if (w.start()) this.toast('w_walk', 'W A S D or the arrows walk, dragging looks round, Shift runs, E opens doors.'); };
})();
