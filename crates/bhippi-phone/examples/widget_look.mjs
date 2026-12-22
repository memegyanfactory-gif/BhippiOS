// Live chat widgets on the phone (docs/chat-widgets-plan.md), in a headless
// browser at a phone's size against the `widgets` example. Needs Node 22
// and Chrome or Edge.
//   node widget_look.mjs <widgets.exe> <folder>
// Checks the timer counts, Pause goes through the desktop and back, an
// item ticks, a column sorts, and the cards survive a reload; and saves
// pictures. Exits 1 on the first failed check.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";

const [, , exe, folder = "."] = process.argv;
const browser = [
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
].find(existsSync);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const server = spawn(exe, [], { stdio: ["pipe", "pipe", "inherit"] });
const said = {};
createInterface({ input: server.stdout }).on("line", (line) => {
  const [word, ...rest] = line.split(" ");
  said[word] = rest.join(" ") || true;
});
const until = async (f, what, ms = 20000) => {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v) return v;
    if (Date.now() > end) throw new Error("waited for " + what);
    await sleep(25);
  }
};

const profile = mkdtempSync(join(tmpdir(), "bhippi-phone-widgets-"));
const chrome = spawn(
  browser,
  ["--headless=new", "--remote-debugging-port=0", "--ignore-certificate-errors", "--no-first-run", "--hide-scrollbars",
    "--disable-gpu", `--user-data-dir=${profile}`, "about:blank"],
  { stdio: ["ignore", "ignore", "pipe"] },
);
let port;
createInterface({ input: chrome.stderr }).on("line", (l) => {
  const m = l.match(/DevTools listening on ws:\/\/[^:]+:(\d+)/);
  if (m) port = +m[1];
});

let ws;
let id = 0;
const waiting = new Map();
const cdp = (method, params = {}) =>
  new Promise((ok, no) => {
    waiting.set(++id, { ok, no });
    ws.send(JSON.stringify({ id, method, params }));
  });
const js = async (expression) => {
  const r = await cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails.exception?.description ?? r.exceptionDetails));
  return r.result.value;
};
const shot = async (name) => {
  const { data } = await cdp("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(folder, name + ".png"), Buffer.from(data, "base64"));
  console.log("picture", name);
};
const tap = (selector) =>
  js(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) throw new Error("no " + ${JSON.stringify(selector)}); e.click(); })()`);
const there = (selector) => until(() => js(`!!document.querySelector(${JSON.stringify(selector)})`), selector);
const ok = (cond, what) => {
  console.log(cond ? "ok  " : "BAD ", what);
  if (!cond) throw new Error(what);
};
const clock = () => js(`document.querySelector("[data-w-clock]").textContent`);
const read = async () => {
  delete said.TIMER;
  server.stdin.write("read\n");
  return JSON.parse(await until(() => said.TIMER, "the timer's state"));
};

try {
  mkdirSync(folder, { recursive: true });
  await until(() => port, "the browser");
  const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
  ws = new WebSocket(pages.find((p) => p.type === "page").webSocketDebuggerUrl);
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id) {
      const w = waiting.get(m.id);
      waiting.delete(m.id);
      m.error ? w.no(new Error(m.error.message)) : w.ok(m.result);
    } else if (m.method === "Runtime.exceptionThrown") console.log("PAGE ERROR", JSON.stringify(m.params.exceptionDetails).slice(0, 600));
  };
  await new Promise((r) => (ws.onopen = r));
  for (const d of ["Page", "Runtime"]) await cdp(d + ".enable");
  await cdp("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
  await cdp("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await until(() => said.PAIR && said.CHAT, "the server");
  await cdp("Page.navigate", { url: said.PAIR });
  await there("#pairBtn");
  await tap("#pairBtn");
  await there("[data-project]");

  await js(`location.hash = "#/chat/${said.CHAT}"`);
  await there('[data-widget="timer"] [data-w-clock]');
  await js(`document.querySelector('[data-widget="timer"]').scrollIntoView({ block: "start" }); 0`);
  await sleep(600);
  const a = await clock();
  await sleep(1100);
  const b = await clock();
  ok(a !== b, `the timer counts on the phone (${a} → ${b})`);
  await shot("phone-timer-running");

  // Pause: phone → desktop host → chat log → phone.
  await tap('[data-widget="timer"] .w-ctrls .primary');
  await until(() => js(`document.querySelector('[data-widget="timer"] [data-w-clock]').dataset.running === "0"`), "the card to pause");
  const paused = await read();
  ok(paused.running === false, "Pause reached the desktop's store");
  const c = await clock();
  await sleep(600);
  ok((await clock()) === c, `a paused timer stays still (${c})`);
  await shot("phone-timer-paused");

  // Tick an item and sort a column.
  await tap('[data-widget="checklist"] .w-item:nth-of-type(2)');
  await until(() => js(`document.querySelector('[data-widget="checklist"] .w-state').textContent === "2 of 4"`), "the item to tick");
  ok(true, "an item ticks through the desktop");
  await tap('[data-widget="laps"] th:nth-child(2)');
  await until(() => js(`!!document.querySelector('[data-widget="laps"] th.on') && document.querySelector('[data-widget="laps"] td').textContent === "1"`), "ascending sort");
  await tap('[data-widget="laps"] th:nth-child(2)');
  await until(() => js(`document.querySelector('[data-widget="laps"] td').textContent === "3"`), "descending sort");
  ok(true, "a column sorts both ways");
  await js(`document.querySelector('[data-widget="laps"]').scrollIntoView({ block: "start" }); 0`);
  await sleep(300);
  await shot("phone-table-checklist");
  ok(await js("document.documentElement.scrollWidth <= innerWidth"), "nothing sticks out sideways");

  // The cards come back as they were after a reload.
  await cdp("Page.reload");
  await there("[data-project], [data-widget]");
  await js(`location.hash = "#/chat/${said.CHAT}"`);
  await there('[data-widget="timer"] [data-w-clock]');
  ok(await js(`document.querySelector('[data-widget="timer"] [data-w-clock]').dataset.running === "0"`), "the timer is still paused after a reload");
  ok(await js(`document.querySelector('[data-widget="checklist"] .w-state').textContent === "2 of 4"`), "the checklist kept its ticks after a reload");
} catch (e) {
  console.error("FAILED", e);
  process.exitCode = 1;
} finally {
  chrome.kill();
  server.kill();
  await sleep(600);
  try {
    rmSync(profile, { recursive: true, force: true });
  } catch {}
  process.exit();
}
