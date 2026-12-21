// Bhippi OS on the phone. Plain JavaScript, no build step: the PC serves
// this file and its sisters (chat, picker, viewport, talk, control, start)
// joined as one. Talks to Bhippi over a WebSocket (or HTTPS long-polling
// when a WebSocket cannot open). Bhippi sends what the screen shows and
// after that only what changes on it.
"use strict";

// ------------------------------------------------------------ helpers

const $ = (sel, root = document) => root.querySelector(sel);
const esc = (s) =>
  String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const store = {
  get(k, d) {
    try {
      const v = localStorage.getItem("bhippi." + k);
      return v === null ? d : JSON.parse(v);
    } catch {
      return d;
    }
  },
  set(k, v) {
    try {
      localStorage.setItem("bhippi." + k, JSON.stringify(v));
    } catch {}
  },
  del(k) {
    try {
      localStorage.removeItem("bhippi." + k);
    } catch {}
  },
};
const prefs = Object.assign(
  { speed: 1.4, natural: true, pcVoice: false, handsFree: true, live: true },
  store.get("prefs", {}),
);
const savePrefs = () => store.set("prefs", prefs);
const buzz = (ms = 8) => navigator.vibrate && (!navigator.userActivation || navigator.userActivation.hasBeenActive) && navigator.vibrate(ms);

function toast(text, ms = 2600) {
  const el = $("#toast");
  el.textContent = text;
  el.hidden = false;
  clearTimeout(toast.t);
  toast.t = setTimeout(() => (el.hidden = true), ms);
}

const ICON = {
  chev: '<svg class="chev" viewBox="0 0 24 24"><path d="M9 5l7 7-7 7"/></svg>',
  chevS: '<svg class="chev-s" viewBox="0 0 24 24"><path d="M9 5l7 7-7 7"/></svg>',
  send: '<svg viewBox="0 0 24 24"><path d="M12 19V5M5 12l7-7 7 7"/></svg>',
  stop: '<svg viewBox="0 0 24 24"><rect x="7" y="7" width="10" height="10" rx="2" fill="currentColor" stroke="none"/></svg>',
  mic: '<svg viewBox="0 0 24 24"><rect x="9" y="3" width="6" height="12" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/></svg>',
  close: '<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18"/></svg>',
  loop: '<svg viewBox="0 0 24 24"><path d="M17 2l4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14M7 22l-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/></svg>',
  up: '<svg viewBox="0 0 24 24"><path d="M12 19V5M6 11l6-6 6 6"/></svg>',
  down: '<svg viewBox="0 0 24 24"><path d="M12 5v14M6 13l6 6 6-6"/></svg>',
  left: '<svg viewBox="0 0 24 24"><path d="M19 12H5M11 6l-6 6 6 6"/></svg>',
  star: '<svg class="star" viewBox="0 0 24 24"><path d="M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.2-4.1 5.8-.8z"/></svg>',
  check: '<svg class="tick" viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>',
  search: '<svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="6.5"/><path d="M16 16l4 4"/></svg>',
  drop: '<svg class="chev-d" viewBox="0 0 24 24"><path d="M6 9.5l6 6 6-6"/></svg>',
  play: '<svg viewBox="0 0 24 24"><path d="M8 5.5v13l10.5-6.5z" fill="currentColor"/></svg>',
  pause: '<svg viewBox="0 0 24 24"><path d="M8.5 6v12M15.5 6v12" stroke-width="3"/></svg>',
  halt: '<svg viewBox="0 0 24 24"><rect x="6.5" y="6.5" width="11" height="11" rx="2" fill="currentColor"/></svg>',
  focus: '<svg viewBox="0 0 24 24"><path d="M4 8.5V5.5A1.5 1.5 0 0 1 5.5 4h3M15.500 4h3A1.5 1.5 0 0 1 20 5.500v3M20 15.500v3a1.5 1.5 0 0 1-1.500 1.500h-3M8.500 20h-3A1.5 1.5 0 0 1 4 18.500v-3"/><circle cx="12" cy="12" r="2.600"/></svg>',
  full: '<svg viewBox="0 0 24 24"><path d="M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7"/></svg>',
  small: '<svg viewBox="0 0 24 24"><path d="M20 10h-6V4M4 14h6v6M14 10l6-6M10 14l-6 6"/></svg>',
  cube: '<svg viewBox="0 0 24 24"><path d="M12 3l8 4.500v9L12 21l-8-4.500v-9zM4 7.500l8 4.500 8-4.500M12 12v9"/></svg>',
  warn: '<svg viewBox="0 0 24 24"><path d="M12 4.500l8.500 15h-17zM12 10v4.500M12 17.200h.01"/></svg>',
  right: '<svg viewBox="0 0 24 24"><path d="M5 12h14M13 6l6 6-6 6"/></svg>',
};


