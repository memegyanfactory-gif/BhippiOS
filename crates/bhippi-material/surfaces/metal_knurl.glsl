//! name: Knurled metal
//! kind: metals
//! about: Fine diamonds rolled into a grip so that fingers hold it.
//! size: 0.03
//! deep: 0.0009
//! lay: up
//! set count 0.4 0..1 How many diamonds
//! set sharp 0.6 0..1 Pointed or flat on top
//! set polish 0.5 0..1 How bright it is
//! set dirt 0.35 0..1 Dirt in the grooves
//! color main #b9babc The metal
//! color dirt #2a2622 The dirt
void surface(vec2 u,inout Surf s){
 float n=floor(mix(8.,20.,count)+.5);vec2 p=vec2(u.x+u.y,u.x-u.y)*n;vec2 f=abs(fract(p)-.5)*2.;float a=1.-max(f.x,f.y);float h=min(a,mix(.55,1.,sharp));float fine=fbm(u,ivec2(60),4,.8,5);float slow=fbm(u,ivec2(3),4,.6,7);float d=dirt*smoothstep(.30,.02,a+.06*fine)*(.7+.4*slow);
 s.h=h+.02*fine;s.metal=1.-sat(d);s.col=mix(c_main*(1.+.04*fine),c_dirt,sat(d));s.rough=mix(.5,.18,polish)+.06*fine-.06*smoothstep(.5,1.,h)+.5*d;s.ao=mix(.55,1.,smoothstep(0.,.35,a));
}
