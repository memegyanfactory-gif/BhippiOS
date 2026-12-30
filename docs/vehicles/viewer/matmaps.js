// A material as pictures for other programs: colour, normals, roughness, metal,
// what lies open, height and glow, as one seamless tile of 1024 to 4096 points.
// The layers are laid over one another as on a model; what the shape decides
// (edges, hollows, top) has no place on a tile. Nothing leaves this PC.
'use strict';
(() => {
  const BV = window.BV, { Ui, svg } = BV, { h, button, press, toggle } = BV.dom, P = Ui.prototype, S = BV.S, ROWS = 10, twin = (o) => JSON.parse(JSON.stringify(o));
  // One layer over the other, flat; every size fits the tile a whole number of times.
  const MAPF = `uniform highp sampler2DArray tMatA,tMatB,tMatC;uniform sampler2D tMatN;uniform vec4 uL[80];uniform int uN,uWhat;uniform vec2 uPx;uniform float uT;out vec4 o;
struct Lay{vec3 col;float ao;vec2 g;float h;float r;float metal;float alpha;float glow;float spec;};
// Clouds that come again within one tile are each pushed another way, so that no two are alike.
vec4 noiseAt(vec2 p,vec2 size){vec2 n=max(vec2(1.),round(uT/size));if(n.x>1.){vec2 a=texture(tMatN,p/uT).rb,b=texture(tMatN,p.yx/uT+.37).rb;p+=(a+b-1.)*uT/n*1.5;}return texture(tMatN,p/uT*n);}
Lay lay(int i,vec2 p){Lay t;vec4 k=uL[i*10],u=uL[i*10+1],r=uL[i*10+2];mat2 R=mat2(k.y,k.z,-k.z,k.y);vec3 q=vec3(R*(p*k.x),float(i));vec4 a=texture(tMatA,q),b=texture(tMatB,q),c=texture(tMatC,q);
 t.col=a.rgb*u.rgb;if(r.w>0.){vec4 v=noiseAt(p,vec2(2.6/k.x));t.col*=1.+r.w*((v.r-.5)*vec3(.9,.95,1.05)+(v.b-.5)*.25);}t.ao=a.a;t.g=b.xy*R*u.a;t.h=b.z;t.r=clamp(b.w*r.y+r.x,.02,1.);t.metal=c.r;t.alpha=c.g;t.glow=c.b*uL[i*10+6].w;t.spec=c.a*2.;return t;}
vec3 shown(vec3 c){return mix(c*12.92,1.055*pow(max(c,0.),vec3(1./2.4))-.055,step(.0031308,c));}
void main(){vec2 p=gl_FragCoord.xy*uPx*uT;Lay s=lay(0,p);vec4 p6=uL[6];vec3 col=s.col;vec2 g=s.g;float h=s.h,r=s.r,metal=s.metal,ao=s.ao,glow=s.glow,border=0.;
 for(int i=1;i<uN;i++){int b=i*10;vec4 m=uL[b+3],q=uL[b+4],e=uL[b+5];float k=m.x+m.w*.35;if(k<=0.)continue;k=min(k,1.);Lay t;bool have=false;
  if(e.w!=0.||e.z!=0.||q.z>0.){float n=.5;if(q.z>0.){vec4 a=noiseAt(p,vec2(q.w));n=a.r*.62+a.b*.38;if(e.y>0.)n=mix(n,noiseAt(p,vec2(q.w,q.w/.07)).g,e.y);}
   if(e.w!=0.){t=lay(i,p);have=true;}float w=clamp(q.z+abs(e.z)+abs(e.w),0.,1.),v=(q.z*n+(e.z>0.?e.z*(1.-h):-e.z*h)+e.w*(have?t.h:.5))/max(q.z+abs(e.z)+abs(e.w),1e-4),soft=max(e.x,.01);k=mix(k,clamp((k*(1.+soft)-(1.-v))/soft,0.,1.),w);}
  if(k<=.002)continue;if(!have)t=lay(i,p);k*=t.alpha;vec4 c=uL[b+6],d=uL[b+7];float over=clamp(c.x*1.2/max(p6.x,1e-6),0.,1.);
  col=mix(col,t.col,k);g=mix(g,g*(1.-over)+t.g,k);h=mix(h,max(h,t.h),k*over);r=mix(r,t.r,k);metal=mix(metal,t.metal,k);ao=mix(ao,mix(ao*t.ao,t.ao,over),k);glow=mix(glow,t.glow,k);border+=d.w*k;}
 {vec2 q=vec2(dFdx(border),dFdy(border))/(uPx*uT);float l=length(q);g+=l>1.5?q*1.5/l:q;}
 if(uWhat==0)o=vec4(shown(col),1.);else if(uWhat==1)o=vec4(normalize(vec3(-g,1.))*.5+.5,1.);else if(uWhat==2)o=vec4(ao,r,metal,1.);else if(uWhat==3)o=vec4(shown(col*glow*.25),1.);else if(uWhat==4)o=vec4(vec3(s.alpha),1.);else o=vec4(clamp(h,0.,1.),0,0,1);}`;

  // ---- files
  const CRC = new Uint32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
  const crc = (...parts) => { let c = 0xffffffff; for (const b of parts) for (let i = 0; i < b.length; i++) c = CRC[(c ^ b[i]) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const words = new TextEncoder(), be = (n) => new Uint8Array([n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255]);
  // `deep` 8 or 16 bits, `ways` 1 (grey) or 3 (colour); each row foretold by the one over it.
  const png = async (w, tall, ways, deep, data) => {
    const wide = (w * ways * deep) / 8, step = (ways * deep) / 8, raw = new Uint8Array((wide + 1) * tall); for (let y = 0; y < tall; y++) { const at = y * (wide + 1), from = y * wide; raw[at] = y ? 2 : 1; for (let x = 0; x < wide; x++) raw[at + 1 + x] = data[from + x] - (y ? data[from - wide + x] : x >= step ? data[from + x - step] : 0); }
    const body = new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new CompressionStream('deflate'))).arrayBuffer()), chunk = (name, b) => { const n = words.encode(name); return [be(b.length), n, b, be(crc(n, b))]; };
    return new Blob([new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]), ...chunk('IHDR', new Uint8Array([...be(w), ...be(tall), deep, ways === 3 ? 2 : 0, 0, 0, 0])), ...chunk('IDAT', body), ...chunk('IEND', new Uint8Array(0))].flat(), { type: 'image/png' });
  };
  // Pictures are packed already: they are only laid one behind the other.
  const zip = async (files) => {
    const out = [], list = [], le = (n, k) => Array.from({ length: k }, (_, i) => (n >>> (8 * i)) & 255), d = new Date(), time = (d.getHours() << 11) | (d.getMinutes() << 5) | (d.getSeconds() >> 1), day = ((d.getFullYear() - 1980) << 9) | ((d.getMonth() + 1) << 5) | d.getDate(); let at = 0;
    for (const [name, blob] of files) { const b = new Uint8Array(await new Blob([blob]).arrayBuffer()), n = words.encode(name), sum = crc(b), head = new Uint8Array([...le(0x04034b50, 4), 20, 0, 0, 8, 0, 0, ...le(time, 2), ...le(day, 2), ...le(sum, 4), ...le(b.length, 4), ...le(b.length, 4), ...le(n.length, 2), 0, 0]); out.push(head, n, b); list.push(new Uint8Array([...le(0x02014b50, 4), 20, 0, 20, 0, 0, 8, 0, 0, ...le(time, 2), ...le(day, 2), ...le(sum, 4), ...le(b.length, 4), ...le(b.length, 4), ...le(n.length, 2), 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, ...le(at, 4)]), n); at += head.length + n.length + b.length; }
    const long = list.reduce((s, b) => s + b.length, 0), n = files.length; return new Blob([...out, ...list, new Uint8Array([...le(0x06054b50, 4), 0, 0, 0, 0, ...le(n, 2), ...le(n, 2), ...le(long, 4), ...le(at, 4), 0, 0])], { type: 'application/zip' });
  };

  // ---- the pictures
  class Maps {
    constructor(g, spec) {
      const lib = BV.Look.lib().surfaces, s = twin(spec), on = s.layers.filter((l) => !l.off && lib[l.surface]).slice(0, 8), of = (l) => l.size || lib[l.surface].size, base = of(on[0]); let T = base; while (T < Math.max(...on.map(of)) * 0.7 && T < base * 8) T += base;
      for (const l of on) { const q = of(l), n = Math.max(1, Math.round(T / q)); if (l.deep || lib[l.surface].deep) l.deep = l.deep ?? lib[l.surface].deep; l.size = T / n; l.turn = Math.round((l.turn || 0) / 90) * 90; } s.layers = on; this.g = g; this.T = T; this.look = new BV.Look(g, s); this.look.warm(); this.spec = s;
      const l = this.look, some = (k, i) => l.u[i] > 0; this.glows = on.some((q, i) => some(q, i * ROWS * 4 + 27)); this.cut = !!l.cut; this.deep = l.u[27 - 3] || 0;
    }
    async ready() { while (!this.look.layers().every((l) => BV.Look.painter.ready(l.surface))) await new Promise((ok) => setTimeout(ok, 30)); this.look.refresh(false); }
    // One of them, `n` points wide, from the top row down.
    read(what, n) {
      const g = this.g, gl = g.gl, high = what === 5, t = g.texture({ w: n, h: n, format: high ? 'RGBA32F' : 'RGBA8' }), f = g.target([t]), was = gl.getParameter(gl.FRAMEBUFFER_BINDING); for (const k of [gl.BLEND, gl.DEPTH_TEST, gl.CULL_FACE, gl.SCISSOR_TEST]) gl.disable(k); g.into(f, n, n); this.look.bind(); g.use(g.program(S.fill, MAPF), { uL: this.look.u, uN: this.look.n, uWhat: what, uPx: [1 / n, 1 / n], uT: this.T, uUv: [1, 1] }); g.fill();
      const px = high ? new Float32Array(n * n * 4) : new Uint8Array(n * n * 4); gl.readPixels(0, 0, n, n, gl.RGBA, high ? gl.FLOAT : gl.UNSIGNED_BYTE, px); gl.bindFramebuffer(gl.FRAMEBUFFER, was); gl.deleteFramebuffer(f); gl.deleteTexture(t); return px;
    }
    // Rows turned round, only the ways that count.
    async file(what, n, ways, pick, flip) {
      const px = this.read(what, n), from = pick || 0; if (what === 5) { const d = new Uint8Array(n * n * 2); for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) { const v = Math.round(Math.min(1, Math.max(0, px[((n - 1 - y) * n + x) * 4])) * 65535), at = (y * n + x) * 2; d[at] = v >> 8; d[at + 1] = v & 255; } return png(n, n, 1, 16, d); }
      const d = new Uint8Array(n * n * ways); for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) { const a = ((n - 1 - y) * n + x) * 4, at = (y * n + x) * ways; for (let k = 0; k < ways; k++) d[at + k] = px[a + from + k]; if (flip) d[at + 1] = 255 - d[at + 1]; } return png(n, n, ways, 8, d);
    }
    small(what, n, pick) { const px = this.read(what, n), c = document.createElement('canvas'), x = c.getContext('2d'), im = new ImageData(n, n); c.width = c.height = n; for (let y = 0; y < n; y++) for (let i = 0; i < n; i++) { const a = ((n - 1 - y) * n + i) * 4, b = (y * n + i) * 4; for (let k = 0; k < 3; k++) { const v = what === 5 ? px[a] * 255 : px[a + (pick ?? k)]; im.data[b + k] = v; } im.data[b + 3] = 255; } x.putImageData(im, 0, 0); return c; }
    free() { this.look.free(); }
  }
  BV.Maps = Maps;
  const LIST = [['Colour', 'basecolor', 0, 3], ['Normals', 'normal', 1, 3], ['Roughness', 'roughness', 2, 1, 1], ['Metal', 'metallic', 2, 1, 2], ['Open to light', 'ao', 2, 1, 0], ['Height', 'height', 5, 1]];
  // All of them in one ZIP file, with the settings and a page that says what is what.
  // `o`: { size, directx, on(done, all) }.
  const pack = async (maps, entry, spec, o) => {
    await maps.ready(); const n = o.size || 2048, look = maps.look, u = look.u, slug = entry.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'material', files = [], jobs = [...LIST, ['ORM', 'orm', 2, 3], ...(maps.glows ? [['Glow', 'emissive', 3, 3]] : []), ...(maps.cut ? [['Holes', 'opacity', 4, 1]] : [])];
    for (const [, k, what, ways, pick] of jobs) { files.push([`${slug}_${k}.png`, await maps.file(what, n, ways, pick, k === 'normal' && !!o.directx)]); maps.g.forget(); if (o.on) o.on(files.length, jobs.length); await new Promise((ok) => setTimeout(ok, 0)); }
    const made = [...new Set(look.layers().map((l) => (BV.Look.lib().surfaces[l.surface] || {}).made).filter(Boolean))], clean = twin(spec); for (const k of ['id', 'thumb', 'order']) delete clean[k]; files.push([`${slug}.material.json`, JSON.stringify({ format: 0, version: 0, ...clean, ...{ format: 'layered-material', version: 2 } }, null, 1)]);
    files.push(['read me.txt', [entry.name, entry.about, '', `One tile is ${maps.T.toFixed(3)} m wide in the real world and repeats without a seam.`, `Height: from black to white is ${(maps.deep * 1000).toFixed(2)} mm. 16 bits, linear.`, 'Colour is sRGB. Normals, roughness, metal, ao, height and orm are linear.', `Normals: ${o.directx ? 'DirectX (green points down): Unreal' : 'OpenGL (green points up): Blender, Unity, Godot, glTF'}.`, 'orm: red is ao, green is roughness, blue is metal.', ...(maps.glows ? ['Emissive: multiply it by 4.'] : []), `Clear coat: ${Math.round(u[25] * 100)}%, its roughness ${u[26].toFixed(2)}. It reflects ${(u[10] * 100).toFixed(1)}% straight on where it is no metal.`, 'What depends on the shape (worn edges, dust on top) is not in the pictures; the .material.json keeps it.', ...(made.length ? ['', `Pictures in it were made with ${made.join(', ')}.`] : [])].join('\r\n')]);
    return { file: `${slug}-${n / 1024}k.zip`, blob: await zip(files), files };
  };
  // For scripts and any AI: the maps of a material by its id, or of layers of one's own.
  BV.mapsOf = async (what, o = {}) => { const e = typeof what === 'string' ? BV.app.entry(what) : { name: what.name || 'Material', about: what.about || '', look: what }, maps = new Maps(BV.app.g, e.look); try { return await pack(maps, e, e.look, o); } finally { maps.free(); BV.app.redraw(); } };

  P.mapsPop = function (b, x) {
    const a = this.app, g = a.g, e = x.car.entry; let n = this.mapSize || 2048, busy = false; const maps = new Maps(g, x.spec), tiles = h('div', { class: 'maptiles' }, LIST.map(([name, k]) => h('div', { class: 'maptile', 'data-k': k }, h('div', { class: 'thumb' }, h('i', { class: 'spin small' })), h('small', {}, name))));
    const sizes = h('div', { class: 'seg' }, [1024, 2048, 4096].map((k) => { const t = h('button', { type: 'button', tip: `${k} by ${k} points`, onclick: () => { n = this.mapSize = k; for (const q of sizes.children) press(q, q === t); } }, `${k / 1024}K`); press(t, k === n); return t; })), way = toggle({ name: 'Normals for DirectX (Unreal)', icon: 'm_normals', on: !!this.mapDx, go: (v) => { this.mapDx = v; } }), bar = h('i', { class: 'does_' }), go = button('save', 'Save them all in one ZIP file', async () => {
      if (busy) return; busy = true; go.disabled = true; go.lastChild.textContent = 'Working'; box.classList.add('busy');
      try {
        const r = await pack(maps, e, x.spec, { size: n, directx: this.mapDx, on: (i, all) => { bar.style.width = (i / all) * 100 + '%'; } }); BV.saveAs(r.blob, r.file); this.toast('check', 'The maps are in your downloads.'); this.closePop();
      } catch (err) { console.error(err); this.toast('warn', 'That did not work. Try a smaller size.', true); } finally { busy = false; box.classList.remove('busy'); go.disabled = false; go.lastChild.textContent = 'Save'; bar.style.width = 0; a.redraw(); }
    }, { label: 'Save', class: 'words main' }), box = h('div', { class: 'mapbox' }, h('div', { class: 'line between' }, h('h3', {}, 'Maps for other programs'), h('small', { class: 'count' }, `${maps.T < 0.995 ? Math.round(maps.T * 100) + ' cm' : maps.T.toFixed(2) + ' m'} wide`)), tiles, h('div', { class: 'line between' }, sizes, go), way, h('div', { class: 'bar_' }, bar)); const p = this.pop(b, box, 'saver'); if (!p) { maps.free(); return; } this.aside(p);
    (async () => { await maps.ready(); if (!box.isConnected) { maps.free(); return; } LIST.forEach(([, , what, , pick], i) => { const t = tiles.children[i].firstChild; t.replaceChildren(maps.small(what, 256, pick)); }); g.forget(); a.redraw(); const end = setInterval(() => { if (!box.isConnected && !busy) { clearInterval(end); maps.free(); } }, 800); })().catch((err) => console.error(err));
  };
})();
