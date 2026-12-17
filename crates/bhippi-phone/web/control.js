// ------------------------------------------------------------ trackpad

function inputStateHtml() {
  return S.input.allowed
    ? `<span class="dot live"></span><span>Controlling ${esc(S.pc || "the PC")}</span>`
    : `<span class="dot waiting"></span><span>${esc(S.input.reason || "Control is off")}</span>`;
}

function renderInputState() {
  document.querySelectorAll(".stop-bar .state").forEach((el) => (el.innerHTML = inputStateHtml()));
  viewport.draw();
}

function stopBar() {
  return `<div class="stop-bar"><div class="state">${inputStateHtml()}</div><button class="btn danger" data-stop>Stop</button></div>`;
}

function wireStop(root) {
  root.querySelector("[data-stop]").addEventListener("click", () => {
    buzz(15);
    pad.release();
    net.send({ t: "input_stop" });
  });
}

const pad = {
  touches: new Map(),
  acc: { dx: 0, dy: 0, sx: 0, sy: 0 },
  raf: 0,
  drag: false,
  lock: false,
  tapStart: 0,
  moved: 0,
  maxTouches: 0,
  lastTap: 0,
  holdDrag: false,

  queue(dx, dy) {
    this.acc.dx += dx;
    this.acc.dy += dy;
    this.tick();
  },
  queueScroll(dx, dy) {
    this.acc.sx += dx;
    this.acc.sy += dy;
    this.tick();
  },
  tick() {
    if (this.raf) return;
    this.raf = requestAnimationFrame(() => {
      this.raf = 0;
      const { dx, dy, sx, sy } = this.acc;
      if (Math.abs(dx) >= 0.5 || Math.abs(dy) >= 0.5) {
        const rx = Math.round(dx);
        const ry = Math.round(dy);
        net.send({ t: "move", dx: rx, dy: ry });
        this.acc.dx -= rx;
        this.acc.dy -= ry;
      }
      if (sx || sy) {
        const k = prefs.natural ? -1 : 1;
        net.send({ t: "scroll", dx: sx * k, dy: sy * k });
        this.acc.sx = 0;
        this.acc.sy = 0;
      }
    });
  },
  down(button = "left") {
    if (this.drag) return;
    this.drag = true;
    net.send({ t: "down", b: button });
    $(".pad") && $(".pad").classList.add("dragging");
  },
  up(button = "left") {
    if (!this.drag) return;
    this.drag = false;
    net.send({ t: "up", b: button });
    $(".pad") && $(".pad").classList.remove("dragging");
  },
  release() {
    this.up();
    this.lock = false;
    const l = $(".lock");
    if (l) l.classList.remove("on");
  },
};

function renderPad() {
  const v = $("#view");
  v.innerHTML = `<div class="pad-page">
    ${stopBar()}
    <div class="pad"><div class="hint">Move with one finger · tap to click · two fingers to scroll · two-finger tap to right-click · double-tap and hold to drag</div></div>
    <div class="pad-buttons">
      <button class="btn" data-click="left">Left</button>
      <button class="btn lock" data-lock>Drag lock</button>
      <button class="btn" data-click="right">Right</button>
    </div></div>`;
  wireStop(v);
  const el = v.querySelector(".pad");
  v.querySelectorAll("[data-click]").forEach((b) =>
    b.addEventListener("click", () => {
      buzz();
      net.send({ t: "click", b: b.dataset.click });
    }),
  );
  v.querySelector("[data-lock]").addEventListener("click", (e) => {
    buzz();
    pad.lock = !pad.lock;
    e.currentTarget.classList.toggle("on", pad.lock);
    pad.lock ? pad.down() : pad.up();
  });

  const point = (t) => ({ x: t.clientX, y: t.clientY, t: performance.now() });
  el.addEventListener("pointerdown", (e) => {
    el.setPointerCapture(e.pointerId);
    pad.touches.set(e.pointerId, point(e));
    if (pad.touches.size === 1) {
      pad.tapStart = performance.now();
      pad.moved = 0;
      pad.maxTouches = 1;
      // A second tap right after the first, held: drag.
      if (pad.tapStart - pad.lastTap < 280 && !pad.lock) {
        pad.holdDrag = true;
        pad.down();
      }
    }
    pad.maxTouches = Math.max(pad.maxTouches, pad.touches.size);
    const dot = document.createElement("div");
    dot.className = "touch";
    dot.dataset.id = e.pointerId;
    const r = el.getBoundingClientRect();
    dot.style.left = e.clientX - r.left + "px";
    dot.style.top = e.clientY - r.top + "px";
    el.appendChild(dot);
  });
  el.addEventListener("pointermove", (e) => {
    const prev = pad.touches.get(e.pointerId);
    if (!prev) return;
    const now = point(e);
    const dx = now.x - prev.x;
    const dy = now.y - prev.y;
    pad.touches.set(e.pointerId, now);
    const r = el.getBoundingClientRect();
    const dot = el.querySelector(`.touch[data-id="${e.pointerId}"]`);
    if (dot) {
      dot.style.left = e.clientX - r.left + "px";
      dot.style.top = e.clientY - r.top + "px";
    }
    pad.moved += Math.hypot(dx, dy);
    if (pad.touches.size >= 2) {
      // Two fingers: each finger's move counts half.
      pad.queueScroll(dx / pad.touches.size, dy / pad.touches.size);
      return;
    }
    const dt = Math.max(1, now.t - prev.t);
    const speed = Math.hypot(dx, dy) / dt;
    const gain = prefs.speed * (1 + 1.4 * Math.min(2.5, Math.max(0, speed - 0.25)));
    pad.queue(dx * gain, dy * gain);
  });
  const end = (e) => {
    if (!pad.touches.has(e.pointerId)) return;
    pad.touches.delete(e.pointerId);
    const dot = el.querySelector(`.touch[data-id="${e.pointerId}"]`);
    if (dot) dot.remove();
    if (pad.touches.size) return;
    const quick = performance.now() - pad.tapStart < 240 && pad.moved < 10;
    if (pad.holdDrag) {
      pad.holdDrag = false;
      pad.up();
      if (quick) net.send({ t: "click", b: "left", n: 1 });
      pad.lastTap = 0;
      return;
    }
    if (quick && pad.maxTouches >= 2) {
      buzz();
      net.send({ t: "click", b: "right" });
    } else if (quick) {
      buzz(6);
      net.send({ t: "click", b: "left" });
      pad.lastTap = performance.now();
    }
  };
  el.addEventListener("pointerup", end);
  el.addEventListener("pointercancel", end);
}

