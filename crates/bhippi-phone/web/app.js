// Bhippi OS on the phone. Plain JavaScript, no build step: the PC serves
// this file as is. Talks to Bhippi over a WebSocket (or HTTPS long-polling
// when a WebSocket cannot open) with small JSON messages.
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
const buzz = (ms = 8) => navigator.vibrate && navigator.vibrate(ms);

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

// ------------------------------------------------------------ state

const S = {
  token: store.get("token", null),
  device: store.get("device", ""),
  pc: store.get("pc", ""),
  connected: false,
  home: null,
  project: null,
  chat: null,
  chatLimit: 120,
  orchId: null,
  orchChat: null,
  input: { allowed: true, reason: null },
  route: { name: "home" },
  voice: { phase: "idle", heard: "", interim: "", chat: null },
};

// ------------------------------------------------------------ transport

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

  start() {
    if (!S.token) return;
    if (this.mode === "ws") this.openWs();
    else this.poll();
  },

  openWs() {
    clearTimeout(this.timer);
    let ws;
    try {
      ws = new WebSocket(`wss://${location.host}/ws`);
    } catch {
      return this.failWs();
    }
    this.ws = ws;
    let opened = false;
    ws.onopen = () => {
      opened = true;
      this.opened = true;
      this.wsFails = 0;
      ws.send(JSON.stringify({ t: "hello", token: S.token }));
      for (const m of this.queue.splice(0)) ws.send(JSON.stringify(m));
    };
    ws.onmessage = (e) => {
      try {
        onMessage(JSON.parse(e.data));
      } catch (err) {
        console.error(err);
      }
    };
    ws.onclose = () => {
      this.ws = null;
      setConnected(false);
      if (!opened) return this.failWs();
      this.later(() => this.openWs());
    };
    ws.onerror = () => {};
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
    const wait = Math.min(8000, 600 * 2 ** this.retry++);
    this.timer = setTimeout(() => {
      fn();
    }, wait);
  },

  async sync(msgs) {
    const res = await fetch("/api/sync", {
      method: "POST",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${S.token}` },
      body: JSON.stringify({ sid: this.sid, msgs }),
    });
    if (res.status === 401) {
      forget("This phone is no longer paired with the PC.");
      throw new Error("unpaired");
    }
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const body = await res.json();
    if (this.sid !== body.sid) this.sid = body.sid;
    setConnected(true);
    for (const e of body.events || []) onMessage(e);
  },

  async poll() {
    if (this.polling || !S.token) return;
    this.polling = true;
    while (S.token && this.mode === "poll") {
      try {
        await this.sync([]);
        this.retry = 0;
      } catch {
        setConnected(false);
        await new Promise((r) => setTimeout(r, Math.min(8000, 800 * 2 ** this.retry++)));
      }
    }
    this.polling = false;
  },

  send(msg) {
    if (this.mode === "ws") {
      if (this.ws && this.ws.readyState === 1) this.ws.send(JSON.stringify(msg));
      else if (msg.t !== "move" && msg.t !== "scroll" && msg.t !== "voice_chunk") this.queue.push(msg);
      return;
    }
    this.queue.push(msg);
    if (!this.flushing) {
      this.flushing = true;
      queueMicrotask(async () => {
        const batch = this.queue.splice(0);
        this.flushing = false;
        if (batch.length) this.sync(batch).catch(() => {});
      });
    }
  },
};

setInterval(() => {
  if (net.mode === "ws" && S.connected) net.send({ t: "ping" });
}, 15000);

function setConnected(on) {
  if (S.connected === on) return;
  S.connected = on;
  if (on) net.retry = 0;
  renderBanner();
  renderHeader();
}

function forget(reason) {
  S.token = null;
  store.del("token");
  if (net.ws) net.ws.close();
  showPair(reason);
}

// ------------------------------------------------------------ messages

function onMessage(m) {
  switch (m.t) {
    case "hello":
      setConnected(true);
      S.pc = m.pc;
      store.set("pc", m.pc);
      S.device = m.device;
      renderHeader();
      // Whatever was on screen is fetched again after a reconnect.
      refreshVisible();
      break;
    case "home":
      S.home = m.home;
      S.orchId = m.home.orchestrator ? m.home.orchestrator.id : S.orchId;
      updateBadges();
      if (S.route.name === "home") renderHome();
      break;
    case "project":
      if (S.route.name === "project" && S.route.id === m.project.id) {
        S.project = m.project;
        renderProject();
      }
      break;
    case "chat":
      if (S.route.name === "chat" && S.route.id === m.chat.id) {
        S.chat = m.chat;
        renderChat();
      } else if (S.route.name === "talk" && m.chat.orchestrator) {
        S.orchChat = m.chat;
        S.orchId = m.chat.id;
        renderTalkTranscript();
      }
      break;
    case "orch_chat":
      if (S.orchId !== m.id) {
        S.orchId = m.id;
        if (S.route.name === "talk") net.send({ t: "chat", id: m.id });
      }
      break;
    case "delta":
      applyDelta(m);
      break;
    case "dirty":
      if (m.lists) {
        if (S.route.name === "home") net.send({ t: "home" });
        if (S.route.name === "project") net.send({ t: "project", id: S.route.id });
        if (S.route.name !== "home") net.send({ t: "home" });
      }
      for (const id of m.chats || []) {
        if ((S.route.name === "chat" && S.route.id === id) || (S.route.name === "talk" && S.orchId === id)) {
          net.send({ t: "chat", id, limit: S.chatLimit });
        }
      }
      break;
    case "sent":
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
    case "error":
      toast(m.msg);
      break;
    case "bye":
      if (m.forget) forget(m.reason);
      else {
        toast(m.reason || "Disconnected");
        setConnected(false);
      }
      break;
    case "pong":
      break;
  }
}

function refreshVisible() {
  net.send({ t: "home" });
  net.send({ t: "input_state" });
  const r = S.route;
  if (r.name === "project") net.send({ t: "project", id: r.id });
  if (r.name === "chat") net.send({ t: "chat", id: r.id, limit: S.chatLimit });
  if (r.name === "talk") net.send({ t: "orch_open" });
}

function applyDelta(m) {
  const chat = S.route.name === "chat" ? S.chat : S.route.name === "talk" ? S.orchChat : null;
  if (!chat || chat.id !== m.chat) return;
  let item = chat.items.find((i) => i.k === "assistant" && i.id === m.id);
  if (!item) {
    item = { k: "assistant", id: m.id, text: "", done: false };
    chat.items.push(item);
    S.route.name === "chat" ? renderChat() : renderTalkTranscript();
    return;
  }
  item.text += m.text;
  const node = document.querySelector(`[data-msg="${CSS.escape(m.id)}"]`);
  if (node) {
    const scroller = node.closest(".transcript");
    const atBottom = scroller && scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
    node.innerHTML = md(item.text);
    if (atBottom) scroller.scrollTop = scroller.scrollHeight;
  }
}

// ------------------------------------------------------------ routing

const TAB_OF = { home: "home", project: "home", chat: "home", talk: "talk", pad: "pad", keys: "keys" };

function go(route, push = true) {
  if (S.route.name === "chat" && route.name !== "chat") net.send({ t: "unsubscribe" });
  S.route = route;
  if (push) {
    const hash =
      route.name === "home" ? "#/" : route.id ? `#/${route.name}/${encodeURIComponent(route.id)}` : `#/${route.name}`;
    if (location.hash !== hash) history.pushState(route, "", hash);
  }
  for (const t of document.querySelectorAll(".tab")) t.classList.toggle("on", t.dataset.tab === TAB_OF[route.name]);
  wakeLock(route.name === "pad" || route.name === "talk" || route.name === "keys");
  render();
}

function routeFromHash() {
  const [, name, id] = (location.hash.match(/^#\/([a-z]+)?\/?(.*)$/) || []).concat();
  if (!name) return { name: "home" };
  if (name === "project" || name === "chat") return id ? { name, id: decodeURIComponent(id) } : { name: "home" };
  if (["talk", "pad", "keys"].includes(name)) return { name };
  return { name: "home" };
}

window.addEventListener("popstate", () => go(routeFromHash(), false));

function render() {
  const r = S.route;
  $("#back").hidden = !(r.name === "project" || r.name === "chat");
  document.body.classList.toggle("tabs-on", true);
  $("#view").onscroll = null;
  if (r.name === "home") {
    renderHome();
    net.send({ t: "home" });
  } else if (r.name === "project") {
    S.project = S.project && S.project.id === r.id ? S.project : null;
    renderProject();
    net.send({ t: "project", id: r.id });
  } else if (r.name === "chat") {
    if (!S.chat || S.chat.id !== r.id) {
      S.chat = null;
      S.chatLimit = 120;
    }
    renderChat();
    net.send({ t: "chat", id: r.id, limit: S.chatLimit });
  } else if (r.name === "talk") {
    renderTalk();
    net.send({ t: "orch_open" });
    if (S.orchId) net.send({ t: "chat", id: S.orchId });
  } else if (r.name === "pad") renderPad();
  else if (r.name === "keys") renderKeys();
  renderHeader();
  renderBanner();
}

function renderHeader() {
  const r = S.route;
  let title = S.pc || "Bhippi";
  let sub = "";
  const status = S.connected ? '<span class="dot live"></span>' : '<span class="dot off"></span>';
  if (r.name === "home") {
    title = S.pc || "Bhippi";
    sub = `${status}${S.connected ? "Connected" : "Connecting…"}`;
  } else if (r.name === "project") {
    title = S.project ? S.project.name : "Project";
    sub = S.project ? esc(plural(S.project.chats.length, "chat")) : "";
  } else if (r.name === "chat") {
    title = S.chat ? S.chat.name : "Chat";
    sub = S.chat
      ? `<span class="dot ${S.chat.status}"></span>${esc(S.chat.project)} · ${esc(S.chat.agent)}${S.chat.model ? " · " + esc(S.chat.model) : ""}`
      : "";
  } else if (r.name === "talk") {
    title = "Orchestrator";
    sub = `${status}${esc(S.pc || "")}`;
  } else if (r.name === "pad") {
    title = "Trackpad";
    sub = `${status}${esc(S.pc || "")}`;
  } else if (r.name === "keys") {
    title = "Keyboard";
    sub = `${status}${esc(S.pc || "")}`;
  }
  $("#title").textContent = title;
  $("#subtitle").innerHTML = sub;
}

function renderBanner() {
  const b = $("#banner");
  if (!S.token) return (b.hidden = true);
  if (!S.connected) {
    b.className = "warn";
    b.innerHTML = `<span class="spinner"></span> Reaching ${esc(S.pc || "your PC")}… Is Bhippi open with Phone mode on?`;
    b.hidden = false;
    return;
  }
  b.hidden = true;
}

function updateBadges() {
  const waiting = S.home ? S.home.waiting : 0;
  const home = $('.tab[data-tab="home"]');
  let badge = home.querySelector(".badge");
  if (waiting && !badge) {
    badge = document.createElement("span");
    badge.className = "badge";
    home.appendChild(badge);
  } else if (!waiting && badge) badge.remove();
}

// ------------------------------------------------------------ home

function avatar(p) {
  return p.avatar
    ? `<span class="avatar"><img alt="" src="${esc(p.avatar)}"></span>`
    : `<span class="avatar">${esc((p.name || "?").slice(0, 1).toUpperCase())}</span>`;
}

function renderHome() {
  const h = S.home;
  const v = $("#view");
  if (!h) {
    v.innerHTML = `<div class="empty"><div class="spinner"></div></div>`;
    return;
  }
  const o = h.orchestrator;
  const projects = h.projects
    .map((p) => {
      const meta =
        p.running || p.waiting
          ? [p.running && `${p.running} running`, p.waiting && `${p.waiting} waiting for you`].filter(Boolean).join(" · ")
          : `${plural(p.chats, "chat")} · ${agoText(p.updated_at)}`;
      const dot = p.waiting ? "waiting" : p.running ? "running" : "";
      return `<button class="row" data-project="${esc(p.id)}">${avatar(p)}
        <span class="main"><div class="name">${esc(p.name)}</div><div class="meta">${esc(meta)}</div></span>
        ${dot ? `<span class="count"><span class="dot ${dot}"></span>${p.running + p.waiting}</span>` : ""}
        ${ICON.chev}</button>`;
    })
    .join("");
  v.innerHTML = `<div class="page">
    <div class="card hero">
      <div class="stat"><div class="big">${h.running}</div><div class="label">chats running</div></div>
      <div class="divider"></div>
      <div class="stat"><div class="big">${h.waiting}</div><div class="label">waiting for you</div></div>
      <div class="divider"></div>
      <div class="stat"><div class="big">${h.projects.length}</div><div class="label">projects</div></div>
    </div>
    <button class="card orch" data-go="talk">
      <span class="mark"><img alt="" src="/icon.svg"></span>
      <span class="main"><div class="name">Orchestrator</div>
      <div class="meta">${o ? `<span class="dot ${o.status}"></span><span class="ell">${esc(o.line || "Ready")}</span>` : "Tap to talk or type"}</div></span>
      ${ICON.chev}
    </button>
    <div class="section-label">Projects</div>
    ${h.projects.length ? `<div class="list">${projects}</div>` : `<div class="card empty"><div class="title">No projects yet</div>Add one in Bhippi on the PC, or ask the Orchestrator to make one.</div>`}
  </div>`;
  v.querySelectorAll("[data-project]").forEach((b) =>
    b.addEventListener("click", () => go({ name: "project", id: b.dataset.project })),
  );
  v.querySelector("[data-go=talk]").addEventListener("click", () => go({ name: "talk" }));
}

// ------------------------------------------------------------ project

function renderProject() {
  const p = S.project;
  const v = $("#view");
  renderHeader();
  if (!p) {
    v.innerHTML = `<div class="empty"><div class="spinner"></div></div>`;
    return;
  }
  const rows = p.chats
    .map(
      (c) => `<button class="row chat-row d${Math.min(c.depth, 3)}" data-chat="${esc(c.id)}">
      <span class="dot ${c.status}"></span>
      <span class="main"><div class="name">${esc(c.name)}${c.branch ? `<span class="tag">${esc(c.branch)}</span>` : ""}</div>
      <div class="meta">${esc(c.line || (c.status === "idle" ? "Idle" : ""))}</div>
      <div class="agent">${esc(c.agent)}${c.model ? " · " + esc(c.model) : ""} · ${agoText(c.updated_at)}</div></span>
      ${ICON.chev}</button>`,
    )
    .join("");
  v.innerHTML = `<div class="page">
    <div class="section-label">Chats</div>
    ${p.chats.length ? `<div class="list">${rows}</div>` : `<div class="card empty"><div class="title">No chats</div>Start one on the PC or from the Orchestrator.</div>`}
  </div>`;
  v.querySelectorAll("[data-chat]").forEach((b) => b.addEventListener("click", () => go({ name: "chat", id: b.dataset.chat })));
}

// ------------------------------------------------------------ chat items

function stepLine(s) {
  const counts =
    s.added != null || s.removed != null
      ? ` <span class="add">+${s.added ?? 0}</span> <span class="del">−${s.removed ?? 0}</span>`
      : "";
  const dot = s.state === "running" ? '<span class="dot running"></span>' : s.state === "failed" ? '<span class="dot error"></span>' : "";
  return `<div class="step${s.output ? " has-out" : ""}"><div class="line">${dot}<span>${esc(s.verb)}${
    s.subject ? ` <code>${esc(s.subject)}</code>` : ""
  }${counts}</span></div>${s.output ? `<div class="out">${esc(s.output)}</div>` : ""}</div>`;
}

function itemHtml(it, chat, ix) {
  switch (it.k) {
    case "user":
      return `<div class="msg-user"><div><div class="bubble">${esc(it.text)}</div>${
        it.files.length ? `<div class="files">${esc(it.files.join(", "))}</div>` : ""
      }</div></div>`;
    case "assistant":
      return `<div class="msg-ai md" data-msg="${esc(it.id)}">${md(it.text)}</div>`;
    case "steps": {
      const dot = it.running ? '<span class="dot running"></span>' : "";
      return `<div class="steps" data-ix="${ix}"><button class="steps-head">${ICON.chevS}${dot}<span>${esc(it.summary || "Worked")}${
        it.failed ? ` <span class="del">· ${it.failed} failed</span>` : ""
      }</span></button><div class="steps-list">${it.steps.map(stepLine).join("")}</div></div>`;
    }
    case "approval": {
      const pending = it.state === "pending";
      return `<div class="card ask" data-approval="${esc(it.id)}">
        <div class="ask-title"><span class="dot ${pending ? "waiting" : "done"}"></span>${esc(it.title || "Allow this?")}</div>
        ${it.detail ? `<pre>${esc(it.detail)}</pre>` : ""}
        ${
          pending
            ? `<div class="btns"><button class="btn primary" data-decision="allow">Allow</button><button class="btn" data-decision="always">Always</button><button class="btn danger" data-decision="deny">Deny</button></div>`
            : `<div class="state">${esc(it.state[0].toUpperCase() + it.state.slice(1))}</div>`
        }</div>`;
    }
    case "question": {
      const pending = it.state === "pending";
      const qs = it.questions
        .map(
          (q, qi) => `<div class="q" data-q="${qi}">
          ${q.header ? `<div class="fine">${esc(q.header)}</div>` : ""}
          <div>${esc(q.question)}</div>
          ${
            pending
              ? `<div class="chips">${q.options
                  .map(
                    (o) =>
                      `<button class="chip" data-opt="${esc(o.label)}" data-multi="${q.multi ? 1 : 0}">${esc(o.label)}${
                        o.description ? `<small>${esc(o.description)}</small>` : ""
                      }</button>`,
                  )
                  .join("")}</div>${
                  q.other || !q.options.length
                    ? `<div class="field"><input placeholder="Your answer" data-other></div>`
                    : ""
                }`
              : ""
          }</div>`,
        )
        .join("");
      return `<div class="card ask" data-question="${esc(it.id)}">
        <div class="ask-title"><span class="dot ${pending ? "waiting" : "done"}"></span>${esc(chat.agent)} asks</div>${qs}
        ${
          pending
            ? `<div class="btns"><button class="btn primary" data-submit>Submit</button><button class="btn" data-skip>Skip</button></div>`
            : `<div class="state">${esc(it.state)}</div>`
        }</div>`;
    }
    case "plan_review": {
      const pending = it.state === "pending";
      return `<div class="card ask" data-plan="${esc(it.id)}">
        <div class="ask-title"><span class="dot ${pending ? "waiting" : "done"}"></span>Plan ready</div>
        <div class="md">${md(it.plan)}</div>
        ${
          pending
            ? `<div class="field"><input placeholder="What to change (optional)" data-feedback></div>
               <div class="btns"><button class="btn primary" data-choice="approve" data-mode="auto">Go ahead</button><button class="btn" data-choice="approve" data-mode="ask">Ask before edits</button><button class="btn" data-choice="keep">Keep planning</button></div>`
            : `<div class="state">${esc(it.state)}</div>`
        }</div>`;
    }
    case "plan":
      return `<div class="card ask"><div class="ask-title">Tasks</div><ul class="plan-list">${it.entries
        .map((e) => `<li class="${e.status}"><span class="check"></span><span>${esc(e.text)}</span></li>`)
        .join("")}</ul></div>`;
    case "error":
      return `<div class="err">${esc(it.text)}</div>`;
    case "note":
      return `<div class="note">${esc(it.text)}</div>`;
  }
  return "";
}

function transcriptHtml(chat) {
  let html = chat.more ? '<button class="more" data-more>Show earlier</button>' : "";
  html += chat.items.map((it, ix) => itemHtml(it, chat, ix)).join("");
  if (chat.status === "running") {
    html += `<div class="live"><span class="dot running"></span><span>${esc(chat.activity || "Working…")}</span></div>`;
  } else if (!chat.items.length) {
    html += `<div class="empty"><div class="title">${esc(chat.name)}</div>Send a message to start.</div>`;
  }
  return html;
}

function wireTranscript(root, chat) {
  root.querySelectorAll(".steps-head").forEach((h) =>
    h.addEventListener("click", () => {
      const s = h.parentElement;
      s.classList.toggle("open");
      openSteps.has(chat.id + s.dataset.ix) ? openSteps.delete(chat.id + s.dataset.ix) : openSteps.add(chat.id + s.dataset.ix);
    }),
  );
  root.querySelectorAll(".steps").forEach((s) => {
    if (openSteps.has(chat.id + s.dataset.ix)) s.classList.add("open");
  });
  root.querySelectorAll(".step.has-out").forEach((s) => s.addEventListener("click", () => s.classList.toggle("open")));
  root.querySelectorAll("[data-approval]").forEach((card) =>
    card.querySelectorAll("[data-decision]").forEach((b) =>
      b.addEventListener("click", () => {
        buzz();
        net.send({ t: "approve", chat: chat.id, id: card.dataset.approval, decision: b.dataset.decision });
        card.querySelector(".btns").innerHTML = '<span class="state">Sent</span>';
      }),
    ),
  );
  root.querySelectorAll("[data-question]").forEach((card) => {
    card.querySelectorAll(".chip").forEach((c) =>
      c.addEventListener("click", () => {
        if (c.dataset.multi !== "1") c.parentElement.querySelectorAll(".chip").forEach((o) => o !== c && o.classList.remove("on"));
        c.classList.toggle("on");
      }),
    );
    const submit = (skip) => {
      buzz();
      const answers = skip
        ? null
        : [...card.querySelectorAll(".q")].map((q) => {
            const other = q.querySelector("[data-other]");
            return {
              selected: [...q.querySelectorAll(".chip.on")].map((c) => c.dataset.opt),
              ...(other && other.value.trim() ? { other: other.value.trim() } : {}),
            };
          });
      net.send({ t: "answer", chat: chat.id, id: card.dataset.question, answers });
      card.querySelector(".btns").innerHTML = '<span class="state">Sent</span>';
    };
    const s = card.querySelector("[data-submit]");
    if (s) s.addEventListener("click", () => submit(false));
    const k = card.querySelector("[data-skip]");
    if (k) k.addEventListener("click", () => submit(true));
  });
  root.querySelectorAll("[data-plan]").forEach((card) =>
    card.querySelectorAll("[data-choice]").forEach((b) =>
      b.addEventListener("click", () => {
        buzz();
        const fb = card.querySelector("[data-feedback]");
        net.send({
          t: "plan",
          chat: chat.id,
          id: card.dataset.plan,
          choice: b.dataset.choice,
          mode: b.dataset.mode,
          feedback: fb ? fb.value : "",
        });
        card.querySelector(".btns").innerHTML = '<span class="state">Sent</span>';
      }),
    ),
  );
  const more = root.querySelector("[data-more]");
  if (more)
    more.addEventListener("click", () => {
      S.chatLimit += 200;
      net.send({ t: "chat", id: chat.id, limit: S.chatLimit });
    });
}
const openSteps = new Set();

function paintTranscript(el, chat) {
  const atBottom = el.dataset.chat !== chat.id || el.scrollHeight - el.scrollTop - el.clientHeight < 120;
  const prevHeight = el.scrollHeight;
  const prevTop = el.scrollTop;
  el.innerHTML = transcriptHtml(chat);
  wireTranscript(el, chat);
  if (atBottom) el.scrollTop = el.scrollHeight;
  else if (el.dataset.limit && +el.dataset.limit < S.chatLimit) el.scrollTop = el.scrollHeight - prevHeight + prevTop;
  else el.scrollTop = prevTop;
  el.dataset.chat = chat.id;
  el.dataset.limit = S.chatLimit;
}

// ------------------------------------------------------------ chat

function autosize(ta) {
  ta.style.height = "auto";
  ta.style.height = Math.min(140, ta.scrollHeight) + "px";
}

function renderChat() {
  const v = $("#view");
  const chat = S.chat;
  renderHeader();
  if (!chat) {
    v.innerHTML = `<div class="empty"><div class="spinner"></div></div>`;
    return;
  }
  let root = v.querySelector(".chat");
  if (!root || root.dataset.chat !== chat.id) {
    v.innerHTML = `<div class="chat" data-chat="${esc(chat.id)}"><div class="transcript"></div>
      <div class="composer"><div class="box"><textarea rows="1" placeholder="Message ${esc(chat.name)}"></textarea>
      <button class="send" aria-label="Send">${ICON.send}</button></div></div></div>`;
    root = v.querySelector(".chat");
    const ta = root.querySelector("textarea");
    const btn = root.querySelector(".send");
    const update = () => {
      const running = S.chat && S.chat.status === "running";
      const has = ta.value.trim().length > 0;
      btn.className = "send" + (has ? " ready" : running ? " stop" : "");
      btn.innerHTML = !has && running ? ICON.stop : ICON.send;
      btn.setAttribute("aria-label", !has && running ? "Stop" : "Send");
    };
    root.update = update;
    ta.addEventListener("input", () => {
      autosize(ta);
      update();
    });
    btn.addEventListener("click", () => {
      const text = ta.value.trim();
      if (!text) {
        if (S.chat.status === "running") {
          buzz(12);
          net.send({ t: "stop", chat: S.chat.id });
        }
        return;
      }
      buzz();
      net.send({ t: "send", chat: S.chat.id, text });
      S.chat.items.push({ k: "user", id: "local", text, files: [] });
      ta.value = "";
      autosize(ta);
      update();
      paintTranscript(root.querySelector(".transcript"), S.chat);
      const tr = root.querySelector(".transcript");
      tr.scrollTop = tr.scrollHeight;
    });
  }
  paintTranscript(root.querySelector(".transcript"), chat);
  root.update();
}

// ------------------------------------------------------------ talk (Orchestrator)

function renderTalk() {
  const v = $("#view");
  v.innerHTML = `<div class="talk"><div class="transcript"></div>
    <div class="talk-dock">
      <div class="captions"></div>
      <div class="talk-row">
        <button class="side-btn${prefs.handsFree ? " on" : ""}" data-hands aria-label="Hands-free">${ICON.loop}</button>
        <button class="mic" aria-label="Talk"><span class="ring"></span>${ICON.mic}</button>
        <button class="side-btn" data-end aria-label="End">${ICON.close}</button>
      </div>
      <form class="mini-composer"><input placeholder="Type to the Orchestrator" enterkeyhint="send"><button class="send" type="submit" aria-label="Send">${ICON.send}</button></form>
    </div></div>`;
  const form = v.querySelector(".mini-composer");
  const input = form.querySelector("input");
  input.addEventListener("input", () => form.querySelector(".send").classList.toggle("ready", !!input.value.trim()));
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (!text) return;
    buzz();
    net.send({ t: "orch", text });
    if (S.orchChat) {
      S.orchChat.items.push({ k: "user", id: "local", text, files: [] });
      renderTalkTranscript();
    }
    input.value = "";
    form.querySelector(".send").classList.remove("ready");
  });
  v.querySelector(".mic").addEventListener("click", () => voice.press());
  v.querySelector("[data-end]").addEventListener("click", () => voice.end());
  v.querySelector("[data-hands]").addEventListener("click", (e) => {
    prefs.handsFree = !prefs.handsFree;
    savePrefs();
    e.currentTarget.classList.toggle("on", prefs.handsFree);
    toast(prefs.handsFree ? "Hands-free: listens again after each reply" : "Tap to talk each time");
  });
  renderTalkTranscript();
  renderCaptions();
}

function renderTalkTranscript() {
  const el = $(".talk .transcript");
  if (!el) return;
  if (!S.orchChat) {
    el.innerHTML = `<div class="empty"><div class="title">Talk to the Orchestrator</div>It runs your projects: ask what is running, start work, or check a chat. Tap the mic and speak, or type below.</div>`;
    return;
  }
  paintTranscript(el, S.orchChat);
}

function renderCaptions() {
  const el = $(".captions");
  if (!el) return;
  const v = S.voice;
  const phase = {
    idle: "",
    starting: "Starting the mic…",
    listening: "Listening…",
    transcribing: "Getting your words…",
    thinking: "Thinking…",
    speaking: "",
    nothing: "Didn't catch that",
    stopped: "Conversation ended",
  }[v.phase];
  const words = v.heard || v.interim ? `${esc(v.heard)} <i>${esc(v.interim)}</i>` : "";
  el.innerHTML = v.phase === "speaking" ? esc(v.saying || "") : words || `<span class="phase">${esc(phase || "Tap to talk")}</span>`;
  const mic = $(".mic");
  if (mic) {
    mic.className = "mic " + (v.phase === "listening" ? "listening" : v.phase === "speaking" ? "speaking" : ["thinking", "transcribing", "starting"].includes(v.phase) ? "thinking" : "");
  }
}

const voice = {
  ctx: null,
  stream: null,
  node: null,
  active: false,
  conversation: false,
  pcm: [],
  sent: 0,
  speech: false,
  lastVoice: 0,
  started: 0,
  noise: 0.01,
  level: 0,
  audio: null,
  unlocked: false,

  unlock() {
    if (this.unlocked) return;
    this.unlocked = true;
    try {
      if (window.speechSynthesis) speechSynthesis.speak(new SpeechSynthesisUtterance(""));
    } catch {}
  },

  async press() {
    buzz(10);
    this.unlock();
    if (S.voice.phase === "speaking") {
      this.stopSpeaking();
      return this.listen();
    }
    if (this.active) return this.finish();
    this.conversation = true;
    return this.listen();
  },

  async listen() {
    if (!window.isSecureContext || !navigator.mediaDevices) {
      toast("The microphone needs the secure page. Open Bhippi from the QR code link.");
      return;
    }
    this.setPhase("starting");
    try {
      if (!this.stream) {
        this.stream = await navigator.mediaDevices.getUserMedia({
          audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true },
        });
      }
      if (!this.ctx) {
        const AC = window.AudioContext || window.webkitAudioContext;
        try {
          this.ctx = new AC({ sampleRate: 16000 });
        } catch {
          this.ctx = new AC();
        }
        const src = this.ctx.createMediaStreamSource(this.stream);
        if (this.ctx.audioWorklet) {
          await this.ctx.audioWorklet.addModule("/pcm-worklet.js");
          this.node = new AudioWorkletNode(this.ctx, "pcm-tap");
          this.node.port.onmessage = (e) => this.onSamples(e.data);
        } else {
          this.node = this.ctx.createScriptProcessor(2048, 1, 1);
          this.node.onaudioprocess = (e) => this.onSamples(e.inputBuffer.getChannelData(0).slice(0));
        }
        src.connect(this.node);
        const mute = this.ctx.createGain();
        mute.gain.value = 0;
        this.node.connect(mute).connect(this.ctx.destination);
      }
      await this.ctx.resume();
    } catch (err) {
      this.setPhase("idle");
      toast("Microphone not available: " + (err && err.message ? err.message : err));
      return;
    }
    this.pcm = [];
    this.speech = false;
    this.started = performance.now();
    this.lastVoice = this.started;
    this.active = true;
    S.voice.heard = "";
    S.voice.interim = "";
    net.send({ t: "voice_start", target: "orch", speak: true, wav: prefs.pcVoice });
    this.setPhase("listening");
    this.flushTimer = setInterval(() => this.flush(), 100);
  },

  // Resamples to 16 kHz, keeps a simple voice detector, queues PCM.
  onSamples(f32) {
    if (!this.active) return;
    const rate = this.ctx.sampleRate;
    let samples = f32;
    if (rate !== 16000) {
      const ratio = rate / 16000;
      const n = Math.floor(f32.length / ratio);
      samples = new Float32Array(n);
      for (let i = 0; i < n; i++) {
        const start = Math.floor(i * ratio);
        const end = Math.min(f32.length, Math.floor((i + 1) * ratio));
        let sum = 0;
        for (let j = start; j < end; j++) sum += f32[j];
        samples[i] = sum / Math.max(1, end - start);
      }
    }
    let energy = 0;
    for (let i = 0; i < samples.length; i++) energy += samples[i] * samples[i];
    const rms = Math.sqrt(energy / Math.max(1, samples.length));
    const now = performance.now();
    const threshold = Math.max(0.015, this.noise * 3);
    if (rms > threshold) {
      this.speech = true;
      this.lastVoice = now;
    } else {
      this.noise = this.noise * 0.97 + rms * 0.03;
    }
    const ring = $(".mic .ring");
    if (ring) ring.style.transform = `scale(${1 + Math.min(0.25, rms * 4)})`;
    this.pcm.push(samples);
    const pause = 1600;
    if (this.speech && now - this.lastVoice > pause) this.finish();
    else if (!this.speech && now - this.started > 8000) this.finish(true);
    else if (now - this.started > 60000) this.finish();
  },

  flush() {
    if (!this.pcm.length) return;
    const total = this.pcm.reduce((n, a) => n + a.length, 0);
    const pcm = new Int16Array(total);
    let o = 0;
    for (const chunk of this.pcm.splice(0)) {
      for (let i = 0; i < chunk.length; i++) {
        const s = Math.max(-1, Math.min(1, chunk[i]));
        pcm[o++] = s < 0 ? s * 0x8000 : s * 0x7fff;
      }
    }
    const bytes = new Uint8Array(pcm.buffer);
    let bin = "";
    for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    net.send({ t: "voice_chunk", pcm: btoa(bin) });
  },

  finish(nothing = false) {
    if (!this.active) return;
    this.active = false;
    clearInterval(this.flushTimer);
    const ring = $(".mic .ring");
    if (ring) ring.style.transform = "";
    if (nothing) {
      net.send({ t: "voice_cancel" });
      this.conversation = false;
      this.setPhase("nothing");
      return;
    }
    this.flush();
    net.send({ t: "voice_end" });
    this.setPhase("transcribing");
  },

  end() {
    buzz(10);
    this.conversation = false;
    if (this.active) {
      this.active = false;
      clearInterval(this.flushTimer);
      net.send({ t: "voice_cancel" });
    }
    this.stopSpeaking();
    this.release();
    this.setPhase("idle");
  },

  release() {
    if (this.stream) this.stream.getTracks().forEach((t) => t.stop());
    this.stream = null;
    if (this.ctx) this.ctx.close().catch(() => {});
    this.ctx = null;
    this.node = null;
  },

  setPhase(phase) {
    S.voice.phase = phase;
    renderCaptions();
  },

  onPhase(m) {
    if (m.phase === "listening") return;
    if (m.phase === "stopped") {
      this.conversation = false;
      this.release();
    }
    if (m.phase === "nothing" && this.conversation) {
      this.conversation = false;
    }
    if (m.phase === "idle" && S.voice.phase === "speaking") return;
    this.setPhase(m.phase);
    if (m.phase === "idle" && this.conversation && prefs.handsFree) this.listen();
  },

  speak(text, wav) {
    S.voice.saying = text;
    this.setPhase("speaking");
    const done = () => {
      if (S.voice.phase !== "speaking") return;
      this.setPhase("idle");
      if (this.conversation && prefs.handsFree && S.route.name === "talk") this.listen();
    };
    if (wav) return this.playWav(wav, done);
    if (window.speechSynthesis) {
      const u = new SpeechSynthesisUtterance(text);
      u.rate = 1.03;
      u.onend = done;
      u.onerror = done;
      speechSynthesis.cancel();
      speechSynthesis.speak(u);
    } else done();
  },

  playWav(b64, done) {
    try {
      this.audio = new Audio("data:audio/wav;base64," + b64);
      this.audio.onended = done || null;
      this.audio.play().catch(() => done && done());
    } catch {
      done && done();
    }
  },

  stopSpeaking() {
    try {
      if (window.speechSynthesis) speechSynthesis.cancel();
    } catch {}
    if (this.audio) this.audio.pause();
    this.audio = null;
    if (S.voice.phase === "speaking") this.setPhase("idle");
  },
};

