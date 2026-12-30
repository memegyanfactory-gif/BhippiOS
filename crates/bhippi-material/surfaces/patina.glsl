//! name: Patina
//! kind: wear
//! about: The skin that weather or hands leave on copper, bronze, zinc and lead: clouds of two tones, runs, a fine crust.
//! size: 0.8
//! deep: 0.00012
//! lay: up
//! set runs 0.4 0..1 Drawn down by the rain
//! set clouds 0.6 0..1 Even or in clouds
//! set crust 0.4 0..1 Smooth film or powdery crust
//! set thin 0.15 0..1 Places where the metal shows
//! color main #6f9f8b The skin
//! color second #4d7a6a Darker places
//! color light #a3c4b3 Powdery places
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(3),4,.7,3),ivec2(3),7,.62,5);float mid=fbm(bend(u,ivec2(14),2,.4,7),ivec2(12),5,.72,9);float fine=fbm(u,ivec2(140),3,.85,11);
 float a=gn(u+vec2(.004*mid,0),ivec2(34,2),13)*.6+gn(u,ivec2(80,3),15)*.45+gn(u,ivec2(180,6),17)*.3;float run=runs*a*(.55+.45*slow);
 float t=clouds*(.62*slow+.30*mid)+.75*run+.16*fine;vec3 col=mix(c_main,c_second,smoothstep(.0,.75,t));col=mix(col,c_light,smoothstep(.12,.85,-t+.25*fine)*(.35+.65*crust));col*=1.+.10*fine+.08*mid;
 float bare=thin*smoothstep(.20,1.25,.55*slow-.35*mid+.5*run+.25*fine+thin*.6);
 s.col=col;s.h=.45+.20*crust*fine+.10*mid+.08*run;s.rough=mix(.52,.90,crust)+.05*fine-.05*t;s.alpha=1.-sat(bare*1.6);s.spec=mix(1.,.6,crust);
}
