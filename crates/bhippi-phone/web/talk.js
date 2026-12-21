// ------------------------------------------------------------ talk (Orchestrator)

let talkBox = null;

function renderTalk() {
  const v = $("#view");
  v.innerHTML = `<div class="talk"><div class="transcript"></div>
    <div class="talk-dock">
      <div class="captions"></div>
      <div class="talk-row">
        <button class="side-btn${prefs.handsFree ? " on" : ""}" data-hands aria-label="Hands-free" aria-pressed="${prefs.handsFree}">${ICON.loop}</button>
        <button class="mic" aria-label="Talk"><span class="ring"></span>${ICON.mic}</button>
        <button class="side-btn" data-end aria-label="End">${ICON.close}</button>
      </div>
      <div class="composer"></div>
    </div></div>`;
  talkBox = composer(v.querySelector(".composer"), S.orchId, "Type to the Orchestrator", (text) => {
    net.send({ t: "orch", text });
    if (chatView) chatView.sent(text);
  });
  v.querySelector(".mic").addEventListener("click", () => voice.press());
  v.querySelector("[data-end]").addEventListener("click", () => voice.end());
  v.querySelector("[data-hands]").addEventListener("click", (e) => {
    prefs.handsFree = !prefs.handsFree;
    savePrefs();
    e.currentTarget.classList.toggle("on", prefs.handsFree);
    e.currentTarget.setAttribute("aria-pressed", prefs.handsFree);
    toast(prefs.handsFree ? "Hands-free: listens again after each reply" : "Tap to talk each time");
  });
  if (S.orchId) openTalkChat(S.orchId);
  else {
    const box = v.querySelector(".transcript");
    box.innerHTML = loading;
    stillWaiting("talk", box, () => S.orchId, () => net.send({ t: "orch_open" }));
  }
  renderCaptions();
}

/// Shows the Orchestrator's run `id` above the mic.
function openTalkChat(id) {
  if (chatView) chatView.close();
  const box = $(".talk .transcript");
  const jump = $(".talk .jump");
  if (jump) jump.remove();
  chatView = new ChatView(id, box);
  chatView.composer = talkBox;
  talkBox.id = id;
  chatView.onHead = (chat) => {
    talkBox.update();
    picker.head(chat);
  };
  const known = S.chats.get(id);
  if (known) chatView.show({ ...known, items: known.items });
  else {
    const view = chatView;
    view.list.innerHTML = loading;
    stillWaiting(`talk:${id}`, view.list, () => view.chat, () => net.send({ t: "orch_open" }));
  }
  picker.pill();
}

function renderCaptions() {
  const el = $(".captions");
  if (!el) return;
  const v = S.voice;
  const phase = {
    idle: "",
    starting: "Starting the mic…",
    listening: "Listening…",
    transcribing: "Getting your words…",
    thinking: "Thinking…",
    speaking: "",
    nothing: "Didn't catch that",
    stopped: "Conversation ended",
  }[v.phase];
  const words = v.heard || v.interim ? `${esc(v.heard)} <i>${esc(v.interim)}</i>` : "";
  el.innerHTML = v.phase === "speaking" ? esc(v.saying || "") : words || `<span class="phase">${esc(phase || "Tap to talk")}</span>`;
  const mic = $(".mic");
  if (mic) {
    mic.className = "mic " + (v.phase === "listening" ? "listening" : v.phase === "speaking" ? "speaking" : ["thinking", "transcribing", "starting"].includes(v.phase) ? "thinking" : "");
  }
}

