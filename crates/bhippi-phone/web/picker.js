// ------------------------------------------------------------ model picker

/// The desktop's model picker as a sheet: the accounts with their usage
/// rings, the models with stars, and the efforts. `data` is what Bhippi sent
/// (see picker.rs); it decides, this only shows and asks.
const picker = {
  /// Chat id → its picker.
  data: new Map(),
  logos: store.get("logos", {}),
  id: null,
  /// The rail: a tile's index, or "stars".
  tab: 0,
  query: "",
  body: null,

  of(id) {
    return this.data.get(id);
  },

  // --- the pill

  /// The chat's name, model or provider changed.
  head(chat) {
    const p = this.of(chat.id);
    if (p && (p.agent !== chat.agent_id || (p.model || null) !== (chat.model || null) || (p.effort || null) !== (chat.effort || null))) this.ask(chat.id);
    this.pill();
  },

  pill() {
    const at = chatView && chatView.composer && chatView.composer.pill;
    const chat = chatView && S.chats.get(chatView.id);
    if (!at || !chat) return;
    const p = this.of(chat.id);
    const tile = p && p.tiles[p.tile];
    const chip = (p && p.chip) || { model: chat.model || chat.agent, effort: null };
    const html = `${tile ? this.mark(tile, 30) : ""}<span class="ell">${esc(chip.model)}${
      chip.unavailable ? " · Unavailable" : chip.effort ? ` <i>${esc(chip.effort)}</i>` : ""}</span>${S.app ? ICON.drop : ""}`;
    if (at.html !== html) at.innerHTML = at.html = html;
    at.hidden = false;
    at.disabled = !S.app;
    at.classList.toggle("off", !!chip.unavailable);
    const ring = tile && tile.ring ? ` · ${tile.ring.hint}` : "";
    at.setAttribute("aria-label", `Model: ${tile ? tile.name + " · " : ""}${chip.model}${chip.effort ? " · " + chip.effort : ""}${ring}`);
  },

  /// A logo in its usage ring, as the desktop's rail draws it.
  mark(tile, size) {
    const logo = tile.logo && this.logos[tile.logo];
    // Without a ring the logo takes its place.
    const side = tile.ring ? 14.6 : 18.4;
    const at = 12 - side / 2;
    const r = side * 0.28;
    const fill = logo ? logo[1] : `hsl(${tile.hue} 32% ${document.documentElement.classList.contains("light") ? 46 : 42}%)`;
    const inner = logo && logo[1] ? side * 0.62 : side;
    const pic = logo
      ? `<image x="${12 - inner / 2}" y="${12 - inner / 2}" width="${inner}" height="${inner}" href="data:image/svg+xml;base64,${btoa(logo[0])}"/>`
      : `<text x="12" y="12" dy=".36em" text-anchor="middle" font-size="${side * 0.46}" font-weight="650" fill="#fff" stroke="none">${esc(tile.letters)}</text>`;
    const ring = tile.ring
      ? `<circle class="track" cx="12" cy="12" r="10"/>${tile.ring.pct > 0 ? `<circle class="full ${tile.ring.level}" cx="12" cy="12" r="10" pathLength="100" stroke-dasharray="${Math.min(100, tile.ring.pct)} 100" transform="rotate(-90 12 12)"/>` : ""}`
      : "";
    return `<svg class="usage${tile.status === "ready" ? "" : " off"}" width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true">${ring}<g class="logo">${
      fill ? `<rect x="${at}" y="${at}" width="${side}" height="${side}" rx="${r}" fill="${fill}" stroke="none"/>` : ""}${pic}</g></svg>`;
  },

  // --- talking to Bhippi

  ask(id) {
    if (S.app) net.send({ t: "picker", chat: id });
  },

  take(m) {
    if (m.picker.logos) {
      Object.assign(this.logos, m.picker.logos);
      store.set("logos", this.logos);
    }
    this.data.set(m.chat, m.picker);
    this.pill();
    if (this.body && this.id === m.chat) this.draw();
  },

  /// The limits moved; asked again if a ring is on screen, not too often.
  stale() {
    clearTimeout(this.later);
    this.later = setTimeout(() => chatView && this.ask(chatView.id), 1500);
  },

  /// The sheet is open without models yet: asked again a few times, then
  /// it says so with a way to try again.
  waitFor(id, since = performance.now()) {
    const list = this.body && this.body.querySelector(".models");
    if (!list) return;
    if (!list.querySelector(".spinner, .load-failed")) list.innerHTML = loading;
    clearTimeout(this.waiting);
    this.waiting = setTimeout(() => {
      if (!this.body || this.id !== id || this.of(id)) return;
      if (performance.now() - since < GIVE_UP_MS) {
        this.ask(id);
        return this.waitFor(id, since);
      }
      list.innerHTML = loadFailed(
        "No models yet",
        S.connected ? "Bhippi didn't send them in time." : "It comes as soon as the PC answers.",
        '<button class="btn primary" data-retry>' + ICON.loop + "<span>Try again</span></button>",
      );
      list.querySelector("[data-retry]").addEventListener("click", (e) => {
        e.stopPropagation();
        list.innerHTML = loading;
        this.ask(id);
        this.waitFor(id);
      });
    }, ASK_AGAIN_MS);
  },

  /// The choice did not work: what Bhippi has is shown again.
  failed(id) {
    if (this.of(id) && !this.retried) {
      this.retried = true;
      setTimeout(() => (this.retried = false), 2000);
      this.ask(id);
    }
  },

  choose(tile, model, effort) {
    const p = this.of(this.id);
    buzz();
    net.send({ t: "choose", chat: this.id, agent: tile.agent, account: tile.account, model, effort });
    // Shown at once; the answer says how it really is.
    const info = this.model(p, tile.agent, model);
    Object.assign(p, { agent: tile.agent, tile: p.tiles.indexOf(tile), model, effort });
    const name = info ? info.name : model || "Default";
    p.chip = { ...p.chip, model: name, effort: effort ? this.level(effort) : null, unavailable: false };
    this.pill();
    this.draw();
  },

  model(p, agent, id) {
    const all = p.models[agent] || [];
    return all.find((m) => (id ? m.id === id : m.default));
  },

  // --- the sheet

  open(id) {
    if (!S.app) return;
    const p = this.of(id);
    this.ask(id);
    this.id = id;
    this.query = "";
    this.tab = p ? this.first(p) : null;
    const typing = document.activeElement;
    if (typing && typing.blur) typing.blur();
    this.body = sheet.show("picker", `
      <div class="rail" role="tablist" aria-label="Accounts"></div>
      <label class="search">${ICON.search}<input type="search" placeholder="Search models" aria-label="Search models" autocapitalize="off" autocomplete="off" autocorrect="off" spellcheck="false" enterkeyhint="search"></label>
      <div class="from"></div>
      <div class="models scroll"></div>
      <div class="efforts"><div class="label"></div><div class="chips"></div></div>
      <div class="note-line"></div>`, () => (this.body = null));
    this.body.querySelector("input").addEventListener("input", (e) => {
      this.query = e.target.value;
      this.draw();
    });
    this.body.addEventListener("click", (e) => this.tapped(e));
    this.draw();
    const on = this.body.querySelector(".tile.on");
    if (on) on.scrollIntoView({ block: "nearest", inline: "center" });
  },

  /// The tile it opens on, as the desktop: the chat's own, or the first that
  /// can be used.
  first(p) {
    const own = p.tiles[p.tile];
    if (own && own.status === "ready") return p.tile;
    const ready = p.tiles.findIndex((t) => t.status === "ready");
    return ready >= 0 ? ready : p.tile || 0;
  },

  /// Whether lists over all providers take this tile's models: an agent with
  /// several accounts gives them once.
  listed(p, ix) {
    const own = p.tiles[p.tile];
    if (own && own.agent === p.tiles[ix].agent) return ix === p.tile;
    return p.tiles.findIndex((t) => t.agent === p.tiles[ix].agent) === ix;
  },

  rows(p) {
    const words = this.query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const stars = this.tab === "stars";
    const out = [];
    const starred = (rows) => [...rows.filter((r) => r.m.favorite), ...rows.filter((r) => !r.m.favorite)];
    if (words.length || stars) {
      p.tiles.forEach((tile, ix) => {
        if (tile.status !== "ready" || !this.listed(p, ix)) return;
        for (const m of p.models[tile.agent] || []) {
          const text = `${m.name} ${m.id}`.toLowerCase();
          if (words.length ? words.every((w) => text.includes(w)) : m.favorite) out.push({ tile, m, from: true });
        }
      });
      const tile = p.tiles[this.tab];
      const rows = starred(out);
      if (words.length && tile && tile.status === "ready" && !(p.models[tile.agent] || []).length) rows.push({ tile, custom: this.query.trim() });
      return rows;
    }
    const tile = p.tiles[this.tab];
    if (!tile || tile.status !== "ready") return out;
    const models = p.models[tile.agent] || [];
    if (!models.length) return [{ tile, standard: true }, { tile, custom: "" }];
    return starred(models.map((m) => ({ tile, m })));
  },

  draw() {
    const p = this.of(this.id);
    const at = (sel) => this.body.querySelector(sel);
    if (!p) {
      this.waitFor(this.id);
      return;
    }
    if (this.tab === null) {
      at(".models").innerHTML = "";
      this.tab = this.first(p);
    }
    const searching = !!this.query.trim();
    const tile = p.tiles[this.tab];
    const stars = { stars: true };
    keyed(at(".rail"), [stars, ...p.tiles], (t) => (t.stars ? "stars" : `${t.agent}/${t.account}`), (t) => {
      const ix = t.stars ? "stars" : p.tiles.indexOf(t);
      const on = !searching && this.tab === ix;
      if (t.stars) return `<button class="tile${on ? " on" : ""}" role="tab" aria-selected="${on}" data-tab="stars" aria-label="Favorites"><span class="face">${ICON.star}</span><span class="pct">Favorites</span></button>`;
      const name = t.label ? `${t.name} · ${t.label}` : t.name;
      const title = t.title || (t.ring ? `${name} · ${t.ring.hint}` : name);
      return `<button class="tile${on ? " on" : ""}" role="tab" aria-selected="${on}" data-tab="${ix}" aria-label="${esc(title)}"><span class="face">${this.mark(t, 46)}${
        t.update ? '<span class="update"></span>' : ""}${t.badge ? `<span class="number">${esc(t.badge)}</span>` : ""}</span><span class="pct${t.ring ? " " + t.ring.level : ""}">${t.ring ? t.ring.pct + "%" : esc(t.name.split(" ")[0])}</span></button>`;
    });
    let from;
    if (searching) from = "<b>Models from all providers</b>";
    else if (!tile) from = "<b>Favorite models</b><span>All providers</span>";
    else {
      const about = tile.ring ? tile.ring.hint : tile.update ? `Update available: ${tile.update}` : "";
      from = `<b>${esc(tile.name)}${tile.label ? ` <i>${esc(tile.label)}</i>` : ""}</b>${about ? `<span>${esc(about)}</span>` : ""}`;
    }
    if (at(".from").html !== from) at(".from").innerHTML = at(".from").html = from;

    const list = at(".models");
    const rows = this.rows(p);
    const own = p.tiles[p.tile];
    if (!rows.length) {
      const why = !searching && tile && tile.status !== "ready"
        ? [tile.title, tile.why]
        : !searching && !tile
          ? ["No favorites yet", "Tap the star beside a model to keep it here."]
          : ["No models found", ""];
      keyed(list, [why], (w) => w[0], (w) => `<div class="empty">${tile && tile.status !== "ready" && !searching ? ICON.warn : ""}<div class="title">${esc(w[0])}</div>${esc(w[1])}</div>`);
    } else
      keyed(list, rows, (r) => (r.m ? `${r.tile.agent}/${r.m.id}` : r.standard ? "default" : "custom"), (r) => {
        const mine = own === r.tile;
        const data = `data-tile="${p.tiles.indexOf(r.tile)}"`;
        if (r.standard) return `<div class="model"><button class="pick" ${data} data-model=""><span class="main"><span class="name">Default</span><span class="meta">${esc(r.tile.name)} picks its own model</span></span>${mine && !p.model ? ICON.check : ""}</button></div>`;
        if (r.custom !== undefined) return `<div class="model"><button class="pick" ${data} data-model="${esc(r.custom)}" data-custom><span class="main"><span class="name">${r.custom ? `Use “${esc(r.custom)}”` : "Use model id…"}</span><span class="meta">${r.custom ? `Custom model id for ${esc(r.tile.name)}` : "Type a model id in the search box"}</span></span>${mine && p.model ? ICON.check : ""}</button></div>`;
        const on = mine && (p.model ? p.model === r.m.id : r.m.default);
        return `<div class="model${on ? " on" : ""}"><button class="pick" ${data} data-model="${esc(r.m.id)}"${on ? ' aria-current="true"' : ""}>
          <span class="main"><span class="name"><span class="ell">${esc(r.m.name)}</span>${r.m.default ? '<span class="tag">default</span>' : ""}</span><span class="meta">${r.from ? esc(r.tile.name) + " · " : ""}${esc(r.m.detail)}</span></span>${on ? ICON.check : ""}</button>
          <button class="fav${r.m.favorite ? " on" : ""}" data-agent="${esc(r.tile.agent)}" data-fav="${esc(r.m.id)}" aria-label="${r.m.favorite ? "Remove from favorites" : "Add to favorites"}" aria-pressed="${r.m.favorite}">${ICON.star}</button></div>`;
      });

    // The efforts of the model the chat has now.
    const now = this.model(p, p.agent, p.model);
    const levels = now && own && own.status === "ready" ? now.efforts : [];
    at(".efforts").hidden = !levels.length;
    if (levels.length) {
      at(".efforts .label").innerHTML = `Effort <i>${esc(now.name)}</i>`;
      keyed(at(".efforts .chips"), ["", ...levels], (l) => l, (l) => {
        const on = (p.effort || "") === l;
        return `<button class="chip${on ? " on" : ""}" data-effort="${esc(l)}" aria-pressed="${on}">${esc(l ? this.level(l) : "Default")}</button>`;
      });
    }
    at(".note-line").textContent = p.note || "";
    at(".note-line").hidden = !p.note;
  },

  level: (l) => l[0].toUpperCase() + l.slice(1),

  tapped(e) {
    const p = this.of(this.id);
    const on = (sel) => e.target.closest(sel);
    let b;
    if (!p) return;
    if ((b = on("[data-tab]"))) {
      buzz(4);
      this.tab = b.dataset.tab === "stars" ? "stars" : +b.dataset.tab;
      this.query = this.body.querySelector("input").value = "";
      this.draw();
      this.body.querySelector(".models").scrollTop = 0;
      const tile = this.body.querySelector(".tile.on");
      if (tile) tile.scrollIntoView({ block: "nearest", inline: "center", behavior: "smooth" });
    } else if ((b = on("[data-fav]"))) {
      buzz(4);
      const m = (p.models[b.dataset.agent] || []).find((m) => m.id === b.dataset.fav);
      m.favorite = !m.favorite;
      net.send({ t: "favorite", agent: b.dataset.agent, model: m.id });
      this.draw();
    } else if ((b = on("[data-model]"))) {
      if (b.dataset.custom !== undefined && !b.dataset.model) return this.body.querySelector("input").focus();
      const tile = p.tiles[+b.dataset.tile];
      const model = b.dataset.model || null;
      const info = model && this.model(p, tile.agent, model);
      // The effort stays when the new model has it too.
      this.choose(tile, model, info && p.effort && info.efforts.includes(p.effort) ? p.effort : null);
    } else if ((b = on("[data-effort]"))) {
      this.choose(p.tiles[p.tile], p.model, b.dataset.effort || null);
    }
  },
};

