//! name: Cut stone blocks
//! kind: masonry
//! about: Big blocks of sawn or hewn stone, laid dry or in thin mortar.
//! size: 2.4
//! deep: 0.028
//! lay: up
//! needs: stone_tools
//! set hewn 0.5 0..1 Sawn flat (0) or rough hewn (1)
//! set tones 0.45 0..1 How different the blocks are
//! set gap 0.35 0..1 How wide the joints are
//! set worn 0.4 0..1 Rounded, chipped edges
//! set mixed 0.5 0..1 Blocks of many lengths
//! color main #a3967f The stone
//! color second #857966 Darker blocks
//! color mortar #7d7568 The joints
void surface(vec2 u,inout Surf s){
 vec4 A=f4(u,ivec2(18),5,.64,3);vec4 B=f4(u,ivec2(150),3,.8,23);vec4 S=f4(u,ivec2(5),5,.56,31);float fine=B.x;float mid=A.x;float big=S.x;
 float rows_=6.;float y=u.y*rows_;int row=int(floor(y));vec4 rr=r4(ivec2(0,((row%6)+6)%6),9);vec3 l=lengths(u.x*4.+3.*rr.x+.004*A.y,4,.75*mixed,((row%6)+6)%6,15);ivec2 id=ivec2(int(l.z),((row%6)+6)%6);vec4 r=r4(id,11);vec4 k=r4(id,13);
 vec2 in_=vec2(l.x,fract(y))*2.-1.;vec2 size=vec2(l.y,1.)*uSize/vec2(4.,6.);float g=mix(.0015,.010,gap);float rim=rimOf(in_,size,g,mix(.004,.024,worn));float d=rim-worn*.010*smoothstep(.0,.9,mid+.3*big)-.0008*fine;float a=smoothstep(-.0015,.0045,d);
 float pillow=1.-pow(1.-sat(d/mix(.006,.07,hewn)),2.2);float pick=broken(u+.004*A.zw+.03*r.xy,ivec2(38,42),1.,14.,1.5,.2,17).x*1.3;float face=hewn*(.20*mid+.12*pick+.12*big+dot(in_,r.yz-.5)*.10)+(1.-hewn)*.05*gn(u,ivec2(3,190),19);
 vec3 st=mix(c_main,c_second,sat(tones*(r.w*1.3-.15)));st*=1.+tones*.30*(k.x-.5);st*=1.+.09*fine+.11*mid+.07*big+.08*B.y+.18*(sat(B.z-.35)-sat(-B.z-.35));st*=1.-.40*smoothstep(.0,1.2,S.y+.4*A.y);st=mix(st,st*vec3(1.12,.98,.82),.6*smoothstep(-.1,.8,big+k.y-.5));
 s.col=mix(c_mortar*(1.+.15*fine),st,a);s.h=mix(.14+.05*fine,.52+.26*pillow+.20*face+.012*fine+.05*(k.z-.5)*hewn,a);s.rough=mix(.95,.84+.05*fine,a);s.ao=mix(.45,1.,smoothstep(-.004,.008,d));
}
