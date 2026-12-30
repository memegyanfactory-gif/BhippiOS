// Reads a vehicle's .glb (docs/vehicles/CONTRACT.md) into a few plain lists.
'use strict';
(() => {
  const BV = window.BV, M = BV.M;
  const SURFACE = { none: 0, paint: 1, metal: 2, plastic: 3, glass: 4, rubber: 5 };
  BV.SURFACE = SURFACE;
  const SIZE = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4, MAT4: 16 };
  const KIND = { 5120: Int8Array, 5121: Uint8Array, 5122: Int16Array, 5123: Uint16Array, 5125: Uint32Array, 5126: Float32Array };
  const FULL = { 5120: 127, 5121: 255, 5122: 32767, 5123: 65535 };

  // Base64 of a gzipped file, back to its bytes.
  BV.unpack = async (text) => {
    let bytes;
    if (Uint8Array.fromBase64) bytes = Uint8Array.fromBase64(text);
    else { const s = atob(text); bytes = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) bytes[i] = s.charCodeAt(i); }
    if (bytes[0] !== 0x1f || bytes[1] !== 0x8b) return bytes.buffer;
    return new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
  };

  // What a file says of lamps, moving parts and wear; older files have it under the maker's name.
  const own = (o) => (o.extras && (o.extras.dynamic || o.extras.bhippi)) || {};

  function fromParts(n) {
    if (n.matrix) return new Float32Array(n.matrix);
    const [x, y, z, w] = n.rotation || [0, 0, 0, 1], s = n.scale || [1, 1, 1], t = n.translation || [0, 0, 0];
    return new Float32Array([
      (1 - 2 * (y * y + z * z)) * s[0], 2 * (x * y + z * w) * s[0], 2 * (x * z - y * w) * s[0], 0,
      2 * (x * y - z * w) * s[1], (1 - 2 * (x * x + z * z)) * s[1], 2 * (y * z + x * w) * s[1], 0,
      2 * (x * z + y * w) * s[2], 2 * (y * z - x * w) * s[2], (1 - 2 * (x * x + y * y)) * s[2], 0, t[0], t[1], t[2], 1]);
  }

  // `wheel`: goes with a wheel, so not with the body on its springs. A hub (the
  // brake caliper) steers with its wheel but does not roll.
  // `move`: the part it goes with, when that can turn, slide or spin.
  // `belt`: a track, whose links go round (belts.js).
  const newGroup = (name, at, move, belt) => ({ name, move: move || null, belt: belt || null, wheel: !!at, hub: /^hub_/.test(name), at: at || [0, 0, 0], left: /l$/.test(name), front: /_f[lr]$/.test(name), prims: [] });

  // Files from before there were hubs keep their calipers in the body. Every
  // connected piece of the body that lies wholly inside a front wheel goes to
  // a hub of its own, so it turns with the wheel. Nothing changes its shape.
  function splitHubs(groups, pos, idx) {
    const body = groups.find((g) => g.name === 'body'); if (!body) return;
    for (const w of groups.filter((g) => g.wheel && !g.hub && g.front)) {
      const name = w.name.replace('wheel_', 'hub_'); if (groups.some((g) => g.name === name)) continue;
      const [wx, wy, wz] = w.at, far = (0.72 * wy) ** 2, inside = (v) => { const y = pos[v * 3 + 1] - wy, z = pos[v * 3 + 2] - wz; return Math.abs(pos[v * 3] - wx) < 0.22 && y * y + z * z < far; };
      // Corners at the same place are one; pieces grow over shared corners.
      const ids = new Map(), up = [], id = (v) => { const k = Math.round(pos[v * 3] * 2e4) + ' ' + Math.round(pos[v * 3 + 1] * 2e4) + ' ' + Math.round(pos[v * 3 + 2] * 2e4); let i = ids.get(k); if (i === undefined) { i = up.length; ids.set(k, i); up.push(i); } return i; };
      const root = (i) => { while (up[i] !== i) i = up[i] = up[up[i]]; return i; }, out = [], hits = [];
      for (const p of body.prims) for (let t = p.first; t < p.first + p.count; t += 3) {
        const a = inside(idx[t]), b = inside(idx[t + 1]), c = inside(idx[t + 2]); if (!a && !b && !c) continue;
        let r = -1; for (const [v, on] of [[idx[t], a], [idx[t + 1], b], [idx[t + 2], c]]) if (on) { const i = root(id(v)); if (r < 0) r = i; else up[i] = r; }
        if (a && b && c) hits.push(p, t, r); else out.push(r);
      }
      const bad = new Set(out.map(root)), take = new Map();
      for (let i = 0; i < hits.length; i += 3) if (!bad.has(root(hits[i + 2]))) { if (!take.has(hits[i])) take.set(hits[i], []); take.get(hits[i]).push(hits[i + 1]); }
      if (!take.size) continue;
      const hub = newGroup(name, w.at);
      for (const [p, list] of take) {
        // Theirs move to the end of the run, in the same order.
        const src = idx.slice(p.first, p.first + p.count), mine = new Uint8Array(p.count / 3); for (const t of list) mine[(t - p.first) / 3] = 1;
        let o = p.first; for (const want of [0, 1]) for (let t = 0; t < mine.length; t++) if (mine[t] === want) { idx[o++] = src[t * 3]; idx[o++] = src[t * 3 + 1]; idx[o++] = src[t * 3 + 2]; }
        p.count -= list.length * 3; hub.prims.push({ first: p.first + p.count, count: list.length * 3, mat: p.mat, node: name });
      }
      body.prims = body.prims.filter((p) => p.count); groups.push(hub);
    }
  }

  // Its shape; its pictures as they lie in the file.
  BV.shapeOf = (buf) => {
    const head = new DataView(buf);
    if (head.getUint32(0, true) !== 0x46546c67) throw new Error('This is not a .glb file.');
    const jl = head.getUint32(12, true), j = JSON.parse(new TextDecoder().decode(new Uint8Array(buf, 20, jl))), bin = 20 + jl + 8;

    const floats = (id) => {
      const a = j.accessors[id], n = SIZE[a.type], out = new Float32Array(a.count * n);
      if (a.bufferView === undefined) return out;
      const v = j.bufferViews[a.bufferView], T = KIND[a.componentType], step = (v.byteStride || n * T.BYTES_PER_ELEMENT) / T.BYTES_PER_ELEMENT;
      const at = bin + (v.byteOffset || 0) + (a.byteOffset || 0);
      const src = at % T.BYTES_PER_ELEMENT ? new T(buf.slice(at, at + ((a.count - 1) * step + n) * T.BYTES_PER_ELEMENT)) : new T(buf, at, (a.count - 1) * step + n);
      const k = a.normalized ? 1 / FULL[a.componentType] : 1;
      if (step === n && k === 1) out.set(src); else for (let i = 0; i < a.count; i++) for (let c = 0; c < n; c++) out[i * n + c] = src[i * step + c] * k;
      return out;
    };
    const whole = (id) => {
      const a = j.accessors[id], v = j.bufferViews[a.bufferView], T = KIND[a.componentType], at = bin + (v.byteOffset || 0) + (a.byteOffset || 0);
      return at % T.BYTES_PER_ELEMENT ? new T(buf.slice(at, at + a.count * T.BYTES_PER_ELEMENT)) : new T(buf, at, a.count);
    };

    // The pieces, each with where its node stands.
    const pieces = [], nodes = j.nodes || [], moves = [], stands = new Map(), belts = [], at = [];
    const walk = (id, up, wheel, move, in_) => {
      const n = nodes[id], m = M.mul(up, fromParts(n)), mine = /^(wheel|hub)_/.test(n.name || '') ? { name: n.name, at: [m[12], m[13], m[14]] } : wheel;
      const x = own(n).move, room = in_ || n.name === 'cabin'; at[id] = m;
      if (x && x.kind === 'run' && Array.isArray(x.path) && x.path.length > 3 && x.length > 0 && (n.children || []).length > 2) { const b = new BV.Belt(n.name || 'track' + id, x, m, move, n.children.length); b.kids = n.children; belts.push(b); }
      if (x && Array.isArray(x.axis) && ['turn', 'slide', 'spin'].includes(x.kind)) {
        const [lo, hi] = Array.isArray(x.range) ? x.range : x.kind === 'spin' ? [0, 1] : x.kind === 'slide' ? [0, 0.5] : [-30, 30];
        const name = n.name || 'part' + id, spin = x.kind === 'spin', twin = /^(.*)_([lr])(?=_|$)(.*)$/.exec(name);
        // Known names are driven: by the steering, by the wheels' speed, by the engine.
        // Landing gear moves with one slider: every piece of it from how it stands to its other end.
        const gear = /^gear/.test(name) && !spin && Math.abs(Math.min(lo, hi)) > Math.abs(Math.max(lo, hi)), turned = gear ? -1 : 1, ends = [lo * turned, hi * turned];
        move = { name, title: x.name || name.replace(/_/g, ' '), kind: x.kind, axis: BV.V.unit(M.dir(m, x.axis.map((c) => c * turned))), at: [m[12], m[13], m[14]], lo: spin ? lo : Math.min(...ends), hi: spin ? hi : Math.max(...ends), up: move, v: 0, turns: 0, rate: 0, anim: M.id(), still: null,
          by: /^steer/.test(name) && !spin ? 'steer' : spin ? (/^wheel_/.test(name) || x.belt ? 'wheel' : 'engine') : '', inside: spin && x.belt && x.belt.around > 0 ? x.belt : null, pair: twin ? twin[1] + twin[3] : null, side: twin ? twin[2] : '', gear: /^gear/.test(name) }; moves.push(move);
        // It goes by where another part is, by pairs of the other's place and its own.
        if (x.follow && Array.isArray(x.follow.table) && x.follow.table.length) { move.by = 'follow'; move.lead = x.follow; }
      }
      // It keeps pointing at a place on another part: each half of a cylinder.
      const aim = own(n).aim; if (aim && Array.isArray(aim.at)) { move = { name: n.name || 'part' + id, title: '', kind: 'aim', by: 'aim', aim, axis: [1, 0, 0], at: [m[12], m[13], m[14]], lo: 0, hi: 0, up: move, v: 0, turns: 0, rate: 0, anim: M.id(), still: null, pair: null, side: '', gear: false }; moves.push(move); }
      if (n.name && !stands.has(n.name)) stands.set(n.name, { m, move });
      if (n.mesh !== undefined) for (const p of j.meshes[n.mesh].primitives) if ((p.mode === undefined || p.mode === 4) && p.attributes.POSITION !== undefined) pieces.push({ p, m, wheel: mine, move, node: room ? 'cabin' : n.name || 'body', skin: n.skin });
      for (const c of n.children || []) walk(c, m, mine, move, room);
    };
    const scene = j.scenes ? j.scenes[j.scene || 0].nodes : nodes.map((_, i) => i);
    for (const id of scene) walk(id, M.id(), null, null, false);
    for (const q of moves) { const to = stands.get((q.aim || q.lead || {}).node); if (q.aim) { q.to = to && to.move; q.end = to ? M.at(to.m, q.aim.at) : null; } if (q.lead) q.lead = to && to.move ? { move: to.move, table: q.lead.table } : null; }
    if (!pieces.length) throw new Error('There is nothing to draw in this file.');
    // Meshes that hang on joints: the links of a belt. Each corner belongs to one.
    for (const q of pieces) {
      const s = q.skin === undefined ? null : j.skins[q.skin]; if (!s || q.p.attributes.JOINTS_0 === undefined) continue; const B = s.inverseBindMatrices === undefined ? null : floats(s.inverseBindMatrices);
      q.joints = s.joints.map((id, k) => (at[id] ? (B ? M.mul(at[id], B.subarray(k * 16, k * 16 + 16)) : at[id]) : M.id())); q.belt = belts.find((b) => b.kids.includes(s.joints[0])) || null; if (q.belt) { q.link = s.joints.map((id) => Math.max(0, q.belt.kids.indexOf(id))); q.move = q.belt.up; }
    }

    let nv = 0, ni = 0;
    for (const q of pieces) { nv += j.accessors[q.p.attributes.POSITION].count; ni += q.p.indices === undefined ? j.accessors[q.p.attributes.POSITION].count : j.accessors[q.p.indices].count; }
    const pos = new Float32Array(nv * 3), nor = new Int16Array(nv * 4), uv = new Float32Array(nv * 4), idx = new Uint32Array(ni);
    const lo = [1e9, 1e9, 1e9], hi = [-1e9, -1e9, -1e9], groups = [], of = new Map();
    let v0 = 0, i0 = 0;
    for (const q of pieces) {
      const a = q.p.attributes, P = floats(a.POSITION), n = P.length / 3; let m = q.m;
      const N = a.NORMAL !== undefined ? floats(a.NORMAL) : null, U = a.TEXCOORD_0 !== undefined ? floats(a.TEXCOORD_0) : null, W = a.TEXCOORD_1 !== undefined ? floats(a.TEXCOORD_1) : null;
      // The links of a belt one after the other.
      const J = q.joints ? floats(a.JOINTS_0) : null; let links = q.belt ? Uint16Array.from({ length: n }, (_, i) => q.link[J[i * 4]]) : null, order = links && BV.Belt.order(links), back = null; if (order) { links = links.slice().map((_, i) => links[order[i]]); back = new Uint32Array(n); order.forEach((v, i) => { back[v] = i; }); }
      for (let to = 0; to < n; to++) {
        const i = order ? order[to] : to, x = P[i * 3], y = P[i * 3 + 1], z = P[i * 3 + 2], o = (v0 + to) * 3; if (J) m = q.joints[J[i * 4]];
        pos[o] = m[0] * x + m[4] * y + m[8] * z + m[12]; pos[o + 1] = m[1] * x + m[5] * y + m[9] * z + m[13]; pos[o + 2] = m[2] * x + m[6] * y + m[10] * z + m[14];
        for (let k = 0; k < 3; k++) { if (pos[o + k] < lo[k]) lo[k] = pos[o + k]; if (pos[o + k] > hi[k]) hi[k] = pos[o + k]; }
        if (N) {
          const s = N[i * 3], t = N[i * 3 + 1], r = N[i * 3 + 2];
          const a0 = m[0] * s + m[4] * t + m[8] * r, a1 = m[1] * s + m[5] * t + m[9] * r, a2 = m[2] * s + m[6] * t + m[10] * r, l = 32767 / (Math.hypot(a0, a1, a2) || 1), w = (v0 + to) * 4;
          nor[w] = a0 * l; nor[w + 1] = a1 * l; nor[w + 2] = a2 * l;
        }
        const w = (v0 + to) * 4; if (links) nor[w + 3] = links[to];
        if (U) { uv[w] = U[i * 2]; uv[w + 1] = U[i * 2 + 1]; }
        if (W) { uv[w + 2] = W[i * 2]; uv[w + 3] = W[i * 2 + 1]; } else { uv[w + 2] = uv[w]; uv[w + 3] = uv[w + 1]; }
      }
      let count = n;
      if (q.p.indices === undefined) for (let i = 0; i < n; i++) idx[i0 + i] = v0 + i;
      else { const I = whole(q.p.indices); count = I.length; for (let i = 0; i < count; i++) idx[i0 + i] = I[i] + v0; }
      if (back) for (let i = 0; i < count; i++) idx[i0 + i] = back[idx[i0 + i] - v0] + v0;
      const key = q.belt ? q.belt.name : q.wheel ? q.wheel.name : q.move ? q.move.name : 'body';
      let g = of.get(key);
      if (!g) {
        g = newGroup(key, q.wheel && !q.belt ? q.wheel.at : null, q.move, q.belt);
        of.set(key, g); groups.push(g);
      }
      g.prims.push({ first: i0, count, mat: q.p.material || 0, node: q.node, stride: links ? q.belt.alike(pos, v0, links) : 0 });
      v0 += n; i0 += count;
    }
    splitHubs(groups, pos, idx);

    const mats = (j.materials || [{}]).map((m) => {
      const p = m.pbrMetallicRoughness || {}, e = m.extensions || {}, x = own(m), c = e.KHR_materials_clearcoat || {};
      const tex = (t) => { const k = t && t.extensions && t.extensions.KHR_texture_transform; return t ? { image: j.textures[t.index].source, set: t.texCoord || 0, scale: (k && k.scale && k.scale[0]) || 1 } : null; };
      const strength = e.KHR_materials_emissive_strength ? e.KHR_materials_emissive_strength.emissiveStrength : 1;
      const trans = e.KHR_materials_transmission ? e.KHR_materials_transmission.transmissionFactor || 0 : 0;
      const blend = m.alphaMode === 'BLEND', name = m.name || '';
      let surface = SURFACE[x.surface];
      if (surface === undefined) surface = blend || trans > 0 ? SURFACE.glass : SURFACE.none;
      // The glass of a driving mirror has silver behind it: nothing shows through.
      if (surface === SURFACE.glass && p.metallicFactor === 1) surface = SURFACE.metal;
      return {
        name, surface, base: p.baseColorFactor || [1, 1, 1, 1], metal: p.metallicFactor === undefined ? 1 : p.metallicFactor, rough: p.roughnessFactor === undefined ? 1 : p.roughnessFactor,
        ior: e.KHR_materials_ior ? e.KHR_materials_ior.ior || 1.5 : 1.5, coat: c.clearcoatFactor || 0, coatRough: c.clearcoatRoughnessFactor || 0,
        trans, clear: blend || trans > 0, blend, cut: m.alphaMode === 'MASK' ? m.alphaCutoff ?? 0.5 : 0, twoSided: !!m.doubleSided,
        emit: (m.emissiveFactor || [0, 0, 0]).map((v) => v * strength), flakes: x.flakes || 0, flake: (x.flake_size_mm || 0.35) / 1000, wearUv: x.wear_uv === undefined ? 1 : x.wear_uv, lamp: x.lamp || null,
        normalScale: m.normalTexture && m.normalTexture.scale !== undefined ? m.normalTexture.scale : 1, occ: m.occlusionTexture && m.occlusionTexture.strength !== undefined ? m.occlusionTexture.strength : 1,
        tBase: tex(p.baseColorTexture), tMR: tex(p.metallicRoughnessTexture), tNor: tex(m.normalTexture), tGuide: tex(m.occlusionTexture), tEmi: tex(m.emissiveTexture), tCoat: tex(c.clearcoatTexture), tStain: tex(x.stain),
        // What its colour picture shows where the paint is clean; the rest of it is dirt.
        paint: Array.isArray(x.paint) && x.paint.length > 2 ? x.paint.slice(0, 3).map(Number) : null,
        // Leaves and petals: what light does in them, how they move, when they fall.
        plant: x.plant || null,
      };
    });
    const files = (j.images || []).map((im) => { const v = j.bufferViews[im.bufferView]; return { bytes: new Uint8Array(buf, bin + (v.byteOffset || 0), v.byteLength), type: im.mimeType }; });
    const said = (k) => (j.nodes || []).map((n) => own(n)[k]).find((x) => x !== undefined && x !== null), told = said('lights');
    return { pos, nor, uv, idx, groups, moves, mats, files, lo, hi, count: nv, lights: told && told.length ? told : null, waterline: said('waterline'), views: said('views'), places: (said('places') || []).filter((p) => p && p.n && Array.isArray(p.at)) };
  };

  BV.openAll = (files) => Promise.all(files.map((f) => createImageBitmap(new Blob([f.bytes], { type: f.type }), { colorSpaceConversion: 'none', premultiplyAlpha: 'none' })));
  BV.readGlb = async (buf) => { const { files, ...glb } = BV.shapeOf(buf); return { ...glb, images: await BV.openAll(files) }; };
  // What came from the worker has lost what it can do.
  BV.wake = (glb) => { for (const g of glb.groups) if (g.belt) Object.setPrototypeOf(g.belt, BV.Belt.prototype); };

  // For the wireframe: which of a triangle's three edges are real. The two
  // halves of a quad, (a, b, c)(a, c, d), share the one that is not drawn.
  BV.quadEdges = (idx, prims) => {
    const flags = new Uint8Array(idx.length / 3).fill(7);
    let quads = 0;
    for (const p of prims) {
      const end = (p.first + p.count) / 3;
      for (let t = p.first / 3; t < end; t++) {
        if (t + 1 < end && idx[t * 3] === idx[t * 3 + 3] && idx[t * 3 + 2] === idx[t * 3 + 4]) { flags[t] = 3; flags[t + 1] = 6; quads++; t++; }
      }
    }
    return { flags, quads };
  };
})();
