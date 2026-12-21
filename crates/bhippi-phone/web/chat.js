// ------------------------------------------------------------ a chat

/// The chat on screen (also the Orchestrator's, under Talk).
let chatView = null;
const outbox = new Map();
let requestNumber = 0;

function delivery(id, request, state) {
  const pending = outbox.get(id) || [];
  const w = request == null ? pending.find(w => !w.failed && !w.accepted) : pending.find(w => w.request === request);
  if (!w) return;
  clearTimeout(w.timer);
  w.accepted = state === "accepted";
  w.rejected = state === "rejected";
  w.failed = !w.accepted;
  w.el.classList.toggle("failed", w.failed);
  w.el.disabled = !w.failed;
  w.el.lastElementChild.textContent = w.accepted ? "Received by desktop" :
    state === "rejected" ? "Not sent · tap to edit" : "Delivery unknown · check chat before retrying";
  if (w.accepted && chatView?.id === id) chatView.settle();
}

function keepChat(chat) {
  S.chats.delete(chat.id);
  S.chats.set(chat.id, chat);
  if (S.chats.size > 8) S.chats.delete(S.chats.keys().next().value);
}

function stepLine(s, view) {
  const counts =
    s.added != null || s.removed != null
      ? ` <span class="add">+${s.added ?? 0}</span> <span class="del">−${s.removed ?? 0}</span>`
      : "";
  const dot = s.state === "running" ? '<span class="dot running"></span>' : s.state === "failed" ? '<span class="dot error"></span>' : "";
  const open = s.out && view.outputs.has(s.id);
  const text = view.outputs.get(s.id);
  return `<div class="step${open ? " open" : ""}"><${s.out ? `button data-out="${esc(s.id)}"` : "div"} class="line">${dot}<span>${esc(s.verb)}${
    s.subject ? ` <code>${esc(s.subject)}</code>` : ""
  }${counts}</span>${s.out ? ICON.drop : ""}</${s.out ? "button" : "div"}>${open ? `<div class="out">${text == null ? "…" : esc(text)}</div>` : ""}</div>`;
}

function itemHtml(it, view) {
  const ask = (attr, title, body, pending) => `<div class="card ask" ${attr}>
      <div class="ask-title"><span class="dot ${pending ? "waiting" : "done"}"></span>${title}</div>${body}</div>`;
  const state = (text) => `<div class="state">${esc(text[0].toUpperCase() + text.slice(1))}</div>`;
  const pending = it.state === "pending";
  switch (it.k) {
    case "user":
      return `<div class="msg-user"><div class="bubble">${esc(it.text)}</div>${
        it.files.length ? `<div class="files">${esc(it.files.join(", "))}</div>` : ""
      }</div>`;
    case "assistant":
      // Blocks of HTML from the desktop's own markdown parser (on the PC).
      return `<div class="msg-ai md">${(it.blocks || []).join("")}</div>`;
    case "steps":
      return `<div class="steps${it.steps ? " open" : ""}"><button class="steps-head" aria-expanded="${!!it.steps}">${ICON.chevS}${
        it.running ? '<span class="dot running"></span>' : ""
      }<span>${it.line || esc(it.summary || "Worked")}</span></button>${
        it.steps ? `<div class="steps-list">${it.steps.map((s) => stepLine(s, view)).join("")}</div>` : ""
      }</div>`;
    case "approval":
      return ask(`data-approval="${esc(it.id)}"`, esc(it.title || "Allow this?"), (it.detail ? `<pre>${esc(it.detail)}</pre>` : "") + (pending
        ? `<div class="btns"><button class="btn primary" data-decision="allow">Allow</button><button class="btn" data-decision="always">Always</button><button class="btn danger" data-decision="deny">Deny</button></div>`
        : state(it.state)), pending);
    case "question": {
      const qs = it.questions.map((q, qi) => `<div class="q" data-q="${qi}">
          ${q.header ? `<div class="fine">${esc(q.header)}</div>` : ""}<div>${esc(q.question)}</div>
          ${pending ? `<div class="chips">${q.options.map((o) =>
            `<button class="chip" data-opt="${esc(o.label)}" data-multi="${q.multi ? 1 : 0}">${esc(o.label)}${o.description ? `<small>${esc(o.description)}</small>` : ""}</button>`).join("")}</div>${
            q.other || !q.options.length ? `<div class="field"><input placeholder="Your answer" data-other></div>` : ""}` : ""}</div>`).join("");
      return ask(`data-question="${esc(it.id)}"`, `${esc(view.chat.agent)} asks`, qs + (pending
        ? `<div class="btns"><button class="btn primary" data-submit>Submit</button><button class="btn" data-skip>Skip</button></div>`
        : state(it.state)), pending);
    }
    case "plan_review":
      return ask(`data-plan="${esc(it.id)}"`, "Plan ready", `<div class="md">${(it.plan || []).join("")}</div>` + (pending
        ? `<div class="field"><input placeholder="What to change (optional)" data-feedback></div>
           <div class="btns"><button class="btn primary" data-choice="approve" data-mode="auto">Go ahead</button><button class="btn" data-choice="approve" data-mode="ask">Ask before edits</button><button class="btn" data-choice="keep">Keep planning</button></div>`
        : state(it.state)), pending);
    case "plan": {
      // The desktop's task card (bhippi-ui plan_card.rs): header with
      // "2 of 4 done", a thin progress bar, a mark per task.
      const total = it.entries.length;
      const done = it.entries.filter((e) => e.status === "completed").length;
      const fill = total ? done / total : 0;
      const spinning = view.chat && view.chat.status === "running";
      const popped = view.popped || new Set();
      const added = view.added || new Set();
      const mark = (e) =>
        e.status === "completed"
          ? `<span class="mark done${popped.has(e.text) ? " pop" : ""}">${ICON.check}</span>`
          : e.status === "in_progress"
            ? `<span class="mark spin${spinning ? " on" : ""}" role="img" aria-label="In progress"></span>`
            : `<span class="mark todo" role="img" aria-label="To do">${ICON.dashed}</span>`;
      return `<div class="card tasks${view.tasksFolded ? " folded" : ""}">
        <button class="tasks-head" aria-expanded="${!view.tasksFolded}">${ICON.tasks}<span class="tasks-title">Tasks</span><span class="fine">${esc(it.done || `${done} of ${total} done`)}</span>${ICON.chevS}</button>
        <div class="bar"><i class="${fill >= 1 ? "full" : ""}" data-fill="${(fill * 100).toFixed(1)}"></i></div>
        <ul class="task-list">${it.entries.map((e) => `<li class="${e.status}${added.has(e.text) ? " new" : ""}">${mark(e)}<span>${esc(e.text)}</span></li>`).join("")}</ul></div>`;
    }
    case "widget":
      return widgetHtml(it, view);
    case "error":
      return `<div class="err">${esc(it.text)}</div>`;
    default:
      return `<div class="note">${esc(it.text)}</div>`;
  }
}

