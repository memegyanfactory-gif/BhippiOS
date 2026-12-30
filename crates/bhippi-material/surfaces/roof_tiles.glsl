//! name: Roof tiles
//! kind: masonry
//! about: Tiles in rows that lie over each other: pantiles, flat tiles, slates or shingles, each with its own tone, darker where the water runs.
//! size: 1.6
//! deep: 0.06
//! lay: up
//! needs: stone_tools
//! set curve 0.8 0..1 Flat tiles (0) or curved pans (1)
//! set many 0.0 0..1 Big tiles, or small ones as slates and shingles
//! set ragged 0.25 0..1 Straight or ragged lower edges, one width or many
//! set tones 0.5 0..1 How different they are
//! set old 0.4 0..1 Dark streaks and dirt
//! set grain 0.0 0..1 Grain of wood or slate along the tile
//! color main #7a5a4c The tiles
//! color second #58453e Darker ones
//! color third #8f705c Paler ones
void surface(vec2 u,inout Surf s){
 // u.y points up the roof. Every row lies on the one below it.
 vec4 a=f4(u,ivec2(3),5,.57,3);vec4 b=f4(u,ivec2(22),4,.60,23);vec4 c=f4(u,ivec2(210),2,.85,41);ivec2 n=many>.5?ivec2(10,14):ivec2(8,6);float wide=uSize/float(n.x);
 float h=-9.;vec4 r=vec4(0);vec4 q=vec4(0);float along=0.;float side=0.;float gap=1.;float pan=0.;
 for(int k=0;k<2;k++){float y=u.y*float(n.y);int row=int(floor(y))-k;int rw=((row%n.y)+n.y)%n.y;float x=u.x*float(n.x)+.010*b.x;vec3 l;if(curve>.5)l=vec3(fract(x),1.,float(wr(ivec2(int(floor(x)),0),n).x));else l=lengths(x+.5*float(row%2)+.4*r1(ivec2(3,rw),5)*ragged,n.x,.18+.55*ragged,rw,7);ivec2 id=ivec2(int(l.z),rw);vec4 e=r4(id,17);vec4 g=r4(id,19);
  float f=l.x*2.-1.;float t=y-float(row)-ragged*(.20*(e.x-.5)+.030*b.y+.05)+(g.x-.5)*.05*f;if(t<0.||t>1.45)continue;
  float t1=l.x+.012*(e.w-.5);float s_=.5+.5*cos(6.2831853*(t1-.84));float shape=curve*(.66*pow(s_,1.25)+.10*t1);float edge=(.5-abs(l.x-.5))*l.y*wide;float open_=curve>.5?1.:smoothstep(.0002,.0026,edge-.0005*b.z);
  float z=.22-.20*t+shape+(1.-curve)*(.26+.16*(e.y-.5)*(.35+ragged)+.05*f*(g.y-.5)*(.4+ragged))+.02*curve*(e.y-.5);z-=.09*sq(1.-sat(t/.045));z=mix(z-.24,z,open_);
  if(z>h){h=z;r=e;q=g;along=t;side=f;gap=open_;pan=1.-s_;}}
 float tone=r.z;vec3 col=tone<.5?c_main:tone<.78?mix(c_main,c_second,tones):mix(c_main,c_third,tones);col*=1.+tones*.34*(r.w-.5);col*=mix(vec3(1),vec3(1.05,1.,.93),tones*(q.x-.4));col*=1.+.09*b.x+.08*c.y+.08*a.y+.20*(sat(c.z-.35)-sat(-c.z-.35));
 if(grain>.01){float g=g4(vec2(u.x+q.z,u.y+q.w+.004*b.x),ivec2(90,3),31).x+.7*g4(vec2(u.x+q.w,u.y+q.z+.002*b.y),ivec2(230,7),33).x;col*=1.+.24*grain*g;h+=.014*grain*g;}
 // Water runs down the pans, dirt gathers above the edge of the next tile.
 float run=smoothstep(-.35,.9,g4(u+vec2(.012*b.z,0),ivec2(26,2),61).x+.5*a.x);float dirty=old*(.75*smoothstep(.45,1.05,along+.20*b.z)+.70*smoothstep(-.1,1.,a.x+.4*b.w)+.45*run+curve*.50*pan*pan);col*=1.-.60*sat(dirty);col=over(col,col*1.28+.008,.45*(1.-smoothstep(.0,.040,along)));col=over(col,c_second*.24,1.-gap);
 s.col=col;s.h=h+.010*b.x+.005*c.x;s.rough=.85+.05*c.x+.05*b.y;s.ao=mix(.35,1.,gap)*mix(1.,.86,curve*pan*pan);
}