// A small, safe markdown: escaped first, then code, quotes, lists, links.
function md(src) {
  const blocks = [];
  let text = String(src ?? "").replace(/\r\n/g, "\n");
  text = text.replace(/```[^\n]*\n([\s\S]*?)(```|$)/g, (_, code) => {
    blocks.push(`<pre><code>${esc(code.replace(/\n$/, ""))}</code></pre>`);
    return `\u0000${blocks.length - 1}\u0000`;
  });
  const inline = (s) =>
    esc(s)
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/(^|[\s(])\*([^*\s][^*]*)\*/g, "$1<em>$2</em>")
      .replace(/\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>');
  const out = [];
  let list = null;
  let para = [];
  const flushPara = () => {
    if (para.length) out.push(`<p>${para.map(inline).join("<br>")}</p>`);
    para = [];
  };
  const flushList = () => {
    if (list) out.push(`<${list.tag}>${list.items.map((i) => `<li>${inline(i)}</li>`).join("")}</${list.tag}>`);
    list = null;
  };
  for (const line of text.split("\n")) {
    const block = line.match(/^\u0000(\d+)\u0000$/);
    const bullet = line.match(/^\s*[-*+]\s+(.*)$/);
    const numbered = line.match(/^\s*\d+[.)]\s+(.*)$/);
    const heading = line.match(/^#{1,6}\s+(.*)$/);
    const quote = line.match(/^>\s?(.*)$/);
    if (block) {
      flushPara();
      flushList();
      out.push(blocks[+block[1]]);
    } else if (bullet || numbered) {
      flushPara();
      const tag = bullet ? "ul" : "ol";
      if (!list || list.tag !== tag) {
        flushList();
        list = { tag, items: [] };
      }
      list.items.push((bullet || numbered)[1]);
    } else if (heading) {
      flushPara();
      flushList();
      out.push(`<h4>${inline(heading[1])}</h4>`);
    } else if (quote) {
      flushPara();
      flushList();
      out.push(`<blockquote>${inline(quote[1])}</blockquote>`);
    } else if (!line.trim()) {
      flushPara();
      flushList();
    } else {
      flushList();
      para.push(line);
    }
  }
  flushPara();
  flushList();
  return out.join("").replace(/<\/blockquote><blockquote>/g, "<br>");
}

const plural = (n, one, many) => `${n} ${n === 1 ? one : many || one + "s"}`;
const agoText = (ms) => {
  if (!ms) return "";
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 60) return "now";
  if (s < 3600) return `${Math.floor(s / 60)} min`;
  if (s < 86400) return `${Math.floor(s / 3600)} h`;
  return `${Math.floor(s / 86400)} d`;
};


/// Makes `box`'s children those of `list`, touching only the ones that
/// changed. `html` gives one element.
function keyed(box, list, key, html) {
  const old = box.rowsByKey || new Map();
  const now = new Map();
  let at = old.size ? box.firstElementChild : (box.replaceChildren(), null);
  for (const item of list) {
    const k = key(item);
    const text = html(item);
    let row = old.get(k);
    if (!row || row.text !== text) {
      const el = fragment(text);
      if (row) {
        if (row.el === at) at = el;
        row.el.replaceWith(el);
      }
      row = { el, text };
    }
    old.delete(k);
    now.set(k, row);
    if (row.el === at) at = at.nextElementSibling;
    else box.insertBefore(row.el, at);
  }
  for (const row of old.values()) row.el.remove();
  box.rowsByKey = now;
}

function fragment(html) {
  const t = document.createElement("template");
  t.innerHTML = html;
  return t.content.firstElementChild;
}

/// Runs `f` once in the next frame, however often it is asked.
const onFrame = (f) => {
  let asked = false;
  return () => {
    if (asked) return;
    asked = true;
    requestAnimationFrame(() => {
      asked = false;
      f();
    });
  };
};

// ------------------------------------------------------------ colours

/// The desktop's colours, kept so the next start has them at once.
function applyTheme(vars) {
  if (!vars || typeof vars !== "object") return;
  const root = document.documentElement;
  for (const [k, v] of Object.entries(vars)) if (k !== "dark") root.style.setProperty("--" + k, v);
  root.classList.toggle("light", !vars.dark);
  $('meta[name="theme-color"]').content = vars.bg;
  $('meta[name="color-scheme"]').content = vars.dark ? "dark" : "light";
}
applyTheme(store.get("theme", null));

// ------------------------------------------------------------ state