class ChatView {
  constructor(id, box) {
    this.id = id;
    this.box = box;
    this.chat = null;
    this.rows = [];
    this.outputs = new Map();
    this.waiting = outbox.get(id) || [];
    this.stick = true;
    this.asked = false;
    box.innerHTML = `<div class="older" hidden><span class="spinner small"></span></div><div class="rows"></div><div class="unsent"></div><div class="working" hidden role="status"><span class="activity-mark" aria-hidden="true"><i></i><i></i><i></i></span><span class="ell"></span></div>`;
    [this.top, this.list, this.unsent, this.live] = box.children;
    this.unsent.append(...this.waiting.map(w => w.el));
    this.jump = fragment(`<button class="jump" aria-label="Newest" hidden>${ICON.down}</button>`);
    box.after(this.jump);
    this.jump.addEventListener("click", () => {
      this.stick = true;
      box.scrollTo({ top: box.scrollHeight, behavior: "smooth" });
    });
    box.addEventListener("scroll", () => this.scrolled(), { passive: true });
    box.addEventListener("click", (e) => this.tapped(e));
    // The keyboard and the composer change the room there is.
    this.sizes = new ResizeObserver(() => this.stick && this.toEnd());
    this.sizes.observe(box);
  }

  close() {
    this.sizes.disconnect();
  }

  scrolled() {
    const { scrollTop, scrollHeight, clientHeight } = this.box;
    const left = scrollHeight - scrollTop - clientHeight;
    this.stick = left < 60;
    this.jump.hidden = left < 400;
    $("#top").classList.toggle("scrolled", scrollTop > 4);
    // Asked and nothing came (a lost message): ask again after a while.
    const asked = this.asked && performance.now() - this.asked < 3000;
    if (scrollTop < 500 && this.chat && this.chat.more && !asked) {
      this.asked = performance.now();
      net.send({ t: "older", chat: this.id });
    }
  }

  toEnd() {
    this.box.scrollTop = this.box.scrollHeight;
  }

  /// Changes the rows and stays at the end if that is where the user is.
  drawn(change) {
    change();
    if (this.stick) this.toEnd();
  }

