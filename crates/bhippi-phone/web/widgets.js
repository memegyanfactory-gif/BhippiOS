// ------------------------------------------------------------ live widgets
// Timer, table and checklist cards in a chat (docs/chat-widgets-plan.md).
// A tap sends {t:"widget"} to the desktop, which applies it once for every
// client; the card is drawn again from the row it sends back. A running
// timer counts on locally, only while one is on the page. Styles: widgets.css.


const W_ICON = {
  timer: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="13.5" r="7.5"/><path d="M12 13.5V10M10 2.5h4M18.5 7 20 5.5"/></svg>',
  table: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M3 9h18M3 15h18M9 3v18"/></svg>',
  checklist: '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="m3 6 2 2 3-3M3 16l2 2 3-3M12 7h9M12 17h9"/></svg>',
  play: '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M7 4.5v15l12-7.5z"/></svg>',
  pause: '<svg viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="4" width="4" height="16" rx="1"/><rect x="14" y="4" width="4" height="16" rx="1"/></svg>',
  flag: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M5 21V4M5 4.5h11l-2.5 4 2.5 4H5"/></svg>',
  reset: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 12a8 8 0 1 0 2.3-5.7L4 8.5M4 4v4.5h4.5"/></svg>',
  check: '<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="3"><path d="m5 12 5 5 9-10"/></svg>',
};

const wSeen = new Set();
const wErrors = new Map();
let wTicker = null;