const S = {
  token: store.get("token", null),
  device: store.get("device", ""),
  pc: store.get("pc", ""),
  connected: false,
  /// Whether this Bhippi has the model picker and the viewport.
  app: true,
  home: null,
  projects: new Map(),
  /// Chats looked at lately, to show at once when they are opened again.
  chats: new Map(),
  orchId: null,
  avatars: store.get("avatars", {}),
  input: { allowed: true, reason: null },
  route: { name: "home" },
  voice: { phase: "idle", heard: "", interim: "", chat: null },
};

// ------------------------------------------------------------ transport

const CAN_UNPACK = (() => {
  try {
    return !!new DecompressionStream("deflate-raw");
  } catch {
    return false;
  }
})();

const net = {
  ws: null,
  mode: "ws",
  sid: null,
  queue: [],
  wsFails: 0,
  opened: false,
  retry: 0,
  timer: null,
  polling: false,
  watchdog: null,
  /// Asks the PC for a pong; none within `ms` and the socket is dead (a PC
  /// that slept, a phone that changed networks) and is made again.
  probe(ms = 6000) {
    const ws=this.ws;
    if (this.mode !== "ws" || !S.connected || document.hidden || !ws || ws.readyState !== 1) return;
    if (this.watchdog) {
      if (ms >= 6000) return;
      clearTimeout(this.watchdog);
    }
    this.watchdog=setTimeout(()=>{
      this.watchdog=null;
      if (this.ws!==ws || document.hidden || !S.token) return;
      setConnected(false);
      ws.close();
      this.openWs();
    },ms);
    this.send({t:"ping"});
  },

  /// Tries again right away (back in front, the network came back, Try again).
  now() {
    if (!S.token) return;
    this.retry = 0;
    if (this.mode === "poll") {
      if (this.pollWait) this.pollWait();
      return;
    }
    if (!this.ws) return this.openWs();
    if (this.ws.readyState === 1) return this.probe(2500);
  },
  /// Packed messages are unpacked one after the other, so order is kept.
  chain: null,

  start() {
    if (!S.token) return;
    if (this.mode === "ws") this.openWs();
    else this.poll();
  },

  hello() {
    return { view: S.route.name, have: Object.keys(S.avatars) };
  },

  openWs() {
    clearTimeout(this.timer);
    let ws;
    try {
      ws = new WebSocket(`wss://${location.host}/ws`);
    } catch {
      return this.failWs();
    }
    ws.binaryType = "arraybuffer";
    this.ws = ws;
    let opened = false;
    let late = false;
    const started = performance.now();
    // A PC that is asleep or gone never answers: give up and try again,
    // rather than wait the minutes a browser may.
    const giveUp = setTimeout(() => {
      if (this.ws !== ws || ws.readyState !== 0) return;
      late = true;
      ws.close();
    }, 7000);
    ws.onopen = () => {
      clearTimeout(giveUp);
      opened = true;
      this.opened = true;
      this.wsFails = 0;
      this.chain = null;
      ws.send(JSON.stringify({ t: "hello", token: S.token, v: 2, z: CAN_UNPACK, ...this.hello() }));
      // What is on screen is asked for in the same breath.
      for (const m of [...screenAsks(), ...this.queue.splice(0)]) ws.send(JSON.stringify(m));
    };
    ws.onmessage = (e) => {
      if (this.ws!==ws) return;
      clearTimeout(this.watchdog);
      this.watchdog=null;
      this.take(e.data);
    };
    ws.onclose = () => {
      clearTimeout(giveUp);
      if (this.ws !== ws) return;
      this.ws = null;
      clearTimeout(this.watchdog);
      this.watchdog=null;
      setConnected(false);
      // Only a quick refusal is the certificate kind (see `failWs`); a
      // timeout or a slow failure is the network, and is tried again.
      if (!opened && !late && performance.now() - started < 3000) return this.failWs();
      this.later(() => this.openWs());
    };
    ws.onerror = () => {};
  },

  take(data) {
    if (typeof data !== "string" && new Uint8Array(data, 0, 1)[0] === 2) return viewport.picture(data);
    if (typeof data === "string" && !this.chain) return handle(JSON.parse(data));
    const turn = (this.chain || Promise.resolve())
      .then(() => (typeof data === "string" ? JSON.parse(data) : unpack(data)))
      .then(handle)
      .catch((err) => console.error(err))
      .then(() => {
        if (this.chain === turn) this.chain = null;
      });
    this.chain = turn;
  },

  failWs() {
    this.wsFails++;
    // iOS refuses a WebSocket to an untrusted certificate even after the
    // page was allowed: fall back to HTTPS long-polling.
    if (this.wsFails >= 2 && !this.opened) {
      this.mode = "poll";
      return this.poll();
    }
    this.later(() => this.openWs());
  },

  later(fn) {
    clearTimeout(this.timer);
    this.timer = setTimeout(fn, Math.min(8000, 400 * 2 ** this.retry++));
  },

  async sync(msgs) {
    // The PC holds a poll 20 s; past 35 s the answer is not coming.
    const stop = new AbortController();
    const timer = setTimeout(() => stop.abort(), 35000);
    let body;
    try {
      const res = await fetch("/api/sync", {
        signal: stop.signal,
        method: "POST",
        headers: { "Content-Type": "application/json", Authorization: `Bearer ${S.token}` },
        body: JSON.stringify({ sid: this.sid, msgs, ...(this.sid ? {} : this.hello()) }),
      });
      if (res.status === 401) {
        forget("This phone is no longer paired with the PC.");
        throw new Error("unpaired");
      }
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      body = await res.json();
    } finally {
      clearTimeout(timer);
    }
    this.sid = body.sid;
    setConnected(true);
    for (const e of body.events || []) handle(e);
  },

  async poll() {
    if (this.polling || !S.token) return;
    this.polling = true;
    while (S.token && this.mode === "poll") {
      try {
        await this.sync(this.sid ? [] : [...screenAsks(), ...this.queue.splice(0)]);
        this.retry = 0;
      } catch {
        this.sid = null;
        setConnected(false);
        await new Promise((r) => {
          const t = setTimeout(done, Math.min(8000, 800 * 2 ** this.retry++));
          function done() { clearTimeout(t); net.pollWait = null; r(); }
          this.pollWait = done;
        });
      }
    }
    this.polling = false;
  },

  send(msg) {
    const fleeting = ["move", "scroll", "voice_chunk", "view", "view_ack", "view_size", "unsubscribe", "hidden", "ping"].includes(msg.t);
    if (this.mode === "ws") {
      if (this.ws && this.ws.readyState === 1) this.ws.send(JSON.stringify(msg));
      else if (!fleeting && !SCREEN_ASKS.has(msg.t)) this.queue.push(msg);
      return;
    }
    if (!this.sid && (fleeting || SCREEN_ASKS.has(msg.t))) return;
    this.queue.push(msg);
    if (!this.flushing && this.sid) {
      this.flushing = true;
      queueMicrotask(() => {
        const batch = this.queue.splice(0);
        this.flushing = false;
        if (batch.length) this.sync(batch).catch(() => {
          for (const m of batch) if (m.t === "send") delivery(m.chat,m.request,"unknown");
          if (batch.some(m => m.t === "send") && S.connected && S.token) askScreen();
        });
      });
    }
  },
};

