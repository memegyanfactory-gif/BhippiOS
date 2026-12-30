//! name: Stains
//! kind: wear
//! about: What rain leaves on a wall: dark runs, clouds of mould, tide marks and white bloom. Made to lie over something else.
//! size: 2.2
//! deep: 0.0001
//! lay: up
//! needs: stone_tools
//! set runs 0.6 0..1 Runs down the wall
//! set clouds 0.5 0..1 Clouds of mould
//! set marks 0.3 0..1 Tide marks, dark at their border
//! set bloom 0.2 0..1 White bloom of salt
//! color main #37332b The dirt
//! color bloom #bdb8ad The bloom
void surface(vec2 u,inout Surf s){
 vec4 a=f4(u,ivec2(2,3),6,.60,3);vec4 b=f4(u,ivec2(19),5,.66,23);vec4 v=g4(u+vec2(.012*b.x+.02*a.x,0),ivec2(17,1),61)+.65*g4(u+vec2(.008*b.x,0),ivec2(51,2),63)+.4*g4(u,ivec2(150,5),65);
 float run=runs*smoothstep(.10,1.5,v.x+.55*a.y+.15*b.y);float cloud=clouds*smoothstep(.10,1.25,a.x+.42*b.z);float t=a.z+.16*b.w;float ring=marks*(smoothstep(.0,.03,t-.28)*(.30+.70*exp(-22.*max(t-.28,0.))));float white=bloom*smoothstep(.55,1.5,v.y+.6*a.w+.25*b.x);
 float dark=sat(max(max(run,cloud),ring)+.35*min(run,cloud));s.col=mix(c_main*(1.+.18*b.y),c_bloom,smoothstep(.0,.25,white-dark*.6));s.h=.5;s.rough=.86;s.alpha=sat(max(dark*(.80+.25*b.w),white));s.spec=.8;
}
