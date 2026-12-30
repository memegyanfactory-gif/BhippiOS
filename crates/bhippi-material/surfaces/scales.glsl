//! name: Scales
//! kind: leather
//! about: Snake, fish, lizard or dragon: small plates that lie over each other like tiles.
//! size: 0.16
//! deep: 0.0016
//! needs cloth_tools
//! set count 32 6..90 Scales across a tile
//! set tall 0.62 0.3..1.2 Broad or long scales
//! set point_ 0.35 0..1 Round or pointed
//! set keel 0.3 0..1 A ridge along the middle
//! set growth 0.4 0..1 Fine rings and rays
//! set pattern_ 1 0..3 None, blotches, diamonds, bands
//! set marks 3 1..8 Marks in a tile
//! set tones 0.4 0..1 How far the scales differ
//! set edge_ 0.4 0..1 Pale or dark rims
//! set shine 0.6 0..1 Matt to gloss
//! color main #8f8055 The scales
//! color second #5d4427 Marks
//! color third #241a10 Round the marks
//! color deep #15120d Between them
//! color rim #b9ab80 Rims
void surface(vec2 u,inout Surf s){
 int nx=max(int(count)/2,1)*2;ivec2 n=ivec2(nx,max(int(float(nx)/tall)/2,1)*2);vec2 q=u+.22*vec2(gn(u,ivec2(6),3),gn(u,ivec2(6),5))/float(nx)*2.;vec2 p=q*vec2(n);float fine=fbm(u,ivec2(240),2+Z0,.8,7);float slow=fbm(u,ivec2(3),4+Z0,.55,9);
 float h=0.;float x=0.;float y=0.;float ed=0.;ivec2 id=ivec2(0);
 // Row over row: the tip of each lies on the ones below it.
 for(int j=2+Z0;j>=-1;j--){int row=int(floor(p.y))+j;float off=.5*float(((row%2)+2)%2);float px=p.x+off;ivec2 c=ivec2(int(floor(px)),row);float fx=fract(px)-.5;float fy=float(row)+1.-p.y;// 0 at its root, about 2 at its tip
  float ax=abs(fx)*2.;float len=2.02*mix(sqrt(max(1.-ax*ax*.96,0.)),1.-pow(ax,1.35),point_)*.62+.78;float d=len-fy;if(d<0.||fy<-1.)continue;float z=.18+.56*smoothstep(-.6,2.1,fy)+.10*sqrt(sat(d*2.2))-.10*ax*ax;if(z>h){h=z;x=fx;y=fy;ed=d;id=wr(c,n);}}
 vec4 r=r4(id,11);vec2 at=(vec2(id)+.5)/vec2(n);float ax=abs(x)*2.;float ring=growth*(.5*gn(vec2(x+r.x,y*.5),ivec2(7,19),13)+.5*gn(vec2(x*1.+r.y,y*.12),ivec2(43,3),15));
 vec3 c=c_main;float k=0.;if(pattern_>.5){float m=float(int(marks+.5));float w=.10*fbm(at,ivec2(int(m)*3),2+Z0,.5,17);
  if(pattern_<1.5)k=fbm(bend(at,ivec2(int(m)*2),2+Z0,.5,19),ivec2(int(m)),3+Z0,.5,21)*1.3-.12;
  else if(pattern_<2.5){vec2 f=abs(fract(at*vec2(m,m*1.))-.5);vec2 g=abs(fract(at*vec2(m,m)+.5)-.5);k=max(.37-(f.x*1.15+f.y),.20-(g.x+g.y*1.1))*2.2+w*2.0;}
  else k=(.20-abs(fract(at.y*m+.06*gn(at,ivec2(3),23))-.5))*2.6+w*1.4;
  c=mix(c,c_third,smoothstep(-.16,-.04,k));c=mix(c,c_second,smoothstep(.05,.17,k));}
 c*=1.+tones*(.50*(r.z-.5)+.16*slow)+.14*ring+.06*fine;c=mix(c,c_rim,edge_*.7*(1.-smoothstep(.0,mix(.20,.10,keel),ed+.05*fine)));float kl=keel*exp(-sq(x*mix(13.,8.,keel)))*smoothstep(-.2,.5,y)*smoothstep(1.9,1.2,y);c=mix(c,mix(c*1.25,c_rim,.35*keel),kl*(.75+.5*fine));
 float shut=smoothstep(.0,.55,y+.25);c=mix(c_deep,c,smoothstep(.0,.05,ed)*mix(.35,1.,shut));s.col=c;s.h=sat(h+.10*kl-.10*sq(keel)*(ax-.5)+.022*ring+.006*fine);s.rough=mix(.72,.24,shine)+.06*ring+.05*fine+.10*(1.-shut);s.ao=mix(.55,1.,shut)*mix(.7,1.,smoothstep(0.,.08,ed));
}
