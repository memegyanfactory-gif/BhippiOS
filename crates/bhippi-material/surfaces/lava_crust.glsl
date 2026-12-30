//! name: Lava crust
//! kind: ground
//! about: A crust that has just gone black, broken into plates; it glows where they have come apart.
//! size: 1.8
//! deep: 0.06
//! needs: stone_tools
//! set hot 0.5 0..1 How far the cracks stand open
//! set plates 0.5 0..1 Many small or few big plates
//! set ash 0.3 0..1 Grey ash on it
//! color main #262322 The crust
//! color ash #5a5550 Ash
//! look glow=1
// The colour of a glowing body, as an eye sees it (kelvin).
vec3 ember(float t){float x=t/1000.;return pow(vec3(1.,sat(.390*log(x)+.266),x<1.9?0.:sat(.543*log(x-1.)+.055)),vec3(2.2));}
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(3),5,.56,3);vec4 b=f4(u,ivec2(20),5,.66,23);vec4 c=f4(u,ivec2(190),2,.85,41);int n=int(mix(8.,4.,plates));Cel p=cell(u+.045*a.xy+.009*b.xy,ivec2(n),.95,11);vec4 r=r4(p.id,12);Cel q=cell(u+.014*b.zw,ivec2(n*3+1),1.,13);vec4 k=r4(q.id,14);
 float open_=.022+.17*hot*sat(.55+.75*a.z);float w=smoothstep(open_*1.35,open_*.15,p.edge+.018*b.x);float w2=.75*smoothstep(.075*hot+.01,.005,q.edge+.02*b.y)*smoothstep(.05,.55,a.w+.25*hot+.3*(k.x-.5));float fire=max(w,w2)*smoothstep(0.,.05,hot);
 vec4 f=broken(u+.012*b.xy,ivec2(n*3),1.,16.,1.6,.1,17);float rope=.5+.5*gn(rot(r.x*6.28)*u+.020*a.zw,ivec2(1),19);float fold=abs(gn(vec2(p.f1*1.2+r.y,rope),ivec2(7,2),21));
 float h=.58+.15*(r.z-.5)+dot(p.to,r.xy-.5)*.20+.07*f.x+.10*fold*(1.-.6*w)+.05*b.x+.025*c.x+.10*smoothstep(.30,.06,p.edge)*(1.-fire);h=mix(h,.10+.05*b.z,smoothstep(.15,.9,max(w,w2)));
 vec3 col=c_main*(1.+.25*b.w+.16*c.y+.35*(r.w-.5)+.25*(f.z-.5));col=over(col,c_ash*(1.+.15*c.x),ash*.75*smoothstep(-.1,.9,a.y+.4*b.z)*(1.-fire));float T=mix(1000.,2050.,sat(fire*.95+.20*b.y-.16*a.x+.10*c.x));vec3 g=ember(T);col=mix(col,g,smoothstep(.10,.55,fire));
 s.col=col;s.h=h;s.rough=mix(.86-.18*smoothstep(.1,.7,b.y),.6,fire);s.glow=smoothstep(.04,.30,fire)*sat(pow(T/2000.,4.5));s.ao=1.;
}
