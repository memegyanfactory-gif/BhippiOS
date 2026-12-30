//! name: Rough rock
//! kind: stones
//! about: A broken rock face: ledges, cracks, grain, lichen on what gets light.
//! size: 2.4
//! deep: 0.12
//! set ledges 0.5 0..1 Broken in steps
//! set cracks_ 0.5 0..1 Cracks
//! set grains 0.5 0..1 Fine grain
//! set lichen 0.2 0..1 Lichen
//! color main #7d766d The rock
//! color dark #3f3a36 In the cracks
//! color light #a69e92 Weathered edges
//! color lichen #a3a383 Lichen
void surface(vec2 u,inout Surf s){
 vec2 q=u+.055*vec2(fbm(u,ivec2(3),5,.55,3),fbm(u,ivec2(3),5,.55,5));float a=fbm(q,ivec2(2),6,.52,7);Cel c=cel(bend(u,ivec2(6),4,.7,9),ivec2(4,5),1.,11);Cel d=cel(bend(u,ivec2(14),4,.6,13),ivec2(11,13),1.,15);
 vec4 r=r4(c.id,17);vec4 k=r4(d.id,19);float pl=(r.x-.5)*.55+dot(c.to,(r.yz-.5))*.75;float pm=(k.x-.5)*.28+dot(d.to,(k.yz-.5))*.45;float facets=pl+pm;
 float rd=ridge(q,ivec2(5),5,.55,21);float fine=fbm(u,ivec2(40),5,.68,23);float cr=cracks_*max(1.-smoothstep(.0,.045,c.edge),.65*(1.-smoothstep(0.,.05,d.edge))*step(.45,k.w));
 float h=.5+.26*a+ledges*.42*facets+.07*(rd-.5)+.035*fine*grains-.13*cr;s.h=h;float up=smoothstep(.3,.85,h+.12*rd);
 vec3 col=mix(c_dark,c_main,smoothstep(.12,.50,h));col=mix(col,c_light,.75*up*smoothstep(.4,.8,rd));col*=1.+.16*fine+.12*(r.w-.5)+.10*(k.w-.5);col=mix(col,col*vec3(1.16,.98,.80),.55*smoothstep(.0,.8,fbm(u,ivec2(4),5,.6,27)));
 float li=lichen*smoothstep(.12,.6,fbm(bend(u,ivec2(9),3,.6,29),ivec2(8),5,.66,31)+.3*(up-.5));col=mix(col,c_lichen*(1.+.3*fine),sat(1.5*li));col=mix(col,c_dark*.5,.8*cr);
 s.col=col;s.rough=.90-.06*up;s.ao=1.-.6*cr;
}