function wClock(ms) {
  const s = Math.floor(ms / 1000);
  const two = (n) => String(n).padStart(2, "0");
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${two(Math.floor(s / 60))}:${two(s % 60)}.${Math.floor((ms % 1000) / 100)}`;
}

function wElapsed(el) {
  const base = +el.dataset.base;
  return el.dataset.running === "1" ? base + Math.max(0, Date.now() - +el.dataset.at) : base;
}

function wTick() {
  const clocks = document.querySelectorAll("[data-w-clock]");
  let running = false;
  clocks.forEach((el) => {
    if (el.dataset.running === "1") running = true;
    el.textContent = wClock(wElapsed(el));
  });
  if (!running && wTicker) {
    clearInterval(wTicker);
    wTicker = null;
  }
}

function wEnsureTicker() {
  if (!wTicker && document.querySelector('[data-w-clock][data-running="1"]')) wTicker = setInterval(wTick, 100);
}

function widgetHtml(it, view) {
  const w = it.widget;
  const enter = wSeen.has(it.id) ? "" : " enter";
  wSeen.add(it.id);
  queueMicrotask(wEnsureTicker);
  const kind = w.kind;
  const title = w.title || kind[0].toUpperCase() + kind.slice(1);
  let state = "";
  let body = "";
  const cmd = (op, extra = {}) => esc(JSON.stringify({ op, ...extra }));
  if (kind === "timer") {
    const on = it.running;
    state = `<span class="w-state${on ? " on" : ""}"><i></i>${on ? "Running" : it.base_ms > 0 ? "Paused" : "Ready"}</span>`;
    const laps = w.laps || [];
    const included = laps.filter((l) => !l.excluded);
    const avg = included.length ? included.reduce((a, l) => a + l.duration_ms, 0) / included.length : null;
    body = `<div class="w-clock" data-w-clock data-base="${it.base_ms}" data-at="${it.at_ms}" data-running="${on ? 1 : 0}">${wClock(it.base_ms)}</div>
      <div class="w-ctrls">
        <button class="primary" data-w-cmd="${cmd(on ? "stop" : "start")}" aria-label="${on ? "Pause" : "Start"}">${on ? W_ICON.pause : W_ICON.play}${on ? "Pause" : "Start"}</button>
        <button data-w-cmd="${cmd("lap")}" ${on ? "" : "disabled"} aria-label="Lap">${W_ICON.flag}Lap</button>
        <button data-w-cmd="${cmd("reset")}" ${it.base_ms > 0 || on ? "" : "disabled"} aria-label="Reset">${W_ICON.reset}Reset</button>
      </div>${laps.length ? `<div class="w-rows">${laps.map((l, i) => [i, l]).slice(-8).reverse().map(([i, l]) =>
        `<div class="w-pair${l.excluded ? " out" : ""}"><span>Lap ${i + 1}</span><span>${wClock(l.duration_ms)}</span></div>`).join("")}${
        avg != null ? `<div class="w-pair"><span>Average</span><span>${wClock(Math.round(avg))}</span></div>` : ""}</div>` : ""}`;
  } else if (kind === "table") {
    const sort = w.sort || null;
    state = `<span class="w-state">${w.rows.length} rows</span>`;
    body = `<div class="w-scroll"><table class="w-table"><tr>${w.columns.map((c, i) => {
      const on = sort && sort[0] === i;
      return `<th class="${on ? "on" : ""}" data-w-cmd="${cmd("sort", { column: i, descending: on ? !sort[1] : false })}">${esc(c)}${on ? (sort[1] ? " ↓" : " ↑") : ""}</th>`;
    }).join("")}</tr>${w.rows.map((r) => `<tr>${r.cells.map((v, c) =>
      `<td data-w-cell data-row="${r.id}" data-col="${c}">${esc(v)}</td>`).join("")}</tr>`).join("")}</table></div>
      <div class="w-add"><input data-w-add="add_row" placeholder="Add a row: values separated by commas" enterkeyhint="done"></div>`;
  } else {
    const done = w.items.filter((i) => i.done).length;
    state = `<span class="w-state">${done} of ${w.items.length}</span>`;
    body = `<progress class="w-bar" max="${Math.max(1, w.items.length)}" value="${done}"></progress>${w.items.map((i) =>
      `<button class="w-item${i.done ? " done" : ""}" data-w-cmd="${cmd("set_done", { item: i.id, done: !i.done })}" aria-pressed="${i.done}"><span class="w-box">${i.done ? W_ICON.check : ""}</span><span>${esc(i.text)}</span></button>`).join("")}
      <div class="w-add"><input data-w-add="add_item" placeholder="Add an item" enterkeyhint="done"></div>`;
  }
  const err = wErrors.get(it.id);
  return `<div class="card wcard${enter}" data-widget="${esc(it.id)}" data-rev="${it.revision}" data-chat="${esc(view.id)}">
    <div class="w-head"><span class="w-glyph">${W_ICON[kind] || ""}</span><span class="w-title">${esc(title)}</span>${state}</div>${body}${
    err ? `<div class="w-err">${esc(err)}</div>` : ""}</div>`;
}

function wSend(card, command) {
  wErrors.delete(card.dataset.widget);
  card.querySelector(".w-err")?.remove();
  buzz();
  net.send({ t: "widget", chat: card.dataset.chat, id: card.dataset.widget, revision: +card.dataset.rev, command });
}

/// The desktop refused a tap: the card says why.
function widgetError(m) {
  wErrors.set(m.id, m.msg);
  const card = document.querySelector(`[data-widget="${CSS.escape(m.id)}"]`);
  if (card && !card.querySelector(".w-err")) card.insertAdjacentHTML("beforeend", `<div class="w-err">${esc(m.msg)}</div>`);
}

document.addEventListener("click", (e) => {
  const b = e.target.closest("[data-w-cmd]");
  if (b && !b.disabled) return wSend(b.closest("[data-widget]"), JSON.parse(b.dataset.wCmd));
  const cell = e.target.closest("[data-w-cell]");
  if (cell && !cell.querySelector("input")) {
    const input = document.createElement("input");
    input.value = cell.textContent;
    input.enterKeyHint = "done";
    input.dataset.wEdit = "";
    cell.replaceChildren(input);
    input.focus();
  }
});

document.addEventListener("keydown", (e) => {
  if (e.key !== "Enter" && e.key !== "Escape") return;
  const input = e.target.closest?.("[data-w-edit], [data-w-add]");
  if (!input) return;
  e.preventDefault();
  if (e.key === "Escape") return input.blur();
  const card = input.closest("[data-widget]");
  const text = input.value.trim();
  if (input.dataset.wAdd === "add_row") text && wSend(card, { op: "add_row", cells: text.split(",").map((c) => c.trim()) });
  else if (input.dataset.wAdd === "add_item") text && wSend(card, { op: "add_item", text });
  else {
    const cell = input.closest("[data-w-cell]");
    wSend(card, { op: "edit_cell", row: +cell.dataset.row, column: +cell.dataset.col, value: input.value });
  }
  input.value = "";
  input.blur();
});
