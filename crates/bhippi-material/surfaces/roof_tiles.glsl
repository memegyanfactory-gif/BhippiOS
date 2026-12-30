//! name: Roof tiles
//! kind: masonry
//! about: Clay tiles in rows that lie over each other: pantiles, flat tiles or slates, each with its own tone, dark and grown over at the lower edge.
//! size: 1.6
//! deep: 0.06
//! lay: up
//! needs: stone_tools
//! set curve 0.8 0..1 Flat tiles (0) or curved pans (1)
//! set many 0.0 0..1 Big tiles, or small ones as slates and shingles
//! set ragged 0.25 0..1 Straight or ragged lower edges
//! set tones 0.5 0..1 How different they are
//! set old 0.4 0..1 Dark streaks and dirt
//! set grain 0.0 0..1 Grain of wood or slate along the tile
//! color main #8d5a45 The tiles
//! color second #65453a Darker ones
//! color third #a57a5e Paler ones
void surface(vec2 u,inout Surf s){
 // u.y points up the roof. Every row lies on the one below it.
 vec4 a=f4(u,ivec2(3),5,.57,3);vec4 b=f4(u,ivec2(22),5,.64,23);vec4 c=f4(u,ivec2(190),2,.85,41);ivec2 n=many>.5?ivec2(10,12):ivec2(8,6);vec2 size=uSize/vec2(n);
 float h=-9.;vec4 r=vec4(0);vec4 q=vec4(0);float along=0.;float side=0.;float gap=1.;float cast_=0.;
 for(int k=0;k<2;k++){float y=u.y*float(n.y);int row=int(floor(y))-k;float off=curve>.5?0.:.5*float(((row%2)+2)%2)+.16*(r1(wr(ivec2(3,row),n),5)-.5);float x=u.x*float(n.x)+off+.012*b.x;int col_=int(floor(x));ivec2 id=wr(ivec2(col_,row),n);vec4 e=r4(id,7);vec4 g=r4(id,9);
  float t=y-float(row)-ragged*(.20*(e.x-.5)+.035*b.y)-.05*ragged;float f=fract(x)*2.-1.;float lean=(g.x-.5)*.03*f;t+=lean;if(t<0.||t>1.35)continue;
  // The pan: a trough and a round roll at its right side that covers the next one.
  float roll=smoothstep(.30,.62,f)*sqrt(sat(1.-sq((f-.80)/.40)));float trough=.30*sq(sat(1.-abs(f+.22)/.95));float shape=curve*(.62*max(roll,smoothstep(-.80,-1.,f)*.55)-trough*.7);
  float edge=(1.-abs(f))*size.x*.5;float open_=curve>.5?1.:smoothstep(.0012,.0035,edge-.0008*b.z);float z=.46-.30*t+shape*.62+.045*(e.y-.5)*(.4+ragged)+.02*f*(g.y-.5);z-=.10*(1.-smoothstep(0.,.03,t));z=mix(z-.28,z,open_);
  if(z>h){h=z;r=e;q=g;along=t;side=f;gap=open_;}}
 float tone=r.z;vec3 col=tone<.5?c_main:tone<.78?mix(c_main,c_second,tones):mix(c_main,c_third,tones);col*=1.+tones*.34*(r.w-.5);col*=1.+.10*b.x+.10*c.y+.07*a.y+.16*(sat(c.z-.35)-sat(-c.z-.35));
 if(grain>.01){float g=fbm(vec2(u.x+q.z,u.y+q.w+.004*b.x),ivec2(170,5),3,.7,31);col*=1.+.20*grain*g;h+=.010*grain*g;}
 // Dirt gathers above the edge of the next tile and in the pans.
 float dirty=old*(smoothstep(.35,1.05,along+.25*b.z)*.65+.55*smoothstep(-.1,1.,a.x+.4*b.w)+curve*.25*(1.-smoothstep(.0,.5,abs(side+.22))));col*=1.-.62*sat(dirty);col=over(col,col*1.25+.01,.35*(1.-smoothstep(.0,.035,along)));col=over(col,c_second*.12,1.-gap);
 s.col=col;s.h=h+.012*b.x+.008*c.x;s.rough=.84+.05*c.x+.05*b.y-.05*sat(dirty);s.ao=mix(.35,1.,gap);
}