async function unpack(data) {
  const packed = new Blob([new Uint8Array(data, 1)]).stream();
  return new Response(packed.pipeThrough(new DecompressionStream("deflate-raw"))).json();
}

/// Asked again by [`screenAsks`] whenever the connection comes back.
const SCREEN_ASKS = new Set(["home", "project", "chat", "orch_open", "picker", "view_watch"]);

function screenAsks() {
  const r = S.route;
  if (document.hidden) return [{ t: "hidden", on: true }];
  if (r.name === "home") return [{ t: "home" }];
  if (r.name === "project") return [{ t: "project", id: r.id }];
  if (r.name === "chat") return [{ t: "chat", id: r.id }, { t: "picker", chat: r.id }];
  if (r.name === "talk") return [{ t: "orch_open" }];
  if (r.name === "viewport") return [{ t: "unsubscribe" }, viewport.ask()];
  return [{ t: "unsubscribe" }];
}
const askScreen = () => screenAsks().forEach((m) => net.send(m));

setInterval(() => net.probe(), 15000);

function setConnected(on) {
  if (S.connected === on) return;
  S.connected = on;
  if (!on) {
    for (const [id,pending] of outbox) for (const w of pending)
      if (!w.accepted && !w.failed) delivery(id,w.request,"unknown");
  }
  if (on) net.retry = 0;
  renderBanner();
  renderHeader();
}

function forget(reason) {
  for (const pending of outbox.values()) for (const w of pending) clearTimeout(w.timer);
  outbox.clear();
  drafts.clear();
  net.queue.length=0;
  S.token = null;
  store.del("token");
  if (net.ws) net.ws.close();
  sheet.close();
  showPair(reason);
}

// ------------------------------------------------------------ messages

function handle(m) {
  try {
    onMessage(m);
  } catch (err) {
    console.error(err);
  }
}

