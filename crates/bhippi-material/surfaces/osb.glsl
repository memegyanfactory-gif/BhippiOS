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
 int n=int(mix(20.,10.,chips)+.5);float top=-1.;vec4 who=vec4(0);vec2 at=vec2(0);float rim=0.;float n0=float(n);
 for(int k=0;k<5;k++){vec2 p=u*n0+vec2(.37,.61)*float(k);ivec2 c=ivec2(floor(p));vec2 f=p-vec2(c);
  for(int y=-1;y<=1;y++){for(int x=-1;x<=1;x++){ivec2 g=ivec2(x,y);ivec2 w=wr(c+g,ivec2(n));vec4 r=r4(w,11+k*7);if(r.w*.8+.04*float(k)<=top)continue;vec4 e=r4(w,13+k*7);float a=(r.z-.5)*mix(6.283,1.7,order);vec2 q=rot(-a)*(f-vec2(g)-.5-(r.xy-.5)*.9);
   // Broken off at the ends, split straight along the sides, narrower to one end.
   vec2 size=vec2(.50+.46*e.x,.10+.22*e.y*e.y);size.y*=1.-.35*(e.z-.5)*q.x/size.x;vec2 d=size-abs(q);d.x-=.10*r1(ivec2(int(floor((q.y+3.)*38.)),k),int(e.w*999.))+.05*(q.y/size.y)*(e.z-.5);
   if(min(d.x,d.y)>0.){top=r.w*.8+.04*float(k);who=e;at=q;rim=min(d.x,d.y);}}}}
 vec2 fu=vec2(fract(who.z+at.x*.11),fract(who.w*7.1+at.y*.42));float fib=gn(fu,ivec2(5,130),31)*.6+gn(fu,ivec2(11,290),33)*.55;float ring=fract(at.y*mix(7.,26.,who.z)+.35*gn(fu,ivec2(2,7),35)+who.w*6.);ring=ring*ring*smoothstep(1.,.86,ring);
 float dull=.5+.5*gn(u,ivec2(3),41);float t=sat(.18+contrast*((who.z-.45)*.95+.55*(ring-.15)*step(.25,who.y))+.16*fib+.10*(dull-.5));if(top<0.)t=1.1;vec3 col=mix(c_light,c_dark,t)*(1.+.10*fib+.42*(who.w-.5)*contrast);col=mix(col,col*vec3(1.05,.93,.78),step(.8,who.x)*.8);
 float edge=smoothstep(0.,.030,rim);float shade=smoothstep(0.,.010,rim);s.col=col*mix(.50,1.,shade);s.h=.22+.62*max(top,0.)+.035*fib+.05*edge;s.rough=.58+.08*fib+.12*(who.w-.5);s.ao=mix(.6,1.,edge);
}
