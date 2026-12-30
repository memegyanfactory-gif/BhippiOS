//! name: Grime
//! kind: wear
//! about: A thin dark film of grease and soot, thick in places, wiped in others. Made to lie over something else.
//! size: 0.9
//! deep: 0.00008
//! set wiped 0.3 0..1 Wiped here and there
//! set drops 0.12 0..1 Rims of dried drops
//! set specks 0.4 0..1 Small dark specks
//! color main #2f2922 The film
void surface(vec2 u,inout Surf s){
 vec2 q=bend(u,ivec2(4),5,.75,3);float slow=fbm(q,ivec2(3),7,.62,5);float mid=fbm(bend(u,ivec2(11),3,.5,15),ivec2(13),5,.7,17);float fine=fbm(u,ivec2(130),4,.85,9);
 float w=fbm(bend(u,ivec2(2),3,.5,19),ivec2(2,13),6,.7,7);vec2 p=(u+.004*vec2(gn(u,ivec2(40),21),gn(u,ivec2(40),23)))*vec2(13.);ivec2 c=ivec2(floor(p));float ring=0.;
 if(drops>0.){for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);vec4 r=r4(wr(c+g,ivec2(13)),11);if(r.z<.5*drops){vec2 e=p-vec2(c+g)-.5-(r.xy-.5)*.7;float l=length(e)*(1.+.10*mid);float R=.05+.20*r.w*r.w;float open_=smoothstep(-.6,.5,dot(normalize(e+1e-4),vec2(cos(r.x*40.),sin(r.x*40.))));ring=max(ring,(1.-smoothstep(.0,.030,abs(l-R)))*.42*open_+.12*(1.-smoothstep(R-.02,R,l)));}}}}
 float dot_=specks*smoothstep(.2,.8,spots(bend(u,ivec2(50),2,.4,25),ivec2(61),.30,.25,27));
 float a=sat(.40+.50*slow+.20*mid+.12*fine-.45*wiped*smoothstep(.0,.8,w)+ring+.6*dot_);s.col=c_main*(1.+.18*fine+.15*mid);s.h=.4+.25*a+.05*fine+.2*dot_;s.rough=mix(.50,.85,sat(.5+slow+.3*mid));s.alpha=a;s.spec=.7;
}
