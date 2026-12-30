//! name: Leather
//! kind: leather
//! about: Grain of small cells, pores, creases where it bends, worn and polished high places.
//! size: 0.22
//! deep: 0.0007
//! set grain 0.55 0..1 Coarse or fine grain
//! set relief 0.6 0..1 How deep it is
//! set creases 0.4 0..1 Long creases
//! set worn 0.35 0..1 Rubbed on the high places
//! set shine 0.45 0..1 Matt to polished
//! color main #5b3220 The leather
//! color deep #2a140c In the grain
//! color worn #a3714b Rubbed
void surface(vec2 u,inout Surf s){
 int n=int(mix(26.,62.,grain));vec2 q=bend(u,ivec2(n/2),3,.55,3);Cel a=cel(q,ivec2(n),1.,5);Cel b=cel(bend(u,ivec2(n),2,.4,7),ivec2(n*2+3),1.,9);vec4 r=r4(a.id,11);
 float fold=sat(1.-smoothstep(.0,.17,a.edge));float fine=1.-smoothstep(.0,.16,b.edge);float dome=sat(1.-sq(a.f1*1.15));float mic=fbm(u,ivec2(200),3,.8,13);float slow=fbm(u,ivec2(4),5,.58,15);
 float cr=creases*(pow(1.-smoothstep(0.,.10,abs(gn(bend(u,ivec2(4),3,.7,17),ivec2(4,6),19))),1.5)*.8+pow(1.-smoothstep(0.,.07,abs(gn(bend(u+.4,ivec2(6),3,.7,21),ivec2(7,9),23))),1.6)*.5)*smoothstep(-.3,.4,slow+.2);
 float pore=smoothstep(.35,.9,spots(u,ivec2(80),.35,.4,25));float h=.56+relief*(.24*dome-.34*fold-.13*fine+.07*(r.x-.5))-.32*cr-.14*pore*relief+.03*mic;
 float high=smoothstep(.50,.80,h+.10*slow);vec3 col=mix(c_deep,c_main,smoothstep(.12,.62,h));col*=1.+.10*slow+.06*mic+.10*(r.y-.5);col=mix(col,c_worn,sat(worn*high*smoothstep(-.35,.6,slow+.25*mic))*.8);
 s.col=col;s.h=h;s.rough=mix(.72,.34,shine)+.10*fold-.09*high*worn+.03*mic;s.ao=1.-.35*max(fold*relief,cr);
}
