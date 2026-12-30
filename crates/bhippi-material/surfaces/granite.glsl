//! name: Granite
//! kind: stones
//! about: Crystals grown into each other: pale and coloured feldspar, grey quartz, black mica.
//! size: 0.4
//! deep: 0.0003
//! set grain 0.5 0..1 How coarse the crystals are
//! set black 0.35 0..1 How much mica
//! set coloured 0.4 0..1 How much coloured feldspar
//! set polish 0.8 0..1 Rough sawn to polished
//! color main #cfcac3 Pale feldspar
//! color second #b98876 Coloured feldspar
//! color quartz #8a8c90 Quartz
//! color mica #17171a Mica
void surface(vec2 u,inout Surf s){
 int n=int(mix(46.,16.,grain));vec2 q=bend(u,ivec2(n*2),4,.75,3);Cel a=cel(q,ivec2(n),1.,5);Cel b=cel(bend(u,ivec2(n*3),3,.6,7),ivec2(n*2+3),1.,9);Cel c=cel(bend(u,ivec2(n*5),2,.5,11),ivec2(n*4+1),1.,13);
 vec4 r=r4(a.id,15);vec4 k=r4(b.id,17);vec4 m=r4(c.id,19);float cloud=fbm(u,ivec2(5),4,.55,21);float fine=fbm(u,ivec2(140),3,.7,23);
 vec3 col;float ro=0.;float kind=r.x+.10*cloud;
 if(kind<coloured*.75){col=c_second*(.82+.36*r.y);col*=1.+.12*sin(a.to.x*22.+r.z*9.);}else if(kind<.70){col=c_main*(.82+.30*r.y);col*=1.+.05*sin(a.to.y*26.+r.z*9.);}else{col=c_quartz*(.70+.55*r.y);ro=-.02;}
 if(k.x>.80){col=c_quartz*(.65+.6*k.y);}if(k.x<black*.42+.06*cloud){col=c_mica*(.7+1.6*k.y);ro=.06;}if(m.x<black*.30){col=c_mica*(.8+2.2*m.y);ro=.05;}
 float rim=1.-smoothstep(0.,.05,a.edge);col*=1.-.12*rim;col*=1.+.10*fine;float pit=smoothstep(.2,.8,spots(u,ivec2(60),.22,.3,31));
 s.col=col;s.h=.6+mix(.24,.01,polish)*(fine+.8*(k.z-.5)+.6*(r.z-.5))-.25*pit;s.rough=mix(.82,.05,polish)+ro+.10*pit+.02*fine;s.spec=1.+.4*step(k.x,black*.42);
}