function onMessage(m) {
  switch (m.t) {
    case "hello":
      // Another version of this page is on the PC: load that one, once.
      if (m.web && m.web !== WEB && sessionStorage.getItem("web") !== m.web) {
        sessionStorage.setItem("web", m.web);
        return void dropShell().finally(() => location.reload());
      }
      S.pc = m.pc;
      S.device = m.device;
      S.app = m.app;
      store.set("pc", m.pc);
      setConnected(true);
      setTheme(m.theme);
      renderHeader();
      break;
    case "theme":
      setTheme(m.theme);
      break;
    case "avatars":
      Object.assign(S.avatars, m.avatars);
      store.set("avatars", S.avatars);
      break;
    case "home":
      S.home = m.home;
      S.orchId = m.home.orchestrator ? m.home.orchestrator.id : S.orchId;
      waitingBadge(m.home.waiting);
      if (S.route.name === "home") renderHome();
      break;
    case "counts":
      waitingBadge(m.waiting);
      break;
    case "project":
      S.projects.set(m.project.id, m.project);
      if (S.route.name === "project" && S.route.id === m.project.id) renderProject();
      break;
    case "chat":
      keepChat(m.chat);
      if (m.chat.orchestrator) S.orchId = m.chat.id;
      if (chatView && chatView.id === m.chat.id) chatView.show(m.chat);
      else if (S.route.name === "talk" && m.chat.orchestrator) openTalkChat(m.chat.id);
      break;
    case "patch":
      if (chatView && chatView.id === m.chat) chatView.patch(m);
      break;
    case "output":
      if (chatView && chatView.id === m.chat) chatView.output(m.step, m.text);
      break;
    case "picker":
      picker.take(m);
      break;
    case "limits":
      picker.stale();
      break;
    case "orch_chat":
      if (S.route.name === "talk") {
        if (S.orchId !== m.id || !chatView) {
          openTalkChat(m.id);
          net.send({ t: "chat", id: m.id });
        }
        net.send({ t: "picker", chat: m.id });
      }
      S.orchId = m.id;
      break;
    case "view_state":
      viewport.onState(m.state);
      break;
    case "picture":
      viewport.picture(Uint8Array.from(atob(m.b64), (c) => c.charCodeAt(0)).buffer);
      break;
    case "input":
      S.input = { allowed: m.allowed, reason: m.reason };
      renderInputState();
      break;
    case "input_stopped":
      toast("Control stopped");
      break;
    case "voice":
      voice.onPhase(m);
      break;
    case "heard":
      S.voice.heard = m.text;
      S.voice.interim = m.interim;
      renderCaptions();
      break;
    case "final":
      S.voice.heard = m.text;
      S.voice.interim = "";
      renderCaptions();
      break;
    case "speak":
      voice.speak(m.text, m.wav);
      break;
    case "audio":
      voice.playWav(m.wav);
      break;
    case "sent":
      delivery(m.chat,m.request,"accepted");
      break;
    case "error":
      if ((m.of === "chat" || m.of === "project") && S.route.name === m.of && S.route.id === m.id) {
        if (m.of === "chat") S.chats.delete(m.id);
        else S.projects.delete(m.id);
        showGone(m.of);
        break;
      }
      toast(m.msg, 3600);
      if (m.of === "send") delivery(m.chat,m.request,"rejected");
      if (m.of === "picker") picker.failed(m.chat);
      break;
    case "bye":
      if (m.forget) forget(m.reason);
      else {
        toast(m.reason || "Disconnected");
        setConnected(false);
      }
      break;
  }
}

/// This page's version; the PC fills it in.
const WEB = "__VERSION__";

/// Forgets the kept page (see sw.js), so the PC's is loaded.
async function dropShell() {
  if (!window.caches) return;
  for (const name of await caches.keys()) await caches.delete(name);
}

function setTheme(vars) {
  applyTheme(vars);
  store.set("theme", vars);
}

// ------------------------------------------------------------ routing

const TAB_OF = { home: "home", project: "home", chat: "home", talk: "talk", viewport: "viewport", pad: "pad", keys: "keys" };
const AWAKE = new Set(["talk", "viewport", "pad", "keys"]);

function go(route, push = true) {
  const from = S.route.name;
  S.route = route;
  if (push) {
    const hash =
      route.name === "home" ? "#/" : route.id ? `#/${route.name}/${encodeURIComponent(route.id)}` : `#/${route.name}`;
    if (location.hash !== hash) history.pushState(null, "", hash);
  }
  if (from === "viewport" && route.name !== "viewport") viewport.leave();
  for (const t of document.querySelectorAll(".tab")) t.classList.toggle("on", t.dataset.tab === TAB_OF[route.name]);
  wakeLock(AWAKE.has(route.name));
  render();
}

