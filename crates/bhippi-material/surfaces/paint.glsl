//! name: Paint
//! kind: paints
//! about: A coat of paint: sprayed, rolled or brushed on.
//! size: 0.4
//! deep: 0.00016
//! set shine 0.7 0..1 Matt to high gloss
//! set brush 0.0 0..1 Marks of the brush
//! set roller 0.0 0..1 Stipple of the roller
//! set peel 0.35 0..1 Orange peel of a spray gun
//! set specks 0.2 0..1 Dust caught in the paint
//! color main #b8321f The paint
void surface(vec2 u,inout Surf s){
 float p=fbm(u,ivec2(44),3,.6,3)*.5+fbm(u,ivec2(17),2,.5,5)*.35;
 vec2 q=u+vec2(0,.004*fbm(u,ivec2(3,4),3,.5,7));float b=gn(q,ivec2(3,150),9)*.5+gn(q,ivec2(6,64),11)*.45+gn(q,ivec2(2,260),13)*.35;b*=.65+.6*fb(u,ivec2(3,7),3,.5,15);
 float r=belly(bend(u,ivec2(60),2,.5,17),ivec2(66),2,.5,19)-.4;float d=smoothstep(.0,.9,spots(u,ivec2(26),.22*specks,.12,21));
 float cloud=fbm(bend(u,ivec2(3),3,.6,27),ivec2(3),6,.6,25);float fine=fbm(u,ivec2(120),3,.8,29);
 s.col=c_main*(1.+.055*cloud+.07*b*brush+.03*r*roller+.012*fine);
 s.h=.42+.16*p*peel+.30*b*brush+.34*r*roller+.35*d;
 s.rough=mix(.82,.05,pow(shine,.7))*(1.+.16*cloud+.05*fine)+.05*brush*abs(b)+.04*roller*r;
}
