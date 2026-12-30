//! name: Layers of wood
//! kind: woods
//! about: The cut edge of plywood, or strips glued side by side.
//! size: 0.09
//! deep: 0.0004
//! lay: up
//! set count 0.4 0..1 How many layers
//! set strips 0 0..1 Layers across and along (0) or strips all along (1)
//! set gaps 0.3 0..1 Small gaps in the inner layers
//! set uneven 0.5 0..1 How different they are
//! color light #d2b488 Pale layers
//! color dark #a27a4c Dark layers
//! color glue #5b3d22 The glue
void surface(vec2 u,inout Surf s){
 int n=int(mix(20.,44.,count)*.5+.5)*2;float y=(u.y+mix(.0025,.0006,strips)*gn(u,ivec2(3,2),3))*float(n);int k=int(floor(y));float f=y-floor(y);ivec2 id=wr(ivec2(0,k),ivec2(1,n));vec4 r=r4(id,5);bool end_=strips<.5&&(id.y&1)==0;
 float line=smoothstep(.0,.07,min(f,1.-f));float fib=gn(u,ivec2(5,n*22),7)*.6+gn(u,ivec2(13,n*40),9)*.5;vec2 e=u*vec2(float(n)*7.);Cel c=cel(bend(u,ivec2(20),2,.3,13),ivec2(n*8,n*8),.9,11);float pore=1.-smoothstep(.10,.32,c.f1);
 float slow=fbm(u,ivec2(3,1),4,.6,15);vec3 col=mix(c_light,c_dark,sat((end_?.62:.18)+uneven*(r.x-.5)*.6+.16*slow));if(end_){col*=1.+.10*gn(u,ivec2(60,n*9),17)-.42*pore;}else col*=1.+.11*fib;
 float gap=0.;if(strips<.5&&end_&&r.y<gaps){float x=fract(u.x+r.z)-.5;gap=smoothstep(.006,.003,abs(x)-.004*r.w)*line;}if(strips>.5){float x=fract(u.x*1.+r.z);gap=.8*smoothstep(.0011,.0004,min(x,1.-x));}
 col=mix(c_glue,col,mix(.30,1.,line));col=mix(col,c_glue*.25,gap);s.col=col;s.h=.6+(end_?-.10-.35*pore:.08*fib)*(1.-strips*.6)-.16*(1.-line)-.5*gap;s.rough=(strips>.5?.42:.72)+.06*fib*(end_?0.:1.)+.1*pore*(end_?1.:0.);s.ao=1.-.6*gap;
}
