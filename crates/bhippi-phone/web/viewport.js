// ------------------------------------------------------------ 3D viewport

/// The Game pane, live. Pictures come as JPEGs, each is answered when it is
/// drawn, so the PC never sends more than this phone keeps up with.
const viewport = {
  state: null,
  page: null,
  canvas: null,
  next: null,
  busy: false,
  has: false,
  full: false,
  turned: false,
  fingers: new Map(),
  moved: 0,
  most: 0,
  downAt: 0,
  pend: null,

  render(v) {
    this.has = false;
    this.waitedFrom = 0;
    this.full = this.turned = false;
    v.innerHTML = `<div class="vp">
      <div class="stage"><canvas aria-label="The game's picture"></canvas><div class="vp-note"></div></div>
      <div class="vp-bar">
        <div class="group"><button data-a="play" aria-label="Play">${ICON.play}</button><button data-a="pause" aria-label="Pause">${ICON.pause}</button><button data-a="stop" aria-label="Stop">${ICON.halt}</button></div>
        <div class="picked"><span class="ell"></span></div>
        <div class="group"><button data-a="focus" aria-label="Show the selection">${ICON.focus}</button><button data-full aria-label="Full screen">${ICON.full}</button></div>
      </div>
      <div class="vp-hint"></div></div>`;
    this.page = v.firstElementChild;
    this.canvas = this.page.querySelector("canvas");
    const stage = this.page.querySelector(".stage");
    stage.addEventListener("pointerdown", (e) => this.down(e));
    stage.addEventListener("pointermove", (e) => this.move(e));
    stage.addEventListener("pointerup", (e) => this.up(e));
    stage.addEventListener("pointercancel", (e) => this.up(e, true));
    this.page.addEventListener("click", (e) => {
      const b = e.target.closest("button");
      if (!b) return;
      buzz();
      if (b.dataset.full !== undefined) return this.fill(!this.full);
      net.send({ t: "view", a: b.dataset.a });
    });
    this.sizes = new ResizeObserver(() => {
      const ask = this.ask();
      if (ask.w !== this.w || ask.h !== this.h) net.send({ ...ask, t: "view_size" });
      [this.w, this.h] = [ask.w, ask.h];
    });
    const { w, h } = this.ask();
    [this.w, this.h] = [w, h];
    this.sizes.observe(stage);
    this.draw();
  },

  /// The room there is, in this phone's pixels.
  ask() {
    const stage = this.page && this.page.querySelector(".stage");
    const dots = Math.min(2.5, window.devicePixelRatio || 1);
    const side = (n) => Math.max(64, Math.round(n * dots));
    return { t: "view_watch", w: side(stage ? stage.clientWidth : 390), h: side(stage ? stage.clientHeight : 300) };
  },

  leave() {
    clearTimeout(this.reask);
    this.reask = null;
    this.waitedFrom = 0;
    this.fill(false);
    this.sizes.disconnect();
    this.page = this.canvas = this.next = null;
    net.send({ t: "view_stop" });
  },

  still() {
    this.fingers.clear();
    this.next = null;
  },

  onState(state) {
    const was = this.state;
    this.state = state;
    if (!was || was.name !== state.name) renderHeader();
    if (state.run === "none" || state.run === "failed") this.has = false;
    this.draw();
  },

  draw() {
    if (!this.page) return;
    const s = this.state;
    const run = s ? s.run : "starting";
    this.page.dataset.run = run;
    const on = (a, yes, pressed) => {
      const b = this.page.querySelector(`[data-a=${a}]`);
      b.disabled = !yes;
      b.classList.toggle("on", !!pressed);
    };
    const there = ["stopped", "playing", "paused"].includes(run);
    on("play", there && run !== "playing" || run === "failed", run === "playing");
    on("pause", run === "playing", run === "paused");
    on("stop", run === "playing" || run === "paused");
    on("focus", there && s.selected && run !== "playing");
    const picked = this.page.querySelector(".picked span");
    const word = { playing: "Playing", paused: "Paused", stopped: "Stopped", starting: "Starting…", failed: "Failed", none: "No game" }[run];
    picked.innerHTML = there && s.selected && run !== "playing" ? `<small>Selected</small>${esc(s.selected)}` : `<small>Game</small>${word}`;
    this.canvas.hidden = !this.has;
    const note = this.page.querySelector(".vp-note");
    let html = "";
    if (run === "none") html = `${ICON.cube}<div class="title">No game is open</div><div>${esc((s && s.message) || "Open a game project in Bhippi's Game pane to watch it here.")}</div><button class="btn primary" data-a="open">Open on the PC</button>`;
    else if (run === "failed") html = `${ICON.warn}<div class="title">The game stopped working</div><div>${esc(s.message || "")}</div>`;
    else if (!this.has) {
      // No picture yet: asked for again now and then, and after a while the
      // note says what may be wrong instead of only spinning.
      this.waitedFrom = this.waitedFrom || performance.now();
      const long = performance.now() - this.waitedFrom > GIVE_UP_MS;
      html = `<div class="spinner"></div><div>${run === "starting" ? "Starting the viewport…" : long ? "Still no picture. Is the Game pane open on the PC?" : "Waiting for the picture…"}</div>`;
      if (!this.reask) this.reask = setTimeout(() => {
        this.reask = null;
        if (!this.page || this.has) return;
        if (S.connected && !document.hidden) net.send(this.ask());
        this.draw();
      }, ASK_AGAIN_MS);
    } else this.waitedFrom = 0;
    if (note.html !== html) note.innerHTML = note.html = html;
    note.hidden = !html;
    const blocked = !S.input.allowed ? S.input.reason || "Control is off" : "";
    this.page.querySelector(".vp-hint").textContent =
      run === "playing" ? blocked || "Touch plays the game" : there ? run === "paused" ? "Paused · play goes on, stop goes back to the editor" : "Drag to look around · two fingers to move and zoom · tap to select" : "";
  },

  // --- pictures

  /// The newest one wins; the one being unpacked is finished first.
  picture(data) {
    if (!this.page || document.hidden) return;
    const n = new DataView(data).getUint32(1, true);
    this.next = { n, jpeg: new Blob([new Uint8Array(data, 5)], { type: "image/jpeg" }) };
    this.decode();
  },

  async decode() {
    if (this.busy) return;
    this.busy = true;
    while (this.next) {
      const { n, jpeg } = this.next;
      this.next = null;
      try {
        const bitmap = await createImageBitmap(jpeg);
        await new Promise((r) => requestAnimationFrame(r));
        if (this.canvas) {
          const c = this.canvas;
          if (c.width !== bitmap.width || c.height !== bitmap.height) {
            [c.width, c.height] = [bitmap.width, bitmap.height];
            c.style.setProperty("--shape", bitmap.width / bitmap.height);
          }
          c.getContext("2d", { alpha: false }).drawImage(bitmap, 0, 0);
          if (!this.has) {
            this.has = true;
            this.draw();
          }
        }
        bitmap.close();
      } catch (err) {
        console.error(err);
      }
      net.send({ t: "view_ack", n });
    }
    this.busy = false;
  },

  // --- fingers

  /// Where a finger is on the picture, 0 to 1, and in points of the stage.
  at(e) {
    const r = this.canvas.parentElement.getBoundingClientRect();
    let [x, y, w, h] = [e.clientX - r.left, e.clientY - r.top, r.width, r.height];
    // Turned a quarter: the picture's right is the screen's bottom.
    if (this.turned) [x, y, w, h] = [y, w - x, h, w];
    const c = this.canvas;
    const fit = Math.min(w / c.width, h / c.height);
    const [pw, ph] = [c.width * fit, c.height * fit];
    return { x, y, px: (x - (w - pw) / 2) / pw, py: (y - (h - ph) / 2) / ph };
  },

  playing() {
    return this.state && this.state.run === "playing";
  },

  down(e) {
    if (!this.has || e.target.closest("button")) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const at = this.at(e);
    if (!this.fingers.size) {
      this.moved = this.most = 0;
      this.downAt = performance.now();
      this.game = this.playing();
      this.slot = 0;
    }
    at.slot = this.slot++;
    this.fingers.set(e.pointerId, at);
    this.most = Math.max(this.most, this.fingers.size);
    if (this.game) this.touch(at, "down");
  },

  move(e) {
    const was = this.fingers.get(e.pointerId);
    if (!was) return;
    const at = { ...this.at(e), slot: was.slot };
    const before = [...this.fingers.values()];
    this.fingers.set(e.pointerId, at);
    const [dx, dy] = [at.x - was.x, at.y - was.y];
    this.moved += Math.hypot(dx, dy);
    if (this.game) {
      this.queue().touches.set(at.slot, at);
      return;
    }
    // A finger that rests is never quite still.
    if (this.moved < 6) return;
    const q = this.queue();
    if (this.fingers.size === 1 && this.most === 1) {
      q.ox += dx;
      q.oy += dy;
    } else if (this.fingers.size === 2) {
      const gap = ([a, b]) => Math.hypot(a.x - b.x, a.y - b.y);
      q.px += dx / 2;
      q.py += dy / 2;
      const [g0, g1] = [gap(before), gap([...this.fingers.values()])];
      if (g0 > 20 && g1 > 20) q.by *= g1 / g0;
    }
  },

  up(e, lost) {
    const at = this.fingers.get(e.pointerId);
    if (!at) return;
    this.fingers.delete(e.pointerId);
    if (this.game) {
      this.flush();
      return this.touch(at, "up");
    }
    const quick = performance.now() - this.downAt < 300 && this.moved < 10;
    if (!lost && quick && this.most === 1 && at.px >= 0 && at.px <= 1 && at.py >= 0 && at.py <= 1) {
      buzz(6);
      net.send({ t: "view", a: "tap", x: at.px, y: at.py });
    }
  },

  touch(at, p) {
    net.send({ t: "view", a: "touch", id: at.slot, p, x: at.px, y: at.py });
  },

  /// Moves are joined and sent once a frame.
  queue() {
    if (!this.pend) {
      this.pend = { ox: 0, oy: 0, px: 0, py: 0, by: 1, touches: new Map() };
      requestAnimationFrame(() => this.flush());
    }
    return this.pend;
  },

  flush() {
    const q = this.pend;
    if (!q) return;
    this.pend = null;
    for (const at of q.touches.values()) this.touch(at, "move");
    if (q.ox || q.oy) net.send({ t: "view", a: "orbit", dx: q.ox, dy: q.oy });
    if (q.px || q.py) net.send({ t: "view", a: "pan", dx: q.px, dy: q.py });
    if (Math.abs(q.by - 1) > 0.001) net.send({ t: "view", a: "zoom", by: q.by });
  },

  // --- full screen

  /// Over everything, lying down. Where the browser cannot turn the screen
  /// (iPhone) the page turns instead.
  async fill(on) {
    if (this.full === on || !this.page) return;
    this.full = on;
    const page = this.page;
    page.classList.toggle("full", on);
    document.body.classList.toggle("covered", on);
    const b = page.querySelector("[data-full]");
    b.innerHTML = on ? ICON.small : ICON.full;
    b.setAttribute("aria-label", on ? "Leave full screen" : "Full screen");
    if (on) {
      try {
        await document.documentElement.requestFullscreen({ navigationUI: "hide" });
        await screen.orientation.lock("landscape");
      } catch {}
    } else {
      try {
        if (document.fullscreenElement) await document.exitFullscreen();
      } catch {}
    }
    this.turn();
  },

  turn() {
    this.turned = this.full && window.innerHeight > window.innerWidth;
    if (this.page) this.page.classList.toggle("turned", this.turned);
  },
};

window.addEventListener("resize", () => viewport.turn());
document.addEventListener("fullscreenchange", () => {
  // Left with the phone's own gesture.
  if (!document.fullscreenElement && viewport.full && viewport.page) viewport.fill(false);
});