// ------------------------------------------------------------ trackpad

function inputStateHtml() {
  return S.input.allowed
    ? `<span class="dot live"></span><span>Controlling ${esc(S.pc || "the PC")}</span>`
    : `<span class="dot waiting"></span><span>${esc(S.input.reason || "Control is off")}</span>`;
}

function renderInputState() {
  document.querySelectorAll(".stop-bar .state").forEach((el) => (el.innerHTML = inputStateHtml()));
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

// ------------------------------------------------------------ settings sheet

function openSettings() {
  const sheet = $("#sheet");
  const sw = (key, title, sub) =>
    `<div class="setting"><div class="main"><div>${title}</div><div class="sub">${sub}</div></div><button class="switch${prefs[key] ? " on" : ""}" data-pref="${key}" aria-label="${title}"></button></div>`;
  sheet.innerHTML = `<div class="sheet-body"><div class="grabber"></div>
    <div class="setting"><div class="main"><div>${esc(S.device || "This phone")}</div><div class="sub">Paired with ${esc(S.pc || "your PC")} · ${S.connected ? "connected" : "not connected"}${net.mode === "poll" ? " (compatibility mode)" : ""}</div></div></div>
    <div class="setting"><div class="main"><div>Pointer speed</div><div class="sub">How far the cursor moves</div></div><input type="range" min="0.6" max="3" step="0.1" value="${prefs.speed}" data-speed></div>
    ${sw("natural", "Natural scrolling", "Content follows your fingers")}
    ${sw("pcVoice", "Use the PC's voice", "Replies are read by Windows on the PC and played here")}
    ${sw("handsFree", "Hands-free conversation", "Listens again after each spoken reply")}
    <div class="setting"><div class="main"><div>Trust this PC</div><div class="sub">Removes the browser's warning and makes voice reliable on iPhone. Android: install as a CA certificate. iPhone: install the profile, then Settings › General › About › Certificate Trust Settings.</div>
      <div class="btns"><a class="btn" href="/bhippi-ca.cer" download>Android / other</a><a class="btn" href="/bhippi.mobileconfig">iPhone profile</a></div></div></div>
    <div class="setting"><div class="main"><div>Add to Home Screen</div><div class="sub">Use your browser's menu › Add to Home screen to open Bhippi like an app.</div></div></div>
    <div class="setting"><div class="main"><div class="del">Forget this PC</div><div class="sub">Removes the pairing from this phone. Remove it on the PC too (Settings › Phone).</div></div><button class="btn danger" data-forget>Forget</button></div>
  </div>`;
  sheet.hidden = false;
  sheet.onclick = (e) => {
    if (e.target === sheet) sheet.hidden = true;
  };
  sheet.querySelectorAll("[data-pref]").forEach((b) =>
    b.addEventListener("click", () => {
      prefs[b.dataset.pref] = !prefs[b.dataset.pref];
      savePrefs();
      b.classList.toggle("on", prefs[b.dataset.pref]);
    }),
  );
  sheet.querySelector("[data-speed]").addEventListener("input", (e) => {
    prefs.speed = +e.target.value;
    savePrefs();
  });
  sheet.querySelector("[data-forget]").addEventListener("click", () => {
    if (!confirm("Forget this PC on this phone?")) return;
    sheet.hidden = true;
    forget("This phone forgot the PC. Scan the QR code in Bhippi › Settings › Phone to pair again.");
  });
}

// ------------------------------------------------------------ pairing

function guessName() {
  const ua = navigator.userAgent;
  const browser = /Edg\//.test(ua) ? "Edge" : /CriOS|Chrome\//.test(ua) ? "Chrome" : /Firefox|FxiOS/.test(ua) ? "Firefox" : /Safari/.test(ua) ? "Safari" : "Browser";
  let device = "Phone";
  if (/iPhone/.test(ua)) device = "iPhone";
  else if (/iPad/.test(ua)) device = "iPad";
  else if (/Android/.test(ua)) {
    const m = ua.match(/Android [^;]+; ([^;)]+?)(?: Build|\))/);
    device = m && m[1] && m[1].length < 30 && !/^K$/.test(m[1]) ? m[1].trim() : "Android phone";
  }
  return `${device} · ${browser}`;
}

