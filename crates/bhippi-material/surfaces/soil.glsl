//! name: Earth
//! kind: ground
//! about: Dug or trodden earth: clods, crumbs, small stones and bits of root.
//! size: 1.0
//! deep: 0.03
//! set clods 0.5 0..1 Trodden flat or freshly dug
//! set stones 0.35 0..1 Small stones
//! set bits 0.35 0..1 Roots and straw
//! set damp 0.3 0..1 Dry or damp
//! color main #5a432e The earth
//! color dark #33241a Damp earth
//! color stone #8d8373 Stones
//! color straw #a08a5c Straw and roots
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),5,.55,3);float mid=fbm(u,ivec2(14),5,.66,5);float fine=fbm(u,ivec2(90),4,.75,7);Cel a=cel(bend(u,ivec2(18),3,.55,9),ivec2(15),1.,11);Cel b=cel(bend(u,ivec2(50),3,.5,13),ivec2(48),1.,15);vec4 r=r4(a.id,17);vec4 k=r4(b.id,19);
 float cl=sqrt(sat(1.-sq(a.f1*1.35)))*step(.45,r.x)*r.y;float cr=sqrt(sat(1.-sq(b.f1*1.45)))*step(.40,k.x)*(.4+.6*k.y);float h=.30+.16*slow+.10*mid+.050*fine+clods*(.34*cl*(1.+.3*fine)+.13*cr)+(1.-clods)*.05*cr;
 float t=sat(.5+.5*mid+.35*(h-.5)*2.-.55*damp);vec3 col=mix(c_dark,c_main,t)*(1.+.22*fine+.16*(k.z-.5));float ro=mix(.95,.70,damp*(1.-t));
 float st=0.;vec2 q=bend(u,ivec2(40),2,.3,21);float d=max(spots(q,ivec2(17),.34*stones,.25,23),spots(q+.4,ivec2(37),.40*stones,.25,25));st=smoothstep(.0,.10,d);vec4 z=r4(ivec2(floor((q+.4)*37.)),27);col=mix(col,c_stone*(.62+.6*z.x)*(1.+.15*fine),st);h=mix(h,h+.10+.16*sqrt(sat(d)),st);
 for(int i=0;i<2;i++){vec4 w=strand(u+float(i)*.33,ivec2(i==0?9:15),i==0?.95:.8,.016,.3,6.28,1.2,31+i*5);float has=step(1.-bits*.7,w.w)*step(.001,w.x);col=mix(col,c_straw*(.55+.7*w.x),has);h=mix(h,h+.05+.05*(1.-w.z*w.z),has);}
 s.col=col;s.h=sat(h);s.rough=mix(ro,.75,st);s.ao=mix(.6,1.,smoothstep(.12,.5,h));
}
