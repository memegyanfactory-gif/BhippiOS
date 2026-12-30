//! name: Grime
//! kind: wear
//! about: A thin dark film of grease and soot with wipe marks and prints. Made to lie over something else.
//! size: 0.7
//! deep: 0.00008
//! set wiped 0.4 0..1 Wiped here and there
//! set drops 0.3 0..1 Marks of dried drops
//! color main #2b2620 The film
void surface(vec2 u,inout Surf s){
 float slow=fbm(bend(u,ivec2(3),3,.6,3),ivec2(3),6,.62,5);float w=fbm(u+vec2(0,.03*sin(u.x*12.566)),ivec2(3,40),4,.6,7);float fine=fbm(u,ivec2(120),3,.8,9);vec2 p=u*vec2(17.);ivec2 c=ivec2(floor(p));float ring=0.;
 for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,ivec2(17)),11);if(r.z<.55*drops){float d=length(p-vec2(c+g)-.5-(r.xy-.5)*.7);float R=.10+.30*r.w;ring=max(ring,(1.-smoothstep(.0,.035,abs(d-R)))*.8+.25*(1.-smoothstep(R-.02,R,d)));}}}
 float a=sat(.42+.55*slow+.10*fine-.35*wiped*smoothstep(-.1,.5,w)+.45*ring);s.col=c_main*(1.+.2*fine);s.h=.4+.3*a+.05*fine;s.rough=mix(.45,.8,sat(.5+slow));s.alpha=a;s.spec=.8;
}
