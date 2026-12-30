// Threads that go over and under each other, and what lies loose on them.

// Smooth random values along a line: `n` of them to the round, `who` says which line.
float n1(float x,int n,int who,int s){float i=floor(x);float f=x-i;f=f*f*(3.-2.*f);int a=int(i);a=((a%n)+n)%n;int b=(a+1)%n;return mix(r1(ivec2(a,who),s),r1(ivec2(b,who),s),f);}

// Which thread lies on top where the lengthwise thread m.x meets the crosswise
// one m.y: 1 the lengthwise. The counts have to be whole pairs of the pattern.
// 0 plain, 1 twill two over one, 2 denim three over one, 3 twill two and two,
// 4 herringbone, 5 satin of five, 6 satin of eight, 7 basket, 8 rep (ribs).
int over(ivec2 m,int k){
 if(k==0)return (m.x+m.y)%2;
 if(k==1)return (m.x+2*m.y)%3<2?1:0;
 if(k==2)return (m.x+3*m.y)%4<3?1:0;
 if(k==3)return (m.x+3*m.y)%4<2?1:0;
 if(k==4){int a=m.x%32;a=a<16?a:31-a;return (a+3*m.y+(m.x%32<16?0:2))%4<2?1:0;}
 if(k==5)return (m.x*2+m.y)%5!=0?1:0;
 if(k==6)return (m.x*3+m.y)%8!=0?1:0;
 if(k==7)return (m.x/2+m.y/2)%2;
 return (m.x+m.y/2)%2;}
// How many threads the pattern needs to come round again.
int pairs(int k){return k==0?2:k==1?3:k==2||k==3||k==7||k==8?4:k==4?32:k==5?5:8;}

// One place of a woven cloth. `h` 0 to 1, `z` how far its thread has come up,
// `warp` 1 lengthwise 0 crosswise, `al` along it in threads, `ac` across it -1
// to 1, `id` which thread, `gap` 1 where there is none.
struct Thread{float h;float z;float warp;float al;float ac;ivec2 id;ivec2 at;float gap;};
Thread threads(vec2 u,ivec2 n,int k,vec2 fat,float slub,int s){
 vec2 p=u*vec2(n)+slub*vec2(.42*gn(u,ivec2(max(n.x/5,2),7),s)+.16*gn(u,ivec2(n.x/2,29),s+1),.42*gn(u,ivec2(7,max(n.y/5,2)),s+2)+.16*gn(u,ivec2(29,n.y/2),s+3));
 ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c)-.5;ivec2 m=wr(c,n);
 float a0=float(over(m,k));float a1=float(over(wr(c+ivec2(0,f.y<0.?-1:1),n),k));float b1=float(over(wr(c+ivec2(f.x<0.?-1:1,0),n),k));
 float za=mix(a0,a1,smoothstep(.12,.88,abs(f.y)));float zb=1.-mix(a0,b1,smoothstep(.12,.88,abs(f.x)));
 // Thick and thin places wander along every thread.
 float ta=n1(p.y*.25+7.*r1(ivec2(m.x,3),s),max(n.y/4,1),m.x,s+5);float tb=n1(p.x*.25+7.*r1(ivec2(m.y,4),s),max(n.x/4,1),m.y+9999,s+6);
 vec2 w=min(.5*fat*(1.+slub*vec2(ta-.45,tb-.45)*.9)*(.90+.16*vec2(za,zb)),vec2(.5));
 float x=f.x/w.x;float y=f.y/w.y;float pa=sqrt(max(1.-x*x,0.));float pb=sqrt(max(1.-y*y,0.));
 float ha=pa>0.?.20+.46*za+.34*pa:0.;float hb=pb>0.?.20+.46*zb+.34*pb:0.;Thread t;t.at=m;
 if(ha>=hb){t.h=ha;t.z=za;t.warp=1.;t.al=p.y;t.ac=x;t.id=ivec2(m.x,0);}else{t.h=hb;t.z=zb;t.warp=0.;t.al=p.x;t.ac=y;t.id=ivec2(m.y,1);}
 t.gap=max(ha,hb)>0.?0.:1.;return t;}
