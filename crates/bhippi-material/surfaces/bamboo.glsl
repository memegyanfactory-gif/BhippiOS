//! name: Bamboo canes
//! kind: woods
//! about: Canes side by side, each with its knots.
//! size: 0.6
//! deep: 0.022
//! lay: up
//! set count 0.4 0..1 How many canes
//! set green 0.25 0..1 Dry or still green
//! set spots_ 0.4 0..1 Brown spots of age
//! color main #c2a15e Dry cane
//! color green #6d7a3a Young cane
//! color knot #6b4d28 Knots
void surface(vec2 u,inout Surf s){
 int n=int(mix(7.,17.,count)+.5);float x=u.x*float(n);int k=int(floor(x));float f=x-floor(x);ivec2 id=wr(ivec2(k,0),ivec2(n,1));vec4 r=r4(id,5);float a=(f-.5)*2.08;float round_=sqrt(max(1.-a*a,0.));
 float y=fract(u.y+r.x);float m=y*2.;int j=int(floor(m));float g=(m-floor(m)-.5)*.5*uSize;vec4 z=r4(ivec2(id.x,j),7);float node=exp(-sq(g/.0050));float under=exp(-sq((g+.012)/.006));float bulge=.10*exp(-abs(g)*60.);
 float fib=gn(vec2(u.x,u.y),ivec2(n*26,3),9)*.6+gn(u,ivec2(n*52,7),11)*.4;float slow=fbm(u,ivec2(n,2),4,.6,13);float sp=spots_*smoothstep(.2,.8,spots(bend(u,ivec2(20),3,.6,15),ivec2(34,17),.35,.10,17));
 vec3 col=mix(c_main,c_green,sat(green*(.4+r.y+.5*slow)));col*=1.+.16*(r.z-.5)+.09*fib+.12*slow;col=mix(col,c_knot,sat(.75*node+.28*under+.55*sp));col=mix(col,vec3(.75,.72,.62),.22*exp(-sq((g-.014)/.007)));
 s.col=col*mix(.35,1.,smoothstep(0.,.35,round_));s.h=round_*(.90+bulge)+.02*fib*round_+.05*node*round_;s.rough=.34+.10*slow+.05*fib+.22*node+.2*sp;s.ao=smoothstep(-.05,.55,round_);
}
