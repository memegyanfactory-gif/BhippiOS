// Rain on what is rooted: buildings, streets, roads. Porous things soak it up,
// get darker and shine; on smooth ones it stands in drops and runs down in thin
// lines; what lies flat holds puddles, its joints first. Under a roof it stays
// dry. How wet all is, is one number from 0 to 1, as mud is on a car.
'use strict';
(() => {
  const BV = window.BV, { V } = BV;

  // ---- for the shaders of the pieces and of the ground
  // `uRain`: how wet it is, how hard it rains, the time in seconds, and the
  // same as the first for the world. `uFall`: how far rain blurs under an edge,
  // the slack, and whether there are pictures from above.
  BV.RAIN = `
uniform vec4 uFall;uniform mat4 uFallM[4];uniform sampler2DShadow tFall;
// Rain drives a little to all sides. For each of four ways a picture from above
// tells what lies under something else; a face gets it from those it looks to.
float rained(vec3 P,vec3 n){
 if(uFall.z<.5)return n.y>-.05?1.:0.;
 float a=fract(ign(gl_FragCoord.yx+31.)+uSeed*.61803399)*2.*PI,s=0.,w=0.;
 for(int i=0;i<4;i++){
  vec3 d=vec3(i==0?.36:i==1?-.36:0.,1.,i==2?.36:i==3?-.36:0.);float k=max(dot(n,d),0.);if(k<.03)continue;w+=k;
  vec3 q=(uFallM[i]*vec4(P+n*uFall.y,1.)).xyz;if(any(lessThan(q,vec3(.002)))||any(greaterThan(q,vec3(.998)))){s+=k;continue;}
  float v=0.;for(int j=0;j<4;j++)v+=texture(tFall,vec3(clamp(q.xy+vogel(j,4.,a+float(i))*uFall.x,.001,.999)*.5+vec2(i&1,i>>1)*.5,q.z-.0012));s+=k*v*.25;}
 return w>0.?s/w:0.;}
`;
  BV.RINGS = `uniform vec4 uRain;
// Rings that drops make in standing water: how its surface leans.
vec2 ringed(vec2 p){
 vec2 s=vec2(0);if(uRain.y<=.01)return s;
 for(int i=0;i<3;i++){float f=float(i);vec2 q=p*(4.3+1.7*f)+f*vec2(3.71,9.13),c=floor(q),g=fwidth(q);vec3 h=rnd(ivec3(ivec2(c),71+i));
  float T=uRain.z*(1.3+.6*h.y)+h.x*8.,k=fract(T);vec3 e=rnd(ivec3(ivec2(c)+ivec2(int(floor(T))*7,0),91+i));if(e.z>uRain.y*.8)continue;
  vec2 d=q-c-.5-(e.xy-.5)*.44;float r=length(d),x=r-k*.27,w=(1.-k)*(1.-k)/(1.+pow(max(g.x,g.y)*46.,2.));
  s+=d/max(r,.001)*sin(x*105.)*exp(-x*x*330.)*w;}
 return s*.42;}
`; BV.RAIN += BV.RINGS;
  // The same for pieces alone: they have the pictures of noise.
  BV.RUNS = `
// Water that runs down an upright face in thin lines; x across and y up, in
// metres. How the surface leans to the side there, and how much is covered.
vec2 streams(vec2 p,float much){
 float side=0.,on=0.,px=max(length(vec2(dFdx(p.x),dFdy(p.x))),1e-5);
 for(int i=0;i<2;i++){float f=float(i),W=i==0?.056:.034,L=i==0?1.7:.95,x=p.x/W+f*5.3,c=floor(x);ivec3 at=ivec3(int(c),i,57);vec3 h=rnd(at),g=rnd(at+ivec3(0,0,1));
  if(h.x>much*.66)continue;
  vec4 z=textureLod(tDetail,vec2(p.y*.42,c*.137+f*.31),1.);float way=(z.g-.5)*.62+(z.r-.5)*.30;
  // It stops and goes on; above its head the line gets thinner and breaks up.
  float t=uRain.z*(.10+.16*h.y);t+=.10*sin(uRain.z*(.7+h.z)+h.z*6.28);
  float y=fract(p.y/L+t+h.z),k=pow(1.-y,1.3)*smoothstep(0.,.004,y),own=(.0019+.0022*g.x)*(1.+1.1*exp(-y*L*60.)),wide=max(own,px*.8);
  float dx=(fract(x)-.5-way*.55)*W/wide,run=smoothstep(.30,.55,textureLod(tDetail,vec2(p.y*3.1,c*.213+f*.4),1.).r+(1.-y)*.45);
  float m=(1.-smoothstep(.5,1.,abs(dx)))*min(1.,k*1.6)*run*own/wide;side+=dx*m;on=max(on,m);}
 return vec2(side,on);}
// Where water stands on a flat face, joints first. low: how high the place is.
float pooled(vec2 p,float low,float got){float L=mix(-.06,.425,smoothstep(.40,1.,got)),l=max(log2(max(length(fwidth(p)),1e-6)*54.),0.);return smoothstep(L+.012,L-.012,.50*textureLod(tDetail,p/19.,max(l,4.)).r+.20*textureLod(tDetail,p/7.+.3,max(l+1.4,3.5)).r+.05*texture(tDetail,p/2.6).g+low);}
`;

  // ---- what lies under something else
  const WAYS = [[0.36, 1, 0], [-0.36, 1, 0], [0, 1, 0.36], [0, 1, -0.36]].map(V.unit), SIZE = 1024, NONE = new Float32Array(64);
  // Four pictures of a piece from above, beside each other; made anew when a
  // part of it has moved. An awning that is let out keeps the street dry.
  BV.fallMap = (g, car, matrix) => {
    const S = BV.S, gl = g.gl, key = car.poseN + '/' + car.ground + '/' + car.moves.reduce((s, m) => s + (m.turns || 0), 0).toFixed(1); if (car.fall && car.fallKey === key) return;
    if (!car.fall) { car.fall = g.texture({ w: SIZE * 2, h: SIZE * 2, format: 'DEPTH' }); car.fFall = g.target([], car.fall); }
    const b = car.now || car, maps = WAYS.map((d) => matrix(d, b.lo, b.hi, 6 * Math.max(1, car.big), 0.05 * Math.max(1, car.big))); car.fallKey = key; car.fallM = new Float32Array(64); maps.forEach((m, i) => car.fallM.set(m.unit, i * 16)); car.fallR = 0.10 * Math.sqrt(Math.max(1, car.big)) / Math.max(...maps.map((m) => Math.max(m.wide, m.high)));
    g.bind('tFall', null); g.into(car.fFall, SIZE * 2, SIZE * 2); gl.disable(gl.BLEND); gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.disable(gl.CULL_FACE); gl.clear(gl.DEPTH_BUFFER_BIT); gl.enable(gl.POLYGON_OFFSET_FILL); gl.polygonOffset(1.5, 2);
    const p = g.use(g.program(S.depthV, S.none), { uSoft: 0, uDentN: 0 }); g.bind('tBelt', car.tBelt || g.black);
    maps.forEach((m, i) => {
      g.into(car.fFall, SIZE, SIZE, SIZE * (i & 1), SIZE * (i >> 1)); g.put(p, { uVP: m.clip }); gl.bindVertexArray(car.solid);
      for (const q of car.groups) { g.put(p, { uAnim: q.anim, uBelt: BV.Belt.told({ group: q }) }); gl.drawElements(gl.TRIANGLES, q.solid.count, gl.UNSIGNED_INT, q.solid.first * 4); }
      // Glass keeps the rain off too.
      gl.bindVertexArray(car.all); for (const q of car.list) if (car.mats[q.mat].clear) { g.put(p, { uAnim: q.group.anim, uBelt: BV.Belt.told(q) }); gl.drawElements(gl.TRIANGLES, q.count, gl.UNSIGNED_INT, q.first * 4); }
    });
    gl.disable(gl.POLYGON_OFFSET_FILL); gl.bindVertexArray(null);
  };
  BV.rainValues = (car, wet, fall, time) => ({ uRain: [wet, fall, time, 1], uFall: [car.fallR || 0, 0.02 * Math.min(2, Math.max(1, car.big)), car.fall ? 1 : 0, 0], uFallM: car.fallM || NONE });

  // ---- rain in the air
  // Short strokes between the eye and what it looks at. Each falls its way and
  // starts again elsewhere; none where something is over it.
  const AIR = [`uniform mat4 uVP;uniform vec3 uEye,uAhead,uRight,uUp;uniform vec4 uRain,uFall,uLook;uniform mat4 uFallM[4];uniform highp sampler2DShadow tFall;out float vK;out vec2 vS;
void main(){vec3 r=rnd(ivec3(gl_InstanceID,3,9));float z=uLook.z*(.03+.97*pow(r.x,.62)),H=z*uLook.y,v=7.5+2.5*r.y,L=2.2*H+.8,T=uRain.z*v/L+r.z,k=fract(T);
 vec3 q=rnd(ivec3(gl_InstanceID,int(mod(floor(T),997.)),11)),d=normalize(vec3(.13,-1.,.08)),P=uEye+uAhead*z+uRight*(q.x*2.-1.)*H*uLook.x*1.15+uUp*(q.y*2.-1.)*H*1.2-d*L*.5+d*L*k;
 // A pixel there, and how much of it the drop fills on its way.
 float px=2.*H/uLook.w,w=max(.0006+.0005*q.z*q.z,px*.40);bool e=gl_VertexID==1||gl_VertexID==2||gl_VertexID==4,u=gl_VertexID==2||gl_VertexID==4||gl_VertexID==5;vec3 s=normalize(cross(d,P-uEye));
 vS=vec2(e?1.:-1.,u?1.:-1.);vK=smoothstep(0.,.08,k)*smoothstep(1.,.92,k)*pow(.0008/w,.62)*step(r.y,uRain.y+.001)*smoothstep(.25,.9,z);
 if(uFall.z>.5){vec3 t=(uFallM[0]*vec4(P,1.)).xyz;if(all(greaterThan(t,vec3(.002)))&&all(lessThan(t,vec3(.998))))vK*=texture(tFall,vec3(t.xy*.5,t.z-.0012));}
 gl_Position=vK<.002?vec4(2.,2.,2.,1.):uVP*vec4(P+s*(e?w:-w)+d*(u?v*.024:0.),1.);}`, `in float vK;in vec2 vS;out vec4 o;uniform vec3 uSH0;void main(){vec2 q=max(1.-vS*vS,0.);o=vec4(uSH0*.62,.44*vK*q.x*sqrt(q.y));}`];
  BV.rainfall = (g, values, look) => {
    const S = BV.S, gl = g.gl; gl.enable(gl.BLEND); gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ZERO, gl.ONE); g.use(g.program(S.BITS.NOISE + AIR[0], AIR[1]), { ...values, ...look }); gl.bindVertexArray(g.empty); gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, 3600); gl.disable(gl.BLEND);
  };

  // ---- how high each point of a tile lies, from its relief
  // A square of numbers taken apart into waves, and put together again.
  const waves = (re, im, n, back) => {
    const bits = Math.log2(n), rev = new Uint16Array(n), c = new Float32Array(n / 2), s = new Float32Array(n / 2), a = new Float32Array(n), b = new Float32Array(n);
    for (let i = 0; i < n; i++) rev[i] = (rev[i >> 1] >> 1) | ((i & 1) << (bits - 1)); for (let i = 0; i < n / 2; i++) { c[i] = Math.cos((2 * Math.PI * i) / n); s[i] = (back ? 1 : -1) * Math.sin((2 * Math.PI * i) / n); }
    const line = (at, step) => {
      for (let i = 0; i < n; i++) { a[rev[i]] = re[at + i * step]; b[rev[i]] = im[at + i * step]; }
      for (let len = 2; len <= n; len <<= 1) { const h = len >> 1, k = n / len; for (let i = 0; i < n; i += len) for (let j = 0, u = i; j < h; j++, u++) { const v = u + h, q = j * k, x = a[v] * c[q] - b[v] * s[q], y = a[v] * s[q] + b[v] * c[q]; a[v] = a[u] - x; b[v] = b[u] - y; a[u] += x; b[u] += y; } }
      for (let i = 0; i < n; i++) { re[at + i * step] = a[i]; im[at + i * step] = b[i]; }
    };
    for (let y = 0; y < n; y++) line(y * n, 1); for (let x = 0; x < n; x++) line(x, n);
  };
  // `px`: the relief as a picture n by n. Back comes the height, 0 to 250.
  BV.heightOf = (px, n) => {
    const N = n * n, re = new Float32Array(N), im = new Float32Array(N); for (let i = 0; i < N; i++) { const z = Math.max(0.12, px[i * 4 + 2] / 127.5 - 1); re[i] = -(px[i * 4] / 127.5 - 1) / z; im[i] = (px[i * 4 + 1] / 127.5 - 1) / z; }
    waves(re, im, n, false); const R = new Float32Array(N), I = new Float32Array(N);
    for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
      const i = y * n + x, j = ((n - y) % n) * n + ((n - x) % n), kx = x > n / 2 ? x - n : x, ky = y > n / 2 ? y - n : y, k = kx * kx + ky * ky; if (!k) continue;
      const pr = (re[i] + re[j]) / 2, pi = (im[i] - im[j]) / 2, qr = (im[i] + im[j]) / 2, qi = (re[j] - re[i]) / 2; R[i] = (kx * pi + ky * qi) / k; I[i] = -(kx * pr + ky * qr) / k;
    }
    waves(R, I, n, true); const some = []; for (let i = 0; i < N; i += 97) some.push(R[i]); some.sort((a, b) => a - b); const lo = some[Math.floor(some.length * 0.02)], hi = some[Math.floor(some.length * 0.97)], out = new Uint8Array(N), k = 250 / Math.max(hi - lo, 1e-6);
    for (let i = 0; i < N; i++) out[i] = Math.max(0, Math.min(250, (R[i] - lo) * k)); return out;
  };
  // One relief of the piece gets its height into the picture; false when all
  // that are there whole have it.
  BV.nextHeight = (g, car) => {
    const S = BV.S, gl = g.gl, was = car.mats.map((m) => (m.tNor && m.tNor.set === 1 && m.tex.tNor && m.tex.tNor.sharp && !m.tex.tNor.high ? m.tex.tNor : null)).find(Boolean); if (!was) return false; const n = 512, small = g.texture({ w: n, h: n }), f = g.target([small]);
    gl.disable(gl.BLEND); gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); g.into(f, n, n); g.bind('tA', was); g.use(g.program(S.fill, 'in vec2 vT;out vec4 o;uniform sampler2D tA;void main(){o=textureLod(tA,vT,max(0.,log2(float(textureSize(tA,0).x)/512.)));}')); g.fill();
    const px = new Uint8Array(n * n * 4); gl.readPixels(0, 0, n, n, gl.RGBA, gl.UNSIGNED_BYTE, px); const high = BV.heightOf(px, n), t = g.texture({ w: n, h: n, data: high, format: 'R8', wrap: true });
    const now = g.texture({ w: was.w, h: was.h, format: 'RGBA8', mips: true, wrap: true, flat: 16 }), fn = g.target([now]); g.into(fn, was.w, was.h); g.bind('tA', was); g.bind('tB', t); g.use(g.program(S.fill, 'in vec2 vT;out vec4 o;uniform sampler2D tA,tB;void main(){o=vec4(textureLod(tA,vT,0.).rgb,texture(tB,vT).r);}')); g.fill(); g.mips(now);
    now.high = now.fed = now.sharp = true; for (const m of car.mats) if (m.tex.tNor === was) m.tex.tNor = now; const i = car.pics.indexOf(was); if (i >= 0) car.pics[i] = now; for (const x of [f, fn]) gl.deleteFramebuffer(x); for (const x of [small, t, was]) gl.deleteTexture(x); g.forget(); return true;
  };

  // ---- the weather: one for all that is shown
  // Rain wets within ten seconds; afterwards it dries for a minute, the shine
  // first, then the puddles, the pores last.
  BV.Weather = class {
    constructor(app) { this.app = app; this.on = false; this.wet = 0; this.fall = 0; this.t = 12.3; this.auto = null; this.held = false; }
    // Dampness that belongs to the place: after the rain, at night in the street.
    rest() { const s = this.app.slots.find((q) => q.car && q.car.airy && q.place); return s ? s.place.p.wet || 0 : 0; }
    get works() { return this.app.slots.some((s) => s.car && s.car.airy); }
    // Under a blue sky the clouds come with it, and go again.
    rain(on) {
      const a = this.app; if (on === this.on) return; this.on = on; this.held = false; const p = BV.PLACES[a.look.place];
      if (on && p.open && a.look.place !== 'cloudy' && a.look.place !== 'night') { this.auto = a.look.place; const w = this.wet; a.setPlace('cloudy'); this.wet = w; } else if (!on && this.auto) { const back = this.auto; this.auto = 'dries'; a.setPlace(back); }
      a.tell('weather'); a.redraw();
    }
    // By hand: that wet, and it stays so.
    set(v) { this.wet = Math.max(0, Math.min(1, v)); this.held = !this.on; this.app.tell('weather'); this.app.redraw(); }
    // Somewhere else is as wet as it is there.
    moved() { if (this.auto && !this.on && this.auto !== 'dries') this.auto = null; if (!this.on && !this.held && this.auto !== 'dries') this.wet = this.rest(); }
    step(dt) {
      if (!this.works) return false; const to = this.on ? 1 : this.rest(), was = this.wet, fell = this.fall; this.fall += ((this.on ? 1 : 0) - this.fall) * (1 - Math.exp(-dt * 1.6)); if (Math.abs((this.on ? 1 : 0) - this.fall) < 0.01) this.fall = this.on ? 1 : 0;
      if (!this.held) { if (this.wet < to) this.wet = Math.min(to, this.wet + dt / 10); else if (this.wet > to && this.fall < 0.3) this.wet = Math.max(to, this.wet - dt / 60); } if (!this.on && this.wet <= this.rest() && this.auto === 'dries') this.auto = null;
      const goes = this.on || this.fall > 0 || this.wet !== was || fell !== this.fall; if (goes) { this.t = (this.t + dt) % 3600; if (Math.abs(Math.round(this.wet * 50) - (this.said || 0)) >= 1) { this.said = Math.round(this.wet * 50); this.app.tell('weather'); } } return goes;
    }
  };
})();
