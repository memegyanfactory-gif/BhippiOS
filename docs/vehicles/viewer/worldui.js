// The section "World" on the page: its views as pictures on the left, the hour,
// the weather and how one moves below, keys and mouse. The scene is world.js.
'use strict';
(() => {
  const BV = window.BV, { V, svg } = BV, { h, button, say, press, num } = BV.dom, P = BV.Ui.prototype, RAD = Math.PI / 180;
  Object.assign(BV.ICON, {
    s_world: '<circle cx="12" cy="12" r="8.700"/><path d="M3.300 12h17.400M12 3.300c2.500 2.500 3.700 5.400 3.700 8.700s-1.200 6.200-3.700 8.700c-2.500-2.500-3.700-5.400-3.700-8.700S9.500 5.800 12 3.300z"/>',
    w_fly: '<path d="M20.500 3.500L10.300 13.700M20.500 3.500l-6.300 17-3.900-6.800-6.800-3.900z"/>', w_walk: '<circle cx="13" cy="4.700" r="1.800"/><path d="M12.300 8.800l-1.500 5.400 3.200 2.900.9 4.100M10.800 14.200l-1 3.300-2.700 3.300M12.300 8.800L9 10.500l-.9 3M12.300 8.800l2.400 3 2.900.8"/>',
    w_dawn: '<path d="M7.200 17a4.800 4.800 0 0 1 9.600 0M3 17h18M6 20.300h12M12 3.700v5M9.700 5.900L12 3.700l2.300 2.200M4.900 10.300l1.300 1.200M19.100 10.300l-1.300 1.200"/>', w_dusk: '<path d="M7.200 17a4.800 4.800 0 0 1 9.600 0M3 17h18M6 20.300h12M12 3.700v5M9.700 6.500L12 8.700l2.300-2.200M4.900 10.300l1.300 1.200M19.100 10.300l-1.300 1.200"/>',
    w_rain: '<path d="M7.300 15.300a4.100 4.100 0 0 1-.5-8.100 5.400 5.400 0 0 1 10.400 1.300 3.500 3.500 0 0 1-.2 6.800M9 14.200l-1.400 3.500M13 14.200l-2 5.300M16.700 14.200l-1.400 3.500"/>',
    w_views: '<rect x="3.500" y="4" width="17" height="11" rx="2"/><path d="M4 13l4.300-4 3.700 3.500 2.600-2.300 5.600 4"/><path d="M5 19.500h3.300M10.400 19.500h3.300M15.800 19.500H19"/>',
  });
  const HOURS = [[7.4, 'Morning', 'w_dawn'], [12.5, 'Noon', 'sun'], [19.1, 'Evening', 'w_dusk'], [22.5, 'Night', 'moon']];
  const clock = (t) => { const m = Math.round(t * 60) % 1440; return `${String(Math.floor(m / 60)).padStart(2, '0')}:${String(m % 60).padStart(2, '0')}`; };
  const partOf = (t) => (t < 5.6 || t >= 20.4 ? 'night' : t < 10.5 ? 'morning' : t < 15.5 ? 'midday' : t < 18 ? 'afternoon' : 'evening');
  const slug = (n) => String(n).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
  const CODES = { KeyW: 'w', KeyA: 'a', KeyS: 's', KeyD: 'd', KeyQ: 'q', KeyE: 'e', Space: ' ', ArrowUp: 'arrowup', ArrowDown: 'arrowdown', ArrowLeft: 'arrowleft', ArrowRight: 'arrowright', ShiftLeft: 'shift', ShiftRight: 'shift' };

  // ---- mouse, pen and touch
  class Grip {
    constructor(ui, w) {
      const el = (this.el = ui.app.canvas); this.ui = ui; this.w = w; this.down = new Map();
      el.addEventListener('pointerdown', (e) => this.start(e)); el.addEventListener('pointermove', (e) => this.move(e)); for (const t of ['pointerup', 'pointercancel']) el.addEventListener(t, (e) => this.stop(e));
      el.addEventListener('wheel', (e) => { if (!w.on) return; e.preventDefault(); w.touched(); const k = e.deltaMode === 1 ? 32 : e.deltaMode === 2 ? 400 : 1; w.push = (w.push || 0) - Math.max(-240, Math.min(240, e.deltaY * k)) * (e.ctrlKey ? 0.02 : 0.0042); w.goal = null; w.wake(); }, { passive: false });
      el.addEventListener('dblclick', (e) => { if (w.on && !this.far) this.go(e); });
      for (const t of ['pointermove', 'pointerdown', 'keydown']) window.addEventListener(t, () => { if (w.on) w.touched(); }, { passive: true });
    }
    at(e) { const r = this.el.getBoundingClientRect(); return [((e.clientX - r.left) / r.width) * 2 - 1, 1 - ((e.clientY - r.top) / r.height) * 2]; }
    start(e) {
      if (!this.w.on) return; this.el.focus({ preventScroll: true }); this.ui.app.tell('press'); this.down.set(e.pointerId, [e.clientX, e.clientY]); this.far = 0; this.w.glide = null;
      if (e.button === 2 && e.pointerType === 'mouse') { this.how = 'look'; const p = this.el.requestPointerLock && this.el.requestPointerLock(); if (p && p.catch) p.catch(() => {}); return; }
      this.el.setPointerCapture(e.pointerId); this.how = e.button === 1 || e.shiftKey && e.pointerType !== 'touch' && !this.w.keys.size ? 'slide' : this.down.size === 2 ? 'two' : 'turn'; if (this.how === 'two') this.two = this.pinch();
    }
    pinch() { const [a, b] = [...this.down.values()]; return { x: (a[0] + b[0]) / 2, y: (a[1] + b[1]) / 2, d: Math.hypot(a[0] - b[0], a[1] - b[1]) }; }
    move(e) {
      const w = this.w, was = this.down.get(e.pointerId); if (!w.on || !was) return; const locked = document.pointerLockElement === this.el, dx = locked ? e.movementX : e.clientX - was[0], dy = locked ? e.movementY : e.clientY - was[1], k = w.cam.fov / this.el.clientHeight; this.down.set(e.pointerId, [e.clientX, e.clientY]); this.far += Math.abs(dx) + Math.abs(dy);
      if (this.how === 'two') { if (this.down.size < 2) return; const p = this.pinch(), q = this.two; this.two = p; w.slide(p.x - q.x, p.y - q.y); w.push = (w.push || 0) + (p.d - q.d) * 0.012; w.changed(); }
      else if (this.how === 'slide') w.slide(dx, dy); else if (this.how === 'look') w.turn(-dx * k * 1.25, -dy * k * 1.25); else { w.turn(dx * k, dy * k); }
    }
    stop(e) {
      if (!this.down.delete(e.pointerId) || !this.w.on) return; if (document.pointerLockElement === this.el) document.exitPointerLock();
      if (e.type === 'pointerup' && this.far < 4 && this.how === 'turn') this.tap(e); if (this.down.size === 1) this.how = 'turn'; else this.how = null;
    }
    // Two clicks: over there, stopping short of it.
    go(e) {
      const w = this.w, d = w.ray(...this.at(e)), hit = w.piece(d), s = hit ? hit.s : w.land(d); clearTimeout(this.taps); this.ui.closePop(); if (!isFinite(s)) return; const c = w.cam, p = V.add(c.at, V.mul(d, s)), yaw = Math.atan2(d[0], d[2]);
      if (w.walk) { const n = Math.max(0, s - (hit ? 2.5 : 0)), x = c.at[0] + d[0] * n, z = c.at[2] + d[2] * n; w.fly({ at: [x, w.floor(x, z) + 1.7, z], yaw }, null, Math.min(4, 0.7 + n / 26)); return; }
      const back = Math.max(4, hit ? hit.p.size * 1.7 : s * 0.3), n = Math.max(0, s - back), at = V.add(c.at, V.mul(d, n)); at[1] = Math.max(at[1], w.floor(at[0], at[2]) + 1.4); const q = V.sub(p, at); w.fly({ at, yaw: Math.atan2(q[0], q[2]), pitch: Math.max(-1.2, Math.min(0.4, Math.atan2(q[1], Math.hypot(q[0], q[2])))) });
    }
    // One click on a piece says what it is.
    tap(e) { clearTimeout(this.taps); const x = e.clientX, y = e.clientY; this.taps = setTimeout(() => { const w = this.w; if (!w.on) return; const hit = w.piece(w.ray(...this.at({ clientX: x, clientY: y }))); if (hit) this.ui.pieceCard(hit, x, y); }, 230); }
  }

  // ---- what is added to the page
  const build = P.buildList; P.buildList = function () {
    build.call(this); const a = this.app; this.elSecs.insertBefore(h('button', { type: 'button', class: 'sec', tip: 'World: all of it in one place', 'data-sec': 'world', html: svg('s_world', 18) + '<span>World</span>', onclick: () => this.pickSection('world') }), this.elSecs.querySelector('[data-sec=materials]')); this.secsRow();
    this.elShots = h('div', { class: 'cards views' }); this.wName = h('h1', {}, 'World'); this.wCount = h('span', { class: 'count' }); this.wAbout = h('p', { class: 'about' }); this.wFacts = h('div', { class: 'wfacts' });
    this.elWorld = h('div', { class: 'shelf worldshelf' }, h('header', {}, this.wName, this.wCount, h('span', { class: 'grow' }), button('w_views', 'All views, large [G]', () => this.gallery())), this.wAbout, this.elShots, this.wFacts); this.elList.append(this.elWorld);
    // Above: what one looks at, and how much of it has arrived.
    this.wWho = h('div', { class: 'who' }, h('b', {}), h('small', {})); this.wShare = h('i', { class: 'share' }); this.elWTitle = h('div', { class: 'pill title wtitle', role: 'status' }, this.wWho, this.wShare);
    this.elWTop = h('div', { class: 'pill top wtop' }, button('w_views', 'All views, large [G]', () => this.gallery()), button('camera', 'Save this picture [I]', () => this.worldPicture()), h('i', { class: 'sep' }), button('eyeoff', 'Hide the controls [U]', () => this.hide(true)), button('full', 'Whole screen [F11]', () => this.fullScreen()), button('keys', 'Keys and mouse [?]', (e) => this.worldHelp(e.currentTarget)));
    // Below: how one moves, the hour, the weather.
    this.bFly = button('w_fly', 'Fly [F]', () => a.world.setWalk(false)); this.bWalk = button('w_walk', 'Walk [F]', () => a.world.setWalk(true)); this.bHours = HOURS.map(([t, n, i]) => button(i, n, () => this.toHour(t)));
    this.wClock = h('output', {}, '10:00'); const s = (this.wSlide = h('input', { type: 'range', min: 0, max: 24, step: 0.05, value: 10, 'aria-label': 'Time of day' })), W = () => a.world;
    s.addEventListener('input', () => { const w = W(); w.sliding = true; w.setTime(Math.min(23.99, +s.value)); clearTimeout(this.slid); this.slid = setTimeout(() => { w.sliding = false; w.changed(); }, 700); }); s.addEventListener('change', () => { clearTimeout(this.slid); W().sliding = false; W().changed(); });
    this.bRain = button('w_rain', 'Rain [R]', () => W().setRain(!W().rain)); this.bLife = button('pause', '', () => this.life(!W().alive));
    this.elWBar = h('div', { class: 'bar wbar' }, h('div', { class: 'pill' }, this.bFly, this.bWalk), h('div', { class: 'pill' }, this.bHours, h('i', { class: 'sep' }), h('label', { class: 'hour', tip: 'Time of day [T]' }, s, this.wClock)), h('div', { class: 'pill' }, this.bRain, this.bLife));
    this.elWWait = h('div', { class: 'wait wwait' }); this.root.insertBefore(this.elWWait, this.elTip); this.root.insertBefore(this.elWTitle, this.elTip); this.root.insertBefore(this.elWTop, this.elTip); this.root.insertBefore(this.elWBar, this.elTip);
  };
  P.life = function (on) { const w = this.app.world; w.alive = on; this.worldSync(); w.changed(); };
  P.toHour = function (t) { const w = this.app.world, from = w.time, d = (((t - from + 12) % 24) + 24) % 24 - 12; if (Math.abs(d) < 0.02) return; cancelAnimationFrame(this.hourly); const t0 = performance.now(), long = Math.min(1500, 500 + Math.abs(d) * 130), go = () => { const k = Math.min(1, (performance.now() - t0) / long), e = k * k * (3 - 2 * k); w.sliding = k < 1; w.setTime(from + d * e); if (k < 1 && w.on) this.hourly = requestAnimationFrame(go); }; go(); };

  // ---- opening and closing
  P.openWorld = async function (q = {}) {
    const a = this.app, first = !a.world; if (first) {
      const w = (a.world = new BV.World(a)); this.grip = new Grip(this, w);
      w.listen('state', () => { this.worldSync(); if (this.linked) this.address(); }); w.listen('time', () => this.worldSync()); w.listen('load', () => this.worldLoad()); w.listen('fps', () => this.worldFacts()); w.listen('rest', () => { this.worldFacts(); this.keepView(); }); w.listen('sleep', () => this.worldSync()); w.listen('error', (t) => this.worldFault(t));
      document.addEventListener('visibilitychange', () => { if (!document.hidden && w.on) w.changed(); });
    }
    const w = a.world; cancelAnimationFrame(a.raf); a.raf = 0; a.live.clear(); this.closePop(); if (this.elModal) this.elModal.close(); this.sec = 'world'; for (const b of this.elSecs.children) press(b, b.dataset.sec === 'world'); document.body.classList.add('world'); this.elWWait.className = 'wait wwait on'; this.elWWait.innerHTML = '<i class="spin"></i><b>Opening the world</b>'; this.layout();
    try { await w.open(); } catch (e) { this.worldFault(e.message); return; } if (!w.on) return; this.elWWait.className = 'wait wwait'; this.worldFill();
    const n = q.view, v = n === undefined || n === null ? null : w.views.find((x, i) => String(i + 1) === n || slug(x.n) === n || x.n === n); if (v) w.to(v, true); this.worldSync(); this.worldLoad(); if (!this.toldMove) { this.toldMove = true; this.toast('info', 'Drag to look round, W A S D to move, two clicks to go there.'); }
  };
  P.closeWorld = function () { const a = this.app; if (!a.world || !a.world.on) { document.body.classList.remove('world'); return; } cancelAnimationFrame(this.hourly); a.world.sliding = false; a.world.close(); document.body.classList.remove('world'); this.sec = ''; this.closePop(); a.resize(true); this.layout(true); a.redraw(); };
  const pick = P.pickSection; P.pickSection = function (sec) { if (sec === 'world') { if (this.sec === 'world') return; this.leave(); this.openWorld().then(() => this.address()); return; } if (this.sec === 'world') this.closeWorld(); pick.call(this, sec); };
  const from = P.fromAddress; P.fromAddress = async function (get, first) {
    if (get('sec') !== 'world') { if (this.sec === 'world') this.closeWorld(); return from.call(this, get, first); }
    if (this.sec === 'world') { const w = this.app.world, v = w.views && w.views.find((x) => slug(x.n) === get('view')); if (v) w.to(v); return; } this.linked = false; if (!first) this.leave(); await this.openWorld({ view: get('view') }); this.linked = true; this.address();
  };
  const address = P.address; P.address = function () {
    if (this.sec !== 'world') return address.call(this); if (!this.linked) return; const w = this.app.world, v = w && w.views && w.view !== null && w.view !== undefined ? w.views[w.view] : null, t = '#sec=world' + (v ? '&view=' + slug(v.n) : ''); if (t !== location.hash) { this.wrote = t; const to = location.href.split('#')[0] + t; try { history.replaceState(history.state, '', to); } catch (e) { location.replace(to); } }
  };
  const layout = P.layout; P.layout = function (first) { if (this.sec !== 'world') return layout.call(this, first); const open = this.panelOpen, wide = this.elBar; this.panelOpen = false; this.elBar = this.elWBar; layout.call(this, first); this.panelOpen = open; this.elBar = wide; };
  const titles = P.titles; P.titles = function (...x) { if (this.sec !== 'world') titles.apply(this, x); };
  const step = P.step; P.step = function (by) { if (this.sec !== 'world') return step.call(this, by); const w = this.app.world, n = w.views.length; if (n) w.to(w.views[((w.view ?? (by > 0 ? -1 : 0)) + by + n) % n]); };

  // ---- the shelf
  P.worldFill = function () {
    const w = this.app.world, D = w.data; this.wName.textContent = w.name; this.wCount.textContent = `${w.views.length} views`; this.wAbout.textContent = D.about || ''; this.wAbout.hidden = !D.about; this.shotsOf = this.shotsOf || new Map();
    this.elShots.replaceChildren(...w.views.map((v, i) => h('button', { type: 'button', class: 'item view', 'data-view': i, onclick: () => { w.to(v); if (this.small) { this.listOpen = false; this.layout(); } } }, this.viewThumb(v), h('span', { class: 'words' }, h('b', {}, v.n), h('small', {}, v.time === undefined ? '' : clock(v.time) + (v.rain ? ', rain' : ''))), i < 9 ? h('kbd', {}, String(i + 1)) : null))); this.worldFacts();
  };
  // A picture made beforehand (worldshots.py), else the one seen last from there.
  P.viewThumb = function (v) { const im = h('img', { alt: '', loading: 'lazy' }), t = h('span', { class: 'thumb', html: svg('s_world', 26) }); t.append(im); const own = this.shotsOf.get(v.n); im.onload = () => t.classList.add('has'); im.onerror = () => { im.removeAttribute('src'); t.dataset.none = '1'; }; im.src = own || `data/world/${slug(v.n)}.jpg`; return t; };
  P.keepView = function () {
    const w = this.app.world, v = w.view === null || w.view === undefined ? null : w.views[w.view], b = v && this.elShots.children[w.view], t = b && b.querySelector('.thumb'); if (!t || t.classList.contains('has') || Math.abs(w.time - (v.time ?? w.time)) > 0.1) return; const c = document.createElement('canvas'), s = this.app.canvas, k = Math.max(960 / s.width, 540 / s.height); c.width = 960; c.height = 540; w.again(); c.getContext('2d').drawImage(s, (960 - s.width * k) / 2, (540 - s.height * k) / 2, s.width * k, s.height * k); const u = c.toDataURL('image/jpeg', 0.86); this.shotsOf.set(v.n, u); t.querySelector('img').src = u;
  };
  P.worldFacts = function () {
    const w = this.app.world; if (!w || !w.data || this.sec !== 'world') return; const [W, D] = w.size, km = (x) => (x >= 1000 ? (x / 1000).toFixed(x % 1000 ? 1 : 0) + ' km' : Math.round(x) + ' m'), kv = (k, v) => h('div', { class: 'kv' }, h('span', {}, k), h('b', {}, v));
    this.wFacts.replaceChildren(kv('Size', `${km(W)} × ${km(D)}`), kv('Pieces', `${num(w.count)} of ${w.pieces.size} kinds`), kv('In view', `${num(w.shown || 0)} pieces`), kv('Triangles', num(w.tris || 0)), kv('Pictures a second', w.lively && w.fps ? String(Math.round(w.fps)) : 'at rest'));
  };
  P.worldLoad = function () {
    const w = this.app.world; if (!w || !w.ready) return; const all = w.todo, on = w.done < all; this.wShare.classList.toggle('on', on); this.wShare.style.setProperty('--at', (100 * w.done) / Math.max(1, all) + '%'); this.worldSync(); if (!on && w.missing.length && !this.toldMissing) { this.toldMissing = true; this.toast('warn', `${w.missing.length} kinds of pieces are not here yet.`); }
  };
  P.worldFault = function (text) { const e = this.elWWait; e.className = 'wait wwait on bad'; e.innerHTML = svg('warn', 22) + '<b>The world could not be opened</b><small></small>'; e.querySelector('small').textContent = text; };
  P.worldSync = function () {
    const w = this.app.world; if (!w || this.sec !== 'world') return; const v = w.view === null || w.view === undefined ? null : (w.views || [])[w.view], load = w.ready && w.done < w.todo; [...this.elShots.children].forEach((b, i) => b.classList.toggle('on', i === w.view)); const walk = w.goal && w.going !== undefined ? w.going : w.walk;
    this.wWho.firstChild.textContent = v ? v.n : w.ready ? w.name : 'World'; this.wWho.lastChild.textContent = load ? `${w.done} of ${w.todo} kinds of pieces are here` : w.sleeping ? 'Asleep, move the mouse to go on' : `${clock(w.time)}, ${partOf(w.time)}${w.rain ? ', rain' : ''}`;
    press(this.bFly, !walk); press(this.bWalk, !!walk); press(this.bRain, w.rain); this.bLife.innerHTML = svg(w.alive ? 'pause' : 'play'); say(this.bLife, w.alive ? 'Hold everything still [P]' : 'Let everything move [P]'); press(this.bLife, !w.alive); HOURS.forEach(([t], i) => press(this.bHours[i], Math.abs(w.time - t) < 0.06)); this.wClock.textContent = clock(w.time); if (document.activeElement !== this.wSlide || !w.sliding) this.wSlide.value = w.time; this.wSlide.style.setProperty('--at', (w.time / 24) * 100 + '%');
  };
  // What lies under a click, and the way to its own page.
  P.pieceCard = function (hit, x, y) {
    const e = hit.p.entry, d = hit.p, S = d.hi.map((v, i) => v - d.lo[i]), m = (v) => (v < 10 ? v.toFixed(1) : Math.round(v)) + ' m', at = h('i', { class: 'spot' }); at.style.left = x + 'px'; at.style.top = y + 'px'; this.root.append(at);
    const p = this.pop(at, h('div', { class: 'what_' }, h('div', { class: 'who' }, h('b', {}, e.name), h('small', {}, e.kind || BV.catName(e))), h('div', { class: 'kv' }, h('span', {}, 'Length, width, height'), h('b', {}, [S[2], S[0], S[1]].map(m).join(' × '))), h('div', { class: 'kv' }, h('span', {}, 'How many in this world'), h('b', {}, num(d.insts.length))), !this.app.entry(e.id) ? null : button('aim', 'Look at this one alone', () => { this.closePop(); this.pickSection(BV.sectionOf(e)); this.open(e.id); }, { label: 'Look at it alone', class: 'words main' })), 'piece'); at.remove(); if (!p) this.popFor = null;
  };
  P.worldPicture = function () { const w = this.app.world; w.again(); const u = this.app.canvas.toDataURL('image/png'), l = h('a', { href: u, download: `${slug(w.name)}-${slug(w.view === null || w.view === undefined ? clock(w.time) : w.views[w.view].n)}.png` }); document.body.append(l); l.click(); l.remove(); this.toast('camera', 'The picture is in your downloads.'); };
  // Every view as a large picture.
  P.gallery = function () {
    const w = this.app.world; if (this.elModal) { this.elModal.close(); return; } if (!w.ready) return; this.closePop(); const close = () => { this.elModal.remove(); this.elModal = null; };
    this.elModal = h('div', { class: 'modal', onpointerdown: (e) => { if (e.target === this.elModal) close(); } }, h('div', { class: 'card sheet wide_', role: 'dialog', 'aria-label': 'All views' }, h('header', {}, h('h2', {}, w.name), h('span', { class: 'count' }, `${w.views.length} views`), h('span', { class: 'grow' }), button('close', 'Close [Esc]', close)), h('div', { class: 'body' }, w.data.about ? h('p', { class: 'about' }, w.data.about) : null, h('div', { class: 'wall' }, w.views.map((v) => h('button', { type: 'button', class: 'item view', onclick: () => { close(); w.to(v); } }, this.viewThumb(v), h('span', { class: 'words' }, h('b', {}, v.n), h('small', {}, v.time === undefined ? '' : clock(v.time) + (v.rain ? ', rain' : ''))))))))); this.elModal.close = close; this.root.append(this.elModal);
  };
  P.worldHelp = function (b) { const K = [['Look round', 'drag'], ['Look, without end', 'right-drag'], ['Move', 'W A S D'], ['Up, down', 'E  Q'], ['Faster', 'Shift'], ['Ahead, back', 'wheel'], ['Go there', 'double click'], ['What is this?', 'click'], ['Fly or walk', 'F'], ['Next hour', 'T'], ['Rain', 'R'], ['Hold still', 'P'], ['Views', '1 – 9'], ['View before, next', ', .'], ['All views, large', 'G'], ['Save the picture', 'I'], ['Hide the controls', 'U'], ['Whole screen', 'F11']]; this.pop(b, h('div', { class: 'help' }, h('h3', {}, 'Keys and mouse'), K.map(([k, v]) => h('div', { class: 'kv' }, h('span', {}, k), h('kbd', {}, v)))), 'keys'); };

  // ---- keys
  const key = P.key; P.key = function (e) {
    if (this.sec !== 'world') return key.call(this, e); const w = this.app.world, t = e.target, range = t.matches && t.matches('input[type=range]'); if (e.key === 'Escape') { if (this.elModal) this.elModal.close(); else if (this.popEl) this.closePop(); else if (this.hidden) this.hide(false); return; }
    if (e.ctrlKey || e.metaKey || e.altKey || !w.ready || this.elModal && e.key.toLowerCase() !== 'g') return; const c = CODES[e.code]; if (range && /^Arrow/.test(e.key)) return; if (c && !(c === ' ' && t.matches && t.matches('button'))) { if (range) t.blur(); this.closePop(); w.keys.add(c); w.wake(); e.preventDefault(); return; }
    if (e.repeat) return; const k = e.key.toLowerCase(), go = { f: () => w.setWalk(!(w.goal && w.going !== undefined ? w.going : w.walk)), t: () => { const i = HOURS.findIndex(([x]) => x > w.time + 0.1); this.toHour(HOURS[i < 0 ? 0 : i][0]); }, r: () => w.setRain(!w.rain), p: () => this.life(!w.alive), g: () => this.gallery(), i: () => this.worldPicture(), u: () => this.hide(!this.hidden), ',': () => this.step(-1), '.': () => this.step(1), '?': () => this.worldHelp(this.elWTop.lastChild), '/': () => this.worldHelp(this.elWTop.lastChild) }[k], i = '123456789'.indexOf(k); if (i >= 0 && w.views[i]) w.to(w.views[i]); else if (go) go(); else return; e.preventDefault();
  };
  window.addEventListener('keyup', (e) => { const w = BV.app && BV.app.world, c = CODES[e.code]; if (w && c) w.keys.delete(c); }); window.addEventListener('blur', () => { const w = BV.app && BV.app.world; if (w) w.keys.clear(); });
})();
