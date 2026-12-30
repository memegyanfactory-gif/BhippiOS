//! name: Lava
//! kind: effects
//! about: Cooling crust in plates, white-hot to dark red where it is still open.
//! size: 1.2
//! deep: 0.070
//! set heat_ 0.55 0..1 How hot: from the last glow to white
//! set open_ 0.45 0..1 How far it is open
//! set ropes 0.5 0..1 Folds like ropes on the crust
//! color main #2b2624 The crust
//! look glow=2.2
void surface(vec2 u,inout Surf s){
 vec2 q=bend(u,ivec2(3),4,.75,3);Cel c=cel(q,ivec2(4),.95,5);Cel d=cel(bend(u,ivec2(9),3,.6,7),ivec2(11),.95,9);vec4 r=r4(c.id,11);float w=mix(.03,.20,open_)*(.5+r.x);float e=min(c.edge,.55*d.edge+.10*step(.45,r1(d.id,12)));
 float crust=smoothstep(w*.35,w,e+.05*fbm(u,ivec2(24),4,.7,13));float fold=belly(q+vec2(0,.03*gn(u,ivec2(3),15)),ivec2(4,22),4,.55,17);float rough_=fbm(u,ivec2(60),4,.75,19);
 float h=.12+crust*(.42+.22*r.y+.18*fold*ropes+.05*rough_);float t=(1.-crust)*(.55+.45*fb(u,ivec2(9),4,.6,21));float vein=smoothstep(.90,.99,ridge(q,ivec2(11),4,.6,23))*crust*.55;t=max(t,vein*heat_);
 float K=mix(750.,1500.,heat_)*(.55+.55*t);vec3 hot=heat(K)*pow(sat((K-650.)/850.),2.2);s.col=mix(c_main*(.75+.35*fold+.12*rough_),hot,smoothstep(.02,.35,t));s.glow=smoothstep(.02,.4,t);s.h=h;s.rough=mix(.80,.5,t)+.08*rough_;s.ao=mix(.65,1.,crust);
}
