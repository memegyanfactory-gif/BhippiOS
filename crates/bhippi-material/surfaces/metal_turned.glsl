//! name: Engine turning
//! kind: metals
//! about: Small overlapping swirls ground into bright metal, as on old dashboards and clock works.
//! size: 0.12
//! deep: 0.00009
//! lay: up
//! set count 0.4 0..1 How many swirls
//! set polish 0.6 0..1 How bright it is
//! color main #c9cbcd The metal
void surface(vec2 u,inout Surf s){
 int n=int(mix(5.,14.,count)+.5);vec2 p=u*float(n);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);float l=9.;vec2 at=vec2(0);ivec2 id=ivec2(0);
 // The one ground last lies on top: from left to right, row by row.
 for(int y=1;y>=-1;y--){for(int x=1;x>=-1;x--){vec2 g=vec2(x,y);vec2 d=f-g-.5;float q=length(d);if(q<.72&&l>8.){l=q;at=d;id=wr(c+ivec2(x,y),ivec2(n));}}}
 float a=atan(at.y,at.x);float ring=vn(vec2(l*.6,r1(id,3)),ivec2(90,32),5)-.5;float rim=smoothstep(.72,.66,l);float r=.5+.5*r1(id,7);
 s.metal=1.;s.col=c_main*(1.-.06*(1.-rim)+.03*ring);float turn_=.5+.5*sin(a*2.+6.2831853*r);s.h=.5+.42*ring-.30*(1.-rim)+.42*l*l;s.col*=.90+.16*turn_*rim;s.rough=mix(.42,.15,polish)+.10*abs(ring)+.09*(1.-rim)+.07*turn_;
}