// The fibres of a twisted thread: fine slanting lines, no two alike. -1 to 1.
float fibre_(Thread t,ivec2 n,float lean,int s){int m=t.warp>.5?n.y:n.x;float x=t.al+asin(clamp(t.ac,-1.,1.))*lean;return n1(x*3.,m*3,t.id.x*2+t.id.y,s)*1.1+n1(x*8.,m*8,t.id.x*2+t.id.y,s+1)*.9-1.;}
// Nothing, but no compiler knows it: loops stay loops and are made quickly.
#define Z0 int(min(uSize,0.))
// The same dots as `spots` of tools.glsl; its loop stays a loop, so it compiles much sooner.
float dots_(vec2 u,ivec2 n,float part,float small,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float t=0.;
 for(int i=0;i<9+Z0;i++){ivec2 g=ivec2(i%3-1,i/3-1);vec4 r=r4(wr(c+g,n),s);if(r.z<part){float w=.5*mix(small,1.,r.w*r.w);vec2 q=vec2(g)+.5+(r.xy-.5)*(1.-w)-f;t=max(t,1.-length(q)/w);}}
 return t;}

// Loose fibres that lie on a cloth, every way, a little bent. 0 to 1.
float hairs(vec2 u,ivec2 n,float long_,float wide,float bow,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float t=0.;
 for(int i=0;i<9+Z0;i++){ivec2 g=ivec2(i%3-1,i/3-1);ivec2 w=wr(c+g,n);vec4 r=r4(w,s);float b=fract(r.x*97.3+r.y*31.7);float a=6.2831853*r.z;vec2 d=vec2(cos(a),sin(a));vec2 q=f-vec2(g)-.5-(r.xy-.5);float k=dot(q,d)/(long_*(.35+.65*r.w));
  if(abs(k)<1.){float v=dot(q,vec2(-d.y,d.x))+(b-.5)*bow*(k*k-.4);t=max(t,(1.-k*k)*(1.-smoothstep(.2,1.,abs(v)/(wide*(.5+b)))));}}
 return t;}
float fuzz_(vec2 u,int n,float wide,int s){return max(hairs(u,ivec2(n),1.,wide,.6,s),hairs(u+vec2(.37,.61),ivec2(n*4/3),1.,wide*1.15,.8,s+5));}

// A mat of fine fibres, pressed together every way: -1 to 1, and it repeats,
// since every direction is a pair of whole numbers.
float mat_(vec2 u,float fine,float stretch,int s){float t=0.;float top=-9.;
 for(int i=0;i<8+Z0;i++){int a=i==0||i==2||i==3||i==5||i==6?1:i==1?0:2;int b=i==0?0:i==1||i==2||i==4?1:i==3||i==7?-1:i==5?2:-2;float l=sqrt(float(a*a+b*b));
  vec2 q=vec2(float(a)*u.x+float(b)*u.y,-float(b)*u.x+float(a)*u.y);ivec2 n=ivec2(max(int(fine/(stretch*l)),1),max(int(fine/l),1));float w=.9*gn(q,ivec2(n.x,max(n.x,1)),s+i*5+1);
  float g=gn(q+vec2(0,w/float(n.y)*1.6),n,s+i*5);t+=g;top=max(top,g);}
 return .22*t+.75*(top-.60);}