  row(key, item) {
    const el = fragment(itemHtml(item, this));
    const row = { key, item, el };
    el.row = row;
    // Inline styles are refused by the page's policy: widths are set here.
    for (const bar of el.querySelectorAll("[data-fill]")) bar.style.width = `${bar.dataset.fill}%`;
    return row;
  }

  show(chat) {
    const first = !this.chat;
    const old = new Map(this.rows.map((r) => [r.key, r]));
    this.drawn(() => {
      this.rows = chat.items.map(({ key, ...item }) => {
        const was = old.get(key);
        return was && JSON.stringify(was.item) === JSON.stringify(item) ? was : this.row(key, item);
      });
      this.list.replaceChildren(...this.rows.map((r) => r.el));
      this.head(chat);
      this.settle();
    });
    if (first) this.toEnd();
  }

  head(head) {
    const { items: _, ...rest } = head;
    this.chat = rest;
    this.top.hidden = !head.more;
    this.keep();
    const running = head.status === "running";
    this.live.hidden = !running;
    this.live.classList.toggle("reasoning", !!head.thinking);
    if (running) this.live.lastElementChild.textContent = head.activity || "Working…";
    this.empty();
    renderHeader();
    if (this.onHead) this.onHead(this.chat);
  }

  /// What is shown now is shown first the next time.
  keep() {
    const view = this;
    keepChat({
      ...this.chat,
      get items() {
        return view.rows.map((r) => ({ key: r.key, ...r.item }));
      },
    });
  }

  empty() {
    const none = !this.rows.length && !this.waiting.length && this.chat.status !== "running";
    if (none && !this.blank) {
      this.blank = fragment(
        this.chat.orchestrator
          ? `<div class="empty"><div class="title">Talk to the Orchestrator</div>It runs your projects: ask what is running, start work, or check a chat. Tap the mic and speak, or type below.</div>`
          : `<div class="empty"><div class="title">${esc(this.chat.name)}</div>Send a message to start.</div>`,
      );
      this.list.before(this.blank);
    } else if (!none && this.blank) {
      this.blank.remove();
      this.blank = null;
    }
  }

  patch(m) {
    if (!this.chat) return;
    const byKey = (key) => this.rows.findIndex((r) => r.key === key);
    this.drawn(() => {
      for (const op of m.ops || []) {
        if (op.o === "blocks") {
          // A streaming reply: the blocks from `from` on are new; the ones
          // before it stay as they are on screen.
          const row = this.rows[byKey(op.key)];
          if (!row) continue;
          const had = row.item.blocks.length;
          row.item.blocks.splice(op.from, Infinity, ...op.blocks);
          row.item.done = op.done;
          const kids = row.el.children;
          while (kids.length > op.from) kids[kids.length - 1].remove();
          op.blocks.forEach((html, i) => {
            const el = fragment(html);
            if (op.from + i >= had) el.classList.add("fresh");
            row.el.append(el);
          });
        } else if (op.o === "set") {
          const ix = byKey(op.key);
          if (ix < 0) continue;
          const old = this.rows[ix];
          if (op.item.k === "plan" && old.item.k === "plan") {
            // Tasks just finished pop in, and the bar slides from where it was.
            const was = new Set(old.item.entries.filter((e) => e.status === "completed").map((e) => e.text));
            this.popped = new Set(op.item.entries.filter((e) => e.status === "completed" && !was.has(e.text)).map((e) => e.text));
            const known = new Set(old.item.entries.map((e) => e.text));
            this.added = new Set(op.item.entries.filter((e) => !known.has(e.text)).map((e) => e.text));
          }
          this.rows[ix] = this.row(op.key, op.item);
          this.popped = this.added = null;
          const bar = old.el.querySelector(".bar i");
          const next = this.rows[ix].el.querySelector(".bar i");
          if (bar && next && bar.style.width !== next.style.width) {
            const to = next.style.width;
            next.style.width = bar.style.width;
            requestAnimationFrame(() => requestAnimationFrame(() => (next.style.width = to)));
          }
          old.el.replaceWith(this.rows[ix].el);
        } else if (op.o === "cut") {
          const items = op.items.map(({ key, ...item }) => this.row(key, item));
          const gone = this.rows.splice(op.at, op.del, ...items);
          const before = (this.rows[op.at + items.length] || {}).el || null;
          const earlier = !op.at && !op.del && before;
          const height = earlier ? this.box.scrollHeight : 0;
          const top = this.box.scrollTop;
          gone.forEach((r) => r.el.remove());
          const all = document.createDocumentFragment();
          items.forEach((r) => all.append(r.el));
          this.list.insertBefore(all, before);
          // Earlier rows go above what the user reads, which stays put.
          if (earlier) this.box.scrollTop = top + this.box.scrollHeight - height;
        }
      }
      if (m.head) this.head(m.head);
      this.settle();
      this.empty();
    });
    // Any answer may be the one to the ask for earlier rows.
    this.asked = false;
  }

