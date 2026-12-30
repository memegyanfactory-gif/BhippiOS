// A second pair of hands, so that the page never stands still: it fetches the
// files of the pieces, unzips them, reads their shapes and opens their pictures,
// and works out skies and scratches. This file is both sides of it: the page
// loads it like any other part, the worker starts with it. A page opened by a
// double click may not have a worker; then all of it is done right there.
'use strict';
(() => {
  const inside = typeof document === 'undefined';
  if (inside) { self.window = self; self.BV = { S: {} }; importScripts('gl.js', 'belts.js', 'glb.js', 'sky.js'); }
  const BV = window.BV;

  // Scratches and drops are drawn point by point. One picture: scratches, how
  // soon a drop is there, and its shape.
  BV.scratches = () => {
    const N = 1024, px = new Uint8Array(N * N * 4), r = BV.chance(7); for (let i = 0; i < N * N; i++) px[i * 4 + 2] = px[i * 4 + 3] = 128;
    const put = (x, y, v) => { const i = ((((y % N) + N) % N) * N + (((x % N) + N) % N)) * 4; if (v > px[i]) px[i] = v; };
    const line = (x, y, turn, long, deep, wide, bend, rough) => {
      const wav = r() * 9;
      for (let s = 0; s < long; s += 0.5) {
        const t = s / long, v = deep * Math.pow(Math.sin(Math.PI * Math.min(1, t * 1.02 + 0.01)), 0.35) * (1 - rough * (0.5 + 0.5 * Math.sin(s * 0.31 + wav) * Math.sin(s * 0.083 + wav * 2)));
        x += Math.cos(turn) * 0.5; y += Math.sin(turn) * 0.5; turn += bend;
        const ix = Math.floor(x), iy = Math.floor(y), w = Math.ceil(wide + 1), half = wide * (0.55 + 0.45 * Math.sin(Math.PI * Math.min(1, t + 0.05)));
        for (let q = -w; q <= w; q++) for (let p = -w; p <= w; p++) { const d = Math.hypot(ix + p + 0.5 - x, iy + q + 0.5 - y), f = 1 - Math.max(0, d - half) / 0.9; if (f > 0) put(ix + p, iy + q, v * Math.min(1, f)); }
      }
    };
    const lean = () => (r() < 0.7 ? (r() - 0.5) * 0.6 : r() * Math.PI) + (r() < 0.1 ? Math.PI / 2 : 0);
    for (let k = 0; k < 620; k++) line(r() * N, r() * N, lean(), 30 + Math.pow(r(), 2) * 560, 92 + 158 * Math.pow(r(), 0.52), 0.45 + 0.5 * r(), (r() - 0.5) * 0.003, 0.35);
    for (let k = 0; k < 70; k++) line(r() * N, r() * N, lean(), 40 + 300 * r() * r(), 170 + 85 * r(), 1.1 + 1.6 * r() * r(), (r() - 0.5) * 0.004, 0.45);
    // Scrapes: many side by side, as along a wall.
    for (let k = 0; k < 11; k++) { const x = r() * N, y = r() * N, a = (r() - 0.5) * 0.5, n = 7 + r() * 16, long = 90 + 260 * r(); for (let i = 0; i < n; i++) line(x + (r() - 0.5) * 60 - Math.sin(a) * i * 3.2, y + Math.cos(a) * i * 3.2 + r() * 2, a + (r() - 0.5) * 0.02, long * (0.35 + 0.65 * r()), 120 + 135 * r(), 0.6 + 1.2 * r(), 0, 0.55); }
    const taken = new Uint8Array(N * N);
    for (let k = 0; k < 15000; k++) {
      const big = k < 260 ? 9 + 7 * r() : k < 2600 ? 4.5 + 4 * r() : 1.8 + 2.4 * r(), x = Math.floor(r() * N), y = Math.floor(r() * N), sx = 0.92 + r() * 0.12, soon = 60 + 195 * Math.pow(r(), k < 260 ? 0.9 : 0.65), w = Math.ceil(big * 1.15);
      let free = true; for (let q = -w; q <= w && free; q += 2) for (let p = -w; p <= w; p += 2) if (taken[((y + q + N) % N) * N + ((x + p + N) % N)]) { free = false; break; }
      if (!free) continue;
      for (let q = -w; q <= w; q++) for (let p = -w; p <= w; p++) { const u = (p * sx) / big, v = q / sx / big, d = u * u + v * v; if (d < 1.12) { const j = ((y + q + N) % N) * N + ((x + p + N) % N), i = j * 4; taken[j] = 1; px[i + 1] = soon; px[i + 2] = Math.max(0, Math.min(255, 128 + u * 127)); px[i + 3] = Math.max(0, Math.min(255, 128 + v * 127)); } }
    }
    return px;
  };

  // ---- in the worker
  if (inside) {
    const LOG = /log/.test(location.search);
    // The file is a line of script round a long word: its bytes, in place.
    const num = new Uint8Array(256); 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'.split('').forEach((c, i) => { num[c.charCodeAt(0)] = i; });
    const bytes = (b) => {
      let end = b.length - 1; while (end > 0 && b[end] !== 34) end--; let from = 0; for (let k = 0; k < 3; from++) if (b[from] === 34) k++; if (from >= end) throw new Error('This file holds something else.');
      let o = 0; for (let i = from; i < end; i += 4) { const w = (num[b[i]] << 18) | (num[b[i + 1]] << 12) | (num[b[i + 2]] << 6) | num[b[i + 3]]; b[o] = w >> 16; b[o + 1] = w >> 8; b[o + 2] = w; o += 3; }
      if (b[end - 1] === 61) o--; if (b[end - 2] === 61) o--; return b.subarray(0, o);
    };
    const nap = (ms) => new Promise((ok) => setTimeout(ok, ms)), stops = new Map();
    // What does not arrive, or is being written anew, is asked for again.
    const get = async (url, signal) => {
      for (let n = 0; ; n++) {
        try {
          const r = await fetch(url + (n ? '?' + n : ''), { signal }); if (!r.ok) throw new Error('The file ' + url.split('/').slice(-2).join('/') + ' is missing.');
          const raw = new Uint8Array(await r.arrayBuffer()), t0 = performance.now(), b = bytes(raw); if (LOG) console.log('fetched', url.split('/').pop(), Math.round(t0), 'decoded', Math.round(performance.now() - t0)); if (b[0] !== 0x1f || b[1] !== 0x8b) return b.slice().buffer;
          return await new Response(new Blob([b]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
        } catch (e) { if (signal.aborted || n > 2) throw e; await nap(300 * (n + 1)); }
      }
    };
    // The same for all, so many at a time.
    const some = async (list, most, f) => { const out = []; let at = 0; await Promise.all(Array.from({ length: Math.min(most, list.length) }, async () => { while (at < list.length) { const i = at++; out[i] = await f(list[i]); } })); return out; };
    // How big a picture is says its first bytes.
    const sizeOf = ({ bytes: b, type }) => {
      if (type === 'image/png') return { width: (b[16] << 24) | (b[17] << 16) | (b[18] << 8) | b[19], height: (b[20] << 24) | (b[21] << 16) | (b[22] << 8) | b[23] };
      for (let i = 2; i < b.length - 8; i += 2 + ((b[i + 2] << 8) | b[i + 3])) { while (b[i] === 255 && b[i + 1] === 255) i++; const m = b[i + 1]; if (m >= 0xc0 && m <= 0xcf && m !== 0xc4 && m !== 0xc8 && m !== 0xcc) return { width: (b[i + 7] << 8) | b[i + 8], height: (b[i + 5] << 8) | b[i + 6] }; } throw new Error('A picture in the file cannot be read.');
    };
    // Its points, whole or at a quarter of the size, as they are: no colours changed, nothing multiplied.
    const pixels = async (f, w, h, k) => {
      const d = new ImageDecoder({ data: f.bytes, type: f.type, premultiplyAlpha: 'none', colorSpaceConversion: 'none', ...(k > 1 ? { desiredWidth: w / k, desiredHeight: h / k } : {}) }), { image } = await d.decode(), W = w / k, H = h / k;
      try { if (image.codedWidth !== W || image.codedHeight !== H) throw new Error('A picture has another size than its file says.'); const px = new Uint8Array(W * H * 4); await image.copyTo(px, { format: 'RGBA' }); return px; } finally { image.close(); d.close(); }
    };
    // A picture at 256 by 256, to read colours from.
    const shrink = (px, w, h) => {
      const N = 256, out = new Uint8ClampedArray(N * N * 4), cell = (i, n) => [Math.floor((i * n) / N), Math.max(Math.floor((i * n) / N) + 1, Math.floor(((i + 1) * n) / N))], xs = Array.from({ length: N }, (_, i) => cell(i, w));
      for (let y = 0; y < N; y++) { const [y0, y1] = cell(y, h); for (let x = 0; x < N; x++) { const [x0, x1] = xs[x]; let a = 0, b = 0, c = 0, d = 0; for (let v = y0; v < y1; v++) for (let u = x0; u < x1; u++) { const o = (v * w + u) * 4; a += px[o]; b += px[o + 1]; c += px[o + 2]; d += px[o + 3]; } const n = (y1 - y0) * (x1 - x0), o = (y * N + x) * 4; out[o] = a / n; out[o + 1] = b / n; out[o + 2] = c / n; out[o + 3] = d / n; } } return out;
    };
    // Only a few whole ones wait at the page at a time.
    const taken = new Map(), room = (id, signal) => new Promise((ok) => { const t = taken.get(id) || taken.set(id, { free: 4, wait: [] }).get(id); if (t.free > 0 || signal.aborted) { t.free--; ok(); } else t.wait.push(ok); });
    const more = (id) => { const t = taken.get(id); if (!t) return; if (t.wait.length) t.wait.shift()(); else t.free++; };
    const DO = {
      async file(q, signal) { const b = await get(q.url, signal); return [b, [b]]; },
      // A piece comes in three steps: its shape; all its pictures, the large ones
      // at a quarter of their size; then those whole, one after the other, as fast
      // as the page takes them.
      async piece(q, signal) {
        const t0 = performance.now(), buf = await get(q.url, signal), t1 = performance.now(), glb = BV.shapeOf(buf), files = glb.files, of = (m, keys) => keys.map((k) => m[k]).filter(Boolean).map((t) => t.image); if (signal.aborted) return null; delete glb.files;
        const used = new Set(glb.mats.flatMap((m) => of(m, ['tBase', 'tMR', 'tNor', 'tGuide', 'tEmi', 'tCoat', 'tStain']))), told = new Set(glb.mats.flatMap((m) => of(m, ['tBase', 'tMR', 'tStain']))); glb.images = files.map(sizeOf);
        const say = (step, data, give) => { if (LOG) console.log(step, q.url.split('/').pop(), Math.round(performance.now() - t0), 'of it the file', Math.round(t1 - t0)); postMessage({ id: q.id, step, data }, give); }; say('shape', glb, [glb.pos.buffer, glb.nor.buffer, glb.uv.buffer, glb.idx.buffer]);
        const quarter = (i) => { const { width: w, height: h } = glb.images[i]; return files[i].type === 'image/jpeg' && w * h > 3e5 && w % 4 === 0 && h % 4 === 0 ? 4 : 1; }, looks = files.map(() => null);
        const first = await some(files.map((f, i) => i), 6, async (i) => { if (!used.has(i) || signal.aborted) return null; const { width: w, height: h } = glb.images[i], k = quarter(i), px = await pixels(files[i], w, h, k); if (told.has(i)) looks[i] = shrink(px, w / k, h / k); return { px, level: k === 4 ? 2 : 0 }; }); if (signal.aborted) return null;
        say('pictures', { first, looks }, [...first.filter(Boolean).map((f) => f.px.buffer), ...looks.filter(Boolean).map((l) => l.buffer)]);
        const size = (i) => glb.images[i].width * glb.images[i].height, rest = files.map((f, i) => i).filter((i) => first[i] && first[i].level).sort((x, y) => size(x) - size(y));
        await some(rest, 3, async (i) => { await room(q.id, signal); if (signal.aborted) return; const px = await pixels(files[i], glb.images[i].width, glb.images[i].height, 1); if (!signal.aborted) say('whole', { i, px }, [px.buffer]); }); return [true, []];
      },
      air(q) { const a = BV.air(q.up, q.haze); return [a, []]; },
      scratches() { const p = BV.scratches(); return [p, [p.buffer]]; },
    };
    onmessage = async (e) => {
      const q = e.data; if (q.more) { more(q.more); return; } if (q.stop) { const s = stops.get(q.stop); if (s) { s.abort(); const t = taken.get(q.stop); if (t) for (const f of t.wait.splice(0)) f(); } return; }
      const s = new AbortController(); stops.set(q.id, s);
      try { const r = await DO[q.kind](q, s.signal); if (r) postMessage({ id: q.id, done: true, data: r[0] }, r[1]); else postMessage({ id: q.id, done: true, over: true }); } catch (err) { postMessage({ id: q.id, done: true, over: s.signal.aborted, error: err.message }); }
      stops.delete(q.id); taken.delete(q.id);
    };
    return;
  }

  // ---- in the page
  let hand = null, last = 0; const asked = new Map();
  const give = () => {
    if (hand !== null) return hand; if (!/^http/.test(location.protocol) || !window.Worker || !window.ImageDecoder || !window.DecompressionStream) return (hand = false);
    const lost = () => { if (hand) hand.terminate(); hand = false; for (const f of asked.values()) f.no(new Error('no hands')); asked.clear(); };
    try {
      hand = new Worker('viewer/work.js' + (/[?&]log\b/.test(location.search) ? '?log' : '')); hand.onerror = (e) => { e.preventDefault(); lost(); };
      hand.onmessage = (e) => { const q = e.data, f = asked.get(q.id); if (!f) return; if (q.step) { f.step(q.step, q.data); return; } asked.delete(q.id); if (q.over) f.no(new Error('passed over')); else if (q.error) f.no(new Error(q.error)); else f.ok(q.data); };
    } catch (e) { hand = false; }
    return hand;
  };
  // Something for the worker to do; null when there is none. `stop` ends it.
  BV.hand = (kind, what = {}, step = () => {}) => {
    const w = give(); if (!w) return null; const id = ++last, p = new Promise((ok, no) => asked.set(id, { ok, no, step }));
    p.stop = () => { if (hand && asked.has(id)) hand.postMessage({ stop: id }); }; p.more = () => { if (hand && asked.has(id)) hand.postMessage({ more: id }); }; w.postMessage({ id, kind, ...what }); return p;
  };
  const full = (file) => new URL(file, document.baseURI).href;
  // The bytes of a file of the page's data, unzipped.
  BV.bytesOf = async (e) => { const p = BV.hand('file', { url: full(e.file) }); if (p) try { return await p; } catch (err) { if (hand) throw err; } return BV.unpack(await BV.fetchPiece(e)); };
  // A piece, as it comes: its `shape`, then its `pictures` (the large ones small
  // at first), and its `tree`. `whole(picture, points)` gets the large ones
  // later, `picture.taken` asks for the next. `stop` ends it, for one that nobody
  // waits for any more.
  BV.openPiece = (e, whole = () => {}) => {
    const late = () => { const q = {}; q.p = new Promise((ok, no) => { q.ok = ok; q.no = no; }); q.p.catch(() => {}); return q; }, shape = late(), pictures = late(), tree = late(), all = [shape, pictures, tree];
    const grow = (glb) => BV.growTree(glb.pos, glb.idx, BV.Car.runs(glb)).then(tree.ok, tree.no), out = { shape: shape.p, pictures: pictures.p, tree: tree.p, stop: () => {} }; let glb = null;
    const here = async () => { try { glb = await BV.readGlb(await BV.unpack(await BV.fetchPiece(e))); shape.ok(glb); pictures.ok(); grow(glb); } catch (err) { for (const q of all) q.no(err); } };
    const p = BV.hand('piece', { url: full(e.file) }, (step, data) => {
      if (step === 'shape') { glb = data; BV.wake(glb); for (const im of glb.images) Object.assign(im, { tex: [], taken: () => p.more() }); grow(glb); shape.ok(glb); } else if (step === 'pictures') { glb.images.forEach((im, i) => { im.first = data.first[i]; }); glb.looks = data.looks; pictures.ok(); } else whole(glb.images[data.i], data.px);
    });
    if (!p) { here(); return out; } out.stop = p.stop; p.catch((err) => { if (!hand && !glb) here(); else for (const q of all) q.no(err); }); return out;
  };
})();
