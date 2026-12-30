//! name: Solar cells
//! kind: effects
//! about: Dark silicon under glass, with silver lines that carry the current away.
//! size: 0.48
//! deep: 0.0003
//! set poly 0.0 0..1 Crystals to be seen, as in older cells
//! set lines 0.6 0..1 How many fine silver lines
//! color main #0b1226 The silicon
//! color silver #b9bcc0 The lines
//! look coat=1 coat_rough=0.02 coat_bump=0
void surface(vec2 u,inout Surf s){
 ivec2 n=ivec2(3);vec2 p=u*vec2(n);ivec2 c=ivec2(floor(p));vec2 in_=fract(p)*2.-1.;float rim=rimOf(in_,vec2(uSize)/3.,.0012,poly>.5?.0005:.012);float cell=smoothstep(.0,.0006,rim);Cel k=cel(bend(u,ivec2(20),2,.4,3),ivec2(26),.95,5);vec4 r=r4(k.id,7);vec3 col=c_main*(1.+.25*(r1(c,9)-.5));col=mix(col,c_main*(.6+2.0*r.x*r.x)+vec3(0,.004,.03)*r.y,poly);
 float bus=1.-smoothstep(.0007,.0010,abs(abs(in_.x)-.5)*uSize/6.);bus=max(bus,1.-smoothstep(.0007,.0010,abs(in_.x)*uSize/6.));float y=abs(fract(u.y*floor(mix(60.,160.,lines)))-.5);float thin=1.-smoothstep(.05,.11,y);float m=max(bus,thin*.85)*cell;
 s.col=mix(mix(vec3(.78,.79,.80),col,cell),c_silver,m);s.metal=m;s.h=.5+.3*m;s.rough=mix(.35,.32,m);
}
