// The light of a vehicle's own lamps: on itself and on the floor, as shafts in
// the air, as a star when one looks into them.
'use strict';
(() => {
  const BV = window.BV, { V, M, S } = BV, THROWN = S.THROWN;

  // From one small shining place to every point of the vehicle.
  const POINT = `uniform sampler2D tPos,tDir;uniform vec3 uD,uN;uniform vec4 uC;`;
  S.shineF = BV.TREE + POINT + `out vec4 o;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);vec3 n=texelFetch(tDir,i,0).xyz,p=texelFetch(tPos,i,0).xyz,q=uD-p;float l=dot(q,q);if(l>9.)discard;float t=sqrt(l);q/=t;float c=dot(n,q),s=-dot(uN,q);if(c<=.001||s<=0.)discard;
 Hit h;vec3 tint;if(meet(p+(n+q)*.0006,q,t-.0014,true,h,tint))discard;o=uC*(c*s/(l+.00007)*max(tint.r,max(tint.g,tint.b)));}`;
  S.shineFloorF = BV.TREE + `in vec2 vT;out vec4 o;uniform vec3 uD,uN;uniform vec4 uC,uFloorR;uniform float uGround;
void main(){vec2 g=(vT*2.-1.)*uFloorR.zw+uFloorR.xy;vec3 p=vec3(g.x,uGround+.001,g.y),q=uD-p;float l=dot(q,q),t=sqrt(l);q/=t;float s=-dot(uN,q);if(s<=0.)discard;
 Hit h;vec3 tint;if(meet(p,q,t-.0014,true,h,tint))discard;o=uC*(q.y*s/l*max(tint.r,max(tint.g,tint.b)));}`;
  // All that a ray wants to know of a point, in one picture: which way it
  // faces and how far along a light strip it lies, its colour, the light on
  // it. Two more parts hold the light of the lamps: what burns, what blinks.
  S.ptsF = `out vec4 o;uniform sampler2D tDir,tAlb,tTree,tBake,tRoom;uniform ivec2 uTree;uniform vec3 uSunC;uniform int uPart,uRows;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);i.y-=uRows*uPart;
 if(uPart==0)o=texelFetch(tDir,i,0);
 else if(uPart==1){vec4 a=texelFetch(tAlb,i,0);int m=uTree.y+int(a.a*255.+.5)*4;o=vec4(a.rgb*texelFetch(tTree,ivec2(m&2047,m>>11),0).rgb,1.);}
 else{vec4 r=texelFetch(tRoom,i,0);o=vec4(texelFetch(tBake,i,0).rgb+uSunC*r.a,1.);}}`;
  // Every lamp's reach is kept by itself; this adds them up as they shine now.
  S.mixF = `out vec4 o;uniform sampler2D tL0,tL1,tL2,tL3,tL4,tL5;uniform vec3 uG[24];uniform int uFrom;
void main(){ivec2 i=ivec2(gl_FragCoord.xy)-ivec2(0,uFrom);vec3 c=vec3(0);vec4 a;
 a=texelFetch(tL0,i,0);c+=uG[0]*a.x+uG[1]*a.y+uG[2]*a.z+uG[3]*a.w;a=texelFetch(tL1,i,0);c+=uG[4]*a.x+uG[5]*a.y+uG[6]*a.z+uG[7]*a.w;
 a=texelFetch(tL2,i,0);c+=uG[8]*a.x+uG[9]*a.y+uG[10]*a.z+uG[11]*a.w;a=texelFetch(tL3,i,0);c+=uG[12]*a.x+uG[13]*a.y+uG[14]*a.z+uG[15]*a.w;
 a=texelFetch(tL4,i,0);c+=uG[16]*a.x+uG[17]*a.y+uG[18]*a.z+uG[19]*a.w;a=texelFetch(tL5,i,0);c+=uG[20]*a.x+uG[21]*a.y+uG[22]*a.z+uG[23]*a.w;o=vec4(c,1.);}`;

  // Shafts of light in damp air at night, and the star. In clean air there are
  // none: a veil would lie over everything black near a lamp. Whether a lamp can
  // be seen is asked once, not for every pixel.
  S.airV = `uniform sampler2D tC;uniform mat4 uVP;uniform vec4 uA[8],uB[8];uniform vec2 uSize;uniform vec3 uEye;out vec2 vT;flat out vec4 vSeen;flat out vec4 vAt[2];
void main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);vT=p*.5+.5;vSeen=vec4(0);vAt[0]=vAt[1]=vec4(-9);
 for(int i=0;i<4;i++){if(uA[i].w<=0.)continue;vec3 a=uA[i].xyz+uB[i].xyz*uA[i].w*.4;vec4 c=uVP*vec4(a,1.);if(c.w<=0.)continue;vec2 s=c.xy/c.w*.5+.5;float z=c.z/c.w*.5+.5,k=0.;vec4 e=uVP*vec4(a+vec3(0,uA[i].w,0),1.);float r=abs(e.y/e.w-c.y/c.w)*.5*uSize.y*.6;
  for(int j=0;j<9;j++){float t=float(j)*2.4,q=sqrt(float(j)/9.)*r;vec2 g=s+vec2(cos(t),sin(t))*q/uSize;if(all(greaterThan(g,vec2(0)))&&all(lessThan(g,vec2(1))))k+=step(z-.00002,texelFetch(tC,ivec2(g*uSize),0).r);}
  if(i<2)vAt[0][i*2]=s.x,vAt[0][i*2+1]=s.y;else vAt[1][i*2-4]=s.x,vAt[1][i*2-3]=s.y;vSeen[i]=k/9.;}
 gl_Position=vec4(p,1.,1.);}`;
  S.airF = `
const float PI=3.14159265358979;
uniform sampler2D tDetail;uniform int uSteps;
float dust(vec2 p){return textureLod(tDetail,p,0.).g;}
float ign(vec2 p){return fract(52.9829189*fract(dot(p,vec2(.06711056,.00583715))));}
` + THROWN + `
in vec2 vT;flat in vec4 vSeen;flat in vec4 vAt[2];out vec4 o;uniform sampler2D tC;uniform mat4 uInv;uniform vec3 uEye;
// Headlamps first, then what shines at the back: place and size, direction and
// reach, colour and how much.
uniform vec4 uA[8],uB[8],uCol[8];uniform vec2 uSize,uStar;uniform float uSeed,uGround;uniform vec3 uStarC;
void main(){
 float z=texelFetch(tC,ivec2(gl_FragCoord.xy),0).r;vec4 p=uInv*vec4(vT*2.-1.,z*2.-1.,1.);vec3 d=p.xyz/p.w-uEye;float far=length(d);d/=far;if(z>.99999)far=60.;if(d.y<-1e-4&&uEye.y>uGround)far=min(far,(uGround-uEye.y)/d.y);
 float jit=fract(ign(gl_FragCoord.xy)+uSeed*.61803399);vec3 c=vec3(0);
 for(int i=0;i<8;i++){
  if(uCol[i].w<=0.)continue;vec3 a=uA[i].xyz-uEye,f=uB[i].xyz;float reach=uB[i].w,tc=dot(a,d),D=max(length(a-d*tc),max(uA[i].w*.7,.16));
  float t0=max(0.,tc-reach),t1=min(far,tc+reach);if(t1<=t0||D>reach)continue;
  float h0=atan((t0-tc)/D),h1=atan((t1-tc)/D),s=0.;
  for(int j=0;j<uSteps;j++){
   float t=tc+D*tan(mix(h0,h1,(float(j)+jit)/float(uSteps)));vec3 w=uEye+d*t-uA[i].xyz;float l=length(w);w/=l;float g=dot(w,f),k=0.;if(g<=.02||l>reach)continue;
   vec3 x=normalize(cross(vec3(0,1,0),f)),y=cross(f,x);vec2 q=vec2(dot(w,x),dot(w,y))/g;
   if(i<4){ // A cone of light; the glass in front of it draws rays into it.
    float ray=dust(q*vec2(.55,1.1)+float(i)*.31)*.62+dust(q*vec2(1.5,2.6)+float(i)*.17+.4)*.38;ray=.25+1.75*smoothstep(.28,.72,ray);
    float up=q.y+.05*(1.-uHigh);k=(exp(-q.x*q.x*14.-up*up*60.)*(1.+.9*uHigh)+.30*exp(-dot(q,q)*5.))*ray;
   }else{float ray=dust(q*.3+float(i)*.23);k=pow(g,2.5)*(.45+1.1*ray);}
   // Dust sends most of the light on, so shafts are brightest against the lamp.
   float m=max(-dot(w,d),0.),ph=.55*(1.+2.*m*m*m);k*=ph*(.30+l*1.15)*smoothstep(reach,reach*.15,l)*smoothstep(uA[i].w*.2,uA[i].w*1.5,l)*smoothstep(.6,4.,t);s+=k;}
  c+=uCol[i].rgb*uCol[i].w*s/float(uSteps)*(h1-h0)/D;}
 c/=1.+max(c.r,max(c.g,c.b))*28.;
 // The star of a lamp one looks into.
 vec3 g=vec3(0);vec2 px=gl_FragCoord.xy;
 for(int i=0;i<4;i++){
  if(vSeen[i]<=.01||uStar.x<=0.)continue;vec2 at=(i<2?(i==0?vAt[0].xy:vAt[0].zw):(i==2?vAt[1].xy:vAt[1].zw))*uSize,q=(px-at)/uSize.y;vec3 w=normalize(uEye-uA[i].xyz);
  float to=max(dot(w,uB[i].xyz),0.),k=vSeen[i]*(pow(to,14.)+.10*to)*uStar.x;if(k<.003)continue;
  float r=length(q)/uStar.y;if(r>1.)continue;float an=atan(q.y,q.x),e=0.;
  for(int j=0;j<3;j++){float b=float(j)*PI/3.+.31;vec2 u=vec2(cos(b),sin(b));float al=abs(dot(q,u))/uStar.y,ac=abs(dot(q,vec2(-u.y,u.x)))/uStar.y;e+=exp(-ac*ac*9000./(1.+al*3.))*exp(-al*6.5)*.55;}
  float fine=pow(dust(vec2(an*.42,float(i)*.21+.1)),3.)*exp(-r*9.)*.55,halo=.0016/(r*r+.0022)*.16+exp(-r*10.)*.10;
  float ring=exp(-pow((r-.42)*18.,2.))*.012;
  g+=uStarC*k*(e+fine+halo)*smoothstep(1.,.55,r)+vec3(1.,.55,.35)*ring*k*smoothstep(.38,.46,r)+vec3(.35,.55,1.)*ring*k*smoothstep(.46,.38,r);}
 o=vec4(c+g,max(g.r,max(g.g,g.b)));}`;

  const P = BV.Car.prototype, WORK = ['day', 'beam', 'high', 'fog', 'tail', 'brake', 'reverse', 'engine'], RATE = 90, LIT = 0.55, SWEEP = 0.2, FADE = 0.06, ROUND = 0.8, part_ = (x) => x - Math.floor(x), top3 = (c) => Math.max(c[0], c[1], c[2]);

  // What every lamp can do, as its file says (docs/vehicles/CONTRACT.md,
  // "Lamps"). Where a file says nothing: amber turns, red is tail and brake,
  // projectors are for the night, the rest is for the day.
  P.learn = function () {
    this.mats.forEach((m, i) => {
      m.does = null; m.side = 0; if (m.screen) return; if (this.matIn[i] && !m.lamp && !this.rooted) { if (m.lit) m.u[11] = 4; return; }
      const of = (k) => [m.u[8] * k, m.u[9] * k, m.u[10] * k]; let d = null;
      if (m.lamp) { d = {}; const beam = m.u[11] === 5; for (const k of [...WORK, 'turn', 'flash']) if (m.lamp[k]) { const q = beam ? Math.max(1, 3.5 / Math.max(1e-3, top3(m.lamp[k]))) : 1; d[k] = m.lamp[k].map((x) => x * q); } m.side = { left: 1, right: -1 }[m.lamp.side] || 0; } else if (!m.lit) return;
      else if (this.rooted) d = { day: of(1) }; else if (m.amber) d = { turn: of(Math.max(1, 7 / top3(m.emit))) }; else if (m.red) d = { tail: of(1), brake: of(3.4) }; else if (m.u[11] === 5) d = { beam: of(1), high: of(1.6) }; else d = { day: of(1) };
      m.does = d; if (!m.u[11] || m.u[11] === 2) m.u[11] = 1; m.u.set([0, 0, 0], 8); m.u[26] = m.lamp ? 1 : 0; m.u.set(d.turn ? [...d.turn, m.side > 0 ? 1 : m.side < 0 ? 2 : 3] : d.flash ? [...d.flash, 4] : [0, 0, 0, 0], 28);
      // Lit windows and position lights: bright, but with next to no glow.
      m.window = (!!m.lamp || this.rooted) && !!d.day && /window/.test(m.name); m.room = (!!m.lamp || this.rooted) && this.matIn[i] && Object.keys(d).join() === 'day'; if (m.window || m.room) m.u[11] = 6; if (m.lamp && Object.keys(d).join() === 'day') { const most = top3(d.day); if (m.window || most < 5) m.u[31] = m.window ? -0.06 : -0.3; }
    });
    // Places in the round of the flashing lights, four at most.
    const at = new Set(), idx = this.glb.idx, uv = this.glb.uv; for (const q of this.list) if (this.mats[q.mat].does && this.mats[q.mat].does.flash) for (let i = q.first; i < q.first + q.count; i++) at.add(Math.round(part_(uv[idx[i] * 4] + 1e-4) * 100) / 100 % 1);
    this.beats = at.size > 4 ? [0, 0.25, 0.5, 0.75] : [...at].sort((a, b) => a - b); this.flashNow = 0; this.stamp = 0;
    this.sweep = this.mats.some((m) => m.lamp && m.lamp.turn) ? SWEEP : 0; this.wants = { lights: 0, fog: 0, brake: 0, reverse: 0, turn: '', since: 0, hold: null, flash: 0, sinceF: 0, engine: 0 };
    this.on = Object.fromEntries(WORK.map((k) => [k, 0])); this.sigNow = [0, -1, 0, -1]; this.stillOld = true; this.mixedAs = null;
  };
  // Is a strip taken by the signal on its side now?
  const sideOf = (q) => (q.side > 0 ? 0 : 2);
  P.taken = function (q) { return q.seg && this.sigNow[sideOf(q) + 1] >= 0; };
  const still = (car, m) => { if (m.room && !car.rooted) return m.does.day; const c = [0, 0, 0]; for (const k of WORK) { const e = m.does[k], v = car.on[k]; if (e && v > 0) for (let i = 0; i < 3; i++) c[i] = Math.max(c[i], e[i] * v); } return c; };
  P.stillNow = function (q) { return this.taken(q) ? [0, 0, 0] : still(this, this.mats[q.mat]); };
  P.turnNow = function (q) { if (!this.taken(q)) return [0, 0, 0]; const o = sideOf(q), k = this.sigNow[o] * Math.max(0, Math.min(1, (this.sigNow[o + 1] * 1.05 - q.seg[0]) / (q.seg[1] - q.seg[0]))); return this.mats[q.mat].does.turn.map((x) => x * k); };

  // The nearest beat to a place in the round; what a lamp gives when some burn.
  P.beatOf = function (p) { let best = 0, d = 9; this.beats.forEach((b, i) => { const x = Math.abs(part_(b - p + 0.5) - 0.5); if (x < d) { d = x; best = i; } }); return best; };
  P.flashOf = function (q, bits) { return q.beat >= 0 && bits >> q.beat & 1 ? this.mats[q.mat].does.flash : [0, 0, 0]; };
  // What blinks, in one of the pictures it is drawn in (`View.draw`).
  P.blinkNow = function (q, part) { return part > 3 ? this.flashOf(q, 1 << (part - 4)) : part ? this.turnNow(q) : V.add(this.turnNow(q), this.flashOf(q, this.flashNow)); };

  // Has it a lamp for that?
  P.can = function (k) { return this.mats.some((m) => m.does && m.does[k]); };

  // Lamps come up and go within a blink. True while they still change.
  P.easeLamps = function (dt) {
    const w = this.wants, to = { day: w.lights > 0, beam: w.lights > 1, high: w.lights > 2, fog: w.fog, tail: w.lights > 1, brake: w.brake, reverse: w.reverse, engine: w.engine }; let more = false;
    for (const k of WORK) { const t = +to[k], v = this.on[k]; if (v === t) continue; const n = v + (t - v) * (1 - Math.exp(-dt * (k === 'brake' || k === 'reverse' ? 34 : k === 'engine' ? 3 : 14))); this.on[k] = Math.abs(n - t) < 0.012 ? t : n; this.stillOld = true; if (this.on[k] !== t) more = true; }
    // In a house one switch is for all its lamps, those of the rooms too.
    if (this.rooted) this.domeOn = this.on.day > 0.02;
    return more;
  };
  P.lampsAt = function () { this.easeLamps(1e3); };
  // Where the indicators are in their flash. Gives back how many milliseconds
  // until something changes again.
  P.signal = function (now) {
    const w = this.wants, was = this.sigNow, all = 60 / RATE, long = all * LIT; let next = Infinity, q = [0, -1, 0, -1], bits = 0;
    if (w.flash && this.beats.length) {
      const held = w.hold !== null, t = held ? w.hold : part_(Math.max(0, now - w.sinceF) / 1000 / ROUND);
      this.beats.forEach((p, i) => { const x = part_(t - p); if (x < 0.10 || (x >= 0.16 && x < 0.26)) bits |= 1 << i; if (!held) for (const e of [0, 0.10, 0.16, 0.26]) next = Math.min(next, Math.max(part_(p + e - t), 1e-3) * ROUND * 1000); });
    }
    if (bits !== this.flashNow) { this.flashNow = bits; this.stamp++; }
    if (w.turn) {
      const t = w.hold !== null ? w.hold * all * 0.9999 : (Math.max(0, now - w.since) / 1000) % all, env = t < long ? 1 : Math.max(0, 1 - (t - long) / FADE), front = this.sweep && t < this.sweep ? t / this.sweep : 1, on = [env, front], off = [0, -1];
      q = [...(w.turn !== 'right' ? on : off), ...(w.turn !== 'left' ? on : off)]; if (w.hold === null) next = Math.min(next, t < this.sweep ? 0 : t < long ? (long - t) * 1000 : t < long + FADE ? 0 : (all - t) * 1000);
    }
    if (q.some((x, i) => x !== was[i])) { if (q[1] < 0 !== was[1] < 0 || q[3] < 0 !== was[3] < 0) this.stillOld = true; this.sigNow = q; this.stamp++; }
    return next;
  };
  // Brings what the shaders know of the lamps up to date, for one of the pictures.
  P.burn = function (part = 0) {
    if (this.stillOld) {
      this.stillOld = false; for (const m of this.mats) if (m.does) m.u.set(still(this, m), 8);
      if (this.tTree) { const g = this.g, gl = g.gl, d = this.tree.data, at = this.tree.mats * 4; this.mats.forEach((m, i) => { if (m.does) { d.set([m.u[8], m.u[9], m.u[10], m.u[11]], at + i * 16 + 4); if (!m.clear) d.set(m.u.subarray(28, 32), at + i * 16 + 8); } }); gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D, this.tTree); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, this.tree.mats / 2048, 2048, 1, gl.RGBA, gl.FLOAT, d.subarray(at, at + 8192)); }
      if (this.reach) this.mixLamps(0);
    }
    const key = part === 1 ? null : part > 3 ? 'f' + part : (part ? 't' : 'a' + this.flashNow + '/') + this.sigNow.join(); if (key && this.reach && key !== this.mixedAs) { this.mixedAs = key; this.mixLamps(1, part); }
  };
  P.mixLamps = function (which, part) {
    const g = this.g, gl = g.gl, h = this.rows, F = this.floorS[0].w, col = new Float32Array(72), floor = new Float32Array(72); let any = false;
    this.lit.forEach((q, i) => { const c = which ? this.blinkNow(q, part) : this.stillNow(q); if (top3(c) > 0) any = true; col.set(c.map((x) => x * q.k), i * 3); const m = 1.48 / (1 + 0.12 * top3(c)); floor.set(c.map((x) => x * q.k * m), i * 3); }); this.any = this.any || [true, true]; if (!any && !this.any[which]) return; this.any[which] = any;
    gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE); g.bind('tPts', null); g.bind(which ? 'tShineG' : 'tShineF', null); const p = g.use(g.program(S.fill, S.mixF), { uG: col, uFrom: h * (3 + which) }), layers = (of) => { for (let k = 0; k < 6; k++) g.bind('tL' + k, of[k] || g.black); };
    layers(this.reach); g.into(this.fPts, 1024, h, 0, h * (3 + which)); g.fill(); layers(this.reachF); g.put(p, { uFrom: 0, uG: floor }); g.into(this.fFloorS[which], F, F); g.fill();
  };

  // Every lamp as a handful of small places that shine, taken from what glows
  // in the file, the same way for every maker. Lamps are kept apart by what
  // they are made of and by side, strips that sweep in two halves.
  P.sources = function (glb) {
    const r = BV.chance(5), pos = glb.pos, idx = glb.idx, uv = glb.uv, mid = this.mid[2], corners = {}, white = []; let halves = 2, sets;
    const gather = () => { sets = new Map(); for (const q of this.list) {
      const m = this.mats[q.mat], d = m.does; if (!d || q.group.wheel || m.window) continue; const L = Math.max(...Object.values(d).map(top3)); if (L < 0.05) continue;
      for (let i = q.first; i < q.first + q.count; i += 3) {
        const a = [0, 1, 2].map((k) => [0, 1, 2].map((c) => pos[idx[i + k] * 3 + c])), n = V.cross(V.sub(a[1], a[0]), V.sub(a[2], a[0])), s = V.len(n) / 2; if (s < 1e-9) continue;
        const c = V.mul(V.add(V.add(a[0], a[1]), a[2]), 1 / 3), side = m.side || (d.turn || Math.abs(c[0]) > 0.3 ? (c[0] > 0 ? 1 : -1) : 0), place = d.flash ? this.beatOf(uv[idx[i] * 4]) : -1, along = !d.turn || d.flash ? -1 : m.lamp ? (uv[idx[i] * 4] + uv[idx[i + 1] * 4] + uv[idx[i + 2] * 4]) / 3 : 0, half = along < 0 ? -1 : m.lamp ? Math.min(halves - 1, Math.floor(along * halves)) : 9;
        const key = [q.mat, side, half, place].join(), set = sets.get(key) || sets.set(key, { mat: q.mat, side, beat: place, seg: half < 0 ? null : half === 9 ? [-1, 0] : [half / halves, (half + 1) / halves], L, tris: [], area: 0 }).get(key);
        set.tris.push({ a, n: V.mul(n, 0.5 / s), w: s, c }); set.area += s;
      }
    } };
    gather(); if (sets.size > 24) { halves = 1; gather(); }
    let all = [...sets.values()].sort((a, b) => b.area * b.L - a.area * a.L); all = all.slice(0, 24); const power = (q) => Math.sqrt(q.area * q.L), sum = all.reduce((s, q) => s + power(q), 0) || 1; this.shiners = []; this.glows = [];
    this.lit = all.map((q, g) => {
      const m = this.mats[q.mat], d = m.does, red = d.tail || (d.brake && !d.turn), k = (m.u[11] === 5 ? 0.25 : 1) * (red ? 0.6 : 1), N = Math.max(4, Math.min(26, Math.round((150 * power(q)) / sum))); let run = 0, i = 0;
      for (const t of q.tris) { run += t.w; while (i < N && run >= ((i + 0.5) / N) * q.area) { let u = r(), v = r(); if (u + v > 1) { u = 1 - u; v = 1 - v; } const p = V.add(t.a[0], V.add(V.mul(V.sub(t.a[1], t.a[0]), u), V.mul(V.sub(t.a[2], t.a[0]), v))); this.shiners.push({ p: V.add(p, V.mul(t.n, 0.001)), n: t.n, w: q.area / N, g }); i++; } }
      const c = [0, 1, 2].map((e) => q.tris.reduce((s, t) => s + t.c[e] * t.w, 0) / q.area), front = c[2] > mid; if (d.day || d.beam || d.high) white.push(...q.tris);
      if (!d.beam && !d.high && !(d.day && !d.turn)) this.glows.push({ p: c, w: q.area, g, round: !!d.flash, dir: [0, 0.02, front ? 1 : -1] });
      if (Math.abs(c[0]) > 0.25) { const key = (c[0] > 0 ? 'l' : 'r') + (front ? 'f' : 'b'); (corners[key] = corners[key] || []).push(...q.tris); }
      return { mat: q.mat, side: q.side, seg: q.seg, beat: q.beat, z: c[2], k };
    });
    // Round each corner's lamps: only there rays are worth their cost.
    this.near = ['lf', 'rf', 'lb', 'rb'].map((k) => { const s = corners[k]; if (!s || !s.length) return [0, -9, 0, 0]; const by = (c) => [...s].sort((a, b) => a.c[c] - b.c[c])[s.length >> 1].c[c], m = [by(0), by(1), by(2)]; let far = 0; for (const t of s) { const d = V.len(V.sub(t.c, m)); if (d < 0.62) far = Math.max(far, d); } return [...m, Math.min(0.62, far + 0.07)]; });
    this.beams = this.findBeams(white);
  };
  // The projectors: as the card says, else what is called one in the file. Spot lamps and light bars only shine
  // with the high beam, so they count only where there is no dipped one.
  P.findBeams = function (white) {
    const f = this.glb.lights || (this.entry.facts || {}).lights || [], ahead_ = (l) => l.group === 'front' || l.group === 'beam' || l.group === 'high', out = [], ahead = (x) => V.unit([x > 0 ? 0.05 : -0.05, -0.012, 1]); const all = f.filter((l) => l.kind === 'beam' && ahead_(l)), dipped = all.filter((l) => l.group !== 'high'); let list = (dipped.length ? dipped : all).map((l) => ({ p: l.p[0], r: l.r / 0.9, look: l.dir, dome: true }));
    const lump = (tris, wide) => { const c = []; for (const t of tris) { let k = c.find((q) => V.len(V.sub(V.mul(q.s, 1 / q.w), t.c)) < wide); if (!k) c.push((k = { s: [0, 0, 0], w: 0, n: [0, 0, 0], t: [] })); k.s = V.add(k.s, V.mul(t.c, t.w)); k.n = V.add(k.n, V.mul(t.n, t.w)); k.w += t.w; k.t.push(t.c); } return c.map((k) => { const p = V.mul(k.s, 1 / k.w); return { p, look: V.unit(k.n), r: Math.max(...k.t.map((q) => V.len(V.sub(q, p)))) * 1.1 }; }); };
    if (!list.length) { const tris = []; for (const q of this.list) { const m = this.mats[q.mat]; if (m.u[11] !== 5 || q.inside) continue; const g = this.glb; for (let i = q.first; i < q.first + q.count; i += 3) { const a = [0, 1, 2].map((k) => [0, 1, 2].map((c) => g.pos[g.idx[i + k] * 3 + c])), n = V.cross(V.sub(a[1], a[0]), V.sub(a[2], a[0])); if (V.len(n) > 1e-9) tris.push({ c: V.mul(V.add(V.add(a[0], a[1]), a[2]), 1 / 3), n: V.unit(n), w: V.len(n) }); } } list = lump(tris.filter((t) => t.c[2] > this.mid[2]), 0.06); }
    if (!list.length) list = f.filter((l) => l.kind === 'spot' && ahead_(l)).map((l) => ({ p: l.p[0], r: l.r * 1.6, look: l.dir }));
    for (const side of [1, -1]) { const some = list.filter((l) => l.p[0] * side > 0).sort((a, b) => Math.abs(a.p[0]) - Math.abs(b.p[0])); while (some.length > 2) { let k = 0, best = 9; for (let i = 0; i + 1 < some.length; i++) { const d = V.len(V.sub(some[i].p, some[i + 1].p)); if (d < best) { best = d; k = i; } } const [a, b] = some.splice(k, 2); some.splice(k, 0, { p: V.mix(a.p, b.p, 0.5), r: Math.max(a.r, b.r), look: a.look }); } for (const l of some) out.push({ ...l, dir: ahead(l.p[0]) }); }
    return out.slice(0, 4);
  };

  // Once for each vehicle: its lamps do not care where it stands. How far each
  // one reaches, over the vehicle and over the floor.
  P.shineOn = function (rect, ground) {
    for (const t of [...(this.reach || []), ...(this.reachF || []), ...(this.floorS || [])]) this.g.gl.deleteTexture(t); for (const f of this.fFloorS || []) this.g.gl.deleteFramebuffer(f); this.g.forget(); this.shineG = ground;
    const g = this.g, gl = g.gl, h = this.rows, F = 256, n = Math.ceil(this.lit.length / 4), T = (w, h, nearest) => g.texture({ w, h, format: 'RGBA16F', nearest }), one = (s) => ({ uTree: this.treeAt, uD: s.p, uN: s.n, uC: [0, 1, 2, 3].map((k) => (k === (s.g & 3) ? s.w : 0)) });
    this.reach = []; this.reachF = []; this.floorS = [T(F, F), T(F, F)]; this.fFloorS = this.floorS.map((t) => g.target([t])); gl.clearColor(0, 0, 0, 0); for (const f of this.fFloorS) { gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.clear(gl.COLOR_BUFFER_BIT); }
    gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.blendFunc(gl.ONE, gl.ONE); g.bind('tTree', this.tTree); g.bind('tPos', this.tPos); g.bind('tDir', this.tDir);
    for (let k = 0; k < n; k++) for (const floor of [false, true]) {
      const t = floor ? T(F, F) : T(1024, h, true), f = g.target([t]), p = g.use(g.program(S.fill, floor ? S.shineFloorF : S.shineF), floor ? { uFloorR: rect, uGround: ground } : null); (floor ? this.reachF : this.reach).push(t);
      if (floor) g.into(f, F, F); else g.into(f, 1024, h); gl.disable(gl.BLEND); gl.clear(gl.COLOR_BUFFER_BIT); gl.enable(gl.BLEND); for (const s of this.shiners) if (s.g >> 2 === k) { g.put(p, one(s)); g.fill(); } gl.deleteFramebuffer(f);
    }
    gl.disable(gl.BLEND); this.stillOld = true; this.mixedAs = null; this.any = null;
  };
  // What rays look up, new whenever the light or the paint has changed.
  P.points = function (place) {
    const g = this.g, gl = g.gl, h = this.rows; if (!this.tPts) { this.tPts = g.texture({ w: 1024, h: h * 5, format: 'RGBA16F', nearest: true }); this.fPts = g.target([this.tPts]); gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT); }
    gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE); g.bind('tPts', null); g.bind('tDir', this.tDir); g.bind('tAlb', this.tAlb); g.bind('tTree', this.tTree); g.bind('tBake', this.bake); g.bind('tRoom', this.room);
    const p = g.use(g.program(S.fill, S.ptsF), { uTree: this.treeAt, uSunC: place.sunC, uRows: h }); for (let k = 0; k < 3; k++) { g.into(this.fPts, 1024, h, 0, h * k); g.put(p, { uPart: k }); g.fill(); }
  };
  P.freeLamps = function () { const gl = this.g.gl; for (const t of [...(this.reach || []), ...(this.reachF || []), ...(this.floorS || []), this.tPts]) if (t) gl.deleteTexture(t); for (const f of [...(this.fFloorS || []), this.fPts]) if (f) gl.deleteFramebuffer(f); };

  // What the shaders are told of the lamps, for a place.
  const flat = (a, n) => { const o = new Float32Array(n * 4); a.slice(0, n).forEach((v, i) => o.set(v, i * 4)); return o; };
  P.lampValues = function (place, part = 0) {
    if (!this.beamA) { this.nearA = flat(this.near, 4); this.beamA = flat(this.beams.map((b) => [...b.p, b.dome ? b.r : -b.r]), 4); this.beamD = flat(this.beams.map((b) => [...b.look, 0]), 4); }
    return { uSpill: place.p.spill || 2.2, uNear: this.nearA, uBeam: this.beamA, uBeamD: this.beamD, uRowsP: this.rows, uTree: this.treeAt, uSig: part > 3 ? [0, -1, 0, -1] : this.sigNow, uBeat: [0, 1, 2, 3].map((i) => this.beats[i] ?? this.beats[0] ?? 0), uFlash: [0, 1, 2, 3].map((i) => (part > 3 ? +(i === part - 4) : part ? 0 : this.flashNow >> i & 1)), uHigh: this.on.high };
  };
  P.thrown = function (place) { if (this.spots === undefined) this.spots = this.lit.some((q) => q.z > this.mid[2] && this.mats[q.mat].does.fog);
    const k = (place.p.beam || [1, 1, 1])[0] * 520 * (this.on.beam + 0.8 * this.on.high + (this.spots ? 0.7 * this.on.fog : 0)), n = Math.max(1, this.beams.length); return { uPool: place.p.pool || 20, uHead: flat(this.beams.map((b) => [...b.p, (k * 2) / n]), 4), uHeadD: flat(this.beams.map((b) => [...b.dir, 0]), 4) }; };

  // The pieces of the lamps once more, with rays (`S.sparkF`): only what is seen.
  BV.View.prototype.sparks = function (car, values, glass) {
    const g = this.g, gl = g.gl, some = car.list.filter((q) => !!car.mats[q.mat].clear === glass && (glass ? q.dome : q.lamp)); if (!some.length) return; const p = g.use(g.program(S.carV, S.sparkF), values);
    gl.bindVertexArray(car.all); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); gl.depthMask(false);
    for (const q of some) { const m = car.mats[q.mat]; for (const k in m.tex) if (m.tex[k]) g.bind(k, m.tex[k]); g.put(p, { uAnim: q.group.anim, uM: m.u, uGlass: glass ? 1 : 0, uTraced: 1, uSoft: car.dentN && m.surface > 0 && m.surface < 4 ? 1 : 0 }); if (m.twoSided && !glass) gl.disable(gl.CULL_FACE); else { gl.enable(gl.CULL_FACE); gl.cullFace(gl.BACK); } gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4); }
    gl.disable(gl.CULL_FACE); gl.disable(gl.BLEND); if (!glass) gl.depthMask(true);
  };

  // Shafts and stars, over the picture with its depth. `part` 2: only what blinks.
  BV.View.prototype.air = function (car, place, vp, eye, w, h, part, seed, own = null) {
    const g = this.g, gl = g.gl, k = place.p.beam || [1, 1, 1], n = Math.max(1, car.beams.length), A = [], B = [], C = [], beam = part > 1 ? 0 : car.on.beam + 0.6 * car.on.high; let star = 0;
    for (let i = 0; i < 4; i++) { const b = car.beams[i]; A.push(b ? [...b.p, b.r] : [0, 0, 0, 0]); B.push(b ? [...b.dir, 5.5] : [0, 0, 1, 1]); C.push(b && beam > 0.01 ? [1, 0.985, 0.95, (0.055 * k[1] * beam * 2) / n] : [0, 0, 0, 0]); if (b) star = beam; }
    // At the back, and where it blinks: the strongest few.
    const some = car.glows.map((b) => { const q = car.lit[b.g], c = [0, 0, 0]; if (part < 2) car.stillNow(q).forEach((x, i) => (c[i] += x)); if (part !== 1) car.blinkNow(q, part).forEach((x, i) => (c[i] += x)); const m = top3(c); return { b, c, m, w: m * b.w * (q.k > 0.5 ? 1 : 0) }; }).filter((x) => x.w > 1e-6).sort((a, b) => b.w - a.w).slice(0, 4);
    for (const x of some) { A.push([...x.b.p, 0.05]); B.push([...(x.b.round ? V.unit(V.sub(eye, x.b.p)) : x.b.dir), 1.7]); C.push([...x.c.map((v) => v / x.m), Math.min(0.020, 0.75 * k[1] * x.w)]); }
    if (k[1] <= 0) for (const c of C) c[3] = 0; if (k[1] <= 0 ? star * k[2] < 0.01 : !some.length && beam < 0.01) return;
    if (!own) { gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.ms); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, this.fDepth); gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.DEPTH_BUFFER_BIT, gl.NEAREST); }
    gl.bindFramebuffer(gl.FRAMEBUFFER, own ? own.fAir : this.fHdr); gl.viewport(0, 0, w, h); gl.disable(gl.DEPTH_TEST); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); g.bind('tC', own ? own.depth : this.depth); g.bind('tDetail', this.shared.detail);
    g.use(g.program(S.airV, S.airF), { uVP: vp, uInv: M.inv(vp), uEye: eye, uA: flat(A, 8), uB: flat(B, 8), uCol: flat(C, 8), uSize: [w, h], uStar: [k[2] * star * 5, 0.26], uStarC: [1, 0.98, 0.95], uGround: car.ground, uSeed: seed, uSteps: 7, uHigh: car.on.high }); g.fill(); gl.disable(gl.BLEND);
  };
})();
