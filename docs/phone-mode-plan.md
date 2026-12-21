# Phone mode — plan

Written 2026-11-28. Goal (the user's words, shortened): *a phone mode in Settings: scan a QR
code and control Bhippi from the phone on the same Wi-Fi. It remembers the phone. Trackpad
and keyboard for the PC, talk to the Orchestrator like ChatGPT voice, see every project, its
chats and what the AI is doing in each, chat normally. Minimal, professional, nice.*

No app store, no internet relay: Bhippi itself serves a small web app (a PWA) to the phone's
browser over the local network.

## 1. Architecture

```
 phone browser (PWA)                         Bhippi (Windows, one process)
 ┌────────────────────┐   HTTPS + WSS    ┌──────────────────────────────────────────┐
 │ index.html/app.js  │ ───────────────► │ bhippi-phone server (std threads, rustls)│
 │ Home · Project ·   │   LAN only       │  ├─ static assets (embedded in the exe)  │
 │ Chat · Orchestrator│                  │  ├─ pairing (codes, device tokens)       │
 │ Trackpad · Keyboard│ ◄─────────────── │  ├─ sessions (one per phone connection)  │
 └────────────────────┘  JSON messages   │  ├─ CoreHost: ChatHub + store (+ voice)  │
                                         │  └─ InputSink: SendInput (bhippi-computer)│
                                         │ app (GPUI): Settings › Phone, QR, the    │
                                         │ "Allow <device>?" card, title-bar pill   │
                                         └──────────────────────────────────────────┘
```

- **New crate `crates/bhippi-phone`** (no GPUI): TLS identity, LAN addresses, pairing and
  device store, the HTTP/WebSocket server, the JSON API, the phone's view models (built from
  the same `bhippi_ui::Transcript`, `steps::step_label` and `activity::summarize` the desktop
  uses, so labels match), voice glue and input mapping. The phone web app lives in
  `crates/bhippi-phone/web/` and is embedded with `include_bytes!`/`include_str!`.
- **Server stack: plain `std::net` threads + `rustls` (ring) + `tungstenite`**, the same
  pieces Bhippi already builds (the MCP server is hand-rolled HTTP on threads; voice already
  uses rustls+ring and tungstenite for Deepgram). No tokio/hyper/axum: nothing new to build on
  MSVC, small binary growth. One thread per connection; WebSocket connections poll with a
  short read timeout so one thread can both read the phone and push events.
- **Certificates: `rcgen`** (ring backend, default features), **QR: `qrcode`** (no image
  feature; the matrix is painted by GPUI), **interfaces: `if-addrs`**.
- **App wiring**: the workspace forwards every `CoreUpdate` (and hub notices) to the phone
  server through a tap channel; the server tells the app what to show through a `PhoneEvent`
  channel (pairing requests, connections, input activity). The app owns the server's life:
  on when Settings › Phone › "Phone mode" is on, never in the smoke run except the
  `settings-phone` demo, which binds loopback only.

## 2. Pairing

1. Settings › Phone › **Phone mode** on → the server starts and Bhippi shows a **QR code**:
   `https://<lan-ip>:<port>/#pair=<code>&fp=<cert fingerprint prefix>`.
2. The **pairing code** is 10 characters from an unambiguous alphabet (≈50 bits), one use,
   valid 10 minutes, burned after 5 wrong tries; a new one is made after each pairing or
   expiry. The page also shows the code and address for typing by hand.
3. The phone opens the page (one-time certificate step, §3), the user names the phone
   (prefilled "Pixel 8 · Chrome" from the user agent) and taps Pair → `POST /api/pair`.
4. The PC shows **"Allow ‹name› from 192.168.1.23 to control Bhippi?"** (Allow / Deny) over
   the app window and in Settings › Phone. Nothing is granted until Allow. Requests time out
   after 2 minutes.
5. Allowed → the phone receives a **device token** (32 random bytes, base64url) once and keeps
   it in `localStorage`. Bhippi stores only **SHA-256(token)** with the device id, name, paired
   time, last seen time and last address (setting `phone.devices`, JSON). Token checks hash the
   presented token and compare in constant time.
6. **Remembered**: next time the phone just opens the bookmark / home-screen icon and connects.
   Settings › Phone lists paired phones with **Remove** (revokes at once: its live
   connections are closed with `bye`).

