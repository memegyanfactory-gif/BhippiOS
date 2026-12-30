// The light in a room one can stand in: a bridge, a hangar, a saloon. Its walls
// are a few big pieces, so their corners cannot hold the light as the many
// points of a car's cabin do. It is worked out at places all over the room, by
// rays on the card: from the lamps in it, through its windows and doors, from
// where the sun falls on its floor, and off its walls three times over. Every
// place knows how light it is towards six sides, by day and from the lamps
// apart; a surface asks the places before it.
'use strict';
(() => {
  const BV = window.BV, { V, S } = BV, LUM = [0.2126, 0.7152, 0.0722], lum = (c) => c[0] * LUM[0] + c[1] * LUM[1] + c[2] * LUM[2], PLACES = 6000, STOREYS = 18000;

  // Many rays in one go: `uA` holds, three to a ray, where it goes or comes from
  // and how wide that is, which way it faces, and how bright it is.
  const MANY = 32, HEAD = BV.TREE + BV.S.VOL + `
uniform vec4 uA[${MANY * 3}];uniform int uMany;uniform vec3 uFloorL;uniform float uRowsP;uniform samplerCube tEnv;uniform sampler2D tPts;
layout(location=0)out vec4 o0;layout(location=1)out vec4 o1;layout(location=2)out vec4 o2;layout(location=3)out vec4 o3;layout(location=4)out vec4 o4;layout(location=5)out vec4 o5;layout(location=6)out vec4 o6;
vec4 pt(int v,int k){return texelFetch(tPts,ivec2(v&1023,(v>>10)+int(uRowsP)*k),0);}
// This pixel's place in the room.
vec3 place(){ivec2 i=ivec2(gl_FragCoord.xy);int n=int(uVolN.x);return uVolLo+(vec3(i.x%n,i.y,i.x/n)+.5)*uVolC;}
void give(vec3 d,vec4 l){o0+=l*max(d.x,0.);o1+=l*max(-d.x,0.);o2+=l*max(d.y,0.);o3+=l*max(-d.y,0.);o4+=l*max(d.z,0.);o5+=l*max(-d.z,0.);}
vec4 back(Hit h,out vec3 n){vec3 k=vec3(1.-h.b.x-h.b.y,h.b),a=vec3(0);n=vec3(0);for(int j=0;j<3;j++){n+=pt(h.v[j],0).xyz*k[j];a+=pt(h.v[j],1).rgb*k[j];}n=normalize(n);return vec4(a,dot(a,vec3(.2126,.7152,.0722)));}
vec3 outside(Hit h){vec3 k=vec3(1.-h.b.x-h.b.y,h.b),e=vec3(0);for(int j=0;j<3;j++)e+=pt(h.v[j],2).rgb*k[j];return e;}
vec3 sky(vec3 d){return mix(textureLod(tEnv,d,3.5).rgb,uFloorL,smoothstep(.02,-.10,d.y));}
void ray(vec3 p,vec3 D,float W,vec3 N,vec4 C);
void main(){o0=o1=o2=o3=o4=o5=o6=vec4(0);vec3 p=place();for(int i=0;i<uMany;i++)ray(p,uA[i*3].xyz,uA[i*3].w,uA[i*3+1].xyz,uA[i*3+2]);}
`;
  // Is the way to the next place free?
  S.roomLinkF = HEAD + `void ray(vec3 p,vec3 D,float W,vec3 N,vec4 C){Hit h;vec3 c;bool shut=meet(p,normalize(D),length(D),true,h,c);if(!shut&&min(c.r,min(c.g,c.b))>=.999)o0+=C;}`;
  // From one place that shines, a lamp or a spot the sun has lit.
  S.roomLampF = HEAD + `void ray(vec3 p,vec3 D,float W,vec3 N,vec4 C){vec3 q=D-p;float l=dot(q,q),t=sqrt(l);q/=t;float s=N==vec3(0)?1.:-dot(N,q);if(s<=.004)return;Hit h;vec3 c;if(meet(p,q,t-.02,true,h,c))return;give(q,C*vec4(c,c.g)*(s/(l+W)));}`;
  // Through a place on a window: what one sees there, the sky or what the
  // vehicle itself shows in the sun.
  S.roomPaneF = HEAD + `void ray(vec3 p,vec3 D,float W,vec3 N,vec4 C){vec3 q=D-p;float l=dot(q,q),t=sqrt(l);q/=t;float s=-dot(N,q);if(s<=.004)return;Hit h;vec3 c,n;bool got=meet(p,q,1e9,false,h,c);if(got&&h.t<t-.02)return;
 vec3 e;if(got){vec4 a=back(h,n);e=a.rgb*outside(h)/3.14159;}else e=sky(q);give(q,vec4(e*c,0.)*(s*W/(l+.5*W)));}`;
  // What comes from one direction: off a wall, or through a door.
  S.roomF = HEAD + `void ray(vec3 p,vec3 D,float W,vec3 N,vec4 C){Hit h;vec3 c,n;vec4 l=vec4(0);float bad=0.,free=0.;
 if(meet(p,D,1e9,false,h,c)){vec4 a=back(h,n);vec3 q=p+D*h.t,r=.3*uVolC;if(h.back)bad=1.;if(dot(n,D)>0.)n=-n;
  bool here=all(greaterThan(q,uVolLo-r))&&all(lessThan(q,uVolLo+uVolN*uVolC+r));
  if(min(c.r,min(c.g,c.b))>.999||C.x<.5){l=(here?roomLight(q,n):vec4(outside(h),0.))*a/3.14159;if(h.back)l*=.3;}
 }else if(min(c.r,min(c.g,c.b))>.999||C.x<.5){l.rgb=sky(D)*c;free=1.;}
 give(D,l*W);o6+=vec4(bad*C.w,free*C.w,0.,0.);}`;

  const ways = (n, turn) => Array.from({ length: n }, (_, i) => { const y = 1 - (2 * i + 1) / n, r = Math.sqrt(1 - y * y), a = i * 2.39996323 + turn; return [r * Math.cos(a), y, r * Math.sin(a)]; });

  class Room {
    constructor(car, eye, to) {
      this.car = car; this.eye = [...eye]; this.to = to; const t = car.tree, box = car.inBox, far = 1.3 * V.len(V.sub(box.hi, box.lo)), lo = [...eye], hi = [...eye], over = [0, 0, 0, 0]; let free = 0, pane = 0;
      // As far as one sees from here. Long halls need more looks along them.
      const all = ways(620, 0.4); for (let k = 0; k < 3; k++) for (const s of [1, -1]) for (let i = 0; i < 26; i++) { const r = 0.006 * Math.pow(1.17, i), a = i * 2.39996, d = [0, 0, 0]; d[k] = s; d[(k + 1) % 3] = r * Math.cos(a); d[(k + 2) % 3] = r * Math.sin(a); all.push(V.unit(d)); }
      for (const d of all) { const h = BV.cast(t, eye, d, far, true); if (Math.abs(d[1]) > 0.6) { const k = d[1] > 0 ? 0 : 2; over[k + 1]++; if (h) over[k]++; } if (!h) free++; else if (car.mats[h.mat].clear) pane++; if (!h || !car.matIn[h.mat]) continue; for (let k = 0; k < 3; k++) { const x = eye[k] + d[k] * h.t; if (x < lo[k]) lo[k] = x; if (x > hi[k]) hi[k] = x; } }
      // An eye a little above or beside what lies inside belongs to the room as well.
      this.lo = lo.map((x, k) => Math.min(eye[k], Math.max(x, box.lo[k])) - 0.03); this.hi = hi.map((x, k) => Math.max(eye[k], Math.min(x, box.hi[k])) + 0.03); this.size = V.sub(this.hi, this.lo); this.gap = free / all.length;
      // It has a floor and a ceiling. A car's cabin keeps its light at its points.
      this.wide = this.gap < 0.35 && over[0] > 0.85 * over[1] && over[2] > 0.85 * over[3] && (Math.max(...this.size) > 4.4 || pane < 2); this.shut = pane < 2 && !free; this.done = this.ready = false; this.key = null;
    }
    has(p, more = 0.3) { return p.every((x, k) => x > this.lo[k] - more && x < this.hi[k] + more) && (!this.ok || !!this.ok[this.index(...p.map((x, k) => Math.max(0, Math.min(this.n[k] - 1, Math.floor((x - this.lo[k]) / this.c[k])))))]); }
    // How deep in it a place is, 0 to 1.
    deep(p) { const d = Math.max(0, Math.min(1, Math.min(...p.map((x, k) => Math.min(x - this.lo[k], this.hi[k] - x))) / 0.22)); return d * d * (3 - 2 * d); }
    // What lies round a corner, or under a gallery, belongs to it too: looked for
    // from places on all that one sees from the seat, and once more from there.
    // A door may stand open, so it never gets very much bigger.
    widen() {
      const car = this.car, t = car.tree, box = car.inBox, far = 1.3 * V.len(this.size), most = this.size.map((x) => Math.max(5, 0.7 * x)), lo0 = this.lo, hi0 = this.hi; let lo = [...lo0], hi = [...hi0], from = [this.eye];
      const look = (eye, ds, out) => { for (const d of ds) { const h = BV.cast(t, eye, d, far, true); if (!h || h.back || !car.matIn[h.mat] || car.mats[h.mat].clear) continue; const p = eye.map((x, k) => x + d[k] * h.t); if (p.some((x, k) => x < lo0[k] - most[k] || x > hi0[k] + most[k] || x < box.lo[k] - 0.05 || x > box.hi[k] + 0.05)) continue; for (let k = 0; k < 3; k++) { if (p[k] - 0.03 < lo[k]) lo[k] = p[k] - 0.03; if (p[k] + 0.03 > hi[k]) hi[k] = p[k] + 0.03; } out.push(eye.map((x, k) => x + d[k] * (h.t - Math.min(0.3, 0.3 * h.t)))); } };
      for (let round = 0; round < 3; round++) {
        const seen = []; from.forEach((p, i) => look(p, ways(round ? 56 : 320, 0.7 + round + i), seen));
        // Some of them, far from each other.
        const side = 0.22 * Math.cbrt((hi[0] - lo[0]) * (hi[1] - lo[1]) * (hi[2] - lo[2])), got = new Map(); for (const p of seen) { const key = p.map((x) => Math.floor(x / side)).join(); if (!got.has(key)) got.set(key, p); } from = [...got.values()]; if (from.length > 36) { const k = from.length / 36; from = Array.from({ length: 36 }, (_, i) => from[Math.floor(i * k)]); }
      }
      this.lo = lo; this.hi = hi; this.size = V.sub(hi, lo);
    }
    // How its places lie.
    plan() {
      this.widen(); const L = this.size, room = L[0] * L[1] * L[2], s = Math.max(0.10, Math.cbrt(room / Math.max(PLACES, Math.min(STOREYS, room / 0.11)))); this.n = L.map((x, k) => Math.max(k === 1 ? 5 : 3, Math.min(k === 1 ? 24 : 96, Math.round(x / s)))); this.c = L.map((x, k) => x / this.n[k]);
      const [a, b, c] = this.n; this.w = a * c; this.h = b; this.count = a * b * c; this.values = { uVolLo: this.lo, uVolN: this.n, uVolC: this.c };
    }
    at(i) { const [a, b] = this.n, x = i % a, r = Math.floor(i / a), z = r % this.n[2], y = Math.floor(r / this.n[2]); return [x, y, z].map((v, k) => this.lo[k] + (v + 0.5) * this.c[k]); }
    index(x, y, z) { return y * this.w + z * this.n[0] + x; }

    // All places on lamps and windows that light it.
    gather(place) {
      const car = this.car, t = car.tree, pos = car.posed || car.glb.pos, idx = car.glb.idx, r = BV.chance(7), work = [], near = (p) => p.every((x, k) => x > this.lo[k] - 0.6 && x < this.hi[k] + 0.6);
      const spread = (tris, N, f) => { let all = 0, sum = 0, i = 0; for (const q of tris) all += q.s; N = Math.min(N, tris.length * 4); for (const q of tris) { sum += q.s; while (i < N && sum >= ((i + 0.5) / N) * all) { i++; let u = r(), v = r(); if (u + v > 1) { u = 1 - u; v = 1 - v; } f(V.add(q.p[0], V.add(V.mul(V.sub(q.p[1], q.p[0]), u), V.mul(V.sub(q.p[2], q.p[0]), v))), q, all / N); } } };
      const take = (want) => { const out = []; for (const q of car.list) { const m = car.mats[q.mat]; if (!want(m, q)) continue; for (let i = q.first; i < q.first + q.count; i += 3) { const p = [0, 1, 2].map((k) => { const v = idx[i + k] * 3; return [pos[v], pos[v + 1], pos[v + 2]]; }); if (!near(p[0])) continue; const n = V.cross(V.sub(p[1], p[0]), V.sub(p[2], p[0])), s = V.len(n) / 2; if (s > 1e-7) out.push({ p, n: V.mul(n, 0.5 / s), s, m }); } } return out; };
      // Its lamps, all in one colour; where they are only small lights, some
      // more under its ceiling that one does not see.
      const glow = (m) => (m.does && m.does.day) || (m.lit && !m.screen ? m.emit : null), lamps = take((m, q) => q.inside && !m.clear && !m.screen && !!glow(m)); const col = [0, 0, 0]; let much = 0, area = 0;
      for (const q of lamps) { const e = glow(q.m), k = q.s; area += k; much += lum(e) * k; for (let c = 0; c < 3; c++) col[c] += e[c] * k; }
      this.own = area > 0.004 * this.size[0] * this.size[2]; this.colour = this.own ? col.map((x) => x / much) : [1.13, 0.98, 0.80];
      if (this.own) { for (const q of lamps) q.s *= lum(glow(q.m)); spread(lamps, 380, (p, q, w) => work.push({ kind: 1, d: V.add(p, V.mul(q.n, 0.004)), n: q.n, c: [0, 0, 0, w], w: 0.3 * w / lum(glow(q.m)) })); }
      // Its windows. A second sheet of glass takes its share of the area.
      const glass = take((m, q) => m.clear && !q.inside && !q.group.wheel && !/lens|lamp|optic|light/i.test(m.name)); this.panes = glass.length > 0;
      spread(glass, 300, (p, q, w) => { let sheets = 1; for (const s of [1, -1]) { const h = BV.cast(t, V.add(p, V.mul(q.n, 0.0006 * s)), V.mul(q.n, s), 0.03, true); if (h && car.mats[h.mat].clear) sheets++; } const T = BV.Car.through(q.m).map((c) => Math.pow(c, sheets)); for (const s of [1, -1]) work.push({ kind: 2, d: p, n: V.mul(q.n, s), c: [...T, 0], w: w / sheets }); });
      // Where the sun falls: every place that sees it stands for a piece of a beam.
      if (place.p.sun) {
        const S_ = place.sun, down = V.mul(S_, -1), cell = this.c[0] * this.c[1] * this.c[2], got = new Map(), D = t.data, nor = car.glb.nor, lin = (x) => BV.toLinear(x / 255), step = Math.max(1, Math.ceil(this.count / 9000)), out = (p, d) => Math.min(...[0, 1, 2].map((k) => (Math.abs(d[k]) < 1e-6 ? 1e9 : ((d[k] > 0 ? this.hi[k] : this.lo[k]) - p[k]) / d[k])));
        for (let i = 0; i < this.count; i += step) {
          if (!this.ok[i]) continue; const p = this.at(i); if (BV.cast(t, p, S_)) continue; const g = BV.cast(t, p, S_, 1e9, true), b = BV.cast(t, p, down); if (!b || b.back || !car.matIn[b.mat]) continue;
          const T = g ? BV.Car.through(car.mats[g.mat]) : [1, 1, 1], long = Math.max(0.2 * Math.cbrt(cell), Math.min(g ? g.t : 1e9, out(p, S_)) + b.t), q = V.add(p, V.mul(down, b.t)), v = BV.corners(t, b.tri), w = [1 - b.b[0] - b.b[1], ...b.b], n = [0, 0, 0], a = [0, 0, 0];
          v.forEach((o, j) => { for (let k = 0; k < 3; k++) { n[k] += w[j] * nor[o * 4 + k]; a[k] += w[j] * lin(car.tint[o * 4 + k]); } }); const u = car.mats[b.mat].u, N = V.unit(n), flux = (cell * step) / long, f = [0, 1, 2].map((k) => (flux * T[k] * place.sunC[k] * a[k] * u[k]) / Math.PI), e = f[0] + f[1] + f[2]; if (!(e > 0)) continue;
          const wide = 1.4 * Math.max(...this.c), key = [...q.map((x) => Math.round(x / wide)), ...N.map((x) => Math.round(x * 1.2))].join(), o = got.get(key) || got.set(key, { e: 0, p: [0, 0, 0], n: [0, 0, 0], c: [0, 0, 0], a: 0 }).get(key); o.e += e; o.p = V.add(o.p, V.mul(q, e)); o.n = V.add(o.n, V.mul(N, e)); o.c = V.add(o.c, f); o.a += flux;
        }
        const all = [...got.values()].sort((a, b) => b.e - a.e), sum = all.reduce((s, q) => s + q.e, 0), some = all.slice(0, 90), k = sum / Math.max(1e-9, some.reduce((s, q) => s + q.e, 0)); this.beams = some.length;
        for (const q of some) work.push({ kind: 1, d: V.add(V.mul(q.p, 1 / q.e), V.mul(V.unit(q.n), 0.03)), n: V.unit(q.n), c: [...V.mul(q.c, k), 0], w: 0.3 * q.a + 0.01 });
      }
      return work;
    }

    // What its lamps leave in the dark gets light from some that nobody sees, all
    // of it where it has none.
    more() {
      const N = this.count, step = [0, 2].map((k) => Math.max(1, Math.round(Math.max(1.8, 0.7 * this.size[1]) / this.c[k]))), far = 0.5 * Math.hypot(step[0] * this.c[0], step[1] * this.c[2]), has = [], work = [], y = Math.round(0.70 * this.n[1] - 0.5);
      const at = (i) => { let s = 0; for (let k = 0; k < 6; k++) s += this.first[k][i * 4 + 3] / 6; return s; }; for (let i = 0; i < N; i += 3) if (this.ok[i]) has.push(at(i)); has.sort((a, b) => a - b); const want = this.own ? 0.5 * has[Math.floor(0.75 * has.length)] : 0;
      for (let x = step[0] >> 1; x < this.n[0]; x += step[0]) for (let z = step[1] >> 1; z < this.n[2]; z += step[1]) { const i = this.index(x, y, z); if (!this.ok[i]) continue; const I = this.own ? 4 * far * far * (want - at(i)) : 0.12; if (I > 1e-6) work.push({ kind: 1, d: this.at(i), n: [0, 0, 0], c: [0, 0, 0, I], w: 0.4 }); }
      return work;
    }

    // Starts anew for a place; `step` does a part of the work, true when it is done.
    start(place, key) {
      const g = this.car.g; this.key = key; this.seenAs = null; this.place = place; this.done = false; this.phase = 0; this.work = null; if (!this.n) this.plan(); this.drop();
      this.t = Array.from({ length: 14 }, () => g.texture({ w: this.w, h: this.h, format: 'RGBA16F', nearest: true })); this.f = [g.target(this.t.slice(0, 7)), g.target(this.t.slice(7))]; this.clear(0); this.clear(1);
      if (!this.vol) this.vol = g.texture({ w: this.w, h: this.h * 7, format: 'RGBA16F' });
    }
    clear(i) { const gl = this.car.g.gl; gl.bindFramebuffer(gl.FRAMEBUFFER, this.f[i]); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT); }
    drop() { const gl = this.car.g.gl; if (this.t) for (const t of this.t) gl.deleteTexture(t); if (this.f) for (const f of this.f) gl.deleteFramebuffer(f); if (this.t) this.car.g.forget(); this.t = this.f = null; }
    free() { this.drop(); const gl = this.car.g.gl; for (const k of ['vol', 'seen', 'sharp']) if (this[k]) { gl.deleteTexture(this[k]); this[k] = null; } this.car.g.forget(); this.ready = false; this.seenAs = null; }
    // All of a frame at once: the page waits for the card one time, not seven.
    read(i, n) { return this.car.g.ask(this.f[i], this.w, this.h, Array.from({ length: n }, (_, k) => k)).take(); }
    pass(list) {
      const car = this.car, g = car.g, gl = g.gl, F = { 0: S.roomLinkF, 1: S.roomLampF, 2: S.roomPaneF, 3: S.roomF };
      gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); g.bind('tTree', car.tTree); g.bind('tPts', car.tPts); g.bind('tEnv', this.place.cube, true); g.bind('tVol', this.vol); let now = -1, p;
      const A = new Float32Array(MANY * 12); for (let i = 0; i < list.length; ) {
        const q = list[i]; g.into(this.f[q.to || 0], this.w, this.h); if (q.kind !== now) { now = q.kind; p = g.use(g.program(S.fill, F[now]), { ...this.values, uTree: car.treeAt, uRowsP: car.rows, uFloorL: this.place.floorL }); }
        let n = 0; for (; n < MANY && i < list.length && list[i].kind === now; n++, i++) { const l = list[i]; A.set(l.d, n * 12); A[n * 12 + 3] = l.w || 0; A.set(l.n || [0, 0, 0], n * 12 + 4); A.set(l.c, n * 12 + 8); } g.put(p, { uA: A, uMany: n }); g.fill();
      }
      gl.disable(gl.BLEND);
    }
    step(n) {
      if (this.done) return true;
      if (!this.work) {
        const c = this.c; if (this.phase === 0) this.work = [0, 1, 2].map((k) => { const d = [0, 0, 0]; d[k] = c[k]; return { kind: 0, d, c: [+(k === 0), +(k === 1), +(k === 2), 0] }; });
        else if (this.phase === 1) this.work = this.gather(this.place);
        else if (this.phase === 2) this.work = this.more();
        else { const D = [0, 0, 0, 44, 84, 168][this.phase]; this.clear(1); this.work = ways(D, this.phase).map((d) => ({ kind: 3, to: 1, d, c: [this.panes ? 1 : 0, 0, 0, this.phase === 3 ? 1 / D : 0], w: (4 * Math.PI) / D })); }
        this.i = 0;
      }
      const some = this.work.slice(this.i, this.i + n); this.pass(some); this.i += some.length; if (this.i < this.work.length) return false; this.work = null;
      if (this.phase === 0) { this.reach(this.read(0, 1)[0]); this.clear(0); } else {
        if (this.phase < 3) this.first = this.read(0, 6); let more = null; if (this.phase === 1) { this.phase++; return n > 300 ? this.step(n) : false; }
        if (this.phase > 2) { more = this.read(1, this.phase === 3 ? 7 : 6); if (this.phase === 3) { const s = more[6]; this.spill = null; // Behind a wall, or out in the open before a door.
          for (let i = 0; i < this.count; i++) if (s[i * 4] > 0.30 || s[i * 4 + 1] > 0.42) this.ok[i] = 0; } }
        this.fill(more);
      }
      // Light straight from lamps and windows is enough for a first look.
      if (this.phase > 1) this.ready = true; if (this.phase === 5) { this.drop(); this.first = this.spill = null; this.done = true; return true; }
      this.phase++; return n > 300 ? this.step(n) : false;
    }
    // What one sees from the seat tells how bright the picture is taken: most of
    // it the way one looks, the rest all round. Lamps and windows do not count.
    meter() {
      const car = this.car, t = car.tree, D = t.data, nor = car.glb.nor, N = this.count, all = this.all, f = V.unit(this.to || [0, 0, 1]), side = V.unit(V.cross(f, [0, 1, 0])), up = V.cross(side, f), lin = (x) => BV.toLinear(x / 255);
      const rays = ways(90, 1.1).map((d) => [d, 0.35 / 90]); for (let i = 1; i <= 160; i++) rays.push([V.unit(V.add(f, V.add(V.mul(side, 1.5 * (BV.halton(i, 2) - 0.5)), V.mul(up, 0.85 * (BV.halton(i, 3) - 0.5))))), 0.65 / 160]);
      const sum = [0, 0, 0, 0], logs = [0, 0]; let W = 0, tint = 0;
      for (const [d, w] of rays) {
        const h = BV.cast(t, this.eye, d, 1e9, true); if (!h || h.back) continue; const m = car.mats[h.mat]; if (m.clear || m.lit || !car.matIn[h.mat]) continue; const p = V.add(this.eye, V.mul(d, h.t)), k = [1 - h.b[0] - h.b[1], ...h.b], n = [0, 0, 0]; let a = 0;
        BV.corners(t, h.tri).forEach((v, j) => { for (let c = 0; c < 3; c++) { n[c] += k[j] * nor[v * 4 + c]; a += k[j] * LUM[c] * lin(car.tint[v * 4 + c]) * m.u[c]; } });
        const q = V.unit(n), at = this.index(...p.map((x, c) => Math.max(0, Math.min(this.n[c] - 1, Math.floor((x - this.lo[c]) / this.c[c] + 0.6 * q[c]))))), e = [0, 0, 0, 0]; for (let c = 0; c < 3; c++) { const o = ((c * 2 + (q[c] < 0 ? 1 : 0)) * N + at) * 4; for (let x = 0; x < 4; x++) e[x] += q[c] * q[c] * all[o + x]; }
        W += w; tint += w * a; for (let c = 0; c < 4; c++) sum[c] += w * e[c]; logs[0] += w * Math.log(lum(e) + 1e-7); logs[1] += w * Math.log(e[3] + 1e-7);
      }
      W = Math.max(W, 1e-9); const day = sum.slice(0, 3).map((x) => x / W), l = Math.max(lum(day), 1e-9), k = Math.sqrt(Math.exp(logs[0] / W) / l); this.day = day.map((x) => x * Math.min(1, k)); this.lamp = Math.sqrt(Math.max(0, (sum[3] / W) * Math.exp(logs[1] / W))); this.tint = tint / W;
    }
    // Which places belong to the room: those one gets to from the eye without
    // going through a wall.
    reach(free) {
      this.spill = null;
      const [a, b, c] = this.n, ok = (this.ok = new Uint8Array(this.count)), q = [], cell = (x, k) => Math.max(0, Math.min(this.n[k] - 1, Math.floor((x - this.lo[k]) / this.c[k]))), e = this.eye.map(cell);
      for (let dz = -1; dz < 2; dz++) for (let dy = -1; dy < 2; dy++) for (let dx = -1; dx < 2; dx++) { const p = [e[0] + dx, e[1] + dy, e[2] + dz]; if (p.some((x, k) => x < 0 || x >= this.n[k])) continue; const i = this.index(...p), at = this.at(i), d = V.sub(at, this.eye), l = V.len(d); if (ok[i] || (l > 1e-6 && BV.cast(this.car.tree, this.eye, V.mul(d, 1 / l), l, true))) continue; ok[i] = 1; q.push(p); }
      while (q.length) { const [x, y, z] = q.pop(), i = this.index(x, y, z) * 4; for (const [k, s] of [[0, 1], [0, -1], [1, 1], [1, -1], [2, 1], [2, -1]]) { const p = [x, y, z]; p[k] += s; if (p[k] < 0 || p[k] >= this.n[k]) continue; const j = this.index(...p); if (ok[j] || !(s > 0 ? free[i + k] : free[j * 4 + k])) continue; ok[j] = 1; q.push(p); } }
    }
    // The six sides in one picture. Places in a wall or behind it take over what
    // the ones beside them have.
    fill(more) {
      const N = this.count, all = new Float32Array(N * 28), [a, b, c] = this.n; for (let k = 0; k < 6; k++) { const F = this.first[k], G = more && more[k]; for (let i = 0, o = k * N * 4; i < N * 4; i++, o++) all[o] = F[i] + (G ? G[i] : 0); }
      if (!this.spill) {
        const has = this.ok.slice(), list = []; for (let round = 0; round < 5; round++) {
          const add = []; for (let y = 0; y < b; y++) for (let z = 0; z < c; z++) for (let x = 0; x < a; x++) { const i = this.index(x, y, z); if (has[i]) continue; const by = []; for (let dz = -1; dz < 2; dz++) for (let dy = -1; dy < 2; dy++) for (let dx = -1; dx < 2; dx++) { const X = x + dx, Y = y + dy, Z = z + dz; if (X < 0 || Y < 0 || Z < 0 || X >= a || Y >= b || Z >= c) continue; const j = this.index(X, Y, Z); if (has[j]) by.push(j); } if (by.length) add.push([i, by]); }
          if (!add.length) break; for (const q of add) { has[q[0]] = 1; list.push(q); }
        } this.spill = { has, list };
      }
      const has = this.spill.has; for (const [i, by] of this.spill.list) for (let k = 0; k < 6; k++) for (let e = 0; e < 4; e++) { let s = 0; for (const j of by) s += all[(k * N + j) * 4 + e]; all[(k * N + i) * 4 + e] = s / by.length; }
      if (this.phase === 5) for (const [d, len, of] of [[1, a, (i) => (i % this.w) % a], [this.w, b, (i) => Math.floor(i / this.w)], [a, c, (i) => Math.floor((i % this.w) / a)]]) {
        const was = all.slice(); for (let i = 0; i < N; i++) { if (!has[i]) continue; const x = of(i), l = x > 0 && has[i - d] ? 1 : 0, r = x < len - 1 && has[i + d] ? 1 : 0; if (!l && !r) continue; for (let k = 0; k < 6; k++) for (let e = 0; e < 4; e++) { const o = (k * N + i) * 4 + e; all[o] = (2 * was[o] + (l ? was[o - d * 4] : 0) + (r ? was[o + d * 4] : 0)) / (2 + l + r); } }
      }
      for (let i = 0; i < N; i++) if (!has[i]) for (let k = 0; k < 6; k++) all.fill(0, (k * N + i) * 4, (k * N + i) * 4 + 4);
      for (let i = 0; i < N; i++) all[(6 * N + i) * 4] = this.ok[i];
      const g = this.car.g, gl = g.gl; gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, this.vol); gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, this.w, this.h * 7, gl.RGBA, gl.FLOAT, all); this.all = all;
      this.meter();
    }
  }
  BV.Room = Room;

  // What one sees from the eye to all six sides, for all that shines in there.
  BV.View.prototype.lookRound = function (car, place, room, values, prog, sky) {
    const as = room.key + (room.isLit() ? 1 : 0) + values.uVolL.map((x) => x.toPrecision(3)); if (room.seenAs === as) return; room.seenAs = as; const g = this.g, gl = g.gl, SIZE = 256, LEVELS = 7;
    const make = (levels, inner) => { const t = gl.createTexture(); gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_CUBE_MAP, t); gl.texStorage2D(gl.TEXTURE_CUBE_MAP, levels, inner, SIZE, SIZE); gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.LINEAR); return t; };
    if (!room.seen) { room.seen = make(LEVELS, gl.RGBA16F); room.sharp = make(9, gl.RGBA16F); }
    const f = gl.createFramebuffer(), z = gl.createRenderbuffer(); gl.bindRenderbuffer(gl.RENDERBUFFER, z); gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, SIZE, SIZE); g.into(f, SIZE, SIZE); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, z);
    const face = (i, t, l) => gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_CUBE_MAP_POSITIVE_X + i, t, l), sits = this.sits; this.sits = true; gl.enable(gl.DEPTH_TEST);
    for (let i = 0; i < 6; i++) { face(i, room.sharp, 0); gl.viewport(0, 0, SIZE, SIZE); gl.depthMask(true); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); const vp = BV.side(i, room.eye); g.use(prog, { ...values, uVP: vp, uEye: room.eye, uSeed: 0, uMode: 0, uWhite: [1, 1, 1], uProbe: [0, 0, 0, 0] }); g.bind('tProbe', place.cube, true); this.pieces(car, prog, 0, 0); gl.depthMask(false); sky(room.eye, vp); }
    this.sits = sits; gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, null); gl.disable(gl.DEPTH_TEST); g.mips(room.sharp, true); g.bind('tCube', room.sharp, true); const blur = g.program(S.fill, S.blurCube);
    for (let l = 0; l < LEVELS; l++) { g.use(blur, { uRough: (1.7 - Math.sqrt(2.89 - (2.8 * l) / (LEVELS - 1))) / 1.4, uSize: SIZE }); gl.viewport(0, 0, SIZE >> l, SIZE >> l); for (let i = 0; i < 6; i++) { face(i, room.seen, l); g.put(blur, { uFace: i }); g.fill(); } }
    gl.deleteFramebuffer(f); gl.deleteRenderbuffer(z); gl.enable(gl.DEPTH_TEST); gl.depthMask(true);
  };

  // The room an eye is in, null in a car's cabin and out in the open.
  BV.Car.prototype.roomAt = function (eye) {
    if (!this.inRows || !this.tree || !eye.every((x, k) => x > this.inBox.lo[k] - 0.5 && x < this.inBox.hi[k] + 0.5)) return null;
    // The nearest seat that one sees from there tells it.
    const all = this.seats.concat(this.roams).map((q) => ({ q, d: V.len(V.sub(q.eye, eye)) })).sort((a, b) => a.d - b.d);
    const hid = (q, d) => d > 0.5 && BV.cast(this.tree, q.eye, V.mul(V.sub(eye, q.eye), 1 / d), d, true);
    let low = false;
    for (const { q, d } of all) {
      if ((!q.hall || low) && hid(q, d)) continue; if (!q.hall) q.hall = new Room(this, q.eye, q.to);
      // What looks small from one seat is still the hall that the next one sees.
      if (q.hall.wide) { if (q.hall.has(eye)) return q.hall; } else if (d < 3) low = true;
    }
    return null;
  };
  // A hall with an open door: one looks into it from outside too.
  BV.Car.prototype.openHall = function () { if (this.open_ === undefined) { const s = this.roomy() && this.seats.filter((q) => q.hall.wide && q.hall.gap > 0.002).sort((a, b) => b.hall.gap - a.hall.gap)[0]; this.open_ = s ? s.hall : null; } return this.open_; };
  // Its lamps burn: always where no window is, else as the switch says.
  Room.prototype.isLit = function () { return this.lamp > 1e-9 && (this.shut || this.car.domeOn); };
  // Whether one can stand in it somewhere.
  BV.Car.prototype.roomy = function () { if (this.isRoomy === undefined) this.isRoomy = !!this.inRows && !!this.tree && Math.max(...V.sub(this.inBox.hi, this.inBox.lo)) > 2 && this.seats.map((q) => (q.hall = q.hall || new Room(this, q.eye, q.to)).wide).some(Boolean); return this.isRoomy; };
  BV.Car.prototype.freeRooms = function () { this.isRoomy = this.open_ = undefined; for (const s of (this.seats || []).concat(this.roams || [])) { if (s.hall) s.hall.free(); s.hall = undefined; } };
})();
