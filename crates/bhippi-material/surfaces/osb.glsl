//! name: Strand board
//! kind: woods
//! about: Flat chips of pine pressed into a board, lying every way over each other.
//! size: 0.8
//! deep: 0.0011
//! set chips 0.5 0..1 How big the chips are
//! set order 0.55 0..1 How far they all point one way
//! set contrast 0.55 0..1 How different they look
//! color light #d3a767 Pale chips
//! color dark #8d5f30 Dark chips
void surface(vec2 u,inout Surf s){
 int n=int(mix(16.,8.,chips)+.5);float top=-1.;vec4 who=vec4(0);vec2 at=vec2(0);float rim=1.;
 for(int k=0;k<4;k++){vec2 p=u*float(n)+vec2(.37,.61)*float(k);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(c+g,ivec2(n));vec4 r=r4(w,11+k*7);vec4 e=r4(w,13+k*7);float a=(r.z-.5)*mix(6.283,1.5,order);vec2 q=rot(-a)*(f-vec2(g)-.5-(r.xy-.5)*.9);
   vec2 size=vec2(.55+.42*e.x,.12+.20*e.y);q.y+=.03*sin(q.x*9.+e.z*20.);vec2 d=size-abs(q);d.x+=.05*(r1(ivec2(int(floor((q.y+3.)*46.)),k),int(e.w*999.))-.5);
   if(min(d.x,d.y)>0.&&r.w>top){top=r.w;who=e;at=q;rim=min(d.x,d.y);}}}}
 float along=at.x*3.;vec2 fu=vec2(fract(who.z+at.x*.16),fract(who.w+at.y*.5));float fib=gn(fu,ivec2(4,150),31)*.6+gn(fu,ivec2(9,260),33)*.5;float ringy=sin(at.y*mix(30.,95.,who.z)+2.*gn(fu,ivec2(3,6),35)+who.w*6.);
 float t=sat(.35+contrast*((who.z-.5)*1.2+.20*ringy)+.12*fib);if(top<0.)t=.9;vec3 col=mix(c_light,c_dark,t)*(1.+.12*fib+.25*(who.w-.5)*contrast);
 float edge=smoothstep(0.,.018,rim);s.col=col*mix(.62,1.,edge);s.h=.25+.55*max(top,0.)+.05*fib+.06*edge;s.rough=.62+.08*fib;s.ao=mix(.7,1.,edge);
}
