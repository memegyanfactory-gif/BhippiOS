// What is shown, from where, and when to draw. Nothing is drawn while
// nothing changes.
'use strict';
(() => {
  const BV = window.BV, { M, V } = BV, RAD = Math.PI / 180;
  const SAMPLES = 32, KEEP = 4;

  const waiting = new Map();
  window.vehicleData = (id, text) => { const f = waiting.get(id); waiting.delete(id); if (f) f(text); };
  const fetchCar = (entry) => new Promise((ok, no) => {
    waiting.set(entry.id, ok);
    const s = document.createElement('script'); s.src = entry.file; s.async = true;
    s.onload = () => { s.remove(); if (waiting.delete(entry.id)) no(new Error('The file of this vehicle holds something else.')); };
    s.onerror = () => { s.remove(); waiting.delete(entry.id); no(new Error('The file ' + entry.file + ' is missing.')); };
    document.head.append(s);
  });

  class App {
    constructor(canvas) {
      this.canvas = canvas; this.g = new BV.Gpu(canvas); this.shared = new BV.Shared(this.g);
      this.list = window.VEHICLES || []; this.cars = new Map(); this.places = new Map(); this.loading = new Map();
      this.look = { mode: 'full', place: 'studio' };
      this.slots = [this.slot()]; this.active = 0;
      this.cam = { yaw: 0.6, pitch: 0.15, dist: 7, at: [0, 0.6, 0], fov: 26 * RAD }; this.goal = null;
      this.inset = { l: 0, r: 0, t: 0, b: 0 }; this.quality = 1; this.ratio = 1;
      this.turntable = false; this.driving = false; this.speed = 0; this.live = new Set(); this.on = {};
      this.raf = 0; this.last = 0; this.slow = 0; this.quick = 0;
      canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); console.error('The graphics card dropped the picture.'); this.tell('error', 'The graphics card dropped the picture. Reload the page.'); });
      new ResizeObserver(() => this.resize()).observe(canvas); this.resize();
    }
    slot() { return { view: new BV.View(this.g, this.shared), id: null, car: null, place: null, bake: null, error: null }; }
    tell(what, ...a) { for (const f of this.on[what] || []) f(...a); }
    listen(what, f) { (this.on[what] = this.on[what] || []).push(f); }
    entry(id) { return this.list.find((v) => v.id === id); }
    get car() { return this.slots[this.active].car; }

    // ---- what is loaded
    async load(id) {
      if (this.cars.has(id)) { const c = this.cars.get(id); this.cars.delete(id); this.cars.set(id, c); return c; }
      if (this.loading.has(id)) return this.loading.get(id);
      const e = this.entry(id); if (!e) throw new Error('There is no vehicle called ' + id + '.');
      const p = (async () => {
        const glb = await BV.readGlb(await BV.unpack(await fetchCar(e)));
        const car = new BV.Car(this.g, glb, e); this.cars.set(id, car);
        const shown = new Set(this.slots.map((s) => s.id));
        for (const [k, c] of this.cars) if (this.cars.size > KEEP && k !== id && !shown.has(k)) { this.tell('drop', c); c.free(); this.cars.delete(k); }
        return car;
      })();
      this.loading.set(id, p);
      try { return await p; } finally { this.loading.delete(id); }
    }
    async show(id, at = this.active, keepView = false) {
      const s = this.slots[at]; if (!s) return;
      s.id = id; s.error = null; s.busy = !this.cars.has(id); this.tell('state');
      try {
        const car = await this.load(id); if (s.id !== id) return;
        s.busy = false; s.car = car; s.bake = null; if (car.litBy !== this.look.place) s.car.place = null;
        this.light(s); if (!keepView) this.view(this.viewName || 'front34', true); this.tell('car', at); this.tell('state'); this.redraw();
      } catch (e) { console.error(e); if (s.id === id) { s.busy = false; s.error = e.message; this.tell('state'); this.redraw(); } }
    }
    placeOf(key) {
      if (!this.places.has(key)) {
        this.places.set(key, new BV.Place(this.g, key));
        const used = new Set([key, ...this.slots.map((s) => s.place && s.place.key)]);
        for (const [k, p] of this.places) if (this.places.size > 2 && !used.has(k)) { p.free(); this.places.delete(k); }
      }
      return this.places.get(key);
    }
    // The light of a place on a vehicle; the old one stays until it is done.
    light(s) {
      if (!s.car) return; const place = this.placeOf(this.look.place);
      if (s.bake) { if (s.bake.car === s.car && s.bake.place === place) return; if (s.bake.at < s.bake.total) s.bake.free(); s.bake = null; }
      if (s.car.litBy === place.key && s.car.bake) { s.place = place; return; }
      s.bake = new BV.Bake(this.g, s.car, place); this.wake();
    }
    setPlace(key) { if (!BV.PLACES[key]) return; this.look.place = key; for (const s of this.slots) this.light(s); this.tell('state'); this.redraw(); }
    setMode(mode) { if (!(mode in BV.MODES)) return; this.look.mode = mode; this.tell('state'); this.redraw(); }
    compare(a, b) {
      while (this.slots.length < 2) this.slots.push(this.slot());
      this.active = 0; this.resize(true); this.tell('state');
      return Promise.all([this.show(a, 0), this.show(b, 1)]);
    }
    single(id) {
      const keep = id || this.slots[this.active].id;
      if (this.slots.length > 1) { const s = this.slots[1]; if (s.bake && s.bake.at < s.bake.total) s.bake.free(); s.view.drop(); this.slots.length = 1; }
      this.active = 0; this.resize(true); return this.show(keep, 0);
    }

    // ---- size
    resize(force) {
      const c = this.canvas, dpr = Math.min(2, window.devicePixelRatio || 1), w = Math.max(16, Math.round(c.clientWidth * dpr)), h = Math.max(16, Math.round(c.clientHeight * dpr));
      if (!force && c.width === w && c.height === h) return;
      this.ratio = dpr; c.width = w; c.height = h; this.redraw(); this.tell('size');
    }
    area(i) { const n = this.slots.length, w = this.canvas.width, h = this.canvas.height; if (n === 1) return { x: 0, y: 0, w, h }; const m = Math.floor(w / 2); return i ? { x: m, y: 0, w: w - m, h } : { x: 0, y: 0, w: m, h }; }
    // The part of a half that no panel covers, as a shift of the picture.
    free(i) {
      const a = this.area(i), k = this.ratio, n = this.slots.length, l = (i === 0 ? this.inset.l : 0) * k, r = (i === n - 1 ? this.inset.r : 0) * k, t = this.inset.t * k, b = this.inset.b * k;
      return { w: Math.max(60, a.w - l - r), h: Math.max(60, a.h - t - b), sx: (l - r) / a.w, sy: (b - t) / a.h, W: a.w, H: a.h };
    }

    // ---- the camera
    // How far away the car just fills the free part of the picture.
    distance(car, yaw, pitch, fov, at, fill = 0.88) {
      const f = this.free(0), t = Math.tan(fov / 2), eyeDir = [Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), Math.cos(yaw) * Math.cos(pitch)], x = V.unit(V.cross([0, 1, 0], eyeDir)), y = V.cross(eyeDir, x);
      const kx = (t * f.W) / f.H * (f.w / f.W) * fill, ky = t * (f.h / f.H) * fill; let d = 0.5;
      for (let i = 0; i < 8; i++) { const p = V.sub([i & 1 ? car.hi[0] : car.lo[0], i & 2 ? car.hi[1] : car.lo[1], i & 4 ? car.hi[2] : car.lo[2]], at), z = V.dot(eyeDir, p); d = Math.max(d, z + Math.abs(V.dot(x, p)) / kx, z + Math.abs(V.dot(y, p)) / ky); }
      return d;
    }
    preset(name, car = this.car) {
      const fov = 24 * RAD, mid = [car.mid[0], car.size[1] * 0.46, car.mid[2]];
      const round = (yaw, pitch, fill) => { yaw *= RAD; pitch *= RAD; return { yaw, pitch, at: mid, fov, dist: this.distance(car, yaw, pitch, fov, mid, fill) }; };
      const wheel = car.groups.find((g) => g.name === 'wheel_fl') || car.groups.find((g) => g.wheel);
      switch (name) {
        case 'side': return round(90, 2.5); case 'front': return round(0, 4, 0.8); case 'rear': return round(180, 5, 0.8); case 'rear34': return round(145, 9); case 'top': return round(90, 88, 0.9);
        case 'low34': return round(30, 1.5); case 'high34': return round(40, 24);
        case 'wheel': { const p = wheel ? wheel.at : [car.hi[0], 0.35, 1.2]; return { yaw: 66 * RAD, pitch: 5 * RAD, at: [p[0], p[1], p[2]], fov, dist: 2.15 * (p[1] / 0.34) }; }
        case 'paint': { const p = this.nearPaint(car, [car.hi[0], car.size[1] * 0.60, (wheel ? wheel.at[2] : 1.2) - 0.62]); return { yaw: 62 * RAD, pitch: 20 * RAD, at: p, fov, dist: 0.62 }; }
        case 'cabin': { const y = Math.max(0.75, car.hi[1] - 0.30); return { yaw: 180 * RAD, pitch: 6 * RAD, at: [0.0, y - 0.14, 0.62], fov: 62 * RAD, dist: 1.02 }; }
        default: return round(37, 7.5);
      }
    }
    nearPaint(car, want) {
      let best = 1e9, out = want; const { pos, idx, nor } = car.glb;
      for (const q of car.list) { if (q.mat !== car.main) continue; for (let i = q.first; i < q.first + q.count; i += 3) { const v = idx[i], x = pos[v * 3], y = pos[v * 3 + 1], z = pos[v * 3 + 2]; if (x < 0 || nor[v * 4] < 3000) continue; const d = (x - want[0]) ** 2 + (y - want[1]) ** 2 + (z - want[2]) ** 2; if (d < best) { best = d; out = [x, y, z]; } } }
      return out;
    }
    view(name, at_once = false) {
      const car = this.car; if (!car) { this.viewName = name; return; }
      let to;
      if (/^-?[\d.]+,/.test(name)) { const n = name.split(',').map(Number), mid = [car.mid[0], car.size[1] * 0.46, car.mid[2]]; to = { yaw: n[0] * RAD, pitch: n[1] * RAD, at: n.length > 5 ? n.slice(3, 6) : mid, fov: (n[6] || 24) * RAD }; to.dist = n[2] || this.distance(car, to.yaw, to.pitch, to.fov, to.at); } else to = this.preset(name, car);
      this.viewName = name; this.fly(to, at_once); this.tell('view');
    }
    fly(to, at_once) {
      if (at_once) { this.cam = { ...this.cam, ...to }; this.goal = null; this.redraw(); return; }
      const d = to.yaw - this.cam.yaw; to.yaw = this.cam.yaw + d - 2 * Math.PI * Math.round(d / (2 * Math.PI));
      this.goal = { from: { ...this.cam }, to: { ...this.cam, ...to }, t: 0, long: 0.75 }; this.wake();
    }
    // Moved by hand: no preset is on any more.
    nudge(f) { this.goal = null; f(this.cam); const c = this.cam; c.pitch = Math.max(-0.12, Math.min(1.5533, c.pitch)); c.dist = Math.max(0.10, Math.min(60, c.dist)); c.at[1] = Math.max(0.02, Math.min(6, c.at[1])); if (c.at[1] + c.dist * Math.sin(c.pitch) < 0.03) c.pitch = Math.asin(Math.max(-1, Math.min(1, (0.03 - c.at[1]) / c.dist))); if (this.viewName) { this.viewName = null; this.tell('view'); } this.redraw(); }

    // ---- drawing
    redraw() { for (const s of this.slots) s.view.n = 0; this.wake(); }
    wake() { if (!this.raf && !document.hidden) this.raf = requestAnimationFrame((t) => { try { this.frame(t); } catch (e) { console.error(e); if (this.shotMode) document.title = 'error: ' + e.message; this.tell('error', e.message); } }); this.resting = false; }
    frame(now) {
      this.raf = 0;
      const dt = Math.min(0.05, this.last ? (now - this.last) / 1000 : 0.016); let moving = false; this.last = now;
      if (this.goal) {
        const q = this.goal; q.t = Math.min(1, q.t + dt / q.long); const e = q.t < 0.5 ? 4 * q.t ** 3 : 1 - Math.pow(-2 * q.t + 2, 3) / 2, a = q.from, b = q.to, mix = (x, y) => x + (y - x) * e;
        this.cam = { ...b, yaw: mix(a.yaw, b.yaw), pitch: mix(a.pitch, b.pitch), dist: Math.exp(mix(Math.log(a.dist), Math.log(b.dist))), fov: mix(a.fov, b.fov), at: V.mix(a.at, b.at, e) };
        if (q.t >= 1) this.goal = null; moving = true;
      }
      if (this.turntable && !this.goal) { this.cam.yaw += dt * 0.32; moving = true; }
      for (const f of this.live) { const more = f(dt); if (more === undefined || more) moving = true; if (more === false) this.live.delete(f); }
      if (moving) for (const s of this.slots) s.view.n = 0;
      let more = moving, done = true;
      this.slots.forEach((s, i) => {
        if (s.bake) {
          if (s.bake.step(this.shotMode ? 3 : 18)) { s.place = s.bake.place; s.bake = null; s.view.n = 0; this.tell('lit', i); }
          more = true; done = false;
        }
        const a = this.area(i), f = this.free(i);
        if (!s.car || !s.car.bake || !s.place) { this.blank(a, s); if (s.busy) done = false; return; }
        const v = s.view, k = moving ? this.quality : 1; if (v.scale !== k) { v.scale = k; v.n = 0; }
        v.fit(a.w, a.h);
        if (v.n >= SAMPLES && !moving) return;
        v.draw(s.car, s.place, { ...this.cam, sx: f.sx, sy: f.sy }, this.look); v.show(null, a.x, a.y, a.w, a.h);
        if (v.n < SAMPLES) { more = true; done = false; }
      });
      // Slow cards get fewer points while things move.
      if (moving && dt > 0.026) { if (++this.slow > 6) { this.quality = Math.max(0.5, this.quality - 0.15); this.slow = 0; } this.quick = 0; } else if (moving) { this.slow = Math.max(0, this.slow - 1); if (dt < 0.0125 && ++this.quick > 90) { this.quality = Math.min(1, this.quality + 0.1); this.quick = 0; } }
      this.tell('frame', dt);
      if (more) this.wake(); else { this.last = 0; if (done && !this.resting) { this.resting = true; this.tell('rest'); } }
    }
    blank(a, s) {
      const gl = this.g.gl, b = BV.PLACES[this.look.place], c = (b.back ? b.back[2] : [0.012, 0.012, 0.012]).map((x) => (b.back && b.n === 1 ? 0.83 : 0.085 + x * 0.6));
      gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.enable(gl.SCISSOR_TEST); gl.scissor(a.x, a.y, a.w, a.h); gl.clearColor(c[0], c[1], c[2], 1); gl.clear(gl.COLOR_BUFFER_BIT); gl.disable(gl.SCISSOR_TEST); s.view.n = 0;
    }
    // The other half has to stay on the canvas: both are drawn in one go.

    // A small picture for the list, as a JPEG address.
    thumb(slot, w = 480, h = 270) {
      const s = this.slots[slot], g = this.g, gl = g.gl; if (!s.car || !s.place || !s.car.bake) return null;
      const v = new BV.View(g, this.shared); v.scale = 1; v.fit(w * 2, h * 2);
      const keep = this.inset, was = this.slots; this.inset = { l: 0, r: 0, t: 0, b: 0 };
      const yaw = 37 * RAD, pitch = 7.5 * RAD, fov = 24 * RAD, at = [s.car.mid[0], s.car.size[1] * 0.46, s.car.mid[2]], area = this.area; this.area = () => ({ x: 0, y: 0, w: w * 2, h: h * 2 }); this.slots = [s];
      const cam = { yaw, pitch, fov, at, dist: this.distance(s.car, yaw, pitch, fov, at, 0.9) }; this.area = area; this.slots = was; this.inset = keep; delete this.area;
      for (let i = 0; i < 8; i++) v.draw(s.car, s.place, cam, { mode: 'full' });
      const t = g.texture({ w, h }), f = g.target([t]); v.show(f, 0, 0, w, h); const px = new Uint8Array(w * h * 4); gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, px);
      gl.deleteFramebuffer(f); gl.deleteTexture(t); v.drop(); g.forget();
      const c = document.createElement('canvas'); c.width = w; c.height = h; const im = new ImageData(w, h); for (let y = 0; y < h; y++) im.data.set(px.subarray((h - 1 - y) * w * 4, (h - y) * w * 4), y * w * 4); c.getContext('2d').putImageData(im, 0, 0);
      return c.toDataURL('image/jpeg', 0.82);
    }
  }
  BV.App = App;

  // ---- from the address: pictures by script, and links to one vehicle
  BV.go = async (query) => {
    const app = BV.app, q = new URLSearchParams(query), num = (k) => Math.max(0, Math.min(1, Number(q.get(k)) || 0));
    document.title = 'busy'; app.shotMode = true; if (q.has('tone')) BV.tone = Number(q.get('tone'));
    const id = q.get('id') || (app.list[0] && app.list[0].id), other = q.get('with');
    app.look.mode = q.get('mode') in BV.MODES ? q.get('mode') : 'full'; app.look.place = q.get('env') in BV.PLACES ? q.get('env') : 'studio';
    app.viewName = q.get('view') || 'front34';
    if (other) await app.compare(id, other); else await app.single(id);
    for (const s of app.slots) {
      const c = s.car; if (!c) { document.title = 'error: ' + (s.error || 'nothing loaded'); return; }
      Object.assign(c.level, { mud: num('mud'), dust: num('dust'), scratches: num('scratches'), water: num('water'), dents: num('dents') });
      c.lamps = num('lamps'); c.wet = num('wet'); c.steer = (Number(q.get('steer')) || 0) * RAD; c.spin = Number(q.get('spin')) || 0; c.pose(); c.dents();
      if (q.get('color')) c.setPaint({ ...c.ownPaint, color: '#' + q.get('color').replace('#', '') });
    }
    app.view(app.viewName || q.get('view') || 'front34', true); app.redraw();
  };
})();
