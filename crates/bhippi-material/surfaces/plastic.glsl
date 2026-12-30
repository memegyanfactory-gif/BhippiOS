//! name: Plastic
//! kind: plastics
//! about: Moulded plastic: smooth, or with the fine grain of a tool, a little scuffed.
//! size: 0.15
//! deep: 0.00018
//! set grain 0.5 0..1 Smooth or grained
//! set coarse 0.4 0..1 How coarse the grain is
//! set scuffs 0.3 0..1 Scuffs and scratches
//! set shine 0.4 0..1 Matt to gloss
//! color main #26272a The plastic
void surface(vec2 u,inout Surf s){
 int n=int(mix(150.,56.,coarse));Cel a=cel(bend(u,ivec2(n/2),2,.5,3),ivec2(n),1.,5);float g=smoothstep(.0,.34,a.edge)*(.6+.5*r1(a.id,7));float fine=fbm(u,ivec2(170),3,.8,9);
 float sc=scuffs*max(max(scratch(u,ivec2(5),.95,.006,.4,6.,11),.7*scratch(u+.4,ivec2(12),.95,.010,.2,6.,13)),.5*scratch(u+.7,ivec2(25),.9,.014,.2,6.,15));float rub=scuffs*smoothstep(.2,.9,fbm(u,ivec2(4),5,.62,17));
 s.col=c_main*(1.+.03*fine)+vec3(.030)*sc+vec3(.006)*rub;s.h=.45+.38*grain*(g-.5)+.03*fine*grain-.25*sc;s.rough=mix(.80,.09,shine)+.16*grain*(1.-shine*.6)+.14*sc+.10*rub;s.glow=1.;
}
