//! name: Crumpled foil
//! kind: metals
//! about: Thin foil that was crumpled and smoothed again: hundreds of small flat mirrors with sharp folds.
//! size: 0.3
//! deep: 0.006
//! set crumpled 0.6 0..1 How far it was crumpled
//! set polish 0.8 0..1 Matt or bright side
//! color main #e8eaeb The foil
void surface(vec2 u,inout Surf s){
 vec2 q=bend(u,ivec2(4),2,.35,3);Cel a=cel(q,ivec2(5),1.,5);Cel b=cel(bend(u,ivec2(9),2,.3,7),ivec2(12),1.,9);Cel c=cel(u+.13,ivec2(29),1.,11);vec4 r=r4(a.id,13);vec4 k=r4(b.id,15);vec4 m=r4(c.id,17);
 float h=.5+.34*dot(a.to,(r.xy-.5)*2.)+.20*dot(b.to,(k.xy-.5)*2.)+.085*dot(c.to,(m.xy-.5)*2.);h+=.05*exp(-a.edge*26.)*(r.z-.35)+.03*exp(-b.edge*24.)*(k.z-.35);h=mix(.5,h,crumpled);
 float fine=fbm(u,ivec2(80),3,.7,19);float line=.02*gn(u,ivec2(2,330),21);
 s.metal=1.;s.col=c_main*(1.+.02*fine);s.h=sat(h)+.004*fine;s.rough=mix(.42,.075,polish)+.03*fine+line+.05*exp(-b.edge*30.)*crumpled;
}