## 3. Transport security (TLS) — decision

Phone browsers allow the **microphone only in a secure context** (HTTPS), and the PWA needs
HTTPS too. Options considered:

| Option | Works offline/LAN | Mic | Warnings | Notes |
|---|---|---|---|---|
| Plain HTTP | yes | **no** | none | ruled out (no mic, no PWA, tokens in clear) |
| Self-signed leaf, user taps "Proceed" | yes | yes on Android Chrome (secure context with an accepted exception); iOS Safari page yes, WebSocket historically flaky | one-time interstitial per browser | simplest; no service worker in Chrome while the cert is untrusted |
| **Per-install local CA (name-constrained) + leaf; optional "trust this PC" install** | yes | yes | one-time interstitial, or none once the CA is installed | the CA can only vouch for private IPs and `.local`; iPhone gets a clean path |
| Public domain with a shipped wildcard cert (`*.local-ip`-style) | needs DNS | yes | none | shipping a private key of a public cert = anyone can MITM; violates CA rules. Rejected |
| Per-user public certs via our own ACME service (Plex `plex.direct` style) | needs internet + a server | yes | none | out of scope (no backend) |
| Chrome flag "treat insecure origin as secure" | yes | yes | none | not a product UX |

**Picked: a per-install local CA plus a leaf certificate, with an optional trust step.**