// ------------------------------------------------------------ keyboard

const mods = new Set();

function keyCombo(key) {
  const order = ["ctrl", "alt", "shift", "win"].filter((m) => mods.has(m));
  const combo = [...order, key].join("+");
  if (mods.size) {
    mods.clear();
    document.querySelectorAll(".key.mod").forEach((k) => k.classList.remove("on"));
  }
  return combo;
}

function sendKey(key) {
  buzz(5);
  net.send({ t: "key", k: keyCombo(key) });
}

function renderKeys() {
  const v = $("#view");
  const k = (key, label = key, cls = "") => `<button class="key ${cls}" data-key="${key}">${label}</button>`;
  v.innerHTML = `<div class="keys-page">
    ${stopBar()}
    <div class="segment"><button data-mode="live" class="${prefs.live ? "on" : ""}">Type as I go</button><button data-mode="box" class="${prefs.live ? "" : "on"}">Write, then send</button></div>
    ${
      prefs.live
        ? `<input class="live-input" placeholder="Tap here and type: keys go to the PC" autocapitalize="off" autocomplete="off" autocorrect="off" spellcheck="false" enterkeyhint="enter">`
        : `<div class="type-box"><textarea placeholder="Text to type on the PC"></textarea><button class="btn primary" data-type>Type</button></div>`
    }
    <div class="key-grid">
      <button class="key mod" data-mod="ctrl">Ctrl</button><button class="key mod" data-mod="alt">Alt</button>
      <button class="key mod" data-mod="shift">Shift</button><button class="key mod" data-mod="win">Win</button>
      ${k("esc", "Esc")}${k("tab", "Tab")}${k("backspace", "⌫")}${k("enter", "Enter")}
      ${k("home", "Home")}${k("end", "End")}${k("pageup", "PgUp")}${k("pagedown", "PgDn")}
      ${k("delete", "Del")}${k("space", "Space")}${k("f5", "F5")}${k("menu", "Menu")}
    </div>
    <div class="arrows">${k("up", ICON.up)}${k("left", ICON.left)}${k("down", ICON.down)}${k("right", ICON.right)}</div>
    <div class="section-label">Shortcuts</div>
    <div class="key-grid">
      <button class="key" data-combo="ctrl+c">Copy</button><button class="key" data-combo="ctrl+v">Paste</button>
      <button class="key" data-combo="ctrl+x">Cut</button><button class="key" data-combo="ctrl+z">Undo</button>
      <button class="key" data-combo="ctrl+a">Select all</button><button class="key" data-combo="ctrl+s">Save</button>
      <button class="key" data-combo="alt+tab">Alt+Tab</button><button class="key" data-combo="win+d">Desktop</button>
    </div></div>`;
  wireStop(v);
  v.querySelectorAll("[data-mode]").forEach((b) =>
    b.addEventListener("click", () => {
      prefs.live = b.dataset.mode === "live";
      savePrefs();
      renderKeys();
    }),
  );
  v.querySelectorAll("[data-mod]").forEach((b) =>
    b.addEventListener("click", () => {
      buzz(5);
      const m = b.dataset.mod;
      mods.has(m) ? mods.delete(m) : mods.add(m);
      b.classList.toggle("on", mods.has(m));
    }),
  );
  v.querySelectorAll("[data-key]").forEach((b) => b.addEventListener("click", () => sendKey(b.dataset.key)));
  v.querySelectorAll("[data-combo]").forEach((b) =>
    b.addEventListener("click", () => {
      buzz(5);
      net.send({ t: "key", k: b.dataset.combo });
    }),
  );
  const live = v.querySelector(".live-input");
  if (live) {
    live.addEventListener("beforeinput", (e) => {
      if (e.inputType === "deleteContentBackward") {
        e.preventDefault();
        sendKey("backspace");
      } else if (e.inputType === "insertLineBreak" || e.inputType === "insertParagraph") {
        e.preventDefault();
        sendKey("enter");
      }
    });
    live.addEventListener("input", () => {
      const text = live.value;
      live.value = "";
      if (!text) return;
      if (mods.size && text.length === 1 && /[a-z0-9]/i.test(text)) return sendKey(text.toLowerCase());
      net.send({ t: "text", s: text });
    });
    live.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        sendKey("enter");
      }
    });
  }
  const typeBtn = v.querySelector("[data-type]");
  if (typeBtn)
    typeBtn.addEventListener("click", () => {
      const ta = v.querySelector(".type-box textarea");
      if (!ta.value) return;
      buzz();
      net.send({ t: "text", s: ta.value });
      ta.value = "";
    });
}

