//! name: Roof tiles
//! kind: masonry
//! about: Rows that lie over each other: clay pans, flat tiles, slates or wooden shingles.
//! size: 1.6
//! deep: 0.055
//! set curve 0.8 0..1 Flat (0) or curved pans (1)
//! set ragged 0.2 0..1 Straight or ragged lower edges
//! set tones 0.5 0..1 How different they are
//! set moss 0.2 0..1 Moss and lichen
//! color main #a5583a The tiles
//! color second #7a3a2a Darker ones
//! color moss #6c7347 Moss
void surface(vec2 u,inout Surf s){
 // u.y points up the roof.
 ivec2 n=ivec2(8,6);float fine=fbm(u,ivec2(110),4,.72,3);float mid=fbm(u,ivec2(14),5,.6,5);float h=-1.;vec4 r=vec4(0);float along=0.;float side=0.;float rimS=0.;
 for(int k=0;k<2;k++){float y=u.y*float(n.y);int row=int(floor(y))+k;float off=curve>.5?0.:.5*float(((row%2)+2)%2);float x=u.x*float(n.x)+off;ivec2 id=wr(ivec2(int(floor(x)),row),n);vec4 e=r4(id,7);float jag=ragged*(.22*(e.x-.5)+.05*gn(u,ivec2(60,3),9));
  float t=y-float(row)+jag;// how far above its own lower edge
  float fx=fract(x)*2.-1.;if(t>-0.&&t<1.9){float pan=curve*(.62*cos(fx*3.14159265)*.5+.31);float z=.62*(1.-t*.52)+pan*.55+.06*(e.y-.5)*ragged+.02*dot(vec2(fx,t),e.zw-.5);if(z>h){h=z;r=e;along=t;side=fx;rimS=1.-abs(fx);}}}
 float edge=smoothstep(0.,.045,along);float gap=curve>.5?1.:smoothstep(.0,.030,rimS);vec3 col=mix(c_main,c_second,sat(tones*(r.z*1.4-.2)))*(1.+tones*.32*(r.w-.5));col*=1.+.12*fine+.14*mid;col*=mix(.62,1.,smoothstep(.0,.55,along)*.35+.65);
 float mo=moss*smoothstep(-.1,.55,fbm(bend(u,ivec2(8),3,.5,11),ivec2(6),5,.64,13)+.35*(1.-edge)-.25*sat(h));col=mix(col,c_moss*(1.+.4*fine),sat(mo*1.6));
 s.col=mix(col*.25,col,gap);s.h=sat((h*.82+.010*fine+.012*mid+.03*mo)*mix(.55,1.,gap)*mix(.92,1.,edge));s.rough=.82+.06*fine;s.ao=mix(.45,1.,gap);
}
