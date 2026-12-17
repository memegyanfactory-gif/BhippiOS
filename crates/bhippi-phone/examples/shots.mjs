// The pictures of every screen for look.mjs.
export async function shots({ js, tap, touch, shot, there, until, sleep, size, said, server }) {
  const go = (hash) => js(`(location.hash = ${JSON.stringify(hash)}, 0)`);
  const text = (sel) => js(`document.querySelector(${JSON.stringify(sel)})?.textContent ?? ""`);
  const same = (a, b, what) => {
    console.log(a === b ? "ok  " : "BAD ", what, a === b ? "" : `(${JSON.stringify(a)}, not ${JSON.stringify(b)})`);
    if (a !== b) process.exitCode = 1;
  };
  const drag = async (from, to, steps = 12) => {
    await touch("touchStart", from);
    for (let i = 1; i <= steps; i++) {
      await touch("touchMove", from.map((p, n) => ({ x: p.x + ((to[n].x - p.x) * i) / steps, y: p.y + ((to[n].y - p.y) * i) / steps, id: p.id })));
      await sleep(25);
    }
    await touch("touchEnd", []);
  };
  // Nothing sticks out sideways and what is tapped is large enough.
  const fits = async (what) => {
    same(await js("document.documentElement.scrollWidth <= innerWidth && document.querySelector('#view').scrollWidth <= innerWidth"), true, `${what}: nothing sticks out`);
    const small = await js(`[...document.querySelectorAll("button,a.btn,input,textarea")].filter((e) => e.checkVisibility() && !e.closest(".pad")).map((e) => { const r = e.getBoundingClientRect(); const x = getComputedStyle(e, "::after").inset, y = getComputedStyle(e, "::before").inset; const more = Math.max(0, ...[x, y].map((v) => -parseFloat(v) || 0)); return [e.className || e.tagName, Math.round(r.width + 2 * more), Math.round(r.height + 2 * more)]; }).filter(([, w, h]) => w < 40 || h < 40).map(String).filter((v, i, a) => a.indexOf(v) === i)`);
    if (small.length) console.log("small", what, JSON.stringify(small));
  };

  await sleep(400);
  await fits("home");
  await shot("02-home");
  await tap("[data-project]");
  await there("[data-chat]");
  await sleep(300);
  await fits("project");
  await shot("03-project");

  await go(`#/chat/${said.LONG}`);
  await there(".pill .usage");
  await sleep(500);
  await fits("chat");
  await shot("04-chat");
  const rows = await js("chatView.rows.length");
  await js("document.querySelector('.transcript').scrollTop = 300; 0");
  await until(() => js(`chatView.rows.length > ${rows}`), "earlier rows");
  same(await js("document.querySelector('.transcript').scrollTop > 1000"), true, "earlier rows do not move what is read");
  await js("document.querySelector('.transcript').scrollTop = document.querySelector('.transcript').scrollHeight; 0");
  await tap(".rows .steps:last-of-type .steps-head, .rows > .steps .steps-head");
  await there(".steps-list");
  await js("[...document.querySelectorAll('.steps-head')].pop().click()");
  await sleep(200);
  await js("[...document.querySelectorAll('[data-out]')].pop().click()");
  await until(async () => (await text(".out")).length > 10, "a step's output");
  await js("[...document.querySelectorAll('.steps')].pop().scrollIntoView(); 0");
  await sleep(200);
  await shot("05-steps");

  // The model picker.
  await tap(".pill");
  await there(".rail .tile.on");
  await sleep(450);
  await fits("picker");
  await shot("06-picker");
  await tap('.tile[data-tab="2"]');
  await sleep(400);
  await shot("07-picker-codex");
  await tap('.tile[data-tab="stars"]');
  await sleep(300);
  await shot("08-picker-favorites");
  await js(`(() => { const i = document.querySelector(".search input"); i.value = "little"; i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await sleep(200);
  await shot("09-picker-search");
  await tap('.tile[data-tab="1"]');
  await sleep(200);
  await tap('[data-model="middle"]');
  await until(() => js(`picker.of(chatView.id).agent === "claude" && picker.of(chatView.id).tile === 1 && picker.of(chatView.id).chip.effort === "High"`), "the choice");
  await sleep(300);
  await shot("10-picker-chosen");
  await tap('[data-effort="low"]');
  await until(() => js(`document.querySelector(".pill").textContent.includes("Low")`), "the effort");
  // Pulled down by its head it closes.
  const y = await js("document.querySelector('.grabber').getBoundingClientRect().y");
  await drag([{ x: 195, y, id: 1 }], [{ x: 195, y: y + 420, id: 1 }]);
  await until(() => js("document.querySelector('#sheet').hidden"), "the sheet to close");
  same(await js("location.hash"), `#/chat/${said.LONG}`, "the chat is still there");

  // A turn while it is watched.
  delete said.STREAMED;
  server.stdin.write("stream\n");
  await sleep(1400);
  await shot("11-working");
  await until(() => said.STREAMED, "the turn");
  await sleep(500);
  same(await js(`[...document.querySelectorAll(".msg-ai")].pop().textContent.split("some words").length - 1`), 585, "the whole reply arrived");

  await go("#/");
  await there("[data-project]");
  await js(`[...document.querySelectorAll("[data-project]")].find((b) => b.textContent.includes("Atlas")).click()`);
  await there("[data-chat]");
  await js(`[...document.querySelectorAll("[data-chat]")].find((b) => b.textContent.includes("HTTP client")).click()`);
  await there("[data-decision]");
  await sleep(300);
  await fits("approval");
  await shot("12-approval");

  await tap('[data-tab="talk"]');
  await there(".talk .msg-ai");
  await there(".talk .pill .usage");
  await sleep(300);
  await fits("talk");
  await shot("13-talk");

  // The viewport.
  await tap('[data-tab="viewport"]');
  await until(() => js("viewport.has"), "a picture");
  await sleep(600);
  await fits("viewport");
  await shot("14-viewport");
  const turn = () => js(`(() => { const c = document.querySelector("canvas"); const d = c.getContext("2d").getImageData(0, c.height / 2, c.width, 1).data; let h = 0; for (const v of d) h = (h * 31 + v) | 0; return h; })()`);
  let was = await turn();
  const mid = await js("(() => { const r = document.querySelector('.stage').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()");
  await drag([{ x: mid.x - 60, y: mid.y, id: 1 }], [{ x: mid.x + 60, y: mid.y + 10, id: 1 }]);
  await sleep(500);
  same((await turn()) !== was, true, "one finger turns the view");
  was = await turn();
  await drag([{ x: mid.x - 40, y: mid.y, id: 1 }, { x: mid.x + 40, y: mid.y, id: 2 }], [{ x: mid.x - 70, y: mid.y, id: 1 }, { x: mid.x + 70, y: mid.y, id: 2 }]);
  await sleep(500);
  same((await turn()) !== was, true, "two fingers zoom");
  await touch("touchStart", [{ x: mid.x, y: mid.y, id: 1 }]);
  await touch("touchEnd", []);
  await until(async () => (await text(".picked")).includes("Crate_01"), "the selection");
  await tap('[data-a="play"]');
  await until(() => js(`viewport.state.run === "playing"`), "playing");
  const n = await js("(window.drawn = 0, window.draw0 = net.send, net.send = function (m) { if (m.t === 'view_ack') drawn++; return draw0.call(net, m); }, 0)");
  await sleep(3000);
  console.log("pictures a second while playing:", ((await js("drawn")) / 3).toFixed(1), "size", await js("[document.querySelector('canvas').width, document.querySelector('canvas').height].join('x')"));
  await shot("15-viewport-playing");
  await js("viewport.fill(true)");
  await sleep(700);
  await shot("16-viewport-full-upright");
  await size(844, 390);
  await sleep(700);
  await shot("17-viewport-full-landscape");
  await js("viewport.fill(false)");
  await sleep(500);
  await shot("18-viewport-landscape");
  await size(390, 844);
  await tap('[data-a="stop"]');
  await sleep(300);

  await tap('[data-tab="pad"]');
  await sleep(300);
  await fits("trackpad");
  await shot("19-trackpad");
  await tap('[data-tab="keys"]');
  await sleep(300);
  await fits("keyboard");
  await shot("20-keyboard");
  await tap("#menu");
  await sleep(450);
  await fits("settings");
  await shot("21-settings");
  await js("history.back()");
  await until(() => js("document.querySelector('#sheet').hidden"), "Back closes the sheet");
  same(await js("S.route.name"), "keys", "Back closed only the sheet");

  // The desktop turned light.
  server.stdin.write("light\n");
  await until(() => js("document.documentElement.classList.contains('light')"), "the light colours");
  await tap('[data-tab="home"]');
  await there("[data-project]");
  await sleep(300);
  await shot("22-light-home");
  await go(`#/chat/${said.LONG}`);
  await there(".pill .usage");
  await sleep(500);
  await shot("23-light-chat");
  await tap(".pill");
  await there(".rail .tile.on");
  await sleep(450);
  await shot("24-light-picker");
  await js("sheet.close()");
  await sleep(400);
  await tap('[data-tab="viewport"]');
  await until(() => js("viewport.has"), "a picture");
  await sleep(600);
  await shot("25-light-viewport");
  await js(`viewport.onState({ run: "none", name: "", message: null, selected: null })`);
  await sleep(200);
  await shot("26-light-viewport-no-game");

  // Where a WebSocket cannot open (an iPhone that does not trust the PC yet).
  await js(`(() => { net.ws.onclose = null; net.ws.close(); net.ws = null; net.mode = "poll"; setConnected(false); net.poll(); })()`);
  await until(() => js("S.connected"), "long polling");
  await js("S.home = null; 0");
  await tap('[data-tab="home"]');
  await there("[data-project]");
  await tap('[data-tab="viewport"]');
  await until(() => js("viewport.has"), "a picture over long polling");
  await go(`#/chat/${said.LONG}`);
  await there(".pill .usage");
  const asked = Date.now();
  await js("S.chats.clear(); go({ name: 'home' }); 0");
  await go(`#/chat/${said.LONG}`);
  await there(".transcript .msg-user");
  console.log("a chat over long polling opens in", Date.now() - asked, "ms");
  await js("net.mode = 'ws'; S.connected = true; net.ws = null; setConnected(false); 0");
  await sleep(1200);
  await shot("27-light-no-connection");
}
