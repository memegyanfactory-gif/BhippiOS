// What all surfaces are drawn with. The same text runs on the page (WebGL 2)
// and in the engine, so it keeps to what both know: no pictures, no textures,
// only sums. Everything repeats: `u` runs from 0 to 1 over one tile, and every
// count of cells is a whole number, so the right edge meets the left one.

struct Surf{
 vec3 col;    // colour of what is not metal, or what a metal gives back (linear)
 float h;     // height, 0 to 1 of the surface's own depth
 float rough; // 0 a mirror, 1 chalk
 float metal; // 0 or 1
 float ao;    // how open the place is, on top of what the heights tell
 float alpha; // 0: nothing is there
 float glow;  // how much of its glow shows
 float spec;  // how much shine it has beside its own kind
 vec2 slope;  // only from a photograph: how steep it is, along and up
};

uint hu(uint x){x^=x>>16u;x*=0x7feb352du;x^=x>>15u;x*=0x846ca68bu;x^=x>>16u;return x;}
uint hv(ivec2 c,int s){return hu(uint(c.x)+hu(uint(c.y)+hu(uint(s)+0x9e3779b9u)));}
float r1(ivec2 c,int s){return float(hv(c,s)>>8u)/16777216.;}
vec2 r2(ivec2 c,int s){uint a=hv(c,s);uint b=hu(a+1u);return vec2(float(a>>8u),float(b>>8u))/16777216.;}
vec4 r4(ivec2 c,int s){uint a=hv(c,s);uint b=hu(a+1u);uint d=hu(b+1u);uint e=hu(d+1u);return vec4(float(a>>8u),float(b>>8u),float(d>>8u),float(e>>8u))/16777216.;}
ivec2 wr(ivec2 c,ivec2 n){return ((c%n)+n)%n;}
float sat(float x){return clamp(x,0.,1.);}
float sq(float x){return x*x;}
vec3 lin(vec3 c){return pow(c,vec3(2.2));}
float lum(vec3 c){return dot(c,vec3(.2126,.7152,.0722));}
mat2 rot(float a){float c=cos(a);float s=sin(a);return mat2(c,s,-s,c);}

// Smooth noise: from cell to cell a value (vn, 0 to 1) or a slope (gn, about -1 to 1).
float vn(vec2 u,ivec2 n,int s){vec2 p=u*vec2(n);vec2 i=floor(p);vec2 f=p-i;f=f*f*f*(f*(f*6.-15.)+10.);ivec2 c=ivec2(i);
 return mix(mix(r1(wr(c,n),s),r1(wr(c+ivec2(1,0),n),s),f.x),mix(r1(wr(c+ivec2(0,1),n),s),r1(wr(c+ivec2(1,1),n),s),f.x),f.y);}
vec2 gway(ivec2 c,ivec2 n,int s){float a=6.2831853*r1(wr(c,n),s);return vec2(cos(a),sin(a));}
float gn(vec2 u,ivec2 n,int s){vec2 p=u*vec2(n);vec2 i=floor(p);vec2 f=p-i;vec2 w=f*f*f*(f*(f*6.-15.)+10.);ivec2 c=ivec2(i);
 float a=dot(gway(c,n,s),f);float b=dot(gway(c+ivec2(1,0),n,s),f-vec2(1,0));float d=dot(gway(c+ivec2(0,1),n,s),f-vec2(0,1));float e=dot(gway(c+ivec2(1,1),n,s),f-vec2(1,1));
 return 1.5*mix(mix(a,b,w.x),mix(d,e,w.x),w.y);}
// Several sizes of it, one on the other. `g`: how much the finer ones count.
float fbm(vec2 u,ivec2 n,int o,float g,int s){float a=1.;float t=0.;float w=0.;ivec2 m=n;for(int i=0;i<o;i++){t+=a*gn(u,m,s+i*17);w+=a*a;a*=g;m*=2;}return t/sqrt(w);}
float fb(vec2 u,ivec2 n,int o,float g,int s){return sat(.5+.62*fbm(u,n,o,g,s));}
// With sharp ridges, as mountains have them; and with soft bellies, as clouds.
float ridge(vec2 u,ivec2 n,int o,float g,int s){float a=1.;float t=0.;float w=0.;ivec2 m=n;for(int i=0;i<o;i++){float x=1.-min(abs(gn(u,m,s+i*17))*1.35,1.);t+=a*x*x;w+=a;a*=g;m*=2;}return t/w;}
float belly(vec2 u,ivec2 n,int o,float g,int s){float a=1.;float t=0.;float w=0.;ivec2 m=n;for(int i=0;i<o;i++){t+=a*min(abs(gn(u,m,s+i*17))*1.5,1.);w+=a;a*=g;m*=2;}return t/w;}
vec2 bend(vec2 u,ivec2 n,int o,float much,int s){return u+much*vec2(fbm(u,n,o,.5,s),fbm(u,n,o,.5,s+101))/vec2(n);}

