// Looks at the phone app in a headless browser at a phone's size, against
// the demo server. Needs Node 22 and Chrome or Edge.
//   node look.mjs perf  <demo.exe>            times opening and streaming a long chat
//   node look.mjs shots <demo.exe> <folder>   pictures of every screen
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";

const [, , mode, exe, folder = "."] = process.argv;
const browser = [
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
].find(existsSync);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const server = spawn(exe, ["0"], { stdio: ["pipe", "pipe", "inherit"] });
const said = {};
const heard = [];
createInterface({ input: server.stdout }).on("line", (line) => {
  const [word, ...rest] = line.split(" ");
  said[word] = rest.join(" ") || true;
  heard.forEach((f) => f());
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

const profile = mkdtempSync(join(tmpdir(), "bhippi-phone-look-"));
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
const size = (width, height, scale = 2) =>
  cdp("Emulation.setDeviceMetricsOverride", {
    width, height, deviceScaleFactor: scale, mobile: true,
    screenOrientation: width > height ? { type: "landscapePrimary", angle: 90 } : { type: "portraitPrimary", angle: 0 },
  });
const shot = async (name) => {
  const { data } = await cdp("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(folder, name + ".png"), Buffer.from(data, "base64"));
  console.log("picture", name);
};
const tap = (selector) =>
  js(`(() => { const e = document.querySelector(${JSON.stringify(selector)}); if (!e) throw new Error("no " + ${JSON.stringify(selector)}); e.click(); })()`);
const touch = (type, points) => cdp("Input.dispatchTouchEvent", { type, touchPoints: points });
const there = (selector) => until(() => js(`!!document.querySelector(${JSON.stringify(selector)})`), selector);

async function open() {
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
    else if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") console.log("PAGE SAYS", JSON.stringify(m.params.args).slice(0, 600));
    else if (m.method === "Security.securityStateChanged") return;
    else if (m.method === "Log.entryAdded" && m.params.entry.level === "error") console.log("PAGE LOG", m.params.entry.text, m.params.entry.url ?? "");
  };
  await new Promise((r) => (ws.onopen = r));
  for (const d of ["Page", "Runtime", "Performance", "Log"]) await cdp(d + ".enable");
  await size(390, 844);
  await cdp("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await until(() => said.PAIR && said.LONG, "the server");
}

async function pair() {
  await cdp("Page.navigate", { url: said.PAIR });
  await there("#pairBtn");
  if (mode === "shots") await shot("01-pair");
  await tap("#pairBtn");
  await there("[data-project]");
}

const metrics = async () => Object.fromEntries((await cdp("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));

async function perf() {
  // About a mid-range phone.
  await cdp("Emulation.setCPUThrottlingRate", { rate: 6 });
  await js(`window.longTasks = []; new PerformanceObserver((l) => longTasks.push(...l.getEntries().map((e) => e.duration))).observe({ entryTypes: ["longtask"] }); 0`);
  const work = async (what, f) => {
    const a = await metrics();
    await js("longTasks.length = 0");
    const t = Date.now();
    await f();
    const ms = Date.now() - t;
    const b = await metrics();
    const d = (k) => Math.round((b[k] - a[k]) * 1000);
    const long = await js("longTasks.map(Math.round)");
    console.log(`${what}: ${ms} ms, page busy ${d("TaskDuration")} ms (script ${d("ScriptDuration")}, layout ${d("LayoutDuration")}, style ${d("RecalcStyleDuration")}), ${long.length} freezes over 50 ms, the longest ${Math.max(0, ...long)} ms`);
  };
  await work("open the long chat", async () => {
    await js(`location.hash = "#/chat/${said.LONG}"`);
    await until(() => js(`document.querySelectorAll(".transcript .msg-user").length > 5`), "the chat");
    await js("new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))");
  });
  console.log("elements in the page:", await js("document.querySelectorAll('*').length"));
  await sleep(1500);
  await work("one streamed turn  ", async () => {
    delete said.STREAMED;
    server.stdin.write("stream\n");
    await until(() => said.STREAMED, "the turn", 60000);
    await sleep(1200);
  });
  console.log("reply shown whole:", await js(`[...document.querySelectorAll(".msg-ai")].pop().textContent.split("some words").length - 1`), "of 585 pieces");
}

try {
  if (mode === "shots") mkdirSync(folder, { recursive: true });
  await open();
  await pair();
  if (mode === "perf") await perf();
  else {
    const { shots } = await import("./shots.mjs");
    await shots({ js, tap, touch, shot, there, until, sleep, size, cdp, said, server });
  }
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
