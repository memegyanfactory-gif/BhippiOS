// What stones, walls and ground are drawn with beside tools.glsl: four noises
// for the price of one, and cells that need one look round instead of two.

vec4 b4(uint a){return vec4(float(a&255u),float((a>>8u)&255u),float((a>>16u)&255u),float(a>>24u))/127.5-1.;}
// Four smooth noises at once, each in a channel of its own, about -1 to 1.
vec4 g4(vec2 u,ivec2 n,int s){vec2 p=u*vec2(n);vec2 i=floor(p);vec2 f=p-i;vec2 w=f*f*f*(f*(f*6.-15.)+10.);ivec2 c=ivec2(i);vec4 t=vec4(0);
 for(int k=0;k<4;k++){ivec2 o=ivec2(k&1,k>>1);uint a=hv(wr(c+o,n),s);vec2 d=f-vec2(o);vec2 m=mix(1.-w,w,vec2(o));t+=m.x*m.y*(b4(a)*d.x+b4(hu(a+1u))*d.y);}
 return 1.85*t;}
// Several sizes of them, one on the other. `g`: how much the finer ones count.
vec4 f4(vec2 u,ivec2 n,int o,float g,int s){float a=1.;vec4 t=vec4(0);float w=0.;ivec2 m=n;for(int i=0;i<o;i++){t+=a*g4(u,m,s+i*17);w+=a*a;a*=g;m*=2;}return t/sqrt(w);}

// Cells round scattered points, as `cel` but quicker: how far the border is
// tells the border to the next nearest one.
Cel cell(vec2 u,ivec2 n,float j,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);Cel o;o.f1=9.;o.f2=9.;o.to=vec2(0);vec2 t=vec2(9);ivec2 at=ivec2(0);
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec2 q=vec2(g)+.5+(r2(wr(c+g,n),s)-.5)*j-f;float d=dot(q,q);if(d<o.f1){o.f2=o.f1;t=o.to;o.f1=d;o.to=q;at=g;}else if(d<o.f2){o.f2=d;t=q;}}}
 o.edge=.5*(o.f2-o.f1)/max(length(t-o.to),1e-3);o.f1=sqrt(o.f1);o.f2=sqrt(o.f2);o.id=wr(c+at,n);return o;}
// Four-sided cells of all sizes that fit into each other, as stones in a wall.
Cel boxes(vec2 u,ivec2 n,float j,float slant,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);Cel o;o.f1=9.;o.f2=9.;o.to=vec2(0);ivec2 at=ivec2(0);
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(c+g,n);vec4 r=r4(w,s);vec2 q=vec2(g)+.5+(r.xy-.5)*j-f;float k=(r.z-.5)*slant;float d=max(abs(q.x+k*q.y),abs(q.y-k*q.x))-.22*j*(r.w-.5);if(d<o.f1){o.f2=o.f1;o.f1=d;o.to=q;at=g;}else if(d<o.f2){o.f2=d;}}}
 o.edge=.5*(o.f2-o.f1);o.id=wr(c+at,n);return o;}
// Broken stone: every cell is a flat face, set back and tilted in its own way,
// with a narrow bevel to the next. `sharp` 12 soft to 50 sharp, `square` 0 any
// shape to 1 blocks. Gives its height (about -1 to 1), how near the border (0
// to 1) and two numbers of its own.
vec4 broken(vec2 u,ivec2 n,float j,float sharp,float tilt,float square,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float w=0.;float h=0.;float m=0.;vec2 own=vec2(0);
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);uint a=hv(wr(c+g,n),s);vec4 r=b4(a);vec4 e=b4(hu(a+1u));vec2 d=vec2(g)+.5+.5*r.xy*j-f;float l=mix(length(d),max(abs(d.x+.4*e.x*d.y),abs(d.y-.4*e.x*d.x)),square)-.12*e.y;
  float k=exp(-sharp*l);h+=k*(r.z*.7+tilt*dot(d,e.zw));w+=k;if(k>m){m=k;own=vec2(r.w,e.y)*.5+.5;}}}
 return vec4(h/w,2.*(1.-m/w),own);}
// Cracks that run and fork: the borders of big cells, bent, thin here and
// wide there, and not all of them. `wide` in cells.
float rift(vec2 u,ivec2 n,float wide,float part,int s){vec4 a=f4(u,n*2,5,.62,s);Cel c=cell(u+.34*a.xy/vec2(n*2),n,.95,s+7);float k=wide*(.55+.5*a.z);return (1.-smoothstep(k*.3,max(k,1e-4),c.edge))*smoothstep(.12,.0,.5-part-.5*a.w+.05);}
// Paints with what lies on it: `k` how much.
vec3 over(vec3 a,vec3 b,float k){return mix(a,b,sat(k));}
// Stones in a row, each of another length (`mixed` 0 to 0.8). Gives the place
// in the stone (0 to 1), how long it is in cells, and which one it is.
float seam_(int i,int n,float mixed,int row,int s){return float(i)+mixed*(r1(ivec2(((i%n)+n)%n,row),s)-.5);}
vec3 lengths(float x,int n,float mixed,int row,int s){int i=int(floor(x));if(x<seam_(i,n,mixed,row,s))i-=1;else if(x>=seam_(i+1,n,mixed,row,s))i+=1;float a=seam_(i,n,mixed,row,s);float b=seam_(i+1,n,mixed,row,s);return vec3((x-a)/(b-a),b-a,float(((i%n)+n)%n));}
// Waves side by side that bend, fork and end, as wind draws them in sand.
// `many` to a tile (a whole number), `n` how far they agree with each other,
// `fan` how far they turn, `wild` how many forks. Gives the place in the wave
// (0 to 1) and how clear it stands there.
vec2 waves(vec2 u,ivec2 n,float many,float fan,float wild,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);vec2 t=vec2(0);float w=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,n),s);vec2 d=f-vec2(g)-r.xy;float k=exp(-2.6*dot(d,d));float a=(r.z-.5)*fan;float h=6.2831853*(many*(dot(d,vec2(sin(a),cos(a)))+float(c.y+g.y)+r.y)/float(n.y)+wild*(r.w-.5));t+=k*vec2(cos(h),sin(h));w+=k;}}
 return vec2(fract(atan(t.y,t.x)/6.2831853+1.),length(t)/w);}
