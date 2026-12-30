//! name: Brickwork
//! kind: masonry
//! about: Fired bricks in lime mortar: every one a little other in tone, with creases, pits and chipped corners.
//! size: 0.96
//! deep: 0.011
//! set tones 0.6 0..1 How different the bricks are
//! set old 0.4 0..1 Chipped corners and worn faces
//! set joint 0.5 0..1 How deep the mortar lies
//! set lime 0.2 0..1 White bloom of salt
//! set smooth_ 0.3 0..1 Hand made (0) or machine cut (1)
//! color main #9a4a33 The bricks
//! color second #6e2f25 Dark bricks
//! color third #c07a52 Pale bricks
//! color mortar #b5aa99 Mortar
void surface(vec2 u,inout Surf s){
 ivec2 n=ivec2(4,12);float fine=fbm(u,ivec2(120),4,.75,3);float mid=fbm(u,ivec2(22),5,.65,5);float slow=fbm(u,ivec2(4),4,.55,7);
 vec2 q=u+vec2(.0009,.0011)*(1.-.75*smooth_)*vec2(fbm(u,ivec2(30),3,.6,9),fbm(u,ivec2(26),3,.6,11));Block b=block(q,n,.5,vec2(uSize));vec4 r=r4(b.id,13);vec4 k=r4(b.id,15);
 float rim=rimOf(b.in_,b.size,.0050,.0035);float chip=old*(.0075*smoothstep(.1,.9,fbm(u,ivec2(17),4,.65,17))+.0035*sat(fine));float d=rim-chip;float in_=smoothstep(-.0004,.0011,d);
 float crease=(1.-smooth_)*smoothstep(.35,.95,fbm(vec2(u.x,u.y),ivec2(8,34),4,.6,19+int(r.x*5.)));float pit=smoothstep(.15,.8,spots(bend(u,ivec2(60),2,.3,21),ivec2(80),.20+.25*old,.25,23));
 float t=r.y;vec3 br=t<.55?c_main:t<.80?mix(c_main,c_second,tones):mix(c_main,c_third,tones);br*=1.+tones*.42*(r.z-.5);br*=1.+.12*mid+.09*fine+.06*slow;br=mix(br,c_second*.55,.55*pit+.20*crease);
 float burnt=tones*smoothstep(.75,1.,k.x)*smoothstep(-.2,.9,b.in_.x*sign(k.y-.5)+.6*mid);br=mix(br,c_second*.42,.7*burnt);
 vec3 mo=c_mortar*(1.+.14*fine+.10*mid);float white=lime*smoothstep(.15,.75,slow+.45*mid);br=mix(br,vec3(.78,.76,.72),.55*white*(.6+.5*fine));
 float top=.80+.10*(r.w-.5)-.05*crease+.035*mid*(1.-.6*smooth_)+.02*fine-.14*pit-.07*(1.-smoothstep(0.,.006,d));float low=mix(.72,.18,joint)+.05*fine+.04*mid;
 s.col=mix(mo,br,in_);s.h=mix(low,top,in_);s.rough=mix(.95,.82+.06*fine-.10*burnt,in_);s.ao=mix(mix(1.,.62,joint),1.,smoothstep(-.004,.002,d))*(1.-.4*pit*in_);
}
