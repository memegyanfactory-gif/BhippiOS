//! name: Dust
//! kind: wear
//! about: Fine dust that settled: soft clouds, crumbs, a few fibres. Made to lie over something else.
//! size: 0.5
//! deep: 0.00015
//! set crumbs 0.35 0..1 Crumbs and fibres
//! set clouds 0.6 0..1 Even or in clouds
//! color main #a89a84 The dust
//! color dark #7c705d Crumbs
void surface(vec2 u,inout Surf s){
 float slow=fbm(u,ivec2(3),6,.62,3);float fine=fbm(u,ivec2(150),3,.9,5);float cr=smoothstep(.2,.8,spots(bend(u,ivec2(60),2,.4,7),ivec2(54),.32*crumbs,.15,9));float hair=crumbs*.8*scratch(u,ivec2(7),.7,.010,.4,6.28,11);
 s.col=mix(c_main*(1.+.12*fine),c_dark,sat(.7*cr+.6*hair));s.h=.35+.12*fine+.10*slow+.35*cr+.2*hair;s.rough=.97;s.alpha=sat(mix(1.,.62+.62*slow,clouds)+.16*fine+cr+hair);s.spec=.4;
}