  /// A message of this phone, shown until Bhippi has it in the chat.
  sent(text, request) {
    const el = fragment(`<button disabled class="msg-user waiting"><div class="bubble">${esc(text)}</div><div class="files" role="status">Sending…</div></button>`);
    const before = new Set(this.rows.filter(r => r.item.k === "user").map(r => r.key));
    const w = { text, el, request, before };
    this.waiting.push(w);
    outbox.set(this.id, this.waiting);
    const id=this.id;
    w.timer=setTimeout(() => delivery(id,request,"unknown"),15000);
    this.unsent.append(el);
    this.stick = true;
    if (this.chat) this.empty();
    this.toEnd();
  }

  settle() {
    if (!this.waiting.length) return;
    const said = this.rows.filter(r => r.item.k === "user");
    for (const w of [...this.waiting]) {
      if (w.rejected) continue;
      const row = said.find(r => !w.before.has(r.key) && r.item.text.trim() === w.text);
      if (!row) continue;
      for (const other of this.waiting) other.before.add(row.key);
      clearTimeout(w.timer);
      w.el.remove();
      this.waiting.splice(this.waiting.indexOf(w),1);
    }
    if (!this.waiting.length) outbox.delete(this.id);
  }

  output(step, text) {
    if (!this.outputs.has(step)) return;
    this.outputs.set(step, text || "Nothing printed.");
    const line = this.list.querySelector(`[data-out="${CSS.escape(step)}"]`);
    if (line) this.redraw(line.closest(".steps").row);
  }

  redraw(row) {
    const fresh = this.row(row.key, row.item);
    this.rows[this.rows.indexOf(row)] = fresh;
    row.el.replaceWith(fresh.el);
  }

  tapped(e) {
    const on = (sel) => e.target.closest(sel);
    const sent = (card) => (card.querySelector(".btns").innerHTML = '<span class="state">Sent</span>');
    let b;
    if ((b = on(".tasks-head"))) {
      this.tasksFolded = !this.tasksFolded;
      for (const card of this.list.querySelectorAll(".tasks")) {
        card.classList.toggle("folded", this.tasksFolded);
        card.querySelector(".tasks-head").setAttribute("aria-expanded", !this.tasksFolded);
      }
      return;
    }
    if ((b = on(".code .copy"))) {
      copyText(b.closest(".code").querySelector("code").textContent).then((ok) => {
        b.textContent = ok ? "Copied" : "Could not copy";
        b.classList.toggle("done", ok);
        setTimeout(() => ((b.textContent = "Copy"), b.classList.remove("done")), 1400);
      });
      return;
    }
    if ((b = on(".steps-head"))) {
      const row = b.parentElement.row;
      const open = !row.item.steps;
      b.parentElement.classList.toggle("open", open);
      net.send({ t: "unfold", chat: this.id, key: row.key, on: open });
    } else if ((b = on("[data-out]"))) {
      const step = b.dataset.out;
      const row = b.closest(".steps").row;
      if (this.outputs.has(step)) this.outputs.delete(step);
      else {
        this.outputs.set(step, null);
        net.send({ t: "output", chat: this.id, step });
      }
      this.redraw(row);
    } else if ((b = on("[data-decision]"))) {
      const card = b.closest("[data-approval]");
      buzz();
      net.send({ t: "approve", chat: this.id, id: card.dataset.approval, decision: b.dataset.decision });
      sent(card);
    } else if ((b = on("[data-opt]"))) {
      if (b.dataset.multi !== "1") b.parentElement.querySelectorAll(".chip").forEach((o) => o !== b && o.classList.remove("on"));
      b.classList.toggle("on");
    } else if ((b = on("[data-submit], [data-skip]"))) {
      const card = b.closest("[data-question]");
      buzz();
      const answers = b.dataset.skip !== undefined ? null : [...card.querySelectorAll(".q")].map((q) => {
        const other = q.querySelector("[data-other]");
        return {
          selected: [...q.querySelectorAll(".chip.on")].map((c) => c.dataset.opt),
          ...(other && other.value.trim() ? { other: other.value.trim() } : {}),
        };
      });
      net.send({ t: "answer", chat: this.id, id: card.dataset.question, answers });
      sent(card);
    } else if ((b = on("[data-choice]"))) {
      const card = b.closest("[data-plan]");
      const feedback = card.querySelector("[data-feedback]");
      buzz();
      net.send({ t: "plan", chat: this.id, id: card.dataset.plan, choice: b.dataset.choice, mode: b.dataset.mode, feedback: feedback ? feedback.value : "" });
      sent(card);
    } else if ((b = on(".msg-user.failed"))) {
      const ix = this.waiting.findIndex((w) => w.el === b);
      if (ix < 0) return;
      if (!this.composer || drafts.get(this.id)) return toast("Finish your current draft first");
      const [w] = this.waiting.splice(ix, 1);
      clearTimeout(w.timer);
      if (!this.waiting.length) outbox.delete(this.id);
      w.el.remove();
      if (this.composer) this.composer.put(w.text);
    }
  }
}