function routeFromHash() {
  const [, name, id] = location.hash.match(/^#\/([a-z]+)?\/?(.*)$/) || [];
  if (name === "project" || name === "chat") return id ? { name, id: decodeURIComponent(id) } : { name: "home" };
  return ["talk", "viewport", "pad", "keys"].includes(name) ? { name } : { name: "home" };
}

window.addEventListener("popstate", () => {
  // Back closes an open sheet first.
  if (sheet.popped()) return;
  if (S.token) go(routeFromHash(), false);
});

function render() {
  const r = S.route;
  $("#back").hidden = !(r.name === "project" || r.name === "chat");
  $("#top").classList.remove("scrolled");
  document.body.dataset.screen = r.name;
  if (chatView) chatView.close();
  chatView = null;
  const v = $("#view");
  v.replaceChildren();
  v.scrollTop = 0;
  if (r.name === "home") renderHome();
  else if (r.name === "project") renderProject();
  else if (r.name === "chat") renderChat();
  else if (r.name === "talk") renderTalk();
  else if (r.name === "viewport") viewport.render(v);
  else if (r.name === "pad") renderPad();
  else if (r.name === "keys") renderKeys();
  // After the screen is there: the viewport asks for pictures of its size.
  askScreen();
  renderHeader();
  renderBanner();
}

function renderHeader() {
  const r = S.route;
  const live = `<span class="dot ${S.connected ? "live" : "off"}"></span>`;
  let title = S.pc || "Bhippi";
  let sub = `${live}${esc(S.pc || "")}`;
  if (r.name === "home") sub = `${live}${S.connected ? "Connected" : "Connecting…"}`;
  else if (r.name === "project") {
    const p = S.projects.get(r.id);
    title = p ? p.name : "Project";
    sub = p ? esc(plural(p.chats.length, "chat")) : "";
  } else if (r.name === "chat") {
    const c = S.chats.get(r.id);
    title = c ? c.name : "Chat";
    sub = c ? `<span class="dot ${c.status}"></span><span class="ell">${esc(c.project)} · ${esc(c.agent)}</span>` : "";
  } else if (r.name === "talk") title = "Orchestrator";
  else if (r.name === "viewport") {
    title = "Viewport";
    const name = viewport.state && viewport.state.name;
    if (name) sub = `${live}<span class="ell">${esc(name)}</span>`;
  } else if (r.name === "pad") title = "Trackpad";
  else if (r.name === "keys") title = "Keyboard";
  if ($("#title").textContent !== title) $("#title").textContent = title;
  if (renderHeader.sub !== sub) $("#subtitle").innerHTML = renderHeader.sub = sub;
}

/// Says when the PC cannot be reached. Waits a moment first: a short gap
/// must not move the page.
function renderBanner() {
  const b = $("#banner");
  clearTimeout(renderBanner.t);
  if (!S.token || S.connected) return (b.hidden = true);
  renderBanner.t = setTimeout(() => {
    if (S.connected || !S.token) return;
    b.innerHTML = `<span class="spinner small"></span><span>Reaching ${esc(S.pc || "your PC")}… Is Bhippi open with Phone mode on?</span>`;
    b.hidden = false;
  }, 900);
}

function waitingBadge(waiting) {
  const home = $('.tab[data-tab="home"]');
  let badge = home.querySelector(".badge");
  if (waiting && !badge) {
    badge = document.createElement("span");
    badge.className = "badge";
    home.appendChild(badge);
  } else if (!waiting && badge) badge.remove();
  if (badge) badge.setAttribute("aria-label", `${waiting} waiting for you`);
}

// ------------------------------------------------------------ home

function avatar(p) {
  const url = S.avatars[p.avatar];
  return url
    ? `<span class="avatar"><img alt="" src="${esc(url)}"></span>`
    : `<span class="avatar">${esc((p.name || "?").slice(0, 1).toUpperCase())}</span>`;
}

const loading = '<div class="empty"><div class="spinner"></div></div>';

/// A screen waiting for the PC asks again now and then and, if nothing
/// comes, says so with a way to try again: never a spinner for good.
const ASK_AGAIN_MS = 4000;
const GIVE_UP_MS = 12000;
const waiting = { key: null, timer: null };

function stillWaiting(key, el, ready, ask) {
  if (waiting.key === key && el.isConnected && el.querySelector(".spinner, .load-failed")) return;
  clearTimeout(waiting.timer);
  waiting.key = key;
  const since = performance.now();
  const tick = () => {
    if (waiting.key !== key || !el.isConnected || ready()) return;
    if (performance.now() - since < GIVE_UP_MS) {
      if (S.connected) ask();
      waiting.timer = setTimeout(tick, ASK_AGAIN_MS);
      return;
    }
    el.innerHTML = loadFailed(
      S.connected ? "This is taking too long" : "Can't reach your PC",
      S.connected ? "Bhippi didn't send it in time." : "It comes as soon as the PC answers.",
      '<button class="btn primary" data-retry>' + ICON.loop + "<span>Try again</span></button>",
    );
    el.querySelector("[data-retry]").addEventListener("click", () => {
      el.innerHTML = loading;
      waiting.key = null;
      stillWaiting(key, el, ready, ask);
      if (S.connected) ask();
      else net.now();
    });
  };
  waiting.timer = setTimeout(tick, ASK_AGAIN_MS);
}

function stopWaiting() {
  clearTimeout(waiting.timer);
  waiting.key = null;
}

function loadFailed(title, text, buttons) {
  return `<div class="empty load-failed" role="alert"><div class="state-icon">${ICON.warn}</div><div class="title">${title}</div>${text}<div class="btns">${buttons}</div></div>`;
}

/// The chat or project on screen is gone on the PC.
function showGone(what) {
  stopWaiting();
  const el = what === "chat" && chatView ? chatView.list : $("#view");
  el.innerHTML = loadFailed(
    what === "chat" ? "This chat is gone" : "This project is gone",
    "It was deleted or archived on the PC.",
    `<button class="btn primary" data-home>${ICON.left}<span>All projects</span></button>`,
  );
  el.querySelector("[data-home]").addEventListener("click", () => go({ name: "home" }));
  // Nothing can be sent to a chat that is not there.
  const composer = $("#view .composer");
  if (what === "chat" && composer) composer.hidden = true;
}

function renderHome() {
  const h = S.home;
  const v = $("#view");
  if (!h) {
    if (!v.querySelector(".spinner, .load-failed")) v.innerHTML = loading;
    return stillWaiting("home", v, () => S.home, () => net.send({ t: "home" }));
  }
  let page = v.querySelector(".home");
  if (!page) {
    v.innerHTML = `<div class="page home">
      <div class="card hero"></div>
      <div class="orch-box"></div>
      <div class="section-label">Projects</div>
      <div class="list"></div>
      <div class="card empty none" hidden><div class="title">No projects yet</div>Add one in Bhippi on the PC, or ask the Orchestrator to make one.</div>
    </div>`;
    page = v.querySelector(".home");
    page.addEventListener("click", (e) => {
      const row = e.target.closest("[data-project]");
      if (row) go({ name: "project", id: row.dataset.project });
      else if (e.target.closest(".orch")) go({ name: "talk" });
    });
  }
  const stats = [
    ["running", h.running, h.running === 1 ? "chat running" : "chats running", h.running ? "running" : ""],
    ["waiting", h.waiting, "waiting for you", h.waiting ? "waiting" : ""],
    ["projects", h.projects.length, h.projects.length === 1 ? "project" : "projects", ""],
  ];
  keyed(page.querySelector(".hero"), stats, (s) => s[0], ([, n, label, dot]) =>
    `<div class="stat"><div class="big">${n}${dot ? `<span class="dot ${dot}"></span>` : ""}</div><div class="label">${label}</div></div>`);
  const o = h.orchestrator;
  keyed(page.querySelector(".orch-box"), [o], () => "o", () => `<button class="card orch">
      <span class="mark"><img alt="" src="/icon.svg"></span>
      <span class="main"><div class="name">Orchestrator</div>
      <div class="meta">${o ? `<span class="dot ${o.status}"></span><span class="ell">${esc(o.line || "Ready")}</span>` : "Tap to talk or type"}</div></span>
      ${ICON.chev}</button>`);
  const list = page.querySelector(".list");
  keyed(list, h.projects, (p) => p.id, (p) => {
    const meta =
      p.running || p.waiting
        ? [p.running && `${p.running} running`, p.waiting && `${p.waiting} waiting for you`].filter(Boolean).join(" · ")
        : `${plural(p.chats, "chat")} · ${agoText(p.updated_at)}`;
    const dot = p.waiting ? "waiting" : p.running ? "running" : "";
    return `<button class="row" data-project="${esc(p.id)}">${avatar(p)}
      <span class="main"><div class="name">${esc(p.name)}</div><div class="meta">${esc(meta)}</div></span>
      ${dot ? `<span class="count"><span class="dot ${dot}"></span>${p.running + p.waiting}</span>` : ""}${ICON.chev}</button>`;
  });
  list.hidden = !h.projects.length;
  page.querySelector(".none").hidden = !!h.projects.length;
}

// ------------------------------------------------------------ project

function renderProject() {
  const p = S.projects.get(S.route.id);
  const v = $("#view");
  renderHeader();
  if (!p) {
    const id = S.route.id;
    if (!v.querySelector(".spinner, .load-failed")) v.innerHTML = loading;
    return stillWaiting(`project:${id}`, v, () => S.projects.has(id), () => net.send({ t: "project", id }));
  }
  let page = v.querySelector(".project");
  if (!page) {
    v.innerHTML = `<div class="page project"><label class="chat-search">${ICON.search}<input type="search" placeholder="Search chats" aria-label="Search chats"></label><div class="list"></div>
      <div class="empty no-match" hidden>No matching chats</div>
      <div class="card empty none" hidden><div class="title">No chats</div>Start one on the PC or from the Orchestrator.</div></div>`;
    page = v.querySelector(".project");
    page.querySelector("input").addEventListener("input",renderProject);
    page.addEventListener("click", (e) => {
      const row = e.target.closest("[data-chat]");
      if (row) go({ name: "chat", id: row.dataset.chat });
    });
  }
  const list = page.querySelector(".list");
  const query=page.querySelector("input").value.trim().toLowerCase();
  const visible=p.chats.filter(c=>!query || [c.name,c.agent,c.model,c.branch,c.line].join(" ").toLowerCase().includes(query));
  keyed(list, visible, (c) => c.id, (c) => `<button class="row chat-row d${Math.min(c.depth, 3)}" data-chat="${esc(c.id)}">
      <span class="dot ${c.status}"></span>
      <span class="main"><div class="name">${c.pinned ? '<svg aria-label="Pinned" viewBox="0 0 24 24"><path d="M8 3h8l-1 7 4 4H5l4-4zM12 14v7"/></svg>' : ""}<span class="ell">${esc(c.name)}</span>${c.branch ? `<span class="tag">${esc(c.branch)}</span>` : ""}</div>
      <div class="meta">${esc(c.line || (c.status === "idle" ? "Idle" : ""))}</div>
      <div class="agent">${esc(c.agent)}${c.model ? " · " + esc(c.model) : ""} · ${agoText(c.updated_at)}</div></span>
      ${ICON.chev}</button>`);
  list.hidden = !visible.length;
  page.querySelector(".no-match").hidden=!p.chats.length || !!visible.length;
  page.querySelector(".none").hidden = !!p.chats.length;
}

// ------------------------------------------------------------ sheets

/// The one bottom sheet: dragged down, tapped beside or Back closes it.
const sheet = {
  open: false,
  ended: null,

  show(cls, html, ended) {
    const root = $("#sheet");
    root.innerHTML = `<div class="sheet-body ${cls}" role="dialog" aria-modal="true"><div class="grabber"></div>${html}</div>`;
    clearTimeout(this.gone);
    root.classList.remove("closing");
    root.hidden = false;
    this.ended = ended || null;
    if (!this.open) history.pushState({ sheet: true }, "", location.hash || "#/");
    this.open = true;
    const body = root.firstElementChild;
    root.onclick = (e) => e.target === root && this.close();
    this.drag(root, body);
    return body;
  },

  /// Follows a finger that pulls the sheet down by its head, or by a list
  /// that is at its top.
  drag(root, body) {
    let start = null;
    let dy = 0;
    const move = (y) => {
      body.style.transform = y ? `translateY(${y}px)` : "";
    };
    body.addEventListener("touchstart", (e) => {
      if (e.touches.length !== 1 || e.target.closest("input[type=range]")) return (start = null);
      const t = e.touches[0];
      start = { x: t.clientX, y: t.clientY, at: performance.now(), scroller: e.target.closest(".scroll"), on: false };
      dy = 0;
    }, { passive: true });
    body.addEventListener("touchmove", (e) => {
      if (!start) return;
      const t = e.touches[0];
      const [x, y] = [t.clientX - start.x, t.clientY - start.y];
      if (!start.on) {
        if (Math.hypot(x, y) < 8) return;
        if (y < 0 || Math.abs(x) > y || (start.scroller && start.scroller.scrollTop > 0)) return (start = null);
        start.on = true;
        start.y = t.clientY;
        body.classList.add("dragging");
      }
      e.preventDefault();
      dy = Math.max(0, t.clientY - start.y);
      move(dy);
    }, { passive: false });
    const end = () => {
      if (!start || !start.on) return;
      const speed = dy / Math.max(1, performance.now() - start.at);
      start = null;
      body.classList.remove("dragging");
      if (dy > body.offsetHeight * 0.3 || (speed > 0.5 && dy > 30)) this.close();
      else move(0);
    };
    body.addEventListener("touchend", end);
    body.addEventListener("touchcancel", end);
  },

  close(popped = false) {
    if (!this.open) return;
    this.open = false;
    if (!popped) {
      this.skip = true;
      history.back();
    }
    const root = $("#sheet");
    root.firstElementChild.style.transform = "";
    root.classList.add("closing");
    this.gone = setTimeout(() => {
      root.hidden = true;
      root.replaceChildren();
    }, 220);
    const ended = this.ended;
    this.ended = null;
    if (ended) ended();
  },

  /// Whether this step back in the history was the sheet's.
  popped() {
    if (this.skip) return !(this.skip = false);
    if (!this.open) return false;
    this.close(true);
    return true;
  },
};

