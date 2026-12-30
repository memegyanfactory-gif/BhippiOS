//! name: Galvanised steel
//! kind: metals
//! about: Flowers of zinc, each crystal grown its own way.
//! size: 0.6
//! deep: 0.00012
//! set flowers 0.6 0..1 How big the crystals are
//! set contrast 0.6 0..1 How different they look
//! set stains 0.35 0..1 White bloom from standing wet
//! color main #b3b7ba The zinc
//! color bloom #d8dad8 White rust
void surface(vec2 u,inout Surf s){
 int n=int(mix(34.,9.,flowers)+.5);vec2 q=bend(u,ivec2(n),3,.22,3);Cel c=cel(q,ivec2(n),.95,5);vec4 r=r4(c.id,7);
 vec2 l=rot(r.x*6.2831853)*c.to;float a=atan(l.y,l.x);float arm=abs(fract(a/1.0471976+.5)-.5)*2.;
 float fern=.5+.5*sin((abs(l.x)*.9+abs(l.y)*(1.2+r.z))*46.+r.y*9.);float fern2=.5+.5*sin((l.x*1.1-abs(l.y)*.8)*88.);
 float tone=(r.w-.5)*1.1+.28*(fern-.5)*(1.-arm)+.16*(fern2-.5)+.18*(arm-.5);
 float rim=1.-smoothstep(.0,.035,c.edge);float fine=fbm(u,ivec2(130),3,.7,11);
 float white=stains*smoothstep(.15,.85,fbm(u,ivec2(3,5),6,.62,21)+.3*fbm(u,ivec2(60),3,.6,25));
 s.metal=1.-white*.85;s.col=mix(c_main*(1.+.46*contrast*tone-.10*rim),c_bloom*.85,white);
 s.h=.5+.18*tone+.05*fine-.12*rim+.2*white;s.rough=mix(.34+.24*contrast*tone+.03*fine,.85,white);
}
