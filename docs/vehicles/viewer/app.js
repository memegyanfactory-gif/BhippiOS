// What is shown, from where, and when to draw. Nothing is drawn while
// nothing changes.
'use strict';
(() => {
  const BV = window.BV, { M, V } = BV, RAD = Math.PI / 180;
  // The lens for the whole vehicle: about 75 mm on a full-frame camera.
  const LENS = 18.2 * Math.PI / 180;
  const SAMPLES = 32, BLINKS = 16;
  // Where the page opens; pictures by script stand in the studio unless they say otherwise.
  const FIRST = (BV.FIRST = 'sunset');
  // What only the places outdoors need.
  const outside = () => { const S = BV.S; return [[S.fill, S.foamF], [S.fill, S.sameCube], [S.landV, S.landF], [S.treeV, S.treeF], [S.fill, S.stonesA], [S.fill, S.stonesB], [S.fill, S.macroF]]; };

  const waiting = new Map();
  window.vehicleData = (id, text) => { const f = waiting.get(id); waiting.delete(id); if (f) f(text); };
  // A file that does not arrive, or is being written anew, is asked for again.
  const fetchCar = (entry, n = 0) => new Promise((ok, no) => {
    const s = document.createElement('script'), id = entry.holds || entry.id; s.src = entry.file + (n ? '?' + n : ''); s.async = true; waiting.set(id, ok);
    const more = (why) => { s.remove(); if (!waiting.delete(id)) return; if (n < 3) setTimeout(() => fetchCar(entry, n + 1).then(ok, no), 300 * (n + 1)); else no(new Error(why)); };
    s.onload = () => more('The file of this vehicle holds something else.'); s.onerror = () => more('The file ' + entry.file + ' is missing.');
    document.head.append(s);
  });

  BV.fetchPiece = fetchCar;

  class App {
    constructor(canvas) {
      this.canvas = canvas; this.g = new BV.Gpu(canvas); this.early(); this.shared = new BV.Shared(this.g); this.shared.heard = () => { if (this.world && this.world.on) this.world.changed(); else this.redraw(); }; this.weather = this.shared.weather = new BV.Weather(this);
      this.list = window.VEHICLES || []; this.cars = new Map(); this.places = new Map(); this.loading = new Map();
      this.look = { mode: 'full', place: FIRST, water: true };
      this.slots = [this.slot()]; this.active = 0;
      this.cam = { yaw: 0.6, pitch: 0.15, dist: 7, at: [0, 0.6, 0], fov: LENS }; this.goal = null;
      this.seat = null; this.head = [0, 0, 0]; this.inset = { l: 0, r: 0, t: 0, b: 0 }; this.quality = 1; this.ratio = 1; this.pace = 1; this.waits = 0; this.stops = new Map();
      this.turntable = false; this.driving = false; this.speed = 0; this.live = new Set(); this.on = {}; this.photo = null;
      // Whatever sets something going ends a photo.
      this.live.add = (f) => { this.endPhoto(); return Set.prototype.add.call(this.live, f); };
      this.raf = 0; this.last = 0; this.slow = 0; this.quick = 0; this.alarm = 0;
      this.lamps = { lights: 0, fog: 0, brake: 0, reverse: 0, turn: '', since: 0, flash: 0, sinceF: 0, engine: 0 }; this.auto = true; this.byWheel = ''; this.braking = {};
      canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); console.error('The graphics card dropped the picture.'); this.tell('error', 'The graphics card dropped the picture. Reload the page.'); });
      new ResizeObserver(() => this.resize()).observe(canvas); this.resize();
    }
    // The card prepares its programs while the file is still on its way.
    early() {
      const S = BV.S, q = new URLSearchParams(location.search), at = new URLSearchParams(location.hash.slice(1)).get('env') || q.get('env'), E = { ENV: BV.PLACES[at in BV.PLACES ? at : q.get('ui') === '0' ? 'studio' : FIRST].n };
      for (const [v, f, d] of [...this.first(), ...[S.detail, S.peel, S.slope, S.blurCube].map((f) => [S.fill, f]), [S.fill, S.cube, E], [S.skyV, S.skyF, E], [S.floorV, S.floorF, E], ...(E.ENV > 1 ? outside() : [])]) this.g.warm(v, f, d);
    }
    // What every piece needs before one sees it.
    first() { const S = BV.S; return [[S.carV, S.carF], [S.carV, S.sparkF], [S.carV, S.mirrorF], [S.airV, S.airF], [S.fill, S.shineF], [S.fill, S.shineFloorF], [S.fill, S.ptsF], [S.fill, S.mixF], [S.coverV, S.coverF], ...[S.startA, S.startB, S.softF, S.bakeFloorF, S.bakeF, S.bakePaneF, S.bakeRoomF, S.skinF, S.bounceF, S.sumF, S.spreadF, S.accF, S.downF, S.upF, S.postF].map((f) => [S.fill, f])]; }
    // Once the first picture stands: what the other places need, one after the
    // other, so that choosing one does not make the page wait.
    later() {
      if (this.warmed || this.shotMode) return; this.warmed = true; const S = BV.S, todo = outside();
      for (const n of [2, 3, 4, 1, 0]) todo.push([S.fill, S.cube, { ENV: n }], [S.skyV, S.skyF, { ENV: n }], [S.floorV, S.floorF, { ENV: n }]);
      // Then the sky, the clouds' foam and the ground, while the page has nothing else to do.
      const idle = window.requestIdleCallback ? (f) => requestIdleCallback(f, { timeout: 4000 }) : (f) => setTimeout(f, 60), made = [() => { this.g.foam = this.g.foam || BV.foam(this.g); }, () => this.shared.road, ...Object.values(BV.PLACES).filter((p) => p.open && !p.open.grey).map((p) => () => BV.air(p.open.up, p.open.haze))];
      const step = () => { const t = todo.shift(); if (t) { this.g.warm(...t); setTimeout(step, 180); return; } const m = made.shift(); if (m) idle(() => { m(); setTimeout(step, 200); }); }; setTimeout(step, 500);
    }
    // `car` is what one sees; `next` is on its way and takes over once it is lit.
    slot() { const view = new BV.View(this.g, this.shared); view.ev = this.look.ev; return { view, id: null, car: null, place: null, next: null, bake: null, busy: false, error: null }; }
    tell(what, ...a) { for (const f of this.on[what] || []) f(...a); }
    listen(what, f) { (this.on[what] = this.on[what] || []).push(f); }
    entry(id) { return this.list.find((v) => v.id === id); }
    get car() { return this.slots[this.active].car; }

    // ---- what is loaded: only what is in view. One after the other; one that
    // nobody waits for any more is passed over.
    async load(id) {
      if (this.cars.has(id)) return this.cars.get(id);
      if (this.loading.has(id)) return this.loading.get(id);
      const e = this.entry(id); if (!e) throw new Error('There is no vehicle called ' + id + '.');
      const before = this.line, wanted = () => this.slots.some((s) => s.id === id), p = (async () => {
        await before; if (!wanted()) throw new Error('passed over');
        const come = BV.openPiece(e, (im, px) => { this.g.sharpen(im, px); this.wake(true); }), over = () => { if (wanted()) return; come.stop(); if (car) car.free(); throw new Error('passed over'); }; this.stops.set(id, come.stop); let car = null;
        try {
          const glb = await come.shape; over(); car = new BV.Car(this.g, glb, e); car.stop = come.stop; await come.pictures; over(); car.dress(glb); this.wake(); const tree = await come.tree; over(); if (e.look && BV.lookOn) { await BV.lookOn(car, e); over(); } car.setTree(tree); this.cars.set(id, car); performance.mark('ready');
        } finally { this.stops.delete(id); }
        return car;
      })();
      this.line = p.catch(() => {});
      this.loading.set(id, p);
      try { return await p; } finally { this.loading.delete(id); }
    }
    // Vehicles that no half shows or is about to show go.
    clear() { const kept = new Set(this.slots.flatMap((s) => [s.id, s.car && s.car.entry.id, s.next && s.next.car.entry.id])); for (const [k, c] of this.cars) if (!kept.has(k)) { this.tell('drop', c); c.free(); this.cars.delete(k); } }
    async show(id, at = this.active, keepView = false) {
      const s = this.slots[at]; if (!s) return;
      s.id = id; s.error = null; s.busy = true; s.share = 0; this.drop(s); for (const [k, stop] of this.stops) if (!this.slots.some((q) => q.id === k)) stop(); this.tell('state');
      try {
        const [car] = await Promise.all([this.load(id), this.ahead(id)]); if (s.id !== id || !this.slots.includes(s)) return;
        s.busy = false; s.next = { car, keepView }; this.light(s); this.tell('state'); this.wake();
        await new Promise((ok) => { s.heard = ok; if (!s.next) ok(); });
      } catch (e) { if (e.message === 'passed over' && s.id !== id) return; console.error(e); if (s.id === id) { s.busy = false; s.error = e.message; this.tell('state'); this.wake(); } }
    }
    // Its surroundings and programs, made ready while its file is on the way.
    async ahead(id) {
      const e = this.entry(id), name = this.look.place, g = this.g; if (!e || this.shotMode) return; const root = BV.sectionOf(e) !== 'vehicles', size = (e.facts || {}).size_m, P = BV.PLACES[name], where = root ? (size && (P.open || P.n > 3) ? BV.Car.landOf(BV.Car.bigOf(size)) : '') : this.look.water && /^(boats|ships)$/.test(BV.catOf(e)) ? '~' : '', key = name + where, p = BV.Place.told(name, where);
      const need = [...this.first(), ...BV.Place.needs(name, where)]; for (const q of need) g.warm(...q); if (p.open && !p.open.dusk) await BV.airSoon(p.open.up, p.open.haze);
      const late = performance.now() + 25000; while (performance.now() < late && need.some((q) => !g.ready(...q))) await new Promise((ok) => setTimeout(ok, 30));
      if (this.slots.some((s) => s.id === id) && this.look.place === name && !this.places.has(key)) this.placeOf(name, where);
    }
    // The same entry once more, after what it is shown on has changed. The one in
    // view stays until the new one is there.
    again(id, at = this.active) { const c = this.cars.get(id); if (c) { this.cars.delete(id); this.cars.set(id + ' before ' + performance.now(), c); } return this.show(id, at, true); }
    drop(s) { this.unbake(s); s.next = null; if (s.heard) { s.heard(); s.heard = null; } }
    // The surroundings for a vehicle: what swims has water in place of the floor,
    // what is rooted has land round it.
    placeFor(car) { const p = BV.PLACES[this.look.place]; return this.placeOf(this.look.place, car.rooted ? (p.open || p.n > 3 ? car.land : '') : this.look.water && car.swims ? '~' : ''); }
    placeOf(name, where) {
      const key = name + where;
      if (!this.places.has(key)) {
        this.places.set(key, new BV.Place(this.g, name, where)); 
        const used = new Set([key, ...this.slots.flatMap((s) => [s.place && s.place.key, s.bake && s.bake.place.key])]);
        for (const [k, p] of this.places) if (this.places.size > 2 && !used.has(k)) { p.free(); this.places.delete(k); }
      }
      return this.places.get(key);
    }
    // The light of the chosen place on the vehicle a half shows, or will show.
    light(s) {
      const car = s.next ? s.next.car : s.car; if (!car) return; const place = this.placeFor(car), key = car.litKey(place);
      if (car.poseN !== car.litPose) { if (!car.settling) { car.settling = true; car.rearrange().catch((e) => { console.error(e); car.litPose = car.poseN; }).then(() => { car.settling = false; if (!car.gone) for (const q of this.slots) if ((q.next ? q.next.car : q.car) === car) this.light(q); }); } return; }
      if (s.bake) { if (s.bake.car === car && s.bake.key === key) return; this.unbake(s); }
      if (car.litBy === key && car.bake && car.fed) { this.arrive(s, car, place); return; }
      // One that is not to be seen yet gets a quick light first.
      s.bake = new BV.Bake(this.g, car, place, !this.shotMode && !!s.next && !car.bake && this.seat === null); this.pace = Math.min(this.pace, 1.2); this.wake();
    }
    // One that is done has given all it had to the piece.
    unbake(s) { if (s.bake && !s.bake.ended) s.bake.free(); s.bake = null; }
    lit(s) { return new Promise((ok) => { if (s.car && s.place && !s.bake && !s.next && s.car.poseN === s.car.litPose && s.car.litBy === s.car.litKey(this.placeFor(s.car))) ok(); else { s.heard = ok; this.light(s); } }); }
    arrive(s, car, place) {
      const fresh = s.car !== car, i = this.slots.indexOf(s), keep = s.next && s.next.keepView;
      const sank = car.water !== !!place.p.water; car.water = !!place.p.water; s.car = car; s.place = place; this.weather.moved(); s.bake = null; s.next = null; s.view.n = 0; Object.assign(car.wants, this.lamps); car.lampsAt();
      if (fresh) { this.tell('car', i); if (!keep && i === this.active) this.view(this.viewName || 'front34', true); else this.settleView(); } else if (sank) this.settleView();
      this.clear(); this.tell('lit', i); this.tell('state'); if (car.litBy !== car.litKey(place) && car.poseN === car.litPose) { this.light(s); return; } if (s.heard && car.poseN === car.litPose) { s.heard(); s.heard = null; } this.wake();
    }
    // How bright the picture is taken, in stops.
    setEv(v) { this.look.ev = v; for (const s of this.slots) { s.view.ev = v; s.view.fresh = true; } this.wake(true); this.tell('state'); }
    setPlace(key) { if (!BV.PLACES[key]) return; this.look.place = key; for (const s of this.slots) this.light(s); this.tell('state'); this.redraw(); }
    // Afloat, or on the floor; and how high above the ground, in metres. The
    // light is worked out again once the height stays.
    setWater(on) { this.look.water = on; for (const s of this.slots) this.light(s); this.tell('state'); this.redraw(); }
    setLift(m) { for (const s of this.slots) if (s.car && s.car.flies) s.car.lift = m; clearTimeout(this.lifting); this.lifting = setTimeout(() => { for (const s of this.slots) this.light(s); }, 160); this.redraw(); }
    // One moving part. Its light follows once it stays where it is.
    setPart(car, m, v) { car.set(m, v); this.soon(car); this.redraw(); }
    soon(car) { clearTimeout(car.later); car.later = setTimeout(() => { for (const s of this.slots) if (s.car === car && !car.gone) this.light(s); }, 260); }
    // Every part to and fro, slowly and one after the other, until it is told to
    // stop. The light follows then.
    play(car, on) {
      if (car.playing) { this.live.delete(car.playing); car.playing = null; } if (!on) { this.soon(car); this.redraw(); this.tell('parts'); return; }
      const lots = new Map(), titles = new Map(), of = (m) => m.kind + ' ' + m.title.replace(/( left| right)$|^(left|right) /i, ''); for (const m of car.moves) if (!m.by) titles.set(of(m), (titles.get(of(m)) || 0) + 1);
      for (const m of car.moves) { if (m.by || m.hi - m.lo < 1e-6) continue; const k = m.gear ? 'gear' : titles.get(of(m)) > 2 ? of(m) : m.pair || m.name; (lots.get(k) || lots.set(k, []).get(k)).push(m); }
      const ways = [...lots.values()].map((list, i) => { const m = list[0], span = m.hi - m.lo, long = m.kind === 'turn' ? Math.max(3.2, Math.min(12, span / 24)) : 3.6; return { list, long, wait: i * 0.45, at: Math.acos(1 - 2 * Math.max(0, Math.min(1, (m.v - m.lo) / span))) / Math.PI }; }); let t = 0;
      car.playing = (dt) => { if (car.gone) return false; t += dt; for (const w of ways) { const k = 0.5 - 0.5 * Math.cos(Math.PI * (w.at + Math.max(0, t - w.wait) / w.long)); for (const m of w.list) car.set(m, m.lo + (m.hi - m.lo) * k); } this.tell('parts'); return true; }; this.live.add(car.playing); this.wake(); this.tell('parts');
    }
    // Doors swing open or shut within a second or two.
    swing(car, list, to) {
      const ways = list.filter((m) => m.hi - m.lo > 1e-6).map((m) => ({ m, a: m.v, b: to(m) })).filter((w) => Math.abs(w.a - w.b) > 1e-4); if (!ways.length) return; const long = Math.max(0.9, Math.min(2.4, ...ways.map((w) => Math.abs(w.b - w.a) / (w.m.kind === 'turn' ? 70 : 1.2)))); let t = 0;
      // Several may be on their way; for one leaf the last word counts.
      for (const w of ways) w.m.way = ways; this.live.add((dt) => { if (car.gone) return false; t = Math.min(1, t + dt / long); const k = t * t * (3 - 2 * t); for (const w of ways) if (w.m.way === ways) car.set(w.m, w.a + (w.b - w.a) * k); this.tell('parts'); if (t < 1) return true; this.soon(car); this.tell('state'); return false; }); this.wake();
    }
    setEngine(v) { this.setLamps({ engine: v }); this.redraw(); }
    setMode(mode) { if (!(mode in BV.MODES)) return; this.look.mode = mode; this.tell('state'); this.redraw(); }
    get comparing() { return this.slots.length > 1; }
    async compare(a, b) {
      while (this.slots.length < 2) this.slots.push(this.slot());
      this.active = 0; this.viewName = this.viewName || 'front34'; this.resize(true); this.tell('state');
      const go = (id, i) => (this.slots[i].id === id && this.slots[i].car && !this.slots[i].busy ? null : this.show(id, i));
      await Promise.all([go(a, 0), go(b, 1)]); this.view(this.viewName || 'front34', true);
    }
    async single(id) {
      const keep = id || (this.slots[this.active] && this.slots[this.active].id);
      if (this.slots.length > 1) { if (this.active === 1 && this.slots[1].id === keep) this.slots.reverse(); const s = this.slots.pop(); this.drop(s); s.view.drop(); this.clear(); }
      this.active = 0; this.viewName = this.viewName || 'front34'; this.resize(true); this.tell('state');
      if (this.slots[0].id !== keep || !this.slots[0].car || this.slots[0].error) await this.show(keep, 0); else this.view(this.viewName, true);
    }
    setActive(i) { if (i === this.active || !this.slots[i]) return; this.active = i; this.tell('state'); }

    // ---- size
    resize(force) {
      const c = this.canvas, dpr = Math.min(2, window.devicePixelRatio || 1), k = Math.min(1, Math.sqrt(8.4e6 / Math.max(1, c.clientWidth * c.clientHeight * dpr * dpr)));
      const w = Math.max(16, Math.round(c.clientWidth * dpr * k)), h = Math.max(16, Math.round(c.clientHeight * dpr * k));
      if (!force && c.width === w && c.height === h) return;
      this.ratio = dpr * k; c.width = w; c.height = h; if (this.world && this.world.on) { this.world.changed(); return; } this.settleView(); this.redraw(); this.tell('size');
    }
    area(i) { const n = this.slots.length, w = this.canvas.width, h = this.canvas.height; if (n === 1) return { x: 0, y: 0, w, h }; const m = Math.floor(w / 2); return i ? { x: m, y: 0, w: w - m, h } : { x: 0, y: 0, w: m, h }; }
    // The part of a half that no panel covers, as a shift of the picture.
    free(i) {
      const a = this.area(i), k = this.ratio, n = this.slots.length, l = (i === 0 ? this.inset.l : 0) * k, r = (i === n - 1 ? this.inset.r : 0) * k, t = this.inset.t * k, b = this.inset.b * k;
      return { w: Math.max(60, a.w - l - r), h: Math.max(60, a.h - t - b), sx: (l - r) / a.w, sy: (b - t) / a.h, W: a.w, H: a.h };
    }

    // ---- the camera
    // What one looks at: the middle of what is seen, a little low.
    centre(car) { return [car.mid[0], car.base + (car.hi[1] - car.base) * 0.46, car.mid[2]]; }
    // How far away the car just fills the free part of the picture.
    distance(car, yaw, pitch, fov, at, fill = 0.88) {
      const f = this.free(0), t = Math.tan(fov / 2), eyeDir = [Math.sin(yaw) * Math.cos(pitch), Math.sin(pitch), Math.cos(yaw) * Math.cos(pitch)], x = V.unit(V.cross([0, 1, 0], eyeDir)), y = V.cross(eyeDir, x);
      const other = this.slots.length > 1 && this.slots.find((s) => s.car && s.car !== car);
      if (other && !this.pairing) { this.pairing = true; const d = Math.max(this.distance(car, yaw, pitch, fov, at, fill), this.distance(other.car, yaw, pitch, fov, this.centre(other.car), fill)); this.pairing = false; return d; }
      const kx = (t * f.W) / f.H * (f.w / f.W) * fill, ky = t * (f.h / f.H) * fill; let d = 0.5 * Math.min(1, car.big);
      for (let i = 0; i < 8; i++) { const p = V.sub([i & 1 ? car.hi[0] : car.lo[0], i & 2 ? car.hi[1] : car.base, i & 4 ? car.hi[2] : car.lo[2]], at), z = V.dot(eyeDir, p); d = Math.max(d, z + Math.abs(V.dot(x, p)) / kx, z + Math.abs(V.dot(y, p)) / ky); }
      return d;
    }
    // A building or a tree from where one would take its picture. `eye`: how high
    // one stands, in metres; `most`: how far off at most, then one looks up at it.
    stand(car, yaw, eye, fov, fill = 0.86, most = 1e9) {
      const at = this.centre(car), g = 0; let pitch = 0, dist = 1; yaw *= RAD;
      for (let i = 0; i < 6; i++) { dist = this.distance(car, yaw, pitch, fov, at, fill); if (dist > most) { dist = most; at[1] = Math.min(at[1], g + eye + most * 0.46); } pitch = Math.asin(Math.max(-0.95, Math.min(0.95, (g + eye - at[1]) / dist))); }
      return { yaw, pitch, at, fov, dist };
    }
    // How close one goes to a wall or a trunk: to a place on it that one sees from
    // the front, on a building beside a window or a door.
    closeTo(car) {
      if (car.sort === 'furniture' || car.sort === 'materials') { const big = Math.max(...car.size), S = car.size; for (const y of [0.62, 0.45, 0.8, 0.3]) for (const x of [0.1, -0.12, 0.28, -0.3, 0]) { const o = [car.mid[0] + x * S[0], car.lo[1] + y * S[1], car.hi[2] + big], h = BV.cast(car.tree, o, [0, 0, -1], 1e9, true); if (h && h.t < big + 0.75 * S[2]) return { at: [o[0], o[1], o[2] - h.t], wide: Math.max(0.08, 0.30 * big) }; } return { at: this.centre(car), wide: Math.max(0.08, 0.45 * big) }; }
      const t = car.tree, g = car.ground, far = 3 * Math.max(...car.size) + 5, look = (x, y) => { const h = BV.cast(t, [x, g + y, car.hi[2] + far], [0, 0, -1], 1e9, true); return h ? { p: [x, g + y, car.hi[2] + far - h.t], mat: h.mat } : null; };
      if (car.sort === 'plants') { for (const y of [1.3, 0.9, 0.5, 0.25]) { const h = look(car.mid[0] * 0 + 0, y); if (h) return { at: h.p, wide: Math.min(1.1, 0.35 + 0.1 * car.size[1]) }; } return { at: this.centre(car), wide: 0.8 }; }
      const n = 90, w = car.size[0], y = Math.min(1.5, car.size[1] * 0.4), row = Array.from({ length: n }, (_, i) => look(car.lo[0] + ((i + 0.5) / n) * w, y)), wall = (h) => h && (car.tiled(car.mats[h.mat]) || h.mat === car.main); let best = null, least = 1e9;
      row.forEach((h, i) => { if (!wall(h)) return; let near = 9; for (let k = 1; k < 12; k++) for (const s of [1, -1]) { const o = row[i + s * k]; if (o && !wall(o)) near = Math.min(near, Math.abs((k * w) / n - 0.55)); } const cost = near + 0.05 * Math.abs(h.p[0]) + 0.3 * (car.hi[2] - h.p[2]); if (cost < least) { least = cost; best = h; } });
      return best ? { at: best.p, wide: 1.9 } : { at: this.centre(car), wide: Math.max(1.5, 0.3 * car.size[1]) };
    }
    // The views have one key each; what a wheel is to a car, the street is to a house.
    static viewFor(car, name) { const house = { wheel: 'street', below: 'street', paint: 'wall', bark: 'wall', top: 'air' }, thing = { ...house, wheel: 'air', street: 'air', below: 'front34', cabin: 'front34' }, as = { vehicles: { street: 'wheel', below: 'wheel', wall: 'paint', bark: 'paint', air: 'top' }, buildings: house, street: { ...house, cabin: 'front34' }, plants: { wheel: 'below', street: 'below', paint: 'bark', wall: 'bark', top: 'air', cabin: 'front34' }, furniture: thing, stones: thing, materials: thing }; return (car && as[car.sort][name]) || name; }
    preset(name, car = this.car) {
      name = App.viewFor(car, name); if (car.rooted && name !== 'cabin') {
        const H = car.hi[1] - car.base, W = Math.max(car.size[0], car.size[2]), eye = Math.max(Math.min(1.65, 0.6 * H), Math.min(9, 0.42 * H)), lens = 25 * RAD, flat = H < W / 6, above = (y, p) => { const at = this.centre(car), yaw = y * RAD, pitch = p * RAD; return { yaw, pitch, at, fov: lens, dist: this.distance(car, yaw, pitch, lens, at, 0.88) }; };
        // Furniture as one stands before it; what hangs is seen from below.
        if (car.sort === 'furniture' || car.sort === 'materials') { const high = car.lo[1] > 1.3, L = LENS, to = { front34: [35, 15], side: [90, 9], front: [0, 9], rear34: [145, 15], rear: [180, 9], high34: [38, 34], air: [32, 55] }[name]; if (name !== 'wall') { const [y, p] = to || [35, 15], at = this.centre(car), yaw = y * RAD, pitch = (high ? -0.8 * p : p) * RAD; return { yaw, pitch, at, fov: L, dist: this.distance(car, yaw, pitch, L, at, car.sort === 'materials' ? 1.26 : 0.86) }; } }
        // Something flat, a road or a square, is seen from above.
        if (flat && ['front34', 'side', 'front', 'rear34', 'rear'].includes(name)) return above({ front34: 37, side: 90, front: 0, rear34: 145, rear: 180 }[name], 30);
        switch (name) {
          case 'side': return this.stand(car, 90, eye, lens); case 'front': return this.stand(car, 0, eye, lens); case 'rear': return this.stand(car, 180, eye, lens); case 'rear34': return this.stand(car, 145, eye, lens); case 'high34': case 'air': return above(38, flat ? 55 : 36);
          case 'street': return this.stand(car, 27, Math.min(1.65, 0.6 * H), 56 * RAD, 0.94, Math.max(9, 0.5 * W + 26));
          case 'below': return { yaw: 25 * RAD, pitch: -50 * RAD, at: [car.mid[0], car.ground + Math.max(0.4 * H, 1), car.mid[2]], fov: 62 * RAD, dist: Math.max(0.6, (Math.max(0.4 * H, 1) - Math.min(1.4, 0.2 * H)) / Math.sin(50 * RAD)) };
          case 'wall': case 'bark': { const { at, wide } = this.closeTo(car); return { yaw: 32 * RAD, pitch: 4 * RAD, at, fov: lens, dist: wide / (2 * Math.tan(lens / 2)) }; }
          default: return this.stand(car, 37, eye, lens);
        }
      }
      const fov = LENS, mid = this.centre(car), near = Math.max(Math.min(1, car.big), Math.pow(car.big, 0.75));
      const round = (yaw, pitch, fill) => { yaw *= RAD; pitch *= RAD; return { yaw, pitch, at: mid, fov, dist: this.distance(car, yaw, pitch, fov, mid, fill) }; };
      const wheel = car.groups.find((g) => g.name === 'wheel_fl') || car.groups.find((g) => g.wheel && !g.hub);
      switch (name) {
        case 'side': return round(90, 2.5); case 'front': return round(0, 4, 0.8); case 'rear': return round(180, 5, 0.8); case 'rear34': return round(145, 9); case 'top': return round(90, 88, 0.9);
        case 'low34': return round(30, 1.5); case 'high34': return round(40, 24);
        case 'wheel': { if (!wheel) return round(50, 9, 1.7); const p = wheel.at; return { yaw: 66 * RAD, pitch: 5 * RAD, at: [p[0], p[1], p[2]], fov, dist: 2.95 * (p[1] / 0.34) }; }
        case 'paint': { const p = this.nearPaint(car, wheel ? [car.hi[0], wheel.at[1] * 2 + 0.24, wheel.at[2] - 0.16] : [car.hi[0], car.base + (car.hi[1] - car.base) * 0.55, car.mid[2] + car.size[2] * 0.22]); return { yaw: 58 * RAD, pitch: 24 * RAD, at: p, fov, dist: 0.63 * near }; }
        // At the driver's eyes, or another seat's: a glance at the dash, a little to the middle.
        case 'cabin': { if (!car.sitsIn) return round(37, 24); const { eye: e, to } = this.seatOf(car); if (to) { const d = V.unit(to); return { yaw: Math.atan2(-d[0], -d[2]), pitch: Math.max(-1.1, Math.min(1.2, Math.asin(-d[1]))), at: [...e], fov: 60 * RAD, dist: 0.03 }; } return { yaw: (180 - Math.sign(Math.round(e[0] * 8)) * (this.seat && e[2] < car.seats[0].eye[2] - 0.4 ? 15 : 7)) * RAD, pitch: 9 * RAD, at: [...e], fov: 60 * RAD, dist: 0.03 }; }
        default: return round(37, 7.5);
      }
    }
    nearPaint(car, want) {
      let best = 1e9, out = want; const { pos, idx, nor } = car.glb;
      for (const q of car.list) { if (q.mat !== car.main) continue; for (let i = q.first; i < q.first + q.count; i += 3) { const v = idx[i], x = pos[v * 3], y = pos[v * 3 + 1], z = pos[v * 3 + 2]; if (x < 0 || nor[v * 4] < 9000 || nor[v * 4 + 1] < 6000) continue; const d = (x - want[0]) ** 2 + (y - want[1]) ** 2 + (z - want[2]) ** 2; if (d < best) { best = d; out = [x, y, z]; } } }
      return out;
    }
    where(name) {
      const car = this.car; if (!car) return null; if (!/^-?[\d.]+,/.test(name)) return this.preset(name, car);
      const n = name.split(',').map(Number), mid = this.centre(car), to = { yaw: n[0] * RAD, pitch: n[1] * RAD, at: n.length > 5 ? n.slice(3, 6) : mid, fov: n[6] ? n[6] * RAD : LENS };
      to.dist = n[2] || this.distance(car, to.yaw, to.pitch, to.fov, to.at); return to;
    }
    // ---- inside: the eye stays at a seat and looks around from there
    seatOf(car) { if (this.walk && this.walk.on && car === this.walk.car) return this.walk.seat; return car.seats[Math.min(this.seat || 0, car.seats.length - 1)]; }
    sit(i) { const n = this.car ? this.car.seats.length : 1; this.seat = ((i % n) + n) % n; this.view('cabin'); }
    camOf(s, c = this.cam) { if (this.seat === null || !s.car || !this.car || s.car === this.car) return c; return { ...c, at: V.add(c.at, V.sub(this.seatOf(s.car).eye, this.seatOf(this.car).eye)) }; }
    look_(f) { this.goal = null; const c = this.cam; f(c); c.pitch = Math.max(-1.15, Math.min(1.25, c.pitch)); c.fov = Math.max(0.30, Math.min(1.75, c.fov)); const h = this.head; for (const [i, m] of [0.30, 0.13, 0.30].entries()) h[i] = Math.max(-m, Math.min(m, h[i])); c.at = V.add(this.seatOf(this.car).eye, h); this.redraw(); }
    view(name, at_once = false) { if (this.walk && this.walk.on) this.walk.stop(); if (name === 'cabin' && this.car && !this.car.sitsIn) name = 'high34'; name = App.viewFor(this.car, name); this.viewName = name; if (name !== 'cabin') this.seat = null; else { if (this.seat === null) this.seat = 0; this.head = [0, 0, 0]; } const to = this.where(name); if (to) this.fly(to, at_once); this.tell('view'); }
    fly(to, at_once) {
      if (at_once) { this.cam = { ...this.cam, ...to }; this.goal = null; this.redraw(); return; }
      const d = to.yaw - this.cam.yaw; to.yaw = this.cam.yaw + d - 2 * Math.PI * Math.round(d / (2 * Math.PI));
      this.goal = { from: { ...this.cam }, to: { ...this.cam, ...to }, t: 0, long: 0.75 }; this.wake();
    }
    // A chosen view keeps fitting when the picture's shape or the panels change.
    settleView() { if (this.seat !== null && this.car) { if (!this.goal) this.redraw(); return; } if (this.viewName && this.car) { const q = this.goal; if (q) { const to = this.where(this.viewName); if (to) { q.to = { ...q.to, dist: to.dist, at: to.at }; } } else this.view(this.viewName, true); } }
    // Room the panels take, eased.
    setInset(to, at_once) {
      const from = { ...this.inset }, keys = ['l', 'r', 't', 'b']; if (keys.every((k) => from[k] === to[k])) return;
      if (this.insetMove) this.live.delete(this.insetMove);
      if (at_once) { this.inset = to; this.settleView(); this.redraw(); return; }
      let t = 0; this.insetMove = (dt) => { t = Math.min(1, t + dt / 0.28); const e = 1 - (1 - t) ** 3; for (const k of keys) this.inset[k] = from[k] + (to[k] - from[k]) * e; this.settleView(); return t < 1; };
      this.live.add(this.insetMove); this.wake();
    }
    // Moved by hand: no preset is on any more.
    nudge(f) { this.goal = null; f(this.cam); const c = this.cam, up = !!this.car && this.car.rooted; c.pitch = Math.max(up ? -1.2 : -0.12, Math.min(1.5533, c.pitch)); const B = this.car ? this.car.big : 1, low = this.car ? this.car.ground : 0, top = this.car ? this.car.hi[1] * 1.2 : 0; c.dist = Math.max(0.10 * Math.min(1, B), Math.min(60 * B, c.dist)); c.at[1] = Math.max(low + 0.02 * Math.min(1, B), Math.min(Math.max(6 * B, top), c.at[1])); { const least = low + (up ? Math.min(1.5, Math.max(0.05, 0.16 * c.dist)) : 0.03 * Math.min(B, 1 + c.dist * 0.02)); if (c.at[1] + c.dist * Math.sin(c.pitch) < least) c.pitch = Math.asin(Math.max(-1, Math.min(1, (least - c.at[1]) / c.dist))); } if (this.viewName) { this.viewName = null; this.tell('view'); } this.redraw(); }

    // ---- lamps: what is switched on, for all that is shown
    setLamps(q) {
      if ('turn' in q && q.turn !== this.lamps.turn) q.since = performance.now(); if (q.flash && !this.lamps.flash) q.sinceF = performance.now(); Object.assign(this.lamps, q); for (const s of this.slots) if (s.car) Object.assign(s.car.wants, this.lamps);
      if (!this.easing) { this.easing = (dt) => { let more = false; for (const s of this.slots) if (s.car && s.car.easeLamps(dt)) more = true; if (!more) this.easing = null; return more; }; this.live.add(this.easing); }
      this.tell('lamps'); this.wake();
    }
    // The pedal and the drive both brake; either is enough.
    brake(who, on) { this.braking[who] = on ? 1 : 0; const b = Math.max(0, ...Object.values(this.braking)); if (b !== this.lamps.brake) this.setLamps({ brake: b }); }
    // Turned wheels switch the signal on that side on, straight ones off again.
    steerTo(a) {
      for (const s of this.slots) if (s.car) { s.car.steer = a; s.car.pose(); if (s.car.tracks && s.car.tracks.spins) this.live.add(this.drive.go); } this.redraw(); const L = this.lamps, deg = a / RAD, side = deg > 8 ? 'left' : deg < -8 ? 'right' : '';
      if (side && this.auto && L.turn !== 'hazard') { if (L.turn !== side) this.setLamps({ turn: side }); this.byWheel = side; } else if (this.byWheel && Math.abs(deg) < 5) { if (L.turn === this.byWheel) this.setLamps({ turn: '' }); this.byWheel = ''; }
    }

    // ---- drawing
    redraw() { this.endPhoto(); for (const s of this.slots) s.view.n = 0; this.wake(); }
    // What stands in the rain needs its shaders first, and the relief of what
    // lies in tiles its heights, one after the other. True while that goes on.
    soak() {
      const W = this.weather, damp = W.wet + W.fall > 0; let more = false; for (const s of this.slots) {
        const c = s.car; if (!c || !c.bake || !c.airy) continue; if (!damp) { c.rains = false; continue; } if (!c.rains) { if (!this.shotMode && !c.rainy(this.g, s.place)) { more = true; continue; } c.rains = true; s.view.n = 0; }
        let one = BV.nextHeight(this.g, c); while (one && this.shotMode) one = BV.nextHeight(this.g, c); if (one) { s.view.n = 0; more = true; }
      } return more;
    }
    // A photo of what one sees now (photo.js). Time stands still for it, and it
    // starts once the picture is ready; whatever changes the picture ends it.
    shoot() {
      if (this.photo) { this.endPhoto(); return; } if (BV.MODES[this.look.mode] !== 0 || this.look.mode !== 'full') this.setMode('full');
      for (const s of this.slots) { const c = s.car; if (!c) return; c.lampsAt(); if (c.wants.turn && c.wants.hold === null) { c.sigNow = [c.wants.turn !== 'right' ? 1 : 0, c.wants.turn !== 'right' ? 1 : -1, c.wants.turn !== 'left' ? 1 : 0, c.wants.turn !== 'left' ? 1 : -1]; c.stillOld = true; c.stamp++; } if (c.wants.flash && c.wants.hold === null) { c.flashNow = 1; c.stamp++; } }
      this.photo = { list: null, share: 0, done: false }; this.tell('photo'); this.wake();
    }
    endPhoto() { const p = this.photo; if (!p) return; this.photo = null; for (const x of p.list || []) x.q.free(); for (const s of this.slots) { s.view.over = null; s.view.fresh = true; } this.tell('photo'); this.wake(); }
    // Its next piece; both halves in turn. True while there is more to do.
    expose(dt) {
      const p = this.photo; if (!p.list) p.list = this.slots.map((s, i) => { const f = this.free(i); return { s, q: new BV.Photo(this, s, { ...this.camOf(s), sx: f.sx, sy: f.sy }) }; });
      const open = p.list.filter((x) => !x.q.done); if (!open.length) return false; const x = open.reduce((a, b) => (b.q.share < a.q.share ? b : a)); p.pace = (p.pace || 0.016) * 0.9 + 0.1 * Math.max(0.004, Math.min(0.017, dt)); x.q.step(this.shotMode ? 11 : p.pace * 480);
      if (x.q.fresh) { x.q.fresh = false; this.slots.forEach((s, i) => { const a = this.area(i); s.view.show(null, a.x, a.y, a.w, a.h); }); }
      const was = p.share; p.share = p.list.reduce((a, b) => a + b.q.share, 0) / p.list.length; p.done = p.list.every((b) => b.q.done); if (p.done || Math.floor(p.share * 200) !== Math.floor(was * 200)) this.tell('photo'); return !p.done;
    }
    // `still`: only an indicator goes on or off, the rest of the picture rests.
    wake(still) { if (this.world && this.world.on) return; if (!this.raf && !document.hidden) this.raf = requestAnimationFrame((t) => { try { this.frame(t); } catch (e) { console.error(e); if (this.shotMode) document.title = 'error: ' + e.message; this.tell('error', e.message); } }); if (!still) this.resting = false; }
    frame(now) {
      this.raf = 0;
      const took = this.last ? (now - this.last) / 1000 : 0.016, dt = Math.min(0.05, took); let moving = false; this.last = now;
      if (this.goal) {
        const q = this.goal; q.t = Math.min(1, q.t + dt / q.long); const e = q.t < 0.5 ? 4 * q.t ** 3 : 1 - Math.pow(-2 * q.t + 2, 3) / 2, a = q.from, b = q.to, mix = (x, y) => x + (y - x) * e;
        this.cam = { ...b, yaw: mix(a.yaw, b.yaw), pitch: mix(a.pitch, b.pitch), dist: Math.exp(mix(Math.log(a.dist), Math.log(b.dist))), fov: mix(a.fov, b.fov), at: V.mix(a.at, b.at, e) };
        if (q.t >= 1) this.goal = null; moving = true;
      }
      const held = !!this.photo; if (this.turntable && !this.goal && !held) { this.cam.yaw += dt * 0.32; moving = true; }
      if (!held) for (const f of this.live) { const more = f(dt); if (more === undefined || more) moving = true; if (more === false) this.live.delete(f); }
      // Rotors and the like run on while the rest of the picture stands: it
      // stays, and they blur in it.
      let whirl = false; if (!this.shotMode && !held) for (const s of this.slots) if (s.car && s.car.bake && s.car.whirl(dt)) { whirl = true; s.view.n = Math.min(s.view.n, 9); }
      // Rain goes on by itself too, and things dry.
      if (!held && this.soak()) whirl = true;
      if (!this.shotMode && !held && this.weather.step(dt)) { whirl = true; for (const s of this.slots) s.view.n = Math.min(s.view.n, 6); }
      // The indicators keep their own time.
      let wait = Infinity; for (const s of this.slots) { const c = s.car; if (!c || !c.bake) continue; const was = c.stamp; if (!held || c.wants.hold !== null) wait = Math.min(wait, c.signal(now)); if (c.stamp !== was) { s.view.fresh = true; if (s === this.slots[this.active]) this.tell('flash', c.sigNow); } if (c.stillOld) s.view.n = 0; }
      if (moving) for (const s of this.slots) s.view.n = 0;
      let more = moving || whirl, done = !whirl, any = false; if (this.g.feed(this.shotMode ? Infinity : moving || whirl ? 5 : 12, this.shotMode || !this.slots.some((s) => s.bake))) { more = true; done = false; }
      if (this.g.sharper) { this.g.sharper = false; for (const s of this.slots) s.view.n = 0; more = true; } for (const s of this.slots) if (s.car && !s.car.sharp) done = false;
      // How far behind the card is tells how much more it gets.
      const free = this.shotMode || this.lot(moving || whirl); this.slots.forEach((s, i) => {
        if (s.busy) done = false;
        const b = s.bake; if (!b) return; done = false; more = true; if (!b.ended && (b.sum || free)) { b.ended = b.step(this.shotMode ? 24 : Math.max(1, Math.round(14 * this.pace)), this.shotMode); if (!b.sum && !b.ended) this.gave(); }
        // Its light, and all its pictures.
        if (b.ended && !b.told) { b.told = true; performance.mark('baked'); } if (b.ended && b.car.fed && this.shared.full) this.arrive(s, b.car, b.place); else { s.share = b.ended ? 1 : b.at / b.total; this.tell('share', i); }
      });
      // The room one is in, or is on the way to, gets its light a little at a time.
      const ready = (s) => s.car && s.car.bake && s.place;
      for (const s of this.slots) {
        const c = s.car, at = ready(s) && c.inRows ? c.roomAt(BV.eyeOf(this.camOf(s, this.goal ? this.goal.to : this.cam))) : null, r = at || (ready(s) && c.inRows && c.openHall()) || null; if (!r) { s.room = null; continue; }
        // A hall that one only sees from outside waits until the picture stands.
        if (!at && !this.shotMode && (moving || s.view.n < s.view.most)) { if (r.done && r.key === s.place.key + c.litBy) s.room = r.key + r.eye; continue; }
        const key = s.place.key + c.litBy; if (!s.view.halls(c) || (r.key !== key && s.bake && s.bake.car === c)) { more = true; done = false; continue; } if (r.key !== key) { r.start(s.place, key); this.pace = Math.min(this.pace, 1.2); } if (!r.done && free) { const was = r.phase; r.step(this.shotMode ? 1e4 : Math.max(32, Math.round(160 * this.pace))); if (!this.shotMode) this.gave(); if (r.phase !== was && r.ready) s.view.n = 0; }
        if (!r.done) { more = true; done = false; } else if (s.room !== key + r.eye) { s.room = key + r.eye; s.view.n = 0; }
      }
      const k = moving || whirl ? this.quality : 1;
      this.slots.forEach((s, i) => {
        const v = s.view, a = this.area(i); if (v.scale !== k) { v.scale = k; v.n = 0; } if (!ready(s)) { if (!s.blank || s.blank !== a.w + 'x' + a.h) any = true; return; } s.blank = null; v.fit(a.w, a.h);
        // Indicators at rest are a picture of their own over the other one: drawn
        // while they run outwards, then kept, and shown as bright as they are now.
        const c = s.car, q = c.sigNow, beats = c.wants.flash ? c.beats.length : 0, part = !moving && !whirl && (c.wants.turn || beats) && BV.MODES[this.look.mode] === 0 ? 1 : 0, bright = Math.max(q[0], q[2]), held = c.wants.hold !== null; if (v.part !== part) { v.part = part; v.n = v.m = 0; }
        v.blinks = !!part && bright > 0; v.swept = v.blinks && !held && Math.max(q[1], q[3]) < 1; v.level = held ? 1 : bright; v.lack = v.blinks && !v.swept && (held || bright === 1); v.flashes = c.flashNow;
        // Of the flashing lights the beat with the fewest samples is next, one that burns first.
        v.beat = -1; if (part && beats) { let low = BLINKS; if (!v.n) v.fm = [0, 0, 0, 0]; for (let b = 0; b < beats; b++) { const lit = c.flashNow >> b & 1, m = v.fm[b] - (lit ? 0.5 : 0); if (v.fm[b] < BLINKS && m < low && (!held || lit)) { low = m; v.beat = b; } } }
        if (v.beat >= 0 || v.n < v.most || moving || v.fresh || (v.lack && v.m < BLINKS)) any = true;
      });
      if (any) this.slots.forEach((s, i) => {
        const a = this.area(i), f = this.free(i), v = s.view; if (!ready(s)) { this.blank(a); s.blank = a.w + 'x' + a.h; return; } v.moving = moving;
        const cam = { ...this.camOf(s), sx: f.sx, sy: f.sy }; if (!v.n) { v.m = 0; v.fm = [0, 0, 0, 0]; } if (this.shotMode && !moving) s.car.blur(v.n % 32 ? BV.halton(v.n, 5) - 0.5 : 0); if (v.n < v.most || moving) v.draw(s.car, s.place, cam, this.look, v.part); if (v.swept) v.draw(s.car, s.place, cam, this.look, 3); else if (v.lack && v.m < BLINKS) v.draw(s.car, s.place, cam, this.look, 2); if (v.beat >= 0) v.draw(s.car, s.place, cam, this.look, 4 + v.beat);
        v.fresh = false; v.show(null, a.x, a.y, a.w, a.h); if (v.n < v.most || (v.lack && v.m < BLINKS) || v.beat >= 0) { more = true; if (v.n < v.most || s.car.wants.hold !== null) done = false; }
      });
      // Slow cards get fewer points while things move.
      if ((moving || whirl) && dt > 0.026) { if (++this.slow > 6) { this.quality = Math.max(0.5, this.quality - 0.15); this.slow = 0; } this.quick = 0; } else if (moving || whirl) { this.slow = Math.max(0, this.slow - 1); if (dt < 0.0125 && ++this.quick > 90) { this.quality = Math.min(1, this.quality + 0.1); this.quick = 0; } }
      this.tell('frame', dt);
      if (held && done && !moving && this.photo && this.expose(dt)) { more = true; done = false; }
      const rests = this.resting; if (more || wait === 0) { this.wake(true); if (more && !done) this.resting = false; } else { this.last = 0; if (wait < Infinity) { clearTimeout(this.alarm); this.alarm = setTimeout(() => this.wake(true), Math.max(1, wait)); } }
      if (done && !moving && !whirl && !rests) { this.resting = true; this.tell('rest'); this.later(); this.prepare(); for (const s of this.slots) if (ready(s) && s.car.roomy()) s.view.halls(s.car); }
    }
    // The rooms nobody is in yet get their light while there is nothing else to
    // do, the nearest first, so that one never comes into a dark one.
    prepare() {
      if (this.shotMode || this.preparing) return; const go = () => { this.preparing = 0;
        const s = this.slots[this.active], c = s && s.car; if (!this.resting || document.hidden || !c || !s.place || !c.bake || s.bake || !c.inRows || !c.roomy() || (this.world && this.world.on)) return;
        if (!s.view.halls(c)) { this.preparing = setTimeout(go, 120); return; } const key = s.place.key + c.litBy, eye = BV.eyeOf(this.camOf(s)), far = (q) => V.len(V.sub(q.eye, eye));
        const q = c.seats.concat(c.roams).filter((q) => !q.hall || (q.hall.wide && !(q.hall.done && q.hall.key === key))).sort((a, b) => far(a) - far(b))[0]; if (!q || c.seats.concat(c.roams).filter((o) => o !== q && far(o) < far(q)).length > 11) return;
        if (!q.hall) q.hall = new BV.Room(c, q.eye, q.to); const r = q.hall; if (r.wide) { if (r.key !== key) { r.start(s.place, key); this.pace = Math.min(this.pace, 1.2); } else if (this.lot(true)) { r.step(Math.max(32, Math.round(160 * this.pace))); this.gave(); } } this.preparing = requestAnimationFrame(go);
      }; this.preparing = requestAnimationFrame(go);
    }
    // Is it time for another lot of work beside the picture, and how large may it
    // be: one waits at the card while things move, two when nothing does.
    lot(moving) {
      const n = this.g.behind(), most = moving ? 1 : 2; if (n >= most) { if (++this.waits > 1) this.pace = Math.max(0.08, this.pace * 0.7); return false; }
      if (!n && !this.waits && this.did) this.pace = Math.min(12, this.pace * (moving ? 1.15 : 1.4)); this.did = false; this.waits = 0; return true;
    }
    // One lot is on its way to the card.
    gave() { this.g.flag(); this.did = true; }
    blank(a) {
      const gl = this.g.gl, c = BV.PLACES[this.look.place].n === 1 ? 0.86 : 0.075;
      gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.enable(gl.SCISSOR_TEST); gl.scissor(a.x, a.y, a.w, a.h); gl.clearColor(c, c, c, 1); gl.clear(gl.COLOR_BUFFER_BIT); gl.disable(gl.SCISSOR_TEST);
    }

    // What is on the canvas now, as an address.
    picture() { for (const s of this.slots) if (!s.car || !s.place || !s.car.bake) return null; this.slots.forEach((s, i) => { const a = this.area(i); s.view.show(null, a.x, a.y, a.w, a.h); }); return this.canvas.toDataURL('image/png'); }

    // A small picture for the list, as a JPEG address.
    thumb(slot, w = 480, h = 270) {
      const s = this.slots[slot], g = this.g, gl = g.gl; if (!s.car || !s.place || !s.car.bake) return null;
      const v = new BV.View(g, this.shared); v.scale = 1; v.ev = this.look.ev; v.fit(w * 2, h * 2);
      const keep = this.inset, was = this.slots; this.inset = { l: 0, r: 0, t: 0, b: 0 };
      const yaw = 37 * RAD, pitch = 7.5 * RAD, fov = LENS, at = this.centre(s.car), area = this.area; this.area = () => ({ x: 0, y: 0, w: w * 2, h: h * 2 }); this.slots = [s];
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
  // What the address says of the lamps.
  BV.lampsFrom = (q) => { const num = (k) => Math.max(0, Math.min(1, Number(q.get(k)) || 0)); return { lights: { off: 0, day: 1, low: 2, high: 3 }[q.get('lights')] ?? (num('lamps') > 0.4 ? 2 : 0), brake: num('brake'), reverse: num('reverse'), fog: num('fog'), turn: ['left', 'right', 'hazard'].includes(q.get('turn')) ? q.get('turn') : '', flash: num('flash'), engine: num('engine') }; };
  BV.go = async (query) => {
    if (new URLSearchParams(query).get('sec') === 'world') return BV.goWorld(new URLSearchParams(query)); if (BV.app.world && BV.app.world.on) BV.app.world.close();
    const app = BV.app, q = new URLSearchParams(query), num = (k) => Math.max(0, Math.min(1, Number(q.get(k)) || 0));
    // Until all is set, a picture that has come to rest is not yet the one asked for.
    document.title = 'busy'; app.shotMode = app.setting = true; app.endPhoto(); if (q.has('tone')) BV.tone = Number(q.get('tone'));
    const id = q.get('id') || (app.list[0] && app.list[0].id), other = q.get('with');
    app.look.mode = q.get('mode') in BV.MODES ? q.get('mode') : 'full'; app.look.place = q.get('env') in BV.PLACES ? q.get('env') : 'studio';
    app.look.water = q.get('sea') !== '0'; app.look.ev = Number(q.get('ev')) || 0; for (const s of app.slots) s.view.ev = app.look.ev; app.viewName = q.get('view') || 'front34'; app.seat = app.viewName === 'cabin' ? Number(q.get('seat')) || 0 : null;
    if (other) await app.compare(id, other); else await app.single(id);
    for (const s of app.slots) if (s.car) { if (s.car.flies) s.car.lift = Number(q.get('lift')) || 0; for (const w of (q.get('pose') || q.get('parts') || '').split(/[,;]/)) { const [n, v] = w.split(':'), as = (n || '').trim().toLowerCase(), all = s.car.moves.filter((m) => m.name === as || m.pair === as || m.title.toLowerCase() === as || (m.gear && as === 'gear')); for (const m of as ? all : []) { if (m.kind === 'spin') { m.turns = Number(v) || 0; s.car.pose(); } else s.car.set(m, Number(v) || 0); } } if (q.get('color')) s.car.setPaint({ ...s.car.ownPaint, color: '#' + q.get('color').replace('#', '') }); else if (s.car.paint) s.car.setPaint(null); await app.lit(s); }
    { const W = app.weather; W.on = false; W.auto = null; W.fall = num('rain'); W.t = q.has('t') ? Number(q.get('t')) : 12.3; W.held = q.has('wet') || W.fall > 0; W.wet = q.has('wet') ? num('wet') : W.fall > 0 ? 1 : W.rest(); }
    for (const s of app.slots) {
      const c = s.car; if (!c) { app.setting = false; document.title = 'error: ' + (s.error || 'nothing loaded'); return; }
      Object.assign(c.level, { mud: num('mud'), dust: num('dust'), scratches: num('scratches'), water: num('water'), dents: num('dents') });
      const L = BV.lampsFrom(q); Object.assign(app.lamps, L); Object.assign(c.wants, L, { hold: L.turn || L.flash ? (q.has('phase') ? num('phase') : L.turn ? 0.4 : 0.05) : null }); c.lampsAt();
      c.domeOn = q.get('dome') !== '0'; c.wet = num('wet'); c.steer = (Number(q.get('steer')) || 0) * RAD; c.spin = Number(q.get('spin')) || 0; c.twist = Number(q.get('twist')) || 0; c.turning = c.bent = 0; c.pose(); c.dents();
    }
    app.setting = false; app.view(app.viewName || q.get('view') || 'front34', true); app.redraw(); if (q.get('photo') === '1') { app.soak(); app.shoot(); }
  };
})();
