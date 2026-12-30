//! name: Flagstones
//! kind: ground
//! about: Broad split stones of any shape, laid as they fit, with sand and green between them.
//! size: 2.2
//! deep: 0.026
//! lay: up
//! needs: stone_tools
//! set gap 0.4 0..1 How wide the joints are
//! set uneven 0.5 0..1 How far the stones are split into steps
//! set grass 0.2 0..1 Green in the joints
//! set tones 0.5 0..1 How different the stones are
//! set heave 0.2 0..1 All level, or some sunk and some standing out, as columns of basalt
//! color main #7c766c The stones
//! color second #6b6460 Other stones
//! color third #8a7c68 Sandy stones
//! color joint #5a4f41 The joints
//! color grass #434728 Green
void surface(vec2 u,inout Surf s){
 vec4 S=f4(u,ivec2(3),5,.56,31);vec4 A=f4(u,ivec2(11),2,.45,3);vec4 B=f4(u,ivec2(40),4,.68,23);vec4 C=f4(u,ivec2(260),2,.85,41);Cel c=cell(u+.010*A.xy+.0025*B.xy,ivec2(5),.80,9);vec4 r=r4(c.id,11);vec4 k=r4(c.id,13);
 float d=c.edge*uSize/5.-mix(.003,.017,gap)*(.7+.6*r.x)-.006*A.z;float dome=1.-pow(1.-sat(d/.030),2.5);
 // Split along its beds: one step lies over the next.
 float t=(.8*S.x+.42*A.w+.10*B.z+.03*C.z+r.y*5.)*2.4;float id=floor(t);float f=t-id;float up=smoothstep(0.,.10,f);float n0=r1(ivec2(int(id)+90*c.id.x,c.id.y),15);float n1=r1(ivec2(int(id)+90*c.id.x-1,c.id.y),15);float bed=mix(n1,n0,up);float lip=smoothstep(0.,.08,f)*(1.-smoothstep(.08,.30,f));
 float hs=.12+.52*dome+(.04+.52*heave*heave)*(r.z-.5)+dot(-c.to,k.xy-.5)*.17*(1.-.5*heave)+uneven*.17*(bed-.5)+.020*B.x+.010*C.x+min(d,0.)*8.;float mo=grass*1.4*smoothstep(-.6,.4,S.y+.35*A.y);float grit=smoothstep(.15,.6,spots(u,ivec2(130),.40,.25,25));float hj=.36-.30*smoothstep(.45,1.,heave)+.035*S.w+.030*B.y+.020*C.y+.06*mo*(.7+.5*B.z)+.045*grit*(1.-sat(mo));float on=smoothstep(-.010,.022,hs-hj);
 vec3 st=k.z<.45?c_main:k.z<.74?mix(c_main,c_second,tones):mix(c_main,c_third,tones);st*=1.+tones*.34*(k.w-.5)+uneven*.22*(bed-.5);st*=1.+.07*S.z+.06*B.y+.06*C.w+.16*(sat(C.z-.35)-sat(-C.z-.35));st=over(st,st*1.35,.35*uneven*lip*(.5+.7*B.w));st=over(st,st*.55,.55*uneven*(1.-smoothstep(0.,.05,f)));st*=1.-.40*smoothstep(.1,1.2,S.w+.4*B.w);st*=mix(.62,1.03,smoothstep(.0,.26,hs-hj+.04*B.z));
 vec3 j=c_joint*(1.+.20*C.y+.14*B.y+.10*S.y);j=over(j,c_main*1.05,.6*grit);j=mix(j,c_grass*(1.+.40*B.z+.45*C.x),sat(mo*1.3));st=over(st,c_grass*(1.+.4*C.x),.7*mo*smoothstep(.12,.01,hs-hj+.04*B.z));
 s.col=mix(j,st,on);s.h=mix(hj,hs,on);s.rough=mix(.95,.80+.05*B.w-.08*uneven*bed,on);s.ao=mix(.75,1.,smoothstep(.0,.2,abs(hs-hj)));
}
