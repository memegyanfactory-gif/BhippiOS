//! name: Cut stone blocks
//! kind: masonry
//! about: Big blocks of sawn or hewn stone, laid dry or in thin mortar.
//! size: 2.4
//! deep: 0.028
//! set hewn 0.5 0..1 Sawn flat (0) or rough hewn (1)
//! set tones 0.45 0..1 How different the blocks are
//! set gap 0.35 0..1 How wide the joints are
//! set worn 0.4 0..1 Rounded, chipped edges
//! set mixed 0.5 0..1 Blocks of many lengths
//! color main #b3a289 The stone
//! color second #8f7f69 Darker blocks
//! color mortar #8a8073 The joints
void surface(vec2 u,inout Surf s){
 float fine=fbm(u,ivec2(130),4,.75,3);float mid=fbm(u,ivec2(18),5,.62,5);float big=fbm(u,ivec2(6),4,.55,7);
 float rows_=6.;float y=u.y*rows_;int row=int(floor(y));vec4 rr=r4(ivec2(0,((row%6)+6)%6),9);float x=u.x*4.+rr.x;x+=mixed*.32*sin(6.2831853*(x/4.)*1.+rr.y*7.);ivec2 id=wr(ivec2(int(floor(x)),row),ivec2(4,6));vec4 r=r4(id,11);vec4 k=r4(id,13);
 vec2 in_=vec2(fract(x),fract(y))*2.-1.;vec2 size=uSize/vec2(4.,6.);float g=mix(.0015,.010,gap);float rim=rimOf(in_,size,g,mix(.004,.024,worn));float d=rim-worn*.010*smoothstep(.0,.9,mid+.3*big)-.0015*fine;float a=smoothstep(-.0006,.0020,d);
 float pillow=1.-pow(1.-sat(d/mix(.006,.07,hewn)),2.2);float pick=fbm(bend(u,ivec2(40),3,.5,15),ivec2(34,40),4,.6,17);float face=hewn*(.20*mid+.12*pick+.12*big+dot(in_,r.yz-.5)*.10)+(1.-hewn)*.05*gn(u,ivec2(3,190),19);
 vec3 st=mix(c_main,c_second,sat(tones*(r.w*1.3-.15)));st*=1.+tones*.30*(k.x-.5);st*=1.+.09*fine+.12*mid+.07*big;st=mix(st,st*vec3(1.12,.98,.82),.6*smoothstep(-.1,.8,big+k.y-.5));
 s.col=mix(c_mortar*(1.+.15*fine),st,a);s.h=mix(.14+.05*fine,.52+.26*pillow+.20*face+.012*fine+.05*(k.z-.5)*hewn,a);s.rough=mix(.95,.84+.05*fine,a);s.ao=mix(.45,1.,smoothstep(-.004,.008,d));
}