function showPair(message) {
  $("#tabs").hidden = true;
  $("#top").hidden = true;
  $("#banner").hidden = true;
  const frag = new URLSearchParams(location.hash.replace(/^#/, ""));
  const code = frag.get("pair") || store.get("pairCode", "") || "";
  const fp = frag.get("fp") || "";
  if (frag.get("pair")) {
    store.set("pairCode", code);
    history.replaceState(null, "", "/");
  }
  const fpText = fp ? fp.toUpperCase().match(/.{1,2}/g).join(":") : "";
  const v = $("#view");
  v.innerHTML = `<div class="pair">
    <img class="logo" alt="" src="/icon.svg">
    <h1>Pair with Bhippi</h1>
    <p>${message ? esc(message) : "Use Bhippi on your PC from this phone: your projects and chats, the Orchestrator, a trackpad and a keyboard."}</p>
    <div class="field"><label for="pname">This phone's name</label><input id="pname" value="${esc(guessName())}" maxlength="48"></div>
    <div class="field"${code ? " hidden" : ""}><label for="pcode">Pairing code (shown under the QR code)</label><input id="pcode" class="mono" value="${esc(code)}" autocapitalize="characters" autocomplete="off"></div>
    <button class="btn primary" id="pairBtn">Pair</button>
    <div id="pairState"></div>
    <p class="fine">Your PC will ask you to allow this phone. ${
      fpText ? `Its certificate starts with <span class="mono">${esc(fpText)}</span>; the browser's warning about it is expected the first time.` : ""
    } Only phones on the same Wi-Fi can connect.</p>
  </div>`;
  $("#pairBtn").addEventListener("click", () => pair($("#pname").value, $("#pcode").value));
}

async function pair(name, code) {
  const st = $("#pairState");
  const btn = $("#pairBtn");
  btn.disabled = true;
  st.innerHTML = "";
  try {
    const res = await fetch("/api/pair", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name, code }),
    });
    const body = await res.json();
    if (!res.ok) throw new Error(body.error || "Could not pair.");
    store.set("pc", body.pc);
    st.innerHTML = `<div class="card waiting-card"><div class="spinner"></div><div><div>Allow on ${esc(body.pc)}</div><div class="fine">Bhippi on the PC is asking “Allow ${esc(name)}?”</div></div></div>`;
    for (let i = 0; i < 100; i++) {
      await new Promise((r) => setTimeout(r, 1500));
      const poll = await (await fetch(`/api/pair/${encodeURIComponent(body.request)}`)).json();
      if (poll.state === "approved" && poll.token) {
        S.token = poll.token;
        S.device = poll.device;
        S.pc = poll.pc;
        store.set("token", poll.token);
        store.set("device", poll.device);
        store.set("pc", poll.pc);
        store.del("pairCode");
        buzz(20);
        return start();
      }
      if (poll.state === "denied") throw new Error("The PC said no.");
      if (poll.state === "expired") throw new Error("Nobody answered on the PC in time. Scan the new QR code to try again.");
    }
    throw new Error("Nobody answered on the PC in time.");
  } catch (err) {
    store.del("pairCode");
    st.innerHTML = `<div class="err">${esc(err.message || err)}</div>`;
    btn.disabled = false;
    $("#pcode").closest(".field").hidden = false;
  }
}

// ------------------------------------------------------------ wake lock, start

let lock = null;
async function wakeLock(on) {
  try {
    if (on && !lock && navigator.wakeLock) lock = await navigator.wakeLock.request("screen");
    if (!on && lock) {
      await lock.release();
      lock = null;
    }
  } catch {
    lock = null;
  }
}
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") {
    if (S.route.name === "pad" || S.route.name === "talk" || S.route.name === "keys") wakeLock(true);
    if (S.token && net.mode === "ws" && !net.ws) net.openWs();
  } else {
    pad.release();
  }
});

let started = false;
function start() {
  $("#top").hidden = false;
  $("#tabs").hidden = false;
  if (started) {
    go({ name: "home" });
    net.start();
    return;
  }
  started = true;
  $("#back").addEventListener("click", () => {
    if (S.route.name === "chat" && S.chat) go({ name: "project", id: S.chat.project_id });
    else go({ name: "home" });
  });
  $("#menu").addEventListener("click", openSettings);
  document.querySelectorAll(".tab").forEach((t) =>
    t.addEventListener("click", () => {
      buzz(4);
      go({ name: t.dataset.tab });
    }),
  );
  $("#view").addEventListener(
    "scroll",
    () => $("#top").classList.toggle("scrolled", $("#view").scrollTop > 4),
    { passive: true },
  );
  go(routeFromHash(), false);
  net.start();
  if ("serviceWorker" in navigator && window.isSecureContext) {
    navigator.serviceWorker.register("/sw.js").catch(() => {});
  }
}

if (new URLSearchParams(location.hash.replace(/^#/, "")).get("pair") && !S.token) showPair();
else if (S.token) start();
else showPair();
