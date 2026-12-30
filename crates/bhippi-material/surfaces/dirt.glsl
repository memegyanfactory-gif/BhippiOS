//! name: Dirt
//! kind: wear
//! about: Splashed and dried dirt: runs, spatter, thick crusts. Made to lie over something else.
//! size: 0.9
//! deep: 0.0022
//! set spatter 0.5 0..1 Drops thrown on
//! set crust 0.45 0..1 How thick it lies
//! set runs 0.3 0..1 Run down before it dried
//! color main #6a5238 The dirt
//! color dark #3c2c1d Thick places
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(3),4,.6,3),ivec2(3),6,.60,5);float fine=fbm(u,ivec2(110),4,.75,7);float mid=fbm(u,ivec2(16),4,.65,9);float run=runs*smoothstep(.0,.8,fbm(u,ivec2(24,2),4,.55,11)+.3*slow);
 float d=max(max(smoothstep(.0,.22,spots(bend(u,ivec2(22),2,.35,13),ivec2(13),.40*spatter,.12,15)),smoothstep(.0,.25,spots(u+.3,ivec2(33),.45*spatter,.15,17))),smoothstep(.0,.3,spots(u+.6,ivec2(80),.40*spatter,.2,19)));
 float body=sat(.50+.75*slow+.25*mid+.10*fine+.5*run);float a=max(smoothstep(.42,.72,body),d*.95);float thick=sat(max(body-.45,0.)*1.6*crust+.35*d);Cel c=cel(bend(u,ivec2(30),3,.5,21),ivec2(24),1.,23);float ck=(1.-smoothstep(.01,.06,c.edge))*smoothstep(.45,.8,thick)*crust;
 s.col=mix(c_main,c_dark,sat(.65*thick+.20*mid+.6*ck))*(1.+.20*fine);s.h=.12+.72*thick+.06*fine-.25*ck;s.rough=.95;s.alpha=a;s.spec=.5;
}