// Small loops and curls of yarn that lie over each other: one layer, one to a
// cell, `stray` how far it lies from the middle of it. Gives how high (0
// none), along it, across it (-1 to 1) and a number.
vec4 curl_(vec2 u,ivec2 n,float long_,float wide,float way,float fan,float bow,float stray,int s){vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);vec4 o=vec4(0);
 for(int i=0;i<9+Z0;i++){ivec2 g=ivec2(i%3-1,i/3-1);ivec2 w=wr(c+g,n);vec4 r=r4(w,s);vec4 e=r4(w,s+51);float a=way+(r.z-.5)*fan;vec2 d=vec2(cos(a),sin(a));vec2 q=f-vec2(g)-.5-(r.xy-.5)*stray;float l=long_*(.65+.35*r.w);
  float k=dot(q,d)/l;if(abs(k)>=1.)continue;float v=(dot(q,vec2(-d.y,d.x))-bow*(e.x-.5)*2.*(k*k-.35)*l)/(wide*(.75+.5*e.y)*sqrt(1.-k*k*k*k));if(abs(v)>=1.)continue;
  float h=.30+.30*e.z+.22*(1.-k*k)+.18*sqrt(1.-v*v);if(h>o.x)o=vec4(h,k,v,e.w);}
 return o;}
// What one sees on a thick yarn close by: its plies wound round each other (x,
// 0 in the groove, 1 on top) and the fibres in them (y, -1 to 1). `al` along it
// in thicknesses, `ac` across it, `who` its number.
vec2 plied(float al,float ac,int who,int s){float st=asin(clamp(ac,-1.,1.));float x=al*.62+st*.30;float a=abs(fract(x)-.5)*2.;float b=n1(x*7.+ac*.6,4096,who,s)+.6*n1(x*17.+ac*1.4,4096,who,s+1);return vec2(1.-a*a*a,b*1.25-1.);}
// Cells round scattered points, as `cel` in the tools, made quickly.
Cel cell_(vec2 u,ivec2 n,float j,int s){
 vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);Cel o;o.f1=9.;o.f2=9.;o.to=vec2(0);ivec2 at=ivec2(0);
 for(int i=0;i<9+Z0;i++){ivec2 g=ivec2(i%3-1,i/3-1);vec2 q=vec2(g)+.5+(r2(wr(c+g,n),s)-.5)*j-f;float d=dot(q,q);if(d<o.f1){o.f2=o.f1;o.f1=d;o.to=q;at=g;}else if(d<o.f2){o.f2=d;}}
 o.edge=9.;
 for(int i=0;i<25+Z0;i++){ivec2 g=at+ivec2(i%5-2,i/5-2);vec2 q=vec2(g)+.5+(r2(wr(c+g,n),s)-.5)*j-f;vec2 e=q-o.to;if(dot(e,e)>1e-4)o.edge=min(o.edge,dot(.5*(o.to+q),normalize(e)));}
 o.f1=sqrt(o.f1);o.f2=sqrt(o.f2);o.id=wr(c+at,n);return o;}

// A sewn seam along x: `x` along it and `y` off it in metres, `step_` from one
// stitch to the next, `r` half as thick as its thread. How high the thread
// stands (0 none) and how deep it is pulled in (y).
vec2 seam_(float x,float y,float step_,float r){float k=x/step_;float f=fract(k)-.5;float w=abs(y+f*r*.7)/r;float l=abs(f)/.40;float on_=l<1.&&w<1.?sqrt(1.-w*w)*sqrt(1.-l*l*l*l):0.;return vec2(on_,exp(-sq(y/(r*3.2)))*(.65+.35*smoothstep(.25,.5,abs(f))));}
// Quilting in diamonds: `n` to a tile. How far it is puffed up (0 at the seam),
// the seam's thread, how deep the seam is pulled in.
vec3 quilt_(vec2 u,int n,float size,float step_,float r){vec2 d=vec2(u.x+u.y,u.x-u.y)*float(n);vec2 f=abs(fract(d)-.5);// 0 in the middle, .5 at the seams
 float m=size/float(n)*.7071;vec2 off=(.5-f)*m;float puff=pow(sat(1.-pow(f.x*2.,2.6)),.62)*pow(sat(1.-pow(f.y*2.,2.6)),.62);vec2 way=sign(fract(d)-.5);
 vec2 a=seam_(d.y*m,off.x*way.x,m/floor(m/step_),r);vec2 b=seam_(d.x*m,off.y*way.y,m/floor(m/step_),r);return vec3(puff,max(a.x,b.x),max(a.y,b.y));}