const voice = {
  ctx: null,
  stream: null,
  node: null,
  active: false,
  conversation: false,
  pcm: [],
  sent: 0,
  speech: false,
  lastVoice: 0,
  started: 0,
  noise: 0.01,
  level: 0,
  audio: null,
  unlocked: false,

  unlock() {
    if (this.unlocked) return;
    this.unlocked = true;
    try {
      if (window.speechSynthesis) speechSynthesis.speak(new SpeechSynthesisUtterance(""));
    } catch {}
  },

  async press() {
    buzz(10);
    this.unlock();
    if (S.voice.phase === "speaking") {
      this.stopSpeaking();
      return this.listen();
    }
    if (this.active) return this.finish();
    this.conversation = true;
    return this.listen();
  },

  async listen() {
    if (!window.isSecureContext || !navigator.mediaDevices) {
      toast("The microphone needs the secure page. Open Bhippi from the QR code link.");
      return;
    }
    this.setPhase("starting");
    try {
      if (!this.stream) {
        this.stream = await navigator.mediaDevices.getUserMedia({
          audio: { channelCount: 1, echoCancellation: true, noiseSuppression: true, autoGainControl: true },
        });
      }
      if (!this.ctx) {
        const AC = window.AudioContext || window.webkitAudioContext;
        try {
          this.ctx = new AC({ sampleRate: 16000 });
        } catch {
          this.ctx = new AC();
        }
        const src = this.ctx.createMediaStreamSource(this.stream);
        if (this.ctx.audioWorklet) {
          await this.ctx.audioWorklet.addModule("/pcm-worklet.js");
          this.node = new AudioWorkletNode(this.ctx, "pcm-tap");
          this.node.port.onmessage = (e) => this.onSamples(e.data);
        } else {
          this.node = this.ctx.createScriptProcessor(2048, 1, 1);
          this.node.onaudioprocess = (e) => this.onSamples(e.inputBuffer.getChannelData(0).slice(0));
        }
        src.connect(this.node);
        const mute = this.ctx.createGain();
        mute.gain.value = 0;
        this.node.connect(mute).connect(this.ctx.destination);
      }
      await this.ctx.resume();
    } catch (err) {
      this.setPhase("idle");
      toast("Microphone not available: " + (err && err.message ? err.message : err));
      return;
    }
    this.pcm = [];
    this.speech = false;
    this.started = performance.now();
    this.lastVoice = this.started;
    this.active = true;
    S.voice.heard = "";
    S.voice.interim = "";
    net.send({ t: "voice_start", target: "orch", speak: true, wav: prefs.pcVoice });
    this.setPhase("listening");
    this.flushTimer = setInterval(() => this.flush(), 100);
  },

  // Resamples to 16 kHz, keeps a simple voice detector, queues PCM.
  onSamples(f32) {
    if (!this.active) return;
    const rate = this.ctx.sampleRate;
    let samples = f32;
    if (rate !== 16000) {
      const ratio = rate / 16000;
      const n = Math.floor(f32.length / ratio);
      samples = new Float32Array(n);
      for (let i = 0; i < n; i++) {
        const start = Math.floor(i * ratio);
        const end = Math.min(f32.length, Math.floor((i + 1) * ratio));
        let sum = 0;
        for (let j = start; j < end; j++) sum += f32[j];
        samples[i] = sum / Math.max(1, end - start);
      }
    }
    let energy = 0;
    for (let i = 0; i < samples.length; i++) energy += samples[i] * samples[i];
    const rms = Math.sqrt(energy / Math.max(1, samples.length));
    const now = performance.now();
    const threshold = Math.max(0.015, this.noise * 3);
    if (rms > threshold) {
      this.speech = true;
      this.lastVoice = now;
    } else {
      this.noise = this.noise * 0.97 + rms * 0.03;
    }
    const ring = $(".mic .ring");
    if (ring) ring.style.transform = `scale(${1 + Math.min(0.25, rms * 4)})`;
    this.pcm.push(samples);
    const pause = 1600;
    if (this.speech && now - this.lastVoice > pause) this.finish();
    else if (!this.speech && now - this.started > 8000) this.finish(true);
    else if (now - this.started > 60000) this.finish();
  },

  flush() {
    if (!this.pcm.length) return;
    const total = this.pcm.reduce((n, a) => n + a.length, 0);
    const pcm = new Int16Array(total);
    let o = 0;
    for (const chunk of this.pcm.splice(0)) {
      for (let i = 0; i < chunk.length; i++) {
        const s = Math.max(-1, Math.min(1, chunk[i]));
        pcm[o++] = s < 0 ? s * 0x8000 : s * 0x7fff;
      }
    }
    const bytes = new Uint8Array(pcm.buffer);
    let bin = "";
    for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    net.send({ t: "voice_chunk", pcm: btoa(bin) });
  },

  finish(nothing = false) {
    if (!this.active) return;
    this.active = false;
    clearInterval(this.flushTimer);
    const ring = $(".mic .ring");
    if (ring) ring.style.transform = "";
    if (nothing) {
      net.send({ t: "voice_cancel" });
      this.conversation = false;
      this.setPhase("nothing");
      return;
    }
    this.flush();
    net.send({ t: "voice_end" });
    this.setPhase("transcribing");
  },

  end() {
    buzz(10);
    this.conversation = false;
    if (this.active) {
      this.active = false;
      clearInterval(this.flushTimer);
      net.send({ t: "voice_cancel" });
    }
    this.stopSpeaking();
    this.release();
    this.setPhase("idle");
  },

  release() {
    if (this.stream) this.stream.getTracks().forEach((t) => t.stop());
    this.stream = null;
    if (this.ctx) this.ctx.close().catch(() => {});
    this.ctx = null;
    this.node = null;
  },

  setPhase(phase) {
    S.voice.phase = phase;
    renderCaptions();
  },

  onPhase(m) {
    if (m.phase === "listening") return;
    if (m.phase === "stopped") {
      this.conversation = false;
      this.release();
    }
    if (m.phase === "nothing" && this.conversation) {
      this.conversation = false;
    }
    if (m.phase === "idle" && S.voice.phase === "speaking") return;
    this.setPhase(m.phase);
    if (m.phase === "idle" && this.conversation && prefs.handsFree) this.listen();
  },

  speak(text, wav) {
    S.voice.saying = text;
    this.setPhase("speaking");
    const done = () => {
      if (S.voice.phase !== "speaking") return;
      this.setPhase("idle");
      if (this.conversation && prefs.handsFree && S.route.name === "talk") this.listen();
    };
    if (wav) return this.playWav(wav, done);
    if (window.speechSynthesis) {
      const u = new SpeechSynthesisUtterance(text);
      u.rate = 1.03;
      u.onend = done;
      u.onerror = done;
      speechSynthesis.cancel();
      speechSynthesis.speak(u);
    } else done();
  },

  playWav(b64, done) {
    try {
      this.audio = new Audio("data:audio/wav;base64," + b64);
      this.audio.onended = done || null;
      this.audio.play().catch(() => done && done());
    } catch {
      done && done();
    }
  },

  stopSpeaking() {
    try {
      if (window.speechSynthesis) speechSynthesis.cancel();
    } catch {}
    if (this.audio) this.audio.pause();
    this.audio = null;
    if (S.voice.phase === "speaking") this.setPhase("idle");
  },
};

