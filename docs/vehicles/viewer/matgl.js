// Surfaces that are drawn by sums (crates/bhippi-material/surfaces): every
// one is a small program that paints one tile, seamless, in its true size, as
// often as a slider moves. A tile is three pictures: its colour and how open
// it lies; its slopes, height and roughness; what is metal, what is there at
// all, what glows, what shines more.
'use strict';
(() => {
  const BV = window.BV, LIB = () => window.MATERIALS || { tools: '', surfaces: {}, materials: [] };

  const FULL = 'void main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);gl_Position=vec4(p,0.,1.);}';
  // The surface itself, four times in every point, so that thin things stay whole.
  const paintF = (tools, needs, macros, code) => `uniform vec4 uS[8];uniform vec3 uC[6];uniform float uSize;uniform vec2 uPx;layout(location=0)out vec4 o0;layout(location=1)out vec4 o1;layout(location=2)out vec4 o2;
${tools}
${needs}
${macros}
${code}
Surf one(vec2 u){Surf s;s.col=vec3(.5);s.h=.5;s.rough=.5;s.metal=0.;s.ao=1.;s.alpha=1.;s.glow=0.;s.spec=1.;surface(u,s);return s;}
void main(){vec2 p=gl_FragCoord.xy;vec4 a=vec4(0),b=vec4(0),c=vec4(0);
 for(int i=0;i<4;i++){vec2 d=i==0?vec2(-.125,-.375):i==1?vec2(.375,-.125):i==2?vec2(.125,.375):vec2(-.375,.125);Surf s=one((p+d)*uPx);a+=vec4(max(s.col,0.),clamp(s.ao,0.,1.));b+=vec4(s.h,clamp(s.rough,0.,1.),clamp(s.metal,0.,1.),clamp(s.alpha,0.,1.));c+=vec4(clamp(s.glow,0.,1.),clamp(s.spec,0.,2.),0.,0.);}
 o0=a*.25;o1=b*.25;o2=c*.25;}`;
  // Slopes from the heights, and how much of the sky a place sees between them.
  const FINISH = `uniform sampler2D tA,tB,tC;uniform vec2 uReal;uniform float uAo;layout(location=0)out vec4 o0;layout(location=1)out vec4 o1;layout(location=2)out vec4 o2;
float H(ivec2 p,ivec2 n){return texelFetch(tB,((p%n)+n)%n,0).r*uReal.x;}
void main(){ivec2 n=textureSize(tB,0),p=ivec2(gl_FragCoord.xy);vec4 a=texelFetch(tA,p,0),b=texelFetch(tB,p,0),c=texelFetch(tC,p,0);float t=uReal.y/float(n.x),h=b.r*uReal.x;
 float l=H(p+ivec2(-1,0),n),r=H(p+ivec2(1,0),n),d=H(p+ivec2(0,-1),n),u=H(p+ivec2(0,1),n);
 float ld=H(p+ivec2(-1,-1),n),rd=H(p+ivec2(1,-1),n),lu=H(p+ivec2(-1,1),n),ru=H(p+ivec2(1,1),n);
 vec2 g=vec2((r-l)*.25+(rd-ld+ru-lu)*.125,(u-d)*.25+(lu-ld+ru-rd)*.125)/t;
 float shut=0.;for(int k=0;k<8;k++){float w=float(k)*.7853982+.39;vec2 e=vec2(cos(w),sin(w));float up=0.;for(int j=0;j<5;j++){float far=exp2(float(j)*1.15+.35);ivec2 q=p+ivec2(round(e*far));float s=(H(q,n)-h)/(far*t);up=max(up,s);}shut+=up/sqrt(1.+up*up);}
 float open_=1.-shut/8.*uAo;
 o0=vec4(min(a.rgb,vec3(1)),clamp(a.a*open_,0.,1.));o1=vec4(g,b.r,b.g);o2=vec4(b.b,b.a,c.r,c.g*.5);}`;

  // `#rrggbb`, or three numbers, as light.
  const light = (c) => (Array.isArray(c) ? c.map(Number) : BV.hex(c));
  BV.lightOf = light;

  // The tiles of one material, one layer over the other in the same pictures.
  class Tiles {
    constructor(g, n, size) {
      const gl = g.gl; Object.assign(this, { g, n, size, keys: Array(n).fill('') }); const levels = Math.floor(Math.log2(size)) + 1;
      this.t = [gl.SRGB8_ALPHA8, gl.RGBA16F, gl.RGBA8].map((f) => {
        const t = gl.createTexture(); gl.activeTexture(g.spare); gl.bindTexture(gl.TEXTURE_2D_ARRAY, t); gl.texStorage3D(gl.TEXTURE_2D_ARRAY, levels, f, size, size, n);
        gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR); gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.LINEAR); gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_S, gl.REPEAT); gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_WRAP_T, gl.REPEAT);
        if (g.aniso) gl.texParameterf(gl.TEXTURE_2D_ARRAY, g.aniso.TEXTURE_MAX_ANISOTROPY_EXT, Math.min(8, g.flattest)); return t;
      });
      gl.bindTexture(gl.TEXTURE_2D_ARRAY, null); g.forget();
    }
    mips() { const gl = this.g.gl; gl.activeTexture(this.g.spare); for (const t of this.t) { gl.bindTexture(gl.TEXTURE_2D_ARRAY, t); gl.generateMipmap(gl.TEXTURE_2D_ARRAY); } gl.bindTexture(gl.TEXTURE_2D_ARRAY, null); }
    free() { for (const t of this.t) this.g.gl.deleteTexture(t); this.g.forget(); }
  }

  class Painter {
    constructor(g) { this.g = g; this.rooms = new Map(); this.sources = new Map(); }
    surface(name) { const s = LIB().surfaces[name]; if (!s) throw new Error('There is no surface called ' + name + '.'); return s; }
    source(name) {
      if (!this.sources.has(name)) {
        const L = LIB(), s = this.surface(name), C = ['x', 'y', 'z', 'w'];
        const macros = [...s.sets.map((q, i) => `#define ${q.key} uS[${i >> 2}].${C[i & 3]}`), ...s.colors.map((q, i) => `#define c_${q.key} uC[${i}]`)].join('\n');
        this.sources.set(name, paintF(L.tools, (s.needs || []).map((k) => L.parts[k]).join('\n'), macros, s.code));
      }
      return this.sources.get(name);
    }
    warm(name) { this.g.warm(FULL, this.source(name)); this.g.warm(FULL, FINISH); }
    ready(name) { return this.g.ready(FULL, this.source(name)) && this.g.ready(FULL, FINISH); }
    room(size) {
      if (!this.rooms.has(size)) { const g = this.g, t = ['RGBA16F', 'RGBA32F', 'RGBA16F'].map((format) => g.texture({ w: size, h: size, format, nearest: true })); this.rooms.set(size, { t, f: g.target(t) }); }
      return this.rooms.get(size);
    }
    // What a layer asks of its surface, with the surface's own where it says nothing.
    static told(s, layer) {
      const set = new Float32Array(32), col = new Float32Array(18); s.sets.forEach((q, i) => { const v = layer.set && layer.set[q.key]; set[i] = v === undefined ? q.value : Number(v); });
      s.colors.forEach((q, i) => { const v = layer.colors && layer.colors[q.key]; col.set(light(v === undefined ? q.value : v), i * 3); }); return { set, col };
    }
    // Paints one layer's tile; nothing when it is there already. True if painted.
    paint(tiles, i, layer) {
      const g = this.g, gl = g.gl, s = this.surface(layer.surface), { set, col } = Painter.told(s, layer), size = layer.size || s.size, deep = (layer.deep === undefined ? s.deep : layer.deep) * (layer.size ? size / s.size : 1);
      const key = JSON.stringify([layer.surface, [...set], [...col], size, deep]); if (tiles.keys[i] === key) return false; tiles.keys[i] = key;
      const N = tiles.size, room = this.room(N), was = gl.getParameter(gl.FRAMEBUFFER_BINDING); for (const k of [gl.BLEND, gl.DEPTH_TEST, gl.CULL_FACE, gl.SCISSOR_TEST]) gl.disable(k); g.bind('tA', null); g.bind('tB', null); g.bind('tC', null);
      g.into(room.f, N, N); g.use(g.program(FULL, this.source(layer.surface)), { uS: set, uC: col, uSize: s.size, uPx: [1 / N, 1 / N] }); g.fill();
      if (!this.out) this.out = gl.createFramebuffer(); gl.bindFramebuffer(gl.FRAMEBUFFER, this.out); tiles.t.forEach((t, k) => gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0 + k, t, 0, i)); gl.drawBuffers([gl.COLOR_ATTACHMENT0, gl.COLOR_ATTACHMENT1, gl.COLOR_ATTACHMENT2]); gl.viewport(0, 0, N, N);
      g.bind('tA', room.t[0]); g.bind('tB', room.t[1]); g.bind('tC', room.t[2]); g.use(g.program(FULL, FINISH), { uReal: [deep, size], uAo: layer.shade === undefined ? 1 : layer.shade }); g.fill(); gl.bindFramebuffer(gl.FRAMEBUFFER, was); return true;
    }
    free() { for (const r of this.rooms.values()) { r.t.forEach((t) => this.g.gl.deleteTexture(t)); this.g.gl.deleteFramebuffer(r.f); } this.rooms.clear(); this.g.forget(); }
  }
  Object.assign(BV, { Tiles, Painter });
})();
