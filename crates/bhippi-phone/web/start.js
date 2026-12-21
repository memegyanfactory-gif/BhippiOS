// ------------------------------------------------------------ settings sheet

function openSettings() {
  const sw = (key, title, sub) =>
    `<div class="setting"><div class="main"><div>${title}</div><div class="sub">${sub}</div></div><button class="switch${prefs[key] ? " on" : ""}" data-pref="${key}" aria-label="${title}"></button></div>`;
  const body = sheet.show("settings", `<div class="sheet-title">Settings</div><div class="scroll">
    <div class="setting"><div class="main"><div>${esc(S.device || "This phone")}</div><div class="sub">Paired with ${esc(S.pc || "your PC")} · ${S.connected ? "connected" : "not connected"}${net.mode === "poll" ? " (compatibility mode)" : ""}</div></div></div>
    <div class="setting"><div class="main"><div>Pointer speed</div><div class="sub">How far the cursor moves</div></div><input type="range" min="0.6" max="3" step="0.1" value="${prefs.speed}" data-speed></div>
    ${sw("natural", "Natural scrolling", "Content follows your fingers")}
    ${sw("pcVoice", "Use the PC's voice", "Replies are read by Windows on the PC and played here")}
    ${sw("handsFree", "Hands-free conversation", "Listens again after each spoken reply")}
    <div class="setting"><div class="main"><div>Trust this PC</div><div class="sub">Removes the browser's warning and makes voice reliable on iPhone. Android: install as a CA certificate. iPhone: install the profile, then Settings › General › About › Certificate Trust Settings.</div>
      <div class="btns"><a class="btn" href="/bhippi-ca.cer" download>Android / other</a><a class="btn" href="/bhippi.mobileconfig">iPhone profile</a></div></div></div>
    <div class="setting"><div class="main"><div>Add to Home Screen</div><div class="sub">Use your browser's menu › Add to Home screen to open Bhippi like an app.</div></div></div>
    <div class="setting"><div class="main"><div class="del">Forget this PC</div><div class="sub">Removes the pairing from this phone. Remove it on the PC too (Settings › Phone).</div></div><button class="btn danger" data-forget>Forget</button></div>
  </div>`);
  body.querySelectorAll("[data-pref]").forEach((b) =>
    b.addEventListener("click", () => {
      prefs[b.dataset.pref] = !prefs[b.dataset.pref];
      savePrefs();
      b.classList.toggle("on", prefs[b.dataset.pref]);
    }),
  );
  body.querySelector("[data-speed]").addEventListener("input", (e) => {
    prefs.speed = +e.target.value;
    savePrefs();
  });
  body.querySelector("[data-forget]").addEventListener("click", () => {
    if (!confirm("Forget this PC on this phone?")) return;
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
    <p>${message ? esc(message) : "Use Bhippi on your PC from this phone: your projects and chats, the Orchestrator, the 3D viewport, a trackpad and a keyboard."}</p>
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
    st.innerHTML = `<div class="card waiting-card"><div class="spinner"></div><div><div class="strong">Allow on ${esc(body.pc)}</div><div class="fine">Bhippi on the PC is asking “Allow ${esc(name)}?”</div></div></div>`;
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
    if (on && !lock && navigator.wakeLock) {
      lock = await navigator.wakeLock.request("screen");
      lock.addEventListener("release", () => (lock = null));
    }
    if (!on && lock) await lock.release();
  } catch {
    lock = null;
  }
}

// In the background Bhippi sends nothing; back in front the screen is asked
// for again, which brings whatever changed.
document.addEventListener("visibilitychange", () => {
  if (!S.token) return;
  if (document.hidden) {
    clearTimeout(net.watchdog);
    net.watchdog=null;
    pad.release();
    viewport.still();
    net.send({ t: "hidden", on: true });
    return;
  }
  back();
});

/// Back in front (or out of the browser's page cache): a socket that lived
/// through the PC sleeping or the phone changing networks may be dead
/// without knowing it, so a pong is asked for at once and soon.
function back() {
  wakeLock(AWAKE.has(S.route.name));
  if (net.mode === "ws" && !net.ws) {
    net.retry = 0;
    return net.openWs();
  }
  net.send({ t: "hidden", on: false });
  if (net.mode === "poll") net.now();
  else net.probe(3500);
  askScreen();
}

window.addEventListener("pageshow", (e) => {
  if (e.persisted && S.token && !document.hidden) back();
});
// The network came back: do not wait out the back-off.
window.addEventListener("online", () => net.now());

let started = false;
function start() {
  $("#top").hidden = false;
  $("#tabs").hidden = false;
  if (!started) {
    started = true;
    $("#back").addEventListener("click", () => {
      const chat = S.route.name === "chat" && S.chats.get(S.route.id);
      go(chat ? { name: "project", id: chat.project_id } : { name: "home" });
    });
    $("#menu").addEventListener("click", openSettings);
    $("#tabs").addEventListener("click", (e) => {
      const t = e.target.closest(".tab");
      if (!t) return;
      buzz(4);
      if (S.route.name !== t.dataset.tab) go({ name: t.dataset.tab });
    });
    $("#view").addEventListener("scroll", () => $("#top").classList.toggle("scrolled", $("#view").scrollTop > 4), { passive: true });
    go(routeFromHash(), false);
  } else go({ name: "home" });
  net.start();
  if ("serviceWorker" in navigator && window.isSecureContext) {
    navigator.serviceWorker.register("/sw.js").catch(() => {});
  }
}

if (new URLSearchParams(location.hash.replace(/^#/, "")).get("pair") && !S.token) showPair();
else if (S.token) start();
else showPair();