/// What was typed in a chat and not sent yet.
const drafts = new Map();

function autosize(ta) {
  ta.style.height = "auto";
  ta.style.height = Math.min(140, ta.scrollHeight) + "px";
}

/// The message box with the model pill. `say(text)` sends.
function composer(box, id, placeholder, say) {
  box.innerHTML = `<div class="box"><textarea rows="1" placeholder="${esc(placeholder)}" aria-label="${esc(placeholder)}"></textarea>
    <div class="tools"><button class="pill" hidden></button><button class="send" aria-label="Send">${ICON.send}</button></div></div>`;
  const ta = box.querySelector("textarea");
  const btn = box.querySelector(".send");
  let shape = "";
  let lastSend = -Infinity;
  const me = {
    id,
    pill: box.querySelector(".pill"),
    update() {
      const chat = S.chats.get(me.id);
      const running = chat && chat.status === "running";
      const next = ta.value.trim() ? "ready" : running ? "stop" : "";
      if (next === shape) return;
      shape = next;
      btn.className = "send " + next;
      btn.innerHTML = next === "stop" ? ICON.stop : ICON.send;
      btn.setAttribute("aria-label", next === "stop" ? "Stop" : "Send");
    },
    put(text) {
      ta.value = text;
      changed();
      ta.focus();
    },
  };
  const changed = () => {
    if (me.id) drafts.set(me.id, ta.value);
    autosize(ta);
    me.update();
  };
  ta.addEventListener("input", changed);
  ta.addEventListener("keydown", e => {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing || e.keyCode === 229) return;
    e.preventDefault();
    if (!e.repeat && ta.value.trim()) btn.click();
  });
  // The tap must not take the focus, or the keyboard closes and the page jumps.
  btn.addEventListener("mousedown", (e) => e.preventDefault());
  btn.addEventListener("click", () => {
    const text = ta.value.trim();
    if (!text) {
      if (shape !== "stop" || performance.now()-lastSend < 450) return;
      buzz(12);
      return net.send({ t: "stop", chat: me.id });
    }
    if (!S.connected || (net.mode === "ws" ? net.ws?.readyState !== 1 : !net.sid)) {
      toast("Reconnecting · your draft is saved");
      return;
    }
    if (say(text) === false) return;
    lastSend = performance.now();
    buzz();
    ta.value = "";
    changed();
  });
  me.pill.addEventListener("click", () => picker.open(me.id));
  if (drafts.get(id)) {
    ta.value = drafts.get(id);
    requestAnimationFrame(() => autosize(ta));
  }
  me.update();
  return me;
}

function renderChat() {
  const id = S.route.id;
  const v = $("#view");
  v.innerHTML = `<div class="chat"><div class="transcript"></div><div class="composer"></div></div>`;
  const known = S.chats.get(id);
  const view = (chatView = new ChatView(id, v.querySelector(".transcript")));
  view.composer = composer(v.querySelector(".composer"), id, "Message", (text) => {
    if (!view.chat) { toast("Wait for this chat to load"); return false; }
    const request=++requestNumber;
    try { net.send({ t: "send", chat: id, text, request }); }
    catch { toast("Could not send · your draft is saved"); return false; }
    view.sent(text, request);
  });
  view.onHead = (chat) => {
    view.composer.update();
    picker.head(chat);
  };
  if (known) view.show({ ...known, items: known.items });
  else {
    view.list.innerHTML = loading;
    stillWaiting(`chat:${id}`, view.list, () => view.chat, () => net.send({ t: "chat", id }));
  }
  picker.pill();
}


/// Puts `text` on the phone's clipboard; false when the browser refuses.
async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = Object.assign(document.createElement("textarea"), { value: text });
    area.style.cssText = "position:fixed;opacity:0";
    document.body.append(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  }
}
