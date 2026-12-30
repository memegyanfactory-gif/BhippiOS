//! name: Plaster
//! kind: masonry
//! about: Plaster on a wall: smooth, sponged, thrown on rough, or with the arcs of the trowel.
//! size: 1.4
//! deep: 0.004
//! set rough_cast 0.35 0..1 Grain thrown on the wall
//! set trowel 0.35 0..1 Arcs of the trowel
//! set cracks_ 0.15 0..1 Fine cracks
//! set stains 0.3 0..1 Dirt and damp
//! color main #d8cfc0 The plaster
//! color dark #a08f78 Dirt
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(2),5,.56,3);float mid=fbm(u,ivec2(10),5,.62,5);float fine=fbm(u,ivec2(130),3,.8,7);
 Cel g=cel(bend(u,ivec2(80),2,.4,9),ivec2(90),1.,11);Cel g2=cel(bend(u,ivec2(120),2,.4,13),ivec2(150),1.,15);float grain=max(sat(1.-g.f1*1.5)*r1(g.id,17),.7*sat(1.-g2.f1*1.5)*r1(g2.id,19));
 Cel a=cel(u,ivec2(5),.9,21);vec4 r=r4(a.id,23);float far=length(a.to-(r.xy-.5)*1.4);float arc=gn(vec2(far*.35,atan(a.to.y,a.to.x)*.1+r.z),ivec2(80,3),25)*.6+gn(vec2(far*.35+r.w,.5),ivec2(23,3),27)*.8;arc*=smoothstep(0.,.10,a.edge);float lip=(1.-smoothstep(.0,.05,a.edge))*r.w;
 float cr=cracks_*cracks(u,ivec2(4),.010,.35*cracks_+.12,29);float dirt=stains*smoothstep(.0,.9,slow+.35*mid);
 vec3 col=mix(c_main,c_dark,.55*dirt);col*=1.+.05*fine+.05*mid+.07*slow;col=mix(col,c_dark*.5,.8*cr);
 s.col=col;s.h=.40+.10*slow+.10*mid+.55*rough_cast*grain+.24*trowel*arc+.26*trowel*lip+.02*fine-.3*cr;s.rough=.90;
}