- On first use Bhippi makes an ECDSA P-256 **CA** ("Bhippi OS local CA (‹PC name›)", 10 years)
  with **X.509 name constraints**: permitted IP subtrees 10.0.0.0/8, 172.16.0.0/12,
  192.168.0.0/16, 169.254.0.0/16 and the DNS subtree `local`. Even if its key leaked it could
  not vouch for any public site. The CA key stays in `%APPDATA%\BhippiOS\phone\` (user-only
  ACL by virtue of the profile folder) and never leaves the PC.
- A **leaf** (serverAuth EKU, SANs = the current private IPs + `‹pc›.local`, 397 days, the
  Apple limit for user-trusted roots is 825) is signed by it and re-made when the LAN
  addresses change or it nears expiry. The TLS chain served is leaf + CA.
- **Quick path (default)**: the phone shows the browser's "not private" page once; the user
  taps *Advanced → Proceed*. The QR carries the leaf's SHA-256 fingerprint prefix and the
  pairing screen shows it, so a careful user can compare it with the browser's certificate
  viewer. The PC's approval card shows the phone's IP, which exposes a relaying attacker.
- **Trusted path (recommended on iPhone, optional elsewhere)**: the phone app's Settings has
  **Trust this PC**: it downloads `bhippi-ca.cer` (Android: Settings › Security › Install a CA
  certificate; iOS: install the profile, then General › About › Certificate Trust Settings).
  After that there are no warnings, the WebSocket is reliable on iOS and the service worker
  (offline shell) works.
- **Fallback transport**: if the WebSocket cannot be opened (iOS with an untrusted cert),
  the phone falls back to HTTPS long-polling (`POST /api/sync`) with the same messages.
- Trade-off accepted: the very first visit on the quick path is trust-on-first-use. A LAN
  attacker who answers instead of Bhippi before pairing could relay; the Allow card's IP and
  the fingerprint are the checks, and installing the CA removes the window entirely.

## 4. LAN binding and the firewall

- Bhippi lists interfaces (`if-addrs`) and keeps **private IPv4 only** (RFC 1918 and
  link-local 169.254/16); loopback only for tests and the smoke demo; every public, CGNAT
  (100.64/10), multicast or IPv6 global address is refused. It binds **each private address
  separately** (never `0.0.0.0`), on port 47820 by default (Settings › Phone › Port; the next
  free one if taken). The QR uses the address on the default route (found with a UDP
  "connect" that sends nothing).
- Every accepted connection is checked again: a peer that is not private/loopback is dropped.
- **Windows Firewall**: the first non-loopback listen makes Windows ask once ("Allow Bhippi
  OS on private networks"). Bhippi never adds rules itself (that needs admin, and the user
  should decide). Settings › Phone says before turning on: *Windows will ask once; allow on
  Private networks only*, and how to fix a denied prompt (Windows Security › Firewall ›
  Allow an app). A network marked **Public** will block phones; the page says so.

## 5. API surface (JSON messages, WebSocket `/ws` or `POST /api/sync`)

HTTP: `GET /` and the assets (no auth, nothing secret), `GET /manifest.webmanifest`,
`GET /bhippi-ca.cer`, `POST /api/pair` `{code, name}` → `{request}`, `GET /api/pair/<request>`
→ `{state: pending|approved|denied|expired, token?, device?}`, `POST /api/sync` (bearer token;
messages in, events out, 20 s long-poll).

WebSocket: the first message is `{t:"hello", token}`; anything else first closes it.

Phone → PC (`t` field):
- views: `home`, `project {id}`, `chat {id, limit?}` (also subscribes to its live text),
  `unsubscribe`;
- chat: `send {chat, text}`, `stop {chat}`, `approve {chat, id, decision}`,
  `answer {chat, id, answers|null}`, `plan {chat, id, choice, mode?, feedback?}`;
- Orchestrator: `orch {text}` (ensures the run like the bubble), `orch_open`;
- voice: `voice_start {target: "orch"|chat id, conversation}`, `voice_chunk {pcm}` (base64
  16 kHz mono s16le, ~100 ms each), `voice_end`, `voice_cancel`, `tts {text}`;
- input: `move {dx,dy}`, `click {b,n}`, `down {b}`, `up {b}`, `scroll {dx,dy}`,
  `text {s}`, `key {k}` ("ctrl+c", "alt+tab", "enter"), `input_stop`;
- `ping`.

PC → phone: `home`, `project`, `chat` (view models), `dirty {chats, home}` (throttled; the
phone re-asks for what it shows), `delta {chat, id, text}` (streamed reply text for the open
chat), voice `voice {phase}`, `heard {text, interim}`, `final {text}`, `speak {text, wav?}`,
`input {allowed, reason}`, `error {msg}`, `bye {reason}`, `pong`.

The view models: Home = projects (avatar colour, name, chats running / waiting / total, the
latest activity line) plus the Orchestrator's state; Project = chats as a tree (sub-chats
under parents) with status (`running/queued/waiting/error/done/idle` → the desktop's dot
colours), title or planet name, agent, model, activity line; Chat = items folded with
`bhippi_ui::Transcript` (user, assistant markdown, step groups with the desktop's labels and
summary line, approvals, questions, plan reviews, task lists, errors, notes), the live
activity line, status, and whether it can be stopped.

## 6. Voice

- **In**: the phone records with `getUserMedia` → an AudioWorklet (ScriptProcessor
  fallback) → 16 kHz mono PCM16 chunks over the socket. A small energy VAD on the phone ends
  the turn after the user's pause setting (Settings › Voice, default 1.6 s), or the user taps.
  Bhippi runs the chunks through **its own STT** (`bhippi_voice::stt::create` with the user's
  engine: Deepgram live streaming when a key is saved → live captions; local Whisper or
  Windows otherwise → "Transcribing…" then the text). Audio is kept in memory only.
- The wake phrase is optional: a transcript starting with the wake word ("Hey Chamunda …")
  has it stripped; the stop phrase ("Chamunda stop") ends the conversation.
- **Out**: when the Orchestrator's reply finishes, Bhippi picks the spoken line exactly as the
  bubble does (`bhippi_protocol::spoken::spoken_plan`; a long reply without one gets the
  first-sentence fallback + "I've put the details in the chat") and sends `speak {text}`.
  The phone speaks it with its own `speechSynthesis` (instant, phone speaker); the phone's
  setting "Use the PC's voice" asks for `wav` instead (Windows synthesis, sent as base64).
- **Conversation mode** (like ChatGPT voice): big talk button → listening → thinking →
  speaking → listening again, until tap ✕, the stop phrase or 12 s of silence. Live captions
  of both sides.

## 7. Trackpad and keyboard

- Phone: one-finger move → `move` (pointer acceleration on the phone, sent at most every
  16 ms, deltas summed); tap → left click; two-finger tap → right click; two-finger drag →
  `scroll` (pixel deltas, Bhippi turns 1 px into 2 wheel units and sends whole units, so
  scrolling is smooth); double-tap-and-hold or the **Drag lock** button → `down`/`up`;
  left/right buttons under the pad.
- Keyboard screen: a text box (Send types it, or "type as I go"), special keys Enter, Esc,
  Tab, Backspace, arrows, Home/End, PgUp/PgDn, and modifier toggles Ctrl/Alt/Shift/Win that
  combine with the next key (Ctrl+C, Alt+Tab, Win+D …).
- PC: `bhippi-phone::input` maps messages to actions (pure, tested), and a sink runs them via
  `bhippi-computer::control` (new: relative move, button down/up at the pointer, wheel at the
  pointer). Key combos reuse `bhippi_computer::keys::parse`, which already refuses
  Ctrl+Alt+Del and Win+L. Text is capped at 2,000 characters a message.

## 8. Safety

- Only paired devices get past `hello`; unpaired pages see the pairing screen only.
- **Visible indicator**: the title bar shows a green-dot pill "Phone connected" while any
  phone is connected, and "Phone · controlling mouse" with **Stop** while it sent input in the
  last 3 s. Stop pauses phone input for every phone until the user presses Allow again in the
  pill or Settings. The phone has its own Stop (releases held buttons/modifiers, stops input).
- "Let phones control the mouse and keyboard" (Settings › Phone, on by default) switches input
  off entirely; chats and voice still work.
- **Rate limits**: pairing 5 tries a minute per address and 5 wrong codes per code; API
  messages 40/s (burst 80) per connection; input 300/s per connection; messages over 256 KB
  are refused.
- **Locked PC / secure desktop**: before input Bhippi checks the input desktop
  (`OpenInputDesktop` name must be `Default`); on the lock screen, UAC or Ctrl+Alt+Del input is
  refused and the phone says "The PC is locked". SendInput cannot reach elevated windows; that
  error is shown as is.
- Held mouse buttons and modifier keys are released when a phone disconnects, stops or is
  removed.
- No tokens or codes in logs; the log says "phone paired: ‹name›" only.

## 9. The phone app

Vanilla JS (one `app.js`, one `app.css`, `index.html`), no build chain. Mobile-first, dark,
Bhippi's greys (`#0E0E10` background, `#161618` cards, `#F5F5F7` text), the toxic-green
accent `#3BE47A` only on live dots, the talk button's ring and primary actions. Screens:

1. **Pair** (first run): what to do, the device name, Pair, waiting for the PC.
2. **Home**: the PC's name and connection, an Orchestrator card, projects with running and
   waiting counts.
3. **Project**: its chats with live status dots, sub-chats indented, the activity line.
4. **Chat**: the transcript with the desktop's step labels and summary lines, approvals,
   questions and plan cards with their buttons, a composer, Stop while running.
5. **Orchestrator**: its chat plus a big talk button, live captions, spoken replies.
6. **Trackpad** and 7. **Keyboard** (bottom tabs: Home · Talk · Trackpad · Keyboard).
8. **Settings** (sheet): pointer speed, natural scrolling, PC voice, Trust this PC, Forget
   this PC.

PWA: `manifest.webmanifest` (name, dark theme colour, 192/512 icons from the Branch B logo),
`sw.js` caching the shell (registers only when the cert is trusted; ignored otherwise).

## 10. Settings › Phone (desktop)

Phone mode on/off; the QR code (painted from the `qrcode` matrix) with the address, port and
code under it and **New code**; the certificate fingerprint; "Let phones control the mouse and
keyboard"; Port; **Paired phones** (name, last seen, address, Remove); notes on the firewall and
the trust step. The "Allow ‹device›?" card appears over the window whenever a phone asks.

## 11. Tests

- pairing: codes (alphabet, expiry, one use, tries), token issue/verify, hashed storage,
  removal; LAN filter (private/loopback/public/CGNAT/link-local/IPv6); TLS identity (CA has
  name constraints, leaf chains to it, re-made when IPs change); input mapping (scroll
  accumulation, clamping, drag release on stop, key parsing, refusals while locked or paused)
  with a recording sink; API handlers against `CoreHost` + an echo agent (home counts,
  project tree, chat items, send → reply, approve routing, Orchestrator run created); HTTP
  request parsing and the WebSocket accept key; an end-to-end loopback test (TLS + pairing +
  WebSocket hello + home).
- Smoke: `settings-phone` shows the page with a real QR (server on 127.0.0.1 only, no LAN
  bind, so no firewall prompt).

## 12. Out of scope now

Internet relay / remote access outside the LAN, push notifications to the phone, several
PCs in one phone app (one PC per origin works naturally), file uploads from the phone,
screen streaming of the PC to the phone, IPv6-only networks.

