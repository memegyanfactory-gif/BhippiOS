// A photo: the picture one sees now, with its light followed ray by ray until
// it stands still. Easy on the graphics card: small pieces, never more than
// about half of each frame's time, and it ends as soon as anything changes.
'use strict';
(() => {
  const BV = window.BV, { M, V, S } = BV, { NOISE, LIGHT, NEAR } = S.BITS;
  // So many places in each point of the picture; from each so many rays to
  // what is matt, and so many to the sun. What is as smooth as a mirror needs
  // but one ray a place.
  const SETS = 32, RAYS = 16, SUNS = 4, INDOORS = 14, TILE = 160, PIXELS = 3.7e6, FADE = 9;

  const UNFOLD = `vec3 unfold(vec2 e){vec3 n=vec3(e.x,1.-abs(e.x)-abs(e.y),e.y);if(n.y<0.)n.xz=(1.-abs(n.zx))*vec2(n.x>=0.?1.:-1.,n.z>=0.?1.:-1.);return normalize(n);}
float most(vec3 c){return max(c.r,max(c.g,c.b));}
`;
  // Where the rays go: one long even row of places, dealt out so that every
  // small square of points, and every point by itself, gets an even part of it
  // (Sobol's row, stirred as Owen does, along the order of Morton).
  const EVEN = `uint flip(uint x){x=(x>>16)|(x<<16);x=((x&0x00ff00ffu)<<8)|((x>>8)&0x00ff00ffu);x=((x&0x0f0f0f0fu)<<4)|((x>>4)&0x0f0f0f0fu);x=((x&0x33333333u)<<2)|((x>>2)&0x33333333u);return ((x&0x55555555u)<<1)|((x>>1)&0x55555555u);}
uint stir(uint x,uint s){x=flip(x);x^=x*0x3d20adeau;x+=s;x*=(s>>16)|1u;x^=x*0x05526c56u;x^=x*0x53a22864u;return flip(x);}
uint wide(uint x){x=(x|(x<<8))&0x00ff00ffu;x=(x|(x<<4))&0x0f0f0f0fu;x=(x|(x<<2))&0x33333333u;return (x|(x<<1))&0x55555555u;}
vec2 even(ivec2 q,int i,int bits,uint s){uint k=((wide(uint(q.x))|(wide(uint(q.y))<<1))<<bits)|uint(i);k=stir(k,s*0x9e3779b9u+0x51633e2du);
 uint y=0u,v=1u<<31;for(uint j=k;j!=0u;j>>=1){if((j&1u)!=0u)y^=v;v^=v>>1;}
 return min(vec2(stir(flip(k),s*0x6c8e9cf5u+0x68bc21ebu),stir(y,s*0x85ebca6bu+0x02e5be93u))/4294967296.,vec2(.9999999));}
`;
  // The light on the empty ground, as the rays find it at each place, against
  // what the page says it is: so that a place shut off on all sides is dark.
  S.photoOpenF = NOISE + LIGHT + `out vec4 o;uniform float uFlat;void main(){vec3 P=vec3((gl_FragCoord.xy/32.*2.-1.)*uFlat*uBig,uGround+.001).xzy,s=vec3(0);
 for(int i=0;i<1024;i++){vec2 u=fract((float(i)+.5)*vec2(.7548776662,.5698402910));float t=sqrt(u.x),x=2.*PI*u.y;s+=around(P,vec3(t*cos(x),sqrt(1.-u.x),t*sin(x)),.4);}
 o=vec4(clamp(uFloorE0*uAll.x/max(s*PI/1024.,vec3(1e-6)),.4,4.),1.);}`;
  // One ray from each point: to what its surface or its lacquer mirrors, or to
  // any side when it is matt. On the ground only what differs from an empty
  // place counts, so nothing is left to chance where no vehicle is near.
  S.photoF = NOISE + LIGHT + NEAR + BV.TREE + '\n#ifdef HALL\n' + S.VOL + `uniform vec4 uVolL;uniform vec3 uVolD;
#endif
uniform float uShow,uReach,uShare,uEps,uMost,uFlat;uniform int uLobe,uTurn,uBits;uniform sampler2D tOpen,tG0,tG1,tG2,tG3,tG4,tG6;out vec4 o;uniform vec3 uOutW;
// From a cabin the world outside is taken darker, as an eye does.
bool sit;
#define FAR (sit?uOutW:vec3(1))
#define STEPS 7000
` + S.FOLLOW + UNFOLD + EVEN + `
void main(){
 ivec2 q=ivec2(gl_FragCoord.xy);vec4 a=texelFetch(tG0,q,0);if(a.w<.5)discard;
 vec4 b=texelFetch(tG1,q,0),c=texelFetch(tG2,q,0),e=texelFetch(tG3,q,0),f=texelFetch(tG4,q,0);bool ground=a.w>2.5;sit=!ground&&a.w>1.5;
 float wc=ground?0.:e.a,lb=most(f.rgb),ld=most(e.rgb),pr=1.;bool c0=wc>0.&&c.a<=.08,b0=!c0&&b.a<=.08;int what;
 vec2 u=even(q,uTurn,uBits,1u);
 if(uLobe==0){if(c0)what=0;else if(b0&&lb>1e-4)what=1;else discard;}
 else{
  vec3 w=vec3(c0?0.:wc,b0?0.:lb,ld);float s=w.x+w.y+w.z;if(s<1e-5)discard;w/=s;w=max(w,.15*vec3(greaterThan(w,vec3(1e-3))));w/=w.x+w.y+w.z;
  if(u.x<w.x){what=0;pr=w.x;u.x/=w.x;}else if(u.x<w.x+w.y){what=1;pr=w.y;u.x=(u.x-w.x)/w.y;}else{what=2;pr=w.z;u.x=(u.x-w.x-w.y)/w.z;}u.x=clamp(u.x,0.,.9999999);}
 vec3 P=a.xyz,Nf=ground?vec3(0,1,0):unfold(vec2(f.a,texelFetch(tG6,q,0).a)),V=normalize(uEye-P),D,k,own;float r;int deep;
 if(what==2){vec3 N=ground?Nf:normalize(b.xyz),T=normalize(cross(abs(N.y)<.9?vec3(0,1,0):vec3(1,0,0),N)),B=cross(N,T);float t=sqrt(u.x),x=2.*PI*u.y;
  D=T*(t*cos(x))+B*(t*sin(x))+N*sqrt(1.-u.x);k=ground?e.rgb*textureLod(tOpen,P.xz/(uFlat*uBig)*.5+.5,0.).rgb:e.rgb;r=.4;deep=sit?1:2;if(sit)reachAt=uReach;}
 else{vec3 N=normalize(what==0?c.xyz:b.xyz);r=what==0?c.a:b.a;k=what==0?vec3(wc):f.rgb;D=reflect(-V,scatter(N,V,r,u));if(dot(D,N)<=0.)D=reflect(D,N);deep=r>.33?2:5;r*=.4;}
 // Never down into the flat face the place lies on.
 float up=dot(D,Nf);if(up<.004)D=normalize(D+Nf*(.004-up));P+=Nf*uEps;
 vec3 L=follow(P,D,r,deep,own);
 if(what==2){own=vec3(0);if(sit){float z=min(hitAt/uReach,1.);L=vec3(mix(.28,1.,z*z));}else if(ground)L=hitAt<1e8?L-around(P,D,.4):vec3(0);}
 vec3 x=k*(L+own);if(what!=2&&ground)x=hitAt<1e8?x-c.rgb:vec3(0);
 float m=most(abs(x));if(!(m<1e7)){x=vec3(0);m=0.;}float top=sit?uMost*.16:uMost;if(uLobe>0&&m>top)x*=top/m;
 o=vec4(x,most(own*k))*(uShare/pr);}`;
  // One ray to the sun, which is a disc; glass on the way colours it.
  S.photoSunF = NOISE + BV.TREE + UNFOLD + EVEN + `out vec4 o;uniform sampler2D tG0,tG4,tG6;uniform vec3 uSun;uniform float uWide,uShare,uEps;uniform int uTurn;
void main(){ivec2 q=ivec2(gl_FragCoord.xy);vec4 a=texelFetch(tG0,q,0),g=texelFetch(tG6,q,0);if(a.w<.5||most(g.rgb)<1e-6)discard;
 vec3 Nf=a.w>2.5?vec3(0,1,0):unfold(vec2(texelFetch(tG4,q,0).a,g.a));vec2 u=even(q,uTurn,7,2u);
 float r=sqrt(u.x)*uWide,t=2.*PI*u.y;vec3 T=normalize(cross(uSun,abs(uSun.y)<.9?vec3(0,1,0):vec3(1,0,0))),B=cross(uSun,T),D=normalize(uSun+T*(r*cos(t))+B*(r*sin(t)));
 // A round surface is made of flat faces: where the sun only just reaches it
 // the ray starts a little higher, so they do not shade each other.
 vec3 P=a.xyz+Nf*uEps*mix(7.,1.,smoothstep(0.,.25,dot(Nf,uSun)));Hit h;vec3 c;o=meet(P,D,1e9,true,h,c)?vec4(0):vec4(g.rgb*c*uShare,0.);}`;
  S.photoSetF = `out vec4 o;uniform sampler2D tG0,tG5,tA;void main(){ivec2 q=ivec2(gl_FragCoord.xy);if(texelFetch(tG0,q,0).w<.5)discard;vec4 g=texelFetch(tG5,q,0),r=texelFetch(tA,q,0);o=g+r;}`;
  // The mean of all sets. Very bright points count less, or a small one would
  // leave steps along edges; the page's own pictures bend them sooner.
  S.photoSumF = `out vec4 o;uniform sampler2D tA;void main(){vec4 t=texelFetch(tA,ivec2(gl_FragCoord.xy),0);vec3 c=min(t.rgb,vec3(4000.));float m=max(max(c.r,max(c.g,c.b)),0.);o=vec4(c/(1.+m*.25),clamp(t.a/max(m,1e-4),0.,1.));}`;
  S.photoOutF = `out vec4 o;uniform sampler2D tA;void main(){vec4 t=texelFetch(tA,ivec2(gl_FragCoord.xy),0);vec3 c=max(t.rgb,0.);c/=max(1.-max(c.r,max(c.g,c.b))*.25,.0025);o=vec4(c/(1.+max(c.r,max(c.g,c.b))),t.a);}`;

  const G7 = [0, 1, 2, 3, 4, 5, 6], LOOK = { mode: 'full' }, ONE = M.id(), alike = (a, b) => a === b || a.every((x, i) => Math.abs(x - b[i]) < 1e-6);
  class Photo {
    constructor(app, slot, cam) {
      const g = app.g, v = slot.view, car = slot.car, k = Math.min(1, Math.sqrt(PIXELS / (v.w * v.h))); Object.assign(this, { g, v, car, place: slot.place, cam, k, w: Math.round(v.w * k), h: Math.round(v.h * k), spin: car.spin, twist: car.twist, n: 0, share: 0, tex: [], fbo: [], asked: [], rate: 0.012 });
      this.clock = g.gl.getExtension('EXT_disjoint_timer_query_webgl2'); this.arrange(); this.jobs = this.work(); this.need = this.programs().filter((q) => !g.ready(...q));
    }
    programs() {
      const { v, car, place } = this, water = car.water ? { WATER: 1 } : {}, room = v.roomNow(car, BV.eyeOf(this.cam), place), hall = room ? { HALL: 1 } : {}, all = { ...hall, ...water };
      return [[S.carV, S.carF, { PHOTO: 1, ...all }], ...(car.tight && car.steer ? [[S.carV, S.carF, { PHOTO: 1, ROOM: 1, ...all }]] : []), ...(car.water ? [] : [[S.floorV, S.floorF, { PHOTO: 1, ...place.defs }]]), [S.fill, S.photoF, hall], [S.fill, S.photoSunF], [S.fill, S.photoSetF], [S.fill, S.photoOpenF], [S.fill, S.photoSumF], [S.fill, S.photoOutF], ...(room ? [] : [[S.carV, S.carF, { TRACE: 1, ...water }]])];
    }
    // Rays need every part where it stands now: wheels may be turned, and a
    // rotor stands somewhere. Without that the vehicle's own tree will do.
    async arrange() {
      const c = this.car, glb = c.glb, off = c.groups.filter((q) => (q.belt && q.belt.shift) || !alike(q.anim, (q.move && q.move.still) || ONE)); if (!off.length) { this.tree = { tex: c.tTree, at: c.treeAt }; return; }
      const P = (c.posed || glb.pos).slice(), done = new Uint8Array(c.count); for (const q of off) { const at = q.belt ? Array.from({ length: q.belt.n }, (_, k) => c.stand(q, k)) : null; for (const p of q.prims) for (let i = p.first; i < p.first + p.count; i++) { const n = glb.idx[i]; if (done[n]) continue; done[n] = 1; P.set(M.at(at ? at[glb.nor[n * 4 + 3]] : q.anim, [glb.pos[n * 3], glb.pos[n * 3 + 1], glb.pos[n * 3 + 2]]).slice(0, 3), n * 3); } }
      const t = await BV.growTree(P, glb.idx, BV.Car.runs(glb)); if (this.gone) return; const old = c.tree; t.data.set(old.data.subarray(old.mats * 4, old.mats * 4 + 8192), t.mats * 4);
      const tex = this.g.texture({ w: 2048, h: t.data.length / 8192, data: t.data, format: 'RGBA32F', nearest: true }); this.tex.push(tex); this.tree = { tex, at: [t.tris, t.mats] };
    }
    make() {
      const g = this.g, w = this.w, h = this.h, T = (format) => { const t = g.texture({ w, h, format, nearest: format !== 'RGBA16F' }); this.tex.push(t); return t; }, F = (...a) => { const f = g.target(...a); this.fbo.push(f); return f; };
      this.set = G7.map((i) => T(i ? 'RGBA16F' : 'RGBA32F')); this.depth = T('DEPTH'); this.fSet = F(this.set, this.depth); this.rays = T('RGBA16F'); this.fRays = F([this.rays]); this.out = T('RGBA16F'); this.fOut = F([this.out], this.depth); this.fAir = F([this.out]); this.sum = T('RGBA16F'); this.fSum = F([this.sum]); this.mix = T('RGBA16F'); this.fMix = F([this.mix]); this.open = g.texture({ w: 32, h: 32, format: 'RGBA16F' }); this.tex.push(this.open); this.fOpen = F([this.open]);
    }
    // All there is to do, piece by piece; each tells how much it was (in
    // millions of rays), or 0 for one that takes a frame of its own.
    *work() {
      // In a room every ray meets something, and what shines is small: more of them.
      this.make(); const sun = !!this.place.p.sun, some = (this.some = this.v.roomNow(this.car, BV.eyeOf(this.cam), this.place) ? INDOORS : RAYS), passes = 1 + some + (sun ? SUNS * 0.4 : 0);
      for (this.n = 0; this.n < SETS; this.n++) {
        this.start(); yield 0; let at = 0; const tell = (x) => { at += x; this.share = (this.n + (0.97 * at) / passes) / SETS; };
        for (let k = 0; k <= some; k++) { yield* this.tiles(1, () => this.ray(k)); tell(1); }
        if (sun) for (let k = 0; k < SUNS; k++) { yield* this.tiles(0.4, () => this.toSun(k)); tell(0.4); }
        this.finish(); yield* this.glass(); this.end(); this.share = (this.n + 1) / SETS; this.fresh = true; yield 0;
      }
    }
    *tiles(k, draw) {
      const gl = this.g.gl, T = TILE;
      for (let y = 0; y < this.h; y += T) for (let x = 0; x < this.w; x += T) { this.g.into(this.fRays, this.w, this.h); gl.enable(gl.SCISSOR_TEST); gl.scissor(x, y, T, T); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); draw(); gl.disable(gl.SCISSOR_TEST); gl.disable(gl.BLEND); yield (k * Math.min(T, this.w - x) * Math.min(T, this.h - y)) / 1e6; }
    }
    // The places the rays start from, a little elsewhere in each point each time.
    start() {
      const { g, v, car, place } = this, gl = g.gl, when = this.n ? BV.halton(this.n, 5) - 0.5 : 0; car.blur(when); if (car.pace || car.bent) { car.spin = this.spin + (car.pace || 0) * when; car.twist = this.twist + car.bent * when; car.pose(); } const q = (this.q = v.setting(car, place, this.cam, LOOK, 0, this.n)), B = car.big; this.water = !!car.water;
      Object.assign(q.values, { uTree: this.tree.at, uEps: 0.0003 * Math.max(1, B / 6), uMost: 14 / v.exp, uReach: q.values.uReach || 0.3, uWide: place.p.sun ? Math.tan((place.p.sun.size * Math.PI) / 180) : 0 });
      if (!this.n && !this.water) { q.shade(); g.bind('tEnv', place.cube, true); g.bind('tFloorE', car.floorE); g.into(this.fOpen, 32, 32); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); g.use(g.program(S.fill, S.photoOpenF), q.values); g.fill(); }
      if (this.water && q.above) v.mirrored(car, q); for (const i of G7) g.bind('tG' + i, null);
      g.into(this.fSet, this.w, this.h); gl.disable(gl.BLEND); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT); q.shade();
      const all = { PHOTO: 1, ...q.all }, p = g.use(g.program(S.carV, S.carF, all), q.values); v.pieces(car, p, 0, 0, () => { const r = v.houses(car, all, q.values); g.use(p); return r; });
      if (q.above && !this.water) v.ground(car, place, q, { PHOTO: 1 }, g.black);
      g.into(this.fRays, this.w, this.h); gl.clear(gl.COLOR_BUFFER_BIT);
    }
    lay(names) { const g = this.g; for (const i of names) g.bind('tG' + i, this.set[i]); g.bind('tTree', this.tree.tex); }
    ray(k) {
      const { g, car, place, q } = this; this.lay([0, 1, 2, 3, 4, 6]); g.bind('tEnv', place.cube, true); g.bind('tFloorE', car.floorE); g.bind('tPts', car.tPts); g.bind('tOpen', this.open); if (q.room) g.bind('tVol', q.room.vol);
      g.use(g.program(S.fill, S.photoF, q.room ? { HALL: 1 } : {}), { ...q.values, uLobe: k ? 1 : 0, uTurn: this.n * this.some + Math.max(0, k - 1), uBits: Math.ceil(Math.log2(SETS * this.some)), uShare: k ? 1 / this.some : 1 }); g.fill();
    }
    toSun(k) { const g = this.g; this.lay([0, 4, 6]); g.use(g.program(S.fill, S.photoSunF), { ...this.q.values, uTurn: this.n * SUNS + k, uShare: 1 / SUNS }); g.fill(); }
    // All together: what shines by itself, what the rays brought, the sky, the
    // water, and glass over it.
    finish() {
      const { g, v, car, place, q } = this, gl = g.gl; g.bind('tA', null); g.into(this.fOut, this.w, this.h); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.depthMask(false); gl.clear(gl.COLOR_BUFFER_BIT);
      if (this.water) { q.sky(); if (q.above) v.under(q); } g.bind('tA', this.rays); this.lay([0, 5]); g.use(g.program(S.fill, S.photoSetF)); g.fill(); gl.enable(gl.DEPTH_TEST);
      if (!this.water) q.sky(); else if (q.above) v.ground(car, place, q, {}, v.mir);
    }
    *glass() {
      const { g, v, car, q } = this, gl = g.gl, on = () => { q.shade(); g.bind('tTree', this.tree.tex); g.into(this.fOut, this.w, this.h); gl.enable(gl.DEPTH_TEST); gl.depthMask(false); gl.enable(gl.BLEND); };
      if (!car.list.some((x) => car.mats[x.mat].clear)) return; on(); let p = g.use(g.program(S.carV, S.carF, q.all), { ...q.values, uPass: 1 }); gl.blendFunc(gl.ZERO, gl.SRC_COLOR); v.pieces(car, p, 1, 0); gl.disable(gl.BLEND); yield 0;
      const rows = q.room ? 1 : 5, defs = q.room ? q.all : { TRACE: 1, ...q.all };
      for (let i = 0; i < rows; i++) { on(); gl.blendFunc(gl.ONE, gl.ONE); gl.enable(gl.SCISSOR_TEST); const y = Math.floor((i * this.h) / rows); gl.scissor(0, y, this.w, Math.floor(((i + 1) * this.h) / rows) - y); p = g.use(g.program(S.carV, S.carF, defs), { ...q.values, uPass: 2 }); v.pieces(car, p, 2, 0); gl.disable(gl.SCISSOR_TEST); gl.disable(gl.BLEND); yield (0.2 * this.w * this.h) / rows / 1e6; }
      on(); v.sparks(car, q.values, true);
    }
    end() {
      const { g, v, car, place, q, n } = this, gl = g.gl; v.air(car, place, q.vp, q.eye, this.w, this.h, 0, n, this); gl.disable(gl.DEPTH_TEST); gl.depthMask(true);
      const add = (to, from, k, prog, uv = [1, 1]) => { g.bind('tA', null); g.into(to, this.w, this.h); if (k < 1) { gl.enable(gl.BLEND); gl.blendColor(0, 0, 0, k); gl.blendFunc(gl.CONSTANT_ALPHA, gl.ONE_MINUS_CONSTANT_ALPHA); } else gl.disable(gl.BLEND); g.bind('tA', from); g.use(g.program(S.fill, prog), { uUv: uv }); g.fill(); gl.disable(gl.BLEND); };
      add(this.fSum, this.out, 1 / (n + 1), S.photoSumF); const some = Math.min(1, (n + 1) / FADE), k = some * some * (3 - 2 * some);
      // The first few are still rough: they come in over the picture there was.
      if (k < 1) add(this.fMix, v.acc, 1, S.copyF, [v.used[0] / v.w, v.used[1] / v.h]); add(this.fMix, this.sum, k, S.photoOutF);
      v.over = { t: this.mix, w: this.w, h: this.h };
    }
    // As much of it as fits into so many milliseconds. True when all is done.
    step(ms) {
      const { g, v } = this, gl = g.gl; if (this.need.length) { this.need = this.need.filter((q) => !g.ready(...q)); return false; } if (!this.tree) return false; this.time();
      const ask = this.clock && this.asked.length < 4 ? gl.createQuery() : null; if (ask) gl.beginQuery(this.clock.TIME_ELAPSED_EXT, ask); let left = this.rate * ms, sum = 0, end = false, whole = false; v.scale = this.k;
      while (left > 0) { const r = this.jobs.next(); if (r.done) { end = true; break; } if (!r.value) { whole = true; break; } left -= r.value; sum += r.value; }
      v.scale = 1; if (ask) { gl.endQuery(this.clock.TIME_ELAPSED_EXT); this.asked.push([ask, whole || end ? 0 : sum]); } if (end) this.rest(); return end;
    }
    // How quick the card is: as it tells, or else as far as frames come in time.
    time() {
      const gl = this.g.gl, now = performance.now(), dt = now - (this.last || now); this.last = now;
      if (!this.clock) { if (dt > 0 && dt < 200) this.rate *= dt > 24 ? 0.8 : 1.04; this.rate = Math.min(this.rate, 0.05); return; }
      while (this.asked.length && gl.getQueryParameter(this.asked[0][0], gl.QUERY_RESULT_AVAILABLE)) { const [q, sum] = this.asked.shift(), t = gl.getQueryParameter(q, gl.QUERY_RESULT) / 1e6; gl.deleteQuery(q); if (sum > 0 && t > 0.05 && !gl.getParameter(this.clock.GPU_DISJOINT_EXT)) this.rate = Math.max(this.rate * 0.4, Math.min(this.rate * 1.6, this.rate + (sum / t - this.rate) * 0.35)); }
    }
    // Done: only the picture stays.
    rest() { const gl = this.g.gl, keep = new Set([this.mix]); this.still(); this.done = true; for (const t of this.tex) if (!keep.has(t)) gl.deleteTexture(t); for (const f of this.fbo) gl.deleteFramebuffer(f); for (const [q] of this.asked) gl.deleteQuery(q); this.asked = []; this.tex = [this.mix]; this.fbo = []; this.q = null; this.g.forget(); }
    still() { const c = this.car; if ((c.pace && c.spin !== this.spin) || (c.bent && c.twist !== this.twist)) { c.spin = this.spin; c.twist = this.twist; c.pose(); } }
    free() { this.gone = true; this.still(); if (this.v.over && this.v.over.t === this.mix) this.v.over = null; const gl = this.g.gl; for (const t of this.tex) if (t) gl.deleteTexture(t); for (const f of this.fbo) gl.deleteFramebuffer(f); for (const [q] of this.asked) gl.deleteQuery(q); this.tex = []; this.fbo = []; this.asked = []; this.g.forget(); }
  }
  BV.Photo = Photo;
})();
