// The phone app's reliability run: opening the app and chats many times,
// a lost reply, a chat that is gone, the PC out of reach, and a socket that
// died while the phone slept. `node look.mjs reliable <demo.exe> <folder>`.

const median = (v) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)];
const worst = (v) => Math.max(...v);

/// Lets the run take the PC away and kill a socket quietly. Added before
/// the page loads.
export const SOCKETS = `
  const Real = window.WebSocket;
  window.WebSocket = class extends Real {
    constructor(url, p) {
      // The PC is away: nothing listens there.
      super(window.pcDown ? url.replace("/ws", "/no-such-socket") : url, p);
      window.demoSocket = this;
    }
    send(d) {
      if (window.deadSocket !== this) super.send(d);
    }
    set onmessage(f) {
      super.onmessage = (e) => { if (window.deadSocket !== this) f(e); };
    }
  };
  let hidden = false;
  Object.defineProperty(document, "hidden", { get: () => hidden });
  window.setHidden = (on) => { hidden = on; document.dispatchEvent(new Event("visibilitychange")); };
`;

export async function reliable({ js, tap, shot, there, until, sleep, cdp, said }) {
  const loaded = () =>
    js(`(() => { const t = document.querySelector(".transcript"); return !!t && !t.querySelector(".rows .spinner, .load-failed") && !!chatView && !!chatView.chat; })()`);
  const time = async (f) => {
    const t = Date.now();
    await f();
    return Date.now() - t;
  };
  // Each case runs on its own: one that fails is told, and the rest run.
  const failed = [];
  const step = async (name, f) => {
    try {
      await f();
    } catch (e) {
      failed.push(name);
      console.log(`FAILED ${name}: ${e.message}`);
      await js(`window.pcDown = false; window.deadSocket = null; location.hash = "#/"`).catch(() => {});
      await sleep(8000);
    }
  };

  // Opening the app, paired, from nothing to the projects.
  const opens = [];
  for (let n = 0; n < 8; n++) {
    opens.push(await time(async () => {
      await cdp("Page.reload", { ignoreCache: false });
      await sleep(50);
      await there("[data-project]");
    }));
  }
  console.log(`open the app: median ${median(opens)} ms, worst ${worst(opens)} ms (${opens.length} times)`);

  // Every chat of the first project, then all of them again many times.
  // Chats from every project, the long one first.
  const projects = await js(`[...document.querySelectorAll("[data-project]")].map((e) => e.dataset.project)`);
  const ids = [said.LONG];
  for (const project of projects) {
    await js(`location.hash = "#/project/${project}"`);
    await there("[data-chat]");
    for (const id of await js(`[...document.querySelectorAll("[data-chat]")].map((e) => e.dataset.chat)`))
      if (!ids.includes(id) && ids.length < 8) ids.push(id);
  }
  await js(`location.hash = "#/"`);
  await there("[data-project]");
  const cold = [];
  const warm = [];
  let fails = 0;
  for (let round = 0; round < 10; round++) {
    for (const id of ids) {
      const first = round === 0;
      if (first) await js(`S.chats.clear()`);
      await js(`location.hash = "#/"`);
      await there("[data-project]");
      // A thumb taps a few times a second, no faster (the PC turns away
      // more than 40 asks a second).
      await sleep(150);
      const ms = await time(async () => {
        await js(`location.hash = "#/chat/${id}"`);
        await until(loaded, "chat " + id, 15000).catch(() => fails++);
      });
      (first ? cold : warm).push(ms);
    }
  }
  console.log(`open a chat, first time: median ${median(cold)} ms, worst ${worst(cold)} ms (${cold.length} chats)`);
  console.log(`open a chat, again:      median ${median(warm)} ms, worst ${worst(warm)} ms (${warm.length} opens)`);
  console.log(`chats that did not open: ${fails} of ${cold.length + warm.length}`);
  if (fails) failed.push("opening chats");

  await step("scrolling up", async () => {
  // Scrolling up in the long chat reads further back.
  await js(`location.hash = "#/chat/${said.LONG}"`);
  await until(loaded, "the long chat");
  await sleep(1000);
  const before = await js(`chatView.rows.length`);
  // As a thumb does: up to the top, again and again, until more came.
  const scrolled = await time(() =>
    until(async () => {
      await js(`chatView.box.scrollTop = 0; chatView.scrolled()`);
      return (await js(`chatView.rows.length`)) > before + 60;
    }, "earlier rows", 10000),
  );
  const after = await js(`chatView.rows.length`);
  console.log(`earlier rows on scroll: ${before} -> ${after} in ${scrolled} ms`);

  });

  await step("a lost reply", async () => {
  // A reply lost on the way: the chat is asked for again.
  await js(`(() => { const real = onMessage; let drop = true; onMessage = (m) => { if (drop && m.t === "chat") { drop = false; return; } real(m); }; })()`);
  await js(`S.chats.clear(); location.hash = "#/"`);
  await there("[data-project]");
  const lost = await time(async () => {
    await js(`location.hash = "#/chat/${ids[1]}"`);
    await until(loaded, "the chat after a lost reply", 15000);
  });
  console.log(`a lost reply: the chat came after ${lost} ms`);

  });

  await step("a gone chat", async () => {
  // A chat that is gone says so.
  await js(`location.hash = "#/chat/no-such-chat"`);
  await until(() => js(`document.querySelector(".load-failed .title")?.textContent === "This chat is gone"`), "the gone state", 5000);
  await shot("phone-chat-gone");
  console.log("a gone chat: says so, with a way back");

  });

  await step("the PC away", async () => {
  // The PC away: the chat says it cannot reach it, then Try again works.
  await js(`location.hash = "#/"`);
  await there("[data-project]");
  await js(`S.chats.clear(); window.pcDown = true; demoSocket.close()`);
  await until(() => js(`!S.connected`), "the drop");
  await js(`location.hash = "#/chat/${ids[2]}"`);
  const told = await time(() => until(() => js(`!!document.querySelector(".load-failed [data-retry]")`), "the cannot-reach state", 20000));
  await shot("phone-cannot-reach");
  console.log(`the PC away: said so after ${told} ms`);
  await js(`window.pcDown = false`);
  const back = await time(async () => {
    await tap(".load-failed [data-retry]");
    await until(loaded, "the chat after Try again", 15000);
  });
  console.log(`Try again with the PC back: the chat came after ${back} ms`);

  });

  await step("a dead socket after sleep", async () => {
  // The phone slept and the PC with it: the socket is open but dead.
  await js(`location.hash = "#/chat/${ids[3]}"`);
  await until(loaded, "a chat before sleeping", 15000);
  await js(`window.deadSocket = demoSocket; setHidden(true)`);
  await sleep(300);
  const woke = await time(async () => {
    await js(`setHidden(false)`);
    await until(() => js(`demoSocket !== window.deadSocket && demoSocket.readyState === 1 && S.connected`), "a new socket", 20000);
    await until(loaded, "the chat after waking", 15000);
  });
  console.log(`back after sleep with a dead socket: live again after ${woke} ms`);
  });

  await js(`location.hash = "#/chat/${said.LONG}"`);
  await until(loaded, "the long chat");
  await shot("phone-long-chat");
  if (failed.length) throw new Error("failed: " + failed.join(", "));
}