// Cells round scattered points: how far the nearest (f1) and the next one (f2),
// the way to it, how far to the border, and which one it is.
struct Cel{float f1;float f2;float edge;vec2 to;ivec2 id;};
Cel cel(vec2 u,ivec2 n,float j,int s){
 vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);Cel o;o.f1=9.;o.f2=9.;o.to=vec2(0);ivec2 at=ivec2(0);
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec2 q=vec2(g)+.5+(r2(wr(c+g,n),s)-.5)*j-f;float d=dot(q,q);
  if(d<o.f1){o.f2=o.f1;o.f1=d;o.to=q;at=g;}else if(d<o.f2){o.f2=d;}}}
 o.edge=9.;
 for(int y=-2;y<=2;y++){for(int x=-2;x<=2;x++){ivec2 g=at+ivec2(x,y);vec2 q=vec2(g)+.5+(r2(wr(c+g,n),s)-.5)*j-f;vec2 e=q-o.to;
  if(dot(e,e)>1e-4)o.edge=min(o.edge,dot(.5*(o.to+q),normalize(e)));}}
 o.f1=sqrt(o.f1);o.f2=sqrt(o.f2);o.id=wr(c+at,n);return o;}
// The same without a crease where two cells meet: for dents and soft bumps.
float dents(vec2 u,ivec2 n,float j,float k,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float t=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec2 q=vec2(g)+.5+(r2(wr(c+g,n),s)-.5)*j-f;t+=exp(-k*dot(q,q));}}
 return -log(t)/k;}
// Round spots of many sizes, one to a cell, some cells without. 1 in the middle, 0 at the rim.
float spots(vec2 u,ivec2 n,float part,float small,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float t=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,n),s);if(r.z<part){float w=.5*mix(small,1.,r.w*r.w);vec2 q=vec2(g)+.5+(r.xy-.5)*(1.-w)-f;t=max(t,1.-length(q)/w);}}}
 return t;}
// Single scratches, one to a cell: `long` and `wide` in cells, `way` where
// they point, `fan` how far they stray from it.
float scratch(vec2 u,ivec2 n,float long_,float wide,float way,float fan,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float t=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,n),s);vec2 e=r2(wr(c+g,n),s+77);float a=way+(r.z-.5)*fan;vec2 d=vec2(cos(a),sin(a));
  vec2 q=f-vec2(g)-.5-(r.xy-.5);float k=dot(q,d);float l=long_*(.3+.7*r.w);float v=dot(q,vec2(-d.y,d.x))+(e.x-.5)*.35*k*k;
  t=max(t,(1.-smoothstep(.55,1.,abs(k)/l))*(1.-smoothstep(.15,1.,abs(v)/(wide*(.4+e.y))))*(.3+.7*e.y));}}
 return t;}
// Fine cracks: the borders of cells, thin here and wide there, and not all of them.
float cracks(vec2 u,ivec2 n,float wide,float part,int s){vec2 q=bend(u,n*2,4,.55,s+5);Cel c=cel(q,n,.95,s);float k=wide*(.25+1.2*fb(u,n,3,.5,s+9));float some=smoothstep(1.-part-.12,1.-part+.12,fb(u,max(n/2,ivec2(1)),3,.5,s+13));return (1.-smoothstep(k*.35,k,c.edge))*some;}

// Rows of blocks, each row moved on by `off`. `in_`: the place in the block, -1
// to 1; `rim`: how far to its edge in metres.
struct Block{vec2 in_;float rim;ivec2 id;vec2 size;};
Block block(vec2 u,ivec2 n,float off,vec2 tile){Block b;vec2 p=u*vec2(n);float row=floor(p.y);p.x+=off*mod(row,2.);vec2 i=floor(p);vec2 f=p-i;b.id=wr(ivec2(i),n);b.size=tile/vec2(n);b.in_=f*2.-1.;vec2 e=(.5-abs(f-.5))*b.size;b.rim=min(e.x,e.y);return b;}
// The distance to the rim of a block with round corners that stands `gap` in
// from the border of its cell (metres).
float rimOf(vec2 in_,vec2 size,float gap,float r){vec2 d=abs(in_)*size*.5-size*.5+gap+r;return r-length(max(d,0.))-min(max(d.x,d.y),0.);}

// Colours along a way of three or four.
vec3 ramp3(vec3 a,vec3 b,vec3 c,float t){return t<.5?mix(a,b,sat(t*2.)):mix(b,c,sat(t*2.-1.));}
vec3 ramp4(vec3 a,vec3 b,vec3 c,vec3 d,float t){float k=sat(t)*3.;return k<1.?mix(a,b,k):k<2.?mix(b,c,k-1.):mix(c,d,k-2.);}
// What shines at a heat of `t` kelvin, its brightest part 1.
vec3 heat(float t){float x=t/1000.;vec3 c;c.r=1.;c.g=sat(.390*log(max(x,.01))+.266);c.b=x<1.9?0.:sat(.543*log(x-1.)+.055);return pow(c,vec3(2.2));}

// Many thin things lying about: blades, fibres, needles, straws. One layer:
// one to a cell. Gives how high (0 none), along it (0 root, 1 tip), across it
// (-1 to 1) and a number of its own.
vec4 strand(vec2 u,ivec2 n,float long_,float wide,float way,float fan,float curl,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);vec4 o=vec4(0);
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(c+g,n);vec4 r=r4(w,s);vec4 e=r4(w,s+51);float a=way+(r.z-.5)*fan;vec2 d=vec2(cos(a),sin(a));
  vec2 q=f-vec2(g)-.5-(r.xy-.5)*.9;float l=long_*(.55+.45*r.w);float k=dot(q,d)/l;float v=dot(q,vec2(-d.y,d.x))-curl*(e.x-.5)*k*k*l;
  if(k>-.5&&k<.5){float t=k+.5;float half_=wide*(.6+.4*e.y);float z=abs(v)/half_;if(z<1.){float h=.35+.65*e.z;if(h>o.x)o=vec4(h,t,v/half_,e.w);}}}}
 return o;}
