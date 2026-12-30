//! name: Cut stone blocks
//! kind: masonry
//! about: Big blocks of sawn or hewn stone in mortar, or cast blocks full of pores.
//! size: 2.4
//! deep: 0.028
//! lay: up
//! needs: stone_tools
//! set hewn 0.5 0..1 Sawn flat (0) or rough hewn (1)
//! set tones 0.45 0..1 How different the blocks are
//! set gap 0.35 0..1 How wide the joints are
//! set worn 0.4 0..1 Rounded, chipped edges
//! set mixed 0.5 0..1 Blocks of many lengths
//! set long_ 0.0 0..1 Three blocks to a row, not four
//! set pores 0.0 0..1 Full of holes, as breeze blocks
//! color main #978b77 The stone
//! color second #7c715f Darker blocks
//! color mortar #857d70 The joints
void surface(vec2 u,inout Surf s){
 vec4 S=f4(u,ivec2(4),5,.57,31);vec4 A=f4(u,ivec2(16),2,.5,3);vec4 B=f4(u,ivec2(46),4,.68,23);vec4 C=f4(u,ivec2(300),2,.85,41);int nx=long_>.5?3:4;float y=u.y*6.+.012*A.z*worn;int row=((int(floor(y))%6)+6)%6;vec4 rr=r4(ivec2(0,row),9);
 vec3 l=lengths(u.x*float(nx)+(mixed>.05?3.*rr.x:.5*float(row%2))+.010*A.y*worn,nx,.72*mixed,row,15);ivec2 id=ivec2(int(l.z),row);vec4 r=r4(id,11);vec4 k=r4(id,13);vec2 in_=vec2(l.x,fract(y))*2.-1.;vec2 size=vec2(l.y/float(nx),1./6.)*uSize;
 float d=rimOf(in_,size,mix(.0010,.008,gap),mix(.003,.020,worn))-worn*.012*smoothstep(.15,1.1,A.x+.5*S.x);float dome=1.-pow(1.-sat(d/mix(.006,.050,hewn)),2.4);
 vec4 f=broken(u+.004*B.xy+.03*r.xy,ivec2(34,40),1.,13.,1.6,.2,17);vec4 f2=broken(u+.31+.002*B.zw,ivec2(90,96),1.,13.,1.4,.2,19);float face=hewn*(.20*f.x+.075*f2.x+.09*S.x+.06*A.w+dot(in_,r.yz-.5)*.10+.12*(k.z-.5))+(1.-hewn)*(.018*gn(u,ivec2(3,210),19)+.03*(k.z-.5));
 float pit=0.;if(pores>.01){Cel q=cell(u+.0016*B.xy,ivec2(210),1.,27);vec4 e=r4(q.id,28);pit=pores*smoothstep(.62,.25,q.f1)*step(.52,e.x)*(.5+.5*e.y);pit=max(pit,pores*.8*smoothstep(.25,.9,C.x));}
 float hs=.30+.40*dome+.75*face+.018*B.x*(.4+hewn)+.012*C.x-.12*pit+min(d,0.)*9.;float hj=mix(.52,.44,hewn)+.020*S.w+.020*B.y+.022*C.y;float on=smoothstep(-.010,.022,hs-hj);
 vec3 st=mix(c_main,c_second,sat(tones*(r.w*1.35-.15)));st*=1.+tones*.32*(k.x-.5);st*=mix(vec3(1),vec3(1.07,1.,.90),tones*(k.y-.4));st*=1.+.06*S.x+.09*B.y+.07*C.w+.16*(sat(C.z-.35)-sat(-C.z-.35))+.10*hewn*(f.z-.5);st*=1.-.38*smoothstep(.05,1.2,S.y+.4*B.w);st=over(st,st*vec3(1.10,.99,.84),.55*smoothstep(-.1,.9,S.z+k.y-.5));st=over(st,c_second*.42,.55*pit);st*=mix(.80,1.03,smoothstep(.0,.22,hs-hj+.03*B.z));
 vec3 j=c_mortar*(1.+.14*C.y+.10*B.y+.08*S.x);j*=1.-.35*smoothstep(.1,1.1,S.y+.4*B.w);float sm=worn*smoothstep(.45,1.2,S.w+.5*A.w+1.2*(1.-sat(d/.022))-.35);st=over(st,j,.6*sm);
 s.col=mix(j,st,on);s.h=mix(hj,hs,on);s.rough=mix(.95,.86+.05*B.w,on);s.ao=mix(.80,1.,smoothstep(.0,.16,abs(hs-hj)))*(1.-.45*pit);
}
