//! name: Measuring grid
//! kind: effects
//! about: For building levels before anything is pretty: a line every metre and every ten centimetres.
//! size: 1.0
//! deep: 0.0
//! set fine_ 0.5 0..1 How clear the small lines are
//! set checks 0.35 0..1 Light and dark fields
//! color main #6f7275 The fields
//! color line #e8eaec The lines
void surface(vec2 u,inout Surf s){
 vec2 a=.5-abs(u-.5);float big=1.-smoothstep(.004,.0055,min(a.x,a.y));vec2 q=fract(u*10.);vec2 b=(.5-abs(q-.5))/10.;float small_=1.-smoothstep(.0010,.0018,min(b.x,b.y));vec2 m=abs(u-.5);float cross_=(1.-smoothstep(.003,.004,min(m.x,m.y)))*step(max(m.x,m.y),.05);
 float ch=mod(floor(u.x*2.)+floor(u.y*2.),2.);vec3 col=c_main*(1.+checks*(ch-.5)*.7);s.col=mix(col,c_line,max(max(big,cross_),small_*fine_*.45));s.h=.5;s.rough=.62;
}
