// A tree of boxes over all triangles of a vehicle, so that rays can be sent
// through it: for the light inside the cabin, for reflections, for the photo.
'use strict';
(() => {
  const BV = window.BV, V = BV.V;

  // Runs in a worker, so nothing from outside is used here. `runs`: first,
  // count, material, flags (1: light goes through it) for every piece.
  function grow(pos, idx, runs) {
    let n = 0; for (let r = 0; r < runs.length; r += 4) n += runs[r + 1] / 3;
    const tri = new Uint32Array(n), mat = new Uint16Array(n), box = new Float32Array(n * 6), mid = new Float32Array(n * 3), order = new Uint32Array(n);
    let k = 0;
    for (let r = 0; r < runs.length; r += 4) for (let i = runs[r]; i < runs[r] + runs[r + 1]; i += 3) {
      const a = idx[i] * 3, b = idx[i + 1] * 3, c = idx[i + 2] * 3;
      for (let q = 0; q < 3; q++) { const x = pos[a + q], y = pos[b + q], z = pos[c + q], lo = x < y ? (x < z ? x : z) : y < z ? y : z, hi = x > y ? (x > z ? x : z) : y > z ? y : z; box[k * 6 + q] = lo; box[k * 6 + 3 + q] = hi; mid[k * 3 + q] = (lo + hi) / 2; }
      tri[k] = i; mat[k] = runs[r + 2] | (runs[r + 3] << 14); order[k] = k; k++;
    }
    let out = new Float32Array(16 * Math.max(2, n)), nodes = 0; const B = 12, cnt = new Int32Array(B), bb = new Float32Array(B * 6), right = new Float32Array(B), lo = [0, 0, 0], hi = [0, 0, 0];
    const bounds = (from, to, at) => {
      let a = 1e30, b = 1e30, c = 1e30, d = -1e30, e = -1e30, f = -1e30;
      for (let i = from; i < to; i++) { const o = order[i] * 6; if (box[o] < a) a = box[o]; if (box[o + 1] < b) b = box[o + 1]; if (box[o + 2] < c) c = box[o + 2]; if (box[o + 3] > d) d = box[o + 3]; if (box[o + 4] > e) e = box[o + 4]; if (box[o + 5] > f) f = box[o + 5]; }
      const p = 1e-5; out[at] = a - p; out[at + 1] = b - p; out[at + 2] = c - p; out[at + 3] = d + p; out[at + 4] = e + p; out[at + 5] = f + p;
    };
    const half = (x, y, z) => x * y + y * z + z * x;
    // Where to part a range, or -1 to keep it together.
    const cut = (from, to, depth) => {
      // Of many triangles some tell enough.
      const c = to - from, skip = c > 2048 ? (c >> 10) | 1 : 1; lo[0] = lo[1] = lo[2] = 1e30; hi[0] = hi[1] = hi[2] = -1e30;
      for (let i = from; i < to; i += skip) { const o = order[i] * 3; for (let q = 0; q < 3; q++) { const v = mid[o + q]; if (v < lo[q]) lo[q] = v; if (v > hi[q]) hi[q] = v; } }
      let best = 1e30, axis = -1, at = 0, whole = 0; const deep = depth > 26;
      if (!deep) for (let q = 0; q < 3; q++) {
        const w = hi[q] - lo[q]; if (w < 1e-7) continue; const s = B / w * 0.99999; cnt.fill(0); for (let i = 0; i < B; i++) { bb[i * 6] = bb[i * 6 + 1] = bb[i * 6 + 2] = 1e30; bb[i * 6 + 3] = bb[i * 6 + 4] = bb[i * 6 + 5] = -1e30; }
        for (let i = from; i < to; i += skip) { const t = order[i], b = ((mid[t * 3 + q] - lo[q]) * s) | 0, o = t * 6, j = b * 6; cnt[b]++; if (box[o] < bb[j]) bb[j] = box[o]; if (box[o + 1] < bb[j + 1]) bb[j + 1] = box[o + 1]; if (box[o + 2] < bb[j + 2]) bb[j + 2] = box[o + 2]; if (box[o + 3] > bb[j + 3]) bb[j + 3] = box[o + 3]; if (box[o + 4] > bb[j + 4]) bb[j + 4] = box[o + 4]; if (box[o + 5] > bb[j + 5]) bb[j + 5] = box[o + 5]; }
        let a = 1e30, b = 1e30, d = 1e30, e = -1e30, f = -1e30, g = -1e30, m = 0;
        for (let i = B - 1; i > 0; i--) { const j = i * 6; m += cnt[i]; if (bb[j] < a) a = bb[j]; if (bb[j + 1] < b) b = bb[j + 1]; if (bb[j + 2] < d) d = bb[j + 2]; if (bb[j + 3] > e) e = bb[j + 3]; if (bb[j + 4] > f) f = bb[j + 4]; if (bb[j + 5] > g) g = bb[j + 5]; right[i] = m ? m * half(e - a, f - b, g - d) : 0; }
        a = b = d = 1e30; e = f = g = -1e30; m = 0;
        for (let i = 0; i < B - 1; i++) { const j = i * 6; m += cnt[i]; if (bb[j] < a) a = bb[j]; if (bb[j + 1] < b) b = bb[j + 1]; if (bb[j + 2] < d) d = bb[j + 2]; if (bb[j + 3] > e) e = bb[j + 3]; if (bb[j + 4] > f) f = bb[j + 4]; if (bb[j + 5] > g) g = bb[j + 5]; if (!m || m === c) continue; const v = m * half(e - a, f - b, g - d) + right[i + 1]; if (v < best) { best = v; axis = q; at = i; } }
        if (c <= 4 && !whole) { let x = 1e30, y = 1e30, z = 1e30, X = -1e30, Y = -1e30, Z = -1e30; for (let i = from; i < to; i++) { const o = order[i] * 6; x = Math.min(x, box[o]); y = Math.min(y, box[o + 1]); z = Math.min(z, box[o + 2]); X = Math.max(X, box[o + 3]); Y = Math.max(Y, box[o + 4]); Z = Math.max(Z, box[o + 5]); } whole = half(X - x, Y - y, Z - z); }
      }
      if (axis < 0) { if (c <= 4) return -1; return (from + to) >> 1; }
      if (c <= 4 && best + whole * 1.1 >= whole * c) return -1;
      const s = B / (hi[axis] - lo[axis]) * 0.99999, o = lo[axis]; let i = from, j = to - 1;
      while (i <= j) { if ((((mid[order[i] * 3 + axis] - o) * s) | 0) <= at) i++; else { const t = order[i]; order[i] = order[j]; order[j] = t; j--; } }
      return i === from || i === to ? (from + to) >> 1 : i;
    };
    const ref = (from, to, depth) => {
      const m = to - from > 1 ? cut(from, to, depth) : -1; if (m < 0) return -(from * 4 + (to - from));
      const id = nodes++, o = id * 16; bounds(from, m, o); bounds(m, to, o + 6);
      const a = ref(from, m, depth + 1), b = ref(m, to, depth + 1); out[o + 12] = a; out[o + 13] = b; return id;
    };
    if (ref(0, n, 0) < 0) { bounds(0, n, 0); out[6] = out[7] = out[8] = 1e9; out[9] = out[10] = out[11] = 1e9; out[12] = -n; out[13] = -n; nodes = 1; }
    const tris = nodes * 4, mats = Math.ceil((tris + n * 3) / 2048) * 2048, data = new Float32Array((mats + 2048) * 4), word = new Uint32Array(data.buffer); data.set(out.subarray(0, nodes * 16));
    // Beside each corner stands its number, with a part of the material's number
    // in the bits above: 23 bits for a point (8 million), 14 for the material,
    // one for `light goes through`. Always a plain float, so no card alters it.
    const say = (at, v, k) => { word[at] = (v | ((64 + k) << 23)) >>> 0; };
    for (let i = 0; i < n; i++) {
      const t = order[i], f = tri[t], m = mat[t] & 16383, a = idx[f], b = idx[f + 1], c = idx[f + 2], o = (tris + i * 3) * 4, x = pos[a * 3], y = pos[a * 3 + 1], z = pos[a * 3 + 2];
      data[o] = x; data[o + 1] = y; data[o + 2] = z; say(o + 3, a, m & 63); data[o + 4] = pos[b * 3] - x; data[o + 5] = pos[b * 3 + 1] - y; data[o + 6] = pos[b * 3 + 2] - z; say(o + 7, b, m >> 6);
      data[o + 8] = pos[c * 3] - x; data[o + 9] = pos[c * 3 + 1] - y; data[o + 10] = pos[c * 3 + 2] - z; say(o + 11, c, mat[t] >> 14);
    }
    return { data, tris, mats, nodes, count: n };
  }

  // In a worker when the browser lets this page have one, else right here.
  let hand = null, asked = 0; const open = new Map();
  const worker = () => {
    if (hand !== null) return hand;
    try {
      const u = URL.createObjectURL(new Blob([`onmessage=(e)=>{const grow=${grow};const q=e.data,r=grow(q.pos,q.idx,q.runs);r.id=q.id;postMessage(r,[r.data.buffer]);}`], { type: 'text/javascript' }));
      hand = new Worker(u); hand.onmessage = (e) => { const f = open.get(e.data.id); open.delete(e.data.id); if (f) f.ok(e.data); };
      hand.onerror = (e) => { e.preventDefault(); hand = false; for (const f of open.values()) f.again(); open.clear(); };
    } catch (e) { hand = false; }
    return hand;
  };
  BV.growTree = (pos, idx, runs) => new Promise((ok) => {
    const here = () => setTimeout(() => ok(grow(pos, idx, runs)), 0), w = worker(); if (!w) { here(); return; }
    const id = ++asked; open.set(id, { ok, again: here }); w.postMessage({ id, pos, idx, runs });
  });

  // What stands beside the corners of a triangle: their numbers.
  const words = (tree) => tree.words || (tree.words = new Uint32Array(tree.data.buffer, tree.data.byteOffset, tree.data.length));
  BV.corners = (tree, tri) => { const w = words(tree); return [w[tri + 3] & 0x7fffff, w[tri + 7] & 0x7fffff, w[tri + 11] & 0x7fffff]; };
  // The nearest solid place along a ray, worked out here and not on the card.
  BV.cast = (tree, o, d, far = 1e9, clear = false) => {
    const W = words(tree), last = (tree.most || 256) - 1, D = tree.data, k = d.map((x) => 1 / (Math.abs(x) < 1e-9 ? 1e-9 : x)), stack = [0]; let best = far, out = null;
    const into = (at) => { let a = 0, b = best; for (let q = 0; q < 3; q++) { let x = (D[at + q] - o[q]) * k[q], y = (D[at + 3 + q] - o[q]) * k[q]; if (x > y) { const t = x; x = y; y = t; } if (x > a) a = x; if (y < b) b = y; } return a <= b ? a : -1; };
    while (stack.length) {
      const r = stack.pop();
      if (r >= 0) { const p = r * 16, a = into(p), b = into(p + 6); if (a >= 0 && b >= 0) { if (a < b) stack.push(D[p + 13], D[p + 12]); else stack.push(D[p + 12], D[p + 13]); } else if (a >= 0) stack.push(D[p + 12]); else if (b >= 0) stack.push(D[p + 13]); continue; }
      const q = -r - 1, first = q >> 2, n = (q & 3) + 1;
      for (let i = first; i < first + n; i++) {
        const t = (tree.tris + i * 3) * 4; if (!clear && (W[t + 11] >>> 23) & 1) continue;
        const e1 = [D[t + 4], D[t + 5], D[t + 6]], e2 = [D[t + 8], D[t + 9], D[t + 10]], p = V.cross(d, e2), det = V.dot(e1, p); if (Math.abs(det) < 1e-14) continue;
        const s = [o[0] - D[t], o[1] - D[t + 1], o[2] - D[t + 2]], u = V.dot(s, p) / det; if (u < 0 || u > 1) continue; const c = V.cross(s, e1), v = V.dot(d, c) / det; if (v < 0 || u + v > 1) continue;
        const w = V.dot(e2, c) / det, rear = det < 0; if (w > 1e-5 && (w < best ? !(rear && out && !out.back && w > best - 1e-5) : out && out.back && !rear && w < best + 1e-5)) { best = w; out = { t: w, back: rear, b: [u, v], tri: t, mat: Math.min(last, ((W[t + 3] >>> 23) & 63) + ((W[t + 7] >>> 23) & 63) * 64) }; }
      }
    }
    return out;
  };

  // The same on the card. `uTree`: where triangles and materials begin.
  BV.TREE = `
uniform sampler2D tTree;uniform ivec2 uTree;
vec4 leaf(int i){return texelFetch(tTree,ivec2(i&2047,i>>11),0);}
struct Hit{float t;vec2 b;ivec3 v;int mat;bool back;};
// The nearest solid place along a ray, or with \`some\` only whether there is
// one. Glass on the way colours the light.
bool meet(vec3 o,vec3 d,float far,bool some,out Hit h,out vec3 tint){
 vec3 k=1./mix(d,vec3(1e-7),vec3(lessThan(abs(d),vec3(1e-7)))),ok=o*k;int stack[32];int top=0,at=0;bool got=false;h.t=far;h.b=vec2(0);h.v=ivec3(0);h.mat=0;h.back=false;tint=vec3(1);
 for(int i=0;i<700;i++){
  if(at>=0){
   vec4 a=leaf(at*4),b=leaf(at*4+1),c=leaf(at*4+2),e=leaf(at*4+3);
   vec3 l0=a.xyz*k-ok,h0=vec3(a.w,b.xy)*k-ok,l1=vec3(b.zw,c.x)*k-ok,h1=c.yzw*k-ok,m0=min(l0,h0),M0=max(l0,h0),m1=min(l1,h1),M1=max(l1,h1);
   float n0=max(max(m0.x,m0.y),max(m0.z,0.)),n1=max(max(m1.x,m1.y),max(m1.z,0.));
   bool in0=n0<=min(min(M0.x,M0.y),min(M0.z,h.t)),in1=n1<=min(min(M1.x,M1.y),min(M1.z,h.t));
   int c0=int(e.x),c1=int(e.y);
   if(in0&&in1){bool swap=n1<n0;at=swap?c1:c0;stack[top]=swap?c0:c1;top++;continue;}
   if(in0){at=c0;continue;}
   if(in1){at=c1;continue;}
  }else{
   int q=-at-1,first=q>>2,n=(q&3)+1;
   for(int j=0;j<n;j++){
    int t=uTree.x+(first+j)*3;vec4 v=leaf(t),e1=leaf(t+1),e2=leaf(t+2);vec3 p=cross(d,e2.xyz);float det=dot(e1.xyz,p);
    if(abs(det)<1e-14)continue;
    float inv=1./det;vec3 s=o-v.xyz;float x=dot(s,p)*inv;vec3 r=cross(s,e1.xyz);float y=dot(d,r)*inv,z=dot(e2.xyz,r)*inv;
    if(x<0.||y<0.||x+y>1.||z<=0.||z>h.t+1e-5)continue;
    int w0=floatBitsToInt(v.w),w1=floatBitsToInt(e1.w),w2=floatBitsToInt(e2.w),m=((w0>>23)&63)+((w1>>23)&63)*64;
    // Behind seven leaves it is dark: no need to look for the next ones.
    if(((w2>>23)&1)==1){if(z<h.t)tint*=leaf(uTree.y+m*4+2).rgb;if(max(tint.r,max(tint.g,tint.b))<.012){tint=vec3(0);return some||got;}continue;}
    // Where two faces lie in one place, the one that looks this way counts.
    bool rear=det<0.;if(z>=h.t?!h.back||rear:rear&&got&&!h.back&&z>h.t-1e-5)continue;
    got=true;if(some)return true;
    h.t=z;h.b=vec2(x,y);h.v=ivec3(w0,w1,w2)&8388607;h.mat=m;h.back=rear;
   }
  }
  if(top==0)break;
  top--;at=stack[top];
 }
 return got;}
`;
})();