## 13. Phone chat reliability and desktop parity (2026-12-17)

The desktop chat is the reference. Use the same fixture events on both surfaces. Check
the paired LAN web app, independent of the Mobile development pane. No external relay.

- [ ] P13.1 Reproduce delivery with a paired demo agent. Tap Send with the keyboard open,
  send with Enter from a hardware keyboard, keep Shift+Enter for newlines, and leave IME
  composition alone. Verify a real user row and reply in the remote transcript.
  - WIP 2026-12-17. The paired Chromium touch harness in examples/look.mjs
    (send and send-poll) saw two confirmed turns for identical text, via touch and
    Enter. Shift+Enter and simulated IME composition kept the text in the box.
    The original device failure has not been reproduced on a physical phone.
- [ ] P13.2 Trace browser → WebSocket or HTTP sync → session → Hub → agent and back.
  Track each pending send by chat and request ID. Reconcile identical messages individually.
  Show pending, accepted, rejected and uncertain outcomes. Retain drafts on failure, route
  change and reconnect. Never retry an uncertain send automatically. Test lost network,
  rejected text, repeated taps, stale connections, suspension and old cached clients.
  - WIP. The two send modes exercised a socket closing at Send, a failed HTTP POST,
    tap to restore, and a draft across navigation. Acknowledgements carry request IDs.
    The heartbeat checks for a dead socket on resume. Uncertain sends stay in memory
    until resolved or the page reloads. Older versions and physical suspension still need testing.
- [ ] P13.3 Match project and chat lists. Compare order, pinned and archived visibility,
  nested chats, names, agent icons, status, timestamps, active selection, unread counts,
  search, back navigation, empty/error states and retained position with desktop.
  - WIP. Added pinned markers and search over names, agents, branches, models and
    message previews. Both browser runs filtered 25 demo chats to one and reopened it.
- [ ] P13.4 Match transcript layout. Compare user text, assistant prose, lists, quotes,
  tables, links, fenced code, copy actions, images, file references, diffs, system notices,
  errors, queues and turn boundaries. Keep scroll anchored when reading history or loading
  older rows. Follow streaming output only at the end. Check repeated equal messages.
- [ ] P13.5 Match activity. Compare starting, thinking, working, tool groups, expanded
  details, duration, plan progress, approvals, questions, interrupted and finished turns.
  Match desktop animation cadence and colour. Respect reduced motion and stop when idle.
  - WIP. Chat heads use desktop turns::live_status and with_agent_words. The live
    line uses three dots with the desktop thinking period and a 1.8 s shimmer.
    Inspected send-working.png. Both modes checked that the line hides at idle.
- [ ] P13.6 Compare composer controls, model, effort, permission mode, stop, queue and
  steering behaviour. Verify that choices target the right chat, including after switching.
  Document unavailable desktop actions. Never show a working control for an unsupported action.
- [ ] P13.7 Verify safe areas, keyboard resize, touch targets, text scale, light/dark themes,
  portrait and landscape at 320, 390, 430 and 768 CSS px. Compare screenshots against desktop,
  run the long-chat benchmark, exercise offline/resume and service worker upgrade.
  - WIP. No composer overflow at 320×650, 390×844, 430×900, 768×1024 or 844×390.
    look.mjs perf showed 585/585 pieces. Opening took 395 ms with a 213 ms pause.
    Streaming had 21 pauses over 50 ms, longest 83 ms. Performance still needs work.
- [ ] P13.8 Release gate. Run phone integration tests and workspace checks. Exercise a real
  paired iPhone Safari and Android Chrome on LAN. Check one visible turn per accepted send
  on both screens, no lost drafts, no cross-chat delivery, and no stuck thinking state.
  Record browser simulations separately from device evidence. Keep credentials out of reports.

## 14. Chats that never open, and speed (2026-12-21)

Owner report: on the phone a chat sometimes keeps loading for ever. Causes found:
the PC read a chat's **whole** history on every first open (219,180 events in the
biggest chat, 4.6 s, holding the store), so the phone's 6 s ping check could close
the socket and ask again from the start; and the phone had no retry or end state for
a screen whose answer never came (a lost reply, a deleted chat, the PC away).

