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
  S.shineFloorF = BV.TREE + `in vec2 vT;out vec4 o;uniform vec3 uD,uN;uniform vec4 uC,uFloorR;
void main(){vec2 g=(vT*2.-1.)*uFloorR.zw+uFloorR.xy;vec3 p=vec3(g.x,.001,g.y),q=uD-p;float l=dot(q,q),t=sqrt(l);q/=t;float s=-dot(uN,q);if(s<=0.)discard;
 Hit h;vec3 tint;if(meet(p,q,t-.0014,true,h,tint))discard;o=uC*(q.y*s/l*max(tint.r,max(tint.g,tint.b)));}`;
  // All that a ray wants to know of a point, in one picture: which way it
  // faces, its colour, the light on it, the light of the lamps on it.
  S.ptsF = `out vec4 o;uniform sampler2D tDir,tAlb,tTree,tBake,tShine,tRoom;uniform ivec2 uTree;uniform vec3 uSunC;uniform int uPart,uRows;
void main(){ivec2 i=ivec2(gl_FragCoord.xy);i.y-=uRows*uPart;
 if(uPart==0)o=vec4(texelFetch(tDir,i,0).xyz,0.);
 else if(uPart==1){vec4 a=texelFetch(tAlb,i,0);int m=uTree.y+int(a.a*255.+.5)*4;o=vec4(a.rgb*texelFetch(tTree,ivec2(m&2047,m>>11),0).rgb,1.);}
 else if(uPart==2){vec4 r=texelFetch(tRoom,i,0);o=vec4(texelFetch(tBake,i,0).rgb+uSunC*r.a,1.);}
 else o=vec4(texelFetch(tShine,i,0).rgb,texelFetch(tRoom,i,0).r);}`;

  // Air with a little dust in it, and the star. Whether a lamp can be seen is
  // asked once, not for every pixel.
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
uniform vec4 uA[8],uB[8],uCol[8];uniform vec2 uSize,uStar;uniform float uSeed;uniform vec3 uStarC;
void main(){
 float z=texelFetch(tC,ivec2(gl_FragCoord.xy),0).r;vec4 p=uInv*vec4(vT*2.-1.,z*2.-1.,1.);vec3 d=p.xyz/p.w-uEye;float far=length(d);d/=far;if(z>.99999)far=60.;if(d.y<-1e-4)far=min(far,-uEye.y/d.y);
 float jit=fract(ign(gl_FragCoord.xy)+uSeed*.61803399);vec3 c=vec3(0);
 for(int i=0;i<8;i++){
  if(uCol[i].w<=0.)continue;vec3 a=uA[i].xyz-uEye,f=uB[i].xyz;float reach=uB[i].w,tc=dot(a,d),D=max(length(a-d*tc),uA[i].w*.7);
  float t0=max(0.,tc-reach),t1=min(far,tc+reach);if(t1<=t0||D>reach)continue;
  float h0=atan((t0-tc)/D),h1=atan((t1-tc)/D),s=0.;
  for(int j=0;j<uSteps;j++){
   float t=tc+D*tan(mix(h0,h1,(float(j)+jit)/float(uSteps)));vec3 w=uEye+d*t-uA[i].xyz;float l=length(w);w/=l;float g=dot(w,f),k=0.;if(g<=.02||l>reach)continue;
   vec3 x=normalize(cross(vec3(0,1,0),f)),y=cross(f,x);vec2 q=vec2(dot(w,x),dot(w,y))/g;
   if(i<4){ // A cone of light; the glass in front of it draws rays into it.
    float ray=dust(q*vec2(.55,1.1)+float(i)*.31)*.62+dust(q*vec2(1.5,2.6)+float(i)*.17+.4)*.38;ray=.25+1.75*smoothstep(.28,.72,ray);
    k=(exp(-q.x*q.x*14.-(q.y+.05)*(q.y+.05)*60.)+.30*exp(-dot(q,q)*5.))*ray;
   }else{float ray=dust(q*.3+float(i)*.23);k=pow(g,2.5)*(.45+1.1*ray);}
   // Dust sends most of the light on, so shafts are brightest against the lamp.
   float m=max(-dot(w,d),0.),ph=.55*(1.+2.*m*m*m);k*=ph*(.30+l*1.15)*smoothstep(reach,reach*.15,l)*smoothstep(uA[i].w*.2,uA[i].w*1.5,l);s+=k;}
  c+=uCol[i].rgb*uCol[i].w*s/float(uSteps)*(h1-h0)/D;}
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

  const P = BV.Car.prototype;

  // Every lamp as a handful of small places that shine, taken from what glows
  // in the file, the same way for every maker. Colour groups: 0 white, 1 red,
  // 2 amber.
  P.sources = function (glb) {
    const r = BV.chance(5), sets = [new Map(), new Map(), new Map()], hue = [[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]], pos = glb.pos, idx = glb.idx, mid = this.mid[2];
    for (const q of this.list) {
      const m = this.mats[q.mat]; if (!m.lit || m.screen || q.inside || q.group.wheel) continue; const g = m.amber ? 2 : m.red ? 1 : 0, L = Math.max(...m.emit) * (m.u[11] === 5 ? 0.25 : 1); if (L < 0.05) continue;
      for (let i = q.first; i < q.first + q.count; i += 3) {
        const a = [0, 1, 2].map((k) => [0, 1, 2].map((c) => pos[idx[i + k] * 3 + c])), n = V.cross(V.sub(a[1], a[0]), V.sub(a[2], a[0])), s = V.len(n) / 2; if (s < 1e-9) continue;
        const c = V.mul(V.add(V.add(a[0], a[1]), a[2]), 1 / 3), key = (c[0] > 0 ? 'l' : 'r') + (c[2] > mid ? 'f' : 'b'), set = sets[g].get(key) || sets[g].set(key, []).get(key);
        set.push({ a, n: V.mul(n, 0.5 / s), w: s * L, c }); for (let k = 0; k < 3; k++) hue[g][k] += (m.emit[k] / Math.max(...m.emit)) * s * L; hue[g][3] += s * L;
      }
    }
    this.shineHue = hue.map((h) => (h[3] ? h.slice(0, 3).map((x) => x / h[3]) : [0, 0, 0])); this.shiners = []; const corners = {};
    sets.forEach((of, g) => { for (const [key, set] of of) {
      const all = set.reduce((s, t) => s + t.w, 0), N = g === 2 ? 8 : Math.max(8, Math.min(26, Math.round(all * 6000))); let sum = 0, k = 0;
      for (const t of set) { sum += t.w; while (k < N && sum >= ((k + 0.5) / N) * all) { let u = r(), v = r(); if (u + v > 1) { u = 1 - u; v = 1 - v; } const p = V.add(t.a[0], V.add(V.mul(V.sub(t.a[1], t.a[0]), u), V.mul(V.sub(t.a[2], t.a[0]), v))); this.shiners.push({ p: V.add(p, V.mul(t.n, 0.001)), n: t.n, w: all / N, g }); k++; } }
      if (g < 2) (corners[key] = corners[key] || []).push(...set);
    } });
    // Round each corner's lamps: only there rays are worth their cost.
    this.near = ['lf', 'rf', 'lb', 'rb'].map((k) => { const s = corners[k]; if (!s || !s.length) return [0, -9, 0, 0]; const by = (c) => [...s].sort((a, b) => a.c[c] - b.c[c])[s.length >> 1].c[c], m = [by(0), by(1), by(2)]; let far = 0; for (const t of s) { const d = V.len(V.sub(t.c, m)); if (d < 0.62) far = Math.max(far, d); } return [...m, Math.min(0.62, far + 0.07)]; });
    this.beams = this.findBeams(sets[0]);
    // Behind: a few middles of the red light, for the glow in the air.
    this.glows = []; for (const key of ['lb', 'rb']) { const s = sets[1].get(key); if (!s) continue; const low = s.filter((t) => V.len(V.sub(t.c, this.near[key === 'lb' ? 2 : 3])) < 0.62).sort((a, b) => a.c[0] - b.c[0]); for (let k = 0; k < 2; k++) { const part = low.slice(Math.floor((k * low.length) / 2), Math.floor(((k + 1) * low.length) / 2)), w = part.reduce((q, t) => q + t.w, 0); if (w) this.glows.push({ p: [0, 1, 2].map((c) => part.reduce((q, t) => q + t.c[c] * t.w, 0) / w), w }); } }
  };
  // The projectors: as the card says, else what is called one in the file.
  P.findBeams = function (white) {
    const f = (this.entry.facts || {}).lights || [], out = [], ahead = (x) => V.unit([x > 0 ? 0.05 : -0.05, -0.012, 1]); let list = f.filter((l) => l.kind === 'beam' && l.group === 'front').map((l) => ({ p: l.p[0], r: l.r / 0.9, look: l.dir, dome: true }));
    const lump = (tris, wide) => { const c = []; for (const t of tris) { let k = c.find((q) => V.len(V.sub(V.mul(q.s, 1 / q.w), t.c)) < wide); if (!k) c.push((k = { s: [0, 0, 0], w: 0, n: [0, 0, 0], t: [] })); k.s = V.add(k.s, V.mul(t.c, t.w)); k.n = V.add(k.n, V.mul(t.n, t.w)); k.w += t.w; k.t.push(t.c); } return c.map((k) => { const p = V.mul(k.s, 1 / k.w); return { p, look: V.unit(k.n), r: Math.max(...k.t.map((q) => V.len(V.sub(q, p)))) * 1.1 }; }); };
    if (!list.length) { const tris = []; for (const q of this.list) { const m = this.mats[q.mat]; if (m.u[11] !== 5 || q.inside) continue; const g = this.glb; for (let i = q.first; i < q.first + q.count; i += 3) { const a = [0, 1, 2].map((k) => [0, 1, 2].map((c) => g.pos[g.idx[i + k] * 3 + c])), n = V.cross(V.sub(a[1], a[0]), V.sub(a[2], a[0])); if (V.len(n) > 1e-9) tris.push({ c: V.mul(V.add(V.add(a[0], a[1]), a[2]), 1 / 3), n: V.unit(n), w: V.len(n) }); } } list = lump(tris.filter((t) => t.c[2] > this.mid[2]), 0.06); }
    if (!list.length) list = f.filter((l) => l.kind === 'spot' && l.group === 'front').map((l) => ({ p: l.p[0], r: l.r * 1.6, look: l.dir }));
    for (const side of [1, -1]) { const some = list.filter((l) => l.p[0] * side > 0).sort((a, b) => Math.abs(a.p[0]) - Math.abs(b.p[0])); while (some.length > 2) { let k = 0, best = 9; for (let i = 0; i + 1 < some.length; i++) { const d = V.len(V.sub(some[i].p, some[i + 1].p)); if (d < best) { best = d; k = i; } } const [a, b] = some.splice(k, 2); some.splice(k, 0, { p: V.mix(a.p, b.p, 0.5), r: Math.max(a.r, b.r), look: a.look }); } for (const l of some) out.push({ ...l, dir: ahead(l.p[0]) }); }
    return out.slice(0, 4);
  };

  // Once for each vehicle: its lamps do not care where it stands.
  P.shineOn = function (rect) {
    const g = this.g, gl = g.gl, h = this.rows, F = 256; if (this.shine) { gl.deleteTexture(this.shine); gl.deleteTexture(this.shineFloor); }
    this.shine = g.texture({ w: 1024, h, format: 'RGBA16F', nearest: true }); this.shineFloor = g.texture({ w: F, h: F, format: 'RGBA16F' });
    const a = g.target([this.shine]), b = g.target([this.shineFloor]); gl.clearColor(0, 0, 0, 0); for (const f of [a, b]) { gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.clear(gl.COLOR_BUFFER_BIT); }
    gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); g.bind('tTree', this.tTree); g.bind('tPos', this.tPos); g.bind('tDir', this.tDir);
    const one = (s) => ({ uTree: this.treeAt, uD: s.p, uN: s.n, uC: [0, 1, 2, 3].map((k) => (k === s.g ? s.w : 0)) });
    g.into(a, 1024, h); let p = g.use(g.program(S.fill, S.shineF)); for (const s of this.shiners) { g.put(p, one(s)); g.fill(); }
    g.into(b, F, F); p = g.use(g.program(S.fill, S.shineFloorF), { uFloorR: rect }); for (const s of this.shiners) { g.put(p, one(s)); g.fill(); }
    gl.disable(gl.BLEND); gl.deleteFramebuffer(a); gl.deleteFramebuffer(b);
  };
  // What rays look up, new whenever the light or the paint has changed.
  P.points = function (place) {
    const g = this.g, gl = g.gl, h = this.rows; if (!this.tPts) this.tPts = g.texture({ w: 1024, h: h * 4, format: 'RGBA16F', nearest: true }); const f = g.target([this.tPts]);
    gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND); gl.disable(gl.CULL_FACE); g.bind('tPts', null); g.bind('tDir', this.tDir); g.bind('tAlb', this.tAlb); g.bind('tTree', this.tTree); g.bind('tBake', this.bake); g.bind('tShine', this.shine); g.bind('tRoom', this.room);
    const p = g.use(g.program(S.fill, S.ptsF), { uTree: this.treeAt, uSunC: place.sunC, uRows: h }); for (let k = 0; k < 4; k++) { g.into(f, 1024, h, 0, h * k); g.put(p, { uPart: k }); g.fill(); }
    gl.deleteFramebuffer(f); this.ptsOld = false;
  };

  // What the shaders are told of the lamps, for a place.
  const flat = (a, n) => { const o = new Float32Array(n * 4); a.slice(0, n).forEach((v, i) => o.set(v, i * 4)); return o; };
  P.lampValues = function (place) {
    const p = place.p, k = p.spill || 2.2, on = [this.lamps, this.lamps, this.blink]; if (this.beamA) return { uShine: this.shineHue.flatMap((c, i) => c.map((x) => x * k * on[i] * [1, 0.6, 1][i])), uNear: this.nearA, uBeam: this.beamA, uBeamD: this.beamD, uRowsP: this.rows, uTree: this.treeAt };
    this.nearA = flat(this.near, 4); this.beamA = flat(this.beams.map((b) => [...b.p, b.dome ? b.r : -b.r]), 4); this.beamD = flat(this.beams.map((b) => [...b.look, 0]), 4); return this.lampValues(place);
  };
  P.thrown = function (place) { const k = (place.p.beam || [1, 1, 1])[0] * 520 * this.lamps, n = Math.max(1, this.beams.length); return { uPool: place.p.pool || 20, uHead: flat(this.beams.map((b) => [...b.p, (k * 2) / n]), 4), uHeadD: flat(this.beams.map((b) => [...b.dir, 0]), 4) }; };

  // The pieces of the lamps once more, with rays (`S.sparkF`): only what is seen.
  BV.View.prototype.sparks = function (car, values, glass) {
    const g = this.g, gl = g.gl, some = car.list.filter((q) => !!car.mats[q.mat].clear === glass && (glass ? q.dome : q.lamp)); if (!some.length) return; const p = g.use(g.program(S.carV, S.sparkF), values);
    gl.bindVertexArray(car.all); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); gl.depthMask(false);
    for (const q of some) { const m = car.mats[q.mat]; for (const k in m.tex) if (m.tex[k]) g.bind(k, m.tex[k]); g.put(p, { uAnim: q.group.anim, uM: m.u, uGlass: glass ? 1 : 0, uTraced: 1, uSoft: car.dentN && m.surface > 0 && m.surface < 4 ? 1 : 0 }); if (m.twoSided && !glass) gl.disable(gl.CULL_FACE); else { gl.enable(gl.CULL_FACE); gl.cullFace(gl.BACK); } gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4); }
    gl.disable(gl.CULL_FACE); gl.disable(gl.BLEND); if (!glass) gl.depthMask(true);
  };

  // Shafts and stars, over the picture with its depth.
  BV.View.prototype.air = function (car, place, vp, eye, w, h) {
    const g = this.g, gl = g.gl, k = place.p.beam || [1, 1, 1], n = Math.max(1, car.beams.length), A = [], B = [], C = []; if (car.lamps < 0.01 || (!car.beams.length && !car.glows.length)) return;
    for (let i = 0; i < 4; i++) { const b = car.beams[i]; A.push(b ? [...b.p, b.r] : [0, 0, 0, 0]); B.push(b ? [...b.dir, 5.5] : [0, 0, 1, 1]); C.push(b ? [1, 0.985, 0.95, (0.055 * k[1] * car.lamps * 2) / n] : [0, 0, 0, 0]); }
    const all = car.glows.reduce((s, b) => s + b.w, 0) || 1; for (const b of car.glows) { A.push([...b.p, 0.05]); B.push([0, 0.02, -1, 1.7]); C.push([1, 0.035, 0.02, 0.045 * k[1] * car.lamps * (b.w / all)]); }
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, this.ms); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, this.fDepth); gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.DEPTH_BUFFER_BIT, gl.NEAREST);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.fHdr); gl.viewport(0, 0, w, h); gl.disable(gl.DEPTH_TEST); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE); g.bind('tC', this.depth); g.bind('tDetail', this.shared.detail);
    g.use(g.program(S.airV, S.airF), { uVP: vp, uInv: M.inv(vp), uEye: eye, uA: flat(A, 8), uB: flat(B, 8), uCol: flat(C, 8), uSize: [w, h], uStar: [k[2] * car.lamps * 5, 0.30], uStarC: [1, 0.98, 0.95], uSeed: this.n, uSteps: 7 }); g.fill(); gl.disable(gl.BLEND);
  };
})();
