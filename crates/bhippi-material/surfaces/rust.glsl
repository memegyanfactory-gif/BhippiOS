//! name: Rust
//! kind: metals
//! about: Iron eaten by weather: dark scale, orange powder, pits and lifted flakes.
//! size: 0.7
//! deep: 0.0016
//! set powder 0.5 0..1 Fresh orange powder on top
//! set flakes 0.45 0..1 Scale that lifts off
//! set pits 0.5 0..1 Eaten holes
//! set streaks 0.2 0..1 Run down with the rain
//! color main #6e3318 Old rust
//! color light #b5622a Fresh powder
//! color dark #2b1714 Dark scale
void surface(vec2 u,inout Surf s){
 vec2 q=bend(u,ivec2(6),4,.8,3);float a=fbm(q,ivec2(4),6,.62,5);float b=fbm(u,ivec2(22),5,.72,9);float c=fbm(u,ivec2(120),3,.75,13);
 Cel k=cel(bend(u,ivec2(20),4,.7,15),ivec2(13),1.,17);float plate=r1(k.id,19);float lift=flakes*smoothstep(.45,.75,plate+.35*a)*smoothstep(0.,.07,k.edge);
 float hole=max(smoothstep(.1,.8,spots(bend(u,ivec2(30),2,.35,4),ivec2(30),.5*pits+.1*sat(a),.2,31)),.75*smoothstep(.1,.8,spots(u+.31,ivec2(76),.55*pits,.3,33)));
 float run=streaks*smoothstep(.1,.9,fbm(u,ivec2(26,2),4,.55,41));
 float t=.42+.42*a+.24*b+.10*c+.25*run;vec3 col=mix(c_dark,c_main,smoothstep(.10,.48,t));
 float pow_=powder*smoothstep(.42,.95,t+.22*c+.18*b);col=mix(col,c_light,sat(pow_*1.15));
 col=mix(col,c_dark*.55,.75*hole);col=mix(col,c_dark*1.2,.65*lift*(1.-.5*pow_));col*=1.+.16*c+.10*b;
 s.col=col;s.h=.45+.14*a+.12*b+.09*c+.16*lift-.34*hole+.06*pow_;s.rough=mix(.74,.95,sat(pow_+.3*c))-.16*lift;s.spec=mix(1.,.55,sat(pow_));
}