- [x] P14.1 The PC reads only the newest turns. `PhoneHost::log(id, turns)` starts at
  `Store::earlier_start` (15 user messages, then 25 more per page); `ChatLog.earlier`
  says more is stored; scrolling up reads further before a page runs out.
  Evidence: `a_long_chat_opens_with_its_newest_turns_and_reads_back_on_scroll`; cold open
  of real chats (copy of the owner's database, `measure` example with
  `BHIPPI_MEASURE_DB`): 666 events 15 → 5 ms, 9.8k 175 → 87 ms, 27k 308 → 76 ms,
  63k 1,094 → 151 ms, 219k 4,629 → 7 ms; the same rows and bytes reach the phone.
- [x] P14.2 No endless spinner. Home, project, chat, Talk and the model picker ask again
  every 4 s and after 12 s show "This is taking too long" or "Can't reach your PC" with
  Try again; a deleted chat or project shows "This chat is gone" with a way back (the PC
  now says which one in its error). The viewport asks for its picture again.
  Evidence: `node look.mjs reliable` (examples/reliable.mjs), old code (b39d90a) against new:
  lost reply never → 4.0 s; gone chat spinner → gone state; PC away spinner → told at
  12.0 s, Try again 28 ms. Screenshots looked at: phone-chat-gone, phone-cannot-reach.
- [x] P14.3 Reconnect. A socket that does not open in 7 s is dropped and tried again; slow
  failures no longer switch the phone to long polling for good; back in front the phone
  asks for a pong within 3.5 s; `online` and `pageshow` retry at once; a long poll gives up
  after 35 s. Evidence: reliable run, dead socket after sleep 6.0 s → 3.5 s.
- [x] P14.4 Opening many times in a row. Evidence: reliable run 4 times, 40 of 40 chat
  opens each (cold median 7–10 ms, again 6–8 ms), app open median 55–59 ms; `send`,
  `send-poll`, `perf` and `shots` modes pass on the new build.
- [ ] P14.5 The same on a real phone. BLOCKED: the Android emulator does not start on this
  PC ("x86_64 emulation currently requires hardware acceleration", the emulator hypervisor
  driver is not installed) and no phone is connected over adb. Browser runs above are
  simulations at 390×844, not device evidence. A real slow network is not tested either
  (Chrome's throttle does not slow WebSocket traffic).

## 15. The phone chat looks like the desktop's (2026-12-21)

Owner report: inside a chat on the phone lists look broken and tasks look bad. Before
(`D:/bt/cmp/before`, demo chat "Export drops the last row"): numbered lists restarted at 1
and nesting was flat; checklists showed `[x]`; tables, `~~` and `---` stayed raw text; code
had no language or Copy; quotes were bold; the tasks card had square boxes and no bar; the
running command showed twice.

- [x] P15.1 One markdown reader. The PC renders replies to HTML with the desktop's own
  parser (`bhippi_ui::markdown`, `crates/bhippi-phone/src/markdown.rs`), one element per
  block: lists keep their numbers and nesting (•/◦/▪), task boxes, tables with alignment,
  code with its language and Copy, quotes, rules, file links. Only http(s)/mailto become
  links; text is escaped. A streaming reply resends only the blocks that changed (`blocks`
  op). Evidence: `lists_keep_their_numbers_nesting_and_task_boxes`,
  `tables_code_quotes_and_rules_are_real_elements`, `text_is_escaped_and_only_web_links_link`,
  `a_streaming_reply_writes_again_only_what_changed`; streaming test in `live.rs`.
- [x] P15.2 The tasks card is the desktop's: "2 of 4 done", a 2 px bar that animates,
  dashed ring / spinner / check that pops green, the running task's "-ing" label in bold,
  new tasks slide in, the head folds it. Steps use the desktop summary (file names bold,
  +/− in green and red); a running tool shows once, on the live line.
- [x] P15.3 Side by side. Evidence: `docs/screenshots/phone-desktop-parity.png` (desktop
  `BHIPPI_SMOKE_SHOW=chat-rich`, phone `node look.mjs compare`), looked at: lists, table,
  code, quote and tasks card match. Browser runs on the new build: reliable 80 of 80 opens
  (open median 10 ms, app 57 ms), perf long chat 258 ms with 0 freezes, send and send-poll
  pass.
- [ ] P15.4 On a real phone. BLOCKED: same as P14.5 (no emulator driver, no phone).
- [ ] P15.5 The live line's elapsed time ("54s" on the desktop) is not on the phone yet.
