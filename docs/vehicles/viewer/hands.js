// Mouse, pen and touch on the picture.
'use strict';
(() => {
  const BV = window.BV, { V } = BV;
  class Hands {
    constructor(app, el) {
      this.app = app; this.el = el; this.down = new Map(); this.glide = [0, 0]; this.zoom = 0; this.hoverAt = null;
      el.addEventListener('contextmenu', (e) => e.preventDefault()); const here = (f) => (e) => { if (!app.world || !app.world.on) f(e); };
      el.addEventListener('pointerdown', here((e) => this.start(e))); el.addEventListener('pointermove', here((e) => this.move(e))); el.addEventListener('pointerleave', () => { this.hoverAt = null; app.tell('hover', null); });
      for (const t of ['pointerup', 'pointercancel']) el.addEventListener(t, here((e) => this.stop(e)));
      el.addEventListener('wheel', (e) => { if (app.world && app.world.on) return; e.preventDefault(); const k = e.deltaMode === 1 ? 32 : e.deltaMode === 2 ? 400 : 1; this.wheel(e, Math.max(-240, Math.min(240, e.deltaY * k)) * (e.ctrlKey ? 0.0075 : 0.0013)); }, { passive: false });
      el.addEventListener('dblclick', (e) => { if (app.world && app.world.on) return; if (!app.tools.on && !app.pinning && !app.laying) this.focus(e); });
      this.coast = this.coast.bind(this); this.ease = this.ease.bind(this);
    }
    // Which half, and where in it from -1 to 1.
    where(e) { const r = this.el.getBoundingClientRect(), n = this.app.slots.length, x = (e.clientX - r.left) / r.width, y = (e.clientY - r.top) / r.height, i = n > 1 && x >= 0.5 ? 1 : 0; return { i, x: (n > 1 ? x * 2 - i : x) * 2 - 1, y: 1 - y * 2 }; }
    pick(e) { const w = this.where(e), s = this.app.slots[w.i]; if (!s || !s.car || !s.car.bake || !s.place) return null; const h = s.view.pick(s.car, w.x, w.y); return h ? { ...h, slot: w.i, car: s.car } : null; }

    start(e) {
      const a = this.app; this.el.focus({ preventScroll: true }); this.el.setPointerCapture(e.pointerId); this.down.set(e.pointerId, [e.clientX, e.clientY]); this.glide = [0, 0]; a.live.delete(this.coast); a.tell('press');
      if (this.down.size === 2) { if (this.doing === 'tool') a.tools.end(); this.doing = 'two'; this.two = this.pinch(); return; }
      const w = this.where(e); a.setActive(w.i); this.moved = 0; this.when = 0; this.doing = e.button === 1 || e.button === 2 || e.shiftKey ? 'pan' : 'turn'; if (e.button === 2 && (a.tools.on || a.pinning)) this.doing = e.shiftKey ? 'pan' : 'turn';
      if (e.button === 0 && !e.shiftKey && (a.tools.on || a.pinning)) { const h = this.pick(e); if (h) { if (a.pinning) { this.doing = 'pin'; this.hit = h; } else { this.doing = 'tool'; this.car = h.car; this.slot = w.i; a.tools.begin(h.car, h); } } }
    }
    pinch() { const [a, b] = [...this.down.values()]; return { x: (a[0] + b[0]) / 2, y: (a[1] + b[1]) / 2, d: Math.hypot(a[0] - b[0], a[1] - b[1]) }; }
    move(e) {
      const a = this.app, was = this.down.get(e.pointerId);
      if (!was) { if (e.pointerType !== 'touch') { this.hoverAt = e; if ((a.tools.on || a.pinning || a.laying) && !this.asked) { this.asked = requestAnimationFrame(() => { this.asked = 0; if (this.hoverAt && !this.down.size) a.tell('hover', this.pick(this.hoverAt)); }); } } return; }
      const dx = e.clientX - was[0], dy = e.clientY - was[1]; this.moved += Math.abs(dx) + Math.abs(dy); this.down.set(e.pointerId, [e.clientX, e.clientY]);
      if (this.doing === 'two') { if (this.down.size < 2) return; const p = this.pinch(), q = this.two; this.two = p; this.pan(p.x - q.x, p.y - q.y); if (q.d > 5) a.nudge((c) => { c.dist *= q.d / Math.max(5, p.d); }); return; }
      if (this.doing === 'tool') { this.latest = e; if (!this.asked) this.asked = requestAnimationFrame(() => { this.asked = 0; if (this.doing !== 'tool') return; const h = this.pick(this.latest), ok = h && h.slot === this.slot ? h : null; a.tools.move(this.car, ok); a.tell('hover', ok); }); return; }
      if (this.doing === 'pin') { if (this.moved > 6) this.doing = 'turn'; else return; }
      if (this.doing === 'pan') { this.pan(dx, dy); return; }
      if (this.doing === 'turn') { this.turn(dx, dy); const now = performance.now(), dt = Math.max(4, Math.min(60, now - (this.when || now - 16))), k = 1 - Math.exp(-dt / 40), cap = (v) => Math.max(-1700, Math.min(1700, v)); this.glide = [this.glide[0] * (1 - k) + cap((dx / dt) * 1000) * k, this.glide[1] * (1 - k) + cap((dy / dt) * 1000) * k]; this.when = now; }
    }
    stop(e) {
      const a = this.app; if (!this.down.delete(e.pointerId)) return;
      if (this.doing === 'two') { if (!this.down.size) this.doing = null; return; }
      if (this.doing === 'tool') { a.tools.end(); a.tell('stroke'); } else if (this.doing === 'pin' && e.type === 'pointerup') a.tell('pin', this.hit);
      else if (this.doing === 'turn' && performance.now() - this.when < 50 && Math.hypot(...this.glide) > 90) { a.live.add(this.coast); a.wake(); }
      if (e.type === 'pointerup' && this.moved < 4 && this.doing === 'turn') a.tell('tap', e);
      this.doing = null;
    }
    turn(dx, dy) { if (this.app.seat !== null) { const k = this.app.cam.fov / this.el.clientHeight; this.app.look_((c) => { c.yaw += dx * k; c.pitch -= dy * k; }); return; } const s = Math.min(1, this.app.cam.fov / 0.315) * 0.0052; this.app.nudge((c) => { c.yaw -= dx * s; c.pitch += dy * s; }); }
    pan(dx, dy) { const a = this.app; if (a.seat !== null) { const c = a.cam, k = (1.1 * Math.tan(c.fov / 2)) / this.el.clientHeight, x = [Math.cos(c.yaw), 0, -Math.sin(c.yaw)]; a.head = V.add(a.head, [-x[0] * dx * k, dy * k, -x[2] * dx * k]); a.look_(() => {}); return; } a.nudge((c) => { const k = (2 * c.dist * Math.tan(c.fov / 2)) / this.el.clientHeight, d = [Math.sin(c.yaw) * Math.cos(c.pitch), Math.sin(c.pitch), Math.cos(c.yaw) * Math.cos(c.pitch)], x = V.unit(V.cross([0, 1, 0], d)), y = V.cross(d, x); c.at = V.add(c.at, V.add(V.mul(x, -dx * k), V.mul(y, dy * k))); const m = 9 * (a.car ? a.car.big : 1); for (const i of [0, 2]) c.at[i] = Math.max(-m, Math.min(m, c.at[i])); }); }
    // The picture glides on a little after a quick turn.
    coast(dt) { const k = Math.exp(-dt * 8.5), g = this.glide; if (Math.hypot(...g) < 9) return false; this.turn(g[0] * dt, g[1] * dt); g[0] *= k; g[1] *= k; return true; }
    // Towards what lies under the pointer.
    wheel(e, by) {
      if (this.app.seat !== null) { this.zoom += by * 0.7; this.app.live.add(this.ease); this.app.wake(); return; }
      const now = performance.now(); if (!this.last || now - this.last > 260 || Math.hypot(e.clientX - this.wx, e.clientY - this.wy) > 12) { const h = this.pick(e); this.aim = h ? h.p : null; this.wx = e.clientX; this.wy = e.clientY; if (!h) this.aim = this.onPlane(e); }
      this.last = now; this.zoom += by; this.app.live.add(this.ease); this.app.wake();
    }
    onPlane(e) { const a = this.app, c = a.cam, w = this.where(e), f = a.free(w.i), t = Math.tan(c.fov / 2), d = [Math.sin(c.yaw) * Math.cos(c.pitch), Math.sin(c.pitch), Math.cos(c.yaw) * Math.cos(c.pitch)], x = V.unit(V.cross([0, 1, 0], d)), y = V.cross(d, x); return V.add(c.at, V.add(V.mul(x, (w.x - f.sx) * t * c.dist * (f.W / f.H)), V.mul(y, (w.y - f.sy) * t * c.dist))); }
    ease(dt) { const step = Math.abs(this.zoom) < 0.002 ? this.zoom : this.zoom * (1 - Math.exp(-dt * 16)); this.zoom -= step; if (this.app.seat !== null) { this.app.look_((c) => { c.fov *= Math.exp(step); }); return this.zoom !== 0; } this.app.nudge((c) => { let k = Math.exp(step); const B = this.app.car ? this.app.car.big : 1, to = Math.max(0.12 * Math.min(1, B), Math.min(40 * B, c.dist * k)); k = to / c.dist; if (this.aim) c.at = V.add(this.aim, V.mul(V.sub(c.at, this.aim), k)); c.dist = to; }); return this.zoom !== 0; }
    focus(e) { const h = this.pick(e), a = this.app; if (a.seat !== null) { const c = a.cam; if (!h || c.fov < 0.62) { a.fly({ fov: 1.047 }); return; } const d = V.unit(V.sub(c.at, h.p)); a.fly({ yaw: Math.atan2(d[0], d[2]), pitch: Math.asin(d[1]), fov: 0.5 }); return; } if (!h) { a.view('front34'); return; } a.viewName = null; a.tell('view'); const B = h.car.big; a.fly({ at: h.p, dist: Math.max(0.55 * Math.min(1, B), Math.min(1.7 * B, a.cam.dist * 0.42)) }); }
  }
  BV.Hands = Hands;
})();
