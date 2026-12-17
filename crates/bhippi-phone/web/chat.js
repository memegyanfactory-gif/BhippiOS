// ------------------------------------------------------------ a chat

/// The chat on screen (also the Orchestrator's, under Talk).
let chatView = null;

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
      return '<div class="msg-ai md"></div>';
    case "steps":
      return `<div class="steps${it.steps ? " open" : ""}"><button class="steps-head" aria-expanded="${!!it.steps}">${ICON.chevS}${
        it.running ? '<span class="dot running"></span>' : ""
      }<span>${esc(it.summary || "Worked")}${it.failed ? ` <span class="del">· ${it.failed} failed</span>` : ""}</span></button>${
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
      return ask(`data-plan="${esc(it.id)}"`, "Plan ready", `<div class="md">${md(it.plan)}</div>` + (pending
        ? `<div class="field"><input placeholder="What to change (optional)" data-feedback></div>
           <div class="btns"><button class="btn primary" data-choice="approve" data-mode="auto">Go ahead</button><button class="btn" data-choice="approve" data-mode="ask">Ask before edits</button><button class="btn" data-choice="keep">Keep planning</button></div>`
        : state(it.state)), pending);
    case "plan": {
      const done = it.entries.filter((e) => e.status === "completed").length;
      return `<div class="card ask"><div class="ask-title">Tasks<span class="fine">${done} of ${it.entries.length}</span></div><ul class="plan-list">${it.entries
        .map((e) => `<li class="${e.status}"><span class="check"></span><span>${esc(e.text)}</span></li>`).join("")}</ul></div>`;
    }
    case "error":
      return `<div class="err">${esc(it.text)}</div>`;
    default:
      return `<div class="note">${esc(it.text)}</div>`;
  }
}

/// A reply's text as it grows: the paragraphs that are complete stay as they
/// are, only the last one is drawn again.
class Prose {
  constructor(el) {
    this.el = el;
    this.text = "";
    this.reset();
  }

  reset() {
    this.settled = 0;
    this.nodes = 0;
    this.el.replaceChildren();
  }

  set(text) {
    if (!text.startsWith(this.text)) this.reset();
    this.text = text;
    // The last empty line outside a code block.
    let cut = this.settled;
    let code = false;
    let at = this.settled;
    while (at < text.length) {
      const end = text.indexOf("\n", at);
      if (end < 0) break;
      const line = text.slice(at, end);
      if (line.startsWith("```")) code = !code;
      else if (!code && !line.trim() && text[end + 1] !== ">") cut = end + 1;
      at = end + 1;
    }
    while (this.el.childNodes.length > this.nodes) this.el.lastChild.remove();
    if (cut > this.settled) {
      this.el.insertAdjacentHTML("beforeend", md(text.slice(this.settled, cut)));
      this.settled = cut;
      this.nodes = this.el.childNodes.length;
    }
    this.el.insertAdjacentHTML("beforeend", md(text.slice(cut)));
  }
}

class ChatView {
  constructor(id, box) {
    this.id = id;
    this.box = box;
    this.chat = null;
    this.rows = [];
    this.outputs = new Map();
    this.texts = new Set();
    this.waiting = [];
    this.stick = true;
    this.asked = false;
    box.innerHTML = `<div class="older" hidden><span class="spinner small"></span></div><div class="rows"></div><div class="unsent"></div><div class="working" hidden><span class="dot running"></span><span class="ell"></span></div>`;
    [this.top, this.list, this.unsent, this.live] = box.children;
    this.jump = fragment(`<button class="jump" aria-label="Newest" hidden>${ICON.down}</button>`);
    box.after(this.jump);
    this.jump.addEventListener("click", () => {
      this.stick = true;
      box.scrollTo({ top: box.scrollHeight, behavior: "smooth" });
    });
    box.addEventListener("scroll", () => this.scrolled(), { passive: true });
    box.addEventListener("click", (e) => this.tapped(e));
    this.drawTexts = onFrame(() => this.drawn(() => {
      for (const row of this.texts) row.prose.set(row.item.text);
      this.texts.clear();
    }));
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
    if (scrollTop < 500 && this.chat && this.chat.more && !this.asked) {
      this.asked = true;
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
    if (item.k === "assistant") {
      row.prose = new Prose(el);
      row.prose.set(item.text);
    }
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
        if (op.o === "add") {
          const row = this.rows[byKey(op.key)];
          if (!row) continue;
          row.item.text += op.text;
          row.item.done = op.done;
          this.texts.add(row);
          this.drawTexts();
        } else if (op.o === "set") {
          const ix = byKey(op.key);
          if (ix < 0) continue;
          const old = this.rows[ix];
          if (old.prose && op.item.k === "assistant") {
            old.item = op.item;
            old.prose.set(op.item.text);
            continue;
          }
          this.rows[ix] = this.row(op.key, op.item);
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
    if (m.head || (m.ops || []).some((o) => o.o === "cut" && !o.at)) this.asked = false;
  }

  /// A message of this phone, shown until Bhippi has it in the chat.
  sent(text) {
    const el = fragment(`<button class="msg-user waiting"><div class="bubble">${esc(text)}</div></button>`);
    this.waiting.push({ text, el });
    this.unsent.append(el);
    this.stick = true;
    this.empty();
    this.toEnd();
  }

  settle() {
    if (!this.waiting.length) return;
    const said = new Set(this.rows.slice(-12).filter((r) => r.item.k === "user").map((r) => r.item.text.trim()));
    this.waiting = this.waiting.filter((w) => {
      if (!said.has(w.text.trim())) return true;
      w.el.remove();
      return false;
    });
  }

  notSent() {
    const last = this.waiting[this.waiting.length - 1];
    if (!last) return;
    last.failed = true;
    last.el.classList.add("failed");
    last.el.append(fragment('<div class="files">Not sent · tap to edit</div>'));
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
      const [w] = this.waiting.splice(ix, 1);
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
      autosize(ta);
      me.update();
      ta.focus();
    },
  };
  const changed = () => {
    if (me.id) drafts.set(me.id, ta.value);
    autosize(ta);
    me.update();
  };
  ta.addEventListener("input", changed);
  // The tap must not take the focus, or the keyboard closes and the page jumps.
  btn.addEventListener("pointerdown", (e) => e.preventDefault());
  btn.addEventListener("click", () => {
    const text = ta.value.trim();
    if (!text) {
      if (shape !== "stop") return;
      buzz(12);
      return net.send({ t: "stop", chat: me.id });
    }
    buzz();
    ta.value = "";
    changed();
    say(text);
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
    net.send({ t: "send", chat: id, text });
    view.sent(text);
  });
  view.onHead = (chat) => {
    view.composer.update();
    picker.head(chat);
  };
  if (known) view.show({ ...known, items: known.items });
  else view.list.innerHTML = loading;
  picker.pill();
}

